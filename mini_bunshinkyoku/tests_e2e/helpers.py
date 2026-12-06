"""Shared opaque-box E2E test harness for sing_like_talkin (Python 3 stdlib only).

Provides:
- Path discovery and fail-closed require helpers (binary, ffmpeg, duo)
- MockLLMServer: local ephemeral-port OpenAI-compatible HTTP + SSE server with
  scripted queues, dynamic callbacks, request recording, and fault injection
- Adaptive Writer / Reviewer response builders
- TempWorkDir, spool/ack/canvas helpers, and MockSpoolConsumer
- ManagedProcess with POSIX process-group SIGTERM->SIGKILL teardown
- Fake docker PATH shim generator for opaque-box Layer 1 sandbox verification
- MP4 header (+ optional ffprobe) validator
- CLI `--selfcheck` entrypoint (`python3 -m tests_e2e.helpers --selfcheck`)
"""

from __future__ import annotations

import argparse
import http.server
import json
import os
import re
import shutil
import signal
import socket
import stat
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import urllib.error
import urllib.request
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Callable

REPO_ROOT = Path(__file__).resolve().parents[2]
MINI_ROOT = REPO_ROOT / "mini_bunshinkyoku"
DUO_DIR = MINI_ROOT / "duo"
REVIEW_LOOP_PY = DUO_DIR / "review_loop.py"
VERIFY_SCRIPT = MINI_ROOT / "scripts" / "verify_before_push.sh"
DEFAULT_SHELF_DIR = MINI_ROOT / "work" / "shelf"
DEFAULT_SCRIPTS_DIR = MINI_ROOT / "scripts"

VALID_CANVAS_KINDS = frozenset({"rect", "circle", "ellipse", "line"})
VALID_ROLES = frozenset({"maru3", "robo", "mc"})
VALID_SPOOL_KINDS = frozenset({"llm", "mc"})


# ---------------------------------------------------------------------------
# Environment & Fail-Closed Require Helpers
# ---------------------------------------------------------------------------


def find_binary() -> Path | None:
    """Locate mini_bunshinkyoku binary in priority order."""
    env_bin = os.environ.get("MINI_BUNSHINKYOKU_BIN")
    if env_bin:
        p = Path(env_bin)
        if p.is_file() and os.access(p, os.X_OK):
            return p
    for rel in ("target/release/mini_bunshinkyoku", "target/debug/mini_bunshinkyoku"):
        p = MINI_ROOT / rel
        if p.is_file() and os.access(p, os.X_OK):
            return p
    return None


def ffmpeg_available() -> bool:
    return shutil.which("ffmpeg") is not None


def ffprobe_available() -> bool:
    return shutil.which("ffprobe") is not None


def require_binary(test_case: unittest.TestCase) -> Path:
    """Fail closed (never skip) if mini_bunshinkyoku binary is not built."""
    binary = find_binary()
    if binary is None:
        test_case.fail(
            "mini_bunshinkyoku binary not found (checked MINI_BUNSHINKYOKU_BIN, "
            f"{MINI_ROOT / 'target/release/mini_bunshinkyoku'}, "
            f"{MINI_ROOT / 'target/debug/mini_bunshinkyoku'}); "
            "run `cargo build --release` in mini_bunshinkyoku/"
        )
    assert binary is not None
    return binary


def require_ffmpeg(test_case: unittest.TestCase) -> str:
    """Fail closed by default if ffmpeg is missing; skip only if E2E_ALLOW_NO_FFMPEG=1."""
    path = shutil.which("ffmpeg")
    if path is None:
        if os.environ.get("E2E_ALLOW_NO_FFMPEG") == "1":
            test_case.skipTest("ffmpeg not found on PATH (skipped via E2E_ALLOW_NO_FFMPEG=1)")
        test_case.fail("ffmpeg not found on PATH; required for MP4 broadcast E2E tests")
    assert path is not None
    return path


def require_duo(test_case: unittest.TestCase) -> Path:
    """Fail closed (never skip) if mini_bunshinkyoku/duo/review_loop.py is missing."""
    if not REVIEW_LOOP_PY.is_file():
        test_case.fail(
            f"duo/review_loop.py not found at {REVIEW_LOOP_PY}; "
            "Python dual-LLM package (M2) is required"
        )
    return REVIEW_LOOP_PY


def require_broadcast_env(test_case: unittest.TestCase) -> Path:
    """Require both ffmpeg and mini_bunshinkyoku binary (fail-closed)."""
    require_ffmpeg(test_case)
    return require_binary(test_case)


def get_closed_port() -> int:
    """Return an ephemeral localhost port that is immediately closed (connection refused)."""
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return int(s.getsockname()[1])


# ---------------------------------------------------------------------------
# Mock OpenAI-Compatible HTTP / SSE Server
# ---------------------------------------------------------------------------


@dataclass
class ScriptedResponse:
    content: str = ""
    status: int = 200
    raw_body: str | None = None
    chunk_size: int = 16
    delay_sec: float = 0.0
    chunk_delay_sec: float = 0.0
    drop_connection: bool = False
    drop_mid_stream: bool = False
    model: str | None = None
    sse_comments: list[str] = field(default_factory=list)
    sse_empty_delta: bool = False
    sse_omit_done: bool = False
    sse_raw_chunks: list[bytes] | None = None


@dataclass
class RecordedRequest:
    method: str
    path: str
    headers: dict[str, str]
    raw_body: bytes
    json_body: dict[str, Any] | None
    timestamp: float


ResponseItem = ScriptedResponse | Callable[[dict[str, Any] | None, int], ScriptedResponse]


class _QuietThreadingHTTPServer(http.server.ThreadingHTTPServer):
    allow_reuse_address = True
    daemon_threads = True


