#!/usr/bin/env python3
"""デ量の1回の出力を番組1本の台本にし、关亡婆がサブタイトルをリストに足す。

シート「巫女」のタブ「番組」に、sheet_relay が拾う行（状態「ごー」）を1本ずつ積む。
済になった台本を关亡婆が読み、サブタイトルと要約1行を同じ行に書く。
次の回のプロンプトには、それまでのサブタイトルを渡す。
配信の本体（auto_sync、配信プロセス）は呼ばない。
"""
from __future__ import annotations

import argparse
import datetime as _dt
import json
import os
import re
import sys
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from deryou_kritik import (  # noqa: E402
    DEFAULT_SHEET_ID,
    WRITER_TAG,
    SheetsClient,
    call_deryou_direct_http,
    col_letter,
    discover_google_cred,
    fetch_google_access_token,
    strip_think,
)

DEFAULT_TAB = "番組"
DEFAULT_SHEETS_API_BASE = "https://sheets.googleapis.com"
DEFAULT_KANBOUBA_URL = "http://192.168.50.185:8090/v1/chat/completions"
DEFAULT_KANBOUBA_MODEL = "mlx-community/Qwen3-30B-A3B-Instruct-2507-4bit"
BENCH_PREFIX = "bangumi_"

SYSTEM_SCRIPT_ZH = (
    "你是总导演デ量。用中文写一集完整的广播节目台本，可以多行。"
    "不要重复用户给出的已有节目标题。不要寒暄，不要解释。"
)
SYSTEM_TITLE_JA = (
    "あなたは関亡婆。次の台本を読み、サブタイトルを1つと要約を1行だけ書く。"
    "1行目は「サブタイトル：」、2行目は「要約：」で始める。説明は書かない。"
)

HEADERS = (
    "回番号",
    "日時（JST）",
    "サブタイトル",
    "要約",
    "台本全文",
    "REQUEST",
    "bench",
    "書いた人",
    "状態",
    "SYSTEM",
    "答え（content）",
    "考える",
    "frequency_penalty",
)


def _prompt(titles: list[str]) -> str:
    body = "\n".join(titles) if titles else "（还没有）"
    return "你已经讲过下面这些节目。请用列表以外的新题材，写一集完整的广播台本。\n" + body


def _header_map(sheet, tab: str) -> dict[str, int]:
    rows = sheet.get_values(f"'{tab}'!1:1")
    headers = rows[0] if rows else []
    return {str(name).strip(): idx for idx, name in enumerate(headers)}


def _rows(sheet, tab: str, hmap: dict[str, int]) -> list[tuple[int, dict[str, str]]]:
    last = col_letter(max(hmap.values()))
    vals = sheet.get_values(f"'{tab}'!A2:{last}")
    out = []
    for offset, cells in enumerate(vals):
        rec = {name: (str(cells[i]).strip() if i < len(cells) else "") for name, i in hmap.items()}
        if rec.get("bench", "").startswith(BENCH_PREFIX) or rec.get("REQUEST"):
            out.append((offset + 2, rec))
    return out


def _titles(rows: list[tuple[int, dict[str, str]]]) -> list[str]:
    return [rec["サブタイトル"] for _n, rec in rows if rec.get("サブタイトル")]


def _build_row(hmap: dict[str, int], request_text: str, now: float, number: int) -> list[str]:
    row = [""] * (max(hmap.values()) + 1)
    stamp = _dt.datetime.fromtimestamp(now).strftime("%Y-%m-%d %H:%M:%S")
    values = {
        "回番号": str(number),
        "日時（JST）": stamp,
        "REQUEST": request_text,
        "SYSTEM": SYSTEM_SCRIPT_ZH,
        "状態": "ごー",
        "bench": f"{BENCH_PREFIX}{int(now)}",
        "書いた人": WRITER_TAG,
        "考える": "none",
        "frequency_penalty": "0.4",
    }
    for name, val in values.items():
        if name in hmap:
            row[hmap[name]] = val
    return row


