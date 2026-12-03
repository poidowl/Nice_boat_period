#!/usr/bin/env python3
"""関亡婆がデ量に中国語で LLM の使い道を掘り下げて尋ね、そのやり取りをロボアンカの台詞にする。

デ量の応答は約3分かかるため、直接 HTTP ではなくスプレッドシートのキューを使う。
1 段ごとに 1 行をタブに積み、sheet_relay が「済」にした行を次の tick で回収する。
段は ROUNDS 回の 問→答 の往復と、最後の セリフおこし:

  asking_N     関亡婆の質問（中国語）。2 回目以降は直前までの問答を読んで、一つ深く掘る
  answering_N  デ量の回答（中国語・長めに語らせる）
  translating  関亡婆が、デ量の回答を ロボアンカの日本語の台詞にする（セリフおこし）

完了して安全な日本語が取れたときだけ work/shelf/interview_<時刻>.txt として書く。
ローカル状態が idle に戻っていても、シート上の未完了の連鎖は次の tick で再開する。
応答が「済」にならない、空、中国語の混ざった翻訳は、同じ段をやり直す。完了扱いにしない。
中国語は work の外に出さない。放送に出るのは日本語の行だけ。
"""
from __future__ import annotations

import argparse
import datetime as _dt
import json
import os
import re
import sys
import time
import urllib.error
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from deryou_kritik import (  # noqa: E402
    DEFAULT_SHEET_ID,
    WRITER_TAG,
    SheetsClient,
    col_letter,
    detect_cjk_hangul_leaks,
    discover_google_cred,
    fetch_google_access_token,
    has_simplified_cn_char,
    strip_think,
)

DEFAULT_TAB = "GrokBuildはチャランポラン"
DEFAULT_SHEETS_API_BASE = "https://sheets.googleapis.com"
INTERVIEW_INTERVAL_SEC = 3600
STAGE_STALE_SEC = 1200
STATE_NAME = ".deryou_interview_pipeline.json"
MAX_JA_LINE_CHARS = 40
MAX_LINES = 12
MAX_ANSWER_LINES = 8
ROUNDS = 3
REQUIRED_COLS = ("REQUEST", "状態", "SYSTEM", "答え（content）")

INTERVIEW_TOPIC = (
    "【テーマ】LLM（大規模言語モデル）をどう使うのか。"
    "思いつく用途を具体的に、徹底的に掘り下げて語ってほしい。"
)

SYSTEM_ASK_ZH = (
    "你是深夜直播「文心局」的采访者关亡婆。主题是：大语言模型（LLM）还能用来做什么。"
    "如果下面没有问答记录，就提出关于LLM使用方法的第一个具体问题。"
    "如果有问答记录，就针对总导演德量最后的回答，挖掘一个更深的问题"
    "（细节、理由、限制或具体例子），不要重复之前的问题，不要问刚才的播出。"
    "只提一个问题，以「问：」开头。不要寒暄，不要解释。"
)
SYSTEM_ANSWER_ZH = (
    "你是总导演デ量。用中文详细、滔滔不绝地回答关亡婆的问题，可以分成多行，尽量讲透。"
    "每行以「答：」开头，每行不超过120个字。不要寒暄。"
)
SYSTEM_TRANSLATE_JA = (
    "あなたは関亡婆。以下は総導演デ量の中国語の回答である。"
    "これをロボアンカの台詞として日本語に起こす（セリフおこし）。"
    "一行ずつ「ロボアンカ：」で始め、40字以内にする。"
    "一人称は「私」か省く。中国語の文字は一字も残さない。説明は書かない。"
)

STAGE_ORDER: tuple[str, ...] = tuple(
    [name for r in range(1, ROUNDS + 1) for name in (f"asking_{r}", f"answering_{r}")]
    + ["translating"]
)

