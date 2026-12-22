#!/usr/bin/env python3
"""Client for GALLERIA cassette-mcp v1.0.0 autonomous manzai API (http://192.168.50.228:8099).

Zero external dependencies (stdlib only). All network/HTTP errors return None so
manzai_loop.py can safely fall back to its existing generation flow.
"""
from __future__ import annotations

import base64
import json
import struct
import time
import urllib.error
import urllib.request
import zlib
from pathlib import Path

VALID_ROLES = ("boke", "tsukkomi", "mc")
VALID_SFX = ("none", "drumroll", "slap", "chime", "cricket", "laugh")


def live_canvas_png_b64(work: Path | str) -> str | None:
    """Read <work>/browser_src/frame.bin (390x338 RGB24) and return base64 PNG, or None."""
    p = Path(work) / "browser_src" / "frame.bin"
    try:
        raw = p.read_bytes()
        if len(raw) < 32:
            return None
        magic, _ver, gen, w, h, _ts = struct.unpack("<4sIQIIQ", raw[:32])
        fb = w * h * 3
        if magic != b"BSRC" or w < 4 or h < 4 or len(raw) < 32 + 2 * fb:
            return None
        rgb = raw[32 + fb : 32 + 2 * fb] if (gen % 2 == 1) else raw[32 : 32 + fb]

        def _ck(tag: bytes, data: bytes) -> bytes:
            return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

        stride = w * 3
        rows = b"".join(b"\x00" + rgb[y * stride : (y + 1) * stride] for y in range(h))
        png = (
            b"\x89PNG\r\n\x1a\n"
            + _ck(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0))
            + _ck(b"IDAT", zlib.compress(rows, 1))
            + _ck(b"IEND", b"")
        )
        return base64.b64encode(png).decode("ascii")
    except Exception:
        return None


def _tok_int(v) -> int:
    try:
        return max(0, int(v))
    except (TypeError, ValueError):
        return 0


def _pc_tokens(res: dict, metrics: dict) -> int:
    """PC-side output tokens of one autonomy turn (cassette-mcp output_tokens; fallback metrics.gen_n + senses.gen_n)."""
    n = _tok_int(res.get("output_tokens")) or _tok_int(res.get("pc_tokens"))
    if n:
        return n
    n = _tok_int(metrics.get("gen_n")) if isinstance(metrics, dict) else 0
    senses = res.get("senses")
    if isinstance(senses, dict) and senses.get("ok"):
        n += _tok_int(senses.get("gen_n"))
    return n


