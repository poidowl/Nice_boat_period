#!/usr/bin/env python3
"""ローカルLLM二台の掛け合い漫才オーケストレーター（標準ライブラリだけ）。

  くえんPCふぉー（略 PC、一人称ボク） = PC     (llama.cpp, 既定 http://192.168.50.121:8080/v1, 16K)、絵と声はロボアンカ
  Qwenまっく4（略 まっく、一人称ワシ）  = 关亡婆 (llama.cpp, 既定 http://192.168.50.185:8090/v1, 64K)、絵と声は丸三つぬくみ
  芸名・略称・読みは --robo-name/--robo-tag/--robo-kana 等（または MANZAI_ROBO_NAME 等）で変えられる。
  司会         = 着替えぬくみ（テンプレ台詞。数字は実測値だけ）

行は <work>/manzai_spool/<seq>.json に書き、M1 の mini_bunshinkyoku が拾って流す。
返事は <work>/manzai_ack.jsonl（queued / aired / dropped / skipped）。

ボケ/ツッコミの決め方 (--role-mode):
  self_decide (既定)     … 司会が二台の TTFT / tok/s / 言い終わりまでを測って読み上げ、同じ数字を
                           「司会が測った結果」として二人のプロンプトに渡し、コンビ名と分担を二人に
                           決めさせる。2回聞いて一致しなければ fastest_ttft_tsukkomi に落とす。
                           結果は計測値と一緒に <work>/manzai_combo.json に残す（次回起動でも使う。
                           決め直すときは --reset-combo か <work>/manzai_combo.reset）。
  fastest_ttft_tsukkomi … 毎回測って、最初の一言が速いほうがツッコミ。
  rotate                … 毎ラウンド入れ替え。
  fixed                 … --boke で固定。

止め方: <work>/manzai.off（Rust 側も止まる）、または Ctrl-C。
"""
from __future__ import annotations

import argparse
import json
import os
import random
import sys
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import manzai_guard as guard  # noqa: E402
import manzai_mc as mc  # noqa: E402

KEYS = ("robo", "maru3")
SPEAKER = mc.CHAR  # 芸名（configure で差し替わる同じ dict）
MC_SPEAKER = "司会"
OTHER = {"robo": "maru3", "maru3": "robo"}

PERSONA_BODY = {
    "robo": "データ好きで理屈っぽい、ロボットのアナウンサー気質。丁寧語だが、ときどき計算結果のような言い回しをする。",
    "maru3": "丸三つの顔をした小さな親分。関西弁で人情味があり、ちょっと見栄っ張り。",
}


def persona(k: str) -> str:
    p = mc.PRONOUN[k]
    other = mc.PRONOUN[OTHER[k]]
    return (f"あなたは{mc.header(k)}。ローカルLLMが演じる漫才師。{PERSONA_BODY[k]}"
            f"一人称は必ず「{p}」。「うち」「{other}」は使わない。")


ROLE_HINT = {
    "boke": "あなたはボケ担当。お題について、ずれたこと、勘違い、大げさな話を1つ言う。",
    "tsukkomi": "あなたはツッコミ担当。相手の直前のボケのおかしな所を具体的に指摘して、短く鋭くツッコむ。",
}
RULES = (
    "出力は、あなたのセリフ1行だけ。日本語で、40字以内。話者名、カッコ、説明、絵文字、記号の飾りは付けない。"
    "相手の言葉をそのまま繰り返さない。前に出た話を蒸し返さず、毎回新しい具体的な物や場面を出す。"
)

# 具体的な物や場面のくじ（抽象テーマにすると同じ話に寄るので、物で引く）。
TOPICS = [
    "回転寿司のレーン", "コインランドリー", "自動改札", "ビニール傘", "電子レンジの温め",
    "エレベーターの閉ボタン", "駄菓子屋", "目覚まし時計", "銭湯の富士山の絵", "宅配ボックス",
    "カーナビ", "自販機のおつり", "将棋の駒", "観覧車", "お好み焼きのヘラ", "スーパーの試食",
    "体重計", "金魚すくい", "炊飯器", "信号機", "商店街の福引", "折りたたみ自転車", "雪かき",
    "図書館の返却ポスト", "たこ焼き器", "ガチャガチャ", "紙飛行機", "温泉卓球", "郵便ポスト",
    "扇風機", "運動会の玉入れ", "回覧板", "ラジオ体操", "プラネタリウム", "流しそうめん",
]


def now_ms() -> int:
    return int(time.time() * 1000)


# ---------------------------------------------------------------------------- LLM


class LlmError(Exception):
    pass


def tok_s_from(timings: dict, wall_tps):
    """llama.cpp の timings.predicted_per_second を優先、なければ実時間から。→ (tok/s, 出どころ)"""
    try:
        v = float((timings or {}).get("predicted_per_second") or 0)
    except (TypeError, ValueError):
        v = 0.0
    if v > 0 and v < 10000:
        return v, "llama_timings"
    if wall_tps:
        return wall_tps, "wall_clock"
    return None, ""


