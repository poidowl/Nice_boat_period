#!/usr/bin/env python3
"""番組タブは、完成した日本語のゲストトークを1本ずつ残す台帳。

デ量への依頼はここには積まない。シートの継電（sheet_relay）が見ているのは
「GrokBuildはチャランポラン」だけなので、このタブの「ごー」は誰も「済」にしない。
以前の `waiting_ごー` はその待ちだった。

ループの本体は `deryou_interview.py`。
  1. 関亡婆が中国語で長い独演を頼む
  2. デ量がチャランポラン経由で中国語の独演を返す
  3. 関亡婆が日本語のゲストトーク台本とタイトルを書く
  4. そのタイトルと台本を、このタブへ状態「済」で足す
  5. 次の独演では、日本語のサブタイトルを中国語に訳してから渡す

このスクリプトを単体で叩くと、本数と、放置された古い「ごー」の数を出すだけ。
新しい「ごー」は足さない。古い行も消さない。
"""
from __future__ import annotations

import argparse
import datetime as _dt
import os
import sys
import urllib.error

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from deryou_kritik import (  # noqa: E402
    DEFAULT_SHEET_ID,
    WRITER_TAG,
    SheetsClient,
    col_letter,
    discover_google_cred,
    fetch_google_access_token,
)

DEFAULT_TAB = "番組"
DEFAULT_SHEETS_API_BASE = "https://sheets.googleapis.com"
BENCH_PREFIX = "bangumi_"
DONE_BENCH_PREFIX = "bangumi_done_"
# 既にある列だけ使う。新しい列は足さない。
ZH_TITLE_HEADERS = ("中文标题", "中文題", "中国語タイトル", "中国語題", "簡体タイトル", "简体标题")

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
        bench = rec.get("bench", "")
        if bench.startswith(BENCH_PREFIX) or rec.get("REQUEST") or rec.get("サブタイトル"):
            out.append((offset + 2, rec))
    return out


def covered_titles(sheet, tab: str) -> list[str]:
    """済んだ回のサブタイトル。タブや列が無ければ空。"""
    hmap = _header_map(sheet, tab)
    if "サブタイトル" not in hmap:
        return []
    titles = []
    for _n, rec in _rows(sheet, tab, hmap):
        title = rec.get("サブタイトル", "").strip()
        if rec.get("状態") == "済" and title:
            titles.append(title)
    return titles


def zh_title_header(hmap: dict[str, int]) -> str | None:
    for name in ZH_TITLE_HEADERS:
        if name in hmap:
            return name
    return None


def record_program(sheet, tab: str, now: float, title: str, summary: str, script: str, zh_title: str = "") -> str:
    """完成した日本語の回を1行足す。状態は「済」。継電は拾わない。"""
    hmap = _header_map(sheet, tab)
    missing = [c for c in ("サブタイトル", "台本全文", "状態") if c not in hmap]
    if missing:
        return "missing_cols:" + ",".join(missing)
    number = len(covered_titles(sheet, tab)) + 1
    row = [""] * (max(hmap.values()) + 1)
    stamp = _dt.datetime.fromtimestamp(now).strftime("%Y-%m-%d %H:%M:%S")
    values = {
        "回番号": str(number),
        "日時（JST）": stamp,
        "サブタイトル": title,
        "要約": summary,
        "台本全文": script,
        "REQUEST": "",
        "SYSTEM": "",
        "状態": "済",
        "bench": f"{DONE_BENCH_PREFIX}{int(now)}",
        "書いた人": WRITER_TAG,
        "考える": "none",
        "frequency_penalty": "0.4",
    }
    col = zh_title_header(hmap)
    if col and zh_title:
        values[col] = zh_title
    for name, val in values.items():
        if name in hmap:
            row[hmap[name]] = val
    sheet.append_row(tab, row)
    return "recorded"


def report(sheet, tab: str) -> str:
    """待ちはしない。本数と、誰も答えない古いごーの数だけ返す。"""
    hmap = _header_map(sheet, tab)
    if "サブタイトル" not in hmap:
        return "missing_cols:サブタイトル"
    rows = _rows(sheet, tab, hmap)
    titles = covered_titles(sheet, tab)
    legacy = 0
    for _n, rec in rows:
        if str(rec.get("bench", "")).startswith(DONE_BENCH_PREFIX):
            continue
        if rec.get("状態") in ("ごー", "送信中", ""):
            legacy += 1
    return f"idle titles={len(titles)} legacy_go={legacy}"


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="番組タブの台帳を見る。ごーは積まない")
    ap.add_argument("--tab", default=os.environ.get("MINI_BANGUMI_TAB", DEFAULT_TAB))
    ap.add_argument("--sheet-id", default=os.environ.get("MINI_INTERVIEW_SHEET_ID", DEFAULT_SHEET_ID))
    ap.add_argument("--sheets-api-base", default=os.environ.get("MINI_SHEETS_API_BASE", DEFAULT_SHEETS_API_BASE))
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args(argv)
    if args.self_test:
        return _self_test()
    found = discover_google_cred(os.environ.get("MINI_GOOGLE_SA_JSON", "").strip() or None, allow_home_scan=True)
    if not found:
        print("bangumi: no_google_cred", file=sys.stderr)
        return 1
    kind, cred = found
    sheet = SheetsClient(args.sheets_api_base, fetch_google_access_token(kind, cred), args.sheet_id)
    try:
        msg = report(sheet, args.tab)
    except (OSError, urllib.error.URLError, ValueError, RuntimeError) as exc:
        print(f"bangumi: {type(exc).__name__}", file=sys.stderr)
        return 1
    print(f"bangumi: {msg}")
    return 0


