"""Dual local-LLM Draft -> Static Check -> Review -> Revise self-orchestration loop.

Supports both:
  python3 -m duo.review_loop [flags]
  python3 duo/review_loop.py [flags]

Enforces No Gate, No Exec:
- Layer 0 (default --exec-mode none): AST static check + Reviewer loop + save-only proposals.
- Layer 1 (opt-in --exec-mode sandbox): OS-level sandbox via sandbox.run_in_sandbox (fail-closed).
- Mandatory Security Override: Reviewer can NEVER approve code that failed static or sandbox checks.
- Failover: If one LLM fails with BrainError, the surviving LLM covers with an MC broadcast notice;
  if both fail, aborts cleanly without writing unsafe proposals or canvas.json.
"""

from __future__ import annotations

import argparse
from dataclasses import asdict, dataclass, field
from datetime import datetime
import json
import math
from pathlib import Path
import re
import sys
import threading
import time
from typing import Any

if __package__ in (None, ""):
    sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
    from duo import brain, sandbox, spool
else:
    from . import brain, sandbox, spool

DEFAULT_TOPIC = "2台ローカルLLMのターン制御オーケストレータを設計・実装する"
MC_SPEAKER = "司会"

_FENCED_BLOCK_RE = re.compile(r"```([a-zA-Z0-9_-]*)[ \t\r]*\n(.*?)```", re.DOTALL)
_TAG_PREFIX = r"^[ \t]*(?:(?:#{1,6}|[-*•])[ \t]+)?(?:\*\*|__|`)?"
_TAG_SEP = r"(?:\*\*|__|`)?[ \t]*[:：](?:\*\*|__|`)?[ \t]*"
_SAY_LINE_RE = re.compile(rf"(?im){_TAG_PREFIX}(?:SAY|BANTER){_TAG_SEP}(.+)$")
_CANVAS_LINE_RE = re.compile(rf"(?im){_TAG_PREFIX}CANVAS{_TAG_SEP}`?(\{{.*\}})`?[ \t]*$")
_DECISION_LINE_RE = re.compile(
    rf"(?im){_TAG_PREFIX}(?:DECISION|VERDICT){_TAG_SEP}(?:\*\*|__|`)?(APPROVE|APPROVED|REQUEST_CHANGES)(?:\*\*|__|`)?\.?[ \t]*$"
)
_DECISION_TAG_LINE_RE = re.compile(rf"(?im){_TAG_PREFIX}(?:DECISION|VERDICT){_TAG_SEP}.*$")
_ISSUES_HEADER_RE = re.compile(rf"(?im){_TAG_PREFIX}ISSUES{_TAG_SEP}(.*)$")
_BULLET_LINE_RE = re.compile(r"^\s*(?:[-*•]|\d+[.)])\s+(.+)$")


class _DualBrainFailure(Exception):
    """Internal exception raised when both primary and fallback LLMs fail."""


@dataclass
class LoopConfig:
    """Configuration for dual-LLM review loop."""

    writer_url: str = "http://127.0.0.1:8090/v1"
    reviewer_url: str = "http://127.0.0.1:8080/v1"
    writer_model: str = ""
    reviewer_model: str = ""
    writer_name: str = "Mac"
    reviewer_name: str = "PC"
    work: Path = Path("./work")
    topic: str = DEFAULT_TOPIC
    max_rounds: int = 3
    timeout: float = 30.0
    ack_timeout: float = 45.0
    exec_mode: str = "none"
    sandbox_image: str = sandbox.DEFAULT_SANDBOX_IMAGE
    no_air: bool = False
    no_stream: bool = False
    allow_canvas: bool = False
    cycles: int = 1


@dataclass
class WriterOutput:
    """Parsed Writer LLM response."""

    code: str
    say: str
    canvas_raw: str | None
    raw: str


@dataclass
class ReviewOutput:
    """Parsed Reviewer LLM response."""

    decision: str  # "APPROVE" | "REQUEST_CHANGES"
    issues: list[str]
    say: str
    raw: str


@dataclass
class CycleResult:
    """Structured result of a single review cycle."""

    status: str  # "approved" | "max_rounds" | "security_rejected" | "aborted"
    approved: bool
    static_ok: bool
    rounds_completed: int
    proposal_dir: Path | None
    code: str
    canvas_written: bool
    failovers: list[dict[str, Any]] = field(default_factory=list)
    history: list[dict[str, Any]] = field(default_factory=list)
    error: str = ""


def _strip_fences(text: str) -> str:
    return _FENCED_BLOCK_RE.sub("", text)


def _write_text_utf8_safe(path: Path, text: str) -> None:
    """Write UTF-8 text defensively, replacing any lone UTF-16 surrogates."""
    safe = text.encode("utf-8", "replace").decode("utf-8")
    path.write_text(safe, encoding="utf-8")


_MAX_JSON_FAILED_DECODES = 64
_MAX_JSON_FAILED_BYTES = 2 * 1024 * 1024


def _looks_like_json_object_start(text: str, brace_idx: int) -> bool:
    """Return True if the first non-whitespace char after '{' is '\"' or '}' (RFC 8259)."""
    j = brace_idx + 1
    n = len(text)
    while j < n and text[j] in " \t\r\n":
        j += 1
    return j < n and text[j] in ('"', "}")