class VoiceMap:
    """その行を書いた速さ（tok/s）→ 喋る速さと声の高さの倍率（キャラの元の声に上乗せ）。

    倍率 = 1 + gain × ln(tok/s ÷ center)、[min, max] で頭打ち。
    center 33 tok/s は実測（关亡婆 約42、PC 26〜30）の真ん中あたり。
    rate は「速さ」（1.2 = 2割早口）。M1 側で KudaOptions.rate（音の長さ倍率）を 1/rate 倍にする。
    """

    def __init__(self, center_tps=33.0, rate_gain=0.6, hz_gain=0.4,
                 rate_min=0.8, rate_max=1.3, hz_min=0.85, hz_max=1.2, on=True):
        self.center_tps, self.rate_gain, self.hz_gain = center_tps, rate_gain, hz_gain
        self.rate_min, self.rate_max, self.hz_min, self.hz_max = rate_min, rate_max, hz_min, hz_max
        self.on = on

    def for_tps(self, tps) -> dict:
        import math

        if not self.on or not tps or tps <= 0 or self.center_tps <= 0:
            return {}
        x = math.log(tps / self.center_tps)
        rate = min(self.rate_max, max(self.rate_min, 1.0 + self.rate_gain * x))
        hz = min(self.hz_max, max(self.hz_min, 1.0 + self.hz_gain * x))
        return {"voice_rate": round(rate, 3), "voice_hz_scale": round(hz, 3), "voice_tok_s": round(tps, 1)}


class Brain:
    """llama.cpp の OpenAI 互換エンドポイント1台。ストリーミングで TTFT を測る。"""

    def __init__(self, key: str, url: str, model: str, label: str, timeout: float = 25.0):
        self.key, self.url, self.model, self.label, self.timeout = key, url.rstrip("/"), model, label, timeout

    def chat(self, system: str, user: str, max_tokens: int = 80, temperature: float = 0.8,
             presence_penalty: float = 0.3) -> dict:
        body = {
            "model": self.model,
            "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
            "max_tokens": max_tokens,
            "temperature": temperature,
            "top_p": 0.8,
            "top_k": 20,
            "presence_penalty": presence_penalty,
            "stream": True,
            "stream_options": {"include_usage": True},
            # 推論（考える）はオフ。Qwen 系テンプレの両方の書き方を渡す（知らないキーは無視される）。
            "chat_template_kwargs": {"enable_thinking": False, "reasoning_effort": "off"},
            "reasoning_format": "none",
        }
        req = urllib.request.Request(
            self.url + "/chat/completions",
            data=json.dumps(body).encode(),
            headers={"Content-Type": "application/json"},
        )
        t0 = time.monotonic()
        t_first = None
        chunks = 0
        text = []
        usage_tokens = None
        timings = {}
        try:
            with urllib.request.urlopen(req, timeout=self.timeout) as r:
                for raw in r:
                    if time.monotonic() - t0 > self.timeout:
                        raise LlmError("timeout")
                    line = raw.decode("utf-8", "replace").strip()
                    if not line.startswith("data:"):
                        continue
                    data = line[5:].strip()
                    if data == "[DONE]":
                        break
                    try:
                        obj = json.loads(data)
                    except ValueError:
                        continue
                    # llama.cpp は最後のチャンクに timings（predicted_per_second など）を付ける
                    if isinstance(obj.get("timings"), dict):
                        timings = obj["timings"]
                    u = obj.get("usage") or {}
                    if u.get("completion_tokens"):
                        usage_tokens = int(u["completion_tokens"])
                    for ch in obj.get("choices") or []:
                        piece = (ch.get("delta") or {}).get("content") or ""
                        if piece:
                            if t_first is None:
                                t_first = time.monotonic()
                            chunks += 1
                            text.append(piece)
        except (urllib.error.URLError, OSError, ValueError) as e:
            raise LlmError(str(e)) from e
        t_end = time.monotonic()
        if t_first is None:
            raise LlmError("no content")
        toks = usage_tokens or chunks
        gen_after_first = t_end - t_first
        wall_tps = (toks - 1) / gen_after_first if toks > 1 and gen_after_first > 0.05 else None
        tps, src = tok_s_from(timings, wall_tps)
        out = {
            "text": "".join(text),
            "ttft_ms": int((t_first - t0) * 1000),
            "gen_ms": int((t_end - t0) * 1000),
            "tokens": toks,
            "tok_s": tps,
            "tok_s_src": src,
        }
        if timings.get("prompt_ms") is not None:
            out["prompt_ms"] = timings.get("prompt_ms")
        return out

    def probe(self) -> dict:
        """短い問いで TTFT / tok/s / 言い終わりまでを測る。"""
        try:
            r = self.chat(
                "あなたは簡潔に答えるアシスタント。",
                "日本の四季を、春から順に一言ずつ、句点で区切って答えて。",
                max_tokens=48, temperature=0.2, presence_penalty=0.0,
            )
        except LlmError as e:
            return {"ok": False, "error": str(e)[:120], "at_ms": now_ms(), "machine": self.label}
        return {"ok": True, "ttft_ms": r["ttft_ms"], "gen_ms": r["gen_ms"],
                "tok_s": round(r["tok_s"], 1) if r["tok_s"] else None,
                "tokens": r["tokens"], "at_ms": now_ms(), "machine": self.label}


# ---------------------------------------------------------------------------- spool / ack


