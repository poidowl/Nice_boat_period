#!/usr/bin/env python3
"""関亡婆がデ量に LLM の使い道を長い独演で語らせ、日本語のゲストトークにする。

1回の流れ。短い問答の往復ではない。

  1. 関亡婆（M6 の Qwen、LAN の HTTP）が、中国語で長い独演を頼む文を書く。
  2. その文をシート「巫女」のタブ「GrokBuildはチャランポラン」に「ごー」で積む。
     デ量は Windows 側の sheet_relay がそこだけを見て中国語で返す。HTTP では呼ばない。
  3. 関亡婆が独演を、司会ロボアンカとゲストデ量が交互に話す日本語の台本にし、題を付ける。
  4. 題と台本をタブ「番組」に状態「済」で書く。放送の棚（--shelf-dir）へも書く。
  5. 次の回は、番組タブの日本語の題を関亡婆が短い簡体字に訳し、その中国語だけを
     チャランポランの REQUEST と SYSTEM に載せる。訳は work の状態ファイルに覚えておく。

画面の進捗は work/.deryou_interview_pipeline.json の stage を見る。
使う stage は asking / answering / translating / idle だけ。
interview_status.rs がそれぞれ「質問を考え中」「答えを考え中」「台本にまとめ中」「休憩中」にする。

放送に出る話者は声の定義がある二人だけ。
  司会  ロボアンカ（voices.json の genki）
  ゲスト デ量（voices.json の clear。名前のハッシュ声は使わない）
関亡婆は裏方で、台本には出ない。中国語は棚ファイルに書かない。
"""
from __future__ import annotations

import argparse
import datetime as _dt
import json
import os
import re
import subprocess
import sys
import time
import urllib.error
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from deryou_bangumi import covered_titles, record_program  # noqa: E402
from deryou_kritik import (  # noqa: E402
    DEFAULT_SHEET_ID,
    JP_KANA_RE,
    WRITER_TAG,
    SheetsClient,
    call_deryou_direct_http,
    col_letter,
    detect_cjk_hangul_leaks,
    discover_google_cred,
    fetch_google_access_token,
    has_simplified_cn_char,
    strip_think,
)

DEFAULT_TAB = "GrokBuildはチャランポラン"
DEFAULT_PROGRAM_TAB = "番組"
DEFAULT_SHEETS_API_BASE = "https://sheets.googleapis.com"
DEFAULT_KANBOUBA_URL = "http://192.168.50.185:8090/v1/chat/completions"
DEFAULT_KANBOUBA_MODEL = "mlx-community/Qwen3-30B-A3B-Instruct-2507-4bit"
KNOWN_LIVE_SHELF = "~/nukumi_mac_sozai/honmaru/Claude/library/skits"

HOST = "ロボアンカ"
GUEST = "デ量"
STATE_NAME = ".deryou_interview_pipeline.json"
BENCH_PREFIX = "interview_mono_"
# interview_status.rs が知っている stage だけを書く。
HUD_STAGES = ("idle", "asking", "answering", "translating")

MAX_JA_LINE_CHARS = 40
MAX_TITLE_CHARS = 28
MIN_LINES = 8
MAX_LINES = 24
MIN_KANA = 2
MIN_PROMPT_CHARS = 20
MIN_MONOLOGUE_CHARS = 80
MAX_MONOLOGUE_CHARS = 6000
MAX_LISTED_TITLES = 40
ANSWER_TRIES_LIMIT = 3
STAGE_STALE_SEC = 1200
REQUIRED_COLS = ("REQUEST", "状態", "SYSTEM", "答え（content）")

SYSTEM_ASK_ZH = (
    "你是深夜直播的采访者关亡婆。只输出一段中文提示，不要日语，不要假名，不要寒暄，不要解释，不要编号。"
    "这段提示要请嘉宾德量老师用中文做一次很长的独白，只讲一件事：大语言模型（LLM）还能用来做什么。"
    "提示里要称呼对方为德量老师。不要出几个短问题，不要写成一问一答，不要加「问：」。"
    "如果用户给出了已经讲过的中文节目标题，必须把标题原样写进提示，并要求德量老师从还没讲过的角度讲。"
)
SYSTEM_TITLE_ZH = (
    "你是采访者关亡婆。把用户给出的一条日语节目标题译成简短的简体中文标题。"
    "只输出一行中文。不要假名，不要日语，不要解释，不要引号，不要编号。"
)
SYSTEM_MONOLOGUE_ZH = (
    "你是嘉宾德量老师。用中文做一次很长的独白，讲大语言模型（LLM）还能用来做什么。"
    "顺着用户的提示，只讲一个角度，一口气讲透：具体怎么用、一个例子、界限在哪里。"
    "可以分很多段，尽量长。不要寒暄，不要写成一问一答，不要写日语，不要写台词格式。"
)
SYSTEM_TRANSLATE_JA = (
    "あなたは関亡婆。次の中国語の独演を、日本語のゲストトーク番組の台本に書き起こす。"
    "話者は二人だけ。司会の行は「ロボアンカ：」、ゲストの行は「デ量：」で始める。"
    "1行目は「タイトル：」、2行目は「要約：」。3行目から台本。"
    "ロボアンカが開き、一行ずつ話者を交互にし、最後はロボアンカが閉じる。"
    "8行以上24行以内。各セリフは40字以内。タイトルは28字以内。"
    "独演の中身だけを会話に分ける。新しい事実は足さない。"
    "ロボアンカの一人称は「ボク」。デ量の一人称は「私」。"
    "各行にひらがなを入れる。中国語の文字は残さない。関亡婆という名は出さない。"
    "説明も、この指示の復唱も書かない。"
)
ANGLE_NOTE = (
    "德量老师已经在嘉宾谈话节目里讲过下面这些题目。"
    "请从还没讲过的角度，用很长的独白讲大语言模型还能怎么用。"
)


def _empty_state() -> dict:
    return {
        "stage": "idle",
        "row": None,
        "since": 0.0,
        "last_done": 0.0,
        "prompt": "",
        "monologue": "",
        "covered": [],
        "title_zh": {},
        "finished_bench": "",
        "answer_tries": 0,
    }