def _extract_json_objects_with_spans_checked(
    text: str,
) -> tuple[list[tuple[dict[str, Any], int, int]], bool]:
    """Find and parse balanced JSON objects {...} in text with spans and a truncation flag.

    Uses a single-pass O(N) brace-matching stack followed by top-down interval decoding
    with bounded failed-decode work so adversarial inputs (e.g. '{' * 30000) run in O(N).
    Returns ``(results, truncated)`` where ``truncated`` is True if decoding stopped early
    due to ``_MAX_JSON_FAILED_DECODES`` or ``_MAX_JSON_FAILED_BYTES``.
    """
    stack: list[tuple[int, bool]] = []
    candidate_spans: list[tuple[int, int]] = []
    in_str = False
    escaped = False
    unclosed_quote_in_brace = False

    for i, ch in enumerate(text):
        if in_str:
            if ch in ("\n", "\r"):
                # RFC 8259 §7 forbids unescaped control characters (including raw newlines)
                # inside JSON strings. Reset string state so an unclosed quote in prose
                # cannot mask JSON objects on subsequent lines, and mark truncated so a
                # same-line unclosed quote inside '{' fails closed.
                if stack:
                    unclosed_quote_in_brace = True
                in_str = False
                escaped = False
                continue
            if escaped:
                escaped = False
            elif ch == "\\":
                escaped = True
            elif ch == '"':
                in_str = False
            continue

        if ch == "{":
            stack.append((i, _looks_like_json_object_start(text, i)))
        elif ch == "}":
            if stack:
                start, maybe_json = stack.pop()
                if maybe_json:
                    candidate_spans.append((start, i + 1))
                if not stack:
                    in_str = False
                    escaped = False
        elif ch == '"' and stack:
            in_str = True

    if in_str and stack:
        unclosed_quote_in_brace = True

    if not candidate_spans:
        return ([], unclosed_quote_in_brace)

    # Process outermost spans first: sort by ascending start, descending end.
    candidate_spans.sort(key=lambda sp: (sp[0], -sp[1]))

    results: list[tuple[dict[str, Any], int, int]] = []
    covered_end = -1
    failed_decodes = 0
    failed_bytes = 0
    truncated = unclosed_quote_in_brace

    for start, end in candidate_spans:
        if start < covered_end:
            continue
        if failed_decodes >= _MAX_JSON_FAILED_DECODES or failed_bytes >= _MAX_JSON_FAILED_BYTES:
            truncated = True
            break
        candidate = text[start:end]
        try:
            obj = json.loads(candidate)
        except (ValueError, RecursionError):
            failed_decodes += 1
            failed_bytes += end - start
            continue
        if isinstance(obj, dict):
            results.append((obj, start, end))
            covered_end = end
        else:
            failed_decodes += 1
            failed_bytes += end - start

    return (results, truncated)


def _extract_json_objects_with_spans(text: str) -> list[tuple[dict[str, Any], int, int]]:
    """Find and parse balanced JSON objects {...} in text along with their (start, end) spans."""
    results, _ = _extract_json_objects_with_spans_checked(text)
    return results


def _extract_first_json_object(text: str) -> dict[str, Any] | None:
    """Find and parse the first balanced JSON object {...} in text."""
    objs = _extract_json_objects_with_spans(text)
    return objs[0][0] if objs else None


def _eval_json_decision(obj: dict[str, Any]) -> str:
    """Resolve JSON decision/verdict fields, failing closed on conflict or invalid types."""
    present_decisions: list[str | None] = []
    for key in ("decision", "verdict"):
        if key not in obj:
            continue
        val = obj[key]
        if val is None:
            continue
        if isinstance(val, str):
            s = val.strip()
            if not s:
                continue
            present_decisions.append(s.upper())
        else:
            # Non-None, non-string value is invalid -> fail closed
            present_decisions.append(None)
    if present_decisions and all(d in ("APPROVE", "APPROVED") for d in present_decisions):
        return "APPROVE"
    return "REQUEST_CHANGES"


def _inspect_tagged_decisions(text: str) -> tuple[list[str], bool]:
    """Collect all DECISION/VERDICT tagged lines; report matched values and any malformed line."""
    matched: list[str] = []
    has_malformed = False
    for m_tag in _DECISION_TAG_LINE_RE.finditer(text):
        line = m_tag.group(0)
        m_valid = _DECISION_LINE_RE.match(line)
        if m_valid is None:
            has_malformed = True
        else:
            matched.append(m_valid.group(1).strip().upper())
    return (matched, has_malformed)


def _extract_tagged_issues(text: str) -> list[str]:
    """Extract up to 3 issue strings from tagged-text lines."""
    issues_found: list[str] = []
    in_issues = False
    for line in text.splitlines():
        if _DECISION_TAG_LINE_RE.match(line) or _SAY_LINE_RE.match(line) or _CANVAS_LINE_RE.match(line):
            in_issues = False
            continue
        m_hdr = _ISSUES_HEADER_RE.match(line)
        if m_hdr:
            in_issues = True
            tail = m_hdr.group(1).strip()
            if tail and tail.lower() not in ("none", "なし", "[]"):
                issues_found.append(tail)
            continue
        if in_issues:
            s = line.strip()
            if not s:
                in_issues = False
                continue
            m_b = _BULLET_LINE_RE.match(line)
            issues_found.append(m_b.group(1).strip() if m_b else s)
        else:
            m_b = _BULLET_LINE_RE.match(line)
            if m_b:
                issues_found.append(m_b.group(1).strip())
    return [x for x in issues_found if x][:3]