_KIND_SPEC = {
    "asking": (SYSTEM_ASK_ZH, "问", 1),
    "answering": (SYSTEM_ANSWER_ZH, "答", MAX_ANSWER_LINES),
    "translating": (SYSTEM_TRANSLATE_JA, "ロボアンカ", MAX_LINES),
}


def _kind(stage: str) -> str:
    return stage.split("_", 1)[0]


def _pick_lines(raw: str, prefix: str, limit: int = 3) -> list[str]:
    cleaned = strip_think(raw)
    out = []
    for ln in cleaned.splitlines():
        s = ln.strip()
        if s.startswith(prefix):
            body = s[len(prefix):].strip(" ：:")
            if body:
                out.append(body)
    return out[:limit]


def _is_safe_ja(line: str) -> bool:
    if not line or len(line) > MAX_JA_LINE_CHARS:
        return False
    if has_simplified_cn_char(line):
        return False
    if detect_cjk_hangul_leaks(line):
        return False
    if re.search(r"<\/?think|deryou_zh|recent_air|viewer_comment|■■■", line, re.IGNORECASE):
        return False
    return bool(re.search(r"[\u3040-\u30ff\u4e00-\u9fff]", line))


def _empty_state() -> dict:
    return {
        "stage": "idle",
        "row": None,
        "since": 0.0,
        "last_done": 0.0,
        "transcript": [],
        "finished_bench": "",
    }


def _load_state(path: Path) -> dict:
    if not path.exists():
        return _empty_state()
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return _empty_state()
    base = _empty_state()
    base.update({k: v for k, v in data.items() if k in base})
    return base


def _save_state(path: Path, state: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".json.tmp")
    tmp.write_text(json.dumps(state, ensure_ascii=False, indent=2), encoding="utf-8")
    tmp.replace(path)


def _due(state: dict, now: float) -> bool:
    return now - float(state.get("last_done", 0.0) or 0.0) >= INTERVIEW_INTERVAL_SEC


def _header_map(sheet, tab: str) -> dict[str, int]:
    rows = sheet.get_values(f"'{tab}'!1:1")
    headers = rows[0] if rows else []
    return {str(name).strip(): idx for idx, name in enumerate(headers)}


def _build_row(hmap: dict[str, int], request_text: str, system_zh: str, now: float, bench: str) -> list[str]:
    row = [""] * (max(hmap.values()) + 1)
    stamp = _dt.datetime.fromtimestamp(now).strftime("%Y-%m-%d %H:%M:%S")
    values = {
        "REQUEST": request_text,
        "SYSTEM": system_zh,
        "状態": "ごー",
        "日時（JST）": stamp,
        "bench": bench,
        "書いた人": WRITER_TAG,
        "考える": "none",
        "frequency_penalty": "0.4",
    }
    for name, val in values.items():
        if name in hmap:
            row[hmap[name]] = val
    return row


def _request_for(stage: str, transcript: list[str]) -> str:
    kind = _kind(stage)
    if kind == "asking":
        if not transcript:
            return INTERVIEW_TOPIC
        return "【これまでの問答】\n" + "\n".join(transcript)
    if kind == "answering":
        return transcript[-1]
    return "\n".join(ln for ln in transcript if ln.startswith("答："))


def _enqueue(state: dict, now: float, sheet, tab: str, hmap: dict[str, int], stage: str, transcript: list[str]) -> dict:
    system_zh = _KIND_SPEC[_kind(stage)][0]
    bench = f"interview_{stage}_{int(now)}"
    row_num = sheet.append_row(tab, _build_row(hmap, _request_for(stage, transcript), system_zh, now, bench))
    return {
        "stage": stage,
        "row": row_num,
        "since": now,
        "last_done": state.get("last_done", 0.0),
        "transcript": transcript,
        "finished_bench": state.get("finished_bench", ""),
    }


_BENCH_RE = re.compile(r"^interview_(asking|answering|translating)(?:_(\d+))?_(\d+)$")


