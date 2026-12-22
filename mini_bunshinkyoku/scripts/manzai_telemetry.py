"""トークン累計 + SwitchBot 消費電力テレメトリ（標準ライブラリのみ・Python 3.9+）。

1. トークン累計:
   `record_tokens(work, key, count)` で Mac (`maru3`) / PC (`robo`) の出力トークン数を
   `<work>/token_totals.json` にアトミック保存（再起動しても累計を引き継ぐ）。

2. SwitchBot Mini Plug 消費電力 (API v1.1, HMAC-SHA256):
   `<work>/switchbot.env`（または `SWITCHBOT_ENV` / `~/.config/switchbot.env`）から
   Token / Secret とプラグIDを読み、定期的に3台ぶんの消費電力 (W) を
   `<work>/power_watts.json` にアトミック保存する。
   - Mac プラグ + PC プラグ + 延長タップ根本 (Total) プラグの3本構成なら
     `m1_w = max(0.0, total_w - mac_w - pc_w)` を自動算出。
   - 秘密情報（Token / Secret / 署名ヘッダ）は一切ログ・標準出力に出さない。

CLI:
  python3 scripts/manzai_telemetry.py --list-devices [--env /path/to/switchbot.env]
  python3 scripts/manzai_telemetry.py --once --work /path/to/work [--env /path/to/switchbot.env]
  python3 scripts/manzai_telemetry.py --loop --work /path/to/work [--env /path/to/switchbot.env]
"""
from __future__ import annotations

import argparse
import base64
import hashlib
import hmac
import json
import os
import sys
import threading
import time
import urllib.error
import urllib.request
import uuid
from pathlib import Path
from typing import Any

SWITCHBOT_API_BASE = "https://api.switch-bot.com/v1.1"
DEFAULT_POLL_SEC = 50.0  # 3 plugs * (86400 / 50) = 5,184 req/day (< 10,000 free quota)
MIN_POLL_SEC = 20.0
HTTP_TIMEOUT_SEC = 8.0
POWER_CARRY_SEC = 240.0

_TOK_LOCK = threading.Lock()
_KEY_TO_FIELD = {
    "maru3": "mac",
    "mac": "mac",
    "robo": "pc",
    "pc": "pc",
}