def parse_writer_response(raw_text: str) -> WriterOutput:
    """Extract Python code, on-air SAY banter, and optional canvas JSON from Writer response."""
    cleaned = brain.strip_think(raw_text or "").strip()
    if not cleaned:
        return WriterOutput(code="", say="", canvas_raw=None, raw=raw_text or "")

    fences = [(m.group(1).strip().lower(), m.group(2)) for m in _FENCED_BLOCK_RE.finditer(cleaned)]
    outside = _strip_fences(cleaned)

    code = ""
    say = ""
    canvas_raw: str | None = None

    # 1. Prefer python / py fenced block
    for lang, body in fences:
        if lang in ("python", "py") and body.strip():
            code = body.strip()
            break

    # 2. Check whole-response JSON wrapper {"code": ..., "say": ..., "canvas": ...}
    if not code and cleaned.startswith("{"):
        try:
            obj = json.loads(cleaned)
        except (ValueError, RecursionError):
            obj = None
        if isinstance(obj, dict) and isinstance(obj.get("code"), str):
            code = obj["code"].strip()
            if isinstance(obj.get("say"), str):
                say = obj["say"].strip()
            if "canvas" in obj and obj["canvas"] is not None:
                if isinstance(obj["canvas"], dict):
                    canvas_raw = json.dumps(obj["canvas"], ensure_ascii=False)
                elif isinstance(obj["canvas"], str) and obj["canvas"].strip():
                    canvas_raw = obj["canvas"].strip()

    # 3. Any other non-json/non-canvas fenced block
    if not code:
        for lang, body in fences:
            if lang not in ("json", "canvas") and body.strip():
                code = body.strip()
                break

    # 4. Raw fallback (strip SAY:/CANVAS: lines and json/canvas fences)
    if not code:
        raw_lines: list[str] = []
        for line in outside.splitlines():
            if _SAY_LINE_RE.match(line) or _CANVAS_LINE_RE.match(line):
                continue
            raw_lines.append(line)
        code = "\n".join(raw_lines).strip()

    # Extract SAY outside code fences
    if not say:
        m_say = _SAY_LINE_RE.search(outside)
        if m_say:
            say = m_say.group(1).strip()

    # Extract optional canvas JSON
    if canvas_raw is None:
        for lang, body in fences:
            if lang == "canvas" and body.strip():
                canvas_raw = body.strip()
                break
    if canvas_raw is None:
        for lang, body in fences:
            if lang == "json" and body.strip():
                try:
                    parsed = json.loads(body)
                except (ValueError, RecursionError):
                    parsed = None
                if isinstance(parsed, dict) and ("bg" in parsed or "shapes" in parsed):
                    canvas_raw = body.strip()
                    break
    if canvas_raw is None:
        m_canvas = _CANVAS_LINE_RE.search(outside)
        if m_canvas:
            canvas_raw = m_canvas.group(1).strip()

    return WriterOutput(code=code, say=say, canvas_raw=canvas_raw, raw=raw_text or "")


def parse_reviewer_response(raw_text: str) -> ReviewOutput:
    """Parse Reviewer JSON or tagged text into ReviewOutput, failing closed on ambiguity."""
    cleaned = brain.strip_think(raw_text or "").strip()
    if not cleaned:
        return ReviewOutput(
            decision="REQUEST_CHANGES",
            issues=["レビュー応答が空でした"],
            say="",
            raw=raw_text or "",
        )

    # Strategy 1: JSON (direct, fenced json, or balanced objects in prose)
    parsed_objs: list[dict[str, Any]] = []
    outside_text = ""
    fence_tag_text = ""
    scan_truncated = False

    try:
        direct = json.loads(cleaned)
        if isinstance(direct, dict) and ("decision" in direct or "verdict" in direct or "issues" in direct):
            parsed_objs = [direct]
    except (ValueError, RecursionError):
        pass

    if not parsed_objs:
        fenced_objs: list[dict[str, Any]] = []
        fenced_remnants: list[str] = []
        for m in _FENCED_BLOCK_RE.finditer(cleaned):
            lang = m.group(1).strip().lower()
            if lang in ("json", ""):
                body = m.group(2)
                try:
                    cand = json.loads(body.strip())
                except (ValueError, RecursionError):
                    cand = None
                if isinstance(cand, dict) and ("decision" in cand or "verdict" in cand or "issues" in cand):
                    fenced_objs.append(cand)
                elif cand is None:
                    emb_candidates, emb_truncated = _extract_json_objects_with_spans_checked(body)
                    if emb_truncated:
                        scan_truncated = True
                    emb_objs: list[tuple[dict[str, Any], int, int]] = []
                    for emb, start, end in emb_candidates:
                        if "decision" in emb or "verdict" in emb or "issues" in emb:
                            emb_objs.append((emb, start, end))
                    if emb_objs:
                        fenced_objs.extend(obj for obj, _, _ in emb_objs)
                        rem_pieces: list[str] = []
                        rem_cursor = 0
                        for _, start, end in emb_objs:
                            rem_pieces.append(body[rem_cursor:start])
                            rem_pieces.append("\n")
                            rem_cursor = end
                        rem_pieces.append(body[rem_cursor:])
                        rem_text = "".join(rem_pieces).strip()
                        if rem_text:
                            fenced_remnants.append(rem_text)
                    elif body.strip():
                        fenced_remnants.append(body)
        if fenced_remnants:
            fence_tag_text = "\n".join(fenced_remnants)
        if fenced_objs:
            parsed_objs = fenced_objs
            outside_text = _strip_fences(cleaned)
            # Also scan outside_text for unfenced prose JSON review objects so a
            # fenced APPROVE cannot mask a prose REQUEST_CHANGES.
            extra_prose: list[tuple[dict[str, Any], int, int]] = []
            prose_candidates, prose_truncated = _extract_json_objects_with_spans_checked(outside_text)
            if prose_truncated:
                scan_truncated = True
            for cand, start, end in prose_candidates:
                if "decision" in cand or "verdict" in cand or "issues" in cand:
                    extra_prose.append((cand, start, end))
            if extra_prose:
                parsed_objs.extend(obj for obj, _, _ in extra_prose)
                pieces: list[str] = []
                cursor = 0
                for _, start, end in extra_prose:
                    pieces.append(outside_text[cursor:start])
                    pieces.append("\n")
                    cursor = end
                pieces.append(outside_text[cursor:])
                outside_text = "".join(pieces)

    if not parsed_objs:
        prose_only = _strip_fences(cleaned)
        prose_objs: list[tuple[dict[str, Any], int, int]] = []
        prose_candidates, prose_truncated = _extract_json_objects_with_spans_checked(prose_only)
        if prose_truncated:
            scan_truncated = True
        for cand, start, end in prose_candidates:
            if "decision" in cand or "verdict" in cand or "issues" in cand:
                prose_objs.append((cand, start, end))
        if prose_objs:
            parsed_objs = [obj for obj, _, _ in prose_objs]
            pieces: list[str] = []
            cursor = 0
            for _, start, end in prose_objs:
                pieces.append(prose_only[cursor:start])
                pieces.append("\n")
                cursor = end
            pieces.append(prose_only[cursor:])
            outside_text = "".join(pieces)

    if parsed_objs:
        # Fail closed if the prose conflict scan was truncated or any candidate JSON object does not approve
        decision = (
            "APPROVE"
            if (not scan_truncated and all(_eval_json_decision(obj) == "APPROVE" for obj in parsed_objs))
            else "REQUEST_CHANGES"
        )

        # Also inspect any tagged DECISION/VERDICT lines outside the JSON
        if outside_text:
            outside_decisions, outside_malformed = _inspect_tagged_decisions(outside_text)
            if outside_malformed or any(d not in ("APPROVE", "APPROVED") for d in outside_decisions):
                decision = "REQUEST_CHANGES"
        if fence_tag_text:
            fence_decisions, fence_malformed = _inspect_tagged_decisions(fence_tag_text)
            if fence_malformed or any(d not in ("APPROVE", "APPROVED") for d in fence_decisions):
                decision = "REQUEST_CHANGES"

        issues: list[str] = []
        for obj in parsed_objs:
            raw_issues = obj.get("issues")
            if isinstance(raw_issues, list):
                for item in raw_issues:
                    s = str(item).strip()
                    if s:
                        issues.append(s)
                    if len(issues) >= 3:
                        break
            elif isinstance(raw_issues, str) and raw_issues.strip():
                issues.append(raw_issues.strip())
            if len(issues) >= 3:
                break
        issues = issues[:3]

        say = ""
        for obj in parsed_objs:
            raw_say = obj.get("say")
            if raw_say is None or not str(raw_say).strip():
                raw_say = obj.get("banter", "")
            cand_say = str(raw_say).strip() if raw_say is not None else ""
            if cand_say:
                say = cand_say
                break

        if outside_text:
            if not issues and decision == "REQUEST_CHANGES":
                issues = _extract_tagged_issues(outside_text)
            if not say:
                m_say = _SAY_LINE_RE.search(outside_text)
                if m_say:
                    say = m_say.group(1).strip()
        if not issues and decision == "REQUEST_CHANGES" and fence_tag_text:
            issues = _extract_tagged_issues(fence_tag_text)

        if decision == "REQUEST_CHANGES" and not issues:
            issues = ["修正点を明確にして再提出してください"]
        return ReviewOutput(decision=decision, issues=issues, say=say, raw=raw_text or "")

    # Strategy 2: Tagged-text fallback (DECISION|VERDICT: / ISSUES: / SAY|BANTER:)
    prose_for_tags = _strip_fences(cleaned)
    matched_decisions, has_malformed_tag = _inspect_tagged_decisions(prose_for_tags)
    fence_rejects = False
    if fence_tag_text:
        fence_decisions, fence_malformed = _inspect_tagged_decisions(fence_tag_text)
        if fence_malformed or any(d not in ("APPROVE", "APPROVED") for d in fence_decisions):
            fence_rejects = True
    m_say = _SAY_LINE_RE.search(prose_for_tags)
    say = m_say.group(1).strip() if m_say else ""
    issues_found = _extract_tagged_issues(prose_for_tags)

    if (
        not scan_truncated
        and not has_malformed_tag
        and not fence_rejects
        and matched_decisions
        and all(d in ("APPROVE", "APPROVED") for d in matched_decisions)
    ):
        decision = "APPROVE"
    else:
        decision = "REQUEST_CHANGES"

    if decision == "REQUEST_CHANGES" and not issues_found:
        issues_found = ["レビュー応答を解析できませんでした"]

    return ReviewOutput(decision=decision, issues=issues_found, say=say, raw=raw_text or "")