def _put_cells(sheet, tab: str, row_num: int, hmap: dict[str, int], values: dict[str, str]) -> None:
    for name, value in values.items():
        if name not in hmap:
            continue
        cell = f"'{tab}'!{col_letter(hmap[name])}{row_num}"
        quoted = urllib.parse.quote(cell, safe="")
        url = f"{sheet.base_url}/v4/spreadsheets/{sheet.sheet_id}/values/{quoted}?valueInputOption=RAW"
        payload = json.dumps({"range": cell, "majorDimension": "ROWS", "values": [[value]]}, ensure_ascii=False).encode("utf-8")
        req = urllib.request.Request(
            url,
            data=payload,
            headers={"Authorization": f"Bearer {sheet.token}", "Content-Type": "application/json; charset=utf-8"},
            method="PUT",
        )
        with urllib.request.urlopen(req, timeout=60) as resp:
            resp.read()


def _title_of(raw: str) -> tuple[str, str]:
    cleaned = strip_think(raw)
    title = ""
    summary = ""
    for line in cleaned.splitlines():
        s = line.strip()
        if s.startswith("サブタイトル"):
            title = s.split("：", 1)[-1].split(":", 1)[-1].strip()
        elif s.startswith("要約"):
            summary = s.split("：", 1)[-1].split(":", 1)[-1].strip()
    return title, summary


def step(now: float, sheet, tab: str, title_fn) -> str:
    hmap = _header_map(sheet, tab)
    missing = [c for c in ("REQUEST", "状態", "SYSTEM", "答え（content）", "サブタイトル", "要約", "台本全文") if c not in hmap]
    if missing:
        return "missing_cols:" + ",".join(missing)
    rows = _rows(sheet, tab, hmap)
    if rows:
        row_num, rec = rows[-1]
        status = rec.get("状態", "")
        if status not in ("済", "エラー"):
            return f"waiting_{status or 'empty'}"
        if status == "済" and not rec.get("サブタイトル"):
            script = rec.get("答え（content）") or rec.get("台本全文")
            if not script.strip():
                return "empty_script"
            title, summary = _title_of(title_fn(SYSTEM_TITLE_JA, script))
            if not title:
                return "title_empty"
            _put_cells(
                sheet,
                tab,
                row_num,
                hmap,
                {"サブタイトル": title, "要約": summary, "台本全文": script},
            )
            return "titled"
        if status == "エラー":
            pass
        elif status == "済" and rec.get("サブタイトル"):
            pass
        else:
            return f"waiting_{status}"
    number = len(_titles(rows)) + 1
    request = _prompt(_titles(rows))
    sheet.append_row(tab, _build_row(hmap, request, now, number))
    return "queued"


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="デ量の1出力を1番組にし、关亡婆がサブタイトルを付ける")
    ap.add_argument("--tab", default=os.environ.get("MINI_BANGUMI_TAB", DEFAULT_TAB))
    ap.add_argument("--sheet-id", default=os.environ.get("MINI_INTERVIEW_SHEET_ID", DEFAULT_SHEET_ID))
    ap.add_argument("--sheets-api-base", default=os.environ.get("MINI_SHEETS_API_BASE", DEFAULT_SHEETS_API_BASE))
    ap.add_argument("--kanbouba-url", default=os.environ.get("MINI_KANBOUBA_URL", DEFAULT_KANBOUBA_URL))
    ap.add_argument("--kanbouba-model", default=os.environ.get("MINI_KANBOUBA_MODEL", DEFAULT_KANBOUBA_MODEL))
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args(argv)
    if args.self_test:
        return _self_test()
    if not str(args.kanbouba_url).strip():
        print("bangumi: no kanbouba url", file=sys.stderr)
        return 1
    found = discover_google_cred(os.environ.get("MINI_GOOGLE_SA_JSON", "").strip() or None, allow_home_scan=True)
    if not found:
        print("bangumi: no_google_cred", file=sys.stderr)
        return 1
    kind, cred = found
    sheet = SheetsClient(args.sheets_api_base, fetch_google_access_token(kind, cred), args.sheet_id)

    def title_fn(system: str, user: str) -> str:
        return call_deryou_direct_http(args.kanbouba_url.strip(), args.kanbouba_model.strip(), system, user, timeout_sec=120)

    try:
        msg = step(time.time(), sheet, args.tab, title_fn)
    except (OSError, urllib.error.URLError, ValueError, RuntimeError) as exc:
        print(f"bangumi: {type(exc).__name__}: {exc}", file=sys.stderr)
        return 1
    print(f"bangumi: {msg}")
    return 0


