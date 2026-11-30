#!/usr/bin/env python3
"""Thin zero-dependency bridge: honmaru/tmp/yt_inbox.json -> Nice_boat_period POST /comment.

Reads YouTube Live comments already collected by `yt_chat_mac.py` (zero extra YouTube API quota,
read-only against honmaru) and forwards each new comment to `Nice_boat_period`'s built-in
`POST /comment` intake so every comment passes through Preferences / BEEP / NICE_BOAT gating.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path
from typing import Iterable


def item_fingerprint(item: dict) -> str:
    ts = str(item.get("ts", ""))
    who = str(item.get("who", ""))
    text = str(item.get("text", "")).strip()
    raw = f"{ts}\x1f{who}\x1f{text}".encode("utf-8", errors="replace")
    return hashlib.sha256(raw).hexdigest()[:24]


def load_inbox_items(path: Path) -> list[dict]:
    if not path.exists():
        return []
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return []
    if isinstance(data, list):
        return [x for x in data if isinstance(x, dict)]
    if isinstance(data, dict) and isinstance(data.get("items"), list):
        return [x for x in data["items"] if isinstance(x, dict)]
    return []


def format_speaker(item: dict, default_speaker: str, include_id: bool) -> str:
    who = str(item.get("who", "")).strip()
    if include_id and who:
        return f"{default_speaker}#{who[:4]}"
    return default_speaker


def post_comment(target_url: str, speaker: str, text: str, timeout: float = 3.0) -> tuple[bool, str]:
    payload = json.dumps({"speaker": speaker, "text": text}, ensure_ascii=False).encode("utf-8")
    req = urllib.request.Request(
        target_url,
        data=payload,
        headers={"Content-Type": "application/json; charset=utf-8"},
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            body = resp.read().decode("utf-8", errors="replace")
            return (200 <= resp.status < 300), f"{resp.status} {body}"
    except urllib.error.HTTPError as e:
        return False, f"http_{e.code}"
    except Exception as e:
        return False, f"{type(e).__name__}: {e}"


def poll_once(
    inbox_path: Path,
    target_url: str,
    seen: list[str],
    seen_set: set[str],
    *,
    default_speaker: str = "視聴者",
    include_id: bool = False,
    dry_run: bool = False,
    max_seen: int = 512,
) -> int:
    sent = 0
    for item in load_inbox_items(inbox_path):
        text = str(item.get("text", "")).strip()
        if not text:
            continue
        fp = item_fingerprint(item)
        if fp in seen_set:
            continue
        speaker = format_speaker(item, default_speaker, include_id)
        if dry_run:
            print(json.dumps({"dry_run": True, "speaker": speaker, "text": text}, ensure_ascii=False), flush=True)
            ok, detail = True, "dry_run"
        else:
            ok, detail = post_comment(target_url, speaker, text)
            print(
                json.dumps(
                    {"forwarded": ok, "speaker": speaker, "text": text, "detail": detail},
                    ensure_ascii=False,
                ),
                flush=True,
            )
        if ok:
            seen.append(fp)
            seen_set.add(fp)
            while len(seen) > max_seen:
                old = seen.pop(0)
                seen_set.discard(old)
            sent += 1
    return sent


def run_self_test() -> int:
    import http.server
    import tempfile
    import threading

    received: list[dict] = []

    class Handler(http.server.BaseHTTPRequestHandler):
        def do_POST(self):
            length = int(self.headers.get("Content-Length", "0"))
            body = self.rfile.read(length).decode("utf-8")
            received.append(json.loads(body))
            resp = b'{"accepted":true,"queued":1}'
            self.send_response(202)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(resp)))
            self.end_headers()
            self.wfile.write(resp)

        def log_message(self, format, *args):
            return

    server = http.server.HTTPServer(("127.0.0.1", 0), Handler)
    port = server.server_address[1]
    th = threading.Thread(target=server.serve_forever, daemon=True)
    th.start()

    try:
        with tempfile.TemporaryDirectory() as td:
            inbox = Path(td) / "yt_inbox.json"
            inbox.write_text(
                json.dumps(
                    [
                        {"ts": 1732900001, "who": "abcd1234", "text": "今夜もぬるいね！"},
                        {"ts": 1732900002, "who": "ef567890", "text": "ロボがんばれ"},
                    ],
                    ensure_ascii=False,
                ),
                encoding="utf-8",
            )
            url = f"http://127.0.0.1:{port}/comment"
            seen: list[str] = []
            seen_set: set[str] = set()

            n1 = poll_once(inbox, url, seen, seen_set)
            assert n1 == 2, f"expected 2, got {n1}"
            n2 = poll_once(inbox, url, seen, seen_set)
            assert n2 == 0, f"expected 0 on duplicate poll, got {n2}"

            inbox.write_text(
                json.dumps(
                    [
                        {"ts": 1732900002, "who": "ef567890", "text": "ロボがんばれ"},
                        {"ts": 1732900003, "who": "9999aaaa", "text": "暖房あったかい"},
                    ],
                    ensure_ascii=False,
                ),
                encoding="utf-8",
            )
            n3 = poll_once(inbox, url, seen, seen_set)
            assert n3 == 1, f"expected 1 new comment, got {n3}"
            assert [r["text"] for r in received] == [
                "今夜もぬるいね！",
                "ロボがんばれ",
                "暖房あったかい",
            ]
            print("yt_inbox_bridge self-test: PASS (3 forwarded, 0 duplicates)", flush=True)
            return 0
    finally:
        server.shutdown()
        server.server_close()


def main(argv: Iterable[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="Forward honmaru/tmp/yt_inbox.json comments to Nice_boat_period /comment")
    ap.add_argument(
        "--inbox",
        default=os.path.expanduser("~/nukumi_mac_sozai/honmaru/tmp/yt_inbox.json"),
        help="Path to honmaru/tmp/yt_inbox.json",
    )
    ap.add_argument("--target", default="http://127.0.0.1:18765/comment", help="Nice_boat_period POST /comment URL")
    ap.add_argument("--poll-sec", type=float, default=2.0, help="Polling interval in seconds")
    ap.add_argument("--speaker", default="視聴者", help="Speaker label sent to Nice_boat_period")
    ap.add_argument("--include-id", action="store_true", help="Append 4-char hashed viewer ID suffix to speaker label")
    ap.add_argument("--replay-existing", action="store_true", help="Forward items already present in inbox on startup")
    ap.add_argument("--once", action="store_true", help="Poll once and exit")
    ap.add_argument("--dry-run", action="store_true", help="Print comments without POSTing")
    ap.add_argument("--self-test", action="store_true", help="Run built-in mock HTTP self-test and exit")
    args = ap.parse_args(list(argv) if argv is not None else None)

    if args.self_test:
        return run_self_test()

    inbox_path = Path(args.inbox)
    seen: list[str] = []
    seen_set: set[str] = set()

    if not args.replay_existing and not args.once:
        for item in load_inbox_items(inbox_path):
            fp = item_fingerprint(item)
            if fp not in seen_set:
                seen.append(fp)
                seen_set.add(fp)
        print(
            json.dumps({"bridge_started": True, "inbox": str(inbox_path), "skipped_existing": len(seen)}, ensure_ascii=False),
            flush=True,
        )

    while True:
        poll_once(
            inbox_path,
            args.target,
            seen,
            seen_set,
            default_speaker=args.speaker,
            include_id=args.include_id,
            dry_run=args.dry_run,
        )
        if args.once:
            return 0
        time.sleep(max(0.5, args.poll_sec))


if __name__ == "__main__":
    raise SystemExit(main())