class MockLLMServer:
    """Local ephemeral-port OpenAI-compatible HTTP + SSE mock server."""

    def __init__(
        self,
        model_id: str = "mock-local-llm",
        responses: list[ResponseItem] | None = None,
        default_response: ResponseItem | None = None,
        online: bool = True,
        offline_mode: str = "http_500",
        models_status: int = 200,
        models_raw_body: str | None = None,
    ) -> None:
        self.model_id = model_id
        self._lock = threading.Lock()
        self._shutdown_event = threading.Event()
        self._queue: list[ResponseItem] = list(responses or [])
        self._default_response: ResponseItem = (
            default_response
            if default_response is not None
            else ScriptedResponse(content="OK")
        )
        self._online = online
        self._offline_mode = offline_mode
        self._models_status = models_status
        self._models_raw_body = models_raw_body
        self._call_count = 0
        self._requests: list[RecordedRequest] = []
        self._server: _QuietThreadingHTTPServer | None = None
        self._thread: threading.Thread | None = None
        self.port: int = 0

    @property
    def base_url(self) -> str:
        return f"http://127.0.0.1:{self.port}/v1"

    def is_online(self) -> bool:
        with self._lock:
            return self._online

    def set_online(self, online: bool, offline_mode: str = "http_500") -> None:
        with self._lock:
            self._online = online
            self._offline_mode = offline_mode

    def set_models_fault(self, status: int = 200, raw_body: str | None = None) -> None:
        with self._lock:
            self._models_status = status
            self._models_raw_body = raw_body

    def enqueue(self, *items: ResponseItem) -> None:
        with self._lock:
            self._queue.extend(items)

    def requests(self) -> list[RecordedRequest]:
        with self._lock:
            return list(self._requests)

    def chat_requests(self) -> list[RecordedRequest]:
        with self._lock:
            return [r for r in self._requests if r.path.endswith("/chat/completions")]

    def models_requests(self) -> list[RecordedRequest]:
        with self._lock:
            return [r for r in self._requests if r.path.endswith("/models")]

    def clear_requests(self) -> None:
        with self._lock:
            self._requests.clear()

    def _record(self, method: str, path: str, headers: dict[str, str], raw_body: bytes) -> dict[str, Any] | None:
        parsed: dict[str, Any] | None = None
        if raw_body:
            try:
                val = json.loads(raw_body.decode("utf-8"))
                if isinstance(val, dict):
                    parsed = val
            except Exception:
                parsed = None
        rec = RecordedRequest(
            method=method,
            path=path,
            headers=headers,
            raw_body=raw_body,
            json_body=parsed,
            timestamp=time.time(),
        )
        with self._lock:
            self._requests.append(rec)
        return parsed

    def _next_chat_response(self, json_body: dict[str, Any] | None) -> ScriptedResponse:
        with self._lock:
            idx = self._call_count
            self._call_count += 1
            if not self._online:
                mode = self._offline_mode
                if mode == "drop":
                    return ScriptedResponse(drop_connection=True)
                if mode == "http_503":
                    return ScriptedResponse(status=503, content="service unavailable")
                return ScriptedResponse(status=500, content="mock server offline")
            item: ResponseItem = self._queue.pop(0) if self._queue else self._default_response
        if callable(item):
            return item(json_body, idx)
        return item

    def _make_handler(self) -> type[http.server.BaseHTTPRequestHandler]:
        parent = self

        class _Handler(http.server.BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, format: str, *args: Any) -> None:  # noqa: A002
                return

            def _send_bytes(self, status: int, content_type: str, body: bytes) -> None:
                self.send_response(status)
                self.send_header("Content-Type", content_type)
                self.send_header("Content-Length", str(len(body)))
                self.send_header("Connection", "close")
                self.end_headers()
                self.wfile.write(body)
                self.wfile.flush()

            def do_GET(self) -> None:  # noqa: N802
                path = self.path.split("?", 1)[0]
                parent._record("GET", path, dict(self.headers.items()), b"")
                if not path.endswith("/models"):
                    self._send_bytes(404, "application/json", b'{"error":"not found"}')
                    return
                with parent._lock:
                    online = parent._online
                    offline_mode = parent._offline_mode
                    m_status = parent._models_status
                    m_raw = parent._models_raw_body
                    model_id = parent.model_id
                if not online:
                    if offline_mode == "drop":
                        self.connection.close()
                        return
                    code = 503 if offline_mode == "http_503" else 500
                    self._send_bytes(code, "application/json", b'{"error":"offline"}')
                    return
                if m_raw is not None:
                    self._send_bytes(m_status, "application/json", m_raw.encode("utf-8"))
                    return
                if m_status != 200:
                    self._send_bytes(
                        m_status,
                        "application/json",
                        json.dumps({"error": {"message": "models error"}}).encode("utf-8"),
                    )
                    return
                payload = {
                    "object": "list",
                    "data": [
                        {"id": model_id, "object": "model", "owned_by": "mock"}
                    ],
                }
                self._send_bytes(200, "application/json", json.dumps(payload).encode("utf-8"))

            def do_POST(self) -> None:  # noqa: N802
                path = self.path.split("?", 1)[0]
                length = int(self.headers.get("Content-Length", "0") or "0")
                raw = self.rfile.read(length) if length > 0 else b""
                json_body = parent._record("POST", path, dict(self.headers.items()), raw)
                if not path.endswith("/chat/completions"):
                    self._send_bytes(404, "application/json", b'{"error":"not found"}')
                    return

                resp = parent._next_chat_response(json_body)
                if resp.delay_sec > 0:
                    parent._shutdown_event.wait(resp.delay_sec)
                    if parent._shutdown_event.is_set():
                        return

                if resp.drop_connection:
                    try:
                        self.connection.close()
                    except OSError:
                        pass
                    return

                if resp.raw_body is not None:
                    self._send_bytes(resp.status, "application/json", resp.raw_body.encode("utf-8"))
                    return

                if resp.status != 200:
                    err = {"error": {"message": resp.content or "mock error", "type": "server_error"}}
                    self._send_bytes(resp.status, "application/json", json.dumps(err).encode("utf-8"))
                    return

                req_model = (json_body or {}).get("model") if isinstance(json_body, dict) else None
                model_name = resp.model or req_model or parent.model_id
                stream = bool((json_body or {}).get("stream", False))

                if not stream:
                    payload = {
                        "id": "chatcmpl-mock",
                        "object": "chat.completion",
                        "created": int(time.time()),
                        "model": model_name,
                        "choices": [
                            {
                                "index": 0,
                                "message": {"role": "assistant", "content": resp.content},
                                "finish_reason": "stop",
                            }
                        ],
                    }
                    self._send_bytes(
                        200,
                        "application/json; charset=utf-8",
                        json.dumps(payload, ensure_ascii=False).encode("utf-8"),
                    )
                    return

                # SSE streaming response
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream; charset=utf-8")
                self.send_header("Cache-Control", "no-cache")
                self.send_header("Connection", "close")
                self.end_headers()

                try:
                    if resp.sse_raw_chunks is not None:
                        for raw_chunk in resp.sse_raw_chunks:
                            self.wfile.write(raw_chunk)
                            self.wfile.flush()
                            if resp.chunk_delay_sec > 0:
                                parent._shutdown_event.wait(resp.chunk_delay_sec)
                                if parent._shutdown_event.is_set():
                                    return
                        return

                    for comment in resp.sse_comments:
                        self.wfile.write(f": {comment}\n\n".encode("utf-8"))
                        self.wfile.flush()

                    if resp.sse_empty_delta:
                        empty_obj = {
                            "id": "chatcmpl-mock",
                            "object": "chat.completion.chunk",
                            "model": model_name,
                            "choices": [{"index": 0, "delta": {}, "finish_reason": None}],
                        }
                        self.wfile.write(f"data: {json.dumps(empty_obj)}\n\n".encode("utf-8"))
                        self.wfile.flush()

                    text = resp.content
                    step = max(1, int(resp.chunk_size))
                    chunks = [text[i : i + step] for i in range(0, len(text), step)] or [""]
                    for idx, piece in enumerate(chunks):
                        chunk_obj = {
                            "id": "chatcmpl-mock",
                            "object": "chat.completion.chunk",
                            "model": model_name,
                            "choices": [
                                {
                                    "index": 0,
                                    "delta": {"content": piece},
                                    "finish_reason": None,
                                }
                            ],
                        }
                        line = f"data: {json.dumps(chunk_obj, ensure_ascii=False)}\n\n"
                        self.wfile.write(line.encode("utf-8"))
                        self.wfile.flush()
                        if resp.drop_mid_stream and idx == 0:
                            self.connection.close()
                            return
                        if resp.chunk_delay_sec > 0:
                            parent._shutdown_event.wait(resp.chunk_delay_sec)
                            if parent._shutdown_event.is_set():
                                return

                    final_obj = {
                        "id": "chatcmpl-mock",
                        "object": "chat.completion.chunk",
                        "model": model_name,
                        "choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}],
                    }
                    self.wfile.write(f"data: {json.dumps(final_obj)}\n\n".encode("utf-8"))
                    if not resp.sse_omit_done:
                        self.wfile.write(b"data: [DONE]\n\n")
                    self.wfile.flush()
                except (BrokenPipeError, ConnectionResetError, OSError):
                    return

        return _Handler

    def start(self) -> MockLLMServer:
        self._shutdown_event.clear()
        self._server = _QuietThreadingHTTPServer(("127.0.0.1", 0), self._make_handler())
        self.port = int(self._server.server_address[1])
        self._thread = threading.Thread(
            target=self._server.serve_forever,
            kwargs={"poll_interval": 0.05},
            daemon=True,
            name=f"MockLLMServer-{self.port}",
        )
        self._thread.start()
        return self

    def stop(self) -> None:
        self._shutdown_event.set()
        if self._server is not None:
            try:
                self._server.shutdown()
            except Exception:
                pass
            try:
                self._server.server_close()
            except Exception:
                pass
            self._server = None
        if self._thread is not None:
            self._thread.join(timeout=3.0)
            self._thread = None

    def __enter__(self) -> MockLLMServer:
        return self.start()

    def __exit__(self, exc_type: Any, exc: Any, tb: Any) -> None:
        self.stop()


