#!/usr/bin/env python3
"""Non-blocking broadcast telemetry -> デ量 (Chinese critique) feeder for mini_bunshinkyoku.

Architecture (zero new daemons; driven by existing `auto_sync_minimal.sh` 120s launchd tick):
1. Collects real broadcast telemetry on M1 Mac (`work/air_log.jsonl`, `honmaru/tmp/yt_inbox.json`,
   `honmaru/web/shin.json`, and optional `巫女` `'体の今'!C2` YouTube stats).
2. Submits a single request (`状態 = ごー`, `考える = none`, Simplified Chinese showrunner `SYSTEM`)
   to Google Sheet `巫女` (`Untitled` tab, watched by Windows PC `sheet_relay.py --watch` ->
   `http://127.0.0.1:8080/v1/chat/completions` `qwen3.8-flash-next-q2_0`), or directly via HTTP
   if `MINI_DERYOU_URL` / `--deryou-url` is set.
   - Never appends if any row in `Untitled` is currently `ごー` or `送信中`.
   - Uses pure Python stdlib + `/usr/bin/openssl` RSA-SHA256 JWT signing so any `python3` binary works
     without external `pip` packages, while never logging or exposing credential contents.
3. On a subsequent `--tick`, reads the completed `済` row and writes デ量's Simplified Chinese critique
   atomically to `work/deryou_zh.txt` for **关亡婆** (`mini_bunshinkyoku` `fetch_llm_beat`) to pick up.
"""

from __future__ import annotations

import argparse
import base64
import collections
import datetime
import json
import os
import re
import subprocess
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

DEFAULT_SHEET_ID = "1jyaNROwB9Am6oZn7M7_oAWG4O7ipMdxSunlkhHqr-uQ"
DEFAULT_TAB = "Untitled"
DEFAULT_KARADA_TAB = "体の今"
DEFAULT_MODEL = "qwen3.8-flash-next-q2_0"
DEFAULT_INTERVAL_SEC = 900  # 15 minutes between critiques
PENDING_STALE_SEC = 900     # 15 minutes max wait on a pending sheet row
HTTP_TIMEOUT_SEC = 12
WRITER_TAG = "mini_bunshinkyoku"

JST = datetime.timezone(datetime.timedelta(hours=9))

DERYOU_SYSTEM_ZH = (
    "你是深夜自律直播电台「文心局（ミニマル文心局）」的总导演「デ量」。"
    "台上只有两名搭档：「ぬくみ」（任侠亲分口吻、自称「ワシ」）与「ロボアンカ」（低音机器人搭档）。\n"
    "请阅读下方真实播出数据，用简体中文写出简短犀利的导演批注（4〜6条、300字以内），"
    "指导现场脚本引擎「关亡婆」接下来如何调整双人日文台词：\n"
    "1. 现状诊断：只依据给定实测数据指出节奏、重复套路、角色反差或声源比例的问题；未提供的数据写「未計測」，绝不编造数字。\n"
    "2. 话题与反转：指定1个具体新切入点，并设计第3句的意外反转（强弱互换、量化翻车或冷面拆台）。\n"
    "3. 消音BEEP设计：自然设计1处能触发电视台1kHz消音哔声的局内任侠词（仅限：落とし前、シノギ、カチコミ、スジを通す）。\n"
    "只输出简体中文批注正文，不要直接代写日文台词。\n"
    "【安全边界】绝对禁止自伤、直接暴力、违法药物武器、儿童侵害、色情歧视、隐私联系方式或版权侵权。"
)