def _load_state(path: Path) -> dict:
    base = _empty_state()
    if path.exists():
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            data = None
        if isinstance(data, dict):
            base.update({k: v for k, v in data.items() if k in base})
    if base["stage"] not in HUD_STAGES:
        base["stage"] = "idle"
        base["row"] = None
        base["prompt"] = ""
        base["monologue"] = ""
    if not isinstance(base["covered"], list):
        base["covered"] = []
    else:
        base["covered"] = [str(x).strip() for x in base["covered"] if str(x).strip()]
    base["title_zh"] = _clean_title_cache(base.get("title_zh"))
    for key in ("prompt", "monologue", "finished_bench"):
        if not isinstance(base[key], str):
            base[key] = ""
    if base["row"] is not None and not isinstance(base["row"], int):
        try:
            base["row"] = int(base["row"])
        except (TypeError, ValueError):
            base["row"] = None
    try:
        base["answer_tries"] = int(base["answer_tries"] or 0)
    except (TypeError, ValueError):
        base["answer_tries"] = 0
    try:
        base["since"] = float(base["since"] or 0.0)
        base["last_done"] = float(base["last_done"] or 0.0)
    except (TypeError, ValueError):
        base["since"] = 0.0
        base["last_done"] = 0.0
    return base


def _save_state(path: Path, state: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_suffix(".json.tmp")
    tmp.write_text(json.dumps(state, ensure_ascii=False, indent=2), encoding="utf-8")
    tmp.replace(path)


def _due(state: dict, now: float) -> bool:
    return now - float(state.get("last_done", 0.0) or 0.0) >= 0


def _state_after(state: dict, now: float, stage: str, row, prompt: str, monologue: str, tries: int | None = None) -> dict:
    return {
        "stage": stage,
        "row": row,
        "since": now,
        "last_done": state.get("last_done", 0.0),
        "prompt": prompt,
        "monologue": monologue,
        "covered": list(state.get("covered") or []),
        "title_zh": dict(state.get("title_zh") or {}),
        "finished_bench": state.get("finished_bench", ""),
        "answer_tries": state.get("answer_tries", 0) if tries is None else tries,
    }


def _header_map(sheet, tab: str) -> dict[str, int]:
    rows = sheet.get_values(f"'{tab}'!1:1")
    headers = rows[0] if rows else []
    return {str(name).strip(): idx for idx, name in enumerate(headers)}


def _build_row(hmap: dict[str, int], request_text: str, system_zh: str, now: float, bench: str) -> list[str]:
    request_text = _strip_guest_name(request_text)
    system_zh = _strip_guest_name(system_zh)
    if _has_kana(request_text) or _has_kana(system_zh):
        raise ValueError("kana_in_relay_prompt")
    row = [""] * (max(hmap.values()) + 1)
    stamp = _dt.datetime.fromtimestamp(now).strftime("%Y-%m-%d %H:%M:%S")
    values = {
        "REQUEST": request_text,
        "SYSTEM": system_zh,
        "状態": "ごー",
        "日時（JST）": stamp,
        "bench": bench,
        "書いた人": WRITER_TAG,
        "考える": "none",
        "frequency_penalty": "0.4",
    }
    for name, val in values.items():
        if name in hmap:
            row[hmap[name]] = val
    return row


def _is_safe_viewer_text(text: str, max_chars: int, min_kana: int) -> bool:
    if not text or len(text) > max_chars:
        return False
    if len(JP_KANA_RE.findall(text)) < min_kana:
        return False
    if has_simplified_cn_char(text) or detect_cjk_hangul_leaks(text):
        return False
    if any(tok in text for tok in ("亡婆", "关亡", "関亡", "deryou_zh", "recent_air", "viewer_comment", "■■")):
        return False
    if re.search(r"<\/?think|sheet_relay|qwen", text, re.IGNORECASE):
        return False
    return True


def _final_gate(text: str) -> bool:
    if not text:
        return False
    if has_simplified_cn_char(text) or detect_cjk_hangul_leaks(text):
        return False
    if any(tok in text for tok in ("亡婆", "关亡", "関亡")):
        return False
    return True


def _clean_block(raw: str) -> str:
    text = strip_think(raw or "").strip()
    text = re.sub(r"^```[a-zA-Z]*\s*", "", text)
    text = re.sub(r"\s*```$", "", text)
    lines = [ln.strip() for ln in text.splitlines() if ln.strip() and not ln.strip().startswith("```")]
    return "\n".join(lines).strip()


def _has_kana(text: str) -> bool:
    """ひらがな・カタカナ・半角カナ。中国語向けの依頼にこれが残っていたら送らない。"""
    for ch in text or "":
        o = ord(ch)
        if 0x3040 <= o <= 0x30FF or 0x31F0 <= o <= 0x31FF or 0xFF65 <= o <= 0xFF9F:
            return True
    return False


def _strip_guest_name(text: str) -> str:
    """中国語の依頼ではゲストを「德量老师」と書く。デ量はカタカナを含む。"""
    return (text or "").replace("デ量", "德量老师").replace("でりょう", "德量老师").replace("デリョウ", "德量老师")


def _looks_zh_title(text: str) -> bool:
    if not text or len(text) < 2 or len(text) > 30:
        return False
    if _has_kana(text):
        return False
    return re.search(r"[\u4e00-\u9fff]", text) is not None


def _clean_title_zh(raw: str) -> str:
    text = _clean_block(raw)
    if not text:
        return ""
    line = text.splitlines()[0].strip()
    for prefix in ("标题：", "标题:", "題：", "中文：", "中文:"):
        if line.startswith(prefix):
            line = line[len(prefix):].strip()
    line = line.strip("「」『』\"' ")
    line = re.sub(r"[。．.！!？?、，,；;：:\s]+$", "", line).strip()
    return line


def _clean_title_cache(raw) -> dict[str, str]:
    if not isinstance(raw, dict):
        return {}
    out: dict[str, str] = {}
    for key, val in raw.items():
        ja = str(key).strip()
        zh = str(val).strip()
        if ja and _looks_zh_title(zh):
            out[ja] = zh
    return out


def _translate_one_title(ja: str, ask) -> str:
    """関亡婆に1回訳させ、仮名が残ればもう1回だけ訳す。"""
    for _ in range(2):
        got = _clean_title_zh(ask(SYSTEM_TITLE_ZH, ja))
        if _looks_zh_title(got):
            return got
    return ""


def _zh_titles_for(ja_titles: list[str], cache: dict, ask) -> tuple[list[str], dict[str, str], list[str]]:
    stored = _clean_title_cache(cache)
    zh_titles: list[str] = []
    dropped: list[str] = []
    for ja in ja_titles[-MAX_LISTED_TITLES:]:
        cached = stored.get(ja, "")
        if _looks_zh_title(cached):
            zh_titles.append(cached)
            continue
        got = _translate_one_title(ja, ask)
        if got:
            stored[ja] = got
            zh_titles.append(got)
            continue
        stored.pop(ja, None)
        dropped.append(ja)
        print(f"interview: drop_title {ja}")
    return zh_titles, stored, dropped


def _ask_prompt_body(zh_titles: list[str], ask) -> str:
    user = _ask_user(zh_titles)
    for extra in ("", "\n不要假名，不要日语。"):
        body = _strip_guest_name(_clean_block(ask(SYSTEM_ASK_ZH, user + extra)))
        if _prompt_ok(body):
            return body
    return ""


def compose_relay_prompt(ja_titles: list[str], cache: dict, ask) -> tuple[str, dict[str, str], list[str]]:
    """チャランポランへ置く REQUEST。仮名が残る題は落とす。仮名が残る文は置かない。"""
    zh_titles, stored, dropped = _zh_titles_for(ja_titles, cache, ask)
    body = _ask_prompt_body(zh_titles, ask)
    if not body:
        print("interview: request_has_kana")
        return "", stored, dropped
    request = _strip_guest_name(_build_request(body, zh_titles))
    if not request or _has_kana(request) or _has_kana(SYSTEM_MONOLOGUE_ZH):
        print("interview: request_has_kana")
        return "", stored, dropped
    return request, stored, dropped


def _prompt_ok(text: str) -> bool:
    if len(text) < MIN_PROMPT_CHARS:
        return False
    if _has_kana(text):
        return False
    if not re.search(r"[\u4e00-\u9fff]", text):
        return False
    if text.count("问：") + text.count("問：") > 1:
        return False
    if not any(tok in text for tok in ("语言模型", "語言模型", "LLM", "llm")):
        return False
    return True


def _build_request(model_text: str, titles: list[str]) -> str:
    body = _clean_block(model_text)
    if not _prompt_ok(body):
        return ""
    shown = titles[-MAX_LISTED_TITLES:]
    if not shown:
        return body
    missing = [t for t in shown if t not in body]
    if missing or "还没讲过" not in body:
        body = body.rstrip() + "\n" + ANGLE_NOTE + "\n" + "\n".join(shown)
    return body


def _ask_user(titles: list[str]) -> str:
    shown = titles[-MAX_LISTED_TITLES:]
    if not shown:
        return "还没有讲过的题目。请写一段中文提示，让德量老师长篇独白大语言模型的一种用法。"
    return "已经讲过的节目标题：\n" + "\n".join(shown)


def _monologue_text(raw: str) -> str:
    lines = []
    for ln in _clean_block(raw).splitlines():
        s = ln.strip()
        if s.startswith("答") or s.startswith("问") or s.startswith("問"):
            s = s[1:].lstrip(" ：:")
        if s:
            lines.append(s)
    text = "\n".join(lines).strip()
    if len(text) > MAX_MONOLOGUE_CHARS:
        text = text[:MAX_MONOLOGUE_CHARS]
    return text


def _is_zh_monologue(text: str) -> bool:
    if len(text) < MIN_MONOLOGUE_CHARS:
        return False
    cjk = len(re.findall(r"[\u4e00-\u9fff]", text))
    kana = len(JP_KANA_RE.findall(text))
    if cjk < 40:
        return False
    if kana > max(8, int(cjk * 0.15)):
        return False
    return True


def _field(line: str, keys: tuple[str, ...]) -> str | None:
    s = line.strip()
    for key in keys:
        if s.startswith(key):
            return s[len(key):].lstrip(" ：:").strip()
    return None


def _split_speaker(line: str) -> tuple[str, str] | None:
    s = re.sub(r"^[\-\*•]+\s*", "", line.strip())
    if "：" in s:
        spk, rest = s.split("：", 1)
    elif ":" in s:
        spk, rest = s.split(":", 1)
    else:
        return None
    spk = spk.strip().strip("【】「」『』 ")
    rest = rest.strip().strip("「」")
    if not spk or not rest:
        return None
    if "デ量" in spk or spk in ("ゲスト", "客人"):
        return GUEST, rest
    if "ロボ" in spk or spk in ("司会", "ホスト", "聞き手"):
        return HOST, rest
    return None


def parse_guest_talk(raw: str) -> tuple[str, str, list[tuple[str, str]]]:
    title = ""
    summary = ""
    lines: list[tuple[str, str]] = []
    for ln in _clean_block(raw).splitlines():
        s = ln.strip()
        if not s or s.startswith("#") or s.startswith("@"):
            continue
        if not title:
            got = _field(s, ("サブタイトル", "タイトル", "題名"))
            if got is not None and not _split_speaker(s):
                title = got
                continue
        if not summary:
            got = _field(s, ("要約",))
            if got is not None and not _split_speaker(s):
                summary = got
                continue
        spoken = _split_speaker(s)
        if spoken:
            lines.append(spoken)
    if len(lines) > MAX_LINES:
        lines = lines[:MAX_LINES]
    if len(lines) >= 2 and lines[-1][0] != HOST:
        lines = lines[:-1]
    return title, summary, lines


def validate_script(title: str, summary: str, lines: list[tuple[str, str]], covered: list[str]) -> str:
    title = title.strip()
    if not _is_safe_viewer_text(title, MAX_TITLE_CHARS, MIN_KANA):
        return "bad_title"
    if title in (HOST, GUEST) or title in covered:
        return "duplicate_title"
    if summary and not _is_safe_viewer_text(summary, MAX_JA_LINE_CHARS, MIN_KANA):
        return "bad_summary"
    if len(lines) < MIN_LINES:
        return "too_short"
    if lines[0][0] != HOST or lines[-1][0] != HOST:
        return "frame"
    for i, (spk, text) in enumerate(lines):
        expect = HOST if i % 2 == 0 else GUEST
        if spk != expect:
            return "alternation"
        if not _is_safe_viewer_text(text, MAX_JA_LINE_CHARS, MIN_KANA):
            return "unsafe_line"
        if spk == HOST and ("ワシ" in text or "わしは" in text):
            return "host_persona"
        if spk == GUEST and ("ボク" in text or "ワシ" in text or "わしは" in text):
            return "guest_persona"
    blob = "\n".join([title, summary, *[text for _spk, text in lines]])
    if not _final_gate(blob):
        return "cjk"
    return ""


def format_skit(title: str, lines: list[tuple[str, str]]) -> str:
    rows = [f"@title: {title}"]
    rows.extend(f"{spk}：{text}" for spk, text in lines)
    return "\n".join(rows) + "\n"


def write_shelf_file(shelf_dir: Path, title: str, lines: list[tuple[str, str]], now: _dt.datetime) -> Path | None:
    if not lines:
        return None
    body = format_skit(title, lines)
    if not _final_gate(body):
        return None
    shelf_dir.mkdir(parents=True, exist_ok=True)
    stamp = now.strftime("%Y%m%d_%H%M%S")
    path = shelf_dir / f"interview_{stamp}.txt"
    if path.exists():
        path = shelf_dir / f"interview_{stamp}_{int(now.timestamp())}.txt"
    tmp = path.with_suffix(".txt.tmp")
    tmp.write_text(body, encoding="utf-8")
    tmp.replace(path)
    return path


def shelf_dir_from_process_command(command: str) -> str:
    """配信バイナリの引数から棚だけを取る。URL は返さない。"""
    parts = command.split()
    exe = ""
    for part in parts:
        if exe == "" and "=" in part and not part.startswith("-"):
            continue
        exe = part
        break
    if not exe.rsplit("/", 1)[-1].startswith("mini_bunshinkyoku"):
        return ""
    for i, part in enumerate(parts):
        if part in ("--shelf-dir", "--shelf") and i + 1 < len(parts):
            nxt = parts[i + 1]
            if nxt.startswith("-") or "://" in nxt:
                continue
            return nxt
    return ""


def _process_commands() -> list[str]:
    try:
        out = subprocess.check_output(
            ["ps", "-ax", "-o", "command="],
            text=True,
            stderr=subprocess.DEVNULL,
            timeout=5,
        )
    except (OSError, subprocess.SubprocessError):
        return []
    return out.splitlines()


def resolve_live_shelf(
    work_dir: str,
    env_value: str = "",
    commands: list[str] | None = None,
    known_dir: str | None = None,
    known_exists: bool | None = None,
) -> str:
    """配信が読んでいる棚。--shelf-dir、動いているプロセス、既知の庫、work/shelf の順。"""
    env_value = (env_value or "").strip()
    if env_value and "://" not in env_value:
        return env_value
    if commands is None:
        commands = _process_commands()
    for cmd in commands:
        hit = shelf_dir_from_process_command(cmd)
        if hit:
            return hit
    known = os.path.expanduser(known_dir if known_dir is not None else KNOWN_LIVE_SHELF)
    exists = os.path.isdir(known) if known_exists is None else known_exists
    if exists:
        return known
    return str(Path(work_dir) / "shelf")


def _merge_titles(remote: list[str], local: list[str]) -> list[str]:
    out: list[str] = []
    for raw in list(remote) + list(local):
        title = str(raw).strip()
        if not title or title in out:
            continue
        if not _is_safe_viewer_text(title, MAX_JA_LINE_CHARS, MIN_KANA):
            continue
        out.append(title)
    return out


def _safe_titles(state: dict, program, program_tab: str) -> list[str]:
    remote: list[str] = []
    if program is not None:
        try:
            remote = covered_titles(program, program_tab)
        except (OSError, urllib.error.URLError, ValueError, RuntimeError, KeyError):
            remote = []
    return _merge_titles(remote, list(state.get("covered") or []))


def _bench_time(bench: str) -> float:
    m = re.search(r"interview_mono_(\d+)", bench or "")
    return float(m.group(1)) if m else 0.0


def _mono_rows(sheet, tab: str, hmap: dict[str, int]) -> list[tuple[int, dict[str, str]]]:
    last = col_letter(max(hmap.values()))
    vals = sheet.get_values(f"'{tab}'!A2:{last}")
    out = []
    for offset, cells in enumerate(vals):
        rec = {name: (str(cells[i]).strip() if i < len(cells) else "") for name, i in hmap.items()}
        if str(rec.get("bench", "")).startswith(BENCH_PREFIX):
            out.append((offset + 2, rec))
    return out


def _enqueue(state, now, sheet, tab, hmap, prompt: str, tries: int, existing: int) -> dict:
    prompt = _strip_guest_name(prompt)
    if _has_kana(prompt) or _has_kana(SYSTEM_MONOLOGUE_ZH):
        print("interview: request_has_kana")
        return _state_after(state, now, "asking", None, "", "", tries)
    bench = f"{BENCH_PREFIX}{int(now)}_{existing + 1}"
    row_num = sheet.append_row(tab, _build_row(hmap, prompt, SYSTEM_MONOLOGUE_ZH, now, bench))
    return _state_after(state, now, "answering", row_num, prompt, "", tries)


def _abandon(state, now, bench: str) -> dict:
    done = _empty_state()
    done["last_done"] = now
    done["finished_bench"] = bench
    done["covered"] = list(state.get("covered") or [])
    done["title_zh"] = dict(state.get("title_zh") or {})
    return done


def _finish_episode(state, now, bench, prompt, title, summary, lines, covered, shelf_dir, program, program_tab, clock, ask=None):
    reason = validate_script(title, summary, lines, covered)
    if reason:
        return _state_after(state, now, "translating", None, prompt, state.get("monologue", "")), "translating_unsafe", None
    if summary and not _is_safe_viewer_text(summary, MAX_JA_LINE_CHARS, MIN_KANA):
        summary = ""
    body = format_skit(title, lines)
    if not _final_gate(body):
        return _state_after(state, now, "translating", None, prompt, state.get("monologue", "")), "translating_unsafe", None
    cache = dict(state.get("title_zh") or {})
    zh_title = ""
    if ask is not None and title:
        zh_list, cache, _dropped = _zh_titles_for([title], cache, ask)
        zh_title = zh_list[0] if zh_list else ""
    path = None
    if shelf_dir is not None:
        path = write_shelf_file(Path(shelf_dir), title, lines, clock)
        if path is None:
            held = _state_after(state, now, "translating", None, prompt, state.get("monologue", ""))
            held["title_zh"] = cache
            return held, "translating_unsafe", None
    record_status = "no_program_sheet"
    if program is not None:
        try:
            record_status = record_program(program, program_tab, now, title, summary, body, zh_title=zh_title)
        except (OSError, urllib.error.URLError, ValueError, RuntimeError, KeyError):
            record_status = "program_tab_error"
    done = _empty_state()
    done["last_done"] = now
    done["finished_bench"] = bench
    done["covered"] = _merge_titles(covered, [title])
    done["title_zh"] = cache
    msg = "done" if record_status == "recorded" else f"done {record_status}"
    return done, msg, path


def _translate(state, now, bench, prompt, monologue, ask, checkpoint, shelf_dir, program, program_tab, clock):
    covered = _safe_titles(state, program, program_tab)
    pending = _state_after(state, now, "translating", None, prompt, monologue, 0)
    if checkpoint:
        checkpoint(pending)
    raw = ask(SYSTEM_TRANSLATE_JA, "【中国語の独演】\n" + monologue)
    title, summary, lines = parse_guest_talk(raw)
    return _finish_episode(
        pending, now, bench, prompt, title, summary, lines, covered, shelf_dir, program, program_tab, clock, ask
    )


def _ask_and_enqueue(state, now, sheet, tab, hmap, existing, ask, checkpoint, program, program_tab):
    titles = _safe_titles(state, program, program_tab)
    pending = _state_after(state, now, "asking", None, "", "", 0)
    if checkpoint:
        checkpoint(pending)
    prompt, cache, _dropped = compose_relay_prompt(titles, state.get("title_zh") or {}, ask)
    held = dict(state)
    held["title_zh"] = cache
    if not prompt:
        empty = _state_after(held, now, "asking", None, "", "", 0)
        return empty, "asking_empty", None
    nxt = _enqueue(held, now, sheet, tab, hmap, prompt, 0, existing)
    nxt["title_zh"] = cache
    if nxt["stage"] != "answering":
        return nxt, "asking_empty", None
    return nxt, "asking_done", None


def _prompt_for_retry(prompt: str) -> str:
    cleaned = _strip_guest_name(prompt or "")
    if not cleaned or _has_kana(cleaned):
        return ""
    return cleaned


def _resume_answer(state, now, sheet, tab, hmap, row_num, rec, rows, ask, checkpoint, shelf_dir, program, program_tab, clock):
    status = rec.get("状態", "")
    bench = rec.get("bench", "")
    prompt = _prompt_for_retry(rec.get("REQUEST", "").strip() or str(state.get("prompt") or ""))
    since = _bench_time(bench) or float(state.get("since") or now)
    if status == "済":
        monologue = _monologue_text(rec.get("答え（content）", ""))
        if not _is_zh_monologue(monologue):
            tries = int(state.get("answer_tries") or 0) + 1
            if tries >= ANSWER_TRIES_LIMIT or not prompt:
                if not prompt:
                    return _ask_and_enqueue(state, now, sheet, tab, hmap, len(rows), ask, checkpoint, program, program_tab)
                return _abandon(state, now, bench), "answering_abandoned", None
            held = dict(state)
            held["answer_tries"] = tries
            held["prompt"] = prompt
            nxt = _enqueue(held, now, sheet, tab, hmap, prompt, tries, len(rows))
            if nxt["stage"] != "answering":
                return nxt, "asking_empty", None
            return nxt, "answering_not_zh", None
        return _translate(
            state, now, bench, prompt, monologue, ask, checkpoint, shelf_dir, program, program_tab, clock
        )
    if status == "エラー" or now - since >= STAGE_STALE_SEC:
        if not prompt:
            return _ask_and_enqueue(state, now, sheet, tab, hmap, len(rows), ask, checkpoint, program, program_tab)
        nxt = _enqueue(state, now, sheet, tab, hmap, prompt, int(state.get("answer_tries") or 0), len(rows))
        if nxt["stage"] != "answering":
            return nxt, "asking_empty", None
        return nxt, "answering_retry", None
    waiting = _state_after(state, since, "answering", row_num, prompt, "", state.get("answer_tries", 0))
    return waiting, f"waiting_{status or 'empty'}", None


def step(
    state: dict,
    now: float,
    relay,
    relay_tab: str,
    program,
    program_tab: str,
    due: bool,
    ask,
    shelf_dir: Path | None,
    checkpoint=None,
    clock: _dt.datetime | None = None,
) -> tuple[dict, str, Path | None]:
    clock = clock or _dt.datetime.fromtimestamp(now)
    hmap = _header_map(relay, relay_tab)
    missing = [c for c in REQUIRED_COLS if c not in hmap]
    if missing:
        return state, "missing_cols:" + ",".join(missing), None
    rows = _mono_rows(relay, relay_tab, hmap)
    if rows:
        row_num, rec = rows[-1]
        bench = rec.get("bench", "")
        if not (rec.get("状態") == "済" and bench and bench == state.get("finished_bench")):
            return _resume_answer(
                state, now, relay, relay_tab, hmap, row_num, rec, rows, ask, checkpoint, shelf_dir, program, program_tab, clock
            )
    stage = str(state.get("stage") or "")
    if stage == "asking":
        return _ask_and_enqueue(state, now, relay, relay_tab, hmap, len(rows), ask, checkpoint, program, program_tab)
    if stage == "translating" and str(state.get("monologue") or "").strip():
        return _translate(
            state,
            now,
            str(state.get("finished_bench") or f"{BENCH_PREFIX}local"),
            str(state.get("prompt") or ""),
            str(state.get("monologue") or ""),
            ask,
            checkpoint,
            shelf_dir,
            program,
            program_tab,
            clock,
        )
    if not due:
        return state, "idle", None
    return _ask_and_enqueue(state, now, relay, relay_tab, hmap, len(rows), ask, checkpoint, program, program_tab)


def _make_sheet(sheet_id: str, sa_path: str | None, api_base: str) -> SheetsClient | None:
    found = discover_google_cred(sa_path or None, allow_home_scan=True)
    if not found:
        return None
    kind, cred = found
    token = fetch_google_access_token(kind, cred)
    return SheetsClient(api_base, token, sheet_id)


def _resolve_shelf(work: Path, explicit: Path | None) -> Path:
    if explicit is not None:
        return explicit
    env = os.environ.get("MINI_SHELF_DIR", "").strip()
    if env and "://" not in env:
        return Path(env)
    return work / "shelf"


def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description="関亡婆 → デ量の独演 → 日本語ゲストトーク")
    ap.add_argument("--work", type=Path)
    ap.add_argument("--shelf-dir", type=Path, default=None)
    ap.add_argument("--tab", default=os.environ.get("MINI_INTERVIEW_TAB", DEFAULT_TAB))
    ap.add_argument("--bangumi-tab", default=os.environ.get("MINI_BANGUMI_TAB", DEFAULT_PROGRAM_TAB))
    ap.add_argument("--sheet-id", default=os.environ.get("MINI_INTERVIEW_SHEET_ID", DEFAULT_SHEET_ID))
    ap.add_argument("--sheets-api-base", default=os.environ.get("MINI_SHEETS_API_BASE", DEFAULT_SHEETS_API_BASE))
    ap.add_argument("--kanbouba-url", default=os.environ.get("MINI_KANBOUBA_URL", DEFAULT_KANBOUBA_URL))
    ap.add_argument("--kanbouba-model", default=os.environ.get("MINI_KANBOUBA_MODEL", DEFAULT_KANBOUBA_MODEL))
    ap.add_argument("--force", action="store_true")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args(argv)
    if args.self_test:
        return _self_test()
    if args.work is None:
        ap.error("--work is required unless --self-test")
    if not str(args.kanbouba_url).strip():
        print("interview: no kanbouba url", file=sys.stderr)
        return 1
    state_path = args.work / STATE_NAME
    now = time.time()
    state = _load_state(state_path)
    due = args.force or _due(state, now)
    sheet = _make_sheet(args.sheet_id, os.environ.get("MINI_GOOGLE_SA_JSON", "").strip(), args.sheets_api_base)
    if sheet is None:
        print("interview: no_google_cred", file=sys.stderr)
        return 1
    shelf = _resolve_shelf(args.work, args.shelf_dir)

    def ask(system: str, user: str) -> str:
        tokens = 1800 if system == SYSTEM_TRANSLATE_JA else 700
        return call_deryou_direct_http(
            args.kanbouba_url.strip(),
            args.kanbouba_model.strip(),
            system,
            user,
            timeout_sec=300,
            max_tokens=tokens,
        )

    def checkpoint(current: dict) -> None:
        _save_state(state_path, current)

    try:
        new_state, msg, path = step(
            state, now, sheet, args.tab, sheet, args.bangumi_tab, due, ask, shelf, checkpoint
        )
        checkpoint(new_state)
        if path:
            print(f"interview: wrote {path}")
        if msg == "done" or msg.startswith("done "):
            print(f"interview: {msg}")
            new_state, msg, path2 = step(
                new_state, now, sheet, args.tab, sheet, args.bangumi_tab, True, ask, shelf, checkpoint
            )
            checkpoint(new_state)
            if path2:
                print(f"interview: wrote {path2}")
    except (OSError, urllib.error.URLError, ValueError, RuntimeError) as exc:
        print(f"interview: {type(exc).__name__}", file=sys.stderr)
        return 1
    if msg != "idle":
        print(f"interview: {msg}")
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

    def set_cell(self, row_num: int, name: str, value: str) -> None:
        idx = self.headers.index(name)
        cells = self.rows[row_num]
        if len(cells) <= idx:
            cells.extend([""] * (idx + 1 - len(cells)))
        cells[idx] = value