def _stage_of_bench(bench: str) -> str | None:
    m = _BENCH_RE.match(bench.strip())
    if not m:
        return None
    kind, rnd = m.group(1), m.group(2)
    return f"{kind}_{rnd}" if rnd else kind


def _bench_time(bench: str) -> float:
    m = re.search(r"_(\d+)$", bench.strip())
    return float(m.group(1)) if m else 0.0


def _interview_rows(sheet, tab: str, hmap: dict[str, int]) -> list[tuple[int, dict[str, str]]]:
    last = col_letter(max(hmap.values()))
    vals = sheet.get_values(f"'{tab}'!A2:{last}")
    out = []
    for offset, cells in enumerate(vals):
        rec = {name: (str(cells[i]).strip() if i < len(cells) else "") for name, i in hmap.items()}
        if _stage_of_bench(rec.get("bench", "")):
            out.append((offset + 2, rec))
    return out


def _chains(rows: list[tuple[int, dict[str, str]]]) -> list[list[tuple[int, str, dict[str, str]]]]:
    chains: list[list[tuple[int, str, dict[str, str]]]] = []
    cur: list[tuple[int, str, dict[str, str]]] = []
    for row_num, rec in rows:
        stage = _stage_of_bench(rec.get("bench", ""))
        if not stage:
            continue
        if stage in ("asking_1", "asking") and cur:
            chains.append(cur)
            cur = []
        cur.append((row_num, stage, rec))
    if cur:
        chains.append(cur)
    return chains


def _transcript_from_chain(chain: list[tuple[int, str, dict[str, str]]]) -> list[str]:
    out: list[str] = []
    for _row, stage, rec in chain:
        if rec.get("状態") != "済":
            continue
        kind = _kind(stage)
        if kind not in _KIND_SPEC or kind == "translating":
            continue
        _system, prefix, limit = _KIND_SPEC[kind]
        lines = _pick_lines(rec.get("答え（content）", ""), prefix, limit)
        if kind == "asking":
            if lines:
                out.append(f"问：{lines[0]}")
        else:
            out.extend(f"答：{x}" for x in lines)
    return out


def _finish_ok(now: float, bench: str) -> dict:
    done = _empty_state()
    done["last_done"] = now
    done["finished_bench"] = bench
    return done


def _resume_chain(state: dict, now: float, sheet, tab: str, hmap: dict[str, int], chain):
    row_num, stage, rec = chain[-1]
    status = rec.get("状態", "")
    bench = rec.get("bench", "")
    since = _bench_time(bench) or float(state.get("since", 0.0) or now)
    if stage == "translating" and status == "済" and state.get("finished_bench") == bench:
        return None

    if status == "済":
        kind = _kind(stage)
        if kind not in _KIND_SPEC:
            return None
        _system, prefix, limit = _KIND_SPEC[kind]
        picked = _pick_lines(rec.get("答え（content）", ""), prefix, limit)
        if not picked:
            return _enqueue(state, now, sheet, tab, hmap, stage, _transcript_from_chain(chain[:-1])), [], f"{stage}_empty_retry"
        if kind == "translating":
            shelf = [ln for ln in picked if _is_safe_ja(ln)][:MAX_LINES]
            if not shelf:
                return _enqueue(state, now, sheet, tab, hmap, "translating", _transcript_from_chain(chain)), [], "translating_unsafe_retry"
            return _finish_ok(now, bench), shelf, "done"
        transcript = _transcript_from_chain(chain)
        if stage in STAGE_ORDER and stage != STAGE_ORDER[-1]:
            nxt = STAGE_ORDER[STAGE_ORDER.index(stage) + 1]
        elif stage == "asking":
            nxt = "answering"
        elif stage == "answering":
            nxt = "translating"
        else:
            return None
        return _enqueue(state, now, sheet, tab, hmap, nxt, transcript), [], f"{stage}_done"

    if status == "エラー" or now - since >= STAGE_STALE_SEC:
        return _enqueue(state, now, sheet, tab, hmap, stage, _transcript_from_chain(chain[:-1])), [], f"{stage}_retry"

    waiting = {
        "stage": stage,
        "row": row_num,
        "since": since,
        "last_done": state.get("last_done", 0.0),
        "transcript": _transcript_from_chain(chain[:-1]),
        "finished_bench": state.get("finished_bench", ""),
    }
    return waiting, [], f"waiting_{status or 'empty'}"


