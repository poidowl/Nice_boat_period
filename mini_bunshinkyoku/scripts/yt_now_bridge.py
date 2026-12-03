#!/usr/bin/env python3
"""Zero-dependency bridge: honmaru/tmp/yt_inbox.json -> mini_bunshinkyoku work/now.txt.

Queues new YouTube Live comments in memory and feeds them one-by-one into `work/now.txt`
only when `now.txt` has been consumed (empty), preventing comment overwrites during bursts
and using atomic rename so `mini_bunshinkyoku` never reads a partial write.
"""

from __future__ import annotations

import argparse
import collections
import hashlib
import json
import os
import time
from pathlib import Path


def fingerprint(item: dict) -> str:
    ts = str(item.get("ts", ""))
    who = str(item.get("who", ""))
    text = str(item.get("text", "")).strip()
    raw = f"{ts}\x1f{who}\x1f{text}".encode("utf-8", errors="replace")
    return hashlib.sha256(raw).hexdigest()[:24]


def load_items(inbox_path: Path) -> list[dict]:
    if not inbox_path.exists():
        return []
    try:
        data = json.loads(inbox_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return []
    if isinstance(data, list):
        return [x for x in data if isinstance(x, dict)]
    if isinstance(data, dict) and isinstance(data.get("items"), list):
        return [x for x in data["items"] if isinstance(x, dict)]
    return []


def is_now_slot_free(now_path: Path) -> bool:
    if not now_path.exists():
        return True
    try:
        return len(now_path.read_text(encoding="utf-8").strip()) == 0
    except OSError:
        return False


def write_now_atomic(now_path: Path, text: str) -> None:
    now_path.parent.mkdir(parents=True, exist_ok=True)
    tmp = now_path.with_name(".now.txt.tmp")
    tmp.write_text(text.replace("\r", " ").replace("\n", " ").strip() + "\n", encoding="utf-8")
    os.replace(tmp, now_path)


def run_self_test() -> int:
    import tempfile

    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        inbox = root / "yt_inbox.json"
        now_txt = root / "work" / "now.txt"
        inbox.write_text(
            json.dumps(
                [
                    {"ts": 1, "who": "a1", "text": "初見です！"},
                    {"ts": 2, "who": "b2", "text": "OBSなしすごい！"},
                ],
                ensure_ascii=False,
            ),
            encoding="utf-8",
        )
        seen: list[str] = []
        seen_set: set[str] = set()
        pending: collections.deque[str] = collections.deque()

        for it in load_items(inbox):
            fp = fingerprint(it)
            seen.append(fp)
            seen_set.add(fp)
            pending.append(it["text"])

        assert is_now_slot_free(now_txt)
        write_now_atomic(now_txt, pending.popleft())
        assert now_txt.read_text(encoding="utf-8").strip() == "初見です！"
        assert not is_now_slot_free(now_txt)

        # Simulate mini_bunshinkyoku consuming now.txt
        now_txt.write_text("", encoding="utf-8")
        assert is_now_slot_free(now_txt)
        write_now_atomic(now_txt, pending.popleft())
        assert now_txt.read_text(encoding="utf-8").strip() == "OBSなしすごい！"
        print("yt_now_bridge self-test: PASS", flush=True)
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description="Bridge honmaru/tmp/yt_inbox.json -> mini_bunshinkyoku work/now.txt")
    ap.add_argument(
        "--inbox",
        default=os.path.expanduser("~/nukumi_mac_sozai/honmaru/tmp/yt_inbox.json"),
    )
    ap.add_argument("--now-file", required=False, default="./work/now.txt")
    ap.add_argument("--poll-sec", type=float, default=1.5)
    ap.add_argument("--replay-existing", action="store_true")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()

    if args.self_test:
        return run_self_test()

    inbox_path = Path(args.inbox)
    now_path = Path(args.now_file)
    seen: list[str] = []
    seen_set: set[str] = set()
    pending: collections.deque[str] = collections.deque(maxlen=64)

    if not args.replay_existing:
        for item in load_items(inbox_path):
            fp = fingerprint(item)
            if fp not in seen_set:
                seen.append(fp)
                seen_set.add(fp)
        print(
            json.dumps(
                {"bridge_started": True, "inbox": str(inbox_path), "now_file": str(now_path), "skipped_existing": len(seen)},
                ensure_ascii=False,
            ),
            flush=True,
        )

    while True:
        for item in load_items(inbox_path):
            text = str(item.get("text", "")).strip()
            if not text:
                continue
            fp = fingerprint(item)
            if fp in seen_set:
                continue
            seen.append(fp)
            seen_set.add(fp)
            while len(seen) > 512:
                old = seen.pop(0)
                seen_set.discard(old)
            pending.append(text)

        if pending and is_now_slot_free(now_path):
            next_text = pending.popleft()
            write_now_atomic(now_path, next_text)
            print(json.dumps({"queued_now_txt": True, "text": next_text}, ensure_ascii=False), flush=True)

        time.sleep(max(0.5, args.poll_sec))


if __name__ == "__main__":
    raise SystemExit(main())