class AutonomyClient:
    """HTTP client for cassette-mcp (/api/autonomy/* and /api/listen)."""

    def __init__(
        self,
        base_url: str = "",
        *,
        reflect_every: int = 5,
        timeout: float = 16.0,
        retry_503_delay: float = 1.2,
    ):
        self.base_url = (base_url or "").strip().rstrip("/")
        self.reflect_every = max(0, int(reflect_every))
        self.timeout = float(timeout)
        self.retry_503_delay = float(retry_503_delay)
        self.last_error: str = ""
        self.configured: bool = False

    def enabled(self) -> bool:
        return bool(self.base_url)

    def _post(self, path: str, payload: dict, *, timeout: float | None = None, retry_503: bool = False) -> dict | None:
        if not self.enabled():
            return None
        url = self.base_url + path
        data = json.dumps(payload, ensure_ascii=False).encode("utf-8")
        to = self.timeout if timeout is None else float(timeout)
        attempts = 2 if retry_503 else 1
        self.last_error = ""
        for i in range(attempts):
            req = urllib.request.Request(
                url,
                data=data,
                headers={"Content-Type": "application/json"},
                method="POST",
            )
            try:
                with urllib.request.urlopen(req, timeout=to) as resp:
                    obj = json.loads(resp.read().decode("utf-8", "replace"))
                if isinstance(obj, dict):
                    return obj
                self.last_error = "non_dict_response"
                return None
            except urllib.error.HTTPError as exc:
                self.last_error = f"http_{exc.code}"
                if exc.code == 503 and i + 1 < attempts:
                    time.sleep(self.retry_503_delay)
                    continue
                return None
            except (urllib.error.URLError, TimeoutError, OSError, ValueError) as exc:
                self.last_error = f"{type(exc).__name__}:{str(exc)[:80]}"
                return None
        return None

    def configure_reflect(self, every: int | None = None) -> dict | None:
        """Send auto_reflect_every once at startup (e.g. 5 turns for async M6 35B showrunner)."""
        n = self.reflect_every if every is None else max(0, int(every))
        res = self._post("/api/autonomy/status", {"auto_reflect_every": n}, timeout=6.0)
        if res and res.get("ok"):
            self.configured = True
        return res

    def turn(
        self,
        *,
        input_text: str,
        speaker: str,
        topic: str,
        mode_role: str = "tsukkomi",
        image_b64: str | None = None,
        audio_b64: str | None = None,
    ) -> dict | None:
        """Execute one autonomous manzai turn. Retries once on HTTP 503."""
        role = mode_role if mode_role in VALID_ROLES else "tsukkomi"
        body: dict = {
            "input_text": (input_text or "").strip() or (topic or "ライブ配信"),
            "speaker": (speaker or "Mac").strip(),
            "topic": (topic or "ライブコーディング").strip(),
            "mode_role": role,
        }
        if image_b64:
            body["image_b64"] = image_b64
        if audio_b64:
            body["audio_b64"] = audio_b64

        t0 = time.monotonic()
        res = self._post("/api/autonomy/turn", body, timeout=self.timeout, retry_503=True)
        wall_ms = int((time.monotonic() - t0) * 1000)
        if not res or not res.get("ok"):
            if not self.last_error:
                self.last_error = str((res or {}).get("error") or "turn_not_ok")
            return None
        direction = res.get("direction")
        if not isinstance(direction, dict):
            self.last_error = "missing_direction"
            return None
        line = str(direction.get("line") or "").strip()
        if not line:
            self.last_error = "empty_line"
            return None
        sfx = str(direction.get("sfx_cue") or "none").strip().lower()
        if sfx not in VALID_SFX:
            sfx = "none"
        try:
            pause_ms = max(0, min(2000, int(direction.get("pause_ms") or 0)))
        except (TypeError, ValueError):
            pause_ms = 0
        metrics = res.get("metrics") or {}
        ttft_s = metrics.get("ttft_s")
        gen_tps = metrics.get("gen_tps")
        return {
            "line": line,
            "speaker_role": str(direction.get("speaker_role") or role),
            "emotion": str(direction.get("emotion") or ""),
            "pause_ms": pause_ms,
            "sfx_cue": sfx,
            "callback_used": str(direction.get("callback_used") or ""),
            "next_hook": str(direction.get("next_hook") or ""),
            "turn": res.get("turn"),
            "generation": res.get("generation"),
            "auto_reflect_queued": bool(res.get("auto_reflect_queued")),
            "ttft_ms": int(float(ttft_s) * 1000) if isinstance(ttft_s, (int, float)) and ttft_s > 0 else wall_ms,
            "gen_ms": wall_ms,
            "tok_s": round(float(gen_tps), 1) if isinstance(gen_tps, (int, float)) and gen_tps > 0 else None,
            "kv_hit_ratio": metrics.get("kv_hit_ratio"),
            "senses": res.get("senses"),
            "tokens": _pc_tokens(res, metrics),  # tokfix: PC-side output tokens (GALLERIA :8083 + :8082)
        }

    def listen(self, *, audio_b64: str, image_b64: str | None = None, mode: str = "director") -> dict | None:
        body: dict = {"audio_b64": audio_b64, "mode": mode}
        if image_b64:
            body["image_b64"] = image_b64
        return self._post("/api/listen", body, timeout=5.0, retry_503=False)

    def add_memory(self, text: str, *, kind: str = "phrase", score: int = 8, tags: str = "") -> dict | None:
        return self._post(
            "/api/autonomy/memory",
            {"action": "add", "text": text, "kind": kind, "score": int(score), "tags": tags},
            timeout=5.0,
        )

    def rollback(self) -> dict | None:
        return self._post("/api/autonomy/rollback", {}, timeout=6.0)