class _FakeSheet:
    def __init__(self, headers: list[str]) -> None:
        self.headers = headers
        self.rows: dict[int, list[str]] = {}
        self.next_row = 2

    def get_values(self, range_a1: str) -> list[list[str]]:
        if "!1:1" in range_a1:
            return [list(self.headers)]
        if "A2:" in range_a1:
            if not self.rows:
                return []
            width = len(self.headers)
            out = []
            for r in range(2, max(self.rows) + 1):
                cells = list(self.rows.get(r, []))
                if len(cells) < width:
                    cells.extend([""] * (width - len(cells)))
                out.append(cells[:width])
            return out
        return []

    def append_row(self, tab: str, row: list[str]) -> int:
        r = self.next_row
        self.rows[r] = list(row)
        self.next_row += 1
        return r


def _self_test() -> int:
    headers = list(HEADERS)
    hmap = {name: i for i, name in enumerate(headers)}
    sheet = _FakeSheet(headers)
    assert report(sheet, "番組") == "idle titles=0 legacy_go=0"

    script = "@title: 下書きの直し方\nロボアンカ：今夜は下書きの話です。\nデ量：私は要点から直します。\n"
    assert record_program(sheet, "番組", 10_000.0, "下書きの直し方", "下書きを直す話。", script) == "recorded"
    assert sheet.rows[2][hmap["状態"]] == "済"
    assert sheet.rows[2][hmap["サブタイトル"]] == "下書きの直し方"
    assert sheet.rows[2][hmap["台本全文"]] == script
    assert sheet.rows[2][hmap["REQUEST"]] == ""
    assert sheet.rows[2][hmap["SYSTEM"]] == ""
    assert sheet.rows[2][hmap["bench"]].startswith(DONE_BENCH_PREFIX)
    assert sheet.rows[2][hmap["回番号"]] == "1"
    assert covered_titles(sheet, "番組") == ["下書きの直し方"]
    assert report(sheet, "番組") == "idle titles=1 legacy_go=0"

    assert record_program(sheet, "番組", 10_010.0, "名前を渡さない", "役割だけ書く。", script) == "recorded"
    assert sheet.rows[3][hmap["回番号"]] == "2"
    assert covered_titles(sheet, "番組") == ["下書きの直し方", "名前を渡さない"]

    stuck = _FakeSheet(headers)
    stuck.rows[2] = [""] * len(headers)
    stuck.rows[2][hmap["状態"]] = "ごー"
    stuck.rows[2][hmap["bench"]] = "bangumi_10000"
    stuck.rows[2][hmap["REQUEST"]] = "旧来の中国語依頼"
    stuck.rows[2][hmap["SYSTEM"]] = "旧来のシステム"
    stuck.next_row = 3
    assert report(stuck, "番組") == "idle titles=0 legacy_go=1"
    assert record_program(stuck, "番組", 10_020.0, "新しい回", "要約。", script) == "recorded"
    assert stuck.rows[2][hmap["状態"]] == "ごー"
    assert stuck.rows[3][hmap["状態"]] == "済"
    assert covered_titles(stuck, "番組") == ["新しい回"]
    assert "ごー" not in stuck.rows[3][hmap["状態"]]

    with_zh = _FakeSheet(list(HEADERS) + ["中文标题"])
    zh_map = {name: i for i, name in enumerate(with_zh.headers)}
    assert record_program(with_zh, "番組", 10_040.0, "下書きの直し方", "要約。", script, zh_title="修改草稿") == "recorded"
    assert with_zh.rows[2][zh_map["サブタイトル"]] == "下書きの直し方"
    assert with_zh.rows[2][zh_map["中文标题"]] == "修改草稿"
    assert zh_title_header(hmap) is None
    assert zh_title_header(zh_map) == "中文标题"

    thin = _FakeSheet(["REQUEST", "状態"])
    assert report(thin, "番組") == "missing_cols:サブタイトル"
    assert record_program(thin, "番組", 1.0, "題", "約", "本文") == "missing_cols:サブタイトル,台本全文"
    print("DERYOU_BANGUMI_SELF_TEST_OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