def step(
    state: dict,
    now: float,
    sheet,
    tab: str,
    due: bool,
) -> tuple[dict, list[str], str]:
    hmap = _header_map(sheet, tab)
    missing = [c for c in REQUIRED_COLS if c not in hmap]
    if missing:
        return state, [], "missing_cols:" + ",".join(missing)

    chain = _chains(_interview_rows(sheet, tab, hmap))
    if chain:
        resumed = _resume_chain(state, now, sheet, tab, hmap, chain[-1])
        if resumed is not None:
            return resumed

    if not due:
        return state, [], "idle"
    return _enqueue(state, now, sheet, tab, hmap, STAGE_ORDER[0], []), [], "asked"


def write_shelf_file(shelf_dir: Path, lines: list[str], now: _dt.datetime) -> Path | None:
    if not lines:
        return None
    shelf_dir.mkdir(parents=True, exist_ok=True)
    stamp = now.strftime("%Y%m%d_%H%M%S")
    path = shelf_dir / f"interview_{stamp}.txt"
    body = "\n".join(f"ロボアンカ：{ln}" for ln in lines) + "\n"
    tmp = path.with_suffix(".txt.tmp")
    tmp.write_text(body, encoding="utf-8")
    tmp.replace(path)
    return path


def _make_sheet(sheet_id: str, sa_path: str | None, api_base: str) -> SheetsClient | None:
    found = discover_google_cred(sa_path or None, allow_home_scan=True)
    if not found:
        return None
    kind, cred = found
    token = fetch_google_access_token(kind, cred)
    return SheetsClient(api_base, token, sheet_id)


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="関亡婆 → デ量 中国語インタビュー（スプレッドシートキュー）→ ロボアンカ台本")
    ap.add_argument("--work", type=Path)
    ap.add_argument("--tab", default=os.environ.get("MINI_INTERVIEW_TAB", DEFAULT_TAB))
    ap.add_argument("--sheet-id", default=os.environ.get("MINI_INTERVIEW_SHEET_ID", DEFAULT_SHEET_ID))
    ap.add_argument("--sheets-api-base", default=os.environ.get("MINI_SHEETS_API_BASE", DEFAULT_SHEETS_API_BASE))
    ap.add_argument("--force", action="store_true", help="間隔を無視して次の段を始める")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args(argv)

    if args.self_test:
        return _self_test()

    if args.work is None:
        ap.error("--work is required unless --self-test")

    state_path = args.work / STATE_NAME
    now = time.time()
    state = _load_state(state_path)
    due = args.force or _due(state, now)

    sheet = _make_sheet(args.sheet_id, os.environ.get("MINI_GOOGLE_SA_JSON", "").strip(), args.sheets_api_base)
    if sheet is None:
        print("interview: no_google_cred", file=sys.stderr)
        return 1

    try:
        new_state, lines, msg = step(state, now, sheet, args.tab, due)
    except (OSError, urllib.error.URLError, ValueError, RuntimeError) as exc:
        print(f"interview: {type(exc).__name__}: {exc}", file=sys.stderr)
        return 1

    _save_state(state_path, new_state)
    path = write_shelf_file(args.work / "shelf", lines, _dt.datetime.now())
    if msg != "idle":
        print(f"interview: {msg}")
    if path:
        print(f"interview: wrote {path}")
    return 0