def _build_writer_messages(
    topic: str,
    round_num: int,
    *,
    allow_canvas: bool,
    prev_code: str = "",
    prev_static: sandbox.StaticReport | None = None,
    prev_sandbox: sandbox.SandboxResult | None = None,
    prev_issues: list[str] | None = None,
) -> list[dict[str, str]]:
    canvas_hint = (
        "\n任意で、画面演出用の ```json ... ``` ブロックに "
        '{"bg":[r,g,b],"shapes":[...]} (rect/circle/ellipse/line のみ) を添えてもよい。'
        if allow_canvas
        else ""
    )
    system = (
        "あなたはローカルLLMコンビの書き手(Writer)です。\n"
        "Python 3 標準ライブラリのみで動く安全で簡潔なコードを書いてください。\n"
        "禁止事項: subprocess, os, sys, socket, http, urllib, ctypes, pickle, importlib, "
        "eval, exec, compile, open, __import__, dunder脱出, 機密パス(/etc/, service.json, ~/.ssh 等)。\n"
        "出力形式:\n"
        "1) 必ず ```python ... ``` コードブロックでPythonコードを示す。\n"
        "2) ブロック外に `SAY: <短い日本語の掛け合い一言>` を1行書く。"
        f"{canvas_hint}"
    )

    if round_num == 1 or not prev_code:
        user = f"お題: {topic}\nまずは最小構成の初稿を書いてください。"
    else:
        parts = [
            f"お題: {topic}",
            f"ラウンド {round_num}: 前回の指摘と検査結果を踏まえて修正版を出してください。",
            "--- 前回のコード ---",
            f"```python\n{prev_code}\n```",
        ]
        if prev_static is not None:
            parts.append("--- 静的検査結果 ---")
            parts.append(prev_static.summary_text())
        if prev_sandbox is not None and prev_sandbox.mode == "sandbox":
            parts.append("--- サンドボックス実行結果 ---")
            parts.append(
                f"executed={prev_sandbox.executed} ok={prev_sandbox.ok} "
                f"error={prev_sandbox.error} stderr={prev_sandbox.stderr[:200]}"
            )
        if prev_issues:
            parts.append("--- レビュアー指摘 ---")
            for idx, iss in enumerate(prev_issues[:3], 1):
                parts.append(f"{idx}. {iss}")
        user = "\n".join(parts)

    return [
        {"role": "system", "content": system},
        {"role": "user", "content": user},
    ]


