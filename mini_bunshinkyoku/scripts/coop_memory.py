#!/usr/bin/env python3
"""coop_memory: Mac の「思いつき（IDEA）ログ」と「Python/Chrome 失敗ログ」を蓄積し、
次回のコーディングと提出前の見直し（self-review）に活かすモジュール。

置き場: <work>/coop_build/memory.json
"""
from __future__ import annotations

import json
import os
import time
from pathlib import Path

MAX_IDEAS = 30
MAX_FAILURES = 30


def memory_path(work) -> Path:
    return Path(work) / "coop_build" / "memory.json"


def load_memory(work) -> dict:
    p = memory_path(work)
    try:
        d = json.loads(p.read_text(encoding="utf-8"))
        if isinstance(d, dict):
            return {
                "ideas": list(d.get("ideas") or [])[-MAX_IDEAS:],
                "failures": list(d.get("failures") or [])[-MAX_FAILURES:],
            }
    except (OSError, ValueError):
        pass
    return {"ideas": [], "failures": []}


def save_memory(work, mem: dict) -> bool:
    p = memory_path(work)
    try:
        p.parent.mkdir(parents=True, exist_ok=True)
        payload = {
            "ideas": list(mem.get("ideas") or [])[-MAX_IDEAS:],
            "failures": list(mem.get("failures") or [])[-MAX_FAILURES:],
        }
        tmp = p.with_name("memory.json.tmp")
        tmp.write_text(json.dumps(payload, ensure_ascii=False, indent=1), encoding="utf-8")
        os.replace(tmp, p)
        return True
    except OSError:
        return False


def _clean(s: str, n: int = 120) -> str:
    t = " ".join((s or "").replace("\r", " ").replace("\n", " ").split())
    return t[:n].strip()


def record_idea(work, theme: str, idea: str, turn: int = 0, now=None) -> bool:
    """自分が書いたコードを見て思いついたこと（IDEA）をログに残す。"""
    text = _clean(idea, 120)
    if not text:
        return False
    mem = load_memory(work)
    ideas = mem["ideas"]
    # 直近と全く同じ思いつきは重複登録しない
    if any(_clean(x.get("idea") or "", 120).lower() == text.lower() for x in ideas[-5:]):
        return False
    ideas.append({
        "ts": int(time.time() if now is None else now),
        "theme": _clean(theme, 48),
        "turn": int(turn or 0),
        "idea": text,
    })
    mem["ideas"] = ideas[-MAX_IDEAS:]
    return save_memory(work, mem)


def record_failure(work, theme: str, reason: str, explain: str = "", snippet: str = "",
                   source: str = "python", now=None) -> bool:
    """Python 検査エラーや Chrome 実行エラーの「どこが失敗だったか」をログに残す。"""
    rsn = _clean(reason, 60)
    exp = _clean(explain, 160)
    if not (rsn or exp):
        return False
    mem = load_memory(work)
    fails = mem["failures"]
    rec = {
        "ts": int(time.time() if now is None else now),
        "source": _clean(source, 16) or "python",
        "theme": _clean(theme, 48),
        "reason": rsn,
        "explain": exp,
        "snippet": _clean(snippet, 90),
    }
    # 連続する全く同じエラーは最新1件で上書きしてログを綺麗に保つ
    if fails and fails[-1].get("reason") == rsn and fails[-1].get("explain") == exp:
        fails[-1] = rec
    else:
        fails.append(rec)
    mem["failures"] = fails[-MAX_FAILURES:]
    return save_memory(work, mem)


def prompt_block(work, max_ideas: int = 4, max_failures: int = 5) -> str:
    """次回のコーディング時に渡す「過去の思いつき」＋「過去の失敗ポイント」ブロック。"""
    mem = load_memory(work)
    parts: list[str] = []
    ideas = mem["ideas"][-max_ideas:]
    if ideas:
        lines = ["--- Your Past Ideas (incorporate or remix when relevant) ---"]
        for x in ideas:
            th = f"[{x['theme']}] " if x.get("theme") else ""
            lines.append(f"- {th}{x.get('idea', '')}")
        parts.append("\n".join(lines))
    fails = mem["failures"][-max_failures:]
    if fails:
        lines = ["--- Past Failures (review your code against these before submitting) ---"]
        for x in fails:
            exp = f": {x['explain']}" if x.get("explain") else ""
            snip = f" (e.g. `{x['snippet']}`)" if x.get("snippet") else ""
            lines.append(f"- [{x.get('reason', 'error')}]{exp}{snip}")
        parts.append("\n".join(lines))
    return "\n".join(parts)


