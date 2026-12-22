"""実測スロット供給（2026-12-17）: 漫才コンビが本物の数字を言えるようにする。

<work>/measured_metrics.json（1行1JSON {"key","value","measured_ts"}）に、実際に測った値と
その計測時刻だけを書く。M1 の Rust MeasurementBank::sample_host_and_work が 25 秒ごとにこれを読み込み、
漫才の行の {キー} を本物の値に置き換えて「◯時◯分時点の実測値です」を付ける（Rust の変更なし）。

供給する枠:
  描画時間 / 描画最大時間   browser_src/metrics.jsonl の frame_avg_ms / frame_max_ms（Chrome の実描画）
  Mac応答時間 / PC応答時間   manzai_loop.log.jsonl の直近の行の ttft_ms
  Mac生成速度 / PC生成速度   同じく tok_s
  Mac消費電力 / PC消費電力 / 合計消費電力 / M1消費電力   power_watts.json（SwitchBot）
  コード行数 / コードバイト数   browser_src/coop_module.good.js（画面に出てる最後に動作確認済みの版、measured_ts はそのファイルの更新時刻）
古い計測は入れない（描画 60 秒、応答・速度 300 秒、電力 300 秒）。

止めるには <work>/measured_slots.off を置く（次の書き込みで measured_metrics.json を消す）。
自己点検: 枠が埋まらずに落ちた行（ack reason factcheck:unfilled_placeholder）が
SELF_CHECK_DROPS 回たまったら <work>/measured_slots.off を自分で置いて供給を止める。
"""
from __future__ import annotations

import json
import os
import threading
import time
from pathlib import Path

OFF_FILE = "measured_slots.off"
OUT_FILE = "measured_metrics.json"
STATE_FILE = "measured_slots_state.json"
INTERVAL_S = 10.0
FRAME_MAX_AGE_S = 60.0
LINE_MAX_AGE_S = 300.0
POWER_MAX_AGE_S = 300.0
SELF_CHECK_DROPS = 3


def _tail_lines(path: Path, nbytes: int = 65536) -> list[str]:
    try:
        with open(path, "rb") as f:
            f.seek(0, 2)
            size = f.tell()
            f.seek(max(0, size - nbytes))
            data = f.read()
    except OSError:
        return []
    lines = data.decode("utf-8", "replace").splitlines()
    if size > nbytes and lines:
        lines = lines[1:]
    return lines


def _num(v):
    if isinstance(v, bool) or not isinstance(v, (int, float)):
        return None
    v = float(v)
    if v != v or v in (float("inf"), float("-inf")) or v < 0:
        return None
    return v


def collect(work: Path, now: float | None = None) -> list[dict]:
    now = time.time() if now is None else float(now)
    rows: list[dict] = []

    def add(key: str, value: str, ts: float) -> None:
        if ts > 0 and ts <= now + 5:
            rows.append({"key": key, "value": value, "measured_ts": int(ts)})

    # 1) ライブコーディング画面の実描画時間（Chrome）
    for ln in reversed(_tail_lines(work / "browser_src" / "metrics.jsonl", 8192)):
        try:
            m = json.loads(ln)
        except ValueError:
            continue
        ts = _num(m.get("ts_ms"))
        if ts is None:
            continue
        ts /= 1000.0
        if now - ts > FRAME_MAX_AGE_S:
            break
        avg = _num(m.get("frame_avg_ms"))
        mx = _num(m.get("frame_max_ms"))
        if avg is not None and avg > 0:
            add("描画時間", f"{avg:.1f}ミリ秒", ts)
        if mx is not None and mx > 0:
            add("描画最大時間", f"{mx:.1f}ミリ秒", ts)
        break

    # 2) 直近の Mac / PC の行の応答時間と生成速度
    seen: set[str] = set()
    for ln in reversed(_tail_lines(work / "manzai_loop.log.jsonl", 262144)):
        if len(seen) == 2:
            break
        if '"ev": "line"' not in ln and '"ev":"line"' not in ln:
            continue
        try:
            r = json.loads(ln)
        except ValueError:
            continue
        if r.get("ev") != "line" or r.get("standin"):
            continue
        who = {"Mac": "Mac", "PC": "PC"}.get(str(r.get("machine") or ""))
        if not who or who in seen:
            continue
        ts = _num(r.get("ts_ms"))
        if ts is None:
            continue
        ts /= 1000.0
        seen.add(who)
        if now - ts > LINE_MAX_AGE_S:
            continue
        ttft = _num(r.get("ttft_ms"))
        tps = _num(r.get("tok_s"))
        if ttft is not None and ttft > 0:
            add(f"{who}応答時間", f"{int(round(ttft))}ミリ秒", ts)
        if tps is not None and tps > 0:
            add(f"{who}生成速度", f"{tps:.1f}トークン毎秒", ts)

    # 3) SwitchBot 消費電力
    try:
        pw = json.loads((work / "power_watts.json").read_text(encoding="utf-8"))
    except (OSError, ValueError):
        pw = None
    if isinstance(pw, dict):
        ts = _num(pw.get("ts"))
        if ts is not None and now - ts <= POWER_MAX_AGE_S:
            for field, key in (("mac_w", "Mac消費電力"), ("pc_w", "PC消費電力"),
                               ("total_w", "合計消費電力"), ("m1_w", "M1消費電力")):
                v = _num(pw.get(field))
                if v is not None:
                    add(key, f"{v:.1f}ワット", ts)
    # 4) いま画面に出てるライブコーディングのモジュール（最後に動作確認を通った版）の行数とバイト数
    good = work / "browser_src" / "coop_module.good.js"
    try:
        raw = good.read_bytes()
        mts = good.stat().st_mtime
    except OSError:
        raw = None
    if raw:
        text = raw.decode("utf-8", "replace")
        n_lines = len(text.splitlines())
        if n_lines > 0:
            add("コード行数", f"{n_lines}行", mts)
            add("コードバイト数", f"{len(raw)}バイト", mts)
    return rows