class Spool:
    def __init__(self, work: Path):
        self.work = work
        self.dir = work / "manzai_spool"
        self.ack_path = work / "manzai_ack.jsonl"
        self.dir.mkdir(parents=True, exist_ok=True)
        self._ack_pos = self.ack_path.stat().st_size if self.ack_path.exists() else 0
        self._last_seq = 0
        self.acks: dict[int, dict] = {}

    def next_seq(self) -> int:
        s = max(now_ms() * 10, self._last_seq + 1)
        self._last_seq = s
        return s

    def write(self, rnd: int, speaker: str, text: str, kind: str, brain: str, topic: str,
              role: str = "", extra: dict | None = None) -> int:
        seq = self.next_seq()
        # 英字（芸名の Qwen/PC など）は M1 の読みに任せず、かなの読みを「字幕｜読み」で付ける
        kana = guard.tts_reading(text, {mc.CHAR[k]: mc.KANA[k] for k in KEYS})
        if kana != text and "｜" not in text:
            text = f"{text}｜{kana}"
        obj = {"seq": seq, "round": rnd, "speaker": speaker, "text": text, "kind": kind,
               "brain": brain, "topic": topic, "role": role}
        for kk, v in (extra or {}).items():
            if kk in ("voice_rate", "voice_hz_scale", "voice_tok_s") and isinstance(v, (int, float)):
                obj[kk] = v
        tmp = self.dir / f"{seq:016d}.tmp"
        tmp.write_text(json.dumps(obj, ensure_ascii=False), encoding="utf-8")
        os.replace(tmp, self.dir / f"{seq:016d}.json")
        return seq

    def pending(self) -> int:
        return sum(1 for p in self.dir.glob("*.json"))

    def poll_acks(self) -> None:
        if not self.ack_path.exists():
            return
        size = self.ack_path.stat().st_size
        if size < self._ack_pos:  # Rust 側が末尾だけ残して詰めた
            self._ack_pos = 0
        if size == self._ack_pos:
            return
        with self.ack_path.open("rb") as f:
            f.seek(self._ack_pos)
            data = f.read()
        nl = data.rfind(b"\n")
        if nl < 0:
            return
        self._ack_pos += nl + 1
        for ln in data[: nl + 1].decode("utf-8", "replace").splitlines():
            try:
                a = json.loads(ln)
            except ValueError:
                continue
            seq = int(a.get("seq", 0))
            prev = self.acks.get(seq, {})
            # aired/dropped/skipped は queued より強い
            if prev.get("status") in ("aired", "dropped", "skipped") and a.get("status") == "queued":
                continue
            self.acks[seq] = a

    def status(self, seq: int) -> str | None:
        self.poll_acks()
        a = self.acks.get(seq)
        return a.get("status") if a else None

    def wait_done(self, seq: int, timeout: float, stop: "Stopper") -> str | None:
        """aired / dropped / skipped を待つ。タイムアウトなら None。"""
        end = time.monotonic() + timeout
        while time.monotonic() < end and not stop.stopped():
            st = self.status(seq)
            if st in ("aired", "dropped", "skipped"):
                return st
            time.sleep(0.2)
        return None


class InjectQueue:
    """第2段階（視聴者コメ拾い）用の差し込み口。既定はオフで、第1段階では何も読まない。

    後で作るコメ拾い役は <work>/manzai_inject/<任意>.json に
    {"text": "コメント", "from": "名前", "to": "robo" | "maru3" | "both"}（芸名や略称 PC/まっく でも可）を
    .tmp → rename で置くか、同じプロセスなら put() を呼ぶ。ラウンドの頭で最大2件拾い、
    司会（着替えぬくみ）が読み上げ、計測結果と一緒に「司会から」のブロックとして二人のプロンプトに入る。
    """

    MAX_PER_ROUND = 2

    def __init__(self, work: Path):
        self.dir = work / "manzai_inject"
        self._mem: list[dict] = []

    def put(self, text: str, source: str = "", to: str = "both") -> None:
        self._mem.append({"text": text, "from": source, "to": to})

    def _pop_one(self) -> dict | None:
        if self._mem:
            return self._mem.pop(0)
        try:
            files = sorted(self.dir.glob("*.json"))
        except OSError:
            return None
        for f in files:
            try:
                obj = json.loads(f.read_text(encoding="utf-8"))
            except (OSError, ValueError):
                obj = None
            try:
                f.unlink()
            except OSError:
                pass
            if isinstance(obj, dict) and str(obj.get("text") or "").strip():
                return {"text": str(obj["text"]), "from": str(obj.get("from") or ""), "to": obj.get("to")}
        return None

    def pop_comments(self, n: int = MAX_PER_ROUND) -> list[dict]:
        out = []
        while len(out) < min(n, self.MAX_PER_ROUND):
            item = self._pop_one()
            if item is None:
                break
            t = clean_comment(item["text"])
            if t:
                out.append({"text": t, "from": item["from"][:20], "to": parse_to(item.get("to"))})
        return out


def who_of(v) -> str | None:
    """芸名・略称・旧名・機械名から "robo" / "maru3"。どちらとも言えなければ None。"""
    v = str(v or "").strip()
    if v in KEYS:
        return v
    if not v:
        return None
    up = v.upper()
    # まず芸名そのもの（両方 Qwen/くえん を含むので、フルネーム一致を最優先）
    for k in KEYS:
        if v == mc.CHAR[k] or v == mc.TAG[k]:
            return k
    for k in KEYS:
        if mc.CHAR[k] in v:
            return k
    if "まっく" in v or "マック" in v or "MAC" in up or "关亡婆" in v or "M6" in up or "丸" in v or "ぬくみ" in v:
        return "maru3"
    if "PC" in up or "ロボ" in v or "アンカ" in v:
        return "robo"
    return None


def parse_to(v) -> str:
    """宛先 → "robo" | "maru3" | "both"（分からなければ both）。"""
    return who_of(v) or "both"


def clean_comment(t: str) -> str | None:
    t = guard.strip_latin(guard.clean_line(t, 40))
    if not t or guard.has_leak(t) or len(guard.norm(t)) < 2:
        return None
    return t


class Stopper:
    def __init__(self, work: Path):
        self.off = work / "manzai.off"
        self.flag = False

    def stopped(self) -> bool:
        return self.flag

    def paused(self) -> bool:
        return self.off.exists() or os.environ.get("MANZAI", "1") in ("0", "off", "false")


# ---------------------------------------------------------------------------- combo


def combo_path(work: Path) -> Path:
    return work / "manzai_combo.json"