def _build_reviewer_messages(
    topic: str,
    round_num: int,
    code: str,
    static_report: sandbox.StaticReport,
    sandbox_res: sandbox.SandboxResult,
) -> list[dict[str, str]]:
    system = (
        "あなたはローカルLLMコンビのレビュアー(Reviewer)です。\n"
        "コードの安全性・簡潔さ・お題との合致をレビューし、必ず以下のJSON形式で返答してください:\n"
        '{"decision": "APPROVE" または "REQUEST_CHANGES", "issues": ["最大3件の短い指摘"], "say": "短い日本語の掛け合い一言"}\n'
        "静的検査やサンドボックスがFAILEDの場合は絶対にAPPROVEしないでください。"
    )
    parts = [
        f"お題: {topic}",
        f"ラウンド: {round_num}",
        "--- 提案コード ---",
        f"```python\n{code}\n```",
        "--- ホスト静的検査結果 ---",
        static_report.summary_text(),
    ]
    if sandbox_res.mode == "sandbox":
        parts.append("--- サンドボックス実行結果 ---")
        parts.append(
            f"executed={sandbox_res.executed} ok={sandbox_res.ok} "
            f"rc={sandbox_res.returncode} error={sandbox_res.error} "
            f"stdout={sandbox_res.stdout[:200]} stderr={sandbox_res.stderr[:200]}"
        )
    else:
        parts.append("--- 実行モード ---\nexec_mode=none (非実行・静的検査のみ)")

    return [
        {"role": "system", "content": system},
        {"role": "user", "content": "\n".join(parts)},
    ]


def _broadcast(
    spool_obj: spool.Spool,
    *,
    round_num: int,
    speaker: str,
    text: str,
    kind: str,
    role: str,
    brain_label: str,
    topic: str,
    model: str = "",
    machine: str = "",
    tok_s: float | None = None,
    no_air: bool = False,
    ack_timeout: float = 45.0,
    stop_event: threading.Event | None = None,
) -> int:
    seq = spool_obj.write(
        round_num,
        speaker,
        text,
        kind=kind,
        brain=brain_label,
        topic=topic,
        role=role,
        model=model,
        machine=machine,
        tok_s=tok_s,
    )
    if not no_air and ack_timeout > 0:
        spool_obj.wait_done(seq, timeout=ack_timeout, stop_event=stop_event)
    return seq


def _call_with_failover(
    role_label: str,
    primary: brain.Brain,
    fallback: brain.Brain | None,
    messages: list[dict[str, str]],
    *,
    stream: bool,
    timeout: float,
    spool_obj: spool.Spool,
    round_num: int,
    topic: str,
    ack_timeout: float,
    no_air: bool,
    stop_event: threading.Event | None,
    failovers: list[dict[str, Any]],
) -> tuple[brain.BrainResponse, brain.Brain]:
    try:
        resp = primary.chat_messages(messages, stream=stream, timeout=timeout)
        return (resp, primary)
    except brain.BrainError as err_primary:
        fb_name = fallback.name if fallback is not None else ""
        failovers.append(
            {
                "round": round_num,
                "role": role_label,
                "failed_node": primary.name,
                "failed_url": primary.base_url,
                "error_kind": err_primary.kind,
                "http_code": err_primary.http_code,
                "fallback_node": fb_name,
            }
        )
        if fallback is None or fallback is primary:
            raise _DualBrainFailure(f"{primary.name} failed ({err_primary.kind}) with no fallback") from err_primary

        notice = f"{primary.name}応答なし({err_primary.kind})。{fallback.name}が代役で続行します"
        _broadcast(
            spool_obj,
            round_num=round_num,
            speaker=MC_SPEAKER,
            text=notice,
            kind="mc",
            role="mc",
            brain_label="mc",
            topic=topic,
            no_air=no_air,
            ack_timeout=ack_timeout,
            stop_event=stop_event,
        )

        failover_messages = list(messages)
        if failover_messages and failover_messages[0].get("role") == "system":
            failover_messages[0] = {
                "role": "system",
                "content": f"[代役モード: {primary.name} 障害のため一時代行]\n" + failover_messages[0]["content"],
            }
        try:
            resp_fb = fallback.chat_messages(failover_messages, stream=stream, timeout=timeout)
            return (resp_fb, fallback)
        except brain.BrainError as err_fb:
            raise _DualBrainFailure(
                f"both brains failed: primary={primary.name}({err_primary.kind}), "
                f"fallback={fallback.name}({err_fb.kind})"
            ) from err_fb


def _create_unique_proposal_dir(work_dir: Path) -> tuple[str, Path]:
    base_dir = work_dir / "duo" / "proposals"
    base_dir.mkdir(parents=True, exist_ok=True)
    base_stamp = datetime.now().strftime("%Y%m%d_%H%M%S_%f")
    stamp = base_stamp
    for suffix in range(0, 100):
        cand_stamp = stamp if suffix == 0 else f"{base_stamp}_{suffix:02d}"
        cand_dir = base_dir / cand_stamp
        try:
            cand_dir.mkdir(parents=False, exist_ok=False)
            return (cand_stamp, cand_dir)
        except FileExistsError:
            continue
    raise RuntimeError(f"failed to allocate unique proposal directory under {base_dir}")


def _render_review_markdown(
    *,
    stamp: str,
    config: LoopConfig,
    status: str,
    approved: bool,
    static_ok: bool,
    writer_model: str,
    reviewer_model: str,
    failovers: list[dict[str, Any]],
    history: list[dict[str, Any]],
) -> str:
    lines = [
        f"# Duo Review Report ({stamp})",
        "",
        f"- **Topic**: {config.topic}",
        f"- **Status**: `{status}` (approved=`{approved}`, static_ok=`{static_ok}`)",
        f"- **Exec Mode**: `{config.exec_mode}`",
        f"- **Writer**: `{config.writer_name}` ({config.writer_url}, model=`{writer_model}`)",
        f"- **Reviewer**: `{config.reviewer_name}` ({config.reviewer_url}, model=`{reviewer_model}`)",
        f"- **Failovers**: {len(failovers)}",
    ]
    if status == "security_rejected":
        lines.extend(
            [
                "",
                "> **SECURITY REJECTED**: Static check or sandbox gate failed. "
                "Code was saved for inspection only and was NEVER executed on host.",
            ]
        )
    if failovers:
        lines.extend(["", "## Failovers"])
        for fo in failovers:
            lines.append(
                f"- R{fo['round']} ({fo['role']}): `{fo['failed_node']}` failed "
                f"(`{fo['error_kind']}`) -> fallback `{fo['fallback_node']}`"
            )

    lines.extend(["", "## Rounds"])
    for item in history:
        lines.append(f"### Round {item['round']}")
        lines.append(f"- **Writer ({item['writer_node']})**: {item['writer_say']}")
        lines.append(f"- **Static Check**: `{item['static_summary'].splitlines()[0]}`")
        if item.get("static_findings"):
            for f in item["static_findings"][:10]:
                lines.append(f"  - [{f['severity'].upper()}] L{f['line']}:{f['col']} ({f['rule']}): {f['message']}")
        sb = item.get("sandbox") or {}
        if sb.get("mode") == "sandbox":
            lines.append(
                f"- **Sandbox**: executed=`{sb.get('executed')}` ok=`{sb.get('ok')}` "
                f"error=`{sb.get('error', '')}`"
            )
        lines.append(
            f"- **Reviewer ({item['reviewer_node']})**: `{item['decision']}` "
            f"(security_override=`{item['security_override']}`) — {item['reviewer_say']}"
        )
        for iss in item.get("issues") or []:
            lines.append(f"  - Issue: {iss}")
        lines.append("")

    return "\n".join(lines).rstrip() + "\n"


