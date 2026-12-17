#!/usr/bin/env python3
"""Browser source helper for mini_bunshinkyoku (Python 3 stdlib only, zero Pillow).

Why v1 dropped to 2 fps on M1 & how v2 achieves steady 12 fps:
  1. Chromium's `DevToolsVideoConsumer` (`Page.startScreencast`) caps capture at
     `kDefaultMinCapturePeriod = 100 ms` (10 fps). Passing `everyNthFrame = 5`
     (`60 / 12`) divided 10 fps by 5 -> literally 2.0 fps.
  2. v2 binds `window.__bunshinFrame` via CDP `Runtime.addBinding` so `index.html`
     pushes JPEG frames directly from its drift-free 12 fps phase accumulator right
     after `renderer.render(scene, camera)` (6 ms on M1), bypassing `DevToolsVideoConsumer`
     completely and working identically on spinning and static 3D scenes.
     If a page without `__bunshinFrame` is ever loaded, v2 automatically falls back
     to `Page.startScreencast(everyNthFrame=1)` + static-scene keepalive.
  3. CDP I/O and `ffmpeg` decode + `frame.bin` write are decoupled via a 1-slot
     latest-frame mailbox (`FrameMailbox`) so CDP never stalls on decode or disk.
  4. `<work>/browser_src/frame.bin` uses a pre-allocated 2-slot double buffer
     (`BSRC` v2: `32`-byte header + slot `0` + slot `1` = `790,952` bytes) updated in
     place with `os.pwrite` — zero per-frame `open`/`close`/`rename` APFS churn.
"""
from __future__ import annotations

import argparse
import base64
import fcntl
import hashlib
import json
import math
import os
import re
import select
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path
from typing import Any, Callable

sys.path.insert(0, str(Path(__file__).resolve().parent))
try:  # the co-op transcription checker (the same one the coop writer uses); missing = co-op modules disabled
    import coop_code as _coop_code
except Exception:  # pragma: no cover
    _coop_code = None

CARD_W = 390
CARD_H = 338
RGB_BYTES = CARD_W * CARD_H * 3  # 395,460
HEADER_MAGIC = b"BSRC"
HEADER_VERSION_V1 = 1
HEADER_VERSION_V2 = 2
HEADER_STRUCT = struct.Struct("<4sIQIIQ")  # magic(4), ver(4), gen(8), w(4), h(4), ts_ms(8) = 32 bytes
FRAME_FILE_V1_BYTES = HEADER_STRUCT.size + RGB_BYTES
FRAME_FILE_V2_BYTES = HEADER_STRUCT.size + RGB_BYTES * 2  # 790,952 bytes (~772.4 KiB)

MAX_SCENE_BYTES = 32 * 1024
MAX_OBJECTS = 32
MAX_ID_LEN = 32
NUM_MIN = -1000.0
NUM_MAX = 1000.0

DEFAULT_MAC_CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
HEADLESS_SHELL_CANDIDATES = (
    str(Path.home() / ".hermes/tools/chrome-headless-shell/chrome-headless-shell-mac-arm64/chrome-headless-shell"),
    "/opt/homebrew/bin/chrome-headless-shell",
    "/usr/local/bin/chrome-headless-shell",
)
EX_CONFIG = 78


def resolve_default_chrome() -> str:
    """Prefer standalone chrome-headless-shell so macOS Dock/LaunchServices never confuses it with user Google Chrome.app."""
    for cand in HEADLESS_SHELL_CANDIDATES:
        if Path(cand).is_file() and os.access(cand, os.X_OK):
            return cand
    found = shutil.which("chrome-headless-shell")
    if found:
        return found
    return DEFAULT_MAC_CHROME

ALLOWED_TOP_KEYS = {"v", "title", "bg", "camera", "objects"}
ALLOWED_CAM_KEYS = {"x", "y", "z", "lookAt"}
ALLOWED_OBJ_KEYS = {
    "id", "type", "w", "h", "d", "r",
    "x", "y", "z", "rx", "ry", "rz",
    "color", "spin", "label",
}
ALLOWED_TYPES = {"box", "sphere", "plane", "cylinder", "cone"}
FORBIDDEN_KEYS = {"script", "js", "html", "url", "src"}

_ID_RE = re.compile(r"^[A-Za-z0-9_-]{1,32}$")
_HEX_RE = re.compile(r"^#[0-9A-Fa-f]{6}$")
_CODE_PATTERNS = ("javascript:", "<script", "function(", "function (", "=>", "eval(")


def log_info(msg: str) -> None:
    sys.stderr.write(f"[browser_src_helper] {msg}\n")
    sys.stderr.flush()


def now_ms() -> int:
    return int(time.time() * 1000)


def env_truthy(val: str | None) -> bool:
    return bool(val and val.strip().lower() in ("1", "on", "true", "yes"))


def resolve_ffmpeg(explicit: str | None = None) -> str | None:
    """Matches `air::resolve_ffmpeg()` resolution order."""
    def is_exe(p: Path) -> bool:
        try:
            return p.is_file() and os.access(str(p), os.X_OK)
        except OSError:
            return False

    if explicit:
        p = Path(explicit)
        if is_exe(p):
            return str(p)

    env_ff = os.environ.get("MINI_FFMPEG")
    if env_ff and is_exe(Path(env_ff)):
        return env_ff

    which_ff = shutil.which("ffmpeg")
    if which_ff:
        return which_ff

    home = os.environ.get("HOME")
    if home:
        hermes = Path(home) / ".hermes" / "tools"
        if hermes.is_dir():
            for root, dirs, files in os.walk(hermes):
                dirs.sort()
                rel = Path(root).relative_to(hermes)
                if len(rel.parts) > 5:
                    dirs[:] = []
                    continue
                if "ffmpeg" in files:
                    cand = Path(root) / "ffmpeg"
                    if is_exe(cand):
                        return str(cand)

    for prefix in ("/opt/homebrew/bin/ffmpeg", "/usr/local/bin/ffmpeg"):
        if is_exe(Path(prefix)):
            return prefix
    return None


# ---------------------------------------------------------------------------
# Strict v1 Scene Schema Validator (defense-in-depth alongside Rust + fuse)
# ---------------------------------------------------------------------------

def _is_forbidden_key(k: str) -> bool:
    low = k.strip().lower()
    return low in FORBIDDEN_KEYS or low.startswith("on")


def _check_safe_str(s: str, field: str, max_len: int = 120) -> str:
    if not isinstance(s, str):
        raise ValueError(f"not_string:{field}")
    if len(s) > max_len:
        raise ValueError(f"too_long:{field}")
    low = s.lower()
    for pat in _CODE_PATTERNS:
        if pat in low:
            raise ValueError(f"code_string:{field}")
    return s


def _check_num(v: Any, field: str) -> float:
    if isinstance(v, bool) or not isinstance(v, (int, float)):
        raise ValueError(f"not_number:{field}")
    fv = float(v)
    if not math.isfinite(fv) or fv < NUM_MIN or fv > NUM_MAX:
        raise ValueError(f"out_of_range:{field}")
    return fv


def _check_vec3(v: Any, field: str) -> list[float]:
    if not isinstance(v, list) or len(v) != 3:
        raise ValueError(f"invalid_vec3:{field}")
    return [_check_num(v[i], f"{field}[{i}]") for i in range(3)]


