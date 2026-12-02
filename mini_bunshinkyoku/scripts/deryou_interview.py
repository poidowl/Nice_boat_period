#!/usr/bin/env python3
"""関亡婆がデ量に中国語で LLM の使い道を掘り下げて尋ね、そのやり取りをロボアンカの台詞にする。

デ量の応答は約3分かかるため、直接 HTTP ではなくスプレッドシートのキューを使う。
1 段ごとに 1 行をタブに積み、sheet_relay が「済」にした行を次の tick で回収する。
段は ROUNDS 回の 問→答 の往復と、最後の セリフおこし:

  asking_N     関亡婆の質問（中国語）。2 回目以降は直前までの問答を読んで、一つ深く掘る
  answering_N  デ量の回答（中国語・長めに語らせる）
  translating  関亡婆が、デ量の回答を ロボアンカの日本語の台詞にする（セリフおこし）

完了したら work/shelf/interview_<時刻>.txt として書く。以降の放送は既存の fuse 検品を通る。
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
    return {"stage": "idle", "row": None, "since": 0.0, "last_done": 0.0, "transcript": []}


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


def _read_row(sheet, tab: str, row_num: int, hmap: dict[str, int]) -> dict[str, str]:
    last = col_letter(max(hmap.values()))
    vals = sheet.get_values(f"'{tab}'!A{row_num}:{last}{row_num}")
    cells = vals[0] if vals else []
    return {name: (str(cells[i]).strip() if i < len(cells) else "") for name, i in hmap.items()}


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
    }


def _reset(state: dict, now: float) -> dict:
    return {"stage": "idle", "row": None, "since": 0.0, "last_done": now, "transcript": []}


def step(
    state: dict,
    now: float,
    sheet,
    tab: str,
    due: bool,
) -> tuple[dict, list[str], str]:
    stage = state.get("stage", "idle")
    hmap = _header_map(sheet, tab)
    missing = [c for c in REQUIRED_COLS if c not in hmap]
    if missing:
        return state, [], "missing_cols:" + ",".join(missing)

    if stage == "idle":
        if not due:
            return state, [], "idle"
        return _enqueue(state, now, sheet, tab, hmap, STAGE_ORDER[0], []), [], "asked"

    if stage not in STAGE_ORDER:
        return _reset(state, now), [], f"unknown_stage_reset:{stage}"

    row = _read_row(sheet, tab, int(state["row"]), hmap)
    row_state = row.get("状態", "")
    if row_state != "済":
        if now - float(state.get("since", 0.0)) >= STAGE_STALE_SEC:
            return _reset(state, now), [], f"{stage}_stale_reset"
        return state, [], f"waiting_{row_state or 'empty'}"

    kind = _kind(stage)
    _, prefix, limit = _KIND_SPEC[kind]
    lines = _pick_lines(row.get("答え（content）", ""), prefix, limit)
    if not lines:
        return _reset(state, now), [], f"{stage}_empty"

    if kind == "translating":
        shelf = [ln for ln in lines if _is_safe_ja(ln)][:MAX_LINES]
        return _reset(state, now), shelf, "done"

    transcript = list(state.get("transcript", []))
    if kind == "asking":
        transcript.append(f"问：{lines[0]}")
    else:
        transcript.extend(f"答：{x}" for x in lines)

    next_stage = STAGE_ORDER[STAGE_ORDER.index(stage) + 1]
    return _enqueue(state, now, sheet, tab, hmap, next_stage, transcript), [], f"{stage}_done"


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
    if state.get("stage", "idle") == "idle" and not due:
        return 0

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

    sheet.set_cell(2, "状態", "送信中")
    state = {"stage": "asking_1", "row": 2, "since": now, "last_done": 0.0, "transcript": []}
    state, lines, msg = step(state, now + STAGE_STALE_SEC + 1, sheet, "タブ", True)
    assert msg == "asking_1_stale_reset" and state["stage"] == "idle"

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