def b64url(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")


def col_letter(idx_0: int) -> str:
    n = idx_0 + 1
    chars: list[str] = []
    while n > 0:
        n, rem = divmod(n - 1, 26)
        chars.append(chr(ord("A") + rem))
    return "".join(reversed(chars))


def strip_think(text: str) -> str:
    out: list[str] = []
    rest = text
    while "<think>" in rest:
        before, after = rest.split("<think>", 1)
        out.append(before)
        if "</think>" in after:
            _, rest = after.split("</think>", 1)
        else:
            return "".join(out).strip()
    out.append(rest)
    return "".join(out).strip()


def write_atomic(path: Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(f".{path.name}.tmp.{os.getpid()}")
    tmp.write_text(content, encoding="utf-8")
    os.replace(tmp, path)


def load_json_safe(path: Path) -> dict:
    if not path.is_file():
        return {}
    try:
        obj = json.loads(path.read_text(encoding="utf-8"))
        return obj if isinstance(obj, dict) else {}
    except (OSError, json.JSONDecodeError):
        return {}


def read_tail_jsonl(path: Path, max_bytes: int = 65536) -> list[dict]:
    if not path.is_file():
        return []
    try:
        size = path.stat().st_size
        with path.open("rb") as f:
            skip_first = False
            if size > max_bytes:
                f.seek(size - max_bytes)
                skip_first = True
            raw = f.read().decode("utf-8", errors="replace")
    except OSError:
        return []

    lines = raw.splitlines()
    if skip_first and lines:
        lines = lines[1:]
    items: list[dict] = []
    for line in lines:
        line = line.strip()
        if not line:
            continue
        try:
            obj = json.loads(line)
            if isinstance(obj, dict):
                items.append(obj)
        except json.JSONDecodeError:
            continue
    return items


def load_recent_inbox_comments(inbox_path: Path, limit: int = 5) -> tuple[int, list[str]]:
    if not inbox_path.is_file():
        return 0, []
    try:
        data = json.loads(inbox_path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return 0, []
    rows = (
        data
        if isinstance(data, list)
        else data.get("items", [])
        if isinstance(data, dict)
        else []
    )
    valid = [r for r in rows if isinstance(r, dict) and str(r.get("text", "")).strip()]
    snippets: list[str] = []
    for r in valid[-limit:]:
        txt = re.sub(r"\s+", " ", str(r.get("text", "")).strip())[:60]
        snippets.append(txt)
    return len(valid), snippets


def parse_karada_yt_summary(karada_cell_json: str | None) -> str:
    if not karada_cell_json:
        return "未計測"
    try:
        obj = json.loads(karada_cell_json)
    except json.JSONDecodeError:
        return "未計測"
    if not isinstance(obj, dict):
        return "未計測"
    yt = obj.get("yt")
    if not isinstance(yt, dict):
        return "未計測"
    t_str = str(yt.get("t", "")).strip() or "時刻不明"
    lv = yt.get("live_viewers", "未計測")
    subs = yt.get("subs", "未計測")
    views = yt.get("views", "未計測")
    return f"同時視聴={lv}, 登録者={subs}, 総再生={views} ({t_str}実測)"


def build_broadcast_report(
    air_items: list[dict],
    inbox_total: int,
    inbox_recent: list[str],
    prev_deryou_zh: str,
    yt_summary: str = "未計測",
    window_size: int = 30,
) -> tuple[str, int, int]:
    """Returns `(request_text, latest_ts, window_count)`."""
    window = air_items[-window_size:]
    if not window:
        return "", 0, 0

    latest_ts = max(int(x.get("ts", 0) or 0) for x in window)
    earliest_ts = min(int(x.get("ts", 0) or 0) for x in window if int(x.get("ts", 0) or 0) > 0)
    span_min = max(1, round((latest_ts - earliest_ts) / 60.0)) if latest_ts > earliest_ts > 0 else 1

    src_counts: collections.Counter[str] = collections.Counter()
    state_counts: collections.Counter[str] = collections.Counter()
    spk_counts: collections.Counter[str] = collections.Counter()
    subs_seen: list[str] = []

    for it in window:
        src_counts[str(it.get("source", "unknown"))] += 1
        st = str(it.get("state", "LIVE"))
        state_counts[st] += 1
        spk = str(it.get("speaker", "")).strip()
        if spk:
            spk_counts[spk] += 1
        sub = str(it.get("subtitle", "")).strip()
        if sub and st != "NICE_BOAT":
            subs_seen.append(sub)

    dup_count = len(subs_seen) - len(set(subs_seen))

    tail_lines: list[str] = []
    for it in window[-12:]:
        src = str(it.get("source", "?"))
        st = str(it.get("state", "LIVE"))
        spk = str(it.get("speaker", "")).strip() or "局"
        sub = re.sub(r"\s+", " ", str(it.get("subtitle", "")).strip())[:56]
        tail_lines.append(f"- [{src}/{st}] {spk}：{sub}")

    now_jst = datetime.datetime.now(JST).strftime("%Y-%m-%d %H:%M:%S JST")
    llm_n = src_counts.get("llm", 0)
    shelf_n = src_counts.get("shelf", 0)
    reply_n = src_counts.get("comment_reply", 0) + src_counts.get("comment_fallback", 0)
    live_n = state_counts.get("LIVE", 0)
    beep_n = state_counts.get("BEEP", 0)
    nb_n = state_counts.get("NICE_BOAT", 0)
    spk_str = ", ".join(f"{k}={v}" for k, v in spk_counts.most_common(4)) or "なし"

    comments_block = (
        " / ".join(f"「{c}」" for c in inbox_recent)
        if inbox_recent
        else "直近コメントなし"
    )
    prev_note = re.sub(r"\s+", " ", prev_deryou_zh.strip())[:160] if prev_deryou_zh.strip() else "なし（初回）"

    report = (
        f"【ミニマル文心局 ライブ配信実測データ】({now_jst})\n"
        f"・集計範囲: 直近 {len(window)} 発話（約 {span_min} 分間）\n"
        f"・音源内訳: 关亡婆(llm)={llm_n}, 棚台本(shelf)={shelf_n}, コメント返し={reply_n}\n"
        f"・放送状態: LIVE={live_n}, 消音BEEP={beep_n}, NICE_BOAT遮断={nb_n}\n"
        f"・話者比率: {spk_str} / 重複セリフ数={dup_count}\n"
        f"・YouTube指標: {yt_summary}\n"
        f"・視聴者コメント箱(計{inbox_total}件・直近): {comments_block}\n"
        f"・前回デ量批注(抜粋): {prev_note}\n\n"
        f"【直近オンエア台詞（新しい順の末尾12行）】\n"
        + "\n".join(tail_lines)
        + "\n\n"
        "请根据以上真实播出数据，用简体中文输出4〜6条导演批注（300字以内）："
        "指出当前直播节奏或套路问题，并明确告诉「关亡婆」下一段双人日文台词该怎么改"
        "（新话题切入点、第3句反转、以及触发消音BEEP的『落とし前・シノギ・カチコミ・スジを通す』埋点）。不要写日文台词正文。"
    )
    return report, latest_ts, len(window)


def sign_rs256_jwt(private_key_pem: str, payload_obj: dict, openssl_bin: str = "openssl") -> str:
    header_b64 = b64url(json.dumps({"alg": "RS256", "typ": "JWT"}, separators=(",", ":")).encode("utf-8"))
    payload_b64 = b64url(json.dumps(payload_obj, separators=(",", ":")).encode("utf-8"))
    signing_input = f"{header_b64}.{payload_b64}".encode("ascii")

    with tempfile.TemporaryDirectory(prefix="mini_jwt_") as td:
        os.chmod(td, 0o700)
        key_file = Path(td) / "k.pem"
        fd = os.open(str(key_file), os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
        try:
            os.write(fd, private_key_pem.encode("utf-8"))
        finally:
            os.close(fd)

        proc = subprocess.run(
            [openssl_bin, "dgst", "-sha256", "-sign", str(key_file)],
            input=signing_input,
            capture_output=True,
            timeout=8,
            check=True,
        )
    sig_b64 = b64url(proc.stdout)
    return f"{header_b64}.{payload_b64}.{sig_b64}"


def is_google_cred_dict(obj: dict) -> str | None:
    if (
        obj.get("type") == "service_account"
        and isinstance(obj.get("private_key"), str)
        and isinstance(obj.get("client_email"), str)
    ):
        return "service_account"
    if (
        isinstance(obj.get("refresh_token"), str)
        and isinstance(obj.get("client_id"), str)
        and isinstance(obj.get("client_secret"), str)
    ):
        return "authorized_user"
    return None


def discover_google_cred(explicit_path: str | None = None) -> tuple[str, dict] | None:
    """Finds M1's existing Google Sheets credential JSON without printing paths or secrets."""
    candidates: list[Path] = []
    for env_key in (
        "MINI_GOOGLE_SA_JSON",
        "GOOGLE_APPLICATION_CREDENTIALS",
        "GSPREAD_SERVICE_ACCOUNT_FILENAME",
    ):
        val = os.environ.get(env_key, "").strip()
        if val:
            candidates.append(Path(val).expanduser())
    if explicit_path:
        candidates.insert(0, Path(explicit_path).expanduser())

    home = Path.home()
    fixed_rel = [
        ".config/gspread/service_account.json",
        ".config/gspread/authorized_user.json",
        "Library/Application Support/gspread/service_account.json",
        "Library/Application Support/gspread/authorized_user.json",
        "nukumi_mac_sozai/honmaru/tools/sheet_relay/service_account.json",
        "nukumi_mac_sozai/honmaru/sheet_relay/service_account.json",
        "nukumi_mac_sozai/honmaru/deryou/service_account.json",
        "nukumi_mac_sozai/honmaru/te/service_account.json",
        "nukumi_mac_sozai/honmaru/shin/service_account.json",
        "nukumi_mac_sozai/honmaru/Claude/service_account.json",
        "nukumi_mac_sozai/honmaru/service_account.json",
        "nukumi_mac_sozai/service_account.json",
    ]
    for rel in fixed_rel:
        candidates.append(home / rel)

    skip_dirs = {
        "yasumi",
        "backup",
        "library",
        "web",
        "logs",
        "tmp",
        ".git",
        "target",
        "node_modules",
        "__pycache__",
    }
    for search_root in (home / "nukumi_mac_sozai", home / ".config"):
        if not search_root.is_dir():
            continue
        root_depth = len(search_root.parts)
        for dirpath, dirnames, filenames in os.walk(search_root):
            cur = Path(dirpath)
            if len(cur.parts) - root_depth >= 4:
                dirnames[:] = []
            else:
                dirnames[:] = [d for d in dirnames if d not in skip_dirs and not d.startswith(".")]
            for fn in filenames:
                if fn.endswith(".json"):
                    candidates.append(cur / fn)

    seen_real: set[str] = set()
    for p in candidates:
        try:
            if not p.is_file():
                continue
            rp = os.path.realpath(p)
            if rp in seen_real:
                continue
            seen_real.add(rp)
            st = p.stat()
            if st.st_size < 80 or st.st_size > 24576:
                continue
            obj = json.loads(p.read_text(encoding="utf-8"))
            if isinstance(obj, dict):
                kind = is_google_cred_dict(obj)
                if kind:
                    return kind, obj
        except (OSError, json.JSONDecodeError):
            continue
    return None


def fetch_google_access_token(kind: str, cred: dict) -> str:
    token_uri = str(cred.get("token_uri") or "https://oauth2.googleapis.com/token")
    if kind == "service_account":
        now = int(time.time())
        jwt_assertion = sign_rs256_jwt(
            cred["private_key"],
            {
                "iss": cred["client_email"],
                "scope": "https://www.googleapis.com/auth/spreadsheets",
                "aud": token_uri,
                "iat": now - 10,
                "exp": now + 3300,
            },
        )
        form = urllib.parse.urlencode(
            {
                "grant_type": "urn:ietf:params:oauth:grant-type:jwt-bearer",
                "assertion": jwt_assertion,
            }
        ).encode("ascii")
    else:
        form = urllib.parse.urlencode(
            {
                "grant_type": "refresh_token",
                "client_id": cred["client_id"],
                "client_secret": cred["client_secret"],
                "refresh_token": cred["refresh_token"],
            }
        ).encode("ascii")

    req = urllib.request.Request(
        token_uri,
        data=form,
        headers={"Content-Type": "application/x-www-form-urlencoded"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=HTTP_TIMEOUT_SEC) as resp:
        body = json.loads(resp.read().decode("utf-8"))
    tok = str(body.get("access_token", "")).strip()
    if not tok:
        raise RuntimeError("empty_access_token")
    return tok


class SheetsClient:
    def __init__(self, base_url: str, token: str, sheet_id: str) -> None:
        self.base_url = base_url.rstrip("/")
        self.token = token
        self.sheet_id = sheet_id

    def get_values(self, range_a1: str) -> list[list[str]]:
        quoted = urllib.parse.quote(range_a1, safe="")
        url = f"{self.base_url}/v4/spreadsheets/{self.sheet_id}/values/{quoted}"
        req = urllib.request.Request(
            url,
            headers={"Authorization": f"Bearer {self.token}"},
            method="GET",
        )
        with urllib.request.urlopen(req, timeout=HTTP_TIMEOUT_SEC) as resp:
            data = json.loads(resp.read().decode("utf-8"))
        vals = data.get("values", [])
        return vals if isinstance(vals, list) else []

    def append_row(self, tab: str, row: list[str]) -> int:
        quoted = urllib.parse.quote(f"'{tab}'!A1", safe="")
        url = (
            f"{self.base_url}/v4/spreadsheets/{self.sheet_id}/values/{quoted}:append"
            "?valueInputOption=RAW&insertDataOption=INSERT_ROWS"
        )
        payload = json.dumps({"majorDimension": "ROWS", "values": [row]}, ensure_ascii=False).encode("utf-8")
        req = urllib.request.Request(
            url,
            data=payload,
            headers={
                "Authorization": f"Bearer {self.token}",
                "Content-Type": "application/json; charset=utf-8",
            },
            method="POST",
        )
        with urllib.request.urlopen(req, timeout=HTTP_TIMEOUT_SEC) as resp:
            data = json.loads(resp.read().decode("utf-8"))
        updated_range = str(data.get("updates", {}).get("updatedRange", ""))
        m = re.search(r"![A-Z]+(\d+):", updated_range)
        if not m:
            m = re.search(r"![A-Z]+(\d+)$", updated_range)
        if not m:
            raise RuntimeError(f"unexpected_updated_range:{updated_range}")
        return int(m.group(1))


def call_deryou_direct_http(url: str, model: str, system_zh: str, request_text: str, timeout_sec: int = 180) -> str:
    payload = json.dumps(
        {
            "model": model,
            "temperature": 0.7,
            "max_tokens": 900,
            "reasoning_effort": "none",
            "frequency_penalty": 0.4,
            "messages": [
                {"role": "system", "content": system_zh},
                {"role": "user", "content": request_text},
            ],
        },
        ensure_ascii=False,
    ).encode("utf-8")
    req = urllib.request.Request(
        url,
        data=payload,
        headers={"Content-Type": "application/json; charset=utf-8"},
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=timeout_sec) as resp:
        body = json.loads(resp.read().decode("utf-8"))
    choices = body.get("choices", [])
    if not choices:
        return ""
    content = str(choices[0].get("message", {}).get("content", ""))
    return strip_think(content)


def run_tick(
    work_dir: Path,
    inbox_path: Path,
    interval_sec: int = DEFAULT_INTERVAL_SEC,
    sheet_id: str = DEFAULT_SHEET_ID,
    tab: str = DEFAULT_TAB,
    deryou_url: str | None = None,
    sa_json_path: str | None = None,
    sheets_api_base: str = "https://sheets.googleapis.com",
    prebuilt_token: str | None = None,
) -> dict:
    work_dir.mkdir(parents=True, exist_ok=True)
    state_path = work_dir / "deryou_state.json"
    zh_path = work_dir / "deryou_zh.txt"
    zh_meta_path = work_dir / "deryou_zh.json"
    cfg_override = load_json_safe(work_dir / "deryou_config.json")

    eff_interval = int(cfg_override.get("interval_sec", interval_sec) or interval_sec)
    eff_url = (
        deryou_url
        or os.environ.get("MINI_DERYOU_URL", "").strip()
        or str(cfg_override.get("deryou_url", "")).strip()
        or None
    )
    eff_sa = sa_json_path or str(cfg_override.get("service_account_json", "")).strip() or None

    st = load_json_safe(state_path)
    now = int(time.time())

    def save_state(updates: dict) -> dict:
        st.update(updates)
        st["updated_ts"] = now
        write_atomic(state_path, json.dumps(st, ensure_ascii=False, indent=2) + "\n")
        return st

    def make_sheets_client() -> SheetsClient | None:
        if prebuilt_token:
            return SheetsClient(sheets_api_base, prebuilt_token, sheet_id)
        found = discover_google_cred(eff_sa)
        if not found:
            return None
        kind, cred = found
        tok = fetch_google_access_token(kind, cred)
        return SheetsClient(sheets_api_base, tok, sheet_id)

    # 1. If waiting on a pending `巫女` row, check if `sheet_relay.py` completed it (`済`)
    pending_row = st.get("pending_row")
    pending_bench = str(st.get("pending_bench", ""))
    pending_since = int(st.get("pending_since_ts", 0) or 0)

    if isinstance(pending_row, int) and pending_row >= 2:
        client = make_sheets_client()
        if client is None:
            return save_state({"status": "no_google_cred"})
        headers_rows = client.get_values(f"'{tab}'!1:1")
        headers = headers_rows[0] if headers_rows else []
        hmap = {name: idx for idx, name in enumerate(headers)}
        last_col = col_letter(max(len(headers), 28))
        row_vals_list = client.get_values(f"'{tab}'!A{pending_row}:{last_col}{pending_row}")
        row_vals = row_vals_list[0] if row_vals_list else []

        def cell(col_name: str) -> str:
            idx = hmap.get(col_name, -1)
            return str(row_vals[idx]).strip() if 0 <= idx < len(row_vals) else ""

        row_bench = cell("bench")
        row_state = cell("状態")
        if pending_bench and row_bench and row_bench != pending_bench:
            return save_state(
                {
                    "pending_row": None,
                    "pending_bench": "",
                    "status": "bench_mismatch_cleared",
                }
            )
        if row_state == "済":
            ans = strip_think(cell("答え（content）"))
            if ans:
                write_atomic(zh_path, ans + "\n")
                write_atomic(
                    zh_meta_path,
                    json.dumps(
                        {
                            "ts": now,
                            "row": pending_row,
                            "bench": pending_bench,
                            "sec": cell("秒"),
                            "chars": len(ans),
                        },
                        ensure_ascii=False,
                        indent=2,
                    )
                    + "\n",
                )
            return save_state(
                {
                    "pending_row": None,
                    "pending_bench": "",
                    "last_done_ts": now,
                    "last_done_row": pending_row,
                    "status": "completed" if ans else "completed_empty",
                }
            )
        if row_state in ("ごー", "送信中", ""):
            if now - pending_since >= PENDING_STALE_SEC:
                return save_state(
                    {
                        "pending_row": None,
                        "pending_bench": "",
                        "last_done_ts": now - eff_interval + 180,
                        "status": "pending_timeout_cleared",
                    }
                )
            return save_state({"status": f"waiting_{row_state or 'empty'}"})
        return save_state(
            {
                "pending_row": None,
                "pending_bench": "",
                "last_done_ts": now - eff_interval + 180,
                "status": f"sheet_row_{row_state}",
            }
        )

    # 2. Idle: check interval cooldown and fresh `air_log.jsonl` utterances
    last_done_ts = int(st.get("last_done_ts", 0) or 0)
    if last_done_ts > 0 and (now - last_done_ts) < eff_interval:
        return {"status": "cooldown", "remaining_sec": eff_interval - (now - last_done_ts)}

    air_items = read_tail_jsonl(work_dir / "air_log.jsonl")
    if len(air_items) < 4:
        return {"status": "insufficient_air_log", "count": len(air_items)}

    last_submitted_air_ts = int(st.get("last_submitted_air_ts", 0) or 0)
    new_utterances = [x for x in air_items if int(x.get("ts", 0) or 0) > last_submitted_air_ts]
    if last_submitted_air_ts > 0 and len(new_utterances) < 4:
        return {"status": "waiting_for_new_air", "new_count": len(new_utterances)}

    inbox_total, inbox_recent = load_recent_inbox_comments(inbox_path)
    prev_zh = zh_path.read_text(encoding="utf-8") if zh_path.is_file() else ""

    # 3A. Optional direct HTTP path to デ量 (if configured)
    if eff_url:
        req_text, latest_air_ts, _ = build_broadcast_report(
            air_items, inbox_total, inbox_recent, prev_zh
        )
        ans = call_deryou_direct_http(eff_url, DEFAULT_MODEL, DERYOU_SYSTEM_ZH, req_text)
        if ans:
            write_atomic(zh_path, ans + "\n")
            write_atomic(
                zh_meta_path,
                json.dumps({"ts": now, "mode": "direct_http", "chars": len(ans)}, ensure_ascii=False, indent=2)
                + "\n",
            )
            return save_state(
                {
                    "last_done_ts": now,
                    "last_submitted_air_ts": latest_air_ts,
                    "status": "completed_direct_http",
                }
            )
        return save_state({"status": "direct_http_empty"})

    # 3B. Standard path via Google Sheet `巫女` (`Untitled`) -> Windows PC `sheet_relay.py --watch`
    client = make_sheets_client()
    if client is None:
        return save_state({"status": "no_google_cred"})

    headers_rows = client.get_values(f"'{tab}'!1:1")
    if not headers_rows or not headers_rows[0]:
        return save_state({"status": "empty_sheet_header"})
    headers = headers_rows[0]
    hmap = {name: idx for idx, name in enumerate(headers)}
    for req_col in ("REQUEST", "日時（JST）", "bench", "書いた人", "状態", "SYSTEM"):
        if req_col not in hmap:
            return save_state({"status": f"missing_col_{req_col}"})

    state_col = col_letter(hmap["状態"])
    state_col_rows = client.get_values(f"'{tab}'!{state_col}2:{state_col}")
    for r in state_col_rows:
        v = str(r[0]).strip() if r else ""
        if v in ("ごー", "送信中"):
            return save_state({"status": "sheet_busy_yield"})

    yt_summary = "未計測"
    try:
        karada_vals = client.get_values(f"'{DEFAULT_KARADA_TAB}'!C2:C2")
        if karada_vals and karada_vals[0]:
            yt_summary = parse_karada_yt_summary(str(karada_vals[0][0]))
    except Exception:
        yt_summary = "未計測"

    req_text, latest_air_ts, _ = build_broadcast_report(
        air_items, inbox_total, inbox_recent, prev_zh, yt_summary=yt_summary
    )
    now_dt = datetime.datetime.now(JST)
    bench_id = f"mini_kritik_{now_dt.strftime('%Y%m%d_%H%M%S')}"

    width = max(hmap.values()) + 1
    row = [""] * width
    row[hmap["REQUEST"]] = req_text
    row[hmap["日時（JST）"]] = now_dt.strftime("%Y-%m-%d %H:%M:%S")
    row[hmap["bench"]] = bench_id
    row[hmap["書いた人"]] = WRITER_TAG
    row[hmap["状態"]] = "ごー"
    row[hmap["SYSTEM"]] = DERYOU_SYSTEM_ZH
    if "考える" in hmap:
        row[hmap["考える"]] = "none"
    if "frequency_penalty" in hmap:
        row[hmap["frequency_penalty"]] = "0.4"

    row_num = client.append_row(tab, row)
    return save_state(
        {
            "pending_row": row_num,
            "pending_bench": bench_id,
            "pending_since_ts": now,
            "last_submitted_air_ts": latest_air_ts,
            "status": "enqueued",
        }
    )


def run_self_test() -> int:
    import http.server
    import threading

    with tempfile.TemporaryDirectory(prefix="deryou_kritik_selftest_") as td:
        root = Path(td)
        work = root / "work"
        work.mkdir()
        inbox = root / "yt_inbox.json"

        # 1. Verify RS256 JWT signing with ephemeral key via openssl
        priv_pem = root / "test_rsa.pem"
        pub_pem = root / "test_rsa_pub.pem"
        subprocess.run(
            ["openssl", "genrsa", "-out", str(priv_pem), "2048"],
            capture_output=True,
            check=True,
        )
        subprocess.run(
            ["openssl", "rsa", "-in", str(priv_pem), "-pubout", "-out", str(pub_pem)],
            capture_output=True,
            check=True,
        )
        jwt_str = sign_rs256_jwt(priv_pem.read_text(encoding="utf-8"), {"iss": "test@example.iam.gserviceaccount.com", "exp": 9999999999})
        parts = jwt_str.split(".")
        assert len(parts) == 3
        sig_raw = base64.urlsafe_b64decode(parts[2] + "=" * (-len(parts[2]) % 4))
        sig_file = root / "sig.bin"
        sig_file.write_bytes(sig_raw)
        verify = subprocess.run(
            ["openssl", "dgst", "-sha256", "-verify", str(pub_pem), "-signature", str(sig_file)],
            input=f"{parts[0]}.{parts[1]}".encode("ascii"),
            capture_output=True,
            check=True,
        )
        assert b"Verified OK" in verify.stdout

        # 2. Populate sample air_log.jsonl & yt_inbox.json
        air_rows = [
            {"ts": 1700000010, "source": "shelf", "state": "LIVE", "speaker": "ぬくみ", "subtitle": "こたつがぬるいなぁ"},
            {"ts": 1700000020, "source": "shelf", "state": "LIVE", "speaker": "ロボアンカ", "subtitle": "省エネ運転なのだ"},
            {"ts": 1700000030, "source": "llm", "state": "BEEP", "speaker": "ぬくみ", "subtitle": "ワシの■■■やで"},
            {"ts": 1700000040, "source": "comment_reply", "state": "LIVE", "speaker": "ロボアンカ", "subtitle": "初見さん歓迎なのだ"},
        ]
        (work / "air_log.jsonl").write_text(
            "\n".join(json.dumps(r, ensure_ascii=False) for r in air_rows) + "\n",
            encoding="utf-8",
        )
        inbox.write_text(
            json.dumps([{"ts": 1, "who": "u1", "text": "ロボの声渋い！"}], ensure_ascii=False),
            encoding="utf-8",
        )

        # 3. Mock Google Sheets v4 API server
        headers = [
            "答え（content）",
            "考えた中身（reasoning_content）",
            "REQUEST",
            "日時（JST）",
            "bench",
            "prompt トークン",
            "completion トークン",
            "秒",
            "書いた人",
            "状態",
            "SYSTEM",
            "考える",
            "frequency_penalty",
        ]
        sheet_rows: list[list[str]] = [
            headers,
            ["旧回答", "", "旧依頼", "2026-12-01 07:00:00", "old_1", "100", "80", "12.0", "Neon", "済", "sys", "none", "0.4"],
        ]
        busy_flag = {"active": True}

        class MockSheetsHandler(http.server.BaseHTTPRequestHandler):
            def log_message(self, fmt: str, *args: object) -> None:
                pass

            def do_GET(self) -> None:
                parsed = urllib.parse.urlparse(self.path)
                rng = urllib.parse.unquote(parsed.path.split("/values/", 1)[1])
                if rng.endswith("!1:1"):
                    vals = [sheet_rows[0]]
                elif "体の今" in rng:
                    vals = [[json.dumps({"yt": {"t": "2026-12-01 09:00", "live_viewers": 5, "subs": 24, "views": 17502}})]]
                elif "!J2:J" in rng:
                    if busy_flag["active"]:
                        vals = [["送信中"]]
                    else:
                        vals = [[r[9] if len(r) > 9 else ""] for r in sheet_rows[1:]]
                else:
                    m = re.search(r"!A(\d+):[A-Z]+(\d+)$", rng)
                    assert m is not None
                    ridx = int(m.group(1)) - 1
                    vals = [sheet_rows[ridx]] if 0 <= ridx < len(sheet_rows) else []
                body = json.dumps({"values": vals}, ensure_ascii=False).encode("utf-8")
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_POST(self) -> None:
                clen = int(self.headers.get("Content-Length", "0"))
                payload = json.loads(self.rfile.read(clen).decode("utf-8"))
                new_row = payload["values"][0]
                sheet_rows.append(new_row)
                rnum = len(sheet_rows)
                body = json.dumps(
                    {"updates": {"updatedRange": f"Untitled!A{rnum}:M{rnum}"}},
                    ensure_ascii=False,
                ).encode("utf-8")
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

        srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), MockSheetsHandler)
        base_url = f"http://127.0.0.1:{srv.server_port}"
        th = threading.Thread(target=srv.serve_forever, daemon=True)
        th.start()
        try:
            # Tick A: sheet has `送信中` -> must yield without appending!
            r_busy = run_tick(
                work, inbox, interval_sec=900, sheets_api_base=base_url, prebuilt_token="test_tok"
            )
            assert r_busy["status"] == "sheet_busy_yield"
            assert len(sheet_rows) == 2

            # Tick B: sheet idle -> appends row 3 (`ごー`, `考える=none`)
            busy_flag["active"] = False
            r_enq = run_tick(
                work, inbox, interval_sec=900, sheets_api_base=base_url, prebuilt_token="test_tok"
            )
            assert r_enq["status"] == "enqueued"
            assert r_enq["pending_row"] == 3
            assert sheet_rows[2][9] == "ごー"
            assert sheet_rows[2][11] == "none"
            assert "ロボの声渋い！" in sheet_rows[2][2]
            assert "同時視聴=5" in sheet_rows[2][2]

            # Simulate Windows PC `sheet_relay.py` completing row 3 with デ量's Chinese critique
            sheet_rows[2][0] = "<think>skip</think>\n1. 棚台本偏多，节奏偏温。\n2. 下一段围绕排热シノギ做反转，第3句让ロボアンカ反客为主触发カチコミ消音。"
            sheet_rows[2][7] = "64.2"
            sheet_rows[2][9] = "済"

            # Tick C: harvests completed Chinese critique into `work/deryou_zh.txt`
            r_done = run_tick(
                work, inbox, interval_sec=900, sheets_api_base=base_url, prebuilt_token="test_tok"
            )
            assert r_done["status"] == "completed"
            zh_out = (work / "deryou_zh.txt").read_text(encoding="utf-8")
            assert "下一段围绕排热シノギ做反转" in zh_out
            assert "<think>" not in zh_out

            # Tick D: immediate re-run hits cooldown without touching sheet
            r_cool = run_tick(
                work, inbox, interval_sec=900, sheets_api_base=base_url, prebuilt_token="test_tok"
            )
            assert r_cool["status"] == "cooldown"
        finally:
            srv.shutdown()

    print("deryou_kritik self-test: PASS", flush=True)
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description="Broadcast data -> デ量 Chinese critique feeder")
    ap.add_argument(
        "--work",
        default=os.path.expanduser("~/nukumi_mac_sozai/mini_live_work"),
    )
    ap.add_argument(
        "--inbox",
        default=os.path.expanduser("~/nukumi_mac_sozai/honmaru/tmp/yt_inbox.json"),
    )
    ap.add_argument("--interval-sec", type=int, default=DEFAULT_INTERVAL_SEC)
    ap.add_argument("--deryou-url", default=None)
    ap.add_argument("--sa-json", default=None)
    ap.add_argument("--tick", action="store_true")
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()

    if args.self_test:
        return run_self_test()

    work_dir = Path(args.work).expanduser()
    inbox_path = Path(args.inbox).expanduser()

    if args.dry_run:
        air_items = read_tail_jsonl(work_dir / "air_log.jsonl")
        inbox_total, inbox_recent = load_recent_inbox_comments(inbox_path)
        prev_zh = (work_dir / "deryou_zh.txt").read_text(encoding="utf-8") if (work_dir / "deryou_zh.txt").is_file() else ""
        req_text, latest_ts, count = build_broadcast_report(air_items, inbox_total, inbox_recent, prev_zh)
        print(
            json.dumps(
                {
                    "dry_run": True,
                    "utterances": count,
                    "latest_ts": latest_ts,
                    "has_google_cred": discover_google_cred(args.sa_json) is not None,
                    "request_preview": req_text,
                },
                ensure_ascii=False,
                indent=2,
            )
        )
        return 0

    lock_dir = Path("/tmp/mini_deryou_kritik.lock")
    try:
        lock_dir.mkdir()
    except FileExistsError:
        try:
            if time.time() - lock_dir.stat().st_mtime > 600:
                lock_dir.rmdir()
                lock_dir.mkdir()
            else:
                return 0
        except OSError:
            return 0

    try:
        res = run_tick(
            work_dir=work_dir,
            inbox_path=inbox_path,
            interval_sec=args.interval_sec,
            deryou_url=args.deryou_url,
            sa_json_path=args.sa_json,
        )
        status = res.get("status", "")
        if status not in ("cooldown", "insufficient_air_log", "waiting_for_new_air"):
            print(json.dumps({"deryou_kritik": status, "row": res.get("pending_row") or res.get("last_done_row")}, ensure_ascii=False), flush=True)
    except Exception as exc:
        # Never print credential material; only exception class name
        print(json.dumps({"deryou_kritik_error": type(exc).__name__}), flush=True)
    finally:
        try:
            lock_dir.rmdir()
        except OSError:
            pass
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