def validate_scene_bytes(raw: bytes) -> dict[str, Any]:
    """Validates raw UTF-8 JSON scene bytes against v1 schema; returns canonical dict."""
    if len(raw) > MAX_SCENE_BYTES:
        raise ValueError("too_large")
    try:
        text = raw.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise ValueError("invalid_utf8") from exc

    def reject_dup_pairs(pairs: list[tuple[str, Any]]) -> dict[str, Any]:
        out: dict[str, Any] = {}
        for k, v in pairs:
            if _is_forbidden_key(k):
                raise ValueError(f"forbidden_key:{k}")
            if k in out:
                raise ValueError(f"duplicate_key:{k}")
            out[k] = v
        return out

    try:
        doc = json.loads(
            text,
            object_pairs_hook=reject_dup_pairs,
            parse_constant=lambda c: (_ for _ in ()).throw(ValueError(f"non_finite:{c}")),
        )
    except ValueError:
        raise
    except Exception as exc:
        raise ValueError("invalid_json") from exc

    if not isinstance(doc, dict):
        raise ValueError("root_not_object")

    for k in doc:
        if _is_forbidden_key(k):
            raise ValueError(f"forbidden_key:{k}")
        if k not in ALLOWED_TOP_KEYS:
            raise ValueError(f"unknown_key:{k}")

    v = doc.get("v")
    if isinstance(v, bool) or v != 1:
        raise ValueError("unsupported_version")

    out: dict[str, Any] = {"v": 1}

    if "title" in doc and doc["title"] is not None:
        out["title"] = _check_safe_str(doc["title"], "title", max_len=120)

    bg = doc.get("bg", "#10131A")
    if not isinstance(bg, str) or not _HEX_RE.match(bg):
        raise ValueError("invalid_bg")
    out["bg"] = bg

    cam_in = doc.get("camera")
    if cam_in is not None:
        if not isinstance(cam_in, dict):
            raise ValueError("invalid_camera")
        for ck in cam_in:
            if _is_forbidden_key(ck):
                raise ValueError(f"forbidden_key:camera.{ck}")
            if ck not in ALLOWED_CAM_KEYS:
                raise ValueError(f"unknown_key:camera.{ck}")
        cam_out: dict[str, Any] = {
            "x": _check_num(cam_in.get("x", 0.0), "camera.x"),
            "y": _check_num(cam_in.get("y", 0.0), "camera.y"),
            "z": _check_num(cam_in.get("z", 5.0), "camera.z"),
            "lookAt": _check_vec3(cam_in.get("lookAt", [0.0, 0.0, 0.0]), "camera.lookAt"),
        }
        out["camera"] = cam_out
    else:
        out["camera"] = {"x": 0.0, "y": 0.0, "z": 5.0, "lookAt": [0.0, 0.0, 0.0]}

    objs_in = doc.get("objects")
    if not isinstance(objs_in, list):
        raise ValueError("missing_objects")
    if len(objs_in) > MAX_OBJECTS:
        raise ValueError("too_many_objects")

    objs_out: list[dict[str, Any]] = []
    seen_ids: set[str] = set()
    for idx, item in enumerate(objs_in):
        if not isinstance(item, dict):
            raise ValueError(f"object_not_dict:{idx}")
        for ok in item:
            if _is_forbidden_key(ok):
                raise ValueError(f"forbidden_key:objects[{idx}].{ok}")
            if ok not in ALLOWED_OBJ_KEYS:
                raise ValueError(f"unknown_key:objects[{idx}].{ok}")

        oid = item.get("id")
        if not isinstance(oid, str) or len(oid) > MAX_ID_LEN or not _ID_RE.match(oid):
            raise ValueError(f"invalid_id:{idx}")
        if oid in seen_ids:
            raise ValueError(f"duplicate_id:{oid}")
        seen_ids.add(oid)

        otype = item.get("type")
        if not isinstance(otype, str) or otype not in ALLOWED_TYPES:
            raise ValueError(f"invalid_type:{idx}")

        color = item.get("color", "#4F8BFF")
        if not isinstance(color, str) or not _HEX_RE.match(color):
            raise ValueError(f"invalid_color:{idx}")

        clean_obj: dict[str, Any] = {
            "id": oid,
            "type": otype,
            "w": _check_num(item.get("w", 1.0), f"objects[{idx}].w"),
            "h": _check_num(item.get("h", 1.0), f"objects[{idx}].h"),
            "d": _check_num(item.get("d", 1.0), f"objects[{idx}].d"),
            "x": _check_num(item.get("x", 0.0), f"objects[{idx}].x"),
            "y": _check_num(item.get("y", 0.0), f"objects[{idx}].y"),
            "z": _check_num(item.get("z", 0.0), f"objects[{idx}].z"),
            "rx": _check_num(item.get("rx", 0.0), f"objects[{idx}].rx"),
            "ry": _check_num(item.get("ry", 0.0), f"objects[{idx}].ry"),
            "rz": _check_num(item.get("rz", 0.0), f"objects[{idx}].rz"),
            "color": color,
            "spin": _check_vec3(item.get("spin", [0.0, 0.0, 0.0]), f"objects[{idx}].spin"),
        }
        if "r" in item and item["r"] is not None:
            clean_obj["r"] = _check_num(item["r"], f"objects[{idx}].r")
        if "label" in item and item["label"] is not None:
            clean_obj["label"] = _check_safe_str(item["label"], f"objects[{idx}].label", max_len=64)
        objs_out.append(clean_obj)

    out["objects"] = objs_out
    return out


# ---------------------------------------------------------------------------
# Co-op module (model-written three.js, already checked; checked again here)
# ---------------------------------------------------------------------------

MODULE_FILE = "coop_module.js"
MODULE_GOOD = "coop_module.good.js"
MODULE_TRIAL = "coop_module.trial"
MODULE_BAD = "coop_module.bad"
MODULE_STATUS = "module_status.json"
ARENA_STATS = "arena_stats.json"
PULSE_SYNC = "pulse_sync.json"
MODULE_HANG_S = 2.5     # no frame for this long while a new module is on trial = hang -> rebuild Chrome
MODULE_TRIAL_S = 3.0    # frames kept coming this long after a new module = it is good

_PULSE_KEY_MAP = {
    "__pulse_cnt": "count",
    "__pulse_count": "count",
    "__pulse_ts_ms": "last_ts_ms",
    "__pulse_period_ms": "period_ms",
    "__pulse_x": "x",
    "__pulse_y": "y",
    "__pulse_pow": "power",
    "__pulse_pw": "power",
    "__pulse_spam": "spam",
}


def split_pulse_telemetry(telem: dict) -> tuple[dict, dict]:
    """Separate `__pulse_*` STAGE.pulse sync keys from user/arena `STAGE.telemetry` keys."""
    clean: dict[str, Any] = {}
    pulse: dict[str, Any] = {}
    for k, v in (telem or {}).items():
        mapped = _PULSE_KEY_MAP.get(k)
        if mapped is not None:
            pulse[mapped] = v
        else:
            clean[k] = v
    return clean, pulse


def new_arena_climax_tracker() -> dict[str, Any]:
    return {
        "bout": 0,
        "prev_winner": 0,
        "prev_w1": 0,
        "prev_w2": 0,
        "prev_hp1": 100.0,
        "prev_hp2": 100.0,
        "max_def1": 0.0,
        "max_def2": 0.0,
        "sticky": {},
    }


def update_arena_climax_ledger(
    tracker: dict[str, Any],
    clean_telem: dict[str, Any],
    pulse_telem: dict[str, Any] | None = None,
    now_ms: int | None = None,
) -> dict[str, Any]:
    """0.5秒ポーリング間でアリーナのKO決着・逆転KO・土壇場逆転ヒットを粘着追跡し、
    1.5秒ポーズ後に次バウトへリセットされても漫才側が決着を取り逃さないよう `arena_stats.json` へ刻印する。"""
    if not isinstance(clean_telem, dict) or "p1Hp" not in clean_telem or "p2Hp" not in clean_telem:
        return dict(clean_telem or {})
    cur_ms = int(now_ms if now_ms is not None else (time.time() * 1000))
    p_ts = int(float((pulse_telem or {}).get("last_ts_ms") or 0))
    ev_ms = p_ts if (p_ts > 0 and abs(cur_ms - p_ts) <= 5000) else cur_ms

    bout = max(1, int(clean_telem.get("bout") or 1))
    win = int(clean_telem.get("winner") or 0)
    w1 = max(0, int(clean_telem.get("p1Wins") or 0))
    w2 = max(0, int(clean_telem.get("p2Wins") or 0))
    hp1 = float(clean_telem.get("p1Hp") or 0.0)
    hp2 = float(clean_telem.get("p2Hp") or 0.0)
    sticky: dict[str, Any] = dict(tracker.get("sticky") or {})

    prev_bout = int(tracker.get("bout") or 0)
    prev_w1 = int(tracker.get("prev_w1") or 0)
    prev_w2 = int(tracker.get("prev_w2") or 0)
    prev_win = int(tracker.get("prev_winner") or 0)
    prev_hp1 = float(tracker.get("prev_hp1") if prev_bout == bout else 100.0)
    prev_hp2 = float(tracker.get("prev_hp2") if prev_bout == bout else 100.0)
    max_def1 = float(tracker.get("max_def1") if prev_bout == bout else 0.0)
    max_def2 = float(tracker.get("max_def2") if prev_bout == bout else 0.0)

    # If wins reset (new piece / season), clear sticky ledger
    if (w1 < prev_w1 or w2 < prev_w2) and w1 == 0 and w2 == 0 and bout <= 1:
        sticky.clear()
        prev_w1 = prev_w2 = prev_win = 0
        max_def1 = max_def2 = 0.0

    # Detect KO either on live winner banner or on win-count jump across bout boundary
    ko_side = 0
    ko_bout = bout
    ko_def = 0.0
    if win in (1, 2) and (win != prev_win or bout != prev_bout):
        ko_side = win
        ko_bout = bout
        ko_def = max(max_def1, hp2 - hp1) if win == 1 else max(max_def2, hp1 - hp2)
    elif w1 > prev_w1 and sticky.get("last_ko_bout") != max(1, prev_bout or bout):
        ko_side = 1
        ko_bout = max(1, prev_bout if bout > prev_bout else bout)
        ko_def = float(tracker.get("max_def1") or 0.0)
    elif w2 > prev_w2 and sticky.get("last_ko_bout") != max(1, prev_bout or bout):
        ko_side = 2
        ko_bout = max(1, prev_bout if bout > prev_bout else bout)
        ko_def = float(tracker.get("max_def2") or 0.0)

    if hp2 - hp1 > max_def1:
        max_def1 = hp2 - hp1
    if hp1 - hp2 > max_def2:
        max_def2 = hp1 - hp2

    if ko_side in (1, 2):
        was_behind_wins = (ko_side == 1 and prev_w1 < prev_w2) or (ko_side == 2 and prev_w2 < prev_w1)
        win_hp = hp1 if (ko_side == 1 and win == 1) else (hp2 if (ko_side == 2 and win == 2) else 100.0)
        is_cb_ko = bool(ko_def >= 22.0 or was_behind_wins or (0.0 < win_hp <= 25.0))
        sticky["last_ko_winner"] = ko_side
        sticky["last_ko_bout"] = ko_bout
        sticky["last_ko_comeback"] = is_cb_ko
        sticky["last_ko_deficit"] = int(round(max(ko_def, (100.0 - win_hp) if is_cb_ko and win_hp < 100.0 else 0.0)))
        sticky["last_ko_ts_ms"] = ev_ms
    elif prev_bout == bout and win == 0:
        d1 = prev_hp1 - hp1
        d2 = prev_hp2 - hp2
        cb1 = max_def1 >= 22.0 and ((prev_hp1 < prev_hp2 and hp1 >= hp2) or d2 >= 14.0)
        cb2 = max_def2 >= 22.0 and ((prev_hp2 < prev_hp1 and hp2 >= hp1) or d1 >= 14.0)
        if cb1 and not (sticky.get("last_comeback_bout") == bout and sticky.get("last_comeback_side") == 1):
            sticky["last_comeback_side"] = 1
            sticky["last_comeback_bout"] = bout
            sticky["last_comeback_deficit"] = int(round(max_def1))
            sticky["last_comeback_ts_ms"] = ev_ms
        elif cb2 and not (sticky.get("last_comeback_bout") == bout and sticky.get("last_comeback_side") == 2):
            sticky["last_comeback_side"] = 2
            sticky["last_comeback_bout"] = bout
            sticky["last_comeback_deficit"] = int(round(max_def2))
            sticky["last_comeback_ts_ms"] = ev_ms

    tracker["bout"] = bout
    tracker["prev_winner"] = win
    tracker["prev_w1"] = w1
    tracker["prev_w2"] = w2
    tracker["prev_hp1"] = hp1
    tracker["prev_hp2"] = hp2
    tracker["max_def1"] = max_def1
    tracker["max_def2"] = max_def2
    tracker["sticky"] = sticky

    out = dict(clean_telem)
    out.update(sticky)
    return out