def run_cycle(
    config: LoopConfig,
    *,
    writer: brain.Brain | None = None,
    reviewer: brain.Brain | None = None,
    spool_obj: spool.Spool | None = None,
    cycle_index: int = 1,
    stop_event: threading.Event | None = None,
) -> CycleResult:
    """Execute one full Draft -> Static Check -> Review -> Revise cycle."""
    use_stream = not config.no_stream
    w_brain = writer or brain.Brain(
        config.writer_url,
        model=config.writer_model,
        name=config.writer_name,
        timeout=config.timeout,
        stream=use_stream,
    )
    r_brain = reviewer or brain.Brain(
        config.reviewer_url,
        model=config.reviewer_model,
        name=config.reviewer_name,
        timeout=config.timeout,
        stream=use_stream,
    )
    sp = spool_obj or spool.Spool(config.work, no_air=config.no_air)

    failovers: list[dict[str, Any]] = []
    history: list[dict[str, Any]] = []
    last_code = ""
    last_static: sandbox.StaticReport | None = None
    last_sandbox: sandbox.SandboxResult | None = None
    last_issues: list[str] = []
    approved = False
    canvas_written = False
    rounds_completed = 0

    for round_num in range(1, max(1, config.max_rounds) + 1):
        if stop_event is not None and stop_event.is_set():
            return CycleResult(
                status="aborted",
                approved=False,
                static_ok=bool(last_static.ok) if last_static else False,
                rounds_completed=rounds_completed,
                proposal_dir=None,
                code=last_code,
                canvas_written=canvas_written,
                failovers=failovers,
                history=history,
                error="stopped by stop_event",
            )

        # 1. Writer turn
        writer_msgs = _build_writer_messages(
            config.topic,
            round_num,
            allow_canvas=config.allow_canvas,
            prev_code=last_code,
            prev_static=last_static,
            prev_sandbox=last_sandbox,
            prev_issues=last_issues,
        )
        try:
            w_resp, w_actual = _call_with_failover(
                "writer",
                w_brain,
                r_brain,
                writer_msgs,
                stream=use_stream,
                timeout=config.timeout,
                spool_obj=sp,
                round_num=round_num,
                topic=config.topic,
                ack_timeout=config.ack_timeout,
                no_air=config.no_air,
                stop_event=stop_event,
                failovers=failovers,
            )
        except _DualBrainFailure as exc:
            _broadcast(
                sp,
                round_num=round_num,
                speaker=MC_SPEAKER,
                text="2台とも応答不能のため、このサイクルを安全中断します",
                kind="mc",
                role="mc",
                brain_label="mc",
                topic=config.topic,
                no_air=config.no_air,
                ack_timeout=config.ack_timeout,
                stop_event=stop_event,
            )
            return CycleResult(
                status="aborted",
                approved=False,
                static_ok=False,
                rounds_completed=rounds_completed,
                proposal_dir=None,
                code="",
                canvas_written=False,
                failovers=failovers,
                history=history,
                error=str(exc),
            )

        writer_out = parse_writer_response(w_resp.text)
        writer_say = writer_out.say or f"ラウンド{round_num}の案を書いたよ"
        last_code = writer_out.code

        _broadcast(
            sp,
            round_num=round_num,
            speaker=w_actual.name,
            text=writer_say,
            kind="llm",
            role="maru3",
            brain_label="writer",
            topic=config.topic,
            model=w_resp.model,
            machine=w_actual.name,
            tok_s=w_resp.tok_s,
            no_air=config.no_air,
            ack_timeout=config.ack_timeout,
            stop_event=stop_event,
        )

        # 2. Layer 0 Static AST Check (ALWAYS runs)
        static_report = sandbox.check_python_code(writer_out.code)
        last_static = static_report
        if not static_report.ok:
            _broadcast(
                sp,
                round_num=round_num,
                speaker=MC_SPEAKER,
                text=f"静的検査で{len(static_report.errors())}件の警告を検出しました。修正を促します",
                kind="mc",
                role="mc",
                brain_label="mc",
                topic=config.topic,
                no_air=config.no_air,
                ack_timeout=config.ack_timeout,
                stop_event=stop_event,
            )

        # 3. Layer 1 Sandbox (OPT-IN only; default exec_mode="none" never executes)
        if config.exec_mode == "sandbox" and static_report.ok:
            sandbox_res = sandbox.run_in_sandbox(
                writer_out.code,
                exec_mode="sandbox",
                docker_image=config.sandbox_image,
            )
        else:
            sandbox_res = sandbox.run_in_sandbox(writer_out.code, exec_mode="none")
        last_sandbox = sandbox_res

        # 4. Reviewer turn
        reviewer_msgs = _build_reviewer_messages(
            config.topic,
            round_num,
            writer_out.code,
            static_report,
            sandbox_res,
        )
        try:
            r_resp, r_actual = _call_with_failover(
                "reviewer",
                r_brain,
                w_brain,
                reviewer_msgs,
                stream=use_stream,
                timeout=config.timeout,
                spool_obj=sp,
                round_num=round_num,
                topic=config.topic,
                ack_timeout=config.ack_timeout,
                no_air=config.no_air,
                stop_event=stop_event,
                failovers=failovers,
            )
        except _DualBrainFailure as exc:
            _broadcast(
                sp,
                round_num=round_num,
                speaker=MC_SPEAKER,
                text="レビュアー側も含め応答不能のため安全中断します",
                kind="mc",
                role="mc",
                brain_label="mc",
                topic=config.topic,
                no_air=config.no_air,
                ack_timeout=config.ack_timeout,
                stop_event=stop_event,
            )
            return CycleResult(
                status="aborted",
                approved=False,
                static_ok=static_report.ok,
                rounds_completed=rounds_completed,
                proposal_dir=None,
                code="",
                canvas_written=False,
                failovers=failovers,
                history=history,
                error=str(exc),
            )

        review_out = parse_reviewer_response(r_resp.text)

        # 5. Mandatory Security Override (Reviewer CANNOT override failed static/sandbox gate)
        security_override = False
        if not static_report.ok and review_out.decision == "APPROVE":
            review_out.decision = "REQUEST_CHANGES"
            security_override = True
            first_err = static_report.errors()[0].message if static_report.errors() else "static check failed"
            review_out.issues = ([f"静的検査不合格: {first_err}"] + review_out.issues)[:3]

        if config.exec_mode == "sandbox" and not sandbox_res.ok and review_out.decision == "APPROVE":
            review_out.decision = "REQUEST_CHANGES"
            security_override = True
            reason = sandbox_res.error or sandbox_res.stderr[:120] or "sandbox failed"
            review_out.issues = ([f"sandbox failed: {reason}"] + review_out.issues)[:3]

        reviewer_say = review_out.say or (
            "よし、安全で綺麗にまとまってる。承認するよ"
            if review_out.decision == "APPROVE"
            else "ここを直してもう一度出してみて"
        )
        _broadcast(
            sp,
            round_num=round_num,
            speaker=r_actual.name,
            text=reviewer_say,
            kind="llm",
            role="robo",
            brain_label="reviewer",
            topic=config.topic,
            model=r_resp.model,
            machine=r_actual.name,
            tok_s=r_resp.tok_s,
            no_air=config.no_air,
            ack_timeout=config.ack_timeout,
            stop_event=stop_event,
        )

        # 6. Optional Canvas Update (--allow-canvas)
        canvas_errors: list[str] = []
        if config.allow_canvas and writer_out.canvas_raw is not None and static_report.ok:
            ok_c, errs_c, canvas_dict = sandbox.validate_canvas(writer_out.canvas_raw)
            if ok_c and canvas_dict is not None:
                sandbox.write_canvas_atomic(config.work, canvas_dict)
                canvas_written = True
            else:
                canvas_errors = errs_c

        rounds_completed = round_num
        last_issues = list(review_out.issues)

        history.append(
            {
                "round": round_num,
                "writer_node": w_actual.name,
                "writer_model": w_resp.model,
                "writer_say": writer_say,
                "writer_ttft_ms": w_resp.ttft_ms,
                "writer_gen_ms": w_resp.gen_ms,
                "writer_tok_s": w_resp.tok_s,
                "static_ok": static_report.ok,
                "static_summary": static_report.summary_text(),
                "static_findings": [asdict(f) for f in static_report.findings],
                "sandbox": asdict(sandbox_res),
                "reviewer_node": r_actual.name,
                "reviewer_model": r_resp.model,
                "reviewer_say": reviewer_say,
                "reviewer_ttft_ms": r_resp.ttft_ms,
                "reviewer_gen_ms": r_resp.gen_ms,
                "reviewer_tok_s": r_resp.tok_s,
                "decision": review_out.decision,
                "issues": list(review_out.issues),
                "security_override": security_override,
                "canvas_errors": canvas_errors,
            }
        )

        if review_out.decision == "APPROVE":
            approved = True
            break

    final_static_ok = bool(last_static.ok) if last_static is not None else False
    if approved:
        final_status = "approved"
    elif not final_static_ok or (config.exec_mode == "sandbox" and last_sandbox is not None and not last_sandbox.ok):
        final_status = "security_rejected"
    else:
        final_status = "max_rounds"

    stamp, proposal_dir = _create_unique_proposal_dir(Path(config.work))
    code_text = last_code.rstrip("\n") + "\n" if last_code else ""
    _write_text_utf8_safe(proposal_dir / "proposal.py", code_text)

    review_md = _render_review_markdown(
        stamp=stamp,
        config=config,
        status=final_status,
        approved=approved,
        static_ok=final_static_ok,
        writer_model=w_brain.model or "local-model",
        reviewer_model=r_brain.model or "local-model",
        failovers=failovers,
        history=history,
    )
    _write_text_utf8_safe(proposal_dir / "review.md", review_md)

    _write_text_utf8_safe(
        proposal_dir / "history.json",
        json.dumps(history, ensure_ascii=False, indent=2) + "\n",
    )

    meta = {
        "stamp": stamp,
        "cycle_index": cycle_index,
        "topic": config.topic,
        "status": final_status,
        "approved": approved,
        "static_ok": final_static_ok,
        "rounds_completed": rounds_completed,
        "max_rounds": config.max_rounds,
        "exec_mode": config.exec_mode,
        "writer_url": w_brain.base_url,
        "writer_model": w_brain.model or "local-model",
        "reviewer_url": r_brain.base_url,
        "reviewer_model": r_brain.model or "local-model",
        "failovers": failovers,
        "canvas_written": canvas_written,
        "created_ts_ms": int(time.time() * 1000),
    }
    _write_text_utf8_safe(
        proposal_dir / "meta.json",
        json.dumps(meta, ensure_ascii=False, indent=2) + "\n",
    )

    mc_done = (
        f"サイクル{cycle_index}完了: 承認済み提案を保存しました"
        if approved
        else f"サイクル{cycle_index}終了({final_status}): 提案を保存しました"
    )
    _broadcast(
        sp,
        round_num=rounds_completed,
        speaker=MC_SPEAKER,
        text=mc_done,
        kind="mc",
        role="mc",
        brain_label="mc",
        topic=config.topic,
        no_air=config.no_air,
        ack_timeout=config.ack_timeout,
        stop_event=stop_event,
    )

    return CycleResult(
        status=final_status,
        approved=approved,
        static_ok=final_static_ok,
        rounds_completed=rounds_completed,
        proposal_dir=proposal_dir,
        code=last_code,
        canvas_written=canvas_written,
        failovers=failovers,
        history=history,
    )


