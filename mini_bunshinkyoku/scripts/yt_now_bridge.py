#!/usr/bin/env python3
"""Zero-dependency bridge: honmaru/tmp/yt_inbox.json -> mini_bunshinkyoku work/now.txt
(or, while the manzai is running, work/manzai_inject/).

Queues new YouTube Live comments in memory and feeds them one-by-one into `work/now.txt`
only when `now.txt` has been consumed (empty), preventing comment overwrites during bursts
and using atomic rename so `mini_bunshinkyoku` never reads a partial write.

Manzai routing: when `scripts/manzai_loop.py --inject` is running it refreshes
`<work>/manzai_inject_alive` (every few seconds). While that file is fresh (default <= 120 s old) and
`<work>/manzai.off` does not exist, a comment goes to `<work>/manzai_inject/<ts_ms>_<hash>.json`
({"text", "from": "視聴者さん", "to"}) instead of now.txt, so the same comment is not answered twice
(the Rust comment-reply worker would otherwise answer it on top of the manzai). When the manzai is not
running the old now.txt path is used unchanged. The hashed viewer id is only used for de-duplication and
the file name; it is never written into the JSON and never reaches the air.
"""

from __future__ import annotations

import argparse
import collections
import hashlib
import json
import os
import re
import time
import unicodedata
from pathlib import Path


MANZAI_ALIVE = "manzai_inject_alive"
MANZAI_OFF = "manzai.off"
INJECT_DIR = "manzai_inject"
INJECT_BACKLOG_MAX = 8      # manzai_inject/ にこれだけ溜まっていたら、bridge 側で待つ（ラウンドの頭に最大2件しか拾わない）
VIEWER_LABEL = "視聴者さん"
MAX_COMMENT_CHARS = 200     # bridge で切る上限（本当の検問は漫才側 manzai_comments.screen）


def manzai_active(work_dir: Path, max_age_sec: float = 120.0, now: float | None = None) -> bool:
    """manzai_loop が回っているか。合図ファイルが新しく、止めスイッチ manzai.off が無いとき True。"""
    if (work_dir / MANZAI_OFF).exists():
        return False
    try:
        mtime = (work_dir / MANZAI_ALIVE).stat().st_mtime
    except OSError:
        return False
    return -5.0 <= (time.time() if now is None else now) - mtime <= max_age_sec


_ROBO_RE = re.compile(r"(?<![A-Za-z])pc(?![A-Za-z])|ロボ|アンカ|ぴーしー|ピーシー", re.I)
_MARU_RE = re.compile(r"(?<![A-Za-z])mac(?![A-Za-z])|まっく|マック|丸三つ|丸3|ぬくみ|ヌクミ", re.I)


def infer_to(text: str) -> str:
    """宛先: PC/ロボ/アンカ → robo、Mac/まっく/丸三つ/ぬくみ → maru3、両方または無し → both。"""
    t = unicodedata.normalize("NFKC", text or "")
    robo, maru = bool(_ROBO_RE.search(t)), bool(_MARU_RE.search(t))
    if robo and not maru:
        return "robo"
    if maru and not robo:
        return "maru3"
    return "both"


def inject_backlog(work_dir: Path) -> int:
    try:
        return sum(1 for _ in (work_dir / INJECT_DIR).glob("*.json"))
    except OSError:
        return 0


def write_inject_atomic(work_dir: Path, text: str, fp: str, ts_ms: int | None = None) -> Path:
    """<work>/manzai_inject/<ts_ms:013d>_<fp>.json を .tmp → rename で置く。`from` は中立の「視聴者さん」固定。"""
    d = work_dir / INJECT_DIR
    d.mkdir(parents=True, exist_ok=True)
    text = text.replace("\r", " ").replace("\n", " ").strip()[:MAX_COMMENT_CHARS]
    ts = int(time.time() * 1000) if ts_ms is None else ts_ms
    final = d / f"{ts:013d}_{fp}.json"
    tmp = d / f".{final.name}.tmp"  # *.json に一致しない名前（拾う側が書きかけを読まない）
    tmp.write_text(json.dumps({"text": text, "from": VIEWER_LABEL, "to": infer_to(text)}, ensure_ascii=False),
                   encoding="utf-8")
    os.replace(tmp, final)
    return final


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


def dispatch_one(pending: "collections.deque[tuple[str, str]]", now_path: Path, work_dir: Path,
                 manzai_fresh_sec: float = 120.0, route_manzai: bool = True) -> str | None:
    """pending（(text, fp)）の先頭を1件送る。→ "manzai"（manzai_inject/ へ）/ "now"（now.txt へ）/ None（送れず）。
    漫才が回っている間は now.txt に書かない（Rust の返事と二重に答えないため）。"""
    if not pending:
        return None
    if route_manzai and manzai_active(work_dir, manzai_fresh_sec):
        if inject_backlog(work_dir) >= INJECT_BACKLOG_MAX:
            return None
        text, fp = pending.popleft()
        write_inject_atomic(work_dir, text, fp)
        return "manzai"
    if is_now_slot_free(now_path):
        text, _fp = pending.popleft()
        write_now_atomic(now_path, text)
        return "now"
    return None