def write_text_atomic(path: Path, text: str) -> None:
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(text, encoding="utf-8")
    os.replace(tmp, path)


def checked_module(raw: bytes) -> tuple[str, str]:
    """-> (wrapped source for the page, sig). Raises ValueError if the checker refuses or is missing."""
    if _coop_code is None:
        raise ValueError("checker_unavailable")
    try:
        body = raw.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise ValueError("invalid_utf8") from exc
    try:
        chk = _coop_code.check(body)
    except _coop_code.Reject as exc:
        raise ValueError(f"rejected:{exc}") from None
    return chk.wrapped(), _coop_code.sig_of(body)


def _bad_list(browser_dir: Path) -> list[str]:
    try:
        return [ln.strip() for ln in (browser_dir / MODULE_BAD).read_text().splitlines() if ln.strip()]
    except OSError:
        return []


def bad_sigs(browser_dir: Path) -> set[str]:
    return set(_bad_list(browser_dir))


def mark_bad(browser_dir: Path, sig: str) -> None:
    if not sig:
        return
    sigs = [s for s in _bad_list(browser_dir) if s != sig][-49:] + [sig]
    try:
        write_text_atomic(browser_dir / MODULE_BAD, "\n".join(sigs) + "\n")
    except OSError:
        pass


def write_module_status(browser_dir: Path, status: dict) -> None:
    try:
        write_text_atomic(browser_dir / MODULE_STATUS, json.dumps(status, ensure_ascii=True, separators=(",", ":")))
    except OSError:
        pass


def write_arena_stats(browser_dir: Path, stats: dict) -> None:
    try:
        payload = dict(stats)
        payload["ts"] = int(time.time())
        write_text_atomic(browser_dir / ARENA_STATS, json.dumps(payload, ensure_ascii=True, separators=(",", ":")))
    except OSError:
        pass


def write_pulse_sync(browser_dir: Path, pulse: dict, sig: str = "") -> None:
    try:
        payload = dict(pulse)
        if sig:
            payload["sig"] = str(sig)[:40]
        now_s = time.time()
        payload["ts"] = int(now_s)
        payload["updated_ms"] = int(now_s * 1000)
        write_text_atomic(browser_dir / PULSE_SYNC, json.dumps(payload, ensure_ascii=True, separators=(",", ":")))
    except OSError:
        pass


def recover_trial(browser_dir: Path) -> str | None:
    """A previous helper died while a module was on trial (hang / CDP timeout): that module is bad for good."""
    trial = browser_dir / MODULE_TRIAL
    try:
        sig = trial.read_text().strip()
    except OSError:
        return None
    mark_bad(browser_dir, sig)
    try:
        trial.unlink()
    except OSError:
        pass
    write_module_status(browser_dir, {"sig": sig, "state": "hang", "reason": "page_froze"})
    log_info(f"module {sig} froze the page last time; it will not be loaded again")
    return sig


# Pre-allocated 2-Slot Shared Frame Buffer (`<work>/browser_src/frame.bin`)
# ---------------------------------------------------------------------------

class DoubleBufferedFrameWriter:
    """Writes RGB24 frames into alternating slots (`gen & 1`) of one pre-allocated file via `pwrite`."""

    def __init__(self, work_browser_dir: Path) -> None:
        work_browser_dir.mkdir(parents=True, exist_ok=True)
        self.path = work_browser_dir / "frame.bin"
        tmp = work_browser_dir / "frame.init.tmp"
        # Initialize clean 2-slot file atomically once on helper startup.
        fd = os.open(str(tmp), os.O_CREAT | os.O_TRUNC | os.O_RDWR, 0o644)
        try:
            os.ftruncate(fd, FRAME_FILE_V2_BYTES)
            init_hdr = HEADER_STRUCT.pack(HEADER_MAGIC, HEADER_VERSION_V2, 0, CARD_W, CARD_H, 0)
            os.pwrite(fd, init_hdr, 0)
        finally:
            os.close(fd)
        os.replace(tmp, self.path)
        self._fd = os.open(str(self.path), os.O_RDWR)
        self.gen = 0

    def write_rgb(self, rgb: bytes, ts_ms: int | None = None) -> int:
        if len(rgb) != RGB_BYTES:
            raise ValueError(f"rgb length {len(rgb)} != {RGB_BYTES}")
        next_gen = self.gen + 1
        slot = next_gen & 1
        slot_offset = HEADER_STRUCT.size + slot * RGB_BYTES
        # 1. Write full RGB24 payload into the inactive slot first.
        view = memoryview(rgb)
        written = 0
        while written < RGB_BYTES:
            n = os.pwrite(self._fd, view[written:], slot_offset + written)
            if n <= 0:
                raise OSError("short_pwrite_rgb")
            written += n
        # 2. Publish new generation + timestamp in the 32-byte header last.
        stamp = now_ms() if ts_ms is None else ts_ms
        hdr = HEADER_STRUCT.pack(HEADER_MAGIC, HEADER_VERSION_V2, next_gen, CARD_W, CARD_H, stamp)
        os.pwrite(self._fd, hdr, 0)
        self.gen = next_gen
        return next_gen

    def close(self) -> None:
        if self._fd >= 0:
            try:
                os.close(self._fd)
            except OSError:
                pass
            self._fd = -1


class FrameMailbox:
    """1-slot latest-JPEG mailbox decoupling CDP pipe reads from ffmpeg decode & pwrite."""

    def __init__(self) -> None:
        self._cond = threading.Condition()
        self._latest: bytes | None = None
        self._closed = False

    def put(self, jpeg_bytes: bytes) -> None:
        with self._cond:
            self._latest = jpeg_bytes
            self._cond.notify()

    def get(self, timeout: float = 0.25) -> bytes | None:
        deadline = time.monotonic() + timeout
        with self._cond:
            while self._latest is None and not self._closed:
                rem = deadline - time.monotonic()
                if rem <= 0:
                    return None
                self._cond.wait(rem)
            if self._closed:
                return None
            pkt = self._latest
            self._latest = None
            return pkt

    def close(self) -> None:
        with self._cond:
            self._closed = True
            self._cond.notify_all()


# ---------------------------------------------------------------------------
# Persistent FFmpeg MPJPEG -> RGB24 Decoder
# ---------------------------------------------------------------------------