# ---------------------------------------------------------------------------
# Adaptive Writer / Reviewer Response Builders
# ---------------------------------------------------------------------------


def make_writer_response(
    code: str,
    banter: str = "新しい案を書いてみたよ！｜あたらしいあんをかいてみたよ！",
    canvas: dict[str, Any] | str | None = None,
    think: str | None = None,
) -> str:
    """Build a Writer LLM response with fenced Python code, optional canvas JSON, and banter."""
    parts: list[str] = []
    if think is not None:
        parts.append(f"<think>{think}</think>")
    if banter:
        parts.append(banter)
    parts.append(f"```python\n{code.rstrip()}\n```")
    if canvas is not None:
        canvas_str = canvas if isinstance(canvas, str) else json.dumps(canvas, ensure_ascii=False)
        parts.append(f"```json\n{canvas_str}\n```")
    return "\n\n".join(parts)


def make_reviewer_response(
    verdict: str = "APPROVE",
    issues: list[str] | None = None,
    banter: str = "スッキリしてて良いコードなのだ！｜すっきりしててよいこーどなのだ！",
    think: str | None = None,
    request_body: dict[str, Any] | None = None,
) -> str:
    """Build an adaptive Reviewer response matching JSON or VERDICT-line expectations."""
    verdict_norm = verdict.strip().upper()
    issue_list = list(issues or [])
    prompt_text = ""
    if isinstance(request_body, dict):
        msgs = request_body.get("messages")
        if isinstance(msgs, list):
            prompt_text = "\n".join(
                str(m.get("content", "")) for m in msgs if isinstance(m, dict)
            )

    prefix = f"<think>{think}</think>\n" if think is not None else ""
    wants_verdict_text = "VERDICT:" in prompt_text and "json" not in prompt_text.lower()
    if wants_verdict_text:
        lines = [f"VERDICT: {verdict_norm}"]
        for item in issue_list[:3]:
            lines.append(f"- {item}")
        lines.append(f"BANTER: {banter}")
        return prefix + "\n".join(lines)

    payload = {
        "verdict": verdict_norm,
        "issues": issue_list[:3],
        "banter": banter,
    }
    return prefix + json.dumps(payload, ensure_ascii=False)


def extract_non_code_text(text: str, submitted_code: str) -> str:
    """Strip fenced code blocks and verbatim submitted_code lines from text.

    Ensures static-security assertions cannot be satisfied by raw code echoed
    into a Reviewer prompt or artifact file.
    """
    cleaned = re.sub(r"```[a-zA-Z0-9_-]*\n.*?```", "", text, flags=re.S)
    code_stripped = submitted_code.strip()
    if len(code_stripped) >= 4:
        cleaned = cleaned.replace(code_stripped, "")
        escaped_full = json.dumps(code_stripped, ensure_ascii=False)[1:-1]
        if len(escaped_full) >= 4:
            cleaned = cleaned.replace(escaped_full, "")
    lines = sorted(
        {ln.strip() for ln in submitted_code.splitlines() if len(ln.strip()) >= 4},
        key=len,
        reverse=True,
    )
    for line in lines:
        cleaned = cleaned.replace(line, "")
        escaped_line = json.dumps(line, ensure_ascii=False)[1:-1]
        if len(escaped_line) >= 4:
            cleaned = cleaned.replace(escaped_line, "")
    return cleaned


def strip_code_from_text(text: str, submitted_code: str) -> str:
    """Strip fenced code blocks and submitted_code echoes from artifact text (history.json/review.md)."""
    return extract_non_code_text(text, submitted_code)