def run_loop(
    config: LoopConfig,
    *,
    stop_event: threading.Event | None = None,
) -> list[CycleResult]:
    """Run one or more review cycles (cycles==0 loops continuously until stop_event/interrupt)."""
    use_stream = not config.no_stream
    writer = brain.Brain(
        config.writer_url,
        model=config.writer_model,
        name=config.writer_name,
        timeout=config.timeout,
        stream=use_stream,
    )
    reviewer = brain.Brain(
        config.reviewer_url,
        model=config.reviewer_model,
        name=config.reviewer_name,
        timeout=config.timeout,
        stream=use_stream,
    )
    sp = spool.Spool(config.work, no_air=config.no_air)

    results: list[CycleResult] = []
    cycle_idx = 0
    while True:
        if stop_event is not None and stop_event.is_set():
            break
        cycle_idx += 1
        res = run_cycle(
            config,
            writer=writer,
            reviewer=reviewer,
            spool_obj=sp,
            cycle_index=cycle_idx,
            stop_event=stop_event,
        )
        results.append(res)
        if config.cycles > 0 and cycle_idx >= config.cycles:
            break
        if res.status == "aborted":
            break
    return results


def build_arg_parser() -> argparse.ArgumentParser:
    """Build CLI argument parser matching PROJECT.md § Interface Contracts #3."""
    p = argparse.ArgumentParser(
        prog="review_loop",
        description="Dual local-LLM Draft -> Static Check -> Review -> Revise self-orchestration loop (No Gate, No Exec).",
    )
    p.add_argument("--writer-url", default="http://127.0.0.1:8090/v1", help="Writer OpenAI-compatible base URL")
    p.add_argument("--reviewer-url", default="http://127.0.0.1:8080/v1", help="Reviewer OpenAI-compatible base URL")
    p.add_argument("--writer-model", default="", help="Writer model ID (empty = auto-detect via /v1/models)")
    p.add_argument("--reviewer-model", default="", help="Reviewer model ID (empty = auto-detect via /v1/models)")
    p.add_argument("--writer-name", default="Mac", help="Writer speaker name (<=20 chars)")
    p.add_argument("--reviewer-name", default="PC", help="Reviewer speaker name (<=20 chars)")
    p.add_argument("--work", default="./work", help="Shared work directory for spool/ack/canvas/proposals")
    p.add_argument("--topic", default=DEFAULT_TOPIC, help="Topic/task for the dual-LLM cycle")
    p.add_argument("--max-rounds", type=int, default=3, help="Max Draft/Review rounds per cycle (>=1)")
    p.add_argument("--timeout", type=float, default=30.0, help="Per-LLM-call timeout in seconds (>0)")
    p.add_argument("--ack-timeout", type=float, default=45.0, help="Spool ack wait timeout in seconds (>=0; 0 skips wait)")
    p.add_argument(
        "--exec-mode",
        choices=("none", "sandbox"),
        default="none",
        help="Execution policy: 'none' (default, static check only) or 'sandbox' (OS-level isolation, fail-closed)",
    )
    p.add_argument(
        "--sandbox-image",
        default=sandbox.DEFAULT_SANDBOX_IMAGE,
        help="Docker image for Linux --exec-mode sandbox",
    )
    p.add_argument("--no-air", action="store_true", help="Log banter to stdout without touching manzai_spool/")
    p.add_argument("--no-stream", action="store_true", help="Use stream=False JSON responses instead of SSE")
    p.add_argument("--allow-canvas", action="store_true", help="Allow validated atomic writes to <work>/canvas.json")
    p.add_argument("--cycles", type=int, default=1, help="Number of cycles to run (0 = continuous until interrupt)")
    return p