class PersistentJpegDecoder:
    """Single long-lived `ffmpeg` process converting JPEG frames -> 390x338 RGB24 (~0.7ms/frame)."""

    def __init__(self, ffmpeg_bin: str) -> None:
        self.ffmpeg_bin = ffmpeg_bin
        self.proc: subprocess.Popen[bytes] | None = None
        self._out_queue: list[bytes] = []
        self._cond = threading.Condition()
        self._warmed = False
        self._closed = False
        self._start()

    def _start(self) -> None:
        cmd = [
            self.ffmpeg_bin,
            "-loglevel", "error",
            "-probesize", "32",
            "-analyzeduration", "0",
            "-fpsprobesize", "0",
            "-fflags", "nobuffer",
            "-flags", "low_delay",
            "-threads", "1",
            "-f", "mpjpeg",
            "-i", "pipe:0",
            "-threads", "1",
            "-vf", f"scale={CARD_W}:{CARD_H}:flags=fast_bilinear",
            "-f", "rawvideo",
            "-pix_fmt", "rgb24",
            "pipe:1",
        ]
        self.proc = subprocess.Popen(
            cmd,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            bufsize=0,
        )
        assert self.proc.stdin is not None
        self.proc.stdin.write(b"--ffboundary\r\n")
        self.proc.stdin.flush()
        t = threading.Thread(target=self._reader_loop, name="ffmpeg-rgb-reader", daemon=True)
        t.start()

    def _reader_loop(self) -> None:
        proc = self.proc
        if proc is None or proc.stdout is None:
            return
        out_fd = proc.stdout.fileno()
        while not self._closed:
            chunk = bytearray()
            while len(chunk) < RGB_BYTES:
                if self._closed:
                    return
                try:
                    rdy, _, _ = select.select([out_fd], [], [], 0.25)
                except (OSError, ValueError):
                    return
                if not rdy:
                    continue
                try:
                    part = os.read(out_fd, RGB_BYTES - len(chunk))
                except OSError:
                    part = b""
                if not part:
                    with self._cond:
                        self._closed = True
                        self._cond.notify_all()
                    return
                chunk.extend(part)
            with self._cond:
                self._out_queue.clear()
                self._out_queue.append(bytes(chunk))
                self._cond.notify_all()

    @staticmethod
    def _mpjpeg_part(jpeg_bytes: bytes) -> bytes:
        hdr = (
            f"Content-Type: image/jpeg\r\n"
            f"Content-Length: {len(jpeg_bytes)}\r\n\r\n"
        ).encode("ascii")
        return hdr + jpeg_bytes + b"\r\n--ffboundary\r\n"

    def decode(self, jpeg_bytes: bytes, timeout: float = 0.5) -> bytes | None:
        if not jpeg_bytes or self.proc is None or self.proc.stdin is None or self._closed:
            return None
        pkt = self._mpjpeg_part(jpeg_bytes)
        try:
            with self._cond:
                self._out_queue.clear()
            if not self._warmed:
                self.proc.stdin.write(pkt + pkt)
                self._warmed = True
            else:
                self.proc.stdin.write(pkt)
            self.proc.stdin.flush()
        except OSError:
            self._closed = True
            return None

        deadline = time.monotonic() + timeout
        with self._cond:
            while not self._out_queue and not self._closed:
                rem = deadline - time.monotonic()
                if rem <= 0:
                    return None
                self._cond.wait(rem)
            if self._out_queue:
                return self._out_queue.pop()
        return None

    def close(self) -> None:
        self._closed = True
        proc = self.proc
        self.proc = None
        if proc is not None:
            try:
                if proc.stdin:
                    proc.stdin.close()
            except OSError:
                pass
            try:
                proc.terminate()
                proc.wait(timeout=1.5)
            except Exception:
                try:
                    proc.kill()
                    proc.wait(timeout=1.0)
                except Exception:
                    pass


# ---------------------------------------------------------------------------
# Minimal CDP Transports: Pipe (fd 3 / fd 4) & Loopback WebSocket (RFC 6455)
# ---------------------------------------------------------------------------

class CdpPipeTransport:
    """`\0`-delimited UTF-8 JSON CDP transport over Chrome `--remote-debugging-pipe`."""

    def __init__(self, write_fd: int, read_fd: int) -> None:
        self._write_fd = write_fd
        self._read_fd = read_fd
        self._buf = bytearray()
        self._write_lock = threading.Lock()
        self._closed = False
        flags = fcntl.fcntl(self._read_fd, fcntl.F_GETFL)
        fcntl.fcntl(self._read_fd, fcntl.F_SETFL, flags | os.O_NONBLOCK)

    def send(self, msg: dict[str, Any]) -> None:
        raw = json.dumps(msg, separators=(",", ":")).encode("utf-8") + b"\x00"
        with self._write_lock:
            view = memoryview(raw)
            sent = 0
            while sent < len(raw):
                if self._closed:
                    raise OSError("cdp_pipe_closed")
                n = os.write(self._write_fd, view[sent:])
                if n <= 0:
                    raise OSError("cdp_pipe_short_write")
                sent += n

    def recv(self, timeout: float = 0.05) -> dict[str, Any] | None:
        deadline = time.monotonic() + timeout
        while not self._closed:
            nul = self._buf.find(0)
            if nul >= 0:
                frame = bytes(self._buf[:nul])
                del self._buf[: nul + 1]
                if not frame:
                    continue
                return json.loads(frame.decode("utf-8"))
            rem = deadline - time.monotonic()
            if rem <= 0:
                return None
            rlist, _, _ = select.select([self._read_fd], [], [], rem)
            if not rlist:
                return None
            try:
                chunk = os.read(self._read_fd, 65536)
            except BlockingIOError:
                continue
            if not chunk:
                self._closed = True
                raise EOFError("cdp_pipe_eof")
            self._buf.extend(chunk)
        return None

    def close(self) -> None:
        self._closed = True
        for fd in (self._write_fd, self._read_fd):
            if fd >= 0:
                try:
                    os.close(fd)
                except OSError:
                    pass
        self._write_fd = -1
        self._read_fd = -1


def ws_encode_client_text(payload_text: str, mask_key: bytes = b"\x37\xfa\x21\x3d") -> bytes:
    body = payload_text.encode("utf-8")
    n = len(body)
    header = bytearray([0x81])
    if n < 126:
        header.append(0x80 | n)
    elif n < 65536:
        header.append(0x80 | 126)
        header.extend(struct.pack("!H", n))
    else:
        header.append(0x80 | 127)
        header.extend(struct.pack("!Q", n))
    header.extend(mask_key)
    masked = bytes(b ^ mask_key[i & 3] for i, b in enumerate(body))
    return bytes(header) + masked