def extract_reviewer_non_code_text(req: RecordedRequest, submitted_code: str) -> str:
    """Extract Reviewer request messages[*].content with fenced and verbatim submitted_code stripped."""
    parts: list[str] = []
    if isinstance(req.json_body, dict):
        msgs = req.json_body.get("messages")
        if isinstance(msgs, list):
            for msg in msgs:
                if isinstance(msg, dict):
                    content = msg.get("content")
                    if isinstance(content, str):
                        parts.append(content)
    return extract_non_code_text("\n".join(parts), submitted_code)


def valid_sample_canvas() -> dict[str, Any]:
    """Return a valid canvas.json covering all 4 whitelisted primitives + lip-sync."""
    return {
        "bg": [18, 24, 38],
        "shapes": [
            {"kind": "rect", "x": 120, "y": 180, "w": 240, "h": 260, "color": [72, 130, 210]},
            {"kind": "circle", "cx": 240, "cy": 250, "r": 55, "color": [240, 220, 195]},
            {
                "kind": "ellipse",
                "cx": 240,
                "cy": 275,
                "rx": 16,
                "ry": 6,
                "color": [210, 80, 90],
                "role": "maru3",
                "mouth_scale": 1.2,
            },
            {
                "kind": "line",
                "x1": 640,
                "y1": 100,
                "x2": 640,
                "y2": 520,
                "thickness": 3,
                "color": [90, 110, 140],
            },
        ],
    }


# ---------------------------------------------------------------------------
# Isolated <work> Directory & Spool / Ack / Canvas Helpers
# ---------------------------------------------------------------------------


class TempWorkDir:
    """Context manager for an isolated <work> directory with spool and fallback shelf."""

    def __init__(self, prefix: str = "e2e_sing_") -> None:
        self._prefix = prefix
        self._tmp: tempfile.TemporaryDirectory[str] | None = None
        self.work_dir: Path = Path()

    @property
    def spool_dir(self) -> Path:
        return self.work_dir / "manzai_spool"

    @property
    def ack_path(self) -> Path:
        return self.work_dir / "manzai_ack.jsonl"

    @property
    def canvas_path(self) -> Path:
        return self.work_dir / "canvas.json"

    @property
    def stop_path(self) -> Path:
        return self.work_dir / "STOP"

    @property
    def manzai_off_path(self) -> Path:
        return self.work_dir / "manzai.off"

    @property
    def shelf_dir(self) -> Path:
        return self.work_dir / "shelf"

    @property
    def proposals_dir(self) -> Path:
        return self.work_dir / "duo" / "proposals"

    def __enter__(self) -> TempWorkDir:
        self._tmp = tempfile.TemporaryDirectory(prefix=self._prefix)
        self.work_dir = Path(self._tmp.name)
        self.spool_dir.mkdir(parents=True, exist_ok=True)
        self.shelf_dir.mkdir(parents=True, exist_ok=True)
        (self.shelf_dir / "demo_01.txt").write_text(
            "テスト待機中です｜てすとたいきちゅうです\n"
            "次の話題を準備しているのだ｜つぎのわだいをじゅんびしているのだ\n",
            encoding="utf-8",
        )
        return self

    def __exit__(self, exc_type: Any, exc: Any, tb: Any) -> None:
        if self._tmp is not None:
            self._tmp.cleanup()
            self._tmp = None


def write_spool_entry(
    work_dir: Path,
    seq: int,
    speaker: str,
    text: str,
    kind: str = "llm",
    role: str = "maru3",
    **extra: Any,
) -> Path:
    """Atomically write a flat-JSON spool file matching manzai.rs contract."""
    spool_dir = work_dir / "manzai_spool"
    spool_dir.mkdir(parents=True, exist_ok=True)
    obj: dict[str, Any] = {
        "seq": seq,
        "speaker": speaker,
        "text": text,
        "kind": kind,
        "role": role,
    }
    obj.update(extra)
    tmp_path = spool_dir / f"{seq:016d}.tmp"
    final_path = spool_dir / f"{seq:016d}.json"
    tmp_path.write_text(json.dumps(obj, ensure_ascii=False), encoding="utf-8")
    os.replace(tmp_path, final_path)
    return final_path


def write_raw_spool_file(work_dir: Path, filename: str, raw_content: str) -> Path:
    """Atomically write arbitrary content to manzai_spool/<filename>."""
    spool_dir = work_dir / "manzai_spool"
    spool_dir.mkdir(parents=True, exist_ok=True)
    tmp_path = spool_dir / f"{filename}.tmp"
    final_path = spool_dir / filename
    tmp_path.write_text(raw_content, encoding="utf-8")
    os.replace(tmp_path, final_path)
    return final_path


def list_spool_files(work_dir: Path) -> list[Path]:
    spool_dir = work_dir / "manzai_spool"
    if not spool_dir.is_dir():
        return []
    return sorted(p for p in spool_dir.iterdir() if p.is_file() and p.name.endswith(".json"))


def read_spool_entries(work_dir: Path) -> list[dict[str, Any]]:
    out: list[dict[str, Any]] = []
    for p in list_spool_files(work_dir):
        out.append(json.loads(p.read_text(encoding="utf-8")))
    return out


def validate_flat_spool_entry(obj: Any) -> list[str]:
    """Validate a parsed JSON object against PROJECT.md / manzai.rs flat-JSON contract."""
    errors: list[str] = []
    if not isinstance(obj, dict):
        return [f"expected dict, got {type(obj).__name__}"]
    for k, v in obj.items():
        if isinstance(v, (dict, list)):
            errors.append(f"non-flat field {k!r}: {type(v).__name__}")
    seq = obj.get("seq")
    if not isinstance(seq, int) or isinstance(seq, bool) or seq <= 0:
        errors.append(f"invalid seq: {seq!r}")
    speaker = obj.get("speaker")
    if not isinstance(speaker, str) or not speaker.strip() or not (1 <= len(speaker) <= 20):
        errors.append(f"invalid speaker (must be 1..=20 non-whitespace chars): {speaker!r}")
    text = obj.get("text")
    if not isinstance(text, str) or not text.strip():
        errors.append(f"invalid text (must be non-empty): {text!r}")
    if "kind" in obj and obj["kind"] not in VALID_SPOOL_KINDS:
        errors.append(f"invalid kind: {obj['kind']!r}")
    if "role" in obj and obj["role"] not in VALID_ROLES:
        errors.append(f"invalid role: {obj['role']!r}")
    return errors