class _FakeSheet:
    def __init__(self, headers: list[str]) -> None:
        self.headers = headers
        self.rows: dict[int, list[str]] = {}
        self.next_row = 2

    def get_values(self, range_a1: str) -> list[list[str]]:
        if "!1:1" in range_a1:
            return [list(self.headers)]
        if re.search(r"!A2:", range_a1):
            if not self.rows:
                return []
            width = len(self.headers)
            out = []
            for r in range(2, max(self.rows) + 1):
                cells = list(self.rows.get(r, []))
                if len(cells) < width:
                    cells.extend([""] * (width - len(cells)))
                out.append(cells)
            return out
        m = re.search(r"!A(\d+):", range_a1)
        if not m:
            return []
        r = int(m.group(1))
        return [list(self.rows[r])] if r in self.rows else []

    def append_row(self, tab: str, row: list[str]) -> int:
        r = self.next_row
        self.rows[r] = row
        self.next_row += 1
        return r

    def set_cell(self, row_num: int, name: str, value: str) -> None:
        idx = self.headers.index(name)
        cells = self.rows[row_num]
        if len(cells) <= idx:
            cells.extend([""] * (idx + 1 - len(cells)))
        cells[idx] = value


def _finish(sheet, row_num: int, content: str) -> None:
    sheet.set_cell(row_num, "状態", "済")
    sheet.set_cell(row_num, "答え（content）", content)