class CdpLoopbackWsTransport:
    """Fallback RFC 6455 WebSocket client bound strictly to 127.0.0.1."""

    def __init__(self, ws_url: str) -> None:
        if not ws_url.startswith("ws://127.0.0.1:"):
            raise ValueError(f"refusing non-loopback ws url: {ws_url}")
        rest = ws_url[len("ws://127.0.0.1:") :]
        port_s, _, path = rest.partition("/")
        port = int(port_s)
        if port == 9222:
            raise ValueError("port 9222 is forbidden")
        req_path = "/" + path
        self._sock = socket.create_connection(("127.0.0.1", port), timeout=5.0)
        key = base64.b64encode(os.urandom(16)).decode("ascii")
        handshake = (
            f"GET {req_path} HTTP/1.1\r\n"
            f"Host: 127.0.0.1:{port}\r\n"
            "Upgrade: websocket\r\n"
            "Connection: Upgrade\r\n"
            f"Sec-WebSocket-Key: {key}\r\n"
            "Sec-WebSocket-Version: 13\r\n\r\n"
        ).encode("ascii")
        self._sock.sendall(handshake)
        resp = bytearray()
        while b"\r\n\r\n" not in resp:
            chunk = self._sock.recv(4096)
            if not chunk:
                raise EOFError("ws_handshake_eof")
            resp.extend(chunk)
        hdr_end = resp.index(b"\r\n\r\n") + 4
        hdr_text = resp[:hdr_end].decode("latin1")
        if "101" not in hdr_text.splitlines()[0]:
            raise RuntimeError(f"ws_handshake_rejected: {hdr_text.splitlines()[0]}")
        expected = base64.b64encode(
            hashlib.sha1((key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode("ascii")).digest()
        ).decode("ascii")
        if expected.lower() not in hdr_text.lower():
            raise RuntimeError("ws_accept_mismatch")
        self._buf = bytearray(resp[hdr_end:])
        self._sock.setblocking(False)
        self._write_lock = threading.Lock()
        self._closed = False

    def send(self, msg: dict[str, Any]) -> None:
        pkt = ws_encode_client_text(json.dumps(msg, separators=(",", ":")), os.urandom(4))
        with self._write_lock:
            view = memoryview(pkt)
            sent = 0
            while sent < len(pkt):
                _, wlist, _ = select.select([], [self._sock], [], 2.0)
                if not wlist:
                    raise TimeoutError("ws_send_timeout")
                sent += self._sock.send(view[sent:])

    def _try_pop_frame(self) -> dict[str, Any] | None:
        while len(self._buf) >= 2:
            b0, b1 = self._buf[0], self._buf[1]
            opcode = b0 & 0x0F
            masked = (b1 & 0x80) != 0
            length = b1 & 0x7F
            idx = 2
            if length == 126:
                if len(self._buf) < 4:
                    return None
                length = struct.unpack("!H", self._buf[2:4])[0]
                idx = 4
            elif length == 127:
                if len(self._buf) < 10:
                    return None
                length = struct.unpack("!Q", self._buf[2:10])[0]
                idx = 10
            mask_bytes = b""
            if masked:
                if len(self._buf) < idx + 4:
                    return None
                mask_bytes = bytes(self._buf[idx : idx + 4])
                idx += 4
            if len(self._buf) < idx + length:
                return None
            payload = bytearray(self._buf[idx : idx + length])
            del self._buf[: idx + length]
            if masked:
                for i in range(length):
                    payload[i] ^= mask_bytes[i & 3]
            if opcode == 0x8:
                self._closed = True
                raise EOFError("ws_closed")
            if opcode == 0x9:
                pong = bytearray([0x8A, 0x80 | min(len(payload), 125)]) + b"\x00\x00\x00\x00" + payload[:125]
                try:
                    self._sock.send(bytes(pong))
                except OSError:
                    pass
                continue
            if opcode == 0x1:
                return json.loads(payload.decode("utf-8"))
        return None

    def recv(self, timeout: float = 0.05) -> dict[str, Any] | None:
        deadline = time.monotonic() + timeout
        while not self._closed:
            msg = self._try_pop_frame()
            if msg is not None:
                return msg
            rem = deadline - time.monotonic()
            if rem <= 0:
                return None
            rlist, _, _ = select.select([self._sock], [], [], rem)
            if not rlist:
                return None
            try:
                chunk = self._sock.recv(65536)
            except BlockingIOError:
                continue
            if not chunk:
                self._closed = True
                raise EOFError("ws_eof")
            self._buf.extend(chunk)
        return None

    def close(self) -> None:
        self._closed = True
        try:
            self._sock.close()
        except OSError:
            pass


# ---------------------------------------------------------------------------
# Chrome Session Driver
# ---------------------------------------------------------------------------

class CdpSession:
    def __init__(
        self,
        transport: CdpPipeTransport | CdpLoopbackWsTransport,
        event_hook: Callable[[dict[str, Any]], None] | None = None,
    ) -> None:
        self.transport = transport
        self._next_id = 1
        self._event_hook = event_hook
        self.events: list[dict[str, Any]] = []

    def set_event_hook(self, hook: Callable[[dict[str, Any]], None] | None) -> None:
        self._event_hook = hook
        while self.events and self._event_hook is not None:
            self._event_hook(self.events.pop(0))

    def call(
        self,
        method: str,
        params: dict[str, Any] | None = None,
        session_id: str | None = None,
        timeout: float = 5.0,
    ) -> dict[str, Any]:
        req_id = self._next_id
        self._next_id += 1
        msg: dict[str, Any] = {"id": req_id, "method": method, "params": params or {}}
        if session_id:
            msg["sessionId"] = session_id
        self.transport.send(msg)
        deadline = time.monotonic() + timeout
        while True:
            rem = deadline - time.monotonic()
            if rem <= 0:
                raise TimeoutError(f"cdp_timeout:{method}")
            pkt = self.transport.recv(timeout=min(0.1, rem))
            if pkt is None:
                continue
            if pkt.get("id") == req_id:
                if "error" in pkt:
                    raise RuntimeError(f"cdp_error:{method}:{pkt['error']}")
                return pkt.get("result", {})
            if "method" in pkt:
                if self._event_hook is not None:
                    self._event_hook(pkt)
                else:
                    self.events.append(pkt)

    def send_nowait(
        self,
        method: str,
        params: dict[str, Any] | None = None,
        session_id: str | None = None,
    ) -> int:
        req_id = self._next_id
        self._next_id += 1
        msg: dict[str, Any] = {"id": req_id, "method": method, "params": params or {}}
        if session_id:
            msg["sessionId"] = session_id
        self.transport.send(msg)
        return req_id

    def pump(self, timeout: float = 0.03) -> None:
        pkt = self.transport.recv(timeout=timeout)
        while pkt is not None:
            if "method" in pkt:
                if self._event_hook is not None:
                    self._event_hook(pkt)
                else:
                    self.events.append(pkt)
            pkt = self.transport.recv(timeout=0.0)


def build_chrome_base_args(profile_dir: Path, disable_gpu: bool, chrome_bin: str = "") -> list[str]:
    is_headless_shell = "chrome-headless-shell" in Path(chrome_bin).name.lower() if chrome_bin else False
    args = [
        "--headless" if is_headless_shell else "--headless=new",
        f"--user-data-dir={profile_dir}",
        "--no-first-run",
        "--no-default-browser-check",
        "--disable-extensions",
        "--disable-background-networking",
        "--disable-background-timer-throttling",
        "--disable-renderer-backgrounding",
        "--disable-backgrounding-occluded-windows",
        "--disable-ipc-flooding-protection",
        "--disable-sync",
        "--disable-translate",
        "--mute-audio",
        "--hide-scrollbars",
        f"--window-size={CARD_W},{CARD_H}",
        "--force-device-scale-factor=1",
        # The page is local (file://). Model-written co-op code runs in it, so give it no network at all:
        # every http(s)/ws request goes to a dead proxy (loopback included) and no host name resolves.
        "--proxy-server=http://127.0.0.1:9",
        "--proxy-bypass-list=<-loopback>",
        "--host-resolver-rules=MAP * ~NOTFOUND",
    ]
    if disable_gpu:
        args.append("--disable-gpu")
    else:
        args.append("--ignore-gpu-blocklist")
        if is_headless_shell and sys.platform == "darwin":
            args.extend(["--use-gl=angle", "--use-angle=metal"])
    return args


def launch_chrome_pipe(chrome_bin: str, profile_dir: Path, disable_gpu: bool) -> tuple[subprocess.Popen[bytes], CdpPipeTransport]:
    in_r, in_w = os.pipe()
    out_r, out_w = os.pipe()
    hi_in_r = fcntl.fcntl(in_r, fcntl.F_DUPFD, 10)
    os.close(in_r)
    hi_out_w = fcntl.fcntl(out_w, fcntl.F_DUPFD, 10)
    os.close(out_w)

    def child_setup() -> None:
        os.dup2(hi_in_r, 3)
        os.dup2(hi_out_w, 4)
        os.close(hi_in_r)
        os.close(hi_out_w)

    cmd = [chrome_bin, "--remote-debugging-pipe", *build_chrome_base_args(profile_dir, disable_gpu, chrome_bin), "about:blank"]
    try:
        proc = subprocess.Popen(
            cmd,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            # Include hi_in_r/hi_out_w so CPython 3.9 (/usr/bin/python3 on macOS, which closes
            # non-pass_fds before running preexec_fn) keeps them open until child_setup dup2s 3/4.
            pass_fds=(3, 4, hi_in_r, hi_out_w),
            preexec_fn=child_setup,
        )
    except Exception:
        for fd in (hi_in_r, in_w, out_r, hi_out_w):
            try:
                os.close(fd)
            except OSError:
                pass
        raise

    os.close(hi_in_r)
    os.close(hi_out_w)
    return proc, CdpPipeTransport(write_fd=in_w, read_fd=out_r)


def launch_chrome_loopback_ws(
    chrome_bin: str, profile_dir: Path, disable_gpu: bool
) -> tuple[subprocess.Popen[bytes], CdpLoopbackWsTransport]:
    active_port_file = profile_dir / "DevToolsActivePort"
    try:
        active_port_file.unlink()
    except OSError:
        pass
    cmd = [
        chrome_bin,
        "--remote-debugging-address=127.0.0.1",
        "--remote-debugging-port=0",
        *build_chrome_base_args(profile_dir, disable_gpu, chrome_bin),
        "about:blank",
    ]
    proc = subprocess.Popen(
        cmd,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    deadline = time.monotonic() + 8.0
    ws_url: str | None = None
    while time.monotonic() < deadline:
        if proc.poll() is not None:
            raise RuntimeError(f"chrome_exited_early:{proc.returncode}")
        if active_port_file.is_file():
            lines = active_port_file.read_text(encoding="utf-8", errors="replace").splitlines()
            if len(lines) >= 2 and lines[0].strip().isdigit():
                port = int(lines[0].strip())
                path = lines[1].strip()
                ws_url = f"ws://127.0.0.1:{port}{path}"
                break
        time.sleep(0.05)
    if not ws_url:
        try:
            proc.kill()
        except OSError:
            pass
        raise TimeoutError("devtools_active_port_timeout")
    return proc, CdpLoopbackWsTransport(ws_url)


def run_helper(args: argparse.Namespace) -> int:
    work_dir = Path(args.work).resolve()
    repo_dir = Path(args.repo).resolve()
    browser_dir = work_dir / "browser_src"
    profile_dir = browser_dir / "chrome-profile"
    browser_dir.mkdir(parents=True, exist_ok=True)
    profile_dir.mkdir(parents=True, exist_ok=True)

    env_fps = os.environ.get("BROWSER_SRC_FPS")
    target_fps = float(env_fps) if env_fps else float(args.target_fps)
    target_fps = max(1.0, min(30.0, target_fps))
    jpeg_quality = max(40, min(95, int(args.jpeg_quality)))
    capture_pref = (os.environ.get("BROWSER_SRC_CAPTURE") or args.capture_mode or "auto").strip().lower()

    ffmpeg_bin = resolve_ffmpeg(args.ffmpeg)
    if not ffmpeg_bin:
        log_info("ffmpeg not found; exiting for fallback to draw_artifacts")
        return EX_CONFIG

    index_html = repo_dir / "assets" / "browser_src" / "index.html"
    demo_scene = repo_dir / "assets" / "browser_src" / "demo_scene.json"
    if not index_html.is_file():
        log_info(f"missing {index_html}")
        return EX_CONFIG

    stop_event = threading.Event()
    mailbox = FrameMailbox()
    children_lock = threading.Lock()
    chrome_proc_ref: list[subprocess.Popen[bytes] | None] = [None]
    decoder_ref: list[PersistentJpegDecoder | None] = [None]
    writer_ref: list[DoubleBufferedFrameWriter | None] = [None]

    def cleanup_all() -> None:
        stop_event.set()
        mailbox.close()
        with children_lock:
            dec = decoder_ref[0]
            decoder_ref[0] = None
            cproc = chrome_proc_ref[0]
            chrome_proc_ref[0] = None
            fwriter = writer_ref[0]
            writer_ref[0] = None
        if dec is not None:
            dec.close()
        if fwriter is not None:
            fwriter.close()
        if cproc is not None:
            try:
                cproc.terminate()
                cproc.wait(timeout=1.5)
            except Exception:
                try:
                    cproc.kill()
                    cproc.wait(timeout=1.0)
                except Exception:
                    pass
        try:
            if os.getpgrp() == os.getpid():
                signal.signal(signal.SIGTERM, signal.SIG_IGN)
                os.killpg(os.getpid(), signal.SIGTERM)
        except OSError:
            pass

    def on_signal(_signum: int, _frame: Any) -> None:
        stop_event.set()
        mailbox.close()

    signal.signal(signal.SIGTERM, on_signal)
    signal.signal(signal.SIGINT, on_signal)

    if args.watch_stdin:
        def stdin_watchdog() -> None:
            try:
                while not stop_event.is_set():
                    rdy, _, _ = select.select([0], [], [], 0.25)
                    if not rdy:
                        continue
                    data = os.read(0, 256)
                    if not data:
                        stop_event.set()
                        mailbox.close()
                        break
            except Exception:
                stop_event.set()
                mailbox.close()

        threading.Thread(target=stdin_watchdog, name="stdin-eof-watch", daemon=True).start()

    if not args.synthetic_jpeg:
        chrome_bin = args.chrome or os.environ.get("BROWSER_SRC_CHROME") or resolve_default_chrome()
        if not (Path(chrome_bin).is_file() and os.access(chrome_bin, os.X_OK)):
            log_info(f"Chrome binary not found at {chrome_bin}")
            return EX_CONFIG
    else:
        chrome_bin = ""

    fwriter = DoubleBufferedFrameWriter(browser_dir)
    dec = PersistentJpegDecoder(ffmpeg_bin)
    with children_lock:
        writer_ref[0] = fwriter
        decoder_ref[0] = dec

    # Optional synthetic mode (offline pipeline benchmark without Chrome, exercising real ffmpeg + v2 frame.bin).
    if args.synthetic_jpeg:
        src_jpg = Path(args.synthetic_jpeg).read_bytes()
        interval = 1.0 / target_fps
        next_tick = time.monotonic()
        try:
            while not stop_event.is_set():
                rgb = dec.decode(src_jpg)
                if rgb is not None:
                    fwriter.write_rgb(rgb)
                next_tick += interval
                rem = next_tick - time.monotonic()
                if rem > 0:
                    stop_event.wait(rem)
                elif rem < -interval:
                    next_tick = time.monotonic()
        finally:
            cleanup_all()
        return 0

    disable_gpu = bool(args.disable_gpu or env_truthy(os.environ.get("BROWSER_SRC_DISABLE_GPU")))

    # Dedicated decode + pwrite worker thread so CDP pipe reception NEVER stalls on ffmpeg or I/O.
    def decode_worker() -> None:
        while not stop_event.is_set():
            jpg = mailbox.get(timeout=0.25)
            if jpg is None:
                continue
            rgb = dec.decode(jpg)
            if rgb is not None and not stop_event.is_set():
                try:
                    fwriter.write_rgb(rgb)
                except OSError:
                    break

    worker_thread = threading.Thread(target=decode_worker, name="bsrc-decode-worker", daemon=True)
    worker_thread.start()

    transport: CdpPipeTransport | CdpLoopbackWsTransport | None = None
    try:
        try:
            cproc, transport = launch_chrome_pipe(chrome_bin, profile_dir, disable_gpu)
            mode_label = "pipe"
        except Exception as pipe_err:
            log_info(f"pipe CDP unavailable ({pipe_err}); falling back to 127.0.0.1 ephemeral WebSocket")
            cproc, transport = launch_chrome_loopback_ws(chrome_bin, profile_dir, disable_gpu)
            mode_label = "loopback_ws"

        with children_lock:
            chrome_proc_ref[0] = cproc

        cdp = CdpSession(transport)
        targets_res = cdp.call("Target.getTargets")
        page_target_id: str | None = None
        for ti in targets_res.get("targetInfos", []):
            if ti.get("type") == "page":
                page_target_id = ti.get("targetId")
                break
        if not page_target_id:
            # No width/height here: recent Chrome rejects them for a tab ("Target position can only be set for new
            # windows"). The size is pinned by Emulation.setDeviceMetricsOverride below instead.
            created = cdp.call("Target.createTarget", {"url": "about:blank"})
            page_target_id = created["targetId"]

        attached = cdp.call("Target.attachToTarget", {"targetId": page_target_id, "flatten": True})
        session_id = attached["sessionId"]

        cdp.call(
            "Emulation.setDeviceMetricsOverride",
            {"width": CARD_W, "height": CARD_H, "deviceScaleFactor": 1, "mobile": False},
            session_id=session_id,
        )
        cdp.call("Page.enable", {}, session_id=session_id)
        cdp.call("Runtime.enable", {}, session_id=session_id)
        try:
            cdp.call("Page.bringToFront", {}, session_id=session_id)
        except Exception:
            pass
        try:
            cdp.call("Emulation.setFocusEmulationEnabled", {"enabled": True}, session_id=session_id)
        except Exception:
            pass

        use_binding = capture_pref in ("auto", "binding")
        if use_binding:
            cdp.call("Runtime.addBinding", {"name": "__bunshinFrame"}, session_id=session_id)

        last_inbound_frame_t = [time.monotonic()]
        binding_frames = [0]
        last_frame_t = [time.monotonic()]   # any frame from the page (also while no module is on air): the hang watchdog's clock
        module_active = [False]             # frames go to the stream only while a co-op module runs (no demo cube on air)

        def handle_cdp_event(ev: dict[str, Any]) -> None:
            m = ev.get("method")
            if m == "Runtime.bindingCalled":
                params = ev.get("params", {})
                if params.get("name") == "__bunshinFrame":
                    b64 = params.get("payload")
                    if isinstance(b64, str) and b64:
                        try:
                            last_inbound_frame_t[0] = last_frame_t[0] = time.monotonic()
                            binding_frames[0] += 1
                            if module_active[0]:
                                mailbox.put(base64.b64decode(b64))
                        except Exception:
                            pass
            elif m == "Page.screencastFrame":
                params = ev.get("params", {})
                ack_sid = params.get("sessionId")
                if ack_sid is not None:
                    # Ack IMMEDIATELY before decoding so Chrome's compositor never waits.
                    try:
                        cdp.send_nowait(
                            "Page.screencastFrameAck",
                            {"sessionId": ack_sid},
                            session_id=session_id,
                        )
                    except Exception:
                        pass
                b64 = params.get("data")
                if isinstance(b64, str) and b64:
                    try:
                        last_inbound_frame_t[0] = last_frame_t[0] = time.monotonic()
                        if module_active[0]:
                            mailbox.put(base64.b64decode(b64))
                    except Exception:
                        pass

        cdp.set_event_hook(handle_cdp_event)

        file_url = index_html.as_uri()
        cdp.call("Page.navigate", {"url": file_url}, session_id=session_id)

        ready = False
        wait_deadline = time.monotonic() + 6.0
        while time.monotonic() < wait_deadline and not stop_event.is_set():
            res = cdp.call(
                "Runtime.evaluate",
                {"expression": "typeof window.applyScene === 'function'", "returnByValue": True},
                session_id=session_id,
            )
            if res.get("result", {}).get("value") is True:
                ready = True
                break
            time.sleep(0.03)
        if not ready:
            raise RuntimeError("page_load_timeout")

        if use_binding:
            # Ensure binding is registered in the loaded context and configure exact target fps.
            try:
                cdp.call("Runtime.addBinding", {"name": "__bunshinFrame"}, session_id=session_id)
            except Exception:
                pass
            cdp.call(
                "Runtime.evaluate",
                {
                    "expression": (
                        f"typeof window.__setCaptureConfig === 'function' && "
                        f"window.__setCaptureConfig({target_fps:.3f}, {jpeg_quality / 100.0:.2f})"
                    ),
                    "returnByValue": True,
                },
                session_id=session_id,
            )

        validated_scene_path = browser_dir / "validated_scene.json"
        last_scene_sig: tuple[int, int] | None = None

        def apply_scene_file(path: Path) -> bool:
            try:
                raw = path.read_bytes()
                clean = validate_scene_bytes(raw)
                payload = json.dumps(clean, ensure_ascii=False, separators=(",", ":"))
                eval_res = cdp.call(
                    "Runtime.evaluate",
                    {"expression": f"window.applyScene({payload})", "returnByValue": True},
                    session_id=session_id,
                )
                val = eval_res.get("result", {}).get("value")
                return isinstance(val, dict) and bool(val.get("ok"))
            except Exception as exc:
                log_info(f"scene rejected by helper ({path.name}): {exc}")
                return False

        if validated_scene_path.is_file():
            st = validated_scene_path.stat()
            last_scene_sig = (st.st_mtime_ns, st.st_size)
            if not apply_scene_file(validated_scene_path) and demo_scene.is_file():
                apply_scene_file(demo_scene)
        elif demo_scene.is_file():
            apply_scene_file(demo_scene)

        # ---- co-op module (checked file -> page). Never via the command line or a URL.
        module_path = browser_dir / MODULE_FILE
        good_path = browser_dir / MODULE_GOOD
        trial_path = browser_dir / MODULE_TRIAL
        recover_trial(browser_dir)
        last_module_sig: tuple[int, int] | None = None
        trial: dict[str, Any] = {}

        def apply_module_bytes(raw: bytes, label: str, on_trial: bool) -> bool:
            try:
                wrapped, sig = checked_module(raw)
            except ValueError as exc:
                log_info(f"module rejected by helper ({label}): {exc}")
                write_module_status(browser_dir, {"sig": "", "state": "rejected", "reason": str(exc)[:80]})
                return False
            if sig in bad_sigs(browser_dir):
                write_module_status(browser_dir, {"sig": sig, "state": "hang", "reason": "known_bad"})
                return False
            if on_trial:
                write_text_atomic(trial_path, sig)
                write_module_status(browser_dir, {"sig": sig, "state": "trial", "reason": ""})
            res = cdp.call(
                "Runtime.evaluate",
                {"expression": f"window.applyModule({json.dumps(wrapped, ensure_ascii=True)}, {json.dumps(sig)})",
                 "returnByValue": True},
                session_id=session_id,
                timeout=3.0,
            )
            val = res.get("result", {}).get("value")
            ok = isinstance(val, dict) and bool(val.get("ok"))
            if ok:
                module_active[0] = True
            if ok and on_trial:
                trial.clear()
                trial.update(sig=sig, raw=raw, t=time.monotonic())
            else:
                try:
                    trial_path.unlink()
                except OSError:
                    pass
            if not ok:
                st = {"sig": sig, "state": "rejected",
                      "reason": str((val or {}).get("reason", "page"))[:40]}
                if (val or {}).get("error"):
                    st["error"] = str(val.get("error"))
                write_module_status(browser_dir, st)
            return ok

        def load_module_file() -> None:
            raw = b""
            try:
                raw = module_path.read_bytes()
            except OSError:
                return
            if apply_module_bytes(raw, MODULE_FILE, True):
                return
            try:
                good = good_path.read_bytes()
            except OSError:
                return
            if good != raw:
                apply_module_bytes(good, MODULE_GOOD, False)

        if module_path.is_file():
            st = module_path.stat()
            last_module_sig = (st.st_mtime_ns, st.st_size)
            load_module_file()

        screencast_active = False
        if capture_pref == "screencast":
            # Note: `everyNthFrame` MUST be 1 because Chromium's `DevToolsVideoConsumer` already
            # caps capture at `kDefaultMinCapturePeriod = 100 ms` (10 fps).
            cdp.call(
                "Page.startScreencast",
                {
                    "format": "jpeg",
                    "quality": jpeg_quality,
                    "maxWidth": CARD_W,
                    "maxHeight": CARD_H,
                    "everyNthFrame": 1,
                },
                session_id=session_id,
            )
            screencast_active = True

        log_info(
            f"started cdp={mode_label} capture={capture_pref} gpu={'off' if disable_gpu else 'on'} "
            f"size={CARD_W}x{CARD_H} target_fps={target_fps:.1f}"
        )

        boot_t = time.monotonic()
        last_scene_poll = 0.0
        fast_screenshot_supported = True
        last_status_poll = 0.0
        last_status: dict[str, Any] | None = None
        last_status_t = 0.0
        last_arena_telem: dict[str, Any] | None = None
        last_pulse_telem: dict[str, Any] | None = None
        arena_tracker = new_arena_climax_tracker()

        while not stop_event.is_set():
            if cproc.poll() is not None:
                log_info(f"Chrome exited with code {cproc.returncode}")
                return 1

            cdp.pump(timeout=0.025)
            now_mono = time.monotonic()

            # Fallback safety net: if `auto` mode got zero `__bunshinFrame` pushes after 0.6s
            # (e.g. custom page without binding), enable `startScreencast(everyNthFrame=1)`.
            if (
                capture_pref == "auto"
                and not screencast_active
                and binding_frames[0] == 0
                and (now_mono - boot_t) >= 0.6
            ):
                log_info("no __bunshinFrame push detected; enabling startScreencast(everyNthFrame=1) fallback")
                cdp.call(
                    "Page.startScreencast",
                    {
                        "format": "jpeg",
                        "quality": jpeg_quality,
                        "maxWidth": CARD_W,
                        "maxHeight": CARD_H,
                        "everyNthFrame": 1,
                    },
                    session_id=session_id,
                )
                screencast_active = True

            # Static-scene / screenshot fallback keepalive: if screencast is silent for >0.5s
            # (or `capture_pref == "screenshot"`), capture a JPEG snapshot directly so static
            # 3D scenes never trip Rust's 2s stale fallback.
            quiet_sec = now_mono - last_inbound_frame_t[0]
            want_shot = (
                (capture_pref == "screenshot" and quiet_sec >= (1.0 / target_fps))
                or (screencast_active and quiet_sec >= 0.5)
            )
            if want_shot:
                shot_params: dict[str, Any] = {
                    "format": "jpeg",
                    "quality": jpeg_quality,
                    "fromSurface": True,
                }
                if fast_screenshot_supported:
                    shot_params["optimizeForSpeed"] = True
                try:
                    res = cdp.call("Page.captureScreenshot", shot_params, session_id=session_id, timeout=1.5)
                except RuntimeError as err:
                    if "optimizeForSpeed" in str(err):
                        fast_screenshot_supported = False
                        shot_params.pop("optimizeForSpeed", None)
                        res = cdp.call("Page.captureScreenshot", shot_params, session_id=session_id, timeout=1.5)
                    else:
                        raise
                b64 = res.get("data")
                if isinstance(b64, str) and b64:
                    if module_active[0]:
                        mailbox.put(base64.b64decode(b64))
                    last_inbound_frame_t[0] = last_frame_t[0] = time.monotonic()

            if now_mono - last_scene_poll >= 0.15:
                last_scene_poll = now_mono
                if validated_scene_path.is_file():
                    try:
                        st = validated_scene_path.stat()
                        sig = (st.st_mtime_ns, st.st_size)
                    except OSError:
                        sig = None
                    if sig is not None and sig != last_scene_sig:
                        last_scene_sig = sig
                        apply_scene_file(validated_scene_path)
                if module_path.is_file():
                    try:
                        st = module_path.stat()
                        msig = (st.st_mtime_ns, st.st_size)
                    except OSError:
                        msig = None
                    if msig is not None and msig != last_module_sig:
                        last_module_sig = msig
                        load_module_file()

            # co-op module watchdog: frames must keep coming while a new module is on trial
            if trial:
                since = now_mono - trial["t"]
                if now_mono - max(last_frame_t[0], trial["t"]) > MODULE_HANG_S:
                    log_info(f"module {trial['sig']} froze the page; rebuilding Chrome with the last good module")
                    mark_bad(browser_dir, trial["sig"])
                    try:
                        trial_path.unlink()
                    except OSError:
                        pass
                    write_module_status(browser_dir, {"sig": trial["sig"], "state": "hang", "reason": "page_froze"})
                    return 1
                page = last_status or {}
                if page.get("sig") == trial["sig"] and page.get("state") in ("dropped", "rejected"):
                    try:
                        trial_path.unlink()          # the page refused or dropped it by itself: not good, not a hang
                    except OSError:
                        pass
                    trial.clear()
                elif (since >= MODULE_TRIAL_S and last_frame_t[0] > trial["t"] + MODULE_TRIAL_S * 0.5
                      and page.get("sig") == trial["sig"] and page.get("state") == "ok"
                      and last_status_t > trial["t"] + MODULE_TRIAL_S * 0.5):
                    try:
                        write_text_atomic(good_path, trial["raw"].decode("utf-8"))
                        trial_path.unlink()
                    except OSError:
                        pass
                    trial.clear()
            poll_iv = 0.5 if module_active[0] else 1.0
            if now_mono - last_status_poll >= poll_iv:
                last_status_poll = now_mono
                try:
                    res = cdp.call("Runtime.evaluate",
                                   {"expression": "({s: window.__coopStatus, a: window.__coopActive(), t: window.__coopTelemetry})",
                                    "returnByValue": True},
                                   session_id=session_id, timeout=2.0)
                    both = res.get("result", {}).get("value") or {}
                    val = both.get("s") if isinstance(both, dict) else None
                    telem = both.get("t") if isinstance(both, dict) else None
                    module_active[0] = bool(isinstance(both, dict) and both.get("a"))
                    if isinstance(val, dict):
                        last_status_t = now_mono
                    if isinstance(val, dict) and val != last_status and val.get("state") not in (None, "none"):
                        last_status = val
                        st = {k: str(val.get(k, ""))[:80] for k in ("sig", "state", "reason")}
                        if val.get("error"):
                            st["error"] = str(val.get("error"))
                        write_module_status(browser_dir, st)
                    if isinstance(telem, dict) and telem:
                        clean_telem, pulse_telem = split_pulse_telemetry(telem)
                        if clean_telem:
                            enriched_arena = update_arena_climax_ledger(arena_tracker, clean_telem, pulse_telem)
                            if enriched_arena != last_arena_telem:
                                last_arena_telem = enriched_arena
                                write_arena_stats(browser_dir, enriched_arena)
                        if pulse_telem and pulse_telem != last_pulse_telem:
                            last_pulse_telem = pulse_telem
                            cur_sig = str((val or last_status or {}).get("sig") or "")
                            write_pulse_sync(browser_dir, pulse_telem, sig=cur_sig)
                except TimeoutError:
                    if trial:
                        mark_bad(browser_dir, trial["sig"])
                        write_module_status(browser_dir, {"sig": trial["sig"], "state": "hang", "reason": "page_froze"})
                        try:
                            trial_path.unlink()
                        except OSError:
                            pass
                    raise
        return 0
    except Exception as exc:
        log_info(f"helper error: {exc}")
        return 1
    finally:
        if transport is not None:
            transport.close()
        cleanup_all()


# ---------------------------------------------------------------------------
# Self-Test Suite (Zero Chrome, Zero Pillow, Runs on Stock M1 `/usr/bin/python3`)
# ---------------------------------------------------------------------------

_TEST_JPEG_BLUE_B64 = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAMCAgMCAgMDAwMEAwMEBQgFBQQEBQoHBwYIDAoMDAsKCwsNDhIQDQ4RDgsLEBYQERMUFRUVDA8XGBYUGBIUFRT/2wBDAQMEBAUEBQkFBQkUDQsNFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBT/wAARCAAIAAgDASIAAhEBAxEB/8QAHwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQAAAF9AQIDAAQRBRIhMUEGE1FhByJxFDKBkaEII0KxwRVS0fAkM2JyggkKFhcYGRolJicoKSo0NTY3ODk6Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWGh4iJipKTlJWWl5iZmqKjpKWmp6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/8QAHwEAAwEBAQEBAQEBAQAAAAAAAAECAwQFBgcICQoL/8QAtREAAgECBAQDBAcFBAQAAQJ3AAECAxEEBSExBhJBUQdhcRMiMoEIFEKRobHBCSMzUvAVYnLRChYkNOEl8RcYGRomJygpKjU2Nzg5OkNERUZHSElKU1RVVldYWVpjZGVmZ2hpanN0dXZ3eHl6goOEhYaHiImKkpOUlZaXmJmaoqOkpaanqKmqsrO0tba3uLm6wsPExcbHyMnK0tPU1dbX2Nna4uPk5ebn6Onq8vP09fb3+Pn6/9oADAMBAAIRAxEAPwDQooor+tT8XP/Z"

_TEST_JPEG_CORAL_B64 = "/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAMCAgMCAgMDAwMEAwMEBQgFBQQEBQoHBwYIDAoMDAsKCwsNDhIQDQ4RDgsLEBYQERMUFRUVDA8XGBYUGBIUFRT/2wBDAQMEBAUEBQkFBQkUDQsNFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBT/wAARCAAIAAgDASIAAhEBAxEB/8QAHwAAAQUBAQEBAQEAAAAAAAAAAAECAwQFBgcICQoL/8QAtRAAAgEDAwIEAwUFBAQAAAF9AQIDAAQRBRIhMUEGE1FhByJxFDKBkaEII0KxwRVS0fAkM2JyggkKFhcYGRolJicoKSo0NTY3ODk6Q0RFRkdISUpTVFVWV1hZWmNkZWZnaGlqc3R1dnd4eXqDhIWGh4iJipKTlJWWl5iZmqKjpKWmp6ipqrKztLW2t7i5usLDxMXGx8jJytLT1NXW19jZ2uHi4+Tl5ufo6erx8vP09fb3+Pn6/8QAHwEAAwEBAQEBAQEBAQAAAAAAAAECAwQFBgcICQoL/8QAtREAAgECBAQDBAcFBAQAAQJ3AAECAxEEBSExBhJBUQdhcRMiMoEIFEKRobHBCSMzUvAVYnLRChYkNOEl8RcYGRomJygpKjU2Nzg5OkNERUZHSElKU1RVVldYWVpjZGVmZ2hpanN0dXZ3eHl6goOEhYaHiImKkpOUlZaXmJmaoqOkpaanqKmqsrO0tba3uLm6wsPExcbHyMnK0tPU1dbX2Nna4uPk5ebn6Onq8vP09fb3+Pn6/9oADAMBAAIRAxEAPwDgqKKK8c/ts//Z"


def run_self_test() -> int:
    repo_dir = Path(__file__).resolve().parent.parent
    demo_path = repo_dir / "assets" / "browser_src" / "demo_scene.json"
    assert demo_path.is_file(), f"missing {demo_path}"
    demo_clean = validate_scene_bytes(demo_path.read_bytes())
    assert demo_clean["v"] == 1
    assert demo_clean["objects"][0]["type"] == "box"

    all_shapes = {
        "v": 1,
        "title": "Five Shapes",
        "bg": "#10131A",
        "camera": {"x": 0, "y": 2, "z": 6, "lookAt": [0, 0, 0]},
        "objects": [
            {"id": f"s_{t}", "type": t, "w": 1, "h": 1, "d": 1, "color": "#4F8BFF", "spin": [0, 0.01, 0]}
            for t in ("box", "sphere", "plane", "cylinder", "cone")
        ],
    }
    res = validate_scene_bytes(json.dumps(all_shapes).encode("utf-8"))
    assert len(res["objects"]) == 5

    try:
        validate_scene_bytes(b" " * (MAX_SCENE_BYTES + 1))
        raise AssertionError("oversized scene should fail")
    except ValueError as exc:
        assert "too_large" in str(exc)

    bad_cases = [
        {"v": 2, "objects": []},
        {"v": 1, "script": "alert(1)", "objects": []},
        {"v": 1, "js": "1+1", "objects": []},
        {"v": 1, "html": "<b>x</b>", "objects": []},
        {"v": 1, "url": "https://example.com", "objects": []},
        {"v": 1, "src": "evil.js", "objects": []},
        {"v": 1, "onclick": "evil()", "objects": []},
        {"v": 1, "extra": 123, "objects": []},
        {"v": 1, "title": "javascript:alert(1)", "objects": []},
        {"v": 1, "title": "() => 1", "objects": []},
        {"v": 1, "bg": "red", "objects": []},
        {"v": 1, "camera": {"x": 1001, "y": 0, "z": 5, "lookAt": [0, 0, 0]}, "objects": []},
        {"v": 1, "objects": [{"id": "bad id!", "type": "box"}]},
        {"v": 1, "objects": [{"id": "ok", "type": "torus"}]},
        {"v": 1, "objects": [{"id": f"c{i}", "type": "box"} for i in range(33)]},
    ]
    for bad in bad_cases:
        failed = False
        try:
            validate_scene_bytes(json.dumps(bad).encode("utf-8"))
        except ValueError:
            failed = True
        assert failed, f"expected rejection for {bad}"

    r1, w1 = os.pipe()
    r2, w2 = os.pipe()
    t_a = CdpPipeTransport(write_fd=w1, read_fd=r2)
    t_b = CdpPipeTransport(write_fd=w2, read_fd=r1)
    try:
        t_a.send({"id": 7, "method": "Page.enable", "params": {}})
        got = t_b.recv(timeout=1.0)
        assert got == {"id": 7, "method": "Page.enable", "params": {}}
    finally:
        t_a.close()
        t_b.close()

    ffmpeg_bin = resolve_ffmpeg()
    if ffmpeg_bin:
        with tempfile.TemporaryDirectory(prefix="bsrc_py_ut_") as td:
            bdir = Path(td)
            writer = DoubleBufferedFrameWriter(bdir)
            dec = PersistentJpegDecoder(ffmpeg_bin)
            try:
                j_blue = base64.b64decode(_TEST_JPEG_BLUE_B64)
                j_coral = base64.b64decode(_TEST_JPEG_CORAL_B64)
                rgb1 = dec.decode(j_blue, timeout=2.0)
                assert rgb1 is not None and len(rgb1) == RGB_BYTES
                assert rgb1[2] > 200 and rgb1[0] < 120, f"expected blue, got {list(rgb1[:3])}"
                g1 = writer.write_rgb(rgb1, ts_ms=123456789)
                assert g1 == 1

                rgb2 = dec.decode(j_coral, timeout=2.0)
                assert rgb2 is not None and len(rgb2) == RGB_BYTES
                assert rgb2[0] > 180 and rgb2[1] < 100, f"expected coral, got {list(rgb2[:3])}"
                g2 = writer.write_rgb(rgb2, ts_ms=123456999)
                assert g2 == 2

                raw_file = (bdir / "frame.bin").read_bytes()
                assert len(raw_file) == FRAME_FILE_V2_BYTES
                magic, ver, gen, w, h, ts = HEADER_STRUCT.unpack(raw_file[: HEADER_STRUCT.size])
                assert (magic, ver, gen, w, h, ts) == (b"BSRC", 2, 2, CARD_W, CARD_H, 123456999)
                # Slot 1 (gen=1, odd) still has blue; Slot 0 (gen=2, even) has coral!
                s0 = raw_file[HEADER_STRUCT.size : HEADER_STRUCT.size + 3]
                s1 = raw_file[HEADER_STRUCT.size + RGB_BYTES : HEADER_STRUCT.size + RGB_BYTES + 3]
                assert s0[0] > 180 and s0[1] < 100, f"slot 0 coral: {list(s0)}"
                assert s1[2] > 200 and s1[0] < 120, f"slot 1 blue: {list(s1)}"
            finally:
                dec.close()
                writer.close()

    print("browser_src_helper: self-test ok")
    return 0


def build_arg_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(description="mini_bunshinkyoku centre-column browser source helper")
    p.add_argument("--work", default="./work", help="Broadcast work directory")
    p.add_argument(
        "--repo",
        default=str(Path(__file__).resolve().parent.parent),
        help="Path to mini_bunshinkyoku crate root",
    )
    p.add_argument("--chrome", default=None, help="Explicit Chrome executable path")
    p.add_argument("--ffmpeg", default=None, help="Explicit ffmpeg executable path")
    p.add_argument("--disable-gpu", action="store_true", help="Pass --disable-gpu to Chrome")
    p.add_argument("--target-fps", type=float, default=12.0, help="Target capture fps (default: 12.0)")
    p.add_argument("--jpeg-quality", type=int, default=78, help="JPEG quality (40-95, default: 78)")
    p.add_argument(
        "--capture-mode",
        default="auto",
        choices=("auto", "binding", "screencast", "screenshot"),
        help="Capture transport mode (default: auto -> binding with screencast/screenshot fallback)",
    )
    p.add_argument("--watch-stdin", action="store_true", help="Exit immediately when stdin closes")
    p.add_argument("--synthetic-jpeg", default=None, help="Feed a local JPEG for headless decode benchmark")
    p.add_argument("--self-test", action="store_true", help="Run offline unit tests without Chrome")
    return p


if __name__ == "__main__":
    parsed = build_arg_parser().parse_args()
    if parsed.self_test:
        sys.exit(run_self_test())
    sys.exit(run_helper(parsed))