def _atomic_write_json(path: Path, data: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.parent / f".{path.name}.{os.getpid()}.{threading.get_ident()}.tmp"
    payload = json.dumps(data, ensure_ascii=False, separators=(",", ":"))
    tmp.write_text(payload, encoding="utf-8")
    os.replace(tmp, path)


# ---------------------------------------------------------------------------
# 1. Cumulative output token counter
# ---------------------------------------------------------------------------

def load_token_totals(work: Path) -> dict[str, int]:
    """`<work>/token_totals.json` から現在の累計を読み込む（破損・未作成時は 0）。"""
    p = Path(work) / "token_totals.json"
    try:
        obj = json.loads(p.read_text(encoding="utf-8"))
        if isinstance(obj, dict):
            return {
                "mac": max(0, int(obj.get("mac") or 0)),
                "pc": max(0, int(obj.get("pc") or 0)),
            }
    except (OSError, ValueError, TypeError):
        pass
    return {"mac": 0, "pc": 0}


def record_tokens(work: Path | str | None, key: str, tokens: int | None) -> dict[str, int] | None:
    """`key` (`maru3`/`mac` or `robo`/`pc`) の出力トークン数を加算して保存する。"""
    if work is None or not tokens:
        return None
    try:
        n = int(tokens)
    except (TypeError, ValueError):
        return None
    if n <= 0:
        return None
    field = _KEY_TO_FIELD.get((key or "").strip().lower())
    if not field:
        return None
    work_path = Path(work)
    with _TOK_LOCK:
        cur = load_token_totals(work_path)
        cur[field] += n
        out = {
            "mac": cur["mac"],
            "pc": cur["pc"],
            "updated_at_ms": int(time.time() * 1000),
        }
        try:
            _atomic_write_json(work_path / "token_totals.json", out)
        except OSError:
            pass
        return cur


# ---------------------------------------------------------------------------
# 2. SwitchBot API v1.1 client & wattage computation
# ---------------------------------------------------------------------------

def parse_env_file(path: Path) -> dict[str, str]:
    """`KEY=VALUE` 形式（クォート・`export `・`#`コメント対応）の env ファイルをパースする。"""
    out: dict[str, str] = {}
    try:
        text = path.read_text(encoding="utf-8")
    except OSError:
        return out
    for raw in text.splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        if line.startswith("export "):
            line = line[7:].strip()
        if "=" not in line:
            continue
        k, v = line.split("=", 1)
        k = k.strip()
        v = v.strip()
        if len(v) >= 2 and v[0] == v[-1] and v[0] in ("'", '"'):
            v = v[1:-1]
        if k:
            out[k] = v
    return out


def find_env_file(work: Path | None = None, explicit: Path | str | None = None) -> Path | None:
    """switchbot.env の探索順: 明示引数 → SWITCHBOT_ENV → <work>/switchbot.env → ~/.config/switchbot.env。"""
    candidates: list[Path] = []
    if explicit:
        candidates.append(Path(explicit).expanduser())
    env_override = os.environ.get("SWITCHBOT_ENV", "").strip()
    if env_override:
        candidates.append(Path(env_override).expanduser())
    if work is not None:
        candidates.append(Path(work) / "switchbot.env")
    candidates.append(Path.home() / ".config" / "switchbot.env")
    for p in candidates:
        if p.is_file():
            return p
    return None


def load_switchbot_config(work: Path | None = None, explicit: Path | str | None = None) -> dict[str, Any] | None:
    """SwitchBot 設定を読み込む。Token/Secret が揃っていなければ None。"""
    env_path = find_env_file(work=work, explicit=explicit)
    file_vals = parse_env_file(env_path) if env_path else {}

    def pick(*names: str) -> str:
        for name in names:
            v = file_vals.get(name) or os.environ.get(name) or ""
            if v.strip():
                return v.strip()
        return ""

    token = pick("SWITCHBOT_TOKEN", "TOKEN")
    secret = pick("SWITCHBOT_SECRET", "SECRET")
    if not token or not secret:
        return None

    poll_raw = pick("SWITCHBOT_POLL_SEC")
    try:
        poll_sec = max(MIN_POLL_SEC, float(poll_raw)) if poll_raw else DEFAULT_POLL_SEC
    except ValueError:
        poll_sec = DEFAULT_POLL_SEC

    return {
        "env_path": str(env_path) if env_path else "",
        "token": token,
        "secret": secret,
        "mac_id": pick("SWITCHBOT_MAC_ID", "MAC_PLUG_ID"),
        "pc_id": pick("SWITCHBOT_PC_ID", "PC_PLUG_ID"),
        "total_id": pick("SWITCHBOT_TOTAL_ID", "TOTAL_PLUG_ID"),
        "m1_id": pick("SWITCHBOT_M1_ID", "M1_PLUG_ID"),
        "poll_sec": poll_sec,
    }


def make_auth_headers(token: str, secret: str, *, t_ms: int | None = None, nonce: str | None = None) -> dict[str, str]:
    """SwitchBot API v1.1 の HMAC-SHA256 認証ヘッダを生成する。"""
    t = str(int(time.time() * 1000) if t_ms is None else int(t_ms))
    n = str(uuid.uuid4()) if nonce is None else str(nonce)
    string_to_sign = f"{token}{t}{n}".encode("utf-8")
    sig = hmac.new(secret.encode("utf-8"), msg=string_to_sign, digestmod=hashlib.sha256).digest()
    sign = base64.b64encode(sig).decode("ascii")
    return {
        "Authorization": token,
        "sign": sign,
        "nonce": n,
        "t": t,
        "Content-Type": "application/json; charset=utf8",
    }


def _api_get(path: str, token: str, secret: str, timeout: float = HTTP_TIMEOUT_SEC) -> dict[str, Any]:
    req = urllib.request.Request(
        f"{SWITCHBOT_API_BASE}{path}",
        headers=make_auth_headers(token, secret),
        method="GET",
    )
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        raw = resp.read().decode("utf-8")
    obj = json.loads(raw)
    if not isinstance(obj, dict) or obj.get("statusCode") != 100:
        msg = obj.get("message") if isinstance(obj, dict) else "bad response"
        raise RuntimeError(f"switchbot api error: {msg}")
    return obj


def list_plugs(token: str, secret: str, timeout: float = HTTP_TIMEOUT_SEC) -> list[dict[str, str]]:
    """SwitchBot アカウント内のプラグ系デバイス一覧を返す。"""
    obj = _api_get("/devices", token, secret, timeout=timeout)
    devices = (obj.get("body") or {}).get("deviceList") or []
    plugs: list[dict[str, str]] = []
    for d in devices:
        if not isinstance(d, dict):
            continue
        dtype = str(d.get("deviceType") or "")
        if "plug" in dtype.lower():
            plugs.append({
                "deviceId": str(d.get("deviceId") or ""),
                "deviceName": str(d.get("deviceName") or ""),
                "deviceType": dtype,
            })
    return plugs


def get_plug_watts(device_id: str, token: str, secret: str, timeout: float = HTTP_TIMEOUT_SEC) -> float | None:
    """単一プラグの現在消費電力 (W) を返す。"""
    obj = _api_get(f"/devices/{device_id}/status", token, secret, timeout=timeout)
    body = obj.get("body") or {}
    val = body.get("weight")
    if val is None:
        return None
    try:
        w = float(val)
    except (TypeError, ValueError):
        return None
    return max(0.0, round(w, 1))


def compute_watts(
    *,
    mac_w: float | None = None,
    pc_w: float | None = None,
    total_w: float | None = None,
    m1_direct_w: float | None = None,
    now_ts: float | None = None,
) -> dict[str, Any]:
    """実測値から `power_watts.json` 用のペイロードを組み立てる。

    M1 の電力は:
      1. `m1_direct_w`（直挿しプラグ）があればそれを使う
      2. なければ `total_w`（延長タップ根本）と `mac_w`・`pc_w` の引き算で
         `max(0.0, round(total_w - mac_w - pc_w, 1))` を算出する。
    """
    ts = time.time() if now_ts is None else float(now_ts)
    out: dict[str, Any] = {
        "ts": round(ts, 3),
        "updated_at_ms": int(ts * 1000),
    }
    if mac_w is not None:
        out["mac_w"] = max(0.0, round(float(mac_w), 1))
    if pc_w is not None:
        out["pc_w"] = max(0.0, round(float(pc_w), 1))
    if total_w is not None:
        out["total_w"] = max(0.0, round(float(total_w), 1))

    if m1_direct_w is not None:
        out["m1_w"] = max(0.0, round(float(m1_direct_w), 1))
    elif total_w is not None and mac_w is not None and pc_w is not None:
        out["m1_w"] = max(0.0, round(float(total_w) - float(mac_w) - float(pc_w), 1))
    return out


def poll_once(cfg: dict[str, Any], work: Path | None = None, *, fetcher=get_plug_watts) -> dict[str, Any] | None:
    """設定済みプラグを1回ずつ計測し、`<work>/power_watts.json` に保存する。"""
    token, secret = cfg["token"], cfg["secret"]
    ids = {
        "mac": cfg.get("mac_id") or "",
        "pc": cfg.get("pc_id") or "",
        "total": cfg.get("total_id") or "",
        "m1": cfg.get("m1_id") or "",
    }
    if not any(ids.values()):
        return None

    readings: dict[str, float | None] = {"mac": None, "pc": None, "total": None, "m1": None}
    for key, dev_id in ids.items():
        if not dev_id:
            continue
        try:
            readings[key] = fetcher(dev_id, token, secret)
        except Exception:
            readings[key] = None

    if all(v is None for v in readings.values()):
        return None

    # 1台ぶんのAPI取りこぼしで画面の数値が一瞬消えるのを防ぐ:
    # 失敗したプラグは直前の実測値（POWER_CARRY_SEC 以内）を引き継ぐ。
    if work is not None:
        try:
            prev = json.loads((Path(work) / "power_watts.json").read_text())
            if time.time() - float(prev.get("ts", 0)) <= POWER_CARRY_SEC:
                for key in ("mac", "pc", "total", "m1"):
                    if ids[key] and readings[key] is None and prev.get(f"{key}_w") is not None:
                        readings[key] = float(prev[f"{key}_w"])
        except (OSError, ValueError, TypeError):
            pass

    payload = compute_watts(
        mac_w=readings["mac"],
        pc_w=readings["pc"],
        total_w=readings["total"],
        m1_direct_w=readings["m1"],
    )
    if work is not None:
        try:
            _atomic_write_json(Path(work) / "power_watts.json", payload)
        except OSError:
            pass
    return payload


def start_power_poller(
    work: Path | str,
    stop_event: threading.Event | None = None,
    *,
    env_path: Path | str | None = None,
) -> threading.Thread:
    """バックグラウンドで SwitchBot 消費電力を定期取得するデーモンスレッドを起動する。

    `switchbot.env` がまだ存在しない間は 60 秒ごとに再確認して静かに待機するため、
    配信中に `<work>/switchbot.env` を置くだけで自動的に計測が始まる。
    """
    work_path = Path(work)
    ev = stop_event or threading.Event()

    def _run() -> None:
        while not ev.is_set():
            cfg = load_switchbot_config(work=work_path, explicit=env_path)
            if not cfg or not any((cfg.get("mac_id"), cfg.get("pc_id"), cfg.get("total_id"), cfg.get("m1_id"))):
                ev.wait(60.0)
                continue
            try:
                poll_once(cfg, work=work_path)
            except Exception:
                pass
            ev.wait(float(cfg.get("poll_sec") or DEFAULT_POLL_SEC))

    t = threading.Thread(target=_run, name="switchbot-power-poller", daemon=True)
    t.start()
    return t


def _cli(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(description="SwitchBot Mini Plug power poller & device lister")
    p.add_argument("--work", default=".", help="mini_bunshinkyoku work directory")
    p.add_argument("--env", default=None, help="path to switchbot.env")
    p.add_argument("--list-devices", action="store_true", help="list SwitchBot plug devices and exit")
    p.add_argument("--once", action="store_true", help="poll once, write power_watts.json, and print")
    p.add_argument("--loop", action="store_true", help="poll continuously")
    args = p.parse_args(argv)

    work = Path(args.work)
    cfg = load_switchbot_config(work=work, explicit=args.env)
    if not cfg:
        print("switchbot.env not found or missing SWITCHBOT_TOKEN / SWITCHBOT_SECRET.", file=sys.stderr)
        return 1

    if args.list_devices:
        plugs = list_plugs(cfg["token"], cfg["secret"])
        if not plugs:
            print("No SwitchBot plug devices found.")
            return 0
        print("Found SwitchBot plugs:")
        for d in plugs:
            print(f"  {d['deviceId']}  {d['deviceType']:<22}  {d['deviceName']}")
        print("\nAdd these lines to your switchbot.env:")
        print("  SWITCHBOT_MAC_ID=<Mac plug deviceId>")
        print("  SWITCHBOT_PC_ID=<PC plug deviceId>")
        print("  SWITCHBOT_TOTAL_ID=<Power-strip root plug deviceId>")
        return 0

    if args.once:
        res = poll_once(cfg, work=work)
        if not res:
            print("No plug IDs configured or all reads failed.", file=sys.stderr)
            return 1
        print(json.dumps(res, ensure_ascii=False))
        return 0

    if args.loop:
        poll_sec = float(cfg.get("poll_sec") or DEFAULT_POLL_SEC)
        try:
            while True:
                res = poll_once(cfg, work=work)
                if res:
                    print(json.dumps(res, ensure_ascii=False), flush=True)
                time.sleep(poll_sec)
        except KeyboardInterrupt:
            return 0

    p.print_help()
    return 0


if __name__ == "__main__":
    raise SystemExit(_cli())