def _finish(sheet, row_num: int, content: str) -> None:
    sheet.set_cell(row_num, "状態", "済")
    sheet.set_cell(row_num, "答え（content）", content)


def _sample_script(title: str = "下書きの直し方") -> str:
    pairs = [
        "今夜は言葉の模型の使い道を聞きます。",
        "私は下書きを直すときに使います。",
        "どの順番で直させるのですか。",
        "まず要点を残し、次に語尾を揃えます。",
        "人の名前はどこまで預けますか。",
        "本名は渡さず、役割だけを書きます。",
        "短いメモも同じやり方ですか。",
        "メモは箇条書きにしてから磨きます。",
        "今夜はここまでにします。また次の角度で。",
    ]
    lines = []
    for i, text in enumerate(pairs):
        spk = HOST if i % 2 == 0 else GUEST
        lines.append(f"{spk}：{text}")
    return f"タイトル：{title}\n要約：下書きを直す使い方です。\n" + "\n".join(lines)


def _playable(body: str) -> list[tuple[str, str]]:
    out = []
    for ln in body.splitlines():
        s = ln.strip()
        if not s or s.startswith("#") or s.startswith("@") or s.startswith("["):
            continue
        if "：" in s:
            spk, rest = s.split("：", 1)
        elif ":" in s:
            spk, rest = s.split(":", 1)
        else:
            continue
        spk, rest = spk.strip(), rest.strip()
        if spk == "ロボ":
            spk = HOST
        if spk and len(spk) <= 20 and rest:
            out.append((spk, rest))
    return out