def load_combo(work: Path) -> dict | None:
    try:
        c = json.loads(combo_path(work).read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    if c.get("boke") in KEYS and c.get("tsukkomi") == OTHER[c["boke"]] and c.get("combo_name"):
        return c
    return None


def save_combo(work: Path, combo: dict) -> None:
    p = combo_path(work)
    tmp = p.with_suffix(".tmp")
    tmp.write_text(json.dumps(combo, ensure_ascii=False, indent=2), encoding="utf-8")
    os.replace(tmp, p)


def fastest_ttft_tsukkomi(meas: dict) -> tuple[str, str]:
    """(boke, tsukkomi)。測れなかった台は遅い扱い。同点はロボがツッコミ。"""
    def t(k):
        m = meas.get(k) or {}
        return m.get("ttft_ms") if m.get("ok") and m.get("ttft_ms") is not None else 10**9
    tsk = "robo" if t("robo") <= t("maru3") else "maru3"
    return OTHER[tsk], tsk


def _name_ok(name: str) -> bool:
    n = guard.norm(name)
    return 2 <= len(n) <= 12 and not guard.has_leak(n) and not guard.latin_words(n) and "\n" not in name


def parse_decision(raw: str) -> dict | None:
    """{"combo_name":..., "boke":..., "tsukkomi":...} を取り出して key に直す。"""
    s = guard._THINK.sub("", raw or "")
    a, b = s.find("{"), s.rfind("}")
    if a < 0 or b <= a:
        return None
    try:
        obj = json.loads(s[a : b + 1])
    except ValueError:
        return None

    who = who_of

    name = str(obj.get("combo_name") or obj.get("コンビ名") or "").strip().strip("「」『』\"' ")
    boke, tsk = who(obj.get("boke") or obj.get("ボケ")), who(obj.get("tsukkomi") or obj.get("ツッコミ"))
    if boke and not tsk:
        tsk = OTHER[boke]
    if tsk and not boke:
        boke = OTHER[tsk]
    if not boke or boke == tsk or not _name_ok(name):
        return None
    return {"combo_name": name, "boke": boke, "tsukkomi": tsk}


def resolve_decision(d_robo: dict | None, d_maru3: dict | None, meas: dict) -> dict:
    """二人の答えから決定を作る。分担が一致すれば self_decide、だめなら最初の一言が速いほうがツッコミ。"""
    if d_robo and d_maru3 and (d_robo["boke"], d_robo["tsukkomi"]) == (d_maru3["boke"], d_maru3["tsukkomi"]):
        boke, tsk = d_robo["boke"], d_robo["tsukkomi"]
        same_name = guard.norm(d_robo["combo_name"]) == guard.norm(d_maru3["combo_name"])
        # 名前が割れたらツッコミ側の案（ボケが名付けるとボケる）
        name = d_robo["combo_name"] if same_name else (d_robo if tsk == "robo" else d_maru3)["combo_name"]
        return {"combo_name": name, "boke": boke, "tsukkomi": tsk, "decided_by": "self_decide",
                "name_agreed": same_name}
    boke, tsk = fastest_ttft_tsukkomi(meas)
    names = [d["combo_name"] for d in ((d_robo if tsk == "robo" else d_maru3), d_robo, d_maru3) if d]
    return {"combo_name": names[0] if names else "ふたりくえん", "boke": boke, "tsukkomi": tsk,
            "decided_by": "fallback_fastest_ttft", "name_agreed": False}


# ---------------------------------------------------------------------------- orchestrator


class Show:
    def __init__(self, args, brains: dict[str, Brain] | None = None, spool: Spool | None = None):
        self.a = args
        self.work = Path(args.work)
        self.brains = brains or {
            "robo": Brain("robo", args.robo_url, args.robo_model, "PC", args.timeout),
            "maru3": Brain("maru3", args.maru3_url, args.maru3_model, "关亡婆", args.timeout),
        }
        self.spool = spool or Spool(self.work)
        self.stop = Stopper(self.work)
        self.lines: list[tuple[str, str]] = []  # (key, text) 流した漫才の行
        self.down: set[str] = set()
        self.round = 0
        self.meas: dict = {}
        self.topics_used: list[str] = []
        self.last_seq: list[int] = []
        self.round_stats: dict = {}
        self.inflight: dict[int, tuple[str, str | None, str]] = {}
        # 第2段階の差し込み口（既定オフ）
        self.inject: InjectQueue | None = InjectQueue(self.work) if args.inject else None
        self.log_path = self.work / "manzai_loop.log.jsonl"
        self.voice = VoiceMap(args.voice_center_tps, args.voice_rate_gain, args.voice_hz_gain,
                              args.voice_rate_min, args.voice_rate_max, args.voice_hz_min, args.voice_hz_max,
                              on=not args.no_voice_map)
        self.voice_lines = 0

    def voice_map_on(self) -> bool:
        """MANZAI_VOICE_MAP=0 か <work>/manzai_voice_map.off で止まる（M1 側も同じスイッチを見る）。"""
        if not self.voice.on:
            return False
        if os.environ.get("MANZAI_VOICE_MAP", "1").strip().lower() in ("0", "off", "false", "no"):
            return False
        return not (self.work / "manzai_voice_map.off").exists()

    # -- logging
    def log(self, ev: str, **kw) -> None:
        kw.update(ev=ev, ts_ms=now_ms(), round=self.round)
        line = json.dumps(kw, ensure_ascii=False)
        print(line, flush=True)
        try:
            if self.log_path.exists() and self.log_path.stat().st_size > 2_000_000:
                self.log_path.replace(self.log_path.with_suffix(".old.jsonl"))
            with self.log_path.open("a", encoding="utf-8") as f:
                f.write(line + "\n")
        except OSError:
            pass

    # -- pacing: keep at most `ahead` lines un-aired in front of the air loop
    def _pace(self) -> None:
        while len(self.last_seq) > self.a.ahead and not self.stop.stopped():
            seq = self.last_seq[0]
            st = self.spool.wait_done(seq, self.a.air_timeout, self.stop)
            if st is None:
                self.log("air_timeout", seq=seq)
            self.last_seq.pop(0)

    def say_mc(self, text: str, topic: str = "", kind: str = "mc") -> int | None:
        if self.a.no_mc:
            return None
        self._pace()
        seq = self.spool.write(self.round, MC_SPEAKER, text, kind, "テンプレ台本", topic, "mc")
        self.last_seq.append(seq)
        self.log("mc", seq=seq, text=text, kind=kind)
        return seq

    def brain_for(self, k: str) -> tuple[Brain, bool]:
        """実際にしゃべらせる台（落ちていれば相方の台で代役）。"""
        if k in self.down and OTHER[k] not in self.down:
            return self.brains[OTHER[k]], True
        return self.brains[k], False

    def mark_down(self, k: str) -> None:
        if k not in self.down:
            self.down.add(k)
            self.log("brain_down", who=k)
            if OTHER[k] not in self.down:
                self.say_mc(mc.standin_start(k, OTHER[k]))

    def mark_up(self, k: str) -> None:
        if k in self.down:
            self.down.discard(k)
            self.log("brain_up", who=k)
            self.say_mc(mc.standin_end(k))

    # -- measurement
    def measure(self) -> dict:
        meas = {}
        for k in KEYS:
            m = self.brains[k].probe()
            meas[k] = m
            (self.mark_up if m.get("ok") else self.mark_down)(k)
        self.meas = meas
        self.log("measure", meas=meas)
        return meas

    # -- one LLM line
    def transcript(self, n: int) -> str:
        return "\n".join(f"{SPEAKER[k]}：{t}" for k, t in self.lines[-n:]) or "（まだ誰もしゃべっていない）"

    def prompt_for(self, k: str, role: str | None, topic: str, extra="") -> tuple[str, str]:
        ident = mc.identity_line(k, self.meas)
        system = persona(k) + ident + (ROLE_HINT[role] if role else "") + RULES
        partner = SPEAKER[OTHER[k]]
        extra = extra(k) if callable(extra) else extra
        user = (
            (extra + "\n\n" if extra else "")
            + ident + "\n"
            + f"相方は{partner}。お題は「{topic}」。\n直近のやりとり:\n{self.transcript(self.a.history)}\n\n"
            + f"{SPEAKER[k]}として、次のセリフを1行だけ。"
        )
        return system, user

    def gen_line(self, k: str, role: str | None, topic: str, extra="") -> dict | None:
        """生成→掃除→見張り。最大 retries 回やり直し。ダメなら None。"""
        recent = [t for _, t in self.lines]
        prev_other = next((t for kk, t in reversed(self.lines) if kk != k), None)
        last_latin = None
        for attempt in range(self.a.retries + 1):
            brain, standin = self.brain_for(k)
            system, user = self.prompt_for(k, role, topic, extra)
            try:
                r = brain.chat(system, user, max_tokens=self.a.max_tokens,
                               presence_penalty=self.a.presence_penalty)
            except LlmError as e:
                self.log("llm_error", who=k, machine=brain.label, err=str(e)[:120])
                if not standin:
                    self.mark_down(k)
                    if OTHER[k] in self.down:
                        return None
                    continue
                return None
            text = guard.clean_line(r["text"], self.a.max_chars)
            why = guard.reject_reason(text, recent, prev_other, who=k)
            if why:
                self.log("reject", who=k, why=why, text=text, attempt=attempt)
                if why == "latin":
                    last_latin = (text, brain, standin, r)
                continue
            return {"text": text, "brain": brain, "standin": standin, **r}
        # 英字だけが理由で全部ダメだったら、最後の案から英字を消して使う（消してもダメなら落とす）
        if last_latin:
            text, brain, standin, r = last_latin
            fixed = guard.strip_latin(text)
            why = guard.reject_reason(fixed, recent, prev_other, who=k)
            self.log("latin_strip", who=k, before=text, after=fixed, ok=why is None)
            if why is None:
                return {"text": fixed, "brain": brain, "standin": standin, **r}
        return None

    def gen_with_filler(self, k: str, role: str | None, topic: str, extra="") -> dict | None:
        """生成が長引いたら司会が実測の経過時間で場をつなぐ（1回まで）。"""
        box: dict = {}
        th = threading.Thread(target=lambda: box.setdefault("r", self.gen_line(k, role, topic, extra)), daemon=True)
        t0 = time.monotonic()
        th.start()
        th.join(self.a.filler_after)
        if th.is_alive() and not self.a.no_mc:
            self.say_mc(mc.thinking_filler(k, int((time.monotonic() - t0) * 1000)), topic)
        th.join()
        return box.get("r")

    def air_llm(self, k: str, role: str | None, topic: str, extra="") -> bool:
        r = self.gen_with_filler(k, role, topic, extra)
        if not r:
            return False
        brain = r["brain"]
        credit = f"{brain.model} {brain.label}" + (" 代役" if r["standin"] else "")
        self._pace()
        vo = self.voice.for_tps(r.get("tok_s")) if self.voice_map_on() else {}
        seq = self.spool.write(self.round, SPEAKER[k], r["text"], "llm", credit, topic, k, vo)
        self.last_seq.append(seq)
        self.inflight[seq] = (k, role, r["text"])
        st = self._stat(k)
        st["ttft"].append(r["ttft_ms"])
        if r["tok_s"]:
            st["tps"].append(r["tok_s"])
        st["seqs"].append(seq)
        self.log("line", seq=seq, who=k, machine=brain.label, standin=r["standin"], text=r["text"],
                 ttft_ms=r["ttft_ms"], gen_ms=r["gen_ms"], tok_s=r["tok_s"],
                 tok_s_src=r.get("tok_s_src", ""), **vo)
        self.lines.append((k, r["text"]))
        if vo:
            self.voice_lines += 1
            n = self.a.voice_note_every
            if n > 0 and self.voice_lines % n == 0:
                self.say_mc(mc.voice_note(k, r["tok_s"], vo, r["standin"]), topic)
        return True

    def reap_drops(self) -> list[tuple[str, str | None]]:
        """M1 側が落とした（禁止語・ファクトチェック・TTS拒否）行を見つけて、会話の記録から消す。
        戻り値は作り直す番 (key, role) の並び。"""
        self.spool.poll_acks()
        redo = []
        for seq in list(self.inflight):
            st = (self.spool.acks.get(seq) or {}).get("status")
            if st in ("aired", "skipped"):
                self.inflight.pop(seq)
            elif st == "dropped":
                k, role, text = self.inflight.pop(seq)
                self.lines = [(kk, t) for kk, t in self.lines if not (kk == k and t == text)]
                self.log("dropped", seq=seq, who=k, text=text,
                         reason=(self.spool.acks.get(seq) or {}).get("reason", ""))
                redo.append((k, role))
        return redo

    def _stat(self, k: str) -> dict:
        return self.round_stats.setdefault(k, {"ttft": [], "tps": [], "seqs": []})

    def _wrap_stats(self) -> dict:
        out: dict = {}
        for k in KEYS:
            s = self.round_stats.get(k)
            if not s:
                continue
            out[k] = {
                "ttft_ms": sum(s["ttft"]) / len(s["ttft"]) if s["ttft"] else None,
                "tok_s": sum(s["tps"]) / len(s["tps"]) if s["tps"] else None,
            }
        # 間 = 次の行の放送開始 - 前の行の放送終わり（aired の実測から）
        self.spool.poll_acks()
        aired = sorted(
            (a["aired_ts_ms"], a.get("dur_ms", 0))
            for seq in [q for s in self.round_stats.values() for q in s["seqs"]]
            if (a := self.spool.acks.get(seq)) and a.get("status") == "aired" and a.get("aired_ts_ms")
        )
        gaps = [b[0] - (a[0] + a[1]) for a, b in zip(aired, aired[1:]) if a[1] > 0]
        gaps = [g for g in gaps if 0 <= g < 60_000]
        if gaps:
            out["gap_ms"] = sum(gaps) / len(gaps)
        return out

    # -- opening: measure, MC reads numbers, LLMs decide
    def opening(self) -> dict:
        self.round = 0
        self.say_mc(mc.opening_intro())
        meas = self.measure()
        self.say_mc(mc.opening_measure_intro())
        for k in KEYS:
            self.say_mc(mc.measure_line(k, meas.get(k)))
        self.say_mc(mc.opening_handoff())
        topic = "コンビ名と、どっちがボケでどっちがツッコミか"

        def ctx(k: str) -> str:
            # 司会が測った数字を、どっちの数字か名指しで（あんた＝/相方＝）
            return mc.measurements_context(meas, k)

        for i in range(self.a.decide_lines):
            k = KEYS[i % 2]
            self.air_llm(k, None, topic,
                         extra=lambda kk: ctx(kk) + "\nこの数字も参考に、相方とコンビ名と分担を話し合って。")
        decisions = {}
        for k in KEYS:
            decisions[k] = self.ask_decision(k, ctx(k))
        combo = resolve_decision(decisions["robo"], decisions["maru3"], meas)
        combo.update(
            decided_at_ms=now_ms(),
            measurements=meas,
            measured_by="着替えぬくみ（司会）",
            proposals={k: decisions[k] for k in KEYS},
            transcript=[{"who": k, "text": t} for k, t in self.lines],
            robo={"name": mc.CHAR["robo"], "tag": mc.TAG["robo"], "pronoun": mc.PRONOUN["robo"], "drawn_as": "ロボアンカ",
                  "machine": "PC", "url": self.brains["robo"].url, "model": self.brains["robo"].model},
            maru3={"name": mc.CHAR["maru3"], "tag": mc.TAG["maru3"], "pronoun": mc.PRONOUN["maru3"], "drawn_as": "丸三つぬくみ",
                   "machine": "关亡婆", "url": self.brains["maru3"].url, "model": self.brains["maru3"].model},
            boke_name=mc.CHAR[combo["boke"]], tsukkomi_name=mc.CHAR[combo["tsukkomi"]],
        )
        save_combo(self.work, combo)
        self.log("combo", combo={k: combo[k] for k in ("combo_name", "boke", "tsukkomi", "decided_by")})
        self.say_mc(mc.combo_announce(combo), kind="llm")  # コンビ名はLLM由来 → 禁止語でも NICE_BOAT にしない
        return combo

    def ask_decision(self, k: str, ctx: str) -> dict | None:
        q = (
            f"{ctx}\n\nここまでの話し合い:\n{self.transcript(12)}\n\n"
            "話し合いの結論を、次のJSONだけで答えて。説明は不要。\n"
            + json.dumps({"combo_name": "コンビ名", "boke": f"{SPEAKER['robo']} か {SPEAKER['maru3']}",
                          "tsukkomi": f"{SPEAKER['robo']} か {SPEAKER['maru3']}"}, ensure_ascii=False)
        )
        for attempt in range(2):
            brain, _ = self.brain_for(k)
            try:
                r = brain.chat(persona(k) + mc.identity_line(k, self.meas) + "質問にはJSONだけで答える。", q, max_tokens=80, temperature=0.3,
                               presence_penalty=0.0)
            except LlmError as e:
                self.log("decision_error", who=k, err=str(e)[:120], attempt=attempt)
                continue
            d = parse_decision(r["text"])
            self.log("decision", who=k, raw=r["text"][:200], parsed=d, attempt=attempt)
            if d:
                return d
        return None

    # -- roles per round
    def roles_for_round(self, combo: dict | None) -> tuple[str, str]:
        mode = self.a.role_mode
        if mode == "self_decide" and combo:
            return combo["boke"], combo["tsukkomi"]
        if mode == "rotate":
            b = KEYS[(self.round + (0 if self.a.boke == "robo" else 1)) % 2]
            return b, OTHER[b]
        if mode == "fixed":
            return self.a.boke, OTHER[self.a.boke]
        return fastest_ttft_tsukkomi(self.meas)

    def draw_topic(self) -> str:
        pool = [t for t in TOPICS if t not in self.topics_used[-12:]] or TOPICS
        t = random.choice(pool)
        self.topics_used.append(t)
        return t

    def one_round(self, combo: dict | None) -> None:
        self.round += 1
        self.round_stats = {}
        if self.a.role_mode == "fastest_ttft_tsukkomi" or self.down or self.round % self.a.remeasure_every == 0:
            self.measure()
        boke, tsk = self.roles_for_round(combo)
        topic = self.draw_topic()
        self.say_mc(mc.round_intro(self.round, topic, boke, tsk), topic)
        # 第2段階の差し込み口（既定オフ）: 司会がコメントを拾って読み、計測結果と一緒に二人へ渡す。
        # コメントは外部由来の文字列なので、読み上げ行は kind=llm（禁止語でも NICE_BOAT にせず落とすだけ）。
        extra = ""
        comments = self.inject.pop_comments() if self.inject else []
        if comments:
            self.log("inject", comments=comments)
            for c in comments:
                self.say_mc(mc.comment_read(c), topic, kind="llm")
            extra = lambda kk: mc.mc_context(self.meas, comments, kk)  # noqa: E731
        start = len(self.lines)
        turns = [(boke, "boke") if i % 2 == 0 else (tsk, "tsukkomi") for i in range(self.a.lines_per_round)]
        redo_budget = self.a.drop_retries * len(turns)
        while turns:
            if self.stop.stopped() or self.stop.paused():
                break
            redo = self.reap_drops()[:max(redo_budget, 0)]
            redo_budget -= len(redo)
            turns = redo + turns
            k, role = turns.pop(0)
            if not self.air_llm(k, role, topic, extra):
                self.log("line_failed", who=k)
                if self.down >= set(KEYS):
                    break
            if guard.in_rut([t for _, t in self.lines[start:]]):
                self.log("rut", score=guard.rut_score([t for _, t in self.lines[start:]]))
                self.say_mc(mc.rut_break(), topic)
                break
            if not turns and redo_budget > 0 and not self.stop.stopped():
                # ラウンド最後の行が M1 で落とされていないか、放送の返事を待って確かめる
                for seq in list(self.inflight):
                    self.spool.wait_done(seq, self.a.air_timeout, self.stop)
                redo = self.reap_drops()[:redo_budget]
                redo_budget -= len(redo)
                turns = redo
        self.say_mc(mc.round_wrap(self.round, self._wrap_stats()), topic)
        # 次のお題に古い話を引きずらない
        self.lines = self.lines[-2:]

    def run(self, rounds: int | None = None) -> None:
        reset = self.work / "manzai_combo.reset"
        combo = None
        if self.a.role_mode == "self_decide":
            combo = None if (self.a.reset_combo or reset.exists()) else load_combo(self.work)
            if reset.exists():
                reset.unlink()
            if combo:
                self.measure()
            else:
                combo = self.opening()
        else:
            self.measure()
        done = 0
        while not self.stop.stopped() and (rounds is None or done < rounds):
            if self.stop.paused():
                time.sleep(2.0)
                continue
            if self.down >= set(KEYS):
                self.log("all_down")
                time.sleep(self.a.down_sleep)
                self.measure()
                continue
            self.one_round(combo)
            done += 1
        # 残りの行が流れ終わるまで待つ（テスト・単発実行用）
        while self.last_seq and not self.stop.stopped() and rounds is not None and self.a.drain:
            self.spool.wait_done(self.last_seq.pop(0), self.a.air_timeout, self.stop)


def build_args(argv=None):
    e = os.environ.get
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--work", required=True, help="mini_bunshinkyoku の --work と同じディレクトリ")
    p.add_argument("--robo-url", default=e("MANZAI_ROBO_URL", "http://192.168.50.121:8080/v1"))
    p.add_argument("--robo-model", default=e("MANZAI_ROBO_MODEL", "Qwen4-35B-A3B"))
    p.add_argument("--maru3-url", default=e("MANZAI_MARU3_URL", "http://192.168.50.185:8090/v1"))
    p.add_argument("--maru3-model", default=e("MANZAI_MARU3_MODEL", "Qwen4-35B-A3B"))
    p.add_argument("--robo-name", default=e("MANZAI_ROBO_NAME", "くえんPCふぉー"), help="PC 側の芸名（絵と声はロボアンカ）")
    p.add_argument("--robo-tag", default=e("MANZAI_ROBO_TAG", "PC"), help="PC 側の略称")
    p.add_argument("--robo-kana", default=e("MANZAI_ROBO_KANA", "くえんぴーしーふぉー"), help="PC 側の芸名の読み")
    p.add_argument("--maru3-name", default=e("MANZAI_MARU3_NAME", "Qwenまっく4"), help="关亡婆 側の芸名（絵と声は丸三つぬくみ）")
    p.add_argument("--maru3-tag", default=e("MANZAI_MARU3_TAG", "まっく"), help="关亡婆 側の略称")
    p.add_argument("--maru3-kana", default=e("MANZAI_MARU3_KANA", "くえんまっくふぉー"), help="关亡婆 側の芸名の読み")
    p.add_argument("--role-mode", default=e("MANZAI_ROLE_MODE", "self_decide"),
                   choices=["self_decide", "fastest_ttft_tsukkomi", "rotate", "fixed"])
    p.add_argument("--boke", default="robo", choices=list(KEYS), help="fixed/rotate の最初のボケ")
    p.add_argument("--reset-combo", action="store_true", help="manzai_combo.json を無視して決め直す")
    p.add_argument("--rounds", type=int, default=None, help="指定回数で終わる（既定: 延々）")
    p.add_argument("--lines-per-round", type=int, default=10)
    p.add_argument("--decide-lines", type=int, default=4)
    p.add_argument("--history", type=int, default=8, help="プロンプトに入れる直近の行数（PCの16K窓対策）")
    p.add_argument("--max-tokens", type=int, default=80)
    p.add_argument("--max-chars", type=int, default=60)
    p.add_argument("--presence-penalty", type=float, default=0.3)
    p.add_argument("--retries", type=int, default=2)
    p.add_argument("--drop-retries", type=int, default=1,
                   help="M1 側で落とされた行（禁止語など）を1ラウンドで作り直す回数の目安（行数あたり）")
    p.add_argument("--ahead", type=int, default=2, help="未放送の行をいくつまで先に積むか")
    p.add_argument("--air-timeout", type=float, default=60.0)
    p.add_argument("--filler-after", type=float, default=6.0)
    p.add_argument("--remeasure-every", type=int, default=5)
    p.add_argument("--timeout", type=float, default=25.0)
    p.add_argument("--down-sleep", type=float, default=30.0)
    p.add_argument("--no-mc", action="store_true")
    # 書き出しの速さ → 声（その行の tok/s。llama.cpp の timings.predicted_per_second 優先）
    p.add_argument("--no-voice-map", action="store_true",
                   default=e("MANZAI_VOICE_MAP", "1").strip().lower() in ("0", "off", "false", "no"),
                   help="tok/s で声の速さ・高さを変えない（<work>/manzai_voice_map.off でも止まる）")
    p.add_argument("--voice-center-tps", type=float, default=float(e("MANZAI_VOICE_CENTER_TPS", "33")),
                   help="この tok/s で倍率 1.0（実測 关亡婆≈42、PC≈26〜30 の間）")
    p.add_argument("--voice-rate-gain", type=float, default=float(e("MANZAI_VOICE_RATE_GAIN", "0.6")))
    p.add_argument("--voice-hz-gain", type=float, default=float(e("MANZAI_VOICE_HZ_GAIN", "0.4")))
    p.add_argument("--voice-rate-min", type=float, default=float(e("MANZAI_VOICE_RATE_MIN", "0.8")))
    p.add_argument("--voice-rate-max", type=float, default=float(e("MANZAI_VOICE_RATE_MAX", "1.3")))
    p.add_argument("--voice-hz-min", type=float, default=float(e("MANZAI_VOICE_HZ_MIN", "0.85")))
    p.add_argument("--voice-hz-max", type=float, default=float(e("MANZAI_VOICE_HZ_MAX", "1.2")))
    p.add_argument("--voice-note-every", type=int, default=int(e("MANZAI_VOICE_NOTE_EVERY", "6")),
                   help="漫才の行 N 本ごとに司会が声の速さに触れる（0 で言わない）")
    p.add_argument("--inject", action="store_true", default=e("MANZAI_INJECT", "0") in ("1", "on", "true"),
                   help="第2段階用: <work>/manzai_inject/ の視聴者コメントを司会が拾う（既定オフ）")
    p.add_argument("--drain", action="store_true", help="--rounds 指定時、最後の行の放送を待って終わる")
    a = p.parse_args(argv)
    if a.remeasure_every < 1:
        a.remeasure_every = 1
    for n in (a.robo_name, a.maru3_name):
        if "ロボ" in n or "ぬくみ" in n or "司会" in n:
            p.error(f"芸名 {n} に ロボ/ぬくみ/司会 は入れられない（M1 の古い名前判定に引っかかる）")
    if a.robo_name == a.maru3_name:
        p.error("二人の芸名が同じ")
    return a


def apply_cast(a) -> None:
    mc.configure({"robo": a.robo_name, "maru3": a.maru3_name},
                 {"robo": a.robo_tag, "maru3": a.maru3_tag},
                 {"robo": a.robo_kana, "maru3": a.maru3_kana})
    for n in (a.robo_name, a.maru3_name, a.robo_tag, a.maru3_tag):
        guard.allow_latin_in(n)
    guard.add_speaker_names(a.robo_name, a.maru3_name, a.robo_tag, a.maru3_tag)


def main(argv=None) -> int:
    a = build_args(argv)
    work = Path(a.work)
    if not work.is_dir():
        print(f"--work {work} がありません", file=sys.stderr)
        return 2
    apply_cast(a)
    show = Show(a)
    try:
        show.run(a.rounds)
    except KeyboardInterrupt:
        show.stop.flag = True
    return 0


if __name__ == "__main__":
    sys.exit(main())