def run_self_test() -> int:
    import tempfile

    with tempfile.TemporaryDirectory() as td:
        root = Path(td)
        inbox = root / "yt_inbox.json"
        work = root / "work"
        now_txt = work / "now.txt"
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
        pending: collections.deque[tuple[str, str]] = collections.deque()

        for it in load_items(inbox):
            fp = fingerprint(it)
            seen.append(fp)
            seen_set.add(fp)
            pending.append((it["text"], fp))

        # manzai が動いていない（合図ファイル無し）→ 従来どおり now.txt
        assert is_now_slot_free(now_txt)
        assert not manzai_active(work)
        assert dispatch_one(pending, now_txt, work) == "now"
        assert now_txt.read_text(encoding="utf-8").strip() == "初見です！"
        assert not is_now_slot_free(now_txt)
        assert dispatch_one(pending, now_txt, work) is None  # スロットが空くまで待つ

        # Simulate mini_bunshinkyoku consuming now.txt
        now_txt.write_text("", encoding="utf-8")
        assert is_now_slot_free(now_txt)
        assert dispatch_one(pending, now_txt, work) == "now"
        assert now_txt.read_text(encoding="utf-8").strip() == "OBSなしすごい！"
        now_txt.write_text("", encoding="utf-8")

        # manzai が動いている（合図が新しい）→ manzai_inject/ へ。now.txt は触らない
        (work / MANZAI_ALIVE).write_text("{}", encoding="utf-8")
        assert manzai_active(work)
        pending.append(("PCがんばれ", "abc123"))
        assert dispatch_one(pending, now_txt, work) == "manzai"
        assert is_now_slot_free(now_txt)
        files = sorted((work / INJECT_DIR).glob("*.json"))
        assert len(files) == 1 and files[0].name.endswith("_abc123.json"), files
        obj = json.loads(files[0].read_text(encoding="utf-8"))
        assert obj == {"text": "PCがんばれ", "from": VIEWER_LABEL, "to": "robo"}, obj
        assert "abc123" not in files[0].read_text(encoding="utf-8")
        # 合図が古い / manzai.off → now.txt に戻る
        old = time.time() - 600
        os.utime(work / MANZAI_ALIVE, (old, old))
        assert not manzai_active(work)
        (work / MANZAI_ALIVE).write_text("{}", encoding="utf-8")
        (work / MANZAI_OFF).write_text("", encoding="utf-8")
        assert not manzai_active(work)
        (work / MANZAI_OFF).unlink()
        assert infer_to("Macさんおもろい") == "maru3" and infer_to("PCもMacも") == "both" and infer_to("ええな") == "both"
        print("yt_now_bridge self-test: PASS", flush=True)
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description="Bridge honmaru/tmp/yt_inbox.json -> mini_bunshinkyoku work/now.txt")
    ap.add_argument(
        "--inbox",
        default=os.path.expanduser("~/nukumi_mac_sozai/honmaru/tmp/yt_inbox.json"),
    )
    ap.add_argument("--now-file", required=False, default="./work/now.txt")
    ap.add_argument("--work-dir", default="", help="manzai の --work（既定は --now-file の親ディレクトリ）")
    ap.add_argument("--manzai-fresh-sec", type=float, default=120.0,
                    help="manzai_inject_alive がこの秒数以内に更新されていれば「漫才が回っている」とみなす")
    ap.add_argument("--no-manzai-route", action="store_true", help="漫才へ回さず、常に now.txt（従来どおり）")
    ap.add_argument("--poll-sec", type=float, default=1.5)
    ap.add_argument("--replay-existing", action="store_true")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()

    if args.self_test:
        return run_self_test()

    inbox_path = Path(args.inbox)
    now_path = Path(args.now_file)
    work_dir = Path(args.work_dir) if args.work_dir else now_path.resolve().parent
    seen: list[str] = []
    seen_set: set[str] = set()
    pending: collections.deque[tuple[str, str]] = collections.deque(maxlen=64)

    if not args.replay_existing:
        for item in load_items(inbox_path):
            fp = fingerprint(item)
            if fp not in seen_set:
                seen.append(fp)
                seen_set.add(fp)
        print(
            json.dumps(
                {"bridge_started": True, "inbox": str(inbox_path), "now_file": str(now_path), "work_dir": str(work_dir), "skipped_existing": len(seen)},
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
            pending.append((text, fp))

        while pending:
            head = pending[0][0]
            where = dispatch_one(pending, now_path, work_dir, args.manzai_fresh_sec, not args.no_manzai_route)
            if where == "now":
                print(json.dumps({"queued_now_txt": True, "text": head}, ensure_ascii=False), flush=True)
                break
            if where == "manzai":
                print(json.dumps({"queued_manzai_inject": True, "text": head}, ensure_ascii=False), flush=True)
                continue
            break

        time.sleep(max(0.5, args.poll_sec))


if __name__ == "__main__":
    raise SystemExit(main())