def _self_test() -> int:
    assert set(HUD_STAGES) == {"idle", "asking", "answering", "translating"}
    assert _prompt_ok("请用很长的独白，讲大语言模型还能用来做什么。讲透一个用法。")
    assert not _prompt_ok("量化で精度は落ちるか。もっと具体的に教えて。")
    assert not _prompt_ok("问：一つ\n问：二つ目も大语言模型")
    mono = "大语言模型可以用来改写草稿，先保留要点，再统一语气，不要把真实姓名交给模型。" * 3
    assert _is_zh_monologue(mono), len(mono)
    assert not _is_zh_monologue("私は日本語で短く答えます。" * 5)
    assert _monologue_text("答：甲\n答：乙") == "甲\n乙"
    title, summary, lines = parse_guest_talk(_sample_script())
    assert title == "下書きの直し方" and summary.startswith("下書き")
    assert validate_script(title, summary, lines, []) == "", validate_script(title, summary, lines, [])
    assert validate_script(title, summary, lines, [title]) == "duplicate_title"
    assert validate_script("这は題", summary, lines, []) == "bad_title"
    bad_lines = list(lines)
    bad_lines[1] = (GUEST, "这は中国語の行です。")
    assert validate_script(title, summary, bad_lines, []) == "unsafe_line"
    host_only = [(HOST, "テストの行です。")] * 8
    assert validate_script(title, summary, host_only, []) == "alternation"
    washi = list(lines)
    washi[0] = (HOST, "ワシは今夜の司会をやる。")
    assert validate_script(title, summary, washi, []) == "host_persona"
    leaked = _sample_script().replace("役割だけを書きます。", "关亡婆が書いた行です。")
    t2, s2, l2 = parse_guest_talk(leaked)
    assert validate_script(t2, s2, l2, []) != ""

    cmd = "mini_bunshinkyoku --llm-url http://127.0.0.1:8090/v1/chat/completions --shelf-dir /library/skits"
    assert shelf_dir_from_process_command(cmd) == "/library/skits"
    assert shelf_dir_from_process_command("other --shelf-dir /nope") == ""
    assert shelf_dir_from_process_command(
        "./target/debug/nice_boat_period --shelf mini_bunshinkyoku/work/shelf"
    ) == ""
    url_cmd = "mini_bunshinkyoku --shelf rtmp://example.invalid/live/placeholder --shelf-dir /library/skits"
    assert shelf_dir_from_process_command(url_cmd) == "/library/skits"
    assert resolve_live_shelf("/work", " /configured/shelf ", commands=[]) == "/configured/shelf"
    assert resolve_live_shelf("/work", "", commands=[cmd], known_exists=True) == "/library/skits"
    assert resolve_live_shelf("/work", "", commands=["other"], known_dir="/known/skits", known_exists=True) == "/known/skits"
    assert resolve_live_shelf("/work", "", commands=[], known_exists=False) == str(Path("/work") / "shelf")
    assert "://" not in resolve_live_shelf("/work", "http://example.invalid/secret", commands=[], known_exists=False)

    assert not _has_kana(SYSTEM_MONOLOGUE_ZH)
    assert not _has_kana(SYSTEM_ASK_ZH)
    assert not _has_kana(SYSTEM_TITLE_ZH)
    assert not _has_kana(ANGLE_NOTE)
    assert "德量老师" in SYSTEM_MONOLOGUE_ZH
    assert "得量老师" not in SYSTEM_MONOLOGUE_ZH
    assert "デ量" not in SYSTEM_MONOLOGUE_ZH
    assert _has_kana("デ量")
    assert _has_kana("組織の記憶を語る")
    assert _has_kana("\uFF76\uFF80")
    assert not _has_kana("修改草稿")
    assert not _has_kana("德量老师")
    assert _strip_guest_name("你是嘉宾デ量") == "你是嘉宾德量老师"

    title_tries = {"n": 0}

    def title_then_prompt(system: str, user: str) -> str:
        if system == SYSTEM_TITLE_ZH:
            title_tries["n"] += 1
            if title_tries["n"] == 1:
                return "下書きの直し"
            return "修改草稿"
        if system == SYSTEM_ASK_ZH:
            assert not _has_kana(user)
            assert "修改草稿" in user
            return "请用很长的独白，讲大语言模型还能用来做什么。讲透一个用法。"
        raise AssertionError(system[:24])

    req, cache, dropped = compose_relay_prompt(["下書きの直し方"], {}, title_then_prompt)
    assert dropped == [] and title_tries["n"] == 2, (dropped, title_tries)
    assert "修改草稿" in req and "下書き" not in req and not _has_kana(req)
    assert cache["下書きの直し方"] == "修改草稿"

    def always_kana(system: str, user: str) -> str:
        if system == SYSTEM_TITLE_ZH:
            return "隠性知識のデジタル化"
        if system == SYSTEM_ASK_ZH:
            assert "デジタル" not in user
            return "请用很长的独白，讲大语言模型还能用来做什么。讲透一个用法。"
        raise AssertionError(system[:24])

    import io
    from contextlib import redirect_stdout
    buf = io.StringIO()
    with redirect_stdout(buf):
        req, cache, dropped = compose_relay_prompt(["隠性知識のデジタル化"], {}, always_kana)
    assert dropped == ["隠性知識のデジタル化"]
    assert "デジタル" not in req and "隠性" not in req and not _has_kana(req)
    assert "语言模型" in req
    assert "interview: drop_title 隠性知識のデジタル化" in buf.getvalue()

    def echo_kana(system: str, user: str) -> str:
        if system == SYSTEM_TITLE_ZH:
            return "组织记忆"
        if system == SYSTEM_ASK_ZH:
            return "请讲組織の記憶，用很长的独白讲大语言模型的用法。"
        raise AssertionError(system[:24])

    buf = io.StringIO()
    with redirect_stdout(buf):
        req, cache, dropped = compose_relay_prompt(["組織の記憶を語る"], {}, echo_kana)
    assert req == "" and dropped == []
    assert "interview: request_has_kana" in buf.getvalue()

    cached_calls = {"n": 0}

    def cached_ask(system: str, user: str) -> str:
        cached_calls["n"] += 1
        if system == SYSTEM_TITLE_ZH:
            raise AssertionError("cached title was translated again")
        assert "修改草稿" in user and not _has_kana(user)
        return "请用很长的独白，讲大语言模型还能用来做什么。讲透一个用法。"

    req, cache, dropped = compose_relay_prompt(["下書きの直し方"], {"下書きの直し方": "修改草稿"}, cached_ask)
    assert cached_calls["n"] == 1 and dropped == [] and "修改草稿" in req and not _has_kana(req)

    relay_headers = ["REQUEST", "日時（JST）", "bench", "書いた人", "状態", "SYSTEM", "答え（content）", "考える", "frequency_penalty"]
    from deryou_bangumi import HEADERS

    program_headers = list(HEADERS)
    ph = {name: i for i, name in enumerate(program_headers)}
    relay = _FakeSheet(relay_headers)
    program = _FakeSheet(program_headers)
    rh = {name: i for i, name in enumerate(relay_headers)}
    now = 10_000.0
    calls = {"n": 0}
    stages: list[str] = []

    def ask(system: str, user: str) -> str:
        calls["n"] += 1
        if system == SYSTEM_TITLE_ZH:
            return "修改草稿"
        if system == SYSTEM_ASK_ZH:
            assert not _has_kana(user)
            return "请用很长的独白，讲大语言模型还能用来做什么。从一个具体的用法讲透，不要分成几个短问题。"
        if system == SYSTEM_TRANSLATE_JA:
            assert "大语言" in user
            assert "语" in user
            return _sample_script()
        raise AssertionError(system[:24])

    def checkpoint(current: dict) -> None:
        assert current["stage"] in HUD_STAGES
        stages.append(current["stage"])

    import tempfile

    with tempfile.TemporaryDirectory() as td:
        shelf = Path(td) / "skits"
        work_shelf = Path(td) / "work" / "shelf"
        state, msg, path = step(_empty_state(), now, relay, "タブ", program, "番組", True, ask, shelf, checkpoint)
        assert msg == "asking_done" and path is None and state["stage"] == "answering", msg
        assert relay.rows[2][rh["状態"]] == "ごー"
        assert relay.rows[2][rh["SYSTEM"]] == SYSTEM_MONOLOGUE_ZH
        assert "答：" not in relay.rows[2][rh["SYSTEM"]]
        assert "独白" in relay.rows[2][rh["SYSTEM"]]
        assert "大语言模型" in relay.rows[2][rh["REQUEST"]]
        assert "还没讲过" not in relay.rows[2][rh["REQUEST"]]
        assert "下書き" not in relay.rows[2][rh["REQUEST"]]
        assert relay.rows[2][rh["bench"]].startswith(BENCH_PREFIX)
        assert not work_shelf.exists()

        state, msg, path = step(state, now + 5, relay, "タブ", program, "番組", True, ask, shelf, checkpoint)
        assert msg == "waiting_ごー" and state["stage"] == "answering" and path is None

        _finish(relay, 2, mono)
        state, msg, path = step(
            state,
            now + 20,
            relay,
            "タブ",
            program,
            "番組",
            True,
            ask,
            shelf,
            checkpoint,
            clock=_dt.datetime(2026, 12, 4, 0, 42, 0),
        )
        assert msg == "done" and path is not None, msg
        assert state["stage"] == "idle"
        assert state["covered"] == ["下書きの直し方"]
        assert state["title_zh"].get("下書きの直し方") == "修改草稿"
        assert state["finished_bench"] == relay.rows[2][rh["bench"]]
        body = path.read_text(encoding="utf-8")
        assert path.parent == shelf
        assert body.startswith("@title: 下書きの直し方\n")
        assert "语" not in body and "这" not in body and "亡婆" not in body
        assert _final_gate(body)
        spoken = _playable(body)
        assert [spk for spk, _text in spoken] == [HOST, GUEST] * 4 + [HOST]
        assert spoken[0][0] == HOST and spoken[-1][0] == HOST
        assert all(len(text) <= MAX_JA_LINE_CHARS for _spk, text in spoken)
        assert program.rows[2][ph["状態"]] == "済"
        assert program.rows[2][ph["サブタイトル"]] == "下書きの直し方"
        assert program.rows[2][ph["台本全文"]] == body
        assert program.rows[2][ph["REQUEST"]] == ""
        assert not work_shelf.exists()

        state, msg, path = step(state, now + 30, relay, "タブ", program, "番組", True, ask, shelf, checkpoint)
        assert msg == "asking_done" and state["stage"] == "answering" and state["row"] == 3
        assert "下書き" not in relay.rows[3][rh["REQUEST"]]
        assert "修改草稿" in relay.rows[3][rh["REQUEST"]]
        assert "还没讲过" in relay.rows[3][rh["REQUEST"]]
        assert not _has_kana(relay.rows[3][rh["REQUEST"]])
        assert "德量老师" in relay.rows[3][rh["REQUEST"]]
        assert "得量老师" not in relay.rows[3][rh["REQUEST"]]
        assert not _has_kana(relay.rows[3][rh["SYSTEM"]])
        assert "德量老师" in relay.rows[3][rh["SYSTEM"]]
        assert "得量老师" not in relay.rows[3][rh["SYSTEM"]]
        assert "デ量" not in relay.rows[3][rh["SYSTEM"]]
        assert relay.rows[3][rh["SYSTEM"]] == SYSTEM_MONOLOGUE_ZH
        assert stages == ["asking", "translating", "asking"]

    bad_relay = _FakeSheet(relay_headers)
    bad_program = _FakeSheet(program_headers)
    bad_relay.rows[2] = _build_row(rh, "请讲大语言模型", SYSTEM_MONOLOGUE_ZH, now, f"{BENCH_PREFIX}{int(now)}_1")
    bad_relay.next_row = 3
    _finish(bad_relay, 2, mono)

    def leaky(system: str, user: str) -> str:
        return "タイトル：这は駄目\n要約：駄目です。\nロボアンカ：这は中文の行です。\n"

    with tempfile.TemporaryDirectory() as td:
        shelf = Path(td) / "skits"
        state, msg, path = step(_empty_state(), now + 40, bad_relay, "タブ", bad_program, "番組", False, leaky, shelf)
        assert msg == "translating_unsafe" and path is None and state["stage"] == "translating"
        assert not shelf.exists()
        assert bad_program.next_row == 2

        def good(system: str, user: str) -> str:
            if system == SYSTEM_TITLE_ZH:
                return "打磨笔记"
            return _sample_script("メモの磨き方")

        state, msg, path = step(state, now + 50, bad_relay, "タブ", bad_program, "番組", False, good, shelf)
        assert msg == "done" and path is not None
        assert "这" not in path.read_text(encoding="utf-8")
        assert bad_program.rows[2][ph["サブタイトル"]] == "メモの磨き方"

    legacy = _FakeSheet(relay_headers)
    legacy.rows[2] = _build_row(rh, "请讲大语言模型", SYSTEM_MONOLOGUE_ZH, now, f"interview_answering_1_{int(now)}")
    legacy.set_cell(2, "REQUEST", "问：古い短い質問")
    legacy.next_row = 3
    state, msg, path = step(_empty_state(), now + 5, legacy, "タブ", _FakeSheet(program_headers), "番組", False, ask, None)
    assert msg == "idle" and legacy.next_row == 3, msg
    state, msg, path = step(_empty_state(), now + 6, legacy, "タブ", _FakeSheet(program_headers), "番組", True, ask, None)
    assert msg == "asking_done", msg
    assert legacy.rows[state["row"]][rh["bench"]].startswith(BENCH_PREFIX)
    assert legacy.rows[2][rh["状態"]] == "ごー"
    assert legacy.rows[2][rh["bench"]].startswith("interview_answering_")

    short = _FakeSheet(relay_headers)
    short.rows[2] = _build_row(rh, "请讲大语言模型的用法，要很长的独白。", SYSTEM_MONOLOGUE_ZH, now, f"{BENCH_PREFIX}{int(now)}_1")
    short.next_row = 3
    _finish(short, 2, "答：太短")
    state = _empty_state()
    state, msg, path = step(state, now + 70, short, "タブ", None, "番組", False, ask, None)
    assert msg == "answering_not_zh" and state["answer_tries"] == 1 and state["row"] == 3
    _finish(short, 3, "还是太短")
    state, msg, path = step(state, now + 80, short, "タブ", None, "番組", False, ask, None)
    assert msg == "answering_not_zh" and state["answer_tries"] == 2
    _finish(short, state["row"], "依旧太短")
    state, msg, path = step(state, now + 90, short, "タブ", None, "番組", False, ask, None)
    assert msg == "answering_abandoned" and state["stage"] == "idle"
    assert state["finished_bench"].startswith(BENCH_PREFIX)

    stale = _FakeSheet(relay_headers)
    stale.rows[2] = _build_row(rh, "请用独白讲大语言模型。", SYSTEM_MONOLOGUE_ZH, now, f"{BENCH_PREFIX}{int(now)}_1")
    stale.next_row = 3
    state, msg, path = step(_empty_state(), now + STAGE_STALE_SEC + 1, stale, "タブ", None, "番組", False, ask, None)
    assert msg == "answering_retry" and state["row"] == 3
    assert stale.rows[3][rh["REQUEST"]] == stale.rows[2][rh["REQUEST"]]

    loaded = _load_state(Path("/no/such/interview-state.json"))
    assert loaded["stage"] == "idle"

    with tempfile.TemporaryDirectory() as td:
        sp = Path(td) / "state.json"
        _save_state(sp, {"stage": "answering_3", "row": 9, "transcript": ["问：古い"], "last_done": 4.0, "covered": ["残す題"]})
        loaded = _load_state(sp)
        assert loaded["stage"] == "idle" and loaded["row"] is None
        assert loaded["covered"] == ["残す題"] and loaded["last_done"] == 4.0
        assert "transcript" not in loaded
        assert write_shelf_file(Path(td) / "shelf", "題", [], _dt.datetime.now()) is None

    print("DERYOU_INTERVIEW_SELF_TEST_OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