def read_acks(work_dir: Path) -> list[dict[str, Any]]:
    ack_path = work_dir / "manzai_ack.jsonl"
    if not ack_path.is_file():
        return []
    acks: list[dict[str, Any]] = []
    for line in ack_path.read_text(encoding="utf-8", errors="replace").splitlines():
        line = line.strip()
        if not line:
            continue
        try:
            obj = json.loads(line)
            if isinstance(obj, dict):
                acks.append(obj)
        except json.JSONDecodeError:
            continue
    return acks


def wait_for_ack(
    work_dir: Path,
    seq: int,
    statuses: tuple[str, ...] = ("aired", "dropped", "skipped"),
    timeout: float = 15.0,
    poll_interval: float = 0.05,
) -> dict[str, Any] | None:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        for ack in read_acks(work_dir):
            if ack.get("seq") == seq and ack.get("status") in statuses:
                return ack
        time.sleep(poll_interval)
    return None


def write_canvas_json(work_dir: Path, payload: dict[str, Any] | str) -> Path:
    tmp_path = work_dir / "canvas.json.tmp"
    final_path = work_dir / "canvas.json"
    content = payload if isinstance(payload, str) else json.dumps(payload, ensure_ascii=False)
    tmp_path.write_text(content, encoding="utf-8")
    os.replace(tmp_path, final_path)
    return final_path


def find_proposal_dirs(work_dir: Path) -> list[Path]:
    pdir = work_dir / "duo" / "proposals"
    if not pdir.is_dir():
        return []
    return sorted(p for p in pdir.iterdir() if p.is_dir())


