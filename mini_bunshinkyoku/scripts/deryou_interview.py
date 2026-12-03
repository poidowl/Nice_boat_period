#!/usr/bin/env python3
"""関亡婆がデ量に中国語でインタビューし、その答えを日本語にしてロボアンカの棚台本に置く。

流れ:
  1. 関亡婆（中国語の聞き手）が、直近の放送を踏まえて質問を三つ中国語で作る
  2. デ量（中国語で答える総導演）が答える
  3. 同じ LLM が、答えを日本語の一行ずつに訳す（ロボアンカの台詞）
  4. work/shelf/interview_<時刻>.txt として書く。以降の放送は既存の fuse 検品を通る

中国語は work の外に出さない。放送に出るのは日本語の行だけ。
"""
from __future__ import annotations

import argparse
import datetime as _dt
import os
import re
import sys
import time
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from deryou_kritik import (  # noqa: E402
    DEFAULT_MODEL,
    call_deryou_direct_http,
    detect_cjk_hangul_leaks,
    has_simplified_cn_char,
    read_tail_jsonl,
    strip_think,
)

INTERVIEW_INTERVAL_SEC = 3600
STATE_NAME = ".deryou_interview_state.json"
MAX_JA_LINE_CHARS = 40
MAX_LINES = 4
AIR_LOG_TAIL = 12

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


def run_interview(work_dir: Path, url: str, model: str = DEFAULT_MODEL) -> list[str]:
    air = _recent_air_lines(work_dir)
    if not air:
        return []
    air_text = "\n".join(air)

    q_raw = call_deryou_direct_http(url, model, SYSTEM_ASK_ZH, f"【播出记录】\n{air_text}")
    questions = _pick_lines(q_raw, "问")
    if not questions:
        return []

    a_raw = call_deryou_direct_http(
        url, model, SYSTEM_ANSWER_ZH, "\n".join(f"问：{q}" for q in questions)
    )
    answers = _pick_lines(a_raw, "答")
    if not answers:
        return []

    ja_raw = call_deryou_direct_http(
        url, model, SYSTEM_TRANSLATE_JA, "\n".join(f"答：{a}" for a in answers)
    )
    lines = [ln for ln in _pick_lines(ja_raw, "ロボアンカ") if _is_safe_ja(ln)]
    return lines[:MAX_LINES]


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


def _due(state_path: Path, now: float) -> bool:
    if not state_path.exists():
        return True
    try:
        last = float(state_path.read_text(encoding="utf-8").strip() or 0)
    except ValueError:
        return True
    return now - last >= INTERVIEW_INTERVAL_SEC


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="関亡婆 → デ量 中国語インタビュー → ロボアンカ台本")
    ap.add_argument("--work", type=Path)
    ap.add_argument("--url", default=os.environ.get("MINI_DERYOU_URL", ""))
    ap.add_argument("--model", default=DEFAULT_MODEL)
    ap.add_argument("--force", action="store_true", help="間隔を無視して一回走らせる")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args(argv)

    if args.self_test:
        return _self_test()

    if args.work is None:
        ap.error("--work is required unless --self-test")
    if not args.url:
        print("interview: no LLM url (set MINI_DERYOU_URL or --url)", file=sys.stderr)
        return 1

    state_path = args.work / STATE_NAME
    now = time.time()
    if not args.force and not _due(state_path, now):
        return 0

    lines = run_interview(args.work, args.url, args.model)
    path = write_shelf_file(args.work / "shelf", lines, _dt.datetime.now())
    state_path.write_text(f"{now:.0f}\n", encoding="utf-8")
    if path:
        print(f"interview: wrote {path}")
    return 0


def _self_test() -> int:
    assert _is_safe_ja("ロボアンカ、ちょっと待ってください")
    assert not _is_safe_ja("这是中文的句子")
    assert not _is_safe_ja("")
    assert not _is_safe_ja("■■■です")
    assert not _is_safe_ja("x" * (MAX_JA_LINE_CHARS + 1))
    raw = "<think>内部</think>\n答：一个\n答：两个\n"
    assert _pick_lines(raw, "答") == ["一个", "两个"]
    assert _pick_lines("ロボアンカ：テストです\n他", "ロボアンカ") == ["テストです"]
    import tempfile

    with tempfile.TemporaryDirectory() as td:
        p = write_shelf_file(Path(td) / "shelf", ["テストです"], _dt.datetime(2026, 12, 2, 15, 30, 0))
        assert p is not None and p.read_text(encoding="utf-8") == "ロボアンカ：テストです\n"
        assert write_shelf_file(Path(td) / "shelf", [], _dt.datetime.now()) is None
    print("DERYOU_INTERVIEW_SELF_TEST_OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