class _FakeSheet:
    def __init__(self, headers: list[str]) -> None:
        self.headers = headers
        self.rows: dict[int, list[str]] = {}
        self.next_row = 2
        self.base_url = "http://fake"
        self.token = "t"
        self.sheet_id = "s"

    def get_values(self, range_a1: str) -> list[list[str]]:
        if "!1:1" in range_a1:
            return [list(self.headers)]
        if re.search(r"!A2:", range_a1):
            if not self.rows:
                return []
            width = len(self.headers)
            out = []
            for r in range(2, max(self.rows) + 1):
                cells = list(self.rows.get(r, []))
                cells.extend([""] * (width - len(cells)))
                out.append(cells[:width])
            return out
        return []

    def append_row(self, tab: str, row: list[str]) -> int:
        r = self.next_row
        self.rows[r] = row
        self.next_row += 1
        return r


def _self_test() -> int:
    assert _prompt([]).endswith("（还没有）")
    assert "既出" in _prompt(["既出"])
    assert _title_of("サブタイトル：量子の借金\n要約：金は粒でしか払えない。") == ("量子の借金", "金は粒でしか払えない。")
    headers = list(HEADERS)
    hmap = {name: i for i, name in enumerate(headers)}
    sheet = _FakeSheet(headers)
    calls = {"n": 0}

    def title_fn(system: str, user: str) -> str:
        calls["n"] += 1
        assert "台本本文" in user
        return "サブタイトル：新しい回\n要約：前回と違う。"

    saved = _put_cells

    def fake_put(sheet, tab, row_num, hmap, values):
        for name, value in values.items():
            cells = sheet.rows[row_num]
            idx = hmap[name]
            if len(cells) <= idx:
                cells.extend([""] * (idx + 1 - len(cells)))
            cells[idx] = value

    globals()["_put_cells"] = fake_put
    try:
        msg = step(10_000.0, sheet, "番組", title_fn)
        assert msg == "queued", msg
        assert sheet.rows[2][hmap["状態"]] == "ごー"
        assert sheet.rows[2][hmap["SYSTEM"]] == SYSTEM_SCRIPT_ZH
        assert "（还没有）" in sheet.rows[2][hmap["REQUEST"]]
        msg = step(10_010.0, sheet, "番組", title_fn)
        assert msg == "waiting_ごー", msg
        sheet.rows[2][hmap["状態"]] = "済"
        sheet.rows[2][hmap["答え（content）"]] = "台本本文です"
        msg = step(10_020.0, sheet, "番組", title_fn)
        assert msg == "titled", msg
        assert sheet.rows[2][hmap["サブタイトル"]] == "新しい回"
        assert sheet.rows[2][hmap["台本全文"]] == "台本本文です"
        assert calls["n"] == 1
        msg = step(10_030.0, sheet, "番組", title_fn)
        assert msg == "queued", msg
        assert "新しい回" in sheet.rows[3][hmap["REQUEST"]]
        assert sheet.rows[3][hmap["回番号"]] == "2"
    finally:
        globals()["_put_cells"] = saved
    print("DERYOU_BANGUMI_SELF_TEST_OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