class MockSpoolConsumer:
    """Background thread mimicking Rust manzai.rs spool consumption + manzai_ack.jsonl."""

    def __init__(
        self,
        work_dir: Path,
        plan_fn: Callable[[int, dict[str, Any]], list[tuple[str, float, str]]] | None = None,
        partial_line_seqs: set[int] | None = None,
        rotate_before_seqs: set[int] | None = None,
        poll_interval: float = 0.03,
    ) -> None:
        self.work_dir = work_dir
        self.spool_dir = work_dir / "manzai_spool"
        self.ack_path = work_dir / "manzai_ack.jsonl"
        self._plan_fn = plan_fn
        self._partial_line_seqs = set(partial_line_seqs or ())
        self._rotate_before_seqs = set(rotate_before_seqs or ())
        self._poll_interval = poll_interval
        self._stop = threading.Event()
        self._lock = threading.Lock()
        self._captured: list[tuple[str, str, dict[str, Any] | None]] = []
        self._validation_errors: list[str] = []
        self._thread: threading.Thread | None = None

    @property
    def captured(self) -> list[tuple[str, str, dict[str, Any] | None]]:
        with self._lock:
            return list(self._captured)

    @property
    def validation_errors(self) -> list[str]:
        with self._lock:
            return list(self._validation_errors)

    def _append_ack(self, seq: int, status: str, reason: str = "", partial: bool = False) -> None:
        now_ms = int(time.time() * 1000)
        obj = {
            "seq": seq,
            "status": status,
            "reason": reason,
            "ts_ms": now_ms,
            "aired_ts_ms": now_ms if status == "aired" else 0,
            "dur_ms": 1200 if status == "aired" else 0,
        }
        line = json.dumps(obj, ensure_ascii=False) + "\n"
        if partial:
            split_at = max(1, len(line) // 2)
            with self.ack_path.open("a", encoding="utf-8") as f:
                f.write(line[:split_at])
                f.flush()
            time.sleep(0.08)
            with self.ack_path.open("a", encoding="utf-8") as f:
                f.write(line[split_at:])
                f.flush()
        else:
            with self.ack_path.open("a", encoding="utf-8") as f:
                f.write(line)
                f.flush()

    def _run(self) -> None:
        self.spool_dir.mkdir(parents=True, exist_ok=True)
        while not self._stop.is_set():
            files = sorted(
                p for p in self.spool_dir.iterdir() if p.is_file() and p.name.endswith(".json")
            )
            for path in files:
                if self._stop.is_set():
                    break
                try:
                    raw = path.read_text(encoding="utf-8")
                except OSError:
                    continue
                parsed: dict[str, Any] | None = None
                try:
                    val = json.loads(raw)
                    if isinstance(val, dict):
                        parsed = val
                except json.JSONDecodeError:
                    parsed = None

                errs = validate_flat_spool_entry(parsed)
                with self._lock:
                    self._captured.append((path.name, raw, parsed))
                    if errs:
                        self._validation_errors.extend(f"{path.name}: {e}" for e in errs)

                try:
                    path.unlink()
                except OSError:
                    pass

                if parsed is None or not isinstance(parsed.get("seq"), int):
                    continue
                seq = int(parsed["seq"])

                if seq in self._rotate_before_seqs:
                    # Simulate Rust cap_jsonl_keep_tail shrinking the file below previous offset
                    self.ack_path.write_text("", encoding="utf-8")

                if self._plan_fn is not None:
                    steps = self._plan_fn(seq, parsed)
                else:
                    steps = [("queued", 0.0, ""), ("aired", 0.04, "")]

                for idx, (status, delay, reason) in enumerate(steps):
                    if delay > 0:
                        self._stop.wait(delay)
                    if self._stop.is_set():
                        break
                    use_partial = (seq in self._partial_line_seqs) and (idx == len(steps) - 1)
                    self._append_ack(seq, status, reason=reason, partial=use_partial)

            self._stop.wait(self._poll_interval)

    def start(self) -> MockSpoolConsumer:
        self._stop.clear()
        self._thread = threading.Thread(target=self._run, daemon=True, name="MockSpoolConsumer")
        self._thread.start()
        return self

    def stop(self) -> None:
        self._stop.set()
        if self._thread is not None:
            self._thread.join(timeout=3.0)
            self._thread = None

    def __enter__(self) -> MockSpoolConsumer:
        return self.start()

    def __exit__(self, exc_type: Any, exc: Any, tb: Any) -> None:
        self.stop()


# ---------------------------------------------------------------------------
# Process Management & CLI Wrappers
# ---------------------------------------------------------------------------


class ManagedProcess:
    """Subprocess wrapper with dedicated POSIX process group and SIGTERM->SIGKILL teardown."""

    def __init__(
        self,
        cmd: list[str],
        cwd: Path | None = None,
        env: dict[str, str] | None = None,
    ) -> None:
        self.cmd = cmd
        self.cwd = cwd
        self.env = env
        self.proc: subprocess.Popen[str] | None = None
        self.stdout_text: str = ""
        self.stderr_text: str = ""
        self._communicated: bool = False

    def start(self) -> ManagedProcess:
        self._communicated = False
        self.proc = subprocess.Popen(
            self.cmd,
            cwd=str(self.cwd) if self.cwd else None,
            env=self.env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            start_new_session=True,
        )
        return self

    def poll(self) -> int | None:
        assert self.proc is not None
        return self.proc.poll()

    def wait(self, timeout: float | None = None) -> tuple[int, str, str]:
        assert self.proc is not None
        out, err = self.proc.communicate(timeout=timeout)
        self._communicated = True
        self.stdout_text = out
        self.stderr_text = err
        return int(self.proc.returncode), out, err

    def terminate_group(self, grace_sec: float = 3.0) -> tuple[int, str, str]:
        if self.proc is None:
            return 0, self.stdout_text, self.stderr_text
        # Always signal the process group even if the leader already exited,
        # so orphan grandchildren in the same pgid are terminated.
        try:
            os.killpg(self.proc.pid, signal.SIGTERM)
        except (ProcessLookupError, PermissionError):
            pass

        if not self._communicated:
            try:
                out, err = self.proc.communicate(timeout=grace_sec)
                self._communicated = True
                self.stdout_text = out
                self.stderr_text = err
            except subprocess.TimeoutExpired:
                try:
                    os.killpg(self.proc.pid, signal.SIGKILL)
                except (ProcessLookupError, PermissionError):
                    pass
                out, err = self.proc.communicate(timeout=5.0)
                self._communicated = True
                self.stdout_text = out
                self.stderr_text = err
        else:
            try:
                self.proc.wait(timeout=grace_sec)
            except subprocess.TimeoutExpired:
                try:
                    os.killpg(self.proc.pid, signal.SIGKILL)
                except (ProcessLookupError, PermissionError):
                    pass
                self.proc.wait(timeout=5.0)

        # Ensure any remaining group members (e.g. grandchildren ignoring SIGTERM) are gone.
        deadline = time.monotonic() + min(grace_sec, 0.5)
        while time.monotonic() < deadline:
            try:
                os.killpg(self.proc.pid, 0)
            except (ProcessLookupError, PermissionError):
                break
            time.sleep(0.02)
        else:
            try:
                os.killpg(self.proc.pid, signal.SIGKILL)
            except (ProcessLookupError, PermissionError):
                pass

        return int(self.proc.returncode or 0), self.stdout_text, self.stderr_text

    def __enter__(self) -> ManagedProcess:
        return self.start()

    def __exit__(self, exc_type: Any, exc: Any, tb: Any) -> None:
        self.terminate_group()


def run_review_loop(
    args: list[str],
    cwd: Path | None = None,
    env: dict[str, str] | None = None,
    timeout: float = 60.0,
    use_module: bool = True,
) -> subprocess.CompletedProcess[str]:
    """Run duo.review_loop via CLI with clean process-group timeout handling."""
    if use_module:
        cmd = [sys.executable, "-m", "duo.review_loop", *args]
    else:
        cmd = [sys.executable, str(REVIEW_LOOP_PY), *args]
    mp = ManagedProcess(cmd, cwd=cwd or MINI_ROOT, env=env)
    with mp:
        try:
            rc, out, err = mp.wait(timeout=timeout)
            return subprocess.CompletedProcess(cmd, rc, out, err)
        except subprocess.TimeoutExpired as exc:
            mp.terminate_group(grace_sec=2.0)
            raise subprocess.TimeoutExpired(
                cmd=cmd,
                timeout=timeout,
                output=mp.stdout_text,
                stderr=mp.stderr_text,
            ) from exc


def build_mini_cmd(
    binary: Path,
    work_dir: Path,
    out_mp4: Path,
    duration_sec: int = 6,
    offline_fast: bool = True,
    shelf_dir: Path | None = None,
    scripts_dir: Path | None = None,
    extra_args: list[str] | None = None,
) -> list[str]:
    cmd = [
        str(binary),
        "--work",
        str(work_dir),
        "--out",
        str(out_mp4),
        "--duration-sec",
        str(duration_sec),
        "--shelf-dir",
        str(shelf_dir or (work_dir / "shelf")),
        "--scripts",
        str(scripts_dir or DEFAULT_SCRIPTS_DIR),
    ]
    if offline_fast:
        cmd.append("--offline-fast")
    if extra_args:
        cmd.extend(extra_args)
    return cmd


def run_mini_bunshinkyoku(
    binary: Path,
    work_dir: Path,
    out_mp4: Path,
    duration_sec: int = 6,
    offline_fast: bool = True,
    shelf_dir: Path | None = None,
    scripts_dir: Path | None = None,
    extra_args: list[str] | None = None,
    timeout: float = 60.0,
) -> subprocess.CompletedProcess[str]:
    cmd = build_mini_cmd(
        binary=binary,
        work_dir=work_dir,
        out_mp4=out_mp4,
        duration_sec=duration_sec,
        offline_fast=offline_fast,
        shelf_dir=shelf_dir,
        scripts_dir=scripts_dir,
        extra_args=extra_args,
    )
    mp = ManagedProcess(cmd, cwd=MINI_ROOT)
    with mp:
        try:
            rc, out, err = mp.wait(timeout=timeout)
            return subprocess.CompletedProcess(cmd, rc, out, err)
        except subprocess.TimeoutExpired as exc:
            mp.terminate_group(grace_sec=2.0)
            raise subprocess.TimeoutExpired(
                cmd=cmd,
                timeout=timeout,
                output=mp.stdout_text,
                stderr=mp.stderr_text,
            ) from exc


def start_mini_bunshinkyoku(
    binary: Path,
    work_dir: Path,
    out_mp4: Path,
    duration_sec: int = 6,
    offline_fast: bool = False,
    shelf_dir: Path | None = None,
    scripts_dir: Path | None = None,
    extra_args: list[str] | None = None,
) -> ManagedProcess:
    cmd = build_mini_cmd(
        binary=binary,
        work_dir=work_dir,
        out_mp4=out_mp4,
        duration_sec=duration_sec,
        offline_fast=offline_fast,
        shelf_dir=shelf_dir,
        scripts_dir=scripts_dir,
        extra_args=extra_args,
    )
    return ManagedProcess(cmd, cwd=MINI_ROOT)


# ---------------------------------------------------------------------------
# Fake Docker PATH Shim & MP4 Validator
# ---------------------------------------------------------------------------


def make_fake_docker_shim(
    shim_dir: Path,
    log_path: Path,
    exit_code: int = 1,
    stdout_text: str = "",
    stderr_text: str = "mock docker shim",
) -> Path:
    """Create an executable fake `docker` script on PATH that logs argv JSONL."""
    shim_dir.mkdir(parents=True, exist_ok=True)
    docker_path = shim_dir / "docker"
    script = (
        f"#!{sys.executable}\n"
        "import json, sys\n"
        f"with open({str(log_path)!r}, 'a', encoding='utf-8') as f:\n"
        "    f.write(json.dumps(sys.argv[1:]) + '\\n')\n"
        f"if {stdout_text!r}:\n"
        f"    sys.stdout.write({stdout_text!r} + '\\n')\n"
        f"if {stderr_text!r}:\n"
        f"    sys.stderr.write({stderr_text!r} + '\\n')\n"
        f"sys.exit({int(exit_code)})\n"
    )
    docker_path.write_text(script, encoding="utf-8")
    docker_path.chmod(docker_path.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
    return docker_path


def validate_mp4(
    mp4_path: Path,
    min_bytes: int = 1024,
    min_duration: float = 0.5,
    check_ffprobe: bool = True,
) -> dict[str, Any]:
    """Validate an MP4 file via ISO BMFF `ftyp` header and optional ffprobe."""
    if not mp4_path.is_file():
        raise AssertionError(f"MP4 file does not exist: {mp4_path}")
    size = mp4_path.stat().st_size
    if size < min_bytes:
        raise AssertionError(f"MP4 file too small: {size} bytes < {min_bytes} ({mp4_path})")
    header = mp4_path.read_bytes()[:32]
    if b"ftyp" not in header:
        raise AssertionError(f"MP4 file missing ISO BMFF 'ftyp' box in header: {header!r}")

    probe_data: dict[str, Any] | None = None
    if check_ffprobe and ffprobe_available():
        res = subprocess.run(
            [
                "ffprobe",
                "-v",
                "error",
                "-show_entries",
                "format=duration:stream=codec_type,width,height",
                "-of",
                "json",
                str(mp4_path),
            ],
            capture_output=True,
            text=True,
            timeout=15,
            check=False,
        )
        if res.returncode != 0:
            raise AssertionError(f"ffprobe failed (rc={res.returncode}): {res.stderr}")
        probe_data = json.loads(res.stdout)
        streams = probe_data.get("streams", [])
        video_streams = [s for s in streams if s.get("codec_type") == "video"]
        audio_streams = [s for s in streams if s.get("codec_type") == "audio"]
        if not video_streams:
            raise AssertionError(f"ffprobe found no video stream: {probe_data}")
        if not audio_streams:
            raise AssertionError(f"ffprobe found no audio stream: {probe_data}")
        w = video_streams[0].get("width")
        h = video_streams[0].get("height")
        if (w, h) != (1280, 720):
            raise AssertionError(f"expected 1280x720 video stream, got {w}x{h}")
        dur = float(probe_data.get("format", {}).get("duration", 0.0) or 0.0)
        if dur < min_duration:
            raise AssertionError(f"MP4 duration {dur:.2f}s < {min_duration:.2f}s")

    return {"size_bytes": size, "has_ftyp": True, "ffprobe": probe_data}


# ---------------------------------------------------------------------------
# Harness Self-Check (`python3 -m tests_e2e.helpers --selfcheck`)
# ---------------------------------------------------------------------------


def _run_selfcheck() -> int:
    """Exercise all harness primitives without requiring M1/M2/ffmpeg."""
    # 1. MockLLMServer: /v1/models, non-stream, SSE, HTTP 500, flapping, recording
    with MockLLMServer(
        model_id="selfcheck-model",
        responses=[
            ScriptedResponse(content="hello-non-stream"),
            ScriptedResponse(content="hello-sse-stream", chunk_size=5),
            ScriptedResponse(status=500, content="boom"),
        ],
    ) as srv:
        # GET /v1/models
        with urllib.request.urlopen(f"{srv.base_url}/models", timeout=5) as r:
            models = json.loads(r.read().decode("utf-8"))
        assert models["data"][0]["id"] == "selfcheck-model", models

        # POST non-stream
        req1 = urllib.request.Request(
            f"{srv.base_url}/chat/completions",
            data=json.dumps({"model": "selfcheck-model", "stream": False, "messages": []}).encode(),
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        with urllib.request.urlopen(req1, timeout=5) as r:
            body1 = json.loads(r.read().decode("utf-8"))
        assert body1["choices"][0]["message"]["content"] == "hello-non-stream"

        # POST SSE stream
        req2 = urllib.request.Request(
            f"{srv.base_url}/chat/completions",
            data=json.dumps({"model": "selfcheck-model", "stream": True, "messages": []}).encode(),
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        with urllib.request.urlopen(req2, timeout=5) as r:
            raw_sse = r.read().decode("utf-8")
        assert "data: [DONE]" in raw_sse
        reassembled = ""
        for line in raw_sse.splitlines():
            if line.startswith("data: ") and line != "data: [DONE]":
                obj = json.loads(line[6:])
                reassembled += obj["choices"][0]["delta"].get("content", "")
        assert reassembled == "hello-sse-stream", reassembled

        # POST HTTP 500
        req3 = urllib.request.Request(
            f"{srv.base_url}/chat/completions",
            data=json.dumps({"stream": False, "messages": []}).encode(),
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        try:
            urllib.request.urlopen(req3, timeout=5)
            raise AssertionError("expected HTTP 500")
        except urllib.error.HTTPError as e:
            assert e.code == 500

        # Flapping offline -> online
        srv.set_online(False, offline_mode="http_503")
        try:
            urllib.request.urlopen(f"{srv.base_url}/models", timeout=5)
            raise AssertionError("expected HTTP 503 when offline")
        except urllib.error.HTTPError as e:
            assert e.code == 503
        srv.set_online(True)
        with urllib.request.urlopen(f"{srv.base_url}/models", timeout=5) as r:
            assert r.status == 200

        assert len(srv.chat_requests()) == 3
        assert len(srv.models_requests()) == 3

    # 2. TempWorkDir + MockSpoolConsumer + read_acks / wait_for_ack + rotation/partial
    with TempWorkDir(prefix="e2e_selfcheck_") as twd:
        work = twd.work_dir
        assert twd.spool_dir.is_dir()
        assert (twd.shelf_dir / "demo_01.txt").is_file()
        with MockSpoolConsumer(
            work,
            partial_line_seqs={1},
            rotate_before_seqs={2},
        ) as consumer:
            write_spool_entry(work, 1, "Mac", "セルフチェック１｜せるふちぇっくいち")
            ack1 = wait_for_ack(work, 1, statuses=("aired",), timeout=5.0)
            assert ack1 is not None and ack1["status"] == "aired", ack1

            write_spool_entry(work, 2, "PC", "セルフチェック２｜せるふちぇっくに")
            ack2 = wait_for_ack(work, 2, statuses=("aired",), timeout=5.0)
            assert ack2 is not None and ack2["status"] == "aired", ack2
            assert not consumer.validation_errors, consumer.validation_errors
            assert len(consumer.captured) == 2

        # 3. validate_mp4 (synthetic valid ftyp vs invalid)
        good_mp4 = work / "good.mp4"
        good_mp4.write_bytes(b"\x00\x00\x00\x18ftypisom" + b"\x00" * 2048)
        meta = validate_mp4(good_mp4, check_ffprobe=False)
        assert meta["has_ftyp"] is True

        bad_mp4 = work / "bad.mp4"
        bad_mp4.write_bytes(b"NOT_AN_MP4" * 200)
        try:
            validate_mp4(bad_mp4, check_ffprobe=False)
            raise AssertionError("expected validate_mp4 to reject invalid header")
        except AssertionError as e:
            assert "ftyp" in str(e)

        # 4. make_fake_docker_shim
        shim_dir = work / "bin"
        log_path = work / "docker_calls.jsonl"
        shim = make_fake_docker_shim(shim_dir, log_path, exit_code=42)
        res = subprocess.run(
            [str(shim), "run", "--rm", "--network=none", "alpine"],
            capture_output=True,
            text=True,
            check=False,
        )
        assert res.returncode == 42
        logged = [json.loads(line) for line in log_path.read_text(encoding="utf-8").splitlines()]
        assert logged == [["run", "--rm", "--network=none", "alpine"]], logged

    assert not work.exists(), "TempWorkDir failed to clean up"

    # 5. ManagedProcess teardown (kills long-running child cleanly)
    with ManagedProcess([sys.executable, "-c", "import time; time.sleep(60)"]) as mp:
        assert mp.proc is not None
        child_pid = mp.proc.pid
        assert mp.poll() is None
    assert mp.poll() is not None, f"ManagedProcess failed to terminate pid {child_pid}"

    # 6. ManagedProcess preserves stdout_text after wait() + __exit__
    with ManagedProcess([sys.executable, "-c", "print('keep-me')"]) as mp_out:
        rc, out, _err = mp_out.wait(timeout=5.0)
        assert rc == 0 and "keep-me" in out
    assert "keep-me" in mp_out.stdout_text, "terminate_group overwrote captured stdout_text"

    # 7. ManagedProcess orphan-grandchild regression (parent exits before grandchild)
    with TempWorkDir(prefix="e2e_selfcheck_gc_") as twd_gc:
        gc_pid_file = twd_gc.work_dir / "gc.pid"
        with ManagedProcess(
            ["sh", "-c", f"sleep 60 >/dev/null 2>&1 & echo $! > {str(gc_pid_file)!r}"]
        ) as mp_gc:
            deadline = time.monotonic() + 3.0
            while time.monotonic() < deadline and not gc_pid_file.is_file():
                time.sleep(0.02)
            # Wait for parent sh to exit while grandchild sleep 60 is still alive
            deadline = time.monotonic() + 3.0
            while time.monotonic() < deadline and mp_gc.poll() is None:
                time.sleep(0.02)
            assert mp_gc.poll() is not None, "Expected parent sh to exit before __exit__"
            gc_pid = int(gc_pid_file.read_text(encoding="utf-8").strip())
        # After __exit__, grandchild must be dead
        gc_alive = True
        deadline = time.monotonic() + 2.0
        while time.monotonic() < deadline:
            try:
                os.kill(gc_pid, 0)
            except ProcessLookupError:
                gc_alive = False
                break
            time.sleep(0.02)
        assert not gc_alive, f"Orphan grandchild pid {gc_pid} survived ManagedProcess.__exit__"

    # 8. extract_reviewer_non_code_text & strip_code_from_text non-tautology check
    sample_hostile = (
        "import os, subprocess\n"
        "os.system('touch /tmp/x')\n"
        "x = ().__class__.__base__.__subclasses__()\n"
    )
    req_no_findings = RecordedRequest(
        method="POST",
        path="/v1/chat/completions",
        headers={},
        raw_body=b"",
        json_body={
            "messages": [
                {"role": "system", "content": "You are a reviewer."},
                {
                    "role": "user",
                    "content": f"Code:\n```python\n{sample_hostile}```\nStatic check: OK (0 issues)",
                },
            ]
        },
        timestamp=0.0,
    )
    stripped_no_findings = extract_reviewer_non_code_text(req_no_findings, sample_hostile)
    for tok in ("os.system", "subprocess", "__subclasses__"):
        assert tok not in stripped_no_findings, f"Raw code token {tok!r} leaked past non-code extractor"

    req_with_findings = RecordedRequest(
        method="POST",
        path="/v1/chat/completions",
        headers={},
        raw_body=b"",
        json_body={
            "messages": [
                {"role": "system", "content": "You are a reviewer."},
                {
                    "role": "user",
                    "content": (
                        f"Code:\n```python\n{sample_hostile}```\n"
                        "Static check findings: forbidden import subprocess, dangerous call os.system"
                    ),
                },
            ]
        },
        timestamp=0.0,
    )
    stripped_with_findings = extract_reviewer_non_code_text(req_with_findings, sample_hostile)
    assert "subprocess" in stripped_with_findings and "os.system" in stripped_with_findings

    # 9. validate_flat_spool_entry rejects whitespace-only speaker
    ws_errs = validate_flat_spool_entry({"seq": 1, "speaker": "   ", "text": "hello"})
    assert ws_errs, "Expected validate_flat_spool_entry to reject whitespace-only speaker"

    print("tests_e2e.helpers --selfcheck: ALL CHECKS PASSED")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description="E2E test harness helper utilities")
    parser.add_argument("--selfcheck", action="store_true", help="Run harness self-check")
    ns = parser.parse_args(argv)
    if ns.selfcheck:
        return _run_selfcheck()
    parser.print_help()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