def _self_test() -> int:
    assert _is_safe_ja("ロボアンカ、ちょっと待ってください")
    assert not _is_safe_ja("这是中文的句子")
    assert not _is_safe_ja("")
    assert not _is_safe_ja("■■■です")
    assert not _is_safe_ja("x" * (MAX_JA_LINE_CHARS + 1))
    raw = "<think>内部</think>\n答：一个\n答：两个\n"
    assert _pick_lines(raw, "答") == ["一个", "两个"]
    assert _pick_lines("答：a\n答：b\n答：c\n答：d", "答", 2) == ["a", "b"]
    assert _pick_lines("ロボアンカ：テストです\n他", "ロボアンカ") == ["テストです"]
    assert len(STAGE_ORDER) == ROUNDS * 2 + 1 and STAGE_ORDER[-1] == "translating"

    headers = ["REQUEST", "日時（JST）", "bench", "書いた人", "状態", "SYSTEM", "答え（content）", "考える"]
    sheet = _FakeSheet(headers)
    state = _empty_state()
    now = 10_000.0

    state, lines, msg = step(state, now, sheet, "タブ", True)
    assert msg == "asked" and lines == [] and state["stage"] == "asking_1" and state["row"] == 2
    assert sheet.rows[2][headers.index("状態")] == "ごー"
    assert sheet.rows[2][headers.index("REQUEST")] == INTERVIEW_TOPIC

    state, lines, msg = step(state, now + 5, sheet, "タブ", True)
    assert msg == "waiting_ごー" and state["stage"] == "asking_1"

    _finish(sheet, 2, "问：一")
    state, lines, msg = step(state, now + 200, sheet, "タブ", True)
    assert msg == "asking_1_done" and state["stage"] == "answering_1" and state["row"] == 3
    assert sheet.rows[3][headers.index("REQUEST")] == "问：一"

    _finish(sheet, 3, "答：甲\n答：乙")
    state, lines, msg = step(state, now + 400, sheet, "タブ", True)
    assert msg == "answering_1_done" and state["stage"] == "asking_2" and state["row"] == 4
    req2 = sheet.rows[4][headers.index("REQUEST")]
    assert "【これまでの問答】" in req2 and "问：一" in req2 and "答：甲" in req2

    _finish(sheet, 4, "问：二")
    state, lines, msg = step(state, now + 600, sheet, "タブ", True)
    assert msg == "asking_2_done" and state["stage"] == "answering_2" and state["row"] == 5

    _finish(sheet, 5, "答：丙")
    state, lines, msg = step(state, now + 800, sheet, "タブ", True)
    assert msg == "answering_2_done" and state["stage"] == "asking_3" and state["row"] == 6

    _finish(sheet, 6, "问：三")
    state, lines, msg = step(state, now + 1000, sheet, "タブ", True)
    assert msg == "asking_3_done" and state["stage"] == "answering_3" and state["row"] == 7

    _finish(sheet, 7, "答：丁")
    state, lines, msg = step(state, now + 1200, sheet, "タブ", True)
    assert msg == "answering_3_done" and state["stage"] == "translating" and state["row"] == 8
    req_tr = sheet.rows[8][headers.index("REQUEST")]
    assert req_tr == "答：甲\n答：乙\n答：丙\n答：丁"
    assert sheet.rows[8][headers.index("SYSTEM")] == SYSTEM_TRANSLATE_JA

    _finish(sheet, 8, "ロボアンカ：テストです\n■■■\n这是中文")
    state, lines, msg = step(state, now + 1400, sheet, "タブ", True)
    assert msg == "done" and lines == ["テストです"]
    assert state["stage"] == "idle" and state["last_done"] == now + 1400
    finished_bench = state["finished_bench"]
    assert finished_bench.startswith("interview_translating_")
    parked = _empty_state()
    parked["last_done"] = now + 1400
    parked["finished_bench"] = finished_bench
    state, lines, msg = step(parked, now + 1500, sheet, "タブ", False)
    assert msg == "idle" and lines == []

    hmap = {name: i for i, name in enumerate(headers)}
    stale_sheet = _FakeSheet(headers)
    stale_sheet.rows[2] = _build_row(hmap, INTERVIEW_TOPIC, SYSTEM_ASK_ZH, now, f"interview_asking_1_{int(now)}")
    stale_sheet.next_row = 3
    state, lines, msg = step(_empty_state(), now + STAGE_STALE_SEC + 1, stale_sheet, "タブ", False)
    assert msg == "asking_1_retry" and state["stage"] == "asking_1" and lines == [] and state["row"] != 2

    lost_sheet = _FakeSheet(headers)
    lost_sheet.rows[2] = _build_row(hmap, INTERVIEW_TOPIC, SYSTEM_ASK_ZH, now, f"interview_asking_1_{int(now)}")
    lost_sheet.next_row = 3
    _finish(lost_sheet, 2, "问：掘る")
    lost = _empty_state()
    lost["last_done"] = now
    state, lines, msg = step(lost, now + 10, lost_sheet, "タブ", False)
    assert msg == "asking_1_done" and lines == [] and state["stage"] == "answering_1"
    assert lost_sheet.rows[state["row"]][hmap["REQUEST"]] == "问：掘る"

    assert not _is_safe_ja("这は駄目です")
    bad = _FakeSheet(headers)
    bad.rows[2] = _build_row(hmap, "答：甲", SYSTEM_TRANSLATE_JA, now, f"interview_translating_{int(now)}")
    bad.next_row = 3
    _finish(bad, 2, "ロボアンカ：这は駄目です")
    state, lines, msg = step(_empty_state(), now + 10, bad, "タブ", False)
    assert msg == "translating_unsafe_retry" and lines == [] and state["stage"] == "translating"

    assert not _due({"last_done": now}, now + 10)
    assert _due({"last_done": now}, now + INTERVIEW_INTERVAL_SEC)

    import tempfile

    with tempfile.TemporaryDirectory() as td:
        p = write_shelf_file(Path(td) / "shelf", ["テストです"], _dt.datetime(2026, 12, 2, 15, 30, 0))
        assert p is not None and p.read_text(encoding="utf-8") == "ロボアンカ：テストです\n"
        assert write_shelf_file(Path(td) / "shelf", [], _dt.datetime.now()) is None
        sp = Path(td) / "state.json"
        _save_state(sp, {"stage": "asking_2", "row": 7, "since": 1.0, "last_done": 0.0, "transcript": ["问：x"]})
        loaded = _load_state(sp)
        assert loaded["row"] == 7 and loaded["transcript"] == ["问：x"]
    print("DERYOU_INTERVIEW_SELF_TEST_OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