def _atomic_write(path: Path, text: str) -> None:
    tmp = path.with_name(path.name + f".slots.{os.getpid()}.tmp")
    tmp.write_text(text, encoding="utf-8")
    os.replace(tmp, path)


def write_once(work: Path, now: float | None = None) -> list[dict]:
    out = work / OUT_FILE
    if (work / OFF_FILE).exists():
        try:
            out.unlink()
        except FileNotFoundError:
            pass
        return []
    rows = collect(work, now)
    if rows:
        _atomic_write(out, "".join(json.dumps(r, ensure_ascii=False) + "\n" for r in rows))
    else:
        try:
            out.unlink()
        except FileNotFoundError:
            pass
    return rows


def available(work: Path) -> list[dict]:
    """いま measured_metrics.json にある枠（プロンプト用）。"""
    if (work / OFF_FILE).exists():
        return []
    rows = []
    try:
        for ln in (work / OUT_FILE).read_text(encoding="utf-8").splitlines():
            try:
                r = json.loads(ln)
            except ValueError:
                continue
            if isinstance(r, dict) and r.get("key") and r.get("value"):
                rows.append(r)
    except OSError:
        pass
    return rows


def prompt_note_en(work: Path) -> str:
    rows = available(work)
    if not rows:
        return ""
    names = ", ".join("{" + str(r["key"]) + "}" for r in rows)
    return ("Live measured-value slots (optional data): " + names
            + ". If you mention one of these measurements, copy its slot exactly with the braces, e.g. {描画時間};"
            " the broadcast fills in the real measured value. Do not write a number yourself for it.")


def prompt_note_ja(work: Path) -> str:
    rows = available(work)
    if not rows:
        return ""
    names = "、".join("{" + str(r["key"]) + "}" for r in rows)
    return ("（実測値の差し込み枠（任意）: " + names
            + "。この計測に触れるなら枠をカッコごとそのまま書いてよい。放送側が本物の実測値を入れる）")


TRANSLATOR_NOTE = (" If the line contains a slot in braces like {描画時間}, copy it unchanged, braces included,"
                   " into the Japanese.")


def translator_note(text: str) -> str:
    return TRANSLATOR_NOTE if ("{" in (text or "") or "｛" in (text or "")) else ""


class Feeder(threading.Thread):
    def __init__(self, work: Path, log=None):
        super().__init__(daemon=True, name="measured_slots")
        self.work = Path(work)
        self.log = log
        self.stop_ev = threading.Event()
        self._ack_pos: int | None = None
        self._drops = 0

    def _self_check(self) -> None:
        ack = self.work / "manzai_ack.jsonl"
        try:
            size = ack.stat().st_size
        except OSError:
            return
        if self._ack_pos is None or size < self._ack_pos:
            self._ack_pos = size  # 起動時より後の ack だけ見る
            return
        if size == self._ack_pos:
            return
        with open(ack, "rb") as f:
            f.seek(self._ack_pos)
            data = f.read()
        cut = data.rfind(b"\n")
        if cut < 0:
            return
        self._ack_pos += cut + 1
        for ln in data[:cut].decode("utf-8", "replace").splitlines():
            if "unfilled_placeholder" in ln:
                self._drops += 1
        if self._drops >= SELF_CHECK_DROPS and not (self.work / OFF_FILE).exists():
            (self.work / OFF_FILE).write_text("auto: unfilled_placeholder drops\n", encoding="utf-8")
            if self.log:
                try:
                    self.log("measured_slots_auto_off", drops=self._drops)
                except Exception:
                    pass

    def run(self) -> None:
        while not self.stop_ev.is_set():
            try:
                self._self_check()
                rows = write_once(self.work)
                _atomic_write(self.work / STATE_FILE, json.dumps(
                    {"ts": int(time.time()), "off": (self.work / OFF_FILE).exists(),
                     "slots": {r["key"]: r["value"] for r in rows}}, ensure_ascii=False))
            except Exception:
                pass
            self.stop_ev.wait(INTERVAL_S)


def start(work: Path, log=None) -> Feeder:
    t = Feeder(work, log)
    t.start()
    return t