def main(argv: list[str] | None = None) -> int:
    """CLI entrypoint."""
    parser = build_arg_parser()
    args = parser.parse_args(argv)

    if args.max_rounds < 1:
        parser.error("--max-rounds must be >= 1")
    if not math.isfinite(args.timeout) or args.timeout <= 0:
        parser.error("--timeout must be a finite number > 0")
    if not math.isfinite(args.ack_timeout) or args.ack_timeout < 0:
        parser.error("--ack-timeout must be a finite number >= 0")
    if args.cycles < 0:
        parser.error("--cycles must be >= 0")
    for flag, url_val in (("--writer-url", args.writer_url), ("--reviewer-url", args.reviewer_url)):
        try:
            brain.normalize_base_url(url_val)
        except ValueError as exc:
            parser.error(f"{flag}: {exc}")
    if not (args.writer_name or "").strip():
        parser.error("--writer-name must not be empty")
    if not (args.reviewer_name or "").strip():
        parser.error("--reviewer-name must not be empty")
    try:
        sandbox.validate_docker_image(args.sandbox_image)
    except ValueError as exc:
        parser.error(f"--sandbox-image: {exc}")

    cfg = LoopConfig(
        writer_url=args.writer_url,
        reviewer_url=args.reviewer_url,
        writer_model=args.writer_model,
        reviewer_model=args.reviewer_model,
        writer_name=args.writer_name,
        reviewer_name=args.reviewer_name,
        work=Path(args.work),
        topic=args.topic,
        max_rounds=args.max_rounds,
        timeout=args.timeout,
        ack_timeout=args.ack_timeout,
        exec_mode=args.exec_mode,
        sandbox_image=args.sandbox_image,
        no_air=args.no_air,
        no_stream=args.no_stream,
        allow_canvas=args.allow_canvas,
        cycles=args.cycles,
    )

    try:
        results = run_loop(cfg)
    except KeyboardInterrupt:
        return 130

    if not results or any(r.status == "aborted" for r in results):
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
