#!/usr/bin/env python3
"""関亡婆がデ量に中国語で LLM の使い道を掘り下げて尋ね、そのやり取りをロボアンカの台詞にする。

役割は別のモデルである。

  関亡婆  M6 の Qwen（HTTP）。質問を中国語で作り、最後にデ量の回答を
          ロボアンカの日本語の台詞へセリフおこしする。シートには書かない。
  デ量    スプレッドシートのキュー。関亡婆の質問に中国語で答えるだけ。
          応答は約3分かかるので、1 問を 1 行にして tick をまたぐ。

段は ROUNDS 回の「関亡婆が問う → デ量が答える」。質問とセリフおこしは
その tick の中で関亡婆が終える。シートに積む行は answering_N だけ。

完了して安全な日本語が取れたときだけ work/shelf/interview_<時刻>.txt として書く。
待ち時間は置かない。1本が棚に書けたら、同じ tick で次の質問をデ量に積む。
ローカル状態が idle に戻っていても、シート上の未完了の連鎖は次の tick で再開する。
デ量の応答が「済」にならない、空、関亡婆が安全な日本語を返せない、は完了にしない。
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
    call_deryou_direct_http,
    col_letter,
    detect_cjk_hangul_leaks,
    discover_google_cred,
    fetch_google_access_token,
    has_simplified_cn_char,
    strip_think,
)

DEFAULT_TAB = "GrokBuildはチャランポラン"
DEFAULT_SHEETS_API_BASE = "https://sheets.googleapis.com"
DEFAULT_KANBOUBA_URL = "http://192.168.50.185:8090/v1/chat/completions"
DEFAULT_KANBOUBA_MODEL = "mlx-community/Qwen3-30B-A3B-Instruct-2507-4bit"
INTERVIEW_INTERVAL_SEC = 0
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


def _kind(stage: str) -> str:
    return stage.split("_", 1)[0]


def _round_of(stage: str) -> int:
    parts = stage.split("_")
    if len(parts) > 1 and parts[1].isdigit():
        return int(parts[1])
    return 1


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


def _question_from_reply(raw: str) -> str:
    """One question, normalized to 问：. Empty when the reply is not one question.

    A line that starts with 问 or 問 counts. A reply that is a single line and
    has no prefix counts too. Several lines and no 问/問 line do not.
    """
    cleaned = strip_think(raw or "")
    nonempty = [ln.strip() for ln in cleaned.splitlines() if ln.strip()]
    saw_prefix = False
    for ln in nonempty:
        if not (ln.startswith("问") or ln.startswith("問")):
            continue
        saw_prefix = True
        body = ln[1:].strip(" ：:")
        if body:
            return f"问：{body}"
    if saw_prefix or len(nonempty) != 1:
        return ""
    body = nonempty[0].strip(" ：:")
    return f"问：{body}" if body else ""


def _log_empty_reply(raw: str) -> None:
    text = (raw or "").replace("\r\n", "\n").replace("\r", "\n")
    print("interview: empty_question_reply " + text.replace("\n", "\\n"))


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


def _state_after(state: dict, now: float, stage: str, row, transcript: list[str]) -> dict:
    return {
        "stage": stage,
        "row": row,
        "since": now,
        "last_done": state.get("last_done", 0.0),
        "transcript": transcript,
        "finished_bench": state.get("finished_bench", ""),
    }


def _enqueue_answer(state: dict, now: float, sheet, tab: str, hmap: dict[str, int], rnd: int, question: str, transcript: list[str]) -> dict:
    stage = f"answering_{rnd}"
    bench = f"interview_{stage}_{int(now)}"
    row_num = sheet.append_row(tab, _build_row(hmap, question, SYSTEM_ANSWER_ZH, now, bench))
    return _state_after(state, now, stage, row_num, transcript)


def _ask_question(ask, transcript: list[str]) -> tuple[str, str]:
    user = INTERVIEW_TOPIC if not transcript else "【これまでの問答】\n" + "\n".join(transcript)
    raw = ask(SYSTEM_ASK_ZH, user)
    text = raw if isinstance(raw, str) else str(raw)
    return _question_from_reply(text), text


def _ask_then_enqueue(state, now, sheet, tab, hmap, rnd: int, transcript: list[str], ask, checkpoint=None):
    if checkpoint:
        checkpoint(_state_after(state, now, f"asking_{rnd}", None, transcript))
    question, raw = _ask_question(ask, transcript)
    if not question:
        _log_empty_reply(raw)
        return _state_after(state, now, f"asking_{rnd}", None, transcript), [], f"asking_{rnd}_empty"
    return _enqueue_answer(state, now, sheet, tab, hmap, rnd, question, transcript + [question]), [], f"asking_{rnd}_done"


def _answers_text(chain, transcript: list[str]) -> str:
    lines = [ln for ln in transcript if ln.startswith("答：")]
    if lines:
        return "\n".join(lines)
    for _row, stage, rec in reversed(chain):
        if _kind(stage) == "translating" and rec.get("REQUEST", "").strip():
            return rec["REQUEST"].strip()
    return ""


def _fit_ja_lines(raw: str) -> list[str]:
    pieces: list[str] = []
    for ln in strip_think(raw).splitlines():
        s = ln.strip()
        if s.startswith("ロボアンカ"):
            s = s[len("ロボアンカ"):].lstrip(" ：:")
        buf = ""
        for ch in s:
            buf += ch
            if ch in "。！？!?" or len(buf) >= MAX_JA_LINE_CHARS:
                if buf.strip():
                    pieces.append(buf.strip())
                buf = ""
        if buf.strip():
            pieces.append(buf.strip())
    out: list[str] = []
    for piece in pieces:
        if len(piece) > MAX_JA_LINE_CHARS:
            piece = piece[:MAX_JA_LINE_CHARS]
        if _is_safe_ja(piece):
            out.append(piece)
        if len(out) >= MAX_LINES:
            break
    return out


def _translate(ask, answers: str) -> list[str]:
    if not answers.strip():
        return []
    lines = _fit_ja_lines(ask(SYSTEM_TRANSLATE_JA, answers))
    if lines:
        return lines
    short = "\n".join(answers.splitlines()[:4])
    if short == answers:
        return []
    return _fit_ja_lines(ask(SYSTEM_TRANSLATE_JA, short))


def _translate_then_finish(state, now, chain, transcript: list[str], ask, checkpoint=None):
    bench = chain[-1][2].get("bench", "")
    if checkpoint:
        checkpoint(_state_after(state, now, "translating", None, transcript))
    lines = _translate(ask, _answers_text(chain, transcript))
    if not lines:
        return _state_after(state, now, "translating", None, transcript), [], "translating_unsafe_retry"
    done = _empty_state()
    done["last_done"] = now
    done["finished_bench"] = bench
    return done, lines, "done"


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
        if cur and _starts_new_chain(stage, cur):
            chains.append(cur)
            cur = []
        cur.append((row_num, stage, rec))
    if cur:
        chains.append(cur)
    return chains


def _starts_new_chain(stage: str, cur: list[tuple[int, str, dict[str, str]]]) -> bool:
    if stage in ("asking_1", "asking"):
        return True
    if stage != "answering_1":
        return False
    return any(prev in ("answering_1",) or _kind(prev) == "translating" or prev == "answering_3" for _n, prev, _r in cur)


def _transcript_from_chain(chain: list[tuple[int, str, dict[str, str]]]) -> list[str]:
    out: list[str] = []
    for _row, stage, rec in chain:
        if rec.get("状態") != "済":
            continue
        kind = _kind(stage)
        if kind == "asking":
            question = _question_from_reply(rec.get("答え（content）", ""))
            if question:
                out.append(question)
        elif kind == "answering":
            req = rec.get("REQUEST", "").strip()
            if req.startswith("问："):
                if out and out[-1].startswith("问："):
                    out[-1] = req
                elif not out or out[-1] != req:
                    out.append(req)
            out.extend(f"答：{x}" for x in _pick_lines(rec.get("答え（content）", ""), "答", MAX_ANSWER_LINES))
    return out


def _resume_chain(state: dict, now: float, sheet, tab: str, hmap: dict[str, int], chain, ask, checkpoint=None):
    if state.get("finished_bench") and state.get("finished_bench") == chain[-1][2].get("bench", ""):
        return None
    row_num, stage, rec = chain[-1]
    status = rec.get("状態", "")
    since = _bench_time(rec.get("bench", "")) or float(state.get("since", 0.0) or now)
    kind = _kind(stage)

    if kind == "translating":
        return _translate_then_finish(state, now, chain, _transcript_from_chain(chain), ask, checkpoint)

    if kind == "asking":
        rnd = _round_of(stage)
        before = _transcript_from_chain(chain[:-1])
        if status == "済":
            raw = rec.get("答え（content）", "")
            question = _question_from_reply(raw)
            if not question:
                _log_empty_reply(raw)
                return _ask_then_enqueue(state, now, sheet, tab, hmap, rnd, before, ask, checkpoint)
            return _enqueue_answer(state, now, sheet, tab, hmap, rnd, question, before + [question]), [], f"asking_{rnd}_done"
        if status == "エラー" or now - since >= STAGE_STALE_SEC:
            return _ask_then_enqueue(state, now, sheet, tab, hmap, rnd, before, ask, checkpoint)
        return _ask_then_enqueue(state, now, sheet, tab, hmap, rnd, before, ask, checkpoint)

    if kind != "answering":
        return None

    rnd = _round_of(stage)
    if status == "済":
        if not _pick_lines(rec.get("答え（content）", ""), "答", MAX_ANSWER_LINES):
            question = rec.get("REQUEST", "").strip()
            return _enqueue_answer(state, now, sheet, tab, hmap, rnd, question, _transcript_from_chain(chain[:-1]) + ([question] if question.startswith("问：") else [])), [], f"answering_{rnd}_empty_retry"
        transcript = _transcript_from_chain(chain)
        if rnd < ROUNDS:
            return _ask_then_enqueue(state, now, sheet, tab, hmap, rnd + 1, transcript, ask, checkpoint)
        return _translate_then_finish(state, now, chain, transcript, ask, checkpoint)

    if status == "エラー" or now - since >= STAGE_STALE_SEC:
        question = rec.get("REQUEST", "").strip()
        prior = _transcript_from_chain(chain[:-1])
        if question.startswith("问："):
            return _enqueue_answer(state, now, sheet, tab, hmap, rnd, question, prior + [question]), [], f"answering_{rnd}_retry"
        return _ask_then_enqueue(state, now, sheet, tab, hmap, rnd, prior, ask, checkpoint)

    return _state_after(state, since, stage, row_num, _transcript_from_chain(chain[:-1])), [], f"waiting_{status or 'empty'}"


def step(
    state: dict,
    now: float,
    sheet,
    tab: str,
    due: bool,
    ask,
    checkpoint=None,
) -> tuple[dict, list[str], str]:
    hmap = _header_map(sheet, tab)
    missing = [c for c in REQUIRED_COLS if c not in hmap]
    if missing:
        return state, [], "missing_cols:" + ",".join(missing)

    chains = _chains(_interview_rows(sheet, tab, hmap))
    if chains:
        resumed = _resume_chain(state, now, sheet, tab, hmap, chains[-1], ask, checkpoint)
        if resumed is not None:
            return resumed

    stage = str(state.get("stage") or "")
    if stage.startswith("asking"):
        return _ask_then_enqueue(state, now, sheet, tab, hmap, _round_of(stage), list(state.get("transcript") or []), ask, checkpoint)
    if stage == "translating" and state.get("transcript"):
        return _translate_then_finish(state, now, [(-1, "translating", {"bench": state.get("finished_bench", ""), "REQUEST": ""})], list(state.get("transcript") or []), ask, checkpoint)

    if not due:
        return state, [], "idle"
    return _ask_then_enqueue(state, now, sheet, tab, hmap, 1, [], ask, checkpoint)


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
    ap = argparse.ArgumentParser(description="関亡婆（M6）→ デ量（シート）中国語インタビュー → 関亡婆がロボアンカ台本")
    ap.add_argument("--work", type=Path)
    ap.add_argument("--tab", default=os.environ.get("MINI_INTERVIEW_TAB", DEFAULT_TAB))
    ap.add_argument("--sheet-id", default=os.environ.get("MINI_INTERVIEW_SHEET_ID", DEFAULT_SHEET_ID))
    ap.add_argument("--sheets-api-base", default=os.environ.get("MINI_SHEETS_API_BASE", DEFAULT_SHEETS_API_BASE))
    ap.add_argument("--kanbouba-url", default=os.environ.get("MINI_KANBOUBA_URL", DEFAULT_KANBOUBA_URL))
    ap.add_argument("--kanbouba-model", default=os.environ.get("MINI_KANBOUBA_MODEL", DEFAULT_KANBOUBA_MODEL))
    ap.add_argument("--force", action="store_true", help="間隔を無視して次の段を始める")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args(argv)

    if args.self_test:
        return _self_test()

    if args.work is None:
        ap.error("--work is required unless --self-test")
    if not str(args.kanbouba_url).strip():
        print("interview: no kanbouba url", file=sys.stderr)
        return 1

    state_path = args.work / STATE_NAME
    now = time.time()
    state = _load_state(state_path)
    due = args.force or _due(state, now)

    sheet = _make_sheet(args.sheet_id, os.environ.get("MINI_GOOGLE_SA_JSON", "").strip(), args.sheets_api_base)
    if sheet is None:
        print("interview: no_google_cred", file=sys.stderr)
        return 1

    def ask(system: str, user: str) -> str:
        return call_deryou_direct_http(args.kanbouba_url.strip(), args.kanbouba_model.strip(), system, user, timeout_sec=300)

    def checkpoint(current: dict) -> None:
        _save_state(state_path, current)

    try:
        new_state, lines, msg = step(state, now, sheet, args.tab, due, ask, checkpoint)
        path = write_shelf_file(args.work / "shelf", lines, _dt.datetime.now())
        checkpoint(new_state)
        if msg == "done":
            new_state, _, msg = step(new_state, now, sheet, args.tab, True, ask, checkpoint)
            checkpoint(new_state)
    except (OSError, urllib.error.URLError, ValueError, RuntimeError) as exc:
        print(f"interview: {type(exc).__name__}", file=sys.stderr)
        return 1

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
    long = "あ" * 20 + "。" + "い" * 20 + "。"
    fitted = _fit_ja_lines("ロボアンカ：" + long + "这は駄目\nロボアンカ：残る")
    assert fitted == ["あ" * 20 + "。", "い" * 20 + "。", "残る"], fitted
    assert all(_is_safe_ja(x) for x in fitted)

    headers = ["REQUEST", "日時（JST）", "bench", "書いた人", "状態", "SYSTEM", "答え（content）", "考える"]
    hmap = {name: i for i, name in enumerate(headers)}
    sheet = _FakeSheet(headers)
    state = _empty_state()
    now = 10_000.0

    def ask(system: str, user: str) -> str:
        if system == SYSTEM_ASK_ZH:
            return f"问：質問{user.count('问：') + 1}"
        return "ロボアンカ：テストです\nロボアンカ：这は駄目です\n■■■"

    observed_stages = []

    def checkpoint(current: dict) -> None:
        observed_stages.append(current["stage"])

    state, lines, msg = step(state, now, sheet, "タブ", True, ask, checkpoint)
    assert msg == "asking_1_done" and lines == [] and state["stage"] == "answering_1" and state["row"] == 2, (msg, state)
    assert sheet.rows[2][hmap["状態"]] == "ごー"
    assert sheet.rows[2][hmap["REQUEST"]] == "问：質問1"
    assert sheet.rows[2][hmap["SYSTEM"]] == SYSTEM_ANSWER_ZH
    assert sheet.rows[2][hmap["bench"]].startswith("interview_answering_1_")

    state, lines, msg = step(state, now + 5, sheet, "タブ", True, ask, checkpoint)
    assert msg == "waiting_ごー" and state["stage"] == "answering_1"

    _finish(sheet, 2, "答：甲\n答：乙")
    state, lines, msg = step(state, now + 200, sheet, "タブ", True, ask, checkpoint)
    assert msg == "asking_2_done" and state["stage"] == "answering_2" and state["row"] == 3, (msg, state)
    assert sheet.rows[3][hmap["REQUEST"]] == "问：質問2"
    assert sheet.rows[3][hmap["SYSTEM"]] == SYSTEM_ANSWER_ZH
    assert "答：甲" in state["transcript"] and "问：質問1" in state["transcript"]

    _finish(sheet, 3, "答：丙")
    state, lines, msg = step(state, now + 400, sheet, "タブ", True, ask, checkpoint)
    assert msg == "asking_3_done" and state["stage"] == "answering_3" and state["row"] == 4

    _finish(sheet, 4, "答：丁")
    state, lines, msg = step(state, now + 600, sheet, "タブ", True, ask, checkpoint)
    assert msg == "done" and lines == ["テストです"], (msg, lines)
    assert state["stage"] == "idle" and state["last_done"] == now + 600
    assert state["finished_bench"].startswith("interview_answering_3_")
    assert observed_stages == ["asking_1", "asking_2", "asking_3", "translating"]
    assert all(not str(rec[hmap["bench"]]).startswith("interview_asking") for rec in sheet.rows.values())
    assert all(not str(rec[hmap["bench"]]).startswith("interview_translating") for rec in sheet.rows.values())
    assert all(rec[hmap["SYSTEM"]] == SYSTEM_ANSWER_ZH for rec in sheet.rows.values())

    parked = _empty_state()
    parked["last_done"] = now + 600
    parked["finished_bench"] = state["finished_bench"]
    state, lines, msg = step(parked, now + 700, sheet, "タブ", False, ask)
    assert msg == "idle" and lines == []

    stale_sheet = _FakeSheet(headers)
    stale_sheet.rows[2] = _build_row(hmap, INTERVIEW_TOPIC, SYSTEM_ASK_ZH, now, f"interview_asking_1_{int(now)}")
    stale_sheet.next_row = 3
    state, lines, msg = step(_empty_state(), now + STAGE_STALE_SEC + 1, stale_sheet, "タブ", False, ask)
    assert msg == "asking_1_done" and state["stage"] == "answering_1" and lines == [] and state["row"] != 2
    assert stale_sheet.rows[state["row"]][hmap["SYSTEM"]] == SYSTEM_ANSWER_ZH
    assert stale_sheet.rows[state["row"]][hmap["REQUEST"]] == "问：質問1"

    lost_sheet = _FakeSheet(headers)
    lost_sheet.rows[2] = _build_row(hmap, INTERVIEW_TOPIC, SYSTEM_ASK_ZH, now, f"interview_asking_1_{int(now)}")
    lost_sheet.next_row = 3
    _finish(lost_sheet, 2, "问：掘る")
    lost = _empty_state()
    lost["last_done"] = now
    state, lines, msg = step(lost, now + 10, lost_sheet, "タブ", False, ask)
    assert msg == "asking_1_done" and lines == [] and state["stage"] == "answering_1"
    assert lost_sheet.rows[state["row"]][hmap["REQUEST"]] == "问：掘る"
    assert lost_sheet.rows[state["row"]][hmap["SYSTEM"]] == SYSTEM_ANSWER_ZH

    assert not _is_safe_ja("这は駄目です")
    calls = {"n": 0}

    def flaky(system: str, user: str) -> str:
        calls["n"] += 1
        assert system == SYSTEM_TRANSLATE_JA
        assert "答：甲" in user
        if calls["n"] == 1:
            return "ロボアンカ：这は駄目です"
        return "ロボアンカ：直した"

    bad = _FakeSheet(headers)
    bad.rows[2] = _build_row(hmap, "答：甲", SYSTEM_TRANSLATE_JA, now, f"interview_translating_{int(now)}")
    bad.next_row = 3
    _finish(bad, 2, "ロボアンカ：这は駄目です")
    state, lines, msg = step(_empty_state(), now + 10, bad, "タブ", False, flaky)
    assert msg == "translating_unsafe_retry" and lines == [] and state["stage"] == "translating"
    assert bad.next_row == 3
    state, lines, msg = step(state, now + 20, bad, "タブ", False, flaky)
    assert msg == "done" and lines == ["直した"] and bad.next_row == 3

    empty_sheet = _FakeSheet(headers)

    def no_question(system: str, user: str) -> str:
        return ""

    state, lines, msg = step(_empty_state(), now, empty_sheet, "タブ", True, no_question)
    assert msg == "asking_1_empty" and lines == [] and state["stage"] == "asking_1" and state["row"] is None
    assert empty_sheet.next_row == 2
    state, lines, msg = step(state, now + 10, empty_sheet, "タブ", False, ask)
    assert msg == "asking_1_done" and state["stage"] == "answering_1" and empty_sheet.rows[state["row"]][hmap["REQUEST"]] == "问：質問1"

    assert _due({"last_done": now}, now)
    assert INTERVIEW_INTERVAL_SEC == 0

    import tempfile

    with tempfile.TemporaryDirectory() as td:
        p = write_shelf_file(Path(td) / "shelf", ["テストです"], _dt.datetime(2026, 12, 2, 15, 30, 0))
        assert p is not None and p.read_text(encoding="utf-8") == "ロボアンカ：テストです\n"
        assert write_shelf_file(Path(td) / "shelf", [], _dt.datetime.now()) is None
        sp = Path(td) / "state.json"
        _save_state(sp, {"stage": "answering_2", "row": 7, "since": 1.0, "last_done": 0.0, "transcript": ["问：x"]})
        loaded = _load_state(sp)
        assert loaded["row"] == 7 and loaded["transcript"] == ["问：x"]
    assert _question_from_reply("問：一つだけ聞く") == "问：一つだけ聞く"
    assert _question_from_reply("问:半角") == "问：半角"
    assert _question_from_reply("量化で精度は落ちるか") == "问：量化で精度は落ちるか"
    assert _question_from_reply("前置きです\nまだ質問ではない") == ""
    assert _question_from_reply("问：") == ""

    def kanji_q(system: str, user: str) -> str:
        return "問：一つだけ聞く"

    kanji_sheet = _FakeSheet(headers)
    state, lines, msg = step(_empty_state(), now, kanji_sheet, "タブ", True, kanji_q)
    assert msg == "asking_1_done" and lines == [], msg
    assert kanji_sheet.rows[state["row"]][hmap["REQUEST"]] == "问：一つだけ聞く"

    def bare_q(system: str, user: str) -> str:
        return "量化で精度は落ちるか"

    bare_sheet = _FakeSheet(headers)
    state, lines, msg = step(_empty_state(), now, bare_sheet, "タブ", True, bare_q)
    assert msg == "asking_1_done", msg
    assert bare_sheet.rows[state["row"]][hmap["REQUEST"]] == "问：量化で精度は落ちるか"

    import io
    from contextlib import redirect_stdout

    def chatty(system: str, user: str) -> str:
        return "前置きです\nまだ質問ではない"

    chatty_sheet = _FakeSheet(headers)
    buf = io.StringIO()
    with redirect_stdout(buf):
        state, lines, msg = step(_empty_state(), now, chatty_sheet, "タブ", True, chatty)
    assert msg == "asking_1_empty" and state["row"] is None and chatty_sheet.next_row == 2
    assert "interview: empty_question_reply 前置きです\\nまだ質問ではない" in buf.getvalue()

    resumed = _FakeSheet(headers)
    resumed.rows[2] = _build_row(hmap, INTERVIEW_TOPIC, SYSTEM_ASK_ZH, now, f"interview_asking_1_{int(now)}")
    resumed.next_row = 3
    _finish(resumed, 2, "問：漢字の問")
    state, lines, msg = step(_empty_state(), now + 5, resumed, "タブ", False, lambda system, user: "使わない")
    assert msg == "asking_1_done", msg
    assert resumed.rows[state["row"]][hmap["REQUEST"]] == "问：漢字の問"

    missed = _FakeSheet(headers)
    missed.rows[2] = _build_row(hmap, INTERVIEW_TOPIC, SYSTEM_ASK_ZH, now, f"interview_asking_1_{int(now)}")
    missed.next_row = 3
    _finish(missed, 2, "説明だけ\nもう一行")

    def real_q(system: str, user: str) -> str:
        return "问：次の問い"

    buf = io.StringIO()
    with redirect_stdout(buf):
        state, lines, msg = step(_empty_state(), now + 6, missed, "タブ", False, real_q)
    assert msg == "asking_1_done", msg
    assert "interview: empty_question_reply 説明だけ\\nもう一行" in buf.getvalue()
    assert missed.rows[state["row"]][hmap["REQUEST"]] == "问：次の問い"

    print("DERYOU_INTERVIEW_SELF_TEST_OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