def retrospectives_path(work) -> Path:
    return Path(work) / "coop_build" / "retrospectives.jsonl"


def record_retrospective(work, piece: dict, result: str, close_why: str = "",
                         code_lines: int = 0, tok_s: dict | None = None, now=None) -> dict:
    """作品終了時の反省会データを retrospectives.jsonl へ追記保存し、要約を返す。"""
    turns = list(piece.get("turns") or [])
    fumble_reasons = [
        _clean(str(t.get("reason") or "fumble"), 48)
        for t in turns
        if t.get("fumble") or t.get("reason")
    ]
    theme = _clean(str(piece.get("theme") or ""), 60)
    title_ja = _clean(str(piece.get("title_ja") or ""), 60)
    turn_ideas = [_clean(str(t.get("idea") or ""), 110) for t in turns if t.get("idea")]
    if not turn_ideas:
        mem = load_memory(work)
        turn_ideas = [
            _clean(str(x.get("idea") or ""), 110)
            for x in mem["ideas"]
            if theme and (x.get("theme") or "").lower() == theme.lower()
        ][-2:]
    rec = {
        "ts": int(time.time() if now is None else now),
        "theme": theme,
        "title_ja": title_ja,
        "result": result,
        "close_why": close_why,
        "turns": int(piece.get("turn") or len(turns)),
        "code_lines": int(code_lines or 0),
        "line_target": int(piece.get("lines") or 0),
        "ever_rendered": bool(piece.get("last_ok_sig")),
        "browser_broken": bool(piece.get("browser_broken")),
        "fumble_count": len(fumble_reasons),
        "fumble_reasons": fumble_reasons[-5:],
        "ideas": turn_ideas[-3:],
        "tok_s": tok_s or {},
    }
    p = retrospectives_path(work)
    try:
        p.parent.mkdir(parents=True, exist_ok=True)
        with p.open("a", encoding="utf-8") as f:
            f.write(json.dumps(rec, ensure_ascii=False, separators=(",", ":")) + "\n")
    except OSError:
        pass
    return rec


def goal_idea_hint(work, max_ideas: int = 3) -> str:
    """次のお題決め（goal）に練り込むための過去アイデアメモ。"""
    mem = load_memory(work)
    ideas = [x.get("idea") for x in mem["ideas"][-max_ideas:] if x.get("idea")]
    if not ideas:
        return ""
    return "Past ideas to weave into the next theme if they fit: " + " / ".join(ideas)


def review_user(piece: dict, draft_lines: list[str], mode: str, err_reason: str, err_explain: str,
                work=None, budget: int = 64) -> str:
    """提出前に Python 検査で弾かれたドラフトを「どこが失敗だったか」を踏まえて見直すプロンプト。"""
    draft = "\n".join(draft_lines[:80])
    past = ""
    if work is not None:
        mem = load_memory(work)
        fails = mem["failures"][-5:]
        if fails:
            past = "\nPast failure patterns to avoid:\n" + "\n".join(
                f"- [{x.get('reason', '')}] {x.get('explain', '')}" for x in fails
            ) + "\n"
    return (
        f"GOAL: {piece.get('goal', '')}\n"
        f"SELF-REVIEW BEFORE SUBMIT: Your {mode.upper()} draft was rejected by the checker.\n"
        f"WHERE IT FAILED: {err_reason} — {err_explain or err_reason}\n"
        f"{past}"
        f"Your rejected draft:\n{draft}\n"
        f"Review the draft against this failure (stay within {budget} lines, respect DELETE CAP: removed <= floor(added/2), "
        "keep valid JS with `return function update(t, dt)`), and submit the REVISED reply now in the exact format "
        "(COMMENT / IDEA / PICK / EDIT or CODE)."
    )
