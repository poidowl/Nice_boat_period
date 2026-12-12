#!/usr/bin/env python3
"""Atomic writer for <work>/llm_io_trace.json used by Rust overlays (left IN/OUT tracer & canvas VLM scan)."""
from __future__ import annotations

import json
import os
import time
from pathlib import Path

TRACE_FILE = "llm_io_trace.json"


def _now_ms() -> int:
    return int(time.time() * 1000)


def _clean_str(val: object, max_len: int = 96) -> str:
    s = " ".join(str(val or "").replace("\n", " ").replace("\r", " ").split())
    return s[:max_len]


def read_trace(work: str | Path) -> dict:
    p = Path(work) / TRACE_FILE
    try:
        d = json.loads(p.read_text(encoding="utf-8"))
        if isinstance(d, dict):
            return d
    except (OSError, ValueError):
        pass
    return {}


def write_trace(work: str | Path, **updates) -> dict:
    """Merge updates into <work>/llm_io_trace.json atomically. Never raises on I/O errors."""
    w = Path(work)
    cur = read_trace(w)
    now = _now_ms()
    cur["ts_ms"] = now
    str_limits = {
        "actor": 24,
        "actor_label": 32,
        "state": 16,
        "layer": 16,
        "title_ja": 40,
        "in_ja": 72,
        "in_en": 72,
        "out_ja": 72,
        "out_en": 72,
        "updated_badge": 32,
        "showcase_title": 40,
    }
    int_keys = ("turn", "max_turns", "lines", "vision_ts_ms", "updated_ts_ms")
    bool_keys = ("showcase_active",)
    for k, v in updates.items():
        if v is None:
            continue
        if k in str_limits:
            cur[k] = _clean_str(v, str_limits[k])
        elif k in int_keys:
            try:
                cur[k] = max(0, int(v))
            except (TypeError, ValueError):
                pass
        elif k in bool_keys:
            cur[k] = bool(v)
    if updates.get("mark_vision"):
        cur["vision_ts_ms"] = now
    if updates.get("mark_updated"):
        cur["updated_ts_ms"] = now
    try:
        w.mkdir(parents=True, exist_ok=True)
        tmp = w / f".{TRACE_FILE}.{os.getpid()}.tmp"
        tmp.write_text(json.dumps(cur, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
        os.replace(tmp, w / TRACE_FILE)
    except OSError:
        pass
    return cur
