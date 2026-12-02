#!/usr/bin/env python3
"""関亡婆がデ量に中国語でインタビューし、その答えを日本語にしてロボアンカの棚台本に置く。

デ量の応答は約3分かかるため、直接 HTTP ではなくスプレッドシートのキューを使う。
1 段ごとに 1 行をタブに積み、sheet_relay が「済」にした行を次の tick で回収する:

  asking      関亡婆の質問三つ（中国語）       ← 播出記録を REQUEST に入れる
  answering   デ量の回答（中国語）             ← 質問を REQUEST に入れる
  translating 日本語のロボアンカ台詞            ← 回答を REQUEST に入れる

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
    read_tail_jsonl,
    strip_think,
)

DEFAULT_TAB = "GrokBuildはチャランポラン"
DEFAULT_SHEETS_API_BASE = "https://sheets.googleapis.com"
INTERVIEW_INTERVAL_SEC = 3600
STAGE_STALE_SEC = 1200
STATE_NAME = ".deryou_interview_pipeline.json"
MAX_JA_LINE_CHARS = 40
MAX_LINES = 4
AIR_LOG_TAIL = 12
REQUIRED_COLS = ("REQUEST", "状態", "SYSTEM", "答え（content）")

SYSTEM_ASK_ZH = (
    "你是深夜直播「文心局」的采访者关亡婆。根据下面的播出记录，"
    "用中文向总导演デ量提出三个具体的问题，关于刚才的播出。"
    "每个问题一行，以「问：」开头。不要寒暄，不要解释。"
)
SYSTEM_ANSWER_ZH = (
    "你是总导演デ量。用中文回答关亡婆的三个问题。"
    "每个回答一行，以「答：」开头，每行不超过60个字。不要寒暄。"
)
SYSTEM_TRANSLATE_JA = (
    "次の中国語の回答を、ロボアンカの台詞として日本語に訳す。"
    "一行ずつ「ロボアンカ：」で始め、40字以内の日本語にする。"
    "一人称は「私」か省く。中国語の文字は一字も残さない。説明は書かない。"
)

# (段の名前, デ量に渡す SYSTEM, 出力の行頭, 次段に渡すときの行頭)
STAGES = (
    ("asking", SYSTEM_ASK_ZH, "问"),
    ("answering", SYSTEM_ANSWER_ZH, "答"),
    ("translating", SYSTEM_TRANSLATE_JA, "ロボアンカ"),
)


def _recent_air_lines(work_dir: Path) -> list[str]:
    items = read_tail_jsonl(work_dir / "air_log.jsonl")[-AIR_LOG_TAIL:]
    out = []
    for it in items:
        sub = str(it.get("subtitle", "")).replace("\n", " ").strip()
        spk = str(it.get("speaker", "")).strip()
        if sub:
            out.append(f"{spk}：{sub}")
    return out


def _pick_lines(raw: str, prefix: str) -> list[str]:
    cleaned = strip_think(raw)
    out = []
    for ln in cleaned.splitlines():
        s = ln.strip()
        if s.startswith(prefix):
            body = s[len(prefix):].strip(" ：:")
            if body:
                out.append(body)
    return out[:3]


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
    return {"stage": "idle", "row": None, "since": 0.0, "last_done": 0.0, "carry": []}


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


def _stage_index(name: str) -> int:
    for i, (stage_name, _, _) in enumerate(STAGES):
        if stage_name == name:
            return i
    raise ValueError(f"unknown_stage:{name}")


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


def _enqueue(state: dict, now: float, sheet, tab: str, hmap: dict[str, int], idx: int, request_text: str) -> dict:
    name, system_zh, _ = STAGES[idx]
    bench = f"interview_{name}_{int(now)}"
    row_num = sheet.append_row(tab, _build_row(hmap, request_text, system_zh, now, bench))
    return {
        "stage": name,
        "row": row_num,
        "since": now,
        "last_done": state.get("last_done", 0.0),
        "carry": state.get("carry", []),
    }


def _reset(state: dict, now: float) -> dict:
    return {"stage": "idle", "row": None, "since": 0.0, "last_done": now, "carry": []}


def step(
    state: dict,
    now: float,
    sheet,
    tab: str,
    air_text: str,
    due: bool,
) -> tuple[dict, list[str], str]:
    stage = state.get("stage", "idle")
    if stage == "idle":
        if not due or not air_text:
            return state, [], "idle"
        hmap = _header_map(sheet, tab)
        missing = [c for c in REQUIRED_COLS if c not in hmap]
        if missing:
            return state, [], "missing_cols:" + ",".join(missing)
        new_state = _enqueue(state, now, sheet, tab, hmap, 0, f"【播出记录】\n{air_text}")
        return new_state, [], "asked"

    idx = _stage_index(stage)
    _, _, prefix = STAGES[idx]
    hmap = _header_map(sheet, tab)
    missing = [c for c in REQUIRED_COLS if c not in hmap]
    if missing:
        return state, [], "missing_cols:" + ",".join(missing)
    row = _read_row(sheet, tab, int(state["row"]), hmap)
    row_state = row.get("状態", "")

    if row_state != "済":
        if now - float(state.get("since", 0.0)) >= STAGE_STALE_SEC:
            return _reset(state, now), [], f"{stage}_stale_reset"
        return state, [], f"waiting_{row_state or 'empty'}"

    lines = _pick_lines(row.get("答え（content）", ""), prefix)
    if not lines:
        return _reset(state, now), [], f"{stage}_empty"

    if idx + 1 < len(STAGES):
        request_text = "\n".join(f"{prefix}：{x}" for x in lines)
        new_state = _enqueue(state, now, sheet, tab, hmap, idx + 1, request_text)
        new_state["carry"] = lines
        return new_state, [], f"{stage}_done"

    shelf = [ln for ln in lines if _is_safe_ja(ln)][:MAX_LINES]
    return _reset(state, now), shelf, "done"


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

    air_text = "\n".join(_recent_air_lines(args.work))
    sheet = _make_sheet(args.sheet_id, os.environ.get("MINI_GOOGLE_SA_JSON", "").strip(), args.sheets_api_base)
    if sheet is None:
        print("interview: no_google_cred", file=sys.stderr)
        return 1

    try:
        new_state, lines, msg = step(state, now, sheet, args.tab, air_text, due)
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


def _self_test() -> int:
    assert _is_safe_ja("ロボアンカ、ちょっと待ってください")
    assert not _is_safe_ja("这是中文的句子")
    assert not _is_safe_ja("")
    assert not _is_safe_ja("■■■です")
    assert not _is_safe_ja("x" * (MAX_JA_LINE_CHARS + 1))
    raw = "<think>内部</think>\n答：一个\n答：两个\n"
    assert _pick_lines(raw, "答") == ["一个", "两个"]
    assert _pick_lines("ロボアンカ：テストです\n他", "ロボアンカ") == ["テストです"]

    headers = ["REQUEST", "日時（JST）", "bench", "書いた人", "状態", "SYSTEM", "答え（content）", "考える"]
    sheet = _FakeSheet(headers)
    state = _empty_state()
    now = 10_000.0

    state, lines, msg = step(state, now, sheet, "インタビュー", "ぬくみ：テスト", True)
    assert msg == "asked" and lines == [] and state["stage"] == "asking" and state["row"] == 2
    assert sheet.rows[2][headers.index("状態")] == "ごー"

    state, lines, msg = step(state, now + 5, sheet, "インタビュー", "", True)
    assert msg == "waiting_ごー" and state["stage"] == "asking"

    sheet.set_cell(2, "状態", "済")
    sheet.set_cell(2, "答え（content）", "问：一\n问：二\n问：三")
    state, lines, msg = step(state, now + 200, sheet, "インタビュー", "", True)
    assert msg == "asking_done" and state["stage"] == "answering" and state["row"] == 3
    assert sheet.rows[3][headers.index("REQUEST")] == "问：一\n问：二\n问：三"

    sheet.set_cell(3, "状態", "済")
    sheet.set_cell(3, "答え（content）", "答：甲\n答：乙")
    state, lines, msg = step(state, now + 400, sheet, "インタビュー", "", True)
    assert msg == "answering_done" and state["stage"] == "translating" and state["row"] == 4

    sheet.set_cell(4, "状態", "済")
    sheet.set_cell(4, "答え（content）", "ロボアンカ：テストです\n■■■\n这是中文")
    state, lines, msg = step(state, now + 600, sheet, "インタビュー", "", True)
    assert msg == "done" and lines == ["テストです"]
    assert state["stage"] == "idle" and state["last_done"] == now + 600

    sheet.set_cell(2, "状態", "送信中")
    state = {"stage": "asking", "row": 2, "since": now, "last_done": 0.0, "carry": []}
    state, lines, msg = step(state, now + STAGE_STALE_SEC + 1, sheet, "インタビュー", "", True)
    assert msg == "asking_stale_reset" and state["stage"] == "idle"

    assert not _due({"last_done": now}, now + 10)
    assert _due({"last_done": now}, now + INTERVIEW_INTERVAL_SEC)

    import tempfile

    with tempfile.TemporaryDirectory() as td:
        p = write_shelf_file(Path(td) / "shelf", ["テストです"], _dt.datetime(2026, 12, 2, 15, 30, 0))
        assert p is not None and p.read_text(encoding="utf-8") == "ロボアンカ：テストです\n"
        assert write_shelf_file(Path(td) / "shelf", [], _dt.datetime.now()) is None
        sp = Path(td) / "state.json"
        _save_state(sp, {"stage": "asking", "row": 7, "since": 1.0, "last_done": 0.0, "carry": []})
        assert _load_state(sp)["row"] == 7
    print("DERYOU_INTERVIEW_SELF_TEST_OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
