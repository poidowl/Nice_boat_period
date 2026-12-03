#!/usr/bin/env python3
"""Closed-loop PDCA broadcast telemetry -> デ量 (Chinese critique) -> 关亡婆 actuator for mini_bunshinkyoku.

Architecture (zero new daemons; driven by existing `auto_sync_minimal.sh` 120s launchd tick):
1. CHECK: Reads `work/air_log.jsonl` (up to 256KB tail, backward-compatible across v1 5-field & v2 lines),
   partitions post-critique utterances by `kritik_id`/`deryou_row` (with `ts > activated_air_ts` fallback),
   filters `honmaru/tmp/yt_inbox.json` by `ts >= window_start_ts`, checks `巫女` `'体の今'!C2` staleness
   (`> 7200s -> 参考・古い計測`), computes quantitative window metrics + calibrated `0..100` `quality_score`,
   and evaluates before-vs-after PDCA delta (`IMPROVED` / `HELD` / `REGRESSED`).
2. PLAN: Builds conditional `SYSTEM` (`beep_policy`: `suppress` / `normal` / `encourage_once`) and compact
   `REQUEST` (`<= 1,800` total chars for `Strata` 8k ctx) including full `prev_deryou_zh[:360]`,
   `【前回PDCA答え合わせ】`, and `【新お題】` tag instruction; yields (`sheet_busy_yield`) whenever any row in
   `巫女` `'Untitled'` has `状態` in `("ごー", "送信中")`.
3. ACT: Sanitizes `<think>`, `q2_0` script-mixing (`ぬく미->ぬくみ`, `ロボアン卡->ロボアンカ`), and stray Hangul,
   validates Japanese `【新お題】` into `fresh_topic_ja`, applies deterministic auto-dampening on `REGRESSED`,
   and writes `work/deryou_zh.txt` -> `work/deryou_zh.json` (v2) -> `work/deryou_state.json` (v2) atomically.
"""

from __future__ import annotations

import sys

sys.dont_write_bytecode = True

import argparse
import base64
import collections
import datetime
import hashlib
import json
import math
import os
import re
import statistics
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
KARADA_STALE_SEC = 7200     # 2 hours max age before marking YouTube stats stale
DEFAULT_TTL_SEC = 2400      # 40 minutes directive TTL
MAX_PROMPT_CHARS = 1800     # Hard ceiling on len(SYSTEM) + len(REQUEST) for Strata 8k context
HTTP_TIMEOUT_SEC = 12
WRITER_TAG = "mini_bunshinkyoku"
STATE_HISTORY_MAX = 12
MIN_PDCA_POST_N = 4

JST = datetime.timezone(datetime.timedelta(hours=9))

CANONICAL_BEEP_WORDS: tuple[str, ...] = ("落とし前", "シノギ", "カチコミ", "スジを通す")
SAFE_PERSONA_TOKENS: frozenset[str] = frozenset(
    {
        "ワシ",
        "ワシは",
        "ワシが",
        "ワシの",
        "ワシも",
        "ワシら",
        "お前",
        "ぬくみ",
        "ロボ",
        "ロボアンカ",
        "やで",
        "じゃ",
        "なのだ",
    }
)

# 11 JIS X 0208-safe Simplified Chinese radical ranges (0 collisions with Japanese JIS Kanji;
# stops 页 at U+98A7 before 風 U+98A8 and 风 at U+98DA before 飛 U+98DB).
SIMPLIFIED_CN_RANGES: tuple[tuple[int, int], ...] = (
    (0x8BA0, 0x8C36),  # 讠
    (0x7E9F, 0x7F35),  # 纟
    (0x9485, 0x9576),  # 钅
    (0x9963, 0x9995),  # 饣
    (0x95E8, 0x961B),  # 门
    (0x8D1D, 0x8D63),  # 贝
    (0x8F66, 0x8F9A),  # 车
    (0x9875, 0x98A7),  # 页 (stops before U+98A8 風)
    (0x98CE, 0x98DA),  # 风 (stops before U+98DB 飛)
    (0x9A6C, 0x9AA7),  # 马
    (0x9E1F, 0x9E74),  # 鸟
)

# Every character below is verified non-encodable in JIS X 0208 (`iso2022_jp`),
# excluding Japanese Joyo/JIS characters such as 没, 着, 聴/听, 気/气, 個/个, 遥, 迹, 那.
SIMPLIFIED_CN_CHARS: frozenset[str] = frozenset(
    "这们吗呢么为发现样时东车马鸟剧节电视买卖开关应觉导众观欢还进师对过飞实"
    "态产总务报严仅层习乡书亏亲亿仪优伙伤伦伪迟选适连逻遗邓郑邻酶酿衅张势长哪吧咱谁啥"
)

SIMP_RADICAL_AND_CHAR_RE = re.compile(
    "["
    "\u8BA0-\u8C36"
    "\u7E9F-\u7F35"
    "\u9485-\u9576"
    "\u9963-\u9995"
    "\u95E8-\u961B"
    "\u8D1D-\u8D63"
    "\u8F66-\u8F9A"
    "\u9875-\u98A7"
    "\u98CE-\u98DA"
    "\u9A6C-\u9AA7"
    "\u9E1F-\u9E74"
    + "".join(sorted(SIMPLIFIED_CN_CHARS))
    + "]"
)

# Shared-CJK disyllabic/polysyllabic Mandarin words (excludes Japanese broadcast terms like 消音).
MANDARIN_SHARED_WORDS: tuple[str, ...] = (
    "酸奶",
    "冰箱",
    "保质期",
    "过期",
    "台词",
    "反转",
    "拆台",
    "虚张声势",
    "独白",
    "为什么",
    "没有",
    "没法",
    "没事",
    "没用",
    "这个",
    "那个",
    "什么",
    "怎么",
    "因为",
    "所以",
    "已经",
    "虽然",
    "数据",
    "套路",
    "切入点",
    "批注",
    "导演",
    "话轮",
    "哔声",
    "本轮",
    "悖论",
    "观众",
    "听众",
    "关亡婆",
    "红笔批注",
)
SHARED_MANDARIN_WORDS = MANDARIN_SHARED_WORDS

HANGUL_RE = re.compile(r"[\uAC00-\uD7AF\u1100-\u11FF\u3130-\u318F\uA960-\uA97F\uD7B0-\uD7FF]")
JP_KANA_RE = re.compile(r"[\u3041-\u3096\u30A1-\u30FA]")
PROMPT_TAG_LEAK_RE = re.compile(r"(?:deryou_zh|recent_air|viewer_comment)", re.IGNORECASE)

# Strips ■■■, 伏字, whitespace, ellipses, Japanese/ASCII punctuation & brackets, preserving Katakana ー (U+30FC)
NORM_3GRAM_STRIP_RE = re.compile(
    r"(?:■+|伏字|[\s\u3000…‥・。、！？!?,.:;：；「」『』（）()\[\]【】〈〉《》\"'”’“‘〜～\-—_]+)"
)
CLEAN_CLAUSE_SPLIT_RE = re.compile(r"(?:■+|[…‥。、！？!?,.:;：；\s\u3000「」『』（）()\[\]【】]+)")
TEMPLATE_OPENERS_RE = re.compile(r"(?:ワシ[がのは][「『]|おぬしの[「『]?|データ上、)")

NUKUMI_DRIFT_RE = re.compile(r"(?:おぬし|貴様|拙者)")
ROBO_PEE_PREFIX_RE = re.compile(r"^[…‥・\s\u3000「『（(]*ピー(?:[。！!？?…‥・、,\s\u3000]|$)")

TOPIC_LINE_RE = re.compile(
    r"^[\s\-\*•\d\.、）\)]*(?:【|\[\[?|［)\s*新(?:お[題题]|話題|话题)\s*(?:】|\]\]?|］)\s*[:：\-—]?\s*(.+?)\s*$"
)
INLINE_TOPIC_RE = re.compile(
    r"(?:【|\[\[?|［)\s*新(?:お[題题]|話題|话题)\s*(?:】|\]\]?|］)\s*[:：\-—]?\s*([^\n]+?)\s*$"
)
STAGE_LINE_RE = re.compile(
    r"^[\s\-\*•\d\.、）\)]*(?:【|\[\[?|［)\s*新(?:絵面|画面|绘面|舞台)\s*(?:】|\]\]?|］)\s*[:：\-—]?\s*(.+?)\s*$"
)
INLINE_STAGE_RE = re.compile(
    r"(?:【|\[\[?|［)\s*新(?:絵面|画面|绘面|舞台)\s*(?:】|\]\]?|］)\s*[:：\-—]?\s*([^\n]+?)\s*$"
)
EXP_LINE_RE = re.compile(
    r"^[\s\-\*•\d\.、）\)]*(?:【|\[\[?|［)\s*(?:実験|实验|一手)\s*(?:】|\]\]?|］)\s*[:：\-—]?\s*(.+?)\s*$"
)
INLINE_EXP_RE = re.compile(
    r"(?:【|\[\[?|［)\s*(?:実験|实验|一手)\s*(?:】|\]\]?|］)\s*[:：\-—]?\s*([^\n]+?)\s*$"
)

_DIRECT_OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def ensure_tmpdir() -> str | None:
    raw = os.environ.get("TMPDIR", "").strip()
    if not raw:
        return None
    p = Path(raw).expanduser()
    p.mkdir(parents=True, exist_ok=True)
    try:
        os.chmod(p, 0o700)
    except OSError:
        pass
    return str(p)


def is_loopback_url(url: str | None) -> bool:
    if not url:
        return False
    try:
        host = (urllib.parse.urlparse(url).hostname or "").lower()
    except ValueError:
        return False
    return host in ("127.0.0.1", "localhost", "::1")


def _urlopen(req: urllib.request.Request, timeout: float):
    if is_loopback_url(req.full_url):
        return _DIRECT_OPENER.open(req, timeout=timeout)
    return urllib.request.urlopen(req, timeout=timeout)


def b64url(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")


def col_letter(idx_0: int) -> str:
    n = idx_0 + 1
    chars: list[str] = []
    while n > 0:
        n, rem = divmod(n - 1, 26)
        chars.append(chr(ord("A") + rem))
    return "".join(reversed(chars))


def write_atomic(path: Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(f".{path.name}.tmp.{os.getpid()}.{time.time_ns()}")
    try:
        tmp.write_text(content, encoding="utf-8")
        os.replace(tmp, path)
    except Exception:
        try:
            tmp.unlink(missing_ok=True)
        except OSError:
            pass
        raise


def load_json_safe(path: Path) -> dict:
    if not path.is_file():
        return {}
    try:
        obj = json.loads(path.read_text(encoding="utf-8"))
        return obj if isinstance(obj, dict) else {}
    except (OSError, UnicodeDecodeError, json.JSONDecodeError):
        return {}


def read_tail_jsonl(path: Path, max_bytes: int = 262144) -> list[dict]:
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


# ---------------------------------------------------------------------------
# F5: Script Sanitizer & Validated Japanese Topic Extractor
# ---------------------------------------------------------------------------


def strip_think(text: str) -> str:
    if not text:
        return ""
    cleaned = re.sub(r"<think\b[^>]*>.*?</think\s*>", "", text, flags=re.IGNORECASE | re.DOTALL)
    cleaned = re.sub(r"<think\b[^>]*>.*\Z", "", cleaned, flags=re.IGNORECASE | re.DOTALL)
    if re.search(r"</think\s*>", cleaned, flags=re.IGNORECASE):
        parts = re.split(r"</think\s*>", cleaned, flags=re.IGNORECASE)
        tail = parts[-1].strip()
        cleaned = tail if tail else "".join(parts).strip()
    return cleaned.strip()


def has_simplified_cn_char(text: str) -> bool:
    for ch in text:
        cp = ord(ch)
        if ch in SIMPLIFIED_CN_CHARS or any(lo <= cp <= hi for lo, hi in SIMPLIFIED_CN_RANGES):
            return True
    return False


def normalize_q2_glitches(text: str) -> str:
    if not text:
        return ""
    s = re.sub(r"[\u200b-\u200f\ufeff]", "", text)
    # Normalize q2_0 cast-name script mixing BEFORE stripping stray Hangul
    s = (
        s.replace("ぬく미", "ぬくみ")
        .replace("ヌク미", "ぬくみ")
        .replace("ぬ구미", "ぬくみ")
        .replace("ロボアン卡", "ロボアンカ")
        .replace("ロボアン카", "ロボアンカ")
        .replace("ロボアン力", "ロボアンカ")
        .replace("ロボアンヵ", "ロボアンカ")
    )
    return HANGUL_RE.sub("", s)


def _clean_topic_candidate(raw: str) -> str:
    cand = raw.strip()
    pairs = (
        ("「", "」"),
        ("『", "』"),
        ("“", "”"),
        ('"', '"'),
        ("'", "'"),
        ("<", ">"),
        ("＜", "＞"),
        ("（", "）"),
        ("(", ")"),
        ("【", "】"),
        ("[", "]"),
    )
    for _ in range(4):
        prev = cand
        cand = re.sub(r"^[\*`\s]+|[\*`\s]+$", "", cand)
        cand = re.sub(r"[。．.！!？?、，；;…]+$", "", cand).strip()
        for op, cl in pairs:
            if len(cand) >= 2 and cand.startswith(op) and cand.endswith(cl):
                cand = cand[len(op) : -len(cl)].strip()
        if cand == prev:
            break
    m_paren = re.match(r"^(.+?)\s*[（\(]([^）\)]+)[）\)]\s*$", cand)
    if m_paren:
        inner = m_paren.group(2)
        if has_simplified_cn_char(inner) or any(w in inner for w in MANDARIN_SHARED_WORDS):
            cand = m_paren.group(1).strip()
    cand = re.sub(r"^[「『“\"'＜<（\(]+|[」』”\"'＞>）\)]+$", "", cand).strip()
    cand = re.sub(r"[。．.！!？?、，；;…]+$", "", cand)
    return re.sub(r"\s+", " ", cand).strip()


def is_valid_japanese_topic(topic: str) -> bool:
    if not topic or len(topic) < 2 or len(topic) > 36:
        return False
    low = topic.lower()
    if any(tok in low for tok in ("<think", "</think", "deryou_zh", "recent_air", "viewer_comment", "■■■")):
        return False
    if any(ph in topic for ph in ("字以内", "具体的な日本語お題", "日本語お題", "新お題", "新お题")):
        return False
    if HANGUL_RE.search(topic) or not JP_KANA_RE.search(topic):
        return False
    if has_simplified_cn_char(topic) or any(w in topic for w in MANDARIN_SHARED_WORDS):
        return False
    return True


def is_valid_japanese_guest(name: str) -> bool:
    if not name or len(name) < 2 or len(name) > 10:
        return False
    low = name.lower()
    if low in ("none", "null", "auto") or name in ("なし", "無し", "不要", "ぬくみ", "ロボ", "ロボアンカ", "局"):
        return False
    if any(ph in name for ph in ("新キャラ", "キャラ名", "字以内", "日本語", "落とし前", "シノギ", "カチコミ", "スジを通", "筋を通", "■")):
        return False
    if re.search(r"[A-Za-z=;:/\|]", name):
        return False
    if HANGUL_RE.search(name) or not re.search(r"[\u3041-\u3096\u30A1-\u30FA\u4E00-\u9FFF]", name):
        return False
    if has_simplified_cn_char(name) or any(w in name for w in MANDARIN_SHARED_WORDS):
        return False
    return True


_THEME_ALIASES: dict[str, str] = {
    "kotatsu": "kotatsu", "こたつ": "kotatsu", "暖炉": "kotatsu",
    "cyber": "cyber", "data": "cyber", "サイバー": "cyber", "電脳": "cyber",
    "ninkyo": "ninkyo", "crimson": "ninkyo", "任侠": "ninkyo", "熱血": "ninkyo",
    "breeze": "breeze", "night": "breeze", "夜風": "breeze", "静寂": "breeze",
}
_BLOCKING_ALIASES: dict[str, str] = {
    "std": "std", "standard": "std", "通常": "std",
    "close": "close", "duel": "close", "zoom": "close", "寄り": "close", "ドアップ": "close", "詰め寄り": "close",
    "wide": "wide", "far": "wide", "drift": "wide", "引き": "wide", "遠景": "wide",
    "swap": "swap", "flip": "swap", "交代": "swap", "入れ替え": "swap", "逆": "swap",
}
_MOOD_ALIASES: dict[str, str] = {
    "calm": "calm", "data": "data", "cold": "data",
    "sleepy": "sleepy", "sink": "sleepy", "hype": "hype", "jump": "hype", "rage": "rage",
}
_PROP_ALIASES: dict[str, str] = {
    "none": "none", "なし": "none",
    "pudding": "pudding", "プリン": "pudding",
    "stove": "stove", "ストーブ": "stove",
    "oden": "oden", "おでん": "oden",
    "tea": "tea", "お茶": "tea",
    "watt": "watt", "meter": "watt", "電力": "watt",
}
_GENE_SHAPES = ("round", "chip", "plug", "spirit")
_GENE_PALETTES = ("amber", "emerald", "violet", "rose", "cyan")
_GENE_CRESTS = ("prongs", "halo", "pins", "ribbon")


def _normalize_gene_spec(raw_gene: str, guest_name: str) -> str:
    shape = ""
    palette = ""
    crest = ""
    for tok in re.split(r"[\-_/:,\s]+", str(raw_gene or "").strip().lower()):
        if tok in _GENE_SHAPES:
            shape = tok
        elif tok == "diamond":
            shape = "spirit"
        elif tok in _GENE_PALETTES:
            palette = tok
        elif tok == "gold":
            palette = "amber"
        elif tok == "green":
            palette = "emerald"
        elif tok == "purple":
            palette = "violet"
        elif tok == "pink":
            palette = "rose"
        elif tok == "blue":
            palette = "cyan"
        elif tok in _GENE_CRESTS:
            crest = tok
    if not (shape or palette or crest) and not guest_name:
        return ""
    h = sum((i + 1) * ord(ch) for i, ch in enumerate(guest_name or "guest"))
    if not shape:
        shape = _GENE_SHAPES[h % len(_GENE_SHAPES)]
    if not palette:
        palette = _GENE_PALETTES[(h >> 3) % len(_GENE_PALETTES)]
    if not crest:
        crest = _GENE_CRESTS[(h >> 6) % len(_GENE_CRESTS)]
    return f"{shape}-{palette}-{crest}"


_STANCE_ALIASES: dict[str, str] = {
    "break": "break", "崩し": "break", "崩す": "break", "裏切り": "break", "変更": "break",
    "tendon": "tendon", "天丼": "tendon", "温存": "tendon", "維持": "tendon",
    "hold": "hold", "様子見": "hold", "据え置き": "hold",
}
_SUKI_KEYWORDS = (
    "今の好き",
    "いまの好き",
    "今のすき",
    "いまのすき",
    "今のええ",
    "いまのええ",
    "今のオモロイ",
    "今の最高",
    "ナイス天丼",
)


def is_suki_comment(text: str) -> bool:
    t = str(text or "").strip()
    return any(kw in t for kw in _SUKI_KEYWORDS)


def extract_stage_plan(
    raw_text: str,
    window: list[dict] | None = None,
    active_cycle: dict | None = None,
    now_ts: int = 0,
    row: int = 0,
    kritik_id: str = "",
    ttl_sec: int = 2400,
) -> dict:
    """Extracts `デ量`'s `【実験】` 1-move hypothesis & `【新絵面】` plan WITHOUT blind mechanical rotation (preserves 天丼!)."""
    s = normalize_q2_glitches(strip_think(raw_text))
    stage_lines: list[str] = []
    exp_lines: list[str] = []
    for raw_line in s.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        m_ex = EXP_LINE_RE.match(line)
        if m_ex:
            exp_lines.append(m_ex.group(1))
            continue
        m_ex_in = INLINE_EXP_RE.search(line)
        if m_ex_in:
            exp_lines.append(m_ex_in.group(1))
        m_st = STAGE_LINE_RE.match(line)
        if m_st:
            stage_lines.append(m_st.group(1))
            continue
        m_in = INLINE_STAGE_RE.search(line)
        if m_in:
            stage_lines.append(m_in.group(1))

    stance = ""
    move_desc = ""
    theme = ""
    blocking = ""
    accent_line = 0
    accent_blocking = ""
    mood = ""
    prop = ""
    guest_name = ""
    raw_gene = ""

    def _parse_accent(val_str: str) -> tuple[int, str]:
        m_acc = re.match(r"^\s*([1-8])\s*[:：\-=]\s*(.+?)\s*$", val_str)
        if m_acc:
            ln = int(m_acc.group(1))
            ab = _BLOCKING_ALIASES.get(m_acc.group(2).lower(), _BLOCKING_ALIASES.get(m_acc.group(2), ""))
            if ab:
                return ln, ab
        return 0, ""

    if exp_lines:
        espec = exp_lines[-1]
        for seg in re.split(r"[;；/｜|]+", espec):
            seg = seg.strip()
            if not seg:
                continue
            if "=" in seg or ":" in seg or "：" in seg:
                k, v = re.split(r"[=:：]", seg, maxsplit=1)
                kl = k.strip().lower()
                vc = _clean_topic_candidate(v)
                vl = vc.lower()
                if kl in ("stance", "方針", "判断", "型"):
                    stance = _STANCE_ALIASES.get(vl, _STANCE_ALIASES.get(vc, stance))
                elif kl in ("move", "一手", "狙い", "実験", "实验"):
                    move_desc = _trunc_clean(vc, 48)
                elif kl in ("accent", "変化位置"):
                    al, ab = _parse_accent(vc)
                    if al > 0:
                        accent_line, accent_blocking = al, ab
            else:
                vc = _clean_topic_candidate(seg)
                if vc.lower() in _STANCE_ALIASES and not stance:
                    stance = _STANCE_ALIASES[vc.lower()]
                elif vc in _STANCE_ALIASES and not stance:
                    stance = _STANCE_ALIASES[vc]
                elif not move_desc:
                    move_desc = _trunc_clean(vc, 48)

    if stage_lines:
        spec = stage_lines[-1]
        for seg in re.split(r"[;；/｜|、,]+", spec):
            seg = seg.strip()
            if not seg:
                continue
            if "=" in seg or ":" in seg or "：" in seg:
                k, v = re.split(r"[=:：]", seg, maxsplit=1)
                kl = k.strip().lower()
                vc = _clean_topic_candidate(v)
                vl = vc.lower()
                if kl in ("theme", "bg", "背景"):
                    theme = _THEME_ALIASES.get(vl, _THEME_ALIASES.get(vc, theme))
                elif kl in ("blocking", "cam", "構図", "立ち位置"):
                    blocking = _BLOCKING_ALIASES.get(vl, _BLOCKING_ALIASES.get(vc, blocking))
                elif kl in ("accent", "変化位置", "オチ構図"):
                    al, ab = _parse_accent(vc)
                    if al > 0:
                        accent_line, accent_blocking = al, ab
                elif kl in ("accent_line",):
                    if vl.isdigit() and 1 <= int(vl) <= 8:
                        accent_line = int(vl)
                elif kl in ("accent_blocking",):
                    accent_blocking = _BLOCKING_ALIASES.get(vl, _BLOCKING_ALIASES.get(vc, accent_blocking))
                elif re.match(r"^[1-8]言目$", k.strip()):
                    ln_num = int(k.strip()[0])
                    ab = _BLOCKING_ALIASES.get(vl, _BLOCKING_ALIASES.get(vc, ""))
                    if ab:
                        accent_line, accent_blocking = ln_num, ab
                elif kl in ("stance", "方針", "型"):
                    stance = _STANCE_ALIASES.get(vl, _STANCE_ALIASES.get(vc, stance))
                elif kl in ("mood", "act", "芝居"):
                    mood = _MOOD_ALIASES.get(vl, mood)
                elif kl in ("prop", "item", "小物"):
                    prop = _PROP_ALIASES.get(vl, _PROP_ALIASES.get(vc, prop))
                elif kl in ("guest", "ゲスト", "新キャラ", "角色"):
                    if is_valid_japanese_guest(vc):
                        guest_name = vc
                elif kl in ("gene", "dna", "遺伝子", "基因"):
                    raw_gene = vc
            else:
                low_seg = _clean_topic_candidate(seg).lower()
                if low_seg in _THEME_ALIASES and not theme:
                    theme = _THEME_ALIASES[low_seg]
                elif low_seg in _BLOCKING_ALIASES and not blocking:
                    blocking = _BLOCKING_ALIASES[low_seg]
                elif "-" in low_seg and not raw_gene:
                    raw_gene = low_seg

    win = list(window or [])
    prev_stage = (active_cycle or {}).get("stage_plan") if isinstance(active_cycle, dict) else None
    if stance in ("tendon", "hold") and isinstance(prev_stage, dict):
        # Preserve the active 型 intentionally when デ量 chooses 天丼/温存!
        if not theme:
            theme = str(prev_stage.get("theme", "") or "")
        if not blocking:
            blocking = str(prev_stage.get("blocking", "") or "")
        if accent_line == 0 and int(prev_stage.get("accent_line", 0) or 0) > 0:
            accent_line = int(prev_stage.get("accent_line", 0) or 0)
            accent_blocking = str(prev_stage.get("accent_blocking", "") or "")

    eff_ts = int(now_ts) if now_ts > 0 else int(time.time())
    eff_row = max(0, int(row))
    last_sc = ""
    for it in reversed(win):
        sid = str(it.get("scene_id", "")).strip()
        if sid:
            last_sc = sid
            break
    exp_id = f"exp_r{eff_row}_{last_sc or eff_ts}"
    if not stance:
        stance = "break" if (blocking and blocking != "std") or accent_line > 0 else "hold"
    if not move_desc:
        if accent_line > 0 and accent_blocking:
            move_desc = f"基本{blocking or 'std'}+{accent_line}言目{accent_blocking}({stance})"
        else:
            move_desc = f"構図={blocking or 'std'}({stance})"

    gene = _normalize_gene_spec(raw_gene, guest_name)
    return {
        "schema_version": 1,
        "exp_id": exp_id,
        "stance": stance,
        "move_desc": move_desc,
        "ts": eff_ts,
        "ttl_sec": max(300, min(7200, int(ttl_sec))),
        "row": eff_row,
        "kritik_id": str(kritik_id or ""),
        "theme": theme,
        "blocking": blocking or "std",
        "accent_line": int(accent_line) if accent_blocking else 0,
        "accent_blocking": accent_blocking if accent_line > 0 else "",
        "mood": mood,
        "prop": prop,
        "guest_name": guest_name,
        "gene": gene,
    }


def summarize_yosou_kouzu(work_dir: Path | None, window_n: int = 8) -> dict:
    """Summarizes `yosouya_kouzu` (`yosou_kouzu.jsonl`) majority vs periodic/transition hit rates & read scenes."""
    empty = {
        "scored_n": 0,
        "skip_n": 0,
        "majority_hits": 0,
        "pattern_hits": 0,
        "maj_str": "0/0",
        "pat_str": "0/0",
        "pattern_desc": "未観測",
        "hit_scenes": [],
        "scene_range": [],
        "report_line": "",
    }
    if work_dir is None:
        return empty
    items = read_tail_jsonl(work_dir / "yosou_kouzu.jsonl")
    if not items:
        return empty
    grades = [x for x in items if x.get("kind") == "grade"]
    if not grades:
        return empty
    tail_all = grades[-(window_n + 6) :]
    skip_n = sum(1 for g in tail_all if g.get("verdict") == "skip")
    scored = [g for g in grades if g.get("verdict") == "scored"][-window_n:]
    if not scored:
        empty["skip_n"] = skip_n
        empty["report_line"] = f"・予想屋観測(構図): 判定確定0本 / 見送り={skip_n}本\n"
        return empty

    tot = len(scored)
    maj_hits = sum(1 for g in scored if g.get("majority_hit") is True)
    pat_hits = sum(1 for g in scored if g.get("pattern_hit") is True)
    maj_preds = collections.Counter(str(g.get("majority_pred", "std")) for g in scored)
    dom_maj = maj_preds.most_common(1)[0][0] if maj_preds else "std"

    pat_descs = collections.Counter(
        str(g.get("pattern_desc", "")).strip()
        for g in scored
        if g.get("pattern_hit") is True and str(g.get("pattern_desc", "")).strip()
    )
    if pat_descs:
        pat_desc = pat_descs.most_common(1)[0][0]
    else:
        all_descs = collections.Counter(
            str(g.get("pattern_desc", "")).strip() for g in scored if str(g.get("pattern_desc", "")).strip()
        )
        pat_desc = all_descs.most_common(1)[0][0] if all_descs else f"{dom_maj}優勢"

    hit_scenes = [str(g.get("target_scene_id", "")) for g in scored if g.get("pattern_hit") is True and g.get("target_scene_id")]
    sc_first = str(scored[0].get("target_scene_id", ""))
    sc_last = str(scored[-1].get("target_scene_id", ""))
    sc_disp = ",".join(hit_scenes[-4:]) if hit_scenes else "なし"
    diff = pat_hits - maj_hits
    line = (
        f"・予想屋観測(構図・直近{tot}本/見送り{skip_n}): "
        f"最多張り屋={maj_hits}/{tot}({dom_maj}) vs 周期読み屋={pat_hits}/{tot}(差{diff:+d}) / "
        f"読まれた型: {pat_desc} [{sc_disp}]\n"
    )
    return {
        "scored_n": tot,
        "skip_n": skip_n,
        "majority_hits": maj_hits,
        "pattern_hits": pat_hits,
        "maj_str": f"{maj_hits}/{tot}",
        "pat_str": f"{pat_hits}/{tot}",
        "pattern_desc": pat_desc,
        "hit_scenes": hit_scenes[-6:],
        "scene_range": [sc_first, sc_last] if sc_first else [],
        "report_line": line,
    }


FABRICATED_NOTE_JA = "LLMあるある、数値の捏造です"


def strip_factcheck_note(text: str) -> str:
    s = str(text or "")
    if "\n" in s:
        head, tail = s.rsplit("\n", 1)
        t = tail.strip()
        if t == FABRICATED_NOTE_JA or t.endswith("時点の実測値です"):
            return head.rstrip()
    return s


def _infer_fact_status(item: dict) -> str:
    tag = str(item.get("fact_status", "") or "").strip()
    if tag in ("measured", "fabricated"):
        return tag
    sub = str(item.get("subtitle", "") or "")
    if "時点の実測値です" in sub:
        return "measured"
    if FABRICATED_NOTE_JA in sub:
        return "fabricated"
    return "none"


def summarize_mimi_kansa(work_dir: Path | None, window_n: int = 12) -> dict:
    """Summarizes `mimi_kansa` (`mimi_kansa.jsonl`) phoneme/waveform, ASR, & number fact-check counts."""
    empty = {
        "audited_n": 0,
        "ok_n": 0,
        "fault_n": 0,
        "measured_n": 0,
        "fabricated_n": 0,
        "total_measured_n": 0,
        "total_fabricated_n": 0,
        "asr_mode": "未稼働",
        "avg_cer_pct": -1,
        "fault_samples": [],
        "report_line": "",
    }
    if work_dir is None:
        return empty
    items = read_tail_jsonl(work_dir / "mimi_kansa.jsonl")
    if not items:
        return empty
    all_non_skip = [x for x in items if x.get("verdict") in ("ok", "fault")]
    scored = all_non_skip[-window_n:]
    if not scored:
        return empty

    tot = len(scored)
    ok_n = sum(1 for x in scored if x.get("verdict") == "ok")
    fault_items = [x for x in scored if x.get("verdict") == "fault"]
    fault_n = len(fault_items)
    measured_n = sum(1 for x in scored if _infer_fact_status(x) == "measured")
    fabricated_n = sum(1 for x in scored if _infer_fact_status(x) == "fabricated")
    total_measured_n = sum(1 for x in all_non_skip if _infer_fact_status(x) == "measured")
    total_fabricated_n = sum(1 for x in all_non_skip if _infer_fact_status(x) == "fabricated")

    modes = collections.Counter(str(x.get("asr_mode", "wave_only")) for x in scored if x.get("asr_mode"))
    dom_mode = modes.most_common(1)[0][0] if modes else "wave_only"
    cers = [int(x["cer_pct"]) for x in scored if isinstance(x.get("cer_pct"), (int, float)) and int(x["cer_pct"]) >= 0]
    avg_cer = round(sum(cers) / len(cers)) if cers else -1
    cer_str = f" / 平均CER={avg_cer}%" if avg_cer >= 0 else ""
    fact_str = f" / 数字[実測={measured_n}・捏造={fabricated_n}]"

    fault_samples: list[str] = []
    for fx in fault_items[-2:]:
        sid = str(fx.get("scene_id", "?"))
        flist = ",".join(str(f) for f in (fx.get("faults") or [])[:2]) or "fault"
        sub = _trunc_clean(strip_factcheck_note(str(fx.get("subtitle", ""))), 14)
        fault_samples.append(f"{sid}:{flist}「{sub}」")
    fault_disp = " / 不備=" + ", ".join(fault_samples) if fault_samples else ""

    heard_samples = [
        _trunc_clean(str(x.get("heard_text", "")), 14)
        for x in scored
        if str(x.get("heard_text", "")).strip()
    ]
    heard_disp = f" / 聞き取り例「{heard_samples[-1]}」" if heard_samples and not fault_samples else ""

    line = (
        f"・耳監査(直近{tot}本・ASR={dom_mode}): 正常{ok_n}/{tot}, 不備{fault_n}件"
        f"{fact_str}{cer_str}{fault_disp}{heard_disp}\n"
    )
    return {
        "audited_n": tot,
        "ok_n": ok_n,
        "fault_n": fault_n,
        "measured_n": measured_n,
        "fabricated_n": fabricated_n,
        "total_measured_n": total_measured_n,
        "total_fabricated_n": total_fabricated_n,
        "asr_mode": dom_mode,
        "avg_cer_pct": avg_cer,
        "fault_samples": fault_samples,
        "report_line": line,
    }


def load_mimi_scene_map(work_dir: Path | None) -> dict[str, dict]:
    """Indexes `mimi_kansa.jsonl` (including `.1` backup if rotated) by `scene_id` and `seq:<N>`."""
    if work_dir is None:
        return {}
    out: dict[str, dict] = {}
    for p in (work_dir / "mimi_kansa.jsonl.1", work_dir / "mimi_kansa.jsonl"):
        for it in read_tail_jsonl(p):
            sid = str(it.get("scene_id", "") or "").strip()
            seq = int(it.get("scene_seq", 0) or 0)
            if sid:
                out[sid] = it
            if seq > 0:
                out[f"seq:{seq}"] = it
    return out


def format_scene_mimi_badge(air_item: dict, mimi_map: dict[str, dict]) -> tuple[str, str]:
    """Returns `(scene_id_label, ear_audit_badge)` for an aired utterance (`耳:未監査` when unaudited)."""
    sid = str(air_item.get("scene_id", "") or "").strip()
    seq = int(air_item.get("scene_seq", 0) or 0)
    sid_label = sid if sid else (f"sc_{seq:06d}" if seq > 0 else "sc_未記録")
    rec = mimi_map.get(sid) if sid else None
    if rec is None and seq > 0:
        rec = mimi_map.get(f"seq:{seq}")

    fstat = _infer_fact_status(rec if rec is not None else air_item)
    fact_sfx = "/実測" if fstat == "measured" else ("/捏造" if fstat == "fabricated" else "")

    if rec is None:
        return sid_label, f"耳:未監査{fact_sfx}"

    verdict = str(rec.get("verdict", "") or "")
    if verdict == "skip":
        return sid_label, "耳:見送り"
    if verdict == "fault":
        flist = ",".join(str(f) for f in (rec.get("faults") or [])[:2]) or "fault"
        return sid_label, f"耳:不備({flist}){fact_sfx}"

    cer = rec.get("cer_pct")
    cer_s = f"/CER{int(cer)}%" if isinstance(cer, (int, float)) and int(cer) >= 0 else ""
    return sid_label, f"耳:正常{cer_s}{fact_sfx}"


def select_contiguous_exchange(window: list[dict], max_turns: int = 4) -> list[dict]:
    """Selects one contiguous multi-turn exchange (`2..=max_turns` utterances, preferring live LLM
    dialogue involving >=2 speakers) so デ量 can critique turn-by-turn conversational pickup."""
    cap = max(2, int(max_turns))
    spoken_runs: list[list[dict]] = []
    cur_run: list[dict] = []
    for it in window:
        if str(it.get("state", "LIVE")) != "NICE_BOAT" and strip_factcheck_note(str(it.get("subtitle", ""))).strip():
            cur_run.append(it)
        elif cur_run:
            spoken_runs.append(cur_run)
            cur_run = []
    if cur_run:
        spoken_runs.append(cur_run)
    if not spoken_runs:
        return []

    def _norm_spk(x: dict) -> str:
        s = str(x.get("speaker", "") or "").strip()
        return "ロボアンカ" if s == "ロボ" else s

    def _latest_two_speaker_slice(seq: list[dict]) -> list[dict] | None:
        if len(seq) < 2:
            return None
        wlen = min(len(seq), cap)
        for end in range(len(seq), 1, -1):
            start = max(0, end - wlen)
            cand = seq[start:end]
            if len({_norm_spk(x) for x in cand if _norm_spk(x)}) >= 2:
                return cand
        return None

    # 1. Prefer latest contiguous `llm` / `comment_reply` beat (respecting `line_no` beat boundaries when present)
    llm_beats: list[list[dict]] = []
    for run in spoken_runs:
        cur_llm: list[dict] = []
        prev_lno = 0
        for it in run:
            src = str(it.get("source", "") or "")
            if src in ("llm", "comment_reply"):
                lno = int(it.get("line_no", 0) or 0)
                if cur_llm and lno > 0 and (lno == 1 or (prev_lno > 0 and lno <= prev_lno)):
                    llm_beats.append(cur_llm)
                    cur_llm = [it]
                else:
                    cur_llm.append(it)
                prev_lno = lno
            elif cur_llm:
                llm_beats.append(cur_llm)
                cur_llm = []
                prev_lno = 0
        if cur_llm:
            llm_beats.append(cur_llm)

    for beat in reversed(llm_beats):
        if len(beat) >= 2 and len({_norm_spk(x) for x in beat if _norm_spk(x)}) >= 2:
            head = beat[:cap]
            if len({_norm_spk(x) for x in head if _norm_spk(x)}) >= 2:
                return head
            picked = _latest_two_speaker_slice(beat)
            if picked:
                return picked

    # 2. Fallback: latest contiguous slice across any spoken run with >=2 speakers
    for run in reversed(spoken_runs):
        picked = _latest_two_speaker_slice(run)
        if picked:
            return picked

    # 3. Single-speaker edge case: trailing spoken items
    last_run = spoken_runs[-1]
    return last_run[-min(len(last_run), cap) :]


def _append_jsonl(path: Path, obj: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a", encoding="utf-8") as f:
        f.write(json.dumps(obj, ensure_ascii=False) + "\n")


def harvest_inbox_suki_marks(work_dir: Path, air_items: list[dict], inbox_path: Path) -> int:
    """Matches live YouTube `今の好きやわ` praise in `yt_inbox.json` to aired `scene_id` in `jikken_kiroku.jsonl`."""
    if not inbox_path.is_file() or not air_items:
        return 0
    try:
        raw = json.loads(inbox_path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError):
        return 0
    items = raw if isinstance(raw, list) else (raw.get("items", []) if isinstance(raw, dict) else [])
    kiroku_path = work_dir / "jikken_kiroku.jsonl"
    existing = read_tail_jsonl(kiroku_path)
    seen_notes = {
        (int(x.get("comment_ts", 0) or 0), str(x.get("note", "")))
        for x in existing
        if x.get("phase") == "suki_mark"
    }
    scenes_with_id = [a for a in air_items if str(a.get("scene_id", "")).strip() and str(a.get("state", "")) != "NICE_BOAT"]
    if not scenes_with_id:
        return 0

    added = 0
    for it in items:
        if not isinstance(it, dict):
            continue
        txt = str(it.get("text", "")).strip()
        if not is_suki_comment(txt):
            continue
        cts = int(float(it.get("ts", 0) or 0))
        if (cts, txt) in seen_notes:
            continue
        # Match the scene airing right before `cts` (within 90s), or latest scene if cts == 0
        matched = None
        if cts > 0:
            cands = [a for a in scenes_with_id if 0 < int(a.get("ts", 0) or 0) <= cts + 5 and (cts - int(a.get("ts", 0) or 0)) <= 90]
            if cands:
                matched = cands[-1]
        if matched is None and cts == 0:
            matched = scenes_with_id[-1]
        if matched is None:
            continue
        _append_jsonl(
            kiroku_path,
            {
                "phase": "suki_mark",
                "ts": int(time.time()),
                "comment_ts": cts,
                "scene_seq": int(matched.get("scene_seq", 0) or 0),
                "scene_id": str(matched.get("scene_id", "")),
                "exp_id": str(matched.get("exp_id", "")),
                "line_no": int(matched.get("line_no", 0) or 0),
                "theme": str(matched.get("theme", "")),
                "blocking": str(matched.get("blocking", "std")),
                "speaker": str(matched.get("speaker", "")),
                "subtitle": _trunc_clean(str(matched.get("subtitle", "")), 40),
                "channel": "yt_inbox",
                "note": _trunc_clean(txt, 48),
            },
        )
        seen_notes.add((cts, txt))
        added += 1
    return added


def mark_suki_manual(work_dir: Path, scene_id: str = "", note: str = "今の好きやわ") -> dict:
    """CLI/manual bookmark helper (`--mark-suki [scene_id]`) stamping `phase=suki_mark` in `jikken_kiroku.jsonl`."""
    air_items = read_tail_jsonl(work_dir / "air_log.jsonl")
    target = None
    req_sid = scene_id.strip()
    if req_sid and req_sid != "latest":
        for a in reversed(air_items):
            if str(a.get("scene_id", "")).strip() == req_sid:
                target = a
                break
    else:
        for a in reversed(air_items):
            if str(a.get("scene_id", "")).strip() and str(a.get("state", "")) != "NICE_BOAT":
                target = a
                break
    if target is None:
        return {"suki_marked": False, "reason": "scene_not_found"}
    rec = {
        "phase": "suki_mark",
        "ts": int(time.time()),
        "scene_seq": int(target.get("scene_seq", 0) or 0),
        "scene_id": str(target.get("scene_id", "")),
        "exp_id": str(target.get("exp_id", "")),
        "line_no": int(target.get("line_no", 0) or 0),
        "theme": str(target.get("theme", "")),
        "blocking": str(target.get("blocking", "std")),
        "speaker": str(target.get("speaker", "")),
        "subtitle": _trunc_clean(str(target.get("subtitle", "")), 40),
        "channel": "cli_mark",
        "note": _trunc_clean(note or "今の好きやわ", 48),
    }
    _append_jsonl(work_dir / "jikken_kiroku.jsonl", rec)
    return {"suki_marked": True, "scene_id": rec["scene_id"], "exp_id": rec["exp_id"]}


def verify_previous_experiments(
    work_dir: Path,
    air_items: list[dict],
    yosou_summary: dict,
    now_ts: int,
) -> int:
    """Closes the causal loop (`planned -> aired scenes -> verified`) in `jikken_kiroku.jsonl` with 0 score for predictor misses."""
    kiroku_path = work_dir / "jikken_kiroku.jsonl"
    entries = read_tail_jsonl(kiroku_path)
    if not entries or not air_items:
        return 0
    verified_ids = {str(x.get("exp_id", "")) for x in entries if x.get("phase") == "verified"}
    suki_scenes = {str(x.get("scene_id", "")) for x in entries if x.get("phase") == "suki_mark" and x.get("scene_id")}
    suki_exps = {str(x.get("exp_id", "")) for x in entries if x.get("phase") == "suki_mark" and x.get("exp_id")}

    closed_n = 0
    for plan in entries:
        if plan.get("phase") != "planned":
            continue
        exp_id = str(plan.get("exp_id", "")).strip()
        if not exp_id or exp_id in verified_ids:
            continue
        base_seq = int(plan.get("based_on_scene_seq", 0) or 0)
        aired = [
            a
            for a in air_items
            if str(a.get("state", "")) != "NICE_BOAT"
            and (
                str(a.get("exp_id", "")) == exp_id
                or (base_seq > 0 and int(a.get("scene_seq", 0) or 0) > base_seq)
            )
        ]
        if len(aired) < 2:
            continue
        aired_sids = [str(a.get("scene_id", "")) for a in aired[:12] if a.get("scene_id")]
        blk_seq = [str(a.get("blocking", "std")) for a in aired[:8]]
        p_blk = str(plan.get("blocking", "std"))
        p_acc_ln = int(plan.get("accent_line", 0) or 0)
        p_acc_blk = str(plan.get("accent_blocking", ""))
        if p_acc_ln > 0 and p_acc_blk:
            act_ok = any(
                int(a.get("line_no", 0) or 0) == p_acc_ln and str(a.get("blocking", "")) == p_acc_blk
                for a in aired
            )
            plan_spec = f"{p_blk}+{p_acc_ln}言目{p_acc_blk}"
        else:
            act_ok = any(str(a.get("blocking", "")) == p_blk for a in aired)
            plan_spec = p_blk

        liked = bool(exp_id in suki_exps or any(sid in suki_scenes for sid in aired_sids))
        before_desc = str((plan.get("read_before") or {}).get("pattern_desc", "未観測"))
        sc_span = f"{aired_sids[0]}..{aired_sids[-1]}" if aired_sids else "なし"
        effect = (
            f"前:{before_desc} → 一手({plan.get('stance','hold')}:{plan_spec}) → "
            f"実測[{sc_span}]=({','.join(blk_seq[:6])}) / 予想屋:最多{yosou_summary.get('maj_str','0/0')}・周期{yosou_summary.get('pat_str','0/0')}"
        )
        _append_jsonl(
            kiroku_path,
            {
                "phase": "verified",
                "ts": int(now_ts) if now_ts > 0 else int(time.time()),
                "exp_id": exp_id,
                "stance": str(plan.get("stance", "hold")),
                "move_desc": str(plan.get("move_desc", "")),
                "based_on_scene_id": str(plan.get("based_on_scene_id", "")),
                "aired_scenes": aired_sids,
                "actual_blockings": blk_seq,
                "actuation_verified": act_ok,
                "after_majority": str(yosou_summary.get("maj_str", "0/0")),
                "after_pattern": str(yosou_summary.get("pat_str", "0/0")),
                "after_pattern_desc": str(yosou_summary.get("pattern_desc", "")),
                "effect_summary": effect,
                "predictor_beat_score": 0,
                "human_rating": "liked" if liked else "unscored",
            },
        )
        verified_ids.add(exp_id)
        closed_n += 1
    return closed_n


def append_planned_experiment(
    work_dir: Path,
    stage_plan: dict,
    yosou_summary: dict,
    air_items: list[dict],
    now_ts: int,
) -> None:
    """Records `デ量`'s 1-move hypothesis (`phase=planned`) BEFORE `stage.json` airs."""
    last_seq = 0
    last_sid = ""
    for a in reversed(air_items):
        sq = int(a.get("scene_seq", 0) or 0)
        if sq > 0:
            last_seq = sq
            last_sid = str(a.get("scene_id", "") or f"sc_{sq:06d}")
            break
    _append_jsonl(
        work_dir / "jikken_kiroku.jsonl",
        {
            "phase": "planned",
            "ts": int(now_ts) if now_ts > 0 else int(time.time()),
            "exp_id": str(stage_plan.get("exp_id", "")),
            "row": int(stage_plan.get("row", 0) or 0),
            "based_on_scene_seq": last_seq,
            "based_on_scene_id": last_sid,
            "before_scene_range": list(yosou_summary.get("scene_range") or []),
            "read_before": {
                "majority": str(yosou_summary.get("maj_str", "0/0")),
                "pattern": str(yosou_summary.get("pat_str", "0/0")),
                "pattern_desc": str(yosou_summary.get("pattern_desc", "未観測")),
                "hit_scenes": list(yosou_summary.get("hit_scenes") or []),
            },
            "stance": str(stage_plan.get("stance", "hold")),
            "move_desc": str(stage_plan.get("move_desc", "")),
            "theme": str(stage_plan.get("theme", "")),
            "blocking": str(stage_plan.get("blocking", "std")),
            "accent_line": int(stage_plan.get("accent_line", 0) or 0),
            "accent_blocking": str(stage_plan.get("accent_blocking", "")),
            "predictor_beat_score": 0,
            "human_rating": "unscored",
        },
    )


def summarize_experience_for_deryou(work_dir: Path | None) -> str:
    """Returns compact experience lines (`前回実験検証` + `好き印レシピ`) from `jikken_kiroku.jsonl`."""
    if work_dir is None:
        return ""
    entries = read_tail_jsonl(work_dir / "jikken_kiroku.jsonl")
    if not entries:
        return ""
    plans_by_id = {str(x.get("exp_id", "")): x for x in entries if x.get("phase") == "planned" and x.get("exp_id")}
    suki_marks = [x for x in entries if x.get("phase") == "suki_mark"]
    suki_scenes = {str(x.get("scene_id", "")) for x in suki_marks if x.get("scene_id")}
    verified = [x for x in entries if x.get("phase") == "verified"]

    lines: list[str] = []
    if verified:
        v = verified[-1]
        eid = str(v.get("exp_id", ""))
        liked_now = v.get("human_rating") == "liked" or any(
            sid in suki_scenes for sid in (v.get("aired_scenes") or [])
        )
        rate_ja = "好き印★" if liked_now else "未採点"
        eff_s = _trunc_clean(str(v.get("effect_summary", "")), 124)
        lines.append(f"・実験経験[{eid}]: {eff_s} (評価={rate_ja})")

    if suki_marks:
        sm = suki_marks[-1]
        sid = str(sm.get("scene_id", ""))
        eid = str(sm.get("exp_id", ""))
        pl = plans_by_id.get(eid, {})
        acc_l = int(pl.get("accent_line", 0) or sm.get("line_no", 0) or 0)
        acc_b = str(pl.get("accent_blocking", "") or sm.get("blocking", "std"))
        base_b = str(pl.get("blocking", "") or sm.get("blocking", "std"))
        recipe = f"blocking={base_b};accent={acc_l}:{acc_b}" if acc_l > 0 and acc_b != base_b else f"blocking={acc_b}"
        note_s = _trunc_clean(str(sm.get("note", "今の好きやわ")), 18)
        lines.append(f"・おっちゃん好き印レシピ(再試行可): [{sid}] {recipe}「{note_s}」")

    return ("\n".join(lines) + "\n") if lines else ""


def sanitize_deryou_zh(raw_text: str) -> tuple[str, str]:
    """Strips `<think>`, normalizes `q2_0` script-mixing & Hangul, strips `【実験】`/`【新絵面】`, and extracts `fresh_topic_ja`."""
    s = normalize_q2_glitches(strip_think(raw_text))
    if not s:
        return "", ""

    body_lines: list[str] = []
    candidates: list[str] = []
    for raw_line in s.splitlines():
        line = raw_line.strip()
        if not line:
            continue
        if STAGE_LINE_RE.match(line) or EXP_LINE_RE.match(line):
            continue
        m_ex_in = INLINE_EXP_RE.search(line)
        if m_ex_in and m_ex_in.start() > 0:
            line = line[: m_ex_in.start()].rstrip(" 　。；;，,")
            if not line:
                continue
        m_st_in = INLINE_STAGE_RE.search(line)
        if m_st_in and m_st_in.start() > 0:
            line = line[: m_st_in.start()].rstrip(" 　。；;，,")
            if not line:
                continue
        m = TOPIC_LINE_RE.match(line)
        if m:
            candidates.append(m.group(1))
            continue
        m_in = INLINE_TOPIC_RE.search(line)
        if m_in and m_in.start() > 0:
            candidates.append(m_in.group(1))
            prefix = line[: m_in.start()].rstrip(" 　。；;，,")
            if prefix:
                body_lines.append(prefix)
            continue
        body_lines.append(line)

    fresh_topic_ja = ""
    for raw_cand in reversed(candidates):
        cand = _clean_topic_candidate(raw_cand)
        if is_valid_japanese_topic(cand):
            fresh_topic_ja = cand
            break

    clean_body = "\n".join(body_lines).strip()
    if fresh_topic_ja:
        clean_zh = f"{clean_body}\n【新お題】{fresh_topic_ja}".strip()
    else:
        clean_zh = clean_body
    return clean_zh, fresh_topic_ja


# ---------------------------------------------------------------------------
# F2: Quantitative Window Telemetry & Calibrated 0..100 quality_score
# ---------------------------------------------------------------------------


def detect_cjk_hangul_leaks(text: str) -> list[str]:
    if not text:
        return []
    hits: list[str] = []
    m_h = HANGUL_RE.search(text)
    if m_h:
        hits.append(m_h.group(0))
    for w in MANDARIN_SHARED_WORDS:
        if w in text:
            hits.append(w)
    m_s = SIMP_RADICAL_AND_CHAR_RE.search(text)
    if m_s and all(m_s.group(0) not in h for h in hits):
        hits.append(m_s.group(0))
    m_p = PROMPT_TAG_LEAK_RE.search(text)
    if m_p:
        hits.append(m_p.group(0))
    return hits


def normalize_for_3gram(subtitle: str) -> str:
    return NORM_3GRAM_STRIP_RE.sub("", strip_factcheck_note(subtitle or ""))


def extract_top_repeated_phrases(subtitles: list[str], max_out: int = 6) -> list[str]:
    clause_df: collections.Counter[str] = collections.Counter()
    for raw_sub in subtitles:
        sub = strip_factcheck_note(raw_sub)
        seen_in_line: set[str] = set()
        for m in TEMPLATE_OPENERS_RE.finditer(sub):
            tok = m.group(0).strip()
            if 3 <= len(tok) <= 24 and tok not in SAFE_PERSONA_TOKENS:
                seen_in_line.add(tok)
        for chunk in CLEAN_CLAUSE_SPLIT_RE.split(sub):
            chunk = chunk.strip()
            if chunk in SAFE_PERSONA_TOKENS:
                continue
            if 4 <= len(chunk) <= 16:
                seen_in_line.add(chunk)
            elif len(chunk) > 16:
                for k in range(0, len(chunk) - 7 + 1, 2):
                    seg = chunk[k : k + 8]
                    if seg not in SAFE_PERSONA_TOKENS:
                        seen_in_line.add(seg)
        for ph in seen_in_line:
            clause_df[ph] += 1

    candidates = [ph for ph, c in clause_df.items() if c >= 2 and 3 <= len(ph) <= 24]
    candidates.sort(key=lambda ph: (-clause_df[ph], -len(ph), ph))
    chosen: list[str] = []
    for ph in candidates:
        if any(ph in ex or ex in ph for ex in chosen):
            continue
        chosen.append(ph)
        if len(chosen) >= max_out:
            break
    return chosen


def compute_window_metrics(
    air_items: list[dict],
    new_inbox_count: int = 0,
    active_cycle: dict | None = None,
    topic_search_items: list[dict] | None = None,
) -> dict:
    """Computes quantitative broadcast telemetry & calibrated 0..100 `quality_score` over `air_items`."""
    n = len(air_items)
    if n == 0:
        return {
            "n": 0,
            "beep_rate": 0.0,
            "nukumi_share": 0.5,
            "max_monologue_run": 0,
            "char_3gram_rep": 0.0,
            "len_mean": 0.0,
            "len_std": 0.0,
            "persona_drift_rate": 0.0,
            "cjk_hangul_leaks": 0,
            "shelf_share": 0.0,
            "viewer_pickup_rate": 1.0,
            "directive_obedience": 1.0,
            "quality_score": 0.0,
            "live_count": 0,
            "beep_count": 0,
            "nice_boat_count": 0,
            "nukumi_count": 0,
            "robo_count": 0,
            "other_speaker_count": 0,
            "llm_count": 0,
            "shelf_count": 0,
            "reply_count": 0,
            "dup_exact_count": 0,
            "pee_prefix_count": 0,
            "onushi_count": 0,
            "top_repeated_phrases": [],
            "leaked_tokens": [],
        }

    src_counts: collections.Counter[str] = collections.Counter()
    state_counts: collections.Counter[str] = collections.Counter()
    spk_counts: collections.Counter[str] = collections.Counter()
    spoken_subs: list[str] = []
    lengths: list[int] = []
    drift_count = 0
    pee_prefix_count = 0
    onushi_count = 0
    leak_line_count = 0
    leaked_tokens: list[str] = []
    double_beep_lines = 0

    max_run = 0
    cur_spk: str | None = None
    cur_run = 0

    for it in air_items:
        src = str(it.get("source", "unknown"))
        st = str(it.get("state", "LIVE"))
        spk = str(it.get("speaker", "")).strip()
        sub = strip_factcheck_note(str(it.get("subtitle", ""))).strip()

        src_counts[src] += 1
        state_counts[st] += 1

        if spk and st != "NICE_BOAT":
            spk_counts[spk] += 1
            norm_spk = "ロボアンカ" if spk == "ロボ" else spk
            if norm_spk == cur_spk:
                cur_run += 1
            else:
                cur_spk = norm_spk
                cur_run = 1
            if cur_run > max_run:
                max_run = cur_run

        if st != "NICE_BOAT" and sub:
            spoken_subs.append(sub)
            lengths.append(len(sub))
            if sub.count("■■■") >= 2:
                double_beep_lines += 1

            line_leaks = detect_cjk_hangul_leaks(sub)
            if line_leaks:
                leak_line_count += 1
                for tok in line_leaks:
                    if tok not in leaked_tokens and len(leaked_tokens) < 8:
                        leaked_tokens.append(tok)

            is_drift = False
            if spk == "ぬくみ" and NUKUMI_DRIFT_RE.search(sub):
                is_drift = True
                onushi_count += 1
            if spk in ("ロボアンカ", "ロボ") and ROBO_PEE_PREFIX_RE.search(sub):
                is_drift = True
                pee_prefix_count += 1
            if src == "llm" and spk not in ("ぬくみ", "ロボアンカ", "ロボ"):
                is_drift = True
            if is_drift:
                drift_count += 1

    live_n = state_counts.get("LIVE", 0)
    beep_n = state_counts.get("BEEP", 0)
    nb_n = state_counts.get("NICE_BOAT", 0)
    beep_rate = beep_n / n

    nukumi_n = spk_counts.get("ぬくみ", 0)
    robo_n = spk_counts.get("ロボアンカ", 0) + spk_counts.get("ロボ", 0)
    other_spk_n = sum(v for k, v in spk_counts.items() if k not in ("ぬくみ", "ロボアンカ", "ロボ"))
    duo_total = nukumi_n + robo_n
    nukumi_share = (nukumi_n / duo_total) if duo_total > 0 else 0.5

    # Cross-utterance 3-gram DF share (safe on <3-char and empty strings)
    g3_sets: list[set[str]] = []
    df: collections.Counter[str] = collections.Counter()
    for sub in spoken_subs:
        norm = normalize_for_3gram(sub)
        if not norm:
            continue
        st_g3 = {norm} if len(norm) < 3 else {norm[k : k + 3] for k in range(len(norm) - 2)}
        g3_sets.append(st_g3)
        for g in st_g3:
            df[g] += 1
    total_g3 = sum(len(s) for s in g3_sets)
    if len(g3_sets) <= 1 or total_g3 == 0:
        char_3gram_rep = 0.0
    else:
        char_3gram_rep = sum(1 for s in g3_sets for g in s if df[g] >= 2) / total_g3

    dup_exact_count = len(spoken_subs) - len(set(spoken_subs))
    top_repeated = extract_top_repeated_phrases(spoken_subs, max_out=6)

    len_mean = statistics.fmean(lengths) if lengths else 0.0
    len_std = statistics.pstdev(lengths) if len(lengths) >= 2 else 0.0

    spoken_n = max(1, len(spoken_subs))
    persona_drift_rate = drift_count / spoken_n

    llm_n = src_counts.get("llm", 0)
    shelf_n = src_counts.get("shelf", 0)
    reply_n = src_counts.get("comment_reply", 0) + src_counts.get("comment_fallback", 0)
    shelf_share = shelf_n / n
    viewer_pickup_rate = 1.0 if new_inbox_count <= 0 else min(1.0, reply_n / max(1, new_inbox_count))

    # Directive obedience (0.0..1.0; 1.0 when no active_cycle directive is present)
    directive_obedience = 1.0
    if active_cycle and isinstance(active_cycle, dict):
        checks: list[float] = []
        bp = str(active_cycle.get("beep_policy", "normal") or "normal")
        if bp == "suppress":
            checks.append(1.0 if beep_rate <= 0.20 else (0.4 if beep_rate <= 0.30 else 0.0))
        elif bp == "encourage_once":
            checks.append(1.0 if 0.0 < beep_rate <= 0.25 else (0.3 if beep_rate == 0.0 else 0.0))
        else:
            checks.append(1.0 if beep_rate <= 0.25 else 0.0)

        if active_cycle.get("force_alternating_speakers"):
            checks.append(
                1.0
                if (max_run <= 2 and 0.38 <= nukumi_share <= 0.62)
                else (0.5 if max_run == 3 else 0.0)
            )

        search_pool = topic_search_items if topic_search_items is not None else air_items
        ft = str(active_cycle.get("fresh_topic_ja", "") or "").strip()
        if ft:
            toks = [t for t in re.findall(r"[一-龥ァ-ヶー]{2,}", ft) if len(t) >= 2]
            hit = any(
                str(it.get("focus", "")) in ("deryou_direct", "deryou_topic")
                or ft in str(it.get("topic", ""))
                or any(t in str(it.get("subtitle", "")) or t in str(it.get("topic", "")) for t in toks)
                for it in search_pool
            )
            checks.append(1.0 if hit else 0.0)

        pref_bw = str(active_cycle.get("preferred_beep_word", "") or "").strip()
        if pref_bw and bp == "encourage_once":
            bw_hit = any(
                pref_bw in (it.get("beep_words") or []) or str(it.get("state", "")) == "BEEP"
                for it in search_pool
            )
            checks.append(1.0 if bw_hit else 0.3)

        banned = [str(b) for b in (active_cycle.get("banned_phrases") or []) if str(b).strip()]
        if banned and spoken_subs:
            viol = sum(1 for s in spoken_subs if any(b in s for b in banned))
            checks.append(max(0.0, 1.0 - (viol / len(spoken_subs))))

        if checks:
            directive_obedience = sum(checks) / len(checks)

    # Calibrated 0..100 quality_score
    score = 100.0
    if beep_rate == 0.0 and n >= 8:
        score -= 7.0
    elif beep_rate > 0.16:
        score -= 60.0 * (beep_rate - 0.16)
    score -= 1.5 * min(double_beep_lines, 6)

    if char_3gram_rep > 0.15:
        score -= 55.0 * (char_3gram_rep - 0.15)

    skew = abs(nukumi_share - 0.50)
    if skew > 0.05:
        score -= 50.0 * (skew - 0.05)
    if max_run >= 2:
        score -= 3.5 * (max_run - 1)

    score -= 28.0 * persona_drift_rate
    score -= 12.0 * leak_line_count

    if shelf_share == 0.0 and n >= 12:
        score -= 4.0
    elif shelf_share > 0.25:
        score -= 45.0 * (shelf_share - 0.25)

    if active_cycle and isinstance(active_cycle, dict):
        score -= 8.0 * (1.0 - directive_obedience)

    if new_inbox_count > 0 and viewer_pickup_rate < 0.8:
        score -= 10.0 * (0.8 - viewer_pickup_rate)

    score -= 25.0 * nb_n
    if n >= 6 and len_std < 3.5:
        score -= 4.0
    if len_mean > 42.0:
        score -= 1.0 * (len_mean - 42.0)

    quality_score = round(max(0.0, min(100.0, score)), 1)

    return {
        "n": n,
        "beep_rate": round(beep_rate, 4),
        "nukumi_share": round(nukumi_share, 4),
        "max_monologue_run": max_run,
        "char_3gram_rep": round(char_3gram_rep, 4),
        "len_mean": round(len_mean, 2),
        "len_std": round(len_std, 2),
        "persona_drift_rate": round(persona_drift_rate, 4),
        "cjk_hangul_leaks": leak_line_count,
        "shelf_share": round(shelf_share, 4),
        "viewer_pickup_rate": round(viewer_pickup_rate, 4),
        "directive_obedience": round(directive_obedience, 4),
        "quality_score": quality_score,
        "live_count": live_n,
        "beep_count": beep_n,
        "nice_boat_count": nb_n,
        "nukumi_count": nukumi_n,
        "robo_count": robo_n,
        "other_speaker_count": other_spk_n,
        "llm_count": llm_n,
        "shelf_count": shelf_n,
        "reply_count": reply_n,
        "dup_exact_count": dup_exact_count,
        "pee_prefix_count": pee_prefix_count,
        "onushi_count": onushi_count,
        "top_repeated_phrases": top_repeated,
        "leaked_tokens": leaked_tokens,
    }


# ---------------------------------------------------------------------------
# F3: Post-Critique Slicing, Before-vs-After PDCA Evaluator & State v2
# ---------------------------------------------------------------------------


def slice_post_critique_items(air_items: list[dict], active_cycle: dict | None) -> list[dict]:
    """Extracts utterances aired under `active_cycle`, handling v2 provenance, legacy 5-field lines,
    and mixed mid-cycle binary hot-reloads while excluding stale older-row beats."""
    if not active_cycle or not isinstance(active_cycle, dict):
        return []
    cyc_kid = str(active_cycle.get("kritik_id") or active_cycle.get("bench") or "").strip()
    cyc_row = int(active_cycle.get("row", 0) or 0)
    act_air_ts = int(active_cycle.get("activated_air_ts", 0) or 0)

    out: list[dict] = []
    for it in air_items:
        if not isinstance(it, dict):
            continue
        has_v2 = ("kritik_id" in it) or ("deryou_row" in it)
        if has_v2:
            it_kid = str(it.get("kritik_id", "") or "").strip()
            it_row = int(it.get("deryou_row", 0) or 0)
            # Explicitly exclude stale prefetched beats tagged with an older row or kritik_id
            if it_row > 0 and cyc_row > 0 and it_row != cyc_row:
                continue
            if it_kid and cyc_kid and it_kid != cyc_kid:
                continue
            if (cyc_kid and it_kid == cyc_kid) or (cyc_row > 0 and it_row == cyc_row):
                out.append(it)
                continue
            # v2 line with empty kritik_id & deryou_row == 0 (e.g. post-TTL shelf or NICE_BOAT)
            if act_air_ts > 0 and int(it.get("ts", 0) or 0) > act_air_ts:
                out.append(it)
        else:
            # Legacy 5-field JSONL fallback
            if act_air_ts > 0 and int(it.get("ts", 0) or 0) > act_air_ts:
                out.append(it)
    return out


slice_post_critique_window = slice_post_critique_items


def evaluate_pdca_delta(
    active_cycle: dict | None,
    air_items: list[dict] | dict,
    new_inbox_count: int = 0,
    window_size: int = 30,
    now_ts: int | None = None,
) -> dict | None:
    """Compares post-critique air slice (or pre-computed metrics dict) against `active_cycle['baseline_metrics']`
    and returns a structured PDCA verdict (`IMPROVED` / `HELD` / `REGRESSED`)."""
    if not active_cycle or not isinstance(active_cycle, dict):
        return None
    base = active_cycle.get("baseline_metrics")
    if not isinstance(base, dict) or int(base.get("n", 0) or 0) <= 0:
        return None

    now_val = int(time.time()) if now_ts is None else int(now_ts)
    score_before = float(base.get("quality_score", 0.0) or 0.0)
    beep_before = float(base.get("beep_rate", 0.0) or 0.0)
    rep_before = float(base.get("char_3gram_rep", 0.0) or 0.0)
    nukumi_before = float(base.get("nukumi_share", 0.5) or 0.5)
    drift_before = float(base.get("persona_drift_rate", 0.0) or 0.0)
    leaks_before = int(base.get("cjk_hangul_leaks", 0) or 0)

    if isinstance(air_items, dict):
        post_m = dict(air_items)
        post_n = int(post_m.get("n", 0) or 0)
        total_post_n = post_n
    else:
        post_all = slice_post_critique_items(air_items, active_cycle)
        eval_slice = post_all[-window_size:] if post_all else []
        post_n = len(eval_slice)
        total_post_n = len(post_all)
        if post_n > 0:
            post_m = compute_window_metrics(
                eval_slice,
                new_inbox_count=new_inbox_count,
                active_cycle=active_cycle,
                topic_search_items=post_all,
            )
        else:
            post_m = {}

    if post_n == 0:
        return {
            "row": int(active_cycle.get("row", 0) or 0),
            "bench": str(active_cycle.get("bench") or active_cycle.get("kritik_id") or ""),
            "kritik_id": str(active_cycle.get("kritik_id") or active_cycle.get("bench") or ""),
            "evaluated_ts": now_val,
            "post_n": 0,
            "total_post_n": 0,
            "insufficient_post": True,
            "score_before": round(score_before, 1),
            "prev_quality_score": round(score_before, 1),
            "score_after": round(score_before, 1),
            "delta_score": 0.0,
            "beep_before": round(beep_before, 4),
            "beep_after": round(beep_before, 4),
            "rep_before": round(rep_before, 4),
            "rep_after": round(rep_before, 4),
            "nukumi_before": round(nukumi_before, 4),
            "nukumi_after": round(nukumi_before, 4),
            "leaks_after": 0,
            "directive_obedience": 1.0,
            "verdict": "HELD",
            "summary_zh": "新批注生效后播出条数不足(0条)，维持上一轮基准观察",
            "post_metrics": None,
        }

    score_after = float(post_m.get("quality_score", 0.0) or 0.0)
    delta_score = round(score_after - score_before, 1)
    beep_after = float(post_m.get("beep_rate", 0.0) or 0.0)
    rep_after = float(post_m.get("char_3gram_rep", 0.0) or 0.0)
    nukumi_after = float(post_m.get("nukumi_share", 0.5) or 0.5)
    leaks_after = int(post_m.get("cjk_hangul_leaks", 0) or 0)
    nb_after = int(post_m.get("nice_boat_count", 0) or 0)
    obedience = float(post_m.get("directive_obedience", 1.0) or 1.0)
    drift_after = float(post_m.get("persona_drift_rate", 0.0) or 0.0)

    # Classification rules (with small post_n < MIN_PDCA_POST_N guard)
    if post_n < MIN_PDCA_POST_N:
        if nb_after > 0 or leaks_after > 0 or (beep_after > 0.50 and beep_before <= 0.25):
            verdict = "REGRESSED"
        else:
            verdict = "HELD"
    else:
        is_regressed = (
            delta_score <= -10.0
            or (beep_after > 0.25 and beep_after > beep_before + 0.05)
            or (rep_after >= 0.32 and rep_after > rep_before + 0.08)
            or nb_after > 0
            or (leaks_after > leaks_before and (leaks_after >= 2 or delta_score < 0.0))
        )
        if is_regressed:
            verdict = "REGRESSED"
        elif delta_score >= 5.0 or (
            delta_score >= 2.0
            and (
                (beep_before > 0.22 and 0.04 <= beep_after <= 0.20)
                or (rep_before >= 0.28 and rep_after <= rep_before - 0.08)
                or (leaks_before > 0 and leaks_after == 0)
                or (drift_before >= 0.25 and drift_after <= 0.10)
            )
        ):
            verdict = "IMPROVED"
        else:
            verdict = "HELD"

    notes: list[str] = [
        f"总分{score_before:.1f}→{score_after:.1f}({delta_score:+.1f},{verdict})",
        f"BEEP率{beep_before*100:.0f}%→{beep_after*100:.0f}%",
        f"3gram重复{rep_before*100:.0f}%→{rep_after*100:.0f}%",
        f"ぬくみ占比{nukumi_before*100:.0f}%→{nukumi_after*100:.0f}%",
    ]
    leaked_toks = list(post_m.get("leaked_tokens") or [])
    if leaks_after > 0:
        tok_note = f"({','.join(str(t) for t in leaked_toks[:3])})" if leaked_toks else ""
        notes.append(f"中韩字符漏出{leaks_after}条{tok_note}")
    if nb_after > 0:
        notes.append(f"NICE_BOAT遮断{nb_after}次")

    return {
        "row": int(active_cycle.get("row", 0) or 0),
        "bench": str(active_cycle.get("bench") or active_cycle.get("kritik_id") or ""),
        "kritik_id": str(active_cycle.get("kritik_id") or active_cycle.get("bench") or ""),
        "evaluated_ts": now_val,
        "post_n": post_n,
        "total_post_n": total_post_n,
        "insufficient_post": post_n < MIN_PDCA_POST_N,
        "score_before": round(score_before, 1),
        "prev_quality_score": round(score_before, 1),
        "score_after": round(score_after, 1),
        "delta_score": delta_score,
        "beep_before": round(beep_before, 4),
        "beep_after": round(beep_after, 4),
        "rep_before": round(rep_before, 4),
        "rep_after": round(rep_after, 4),
        "nukumi_before": round(nukumi_before, 4),
        "nukumi_after": round(nukumi_after, 4),
        "leaks_after": leaks_after,
        "directive_obedience": round(obedience, 4),
        "verdict": verdict,
        "summary_zh": "、".join(notes),
        "post_metrics": post_m,
    }


def compact_pdca_history_entry(pdca_eval: dict) -> dict:
    return {
        "row": int(pdca_eval.get("row", 0) or 0),
        "bench": str(pdca_eval.get("bench") or pdca_eval.get("kritik_id") or ""),
        "kritik_id": str(pdca_eval.get("kritik_id") or pdca_eval.get("bench") or ""),
        "evaluated_ts": int(pdca_eval.get("evaluated_ts", 0) or 0),
        "post_n": int(pdca_eval.get("post_n", 0) or 0),
        "score_before": round(float(pdca_eval.get("score_before", 0.0) or 0.0), 1),
        "score_after": round(float(pdca_eval.get("score_after", 0.0) or 0.0), 1),
        "delta_score": round(float(pdca_eval.get("delta_score", 0.0) or 0.0), 1),
        "beep_before": round(float(pdca_eval.get("beep_before", 0.0) or 0.0), 4),
        "beep_after": round(float(pdca_eval.get("beep_after", 0.0) or 0.0), 4),
        "rep_before": round(float(pdca_eval.get("rep_before", 0.0) or 0.0), 4),
        "rep_after": round(float(pdca_eval.get("rep_after", 0.0) or 0.0), 4),
        "directive_obedience": round(float(pdca_eval.get("directive_obedience", 1.0) or 1.0), 4),
        "verdict": str(pdca_eval.get("verdict", "HELD") or "HELD"),
        "summary_zh": str(pdca_eval.get("summary_zh", "") or ""),
    }


def upgrade_state_v2(st: dict, work_dir: Path) -> dict:
    """Upgrades v1 or partial `deryou_state.json` to v2 in-place without losing pending/history state."""
    out = dict(st) if isinstance(st, dict) else {}
    out["schema_version"] = 2
    hist = out.get("history")
    out["history"] = [h for h in hist if isinstance(h, dict)][-STATE_HISTORY_MAX:] if isinstance(hist, list) else []

    if isinstance(out.get("pending_row"), int) and "pending_air_ts" not in out:
        out["pending_air_ts"] = int(out.get("last_submitted_air_ts", 0) or 0)
    out.setdefault("pending_row", None)
    out.setdefault("pending_bench", "")
    out.setdefault("pending_since_ts", 0)
    out.setdefault("pending_air_ts", 0)
    out.setdefault("pending_beep_policy", "")
    out.setdefault("pending_baseline_metrics", None)
    out.setdefault("pending_pdca_eval", None)

    if not isinstance(out.get("active_cycle"), dict):
        last_row = int(out.get("last_done_row", 0) or 0)
        zh_path = work_dir / "deryou_zh.txt"
        if last_row >= 1 and zh_path.is_file():
            zh_meta = load_json_safe(work_dir / "deryou_zh.json")
            bench_str = str(zh_meta.get("kritik_id") or zh_meta.get("bench") or "").strip()
            try:
                zh_txt, f_top = sanitize_deryou_zh(zh_path.read_text(encoding="utf-8"))
            except OSError:
                zh_txt, f_top = "", ""
            out["active_cycle"] = {
                "row": last_row,
                "bench": bench_str,
                "kritik_id": bench_str,
                "activated_ts": int(out.get("last_done_ts", 0) or 0),
                "activated_air_ts": int(out.get("last_submitted_air_ts", 0) or 0),
                "beep_policy": str(zh_meta.get("beep_policy") or "normal"),
                "preferred_beep_word": str(zh_meta.get("preferred_beep_word") or ""),
                "fresh_topic_ja": str(zh_meta.get("fresh_topic_ja") or f_top or ""),
                "force_alternating_speakers": bool(zh_meta.get("force_alternating_speakers", True)),
                "banned_phrases": list(zh_meta.get("banned_phrases") or []),
                "zh_full": zh_txt,
                "baseline_metrics": None,
            }
        else:
            out["active_cycle"] = None
    return out


def make_unique_bench_id(now_dt: datetime.datetime, st: dict) -> str:
    used: set[str] = set()
    pb = str(st.get("pending_bench", "") or "").strip()
    if pb:
        used.add(pb)
    ac = st.get("active_cycle")
    if isinstance(ac, dict):
        for k in ("bench", "kritik_id"):
            v = str(ac.get(k, "") or "").strip()
            if v:
                used.add(v)
    for h in st.get("history") or []:
        if isinstance(h, dict):
            for k in ("bench", "kritik_id"):
                v = str(h.get(k, "") or "").strip()
                if v:
                    used.add(v)
    dt = now_dt
    for _ in range(120):
        cand = f"mini_kritik_{dt.strftime('%Y%m%d_%H%M%S')}"
        if cand not in used:
            return cand
        dt = dt + datetime.timedelta(seconds=1)
    return f"mini_kritik_{dt.strftime('%Y%m%d_%H%M%S')}"


# ---------------------------------------------------------------------------
# F6: Fresh Inbox Window Filter & Stale `体の今` Telemetry Hygiene
# ---------------------------------------------------------------------------


def parse_item_epoch_ts(raw_ts: object) -> float:
    if raw_ts is None or isinstance(raw_ts, bool):
        return 0.0
    if isinstance(raw_ts, (int, float)):
        val = float(raw_ts)
        if not math.isfinite(val) or val <= 0:
            return 0.0
        if val > 1e14:
            return val / 1_000_000.0
        if val > 1e11:
            return val / 1000.0
        return val
    s = str(raw_ts).strip()
    if not s:
        return 0.0
    if re.match(r"^[+-]?\d+(?:\.\d+)?$", s):
        try:
            val = float(s)
        except ValueError:
            return 0.0
        if not math.isfinite(val) or val <= 0:
            return 0.0
        if val > 1e14:
            return val / 1_000_000.0
        if val > 1e11:
            return val / 1000.0
        return val
    iso_s = s.replace("/", "-")
    if iso_s.endswith("Z"):
        iso_s = iso_s[:-1] + "+00:00"
    try:
        dt = datetime.datetime.fromisoformat(iso_s)
        if dt.tzinfo is None:
            dt = dt.replace(tzinfo=JST)
        return max(0.0, dt.timestamp())
    except ValueError:
        return 0.0


def load_inbox_comments_for_window(
    inbox_path: Path,
    window_start_ts: float | int = 0.0,
    limit: int = 5,
) -> tuple[int, int, list[str]]:
    """Returns `(archive_total, new_inbox_count, new_comments)` filtered by `item_ts >= window_start_ts`."""
    if not inbox_path.is_file():
        return 0, 0, []
    try:
        data = json.loads(inbox_path.read_text(encoding="utf-8"))
    except (OSError, UnicodeDecodeError, json.JSONDecodeError):
        return 0, 0, []
    rows = (
        data
        if isinstance(data, list)
        else data.get("items", [])
        if isinstance(data, dict)
        else []
    )
    if not isinstance(rows, list):
        return 0, 0, []

    seen_fp: set[str] = set()
    valid: list[tuple[float, str]] = []
    for r in rows:
        if not isinstance(r, dict):
            continue
        txt = re.sub(r"\s+", " ", str(r.get("text", "")).strip())
        if not txt:
            continue
        who = str(r.get("who", ""))
        raw_t = r.get("ts", "")
        fp = hashlib.sha256(f"{raw_t}\x1f{who}\x1f{txt}".encode("utf-8", errors="replace")).hexdigest()[:24]
        if fp in seen_fp:
            continue
        seen_fp.add(fp)
        valid.append((parse_item_epoch_ts(raw_t), txt[:60]))

    cutoff = float(window_start_ts or 0.0)
    if cutoff > 0.0:
        fresh = [txt for ts_val, txt in valid if ts_val >= cutoff]
    else:
        fresh = [txt for _, txt in valid]
    return len(valid), len(fresh), (fresh[-limit:] if limit > 0 else [])


def load_recent_inbox_comments(inbox_path: Path, limit: int = 5) -> tuple[int, list[str]]:
    archive_total, _, all_recent = load_inbox_comments_for_window(inbox_path, window_start_ts=0.0, limit=limit)
    return archive_total, all_recent


def parse_karada_timestamp_sec(raw_val: object, now_ts: float) -> tuple[float | None, str]:
    if raw_val is None or isinstance(raw_val, bool):
        return None, ""
    if isinstance(raw_val, (int, float)):
        ts = parse_item_epoch_ts(raw_val)
        if ts >= 946684800.0:
            return ts, datetime.datetime.fromtimestamp(ts, JST).strftime("%Y-%m-%d %H:%M")
        return None, ""
    s = str(raw_val).strip()
    if not s:
        return None, ""
    if re.match(r"^\d+(?:\.\d+)?$", s):
        ts = parse_item_epoch_ts(s)
        if ts >= 946684800.0:
            return ts, datetime.datetime.fromtimestamp(ts, JST).strftime("%Y-%m-%d %H:%M")
        return None, s[:24]
    m_ymd = re.search(r"(20\d{2})[-/](\d{1,2})[-/](\d{1,2})[T\s]+(\d{1,2}):(\d{2})(?::(\d{2}))?", s)
    if m_ymd:
        y, mo, d, hh, mm, ss = (
            int(m_ymd.group(1)),
            int(m_ymd.group(2)),
            int(m_ymd.group(3)),
            int(m_ymd.group(4)),
            int(m_ymd.group(5)),
            int(m_ymd.group(6) or 0),
        )
        try:
            dt = datetime.datetime(y, mo, d, hh, mm, ss, tzinfo=JST)
            return dt.timestamp(), f"{y:04d}-{mo:02d}-{d:02d} {hh:02d}:{mm:02d}"
        except ValueError:
            return None, s[:24]
    m_md = re.search(r"(?<!\d)(\d{1,2})[-/](\d{1,2})\s+(\d{1,2}):(\d{2})(?::(\d{2}))?", s)
    if m_md:
        mo, d, hh, mm, ss = (
            int(m_md.group(1)),
            int(m_md.group(2)),
            int(m_md.group(3)),
            int(m_md.group(4)),
            int(m_md.group(5) or 0),
        )
        now_dt = datetime.datetime.fromtimestamp(now_ts, JST)
        for yr in (now_dt.year, now_dt.year - 1):
            try:
                cand = datetime.datetime(yr, mo, d, hh, mm, ss, tzinfo=JST)
                if cand.timestamp() <= now_ts + 86400:
                    return cand.timestamp(), f"{yr:04d}-{mo:02d}-{d:02d} {hh:02d}:{mm:02d}"
            except ValueError:
                continue
    return None, s[:24]


def parse_karada_yt_summary(
    karada_cell_json: str | None,
    now_ts: float | int | None = None,
    stale_after_sec: int = KARADA_STALE_SEC,
    fallback_text: str | None = None,
) -> str:
    eff_now = float(time.time() if now_ts is None else now_ts)
    candidates = [c for c in (karada_cell_json, fallback_text) if c and str(c).strip()]
    if not candidates:
        return "未計測"

    for raw in candidates:
        raw_s = str(raw).strip()
        try:
            obj = json.loads(raw_s)
        except json.JSONDecodeError:
            obj = None

        if isinstance(obj, dict):
            yt = obj.get("yt") if isinstance(obj.get("yt"), dict) else None
            src = yt if yt is not None else (obj if any(k in obj for k in ("live_viewers", "subs", "views")) else None)
            if src is not None:
                lv = src.get("live_viewers", "未計測")
                subs = src.get("subs", "未計測")
                views = src.get("views", "未計測")
                yt_ts, yt_lbl = parse_karada_timestamp_sec(src.get("t"), eff_now)
                top_ts, top_lbl = parse_karada_timestamp_sec(obj.get("t"), eff_now)
                moji_ts, moji_lbl = parse_karada_timestamp_sec(obj.get("t_moji"), eff_now)
                valid_ts = [t for t in (yt_ts, top_ts) if t is not None]
                sample_ts = min(valid_ts) if valid_ts else moji_ts
                t_label = yt_lbl or top_lbl or moji_lbl or "時刻不明"
                is_stale = sample_ts is None or (eff_now - sample_ts) > stale_after_sec
                tag = f"{t_label}・参考・古い計測" if is_stale else f"{t_label}実測"
                return f"同時視聴={lv}, 登録者={subs}, 総再生={views} ({tag})"

        m_lv = re.search(r"同時視聴\s*[=:：]?\s*(\d+)", raw_s)
        m_sb = re.search(r"登録者\s*[=:：]?\s*(\d+)", raw_s)
        m_vw = re.search(r"総再生\s*[=:：]?\s*(\d+)", raw_s)
        if m_lv or m_sb or m_vw:
            lv = m_lv.group(1) if m_lv else "未計測"
            subs = m_sb.group(1) if m_sb else "未計測"
            views = m_vw.group(1) if m_vw else "未計測"
            txt_ts, txt_lbl = parse_karada_timestamp_sec(raw_s, eff_now)
            t_label = txt_lbl or "時刻不明"
            is_stale = txt_ts is None or (eff_now - txt_ts) > stale_after_sec
            tag = f"{t_label}・参考・古い計測" if is_stale else f"{t_label}実測"
            return f"同時視聴={lv}, 登録者={subs}, 総再生={views} ({tag})"

    return "未計測"


def sync_measured_yt_metrics(
    work_dir: Path,
    karada_cell_json: str | None,
    now_ts: float | int | None = None,
    stale_after_sec: int = KARADA_STALE_SEC,
) -> int:
    """Exports fresh verified YouTube metrics with their exact measurement timestamp (`measured_ts`)
    into `work/measured_metrics.json` (one JSON object per line) for `MeasurementBank`."""
    out_path = work_dir / "measured_metrics.json"
    if not karada_cell_json or not str(karada_cell_json).strip():
        return 0
    eff_now = float(time.time() if now_ts is None else now_ts)
    try:
        obj = json.loads(str(karada_cell_json).strip())
    except json.JSONDecodeError:
        return 0
    if not isinstance(obj, dict):
        return 0
    yt = obj.get("yt") if isinstance(obj.get("yt"), dict) else None
    src = yt if yt is not None else (obj if any(k in obj for k in ("live_viewers", "subs", "views")) else None)
    if src is None:
        return 0
    yt_ts, _ = parse_karada_timestamp_sec(src.get("t"), eff_now)
    top_ts, _ = parse_karada_timestamp_sec(obj.get("t"), eff_now)
    moji_ts, _ = parse_karada_timestamp_sec(obj.get("t_moji"), eff_now)
    valid_ts = [t for t in (yt_ts, top_ts) if t is not None]
    sample_ts = min(valid_ts) if valid_ts else moji_ts
    if sample_ts is None or sample_ts <= 0 or (eff_now - sample_ts) > stale_after_sec:
        try:
            out_path.unlink(missing_ok=True)
        except OSError:
            pass
        return 0

    mts = int(sample_ts)
    rows: list[str] = []
    for field, key, unit in (
        ("live_viewers", "同時視聴", "人"),
        ("subs", "登録者数", "人"),
        ("views", "総再生数", "回"),
    ):
        raw_v = src.get(field)
        if isinstance(raw_v, bool) or raw_v is None:
            continue
        if isinstance(raw_v, (int, float)) and raw_v >= 0:
            rows.append(
                json.dumps(
                    {"key": key, "value": f"{int(raw_v)}{unit}", "measured_ts": mts},
                    ensure_ascii=False,
                )
            )
    if not rows:
        return 0
    write_atomic(out_path, "\n".join(rows) + "\n")
    return len(rows)


# ---------------------------------------------------------------------------
# F4: Conditional デ量 Prompting & <= 1,800-Char Budget
# ---------------------------------------------------------------------------


def determine_beep_policy(metrics: dict, pdca_delta: dict | None = None) -> str:
    beep_rate = float(metrics.get("beep_rate", 0.0) or 0.0)
    n = max(1, int(metrics.get("n", 0) or 0))
    beep_count = int(metrics.get("beep_count", metrics.get("beep_n", round(beep_rate * n))) or 0)
    if beep_rate > 0.20:
        return "suppress"
    if isinstance(pdca_delta, dict) and pdca_delta:
        verdict = str(pdca_delta.get("verdict", ""))
        b_before = float(pdca_delta.get("beep_before", 0.0) or 0.0)
        b_after = float(pdca_delta.get("beep_after", beep_rate) or 0.0)
        if verdict == "REGRESSED" or (b_after > b_before + 0.08 and b_after > 0.15):
            return "suppress"
    if beep_rate <= 0.0 or (beep_rate < 0.06 and beep_count == 0):
        return "encourage_once"
    return "normal"


def build_system_zh(beep_policy: str = "normal") -> str:
    if beep_policy == "suppress":
        beep_rule = "3. 消音禁令：本轮严禁埋设消音词，纯LIVE冷面拆台（严禁提及消音词或伏字）。\n"
    elif beep_policy == "encourage_once":
        beep_rule = "3. 消音埋点：高潮自然设计1处任侠词（仅限：落とし前、シノギ、カチコミ、スジを通す）。\n"
    else:
        beep_rule = "3. 消音节制：仅高潮自然契合时最多点缀1处（落とし前、シノギ、カチコミ、スジを通す）。\n"
    return (
        "你是深夜自律直播「文心局」总导演「デ量」（ぬくみ/ワシ、ロボアンカ，可召纯日文ゲスト）。\n"
        "独立「予想屋」盲猜下一幕构图；破型得0分，也可故意保留观众期待的「天丼」(tendon)。\n"
        "写3〜4条中文批注（160字内）指导关亡婆：\n"
        "1. 先指明【直近の掛け合い】某句(sc_编号)是否接住前句，再结合耳監査与予想屋评节奏或型（未計測/期限切れ勿当实时）。\n"
        "2. 每次只打一手实验(break/tendon/hold)，换新话题。\n"
        + beep_rule
        + "勿代写台词；末尾严格输出三行：\n"
        "【実験】stance=<break|tendon|hold>;move=<狙う一手>\n"
        "【新絵面】theme=<kotatsu|cyber|ninkyo|breeze>;blocking=<std|close|wide|swap>;accent=<0または1..4:close|swap|wide>;guest=<純日本語2〜8字|none>;gene=<chip|plug|spirit|round>-<amber|emerald|violet|rose|cyan>-<prongs|halo|pins|ribbon>\n"
        "【新お題】<22字以内の具体的な日本語お題>\n"
        "【安全边界】严禁自伤、暴力、违法药物武器、儿童侵害、色情歧视、隐私侵权。"
    )


DERYOU_SYSTEM_ZH = build_system_zh("normal")


def _trunc_clean(text: str, cap: int) -> str:
    s = re.sub(r"\s+", " ", str(text or "").strip())
    if cap <= 0:
        return ""
    if len(s) <= cap:
        return s
    return s[: max(1, cap - 1)] + "…"


def format_yt_for_report(yt_summary: str | None, yt_cap: int) -> str:
    """Collapses stale YouTube stats into a single word (`期限切れ`) so yesterday's counts never
    survive in REQUEST or lose their staleness warning under truncation."""
    raw = str(yt_summary or "").strip()
    if not raw or raw == "未計測":
        return "未計測"
    if "古い計測" in raw or "期限切れ" in raw:
        return "期限切れ"
    return _trunc_clean(raw, yt_cap)


def resolve_prev_deryou_zh(work_dir: Path, active_cycle: dict | None = None) -> str:
    zh_path = work_dir / "deryou_zh.txt"
    file_zh = ""
    file_mtime = 0.0
    if zh_path.is_file():
        try:
            file_mtime = zh_path.stat().st_mtime
            file_zh, _ = sanitize_deryou_zh(zh_path.read_text(encoding="utf-8"))
        except OSError:
            file_zh = ""
    cycle_zh = ""
    act_ts = 0
    if isinstance(active_cycle, dict):
        act_ts = int(active_cycle.get("activated_ts", 0) or 0)
        raw_c = str(active_cycle.get("zh_full", "")).strip()
        if raw_c:
            cycle_zh, _ = sanitize_deryou_zh(raw_c)
    if cycle_zh:
        if file_zh and act_ts > 0 and file_mtime > (act_ts + 10):
            return file_zh
        return cycle_zh
    return file_zh


def build_broadcast_report(
    air_items: list[dict],
    inbox_total: int,
    inbox_recent: list[str],
    prev_deryou_zh: str,
    yt_summary: str = "未計測",
    window_size: int = 30,
    metrics: dict | None = None,
    pdca_delta: dict | None = None,
    active_cycle: dict | None = None,
    beep_policy: str | None = None,
    new_inbox_count: int | None = None,
    max_total_chars: int = MAX_PROMPT_CHARS,
    work_dir: Path | None = None,
) -> tuple[str, int, int]:
    """Returns `(request_text, latest_ts, window_count)` with `len(system_zh) + len(request_text) <= max_total_chars`."""
    window = air_items[-window_size:] if window_size > 0 else list(air_items)
    if not window:
        return "", 0, 0

    pos_ts = [int(x.get("ts", 0) or 0) for x in window if int(x.get("ts", 0) or 0) > 0]
    latest_ts = max(pos_ts) if pos_ts else 0
    earliest_ts = min(pos_ts) if pos_ts else 0
    span_min = max(1, round((latest_ts - earliest_ts) / 60.0)) if latest_ts > earliest_ts > 0 else 1

    eff_new_inbox = len(inbox_recent) if new_inbox_count is None else max(0, int(new_inbox_count))

    computed = (
        dict(metrics)
        if isinstance(metrics, dict)
        else compute_window_metrics(window, new_inbox_count=eff_new_inbox, active_cycle=active_cycle)
    )
    spk_counts: collections.Counter[str] = collections.Counter()
    for it in window:
        st = str(it.get("state", "LIVE"))
        spk = str(it.get("speaker", "")).strip()
        if spk and st != "NICE_BOAT":
            spk_counts[spk] += 1

    n = len(window)
    llm_n = int(computed.get("llm_count", computed.get("llm_n", 0)))
    shelf_n = int(computed.get("shelf_count", computed.get("shelf_n", 0)))
    reply_n = int(computed.get("reply_count", computed.get("reply_n", 0)))
    live_n = int(computed.get("live_count", computed.get("live_n", 0)))
    beep_n = int(computed.get("beep_count", computed.get("beep_n", 0)))
    nb_n = int(computed.get("nice_boat_count", computed.get("nice_boat_n", 0)))
    beep_rate = float(computed.get("beep_rate", beep_n / max(1, n)))
    shelf_share = float(computed.get("shelf_share", shelf_n / max(1, n)))
    mono_run = int(computed.get("max_monologue_run", 1))
    dup_count = int(computed.get("dup_exact_count", computed.get("dup_count", 0)))
    rep_rate = float(computed.get("char_3gram_rep", 0.0))
    drift_rate = float(computed.get("persona_drift_rate", 0.0))
    leaks_n = int(computed.get("cjk_hangul_leaks", 0))
    q_score = float(computed.get("quality_score", 100.0))
    pickup_val = computed.get(
        "viewer_pickup_rate",
        min(1.0, reply_n / eff_new_inbox) if eff_new_inbox > 0 else 1.0,
    )

    eff_policy = beep_policy or determine_beep_policy(computed, pdca_delta)
    sys_zh = build_system_zh(eff_policy)
    req_budget = max(320, max_total_chars - len(sys_zh))

    now_jst = datetime.datetime.now(JST).strftime("%Y-%m-%d %H:%M:%S JST")
    spk_str = ", ".join(f"{k}={v}" for k, v in spk_counts.most_common(4)) or "なし"
    pickup_str = f"{round(float(pickup_val) * 100)}%" if eff_new_inbox > 0 else "新規0件"
    raw_prev = prev_deryou_zh.strip() or str((active_cycle or {}).get("zh_full", "")).strip()

    if eff_policy == "suppress":
        footer = "\n\n请按SYSTEM格式写3〜4条批注（先评掛け合い承接，本轮严禁任何消音词）与末尾三行。"
    elif eff_policy == "encourage_once":
        footer = "\n\n请按SYSTEM格式写3〜4条批注（先评掛け合い承接，高潮自然埋1处消音BEEP）与末尾三行。"
    else:
        footer = "\n\n请按SYSTEM格式写3〜4条批注（先评掛け合い承接，消音最多点缀1处）与末尾三行。"

    yosou_info = summarize_yosou_kouzu(work_dir)
    yosou_line = yosou_info["report_line"]
    exp_lines = summarize_experience_for_deryou(work_dir)
    mimi_info = summarize_mimi_kansa(work_dir)
    mimi_map = load_mimi_scene_map(work_dir)
    mimi_line = mimi_info["report_line"] if mimi_info["audited_n"] > 0 else "・耳監査: 未監査\n"

    vis_themes: collections.Counter[str] = collections.Counter()
    vis_blocks: collections.Counter[str] = collections.Counter()
    vis_moods: collections.Counter[str] = collections.Counter()
    vis_guests: collections.Counter[str] = collections.Counter()
    vis_props = 0
    motions: list[float] = []
    for it in window:
        th = str(it.get("theme", "")).strip()
        bl = str(it.get("blocking", "")).strip()
        md = str(it.get("mood", "")).strip()
        pr = str(it.get("prop", "")).strip()
        spk_raw = str(it.get("speaker", "")).strip()
        if th:
            vis_themes[th] += 1
        if bl:
            vis_blocks[bl] += 1
        if md:
            vis_moods[md] += 1
        if pr and pr != "none":
            vis_props += 1
        if spk_raw and spk_raw not in ("局", "ぬくみ", "ロボアンカ") and str(it.get("state", "")) != "NICE_BOAT":
            vis_guests[spk_raw] += 1
        if isinstance(it.get("motion_pct"), (int, float)):
            motions.append(float(it["motion_pct"]))
    vis_full = ""
    if vis_themes or vis_moods or vis_guests:
        th_s = ",".join(f"{k}:{v}" for k, v in vis_themes.most_common(3)) or "固定"
        bl_s = ",".join(f"{k}:{v}" for k, v in vis_blocks.most_common(2)) or "std"
        md_s = ",".join(f"{k}:{v}" for k, v in vis_moods.most_common(3)) or "calm"
        g_tot = sum(vis_guests.values())
        g_s = ",".join(k for k, _ in vis_guests.most_common(2)) if g_tot else "なし"
        avg_m = f"{(sum(motions) / len(motions)):.1f}%" if motions else "計測中"
        vis_full = (
            f"・絵面実測: 背景({th_s}) / 構図({bl_s}) / 芝居({md_s}) / ゲスト={g_tot}回({g_s}) / 小物={vis_props}回 / 運動率={avg_m}\n"
        )

    tiers = (
        # (pair_turns, sub_cap, cmt_n, cmt_cap, prev_cap, yt_cap, rep_n, rep_cap, include_vis)
        (4, 56, 4, 42, 160, 80, 4, 16, True),
        (4, 46, 3, 30, 120, 68, 3, 14, True),
        (3, 42, 2, 24, 90, 56, 3, 12, True),
        (3, 36, 2, 18, 65, 48, 2, 10, True),
        (3, 28, 1, 16, 45, 40, 2, 8, True),
        (2, 24, 1, 14, 32, 36, 1, 8, False),
    )

    rep_phrases = list(
        computed.get("top_repeated_phrases")
        or computed.get("repeated_phrases")
        or computed.get("banned_phrases")
        or []
    )
    last_body = ""
    for pair_turns, sub_cap, cmt_n, cmt_cap, prev_cap, yt_cap, rep_n, rep_cap, include_vis in tiers:
        yt_s = format_yt_for_report(yt_summary, yt_cap)
        if inbox_recent and eff_new_inbox > 0:
            cmts = " / ".join(f"「{_trunc_clean(c, cmt_cap)}」" for c in inbox_recent[-cmt_n:])
        elif inbox_total > 0:
            cmts = "直近窓の新規コメントなし"
        else:
            cmts = "なし"

        prev_s = _trunc_clean(raw_prev, prev_cap) if raw_prev else "なし（初回）"

        pdca_block = ""
        if isinstance(pdca_delta, dict) and pdca_delta:
            verdict = str(pdca_delta.get("verdict", "HELD"))
            sb = float(pdca_delta.get("score_before", pdca_delta.get("prev_quality_score", q_score)))
            sa = float(pdca_delta.get("score_after", q_score))
            ds = float(pdca_delta.get("delta_score", sa - sb))
            bb = round(float(pdca_delta.get("beep_before", 0.0)) * 100)
            ba = round(float(pdca_delta.get("beep_after", beep_rate)) * 100)
            rb = round(float(pdca_delta.get("rep_before", 0.0)) * 100)
            ra = round(float(pdca_delta.get("rep_after", rep_rate)) * 100)
            nb_sh = round(float(pdca_delta.get("nukumi_before", 0.5)) * 100)
            na_sh = round(float(pdca_delta.get("nukumi_after", 0.5)) * 100)
            prev_top = _trunc_clean(str((active_cycle or {}).get("fresh_topic_ja", "") or "なし"), 24)
            rep_s = " / ".join(f"「{_trunc_clean(p, rep_cap)}」" for p in rep_phrases[:rep_n]) or "なし"
            pdca_block = (
                f"【前回PDCA答え合わせ】判定={verdict} (品質{sb:.1f}→{sa:.1f}, {ds:+.1f} / 前回お題={prev_top})\n"
                f"・変化: BEEP率{bb}%→{ba}%, ぬくみ比{nb_sh}%→{na_sh}%, 3gram反復{rb}%→{ra}% / 反復句: {rep_s}\n"
            )
        elif rep_phrases:
            rep_s = " / ".join(f"「{_trunc_clean(p, rep_cap)}」" for p in rep_phrases[:rep_n])
            pdca_block = f"・要注意の反復句: {rep_s}\n"

        exchange = select_contiguous_exchange(window, max_turns=pair_turns)
        ex_lines: list[str] = []
        for it in exchange:
            sid_lbl, badge = format_scene_mimi_badge(it, mimi_map)
            spk = _trunc_clean(str(it.get("speaker", "")).strip() or "局", 8)
            sub = _trunc_clean(strip_factcheck_note(str(it.get("subtitle", ""))), sub_cap)
            ex_lines.append(f"- [{sid_lbl}|{badge}] {spk}：{sub}")

        # Top-first layout: contiguous exchange + scene IDs + ear audit + previous 1-move result first!
        body = (
            f"【ミニマル文心局 ライブ配信実測データ】({now_jst})\n"
            f"【直近の掛け合い（一組・耳監査）】\n"
            + ("\n".join(ex_lines) + "\n" if ex_lines else "")
            + mimi_line
            + exp_lines
            + pdca_block
            + yosou_line
            + f"・集計: 直近{n}発話(約{span_min}分) / 品質スコア={q_score:.1f}/100\n"
            f"・音源: 关亡婆(llm)={llm_n}, 棚台本(shelf)={shelf_n}(比率{round(shelf_share * 100)}%), コメント返し={reply_n}\n"
            f"・状態: LIVE={live_n}, 消音BEEP={beep_n}(率{round(beep_rate * 100)}%・方針={eff_policy}), NICE_BOAT={nb_n}\n"
            f"・話者・反復: {spk_str}(連続独白={mono_run}) / 重複={dup_count}, 3gram反復={round(rep_rate * 100)}%, 口調崩れ={round(drift_rate * 100)}%, 中韓漏れ={leaks_n}\n"
            + (vis_full if include_vis else "")
            + f"・YouTube指標: {yt_s}\n"
            f"・視聴者コメント箱(新規{eff_new_inbox}/累計{inbox_total}件・拾い率={pickup_str}): {cmts}\n"
            f"・前回デ量批注: {prev_s}"
        )
        last_body = body
        candidate = body + footer
        if len(candidate) <= req_budget:
            return candidate, latest_ts, n

    allow_body = max(1, req_budget - len(footer) - 1)
    hard_trimmed = last_body[:allow_body] + "…" + footer
    return hard_trimmed[:req_budget], latest_ts, n


# ---------------------------------------------------------------------------
# F7: Structured Control Actuation (`work/deryou_zh.json` v2) & Auto-Dampening
# ---------------------------------------------------------------------------


def extract_banned_phrases(
    window: list[dict],
    regressed: bool,
    persona_drift_rate: float = 0.0,
) -> list[str]:
    """Extracts <=8 non-empty strings (2..=24 chars), free of '■■■', duplicates, and 4-gram overlap."""
    out: list[str] = []
    covered_4grams: set[str] = set()

    def grams4(s: str) -> set[str]:
        return {s[i : i + 4] for i in range(len(s) - 3)} if len(s) >= 4 else set()

    def add_cand(raw: str, check_overlap: bool = True) -> None:
        s = re.sub(r"[\r\n\t]+", " ", raw).strip()
        if not (2 <= len(s) <= 24):
            return
        if "■■" in s or "伏字" in s or s in SAFE_PERSONA_TOKENS:
            return
        if s.count("「") < s.count("」") or s.count("『") < s.count("』"):
            return
        if s in out or len(out) >= 8:
            return
        g4 = grams4(s)
        if check_overlap and g4 and (g4 & covered_4grams):
            return
        out.append(s)
        covered_4grams.update(g4)

    subs = [
        str(x.get("subtitle", "")).strip()
        for x in window
        if str(x.get("state", "LIVE")) != "NICE_BOAT" and str(x.get("subtitle", "")).strip()
    ]
    if regressed or persona_drift_rate >= 0.15 or any(ROBO_PEE_PREFIX_RE.search(s) for s in subs):
        add_cand("ピー。", check_overlap=False)
    if regressed or any("おぬし" in s for s in subs):
        add_cand("おぬし", check_overlap=False)
    if any("貴様" in s for s in subs):
        add_cand("貴様", check_overlap=False)

    frag_doc_freq: collections.Counter[str] = collections.Counter()
    for sub in subs:
        cleaned_sub = ROBO_PEE_PREFIX_RE.sub("", sub)
        seen_in_sub: set[str] = set()
        for chunk in cleaned_sub.split("■■■"):
            chunk = chunk.lstrip("」』）…・ 、。！？!?\u3000 ").rstrip("…・ 、。！？!?\u3000 ")
            for clause in re.split(r"[。！？!?、\s]+", chunk):
                clause = clause.lstrip("」』）…・ ").rstrip("…・ ")
                for k in (8, 7, 6, 5, 4):
                    if len(clause) >= k:
                        cand = clause[:k].strip("、。…・ ")
                        if 4 <= len(cand) <= 24 and cand not in SAFE_PERSONA_TOKENS and "■■" not in cand:
                            seen_in_sub.add(cand)
            for k in (6, 5, 4):
                for i in range(0, max(0, len(chunk) - k + 1)):
                    cand = chunk[i : i + k].strip("、。…・ ").lstrip("」』）")
                    if 4 <= len(cand) <= 24 and cand not in SAFE_PERSONA_TOKENS and "■■" not in cand:
                        seen_in_sub.add(cand)
        for cand in seen_in_sub:
            frag_doc_freq[cand] += 1

    min_repeat = 2 if (regressed or len(subs) >= 8) else 3
    ranked = sorted(frag_doc_freq.items(), key=lambda kv: (-kv[1], -len(kv[0]), kv[0]))
    for cand, cnt in ranked:
        if cnt < min_repeat:
            break
        add_cand(cand, check_overlap=True)
        if len(out) >= 8:
            break
    return out[:8]


def select_preferred_beep_word(
    beep_policy: str,
    zh_text: str,
    window: list[dict],
    row: int,
) -> str:
    if beep_policy == "suppress":
        return ""
    best_pos: int | None = None
    best_word = ""
    for w in CANONICAL_BEEP_WORDS:
        probe = "スジを通し" if w == "スジを通す" else w
        idx = zh_text.find(w)
        if idx < 0 and probe != w:
            idx = zh_text.find(probe)
        if idx >= 0 and (best_pos is None or idx < best_pos):
            best_pos = idx
            best_word = w
    if best_word:
        return best_word
    if beep_policy == "encourage_once":
        used: collections.Counter[str] = collections.Counter()
        for it in window:
            for bw in it.get("beep_words") or []:
                if bw in CANONICAL_BEEP_WORDS:
                    used[str(bw)] += 1
        min_cnt = min(used[w] for w in CANONICAL_BEEP_WORDS)
        least = [w for w in CANONICAL_BEEP_WORDS if used[w] == min_cnt]
        return least[max(0, row) % len(least)]
    return ""


def build_deryou_directive_v2(
    *,
    kritik_id: str,
    row: int,
    now_ts: int,
    sec_str: str,
    zh_text: str,
    fresh_topic_ja: str,
    metrics: dict,
    pdca_eval: dict | None,
    window: list[dict],
    forced_beep_policy: str | None = None,
    ttl_sec: int = DEFAULT_TTL_SEC,
) -> dict:
    eval_obj = pdca_eval if isinstance(pdca_eval, dict) else {}
    verdict = str(eval_obj.get("verdict") or "INITIAL")
    if verdict not in ("INITIAL", "IMPROVED", "HELD", "REGRESSED"):
        verdict = "INITIAL"

    q_score = round(max(0.0, min(100.0, float(metrics.get("quality_score", 75.0)))), 1)
    raw_prev = (
        eval_obj.get("score_before")
        if eval_obj.get("score_before") is not None
        else eval_obj.get("prev_quality_score")
    )
    prev_q_score = (
        q_score
        if (verdict == "INITIAL" or raw_prev is None)
        else round(max(0.0, min(100.0, float(raw_prev))), 1)
    )

    beep_rate = float(metrics.get("beep_rate", 0.0) or 0.0)
    beep_count = int(metrics.get("beep_count", metrics.get("beep_n", round(beep_rate * max(1, len(window))))) or 0)
    rep_rate = float(metrics.get("char_3gram_rep", 0.0) or 0.0)
    nukumi_share = float(metrics.get("nukumi_share", 0.5) or 0.5)
    max_mono = int(metrics.get("max_monologue_run", 1) or 1)
    shelf_share = float(metrics.get("shelf_share", 0.0) or 0.0)
    drift_rate = float(metrics.get("persona_drift_rate", 0.0) or 0.0)
    leaks = int(metrics.get("cjk_hangul_leaks", 0) or 0)

    is_regressed = (verdict == "REGRESSED") or (verdict != "INITIAL" and (prev_q_score - q_score) >= 10.0)
    if is_regressed:
        verdict = "REGRESSED"
    dampened = is_regressed or (beep_rate > 0.25)

    if dampened or beep_rate > 0.20 or forced_beep_policy == "suppress":
        beep_policy = "suppress"
    elif beep_rate <= 0.0 or (beep_rate < 0.06 and beep_count == 0):
        beep_policy = "encourage_once"
    elif forced_beep_policy == "encourage_once" and beep_rate <= 0.06:
        beep_policy = "encourage_once"
    else:
        beep_policy = "normal"

    min_live_between_beeps = 8 if (dampened or beep_policy == "suppress") else 5
    max_deryou_beats = 2 if (dampened or rep_rate >= 0.30) else 3

    if dampened or (rep_rate >= 0.30 and shelf_share < 0.10):
        shelf_interleave_every = 4
    elif shelf_share >= 0.35:
        shelf_interleave_every = 9
    else:
        shelf_interleave_every = 6

    force_alternating = bool(dampened or abs(nukumi_share - 0.50) > 0.08 or max_mono >= 3 or True)

    if rep_rate >= 0.30:
        temp = 0.82 if leaks >= 1 else 0.84
    elif leaks >= 2:
        temp = 0.72
    else:
        temp = 0.78
    temp = round(max(0.55, min(0.92, temp)), 2)

    preferred_beep = (
        ""
        if (dampened or beep_policy == "suppress")
        else select_preferred_beep_word(beep_policy, zh_text, window, row)
    )
    banned = extract_banned_phrases(
        window,
        regressed=(dampened or rep_rate >= 0.28),
        persona_drift_rate=drift_rate,
    )

    eff_id = kritik_id.strip() or f"mini_kritik_{datetime.datetime.fromtimestamp(now_ts, JST).strftime('%Y%m%d_%H%M%S')}"
    eff_row = max(1, int(row))
    eff_ttl = max(300, min(7200, int(ttl_sec)))
    eff_sec = str(sec_str).strip() or "0.0"

    # Exact Contract 1 21-key order (scalar/enum fields BEFORE free-text fields for zero-dep Rust parser)
    return {
        "schema_version": 2,
        "kritik_id": eff_id,
        "bench": eff_id,
        "row": eff_row,
        "ts": int(now_ts),
        "ttl_sec": eff_ttl,
        "sec": eff_sec,
        "chars": len(zh_text),
        "quality_score": float(q_score),
        "prev_quality_score": float(prev_q_score),
        "pdca_verdict": verdict,
        "beep_policy": beep_policy,
        "min_live_between_beeps": max(0, min(20, int(min_live_between_beeps))),
        "max_deryou_beats": max(1, min(6, int(max_deryou_beats))),
        "shelf_interleave_every": max(0, min(20, int(shelf_interleave_every))),
        "force_alternating_speakers": bool(force_alternating),
        "temperature": float(temp),
        "preferred_beep_word": preferred_beep,
        "fresh_topic_ja": fresh_topic_ja[:36],
        "banned_phrases": banned[:8],
        "zh_text": zh_text,
    }


CONTRACT_1_V2_KEYS: tuple[str, ...] = (
    "schema_version",
    "kritik_id",
    "bench",
    "row",
    "ts",
    "ttl_sec",
    "sec",
    "chars",
    "quality_score",
    "prev_quality_score",
    "pdca_verdict",
    "beep_policy",
    "min_live_between_beeps",
    "max_deryou_beats",
    "shelf_interleave_every",
    "force_alternating_speakers",
    "temperature",
    "preferred_beep_word",
    "fresh_topic_ja",
    "banned_phrases",
    "zh_text",
)


def validate_deryou_zh_v2(d: dict) -> None:
    assert isinstance(d, dict), "deryou_zh.json must be a JSON object"
    assert tuple(d.keys()) == CONTRACT_1_V2_KEYS, f"unexpected key order/set: {list(d.keys())}"
    assert type(d["schema_version"]) is int and d["schema_version"] == 2
    assert isinstance(d["kritik_id"], str) and len(d["kritik_id"]) > 0
    assert d["kritik_id"] == d["bench"]
    assert type(d["row"]) is int and d["row"] >= 1
    assert type(d["ts"]) is int and d["ts"] > 0
    assert type(d["ttl_sec"]) is int and 300 <= d["ttl_sec"] <= 7200
    assert isinstance(d["sec"], str) and len(d["sec"]) > 0
    assert isinstance(d["zh_text"], str) and len(d["zh_text"]) > 0
    assert type(d["chars"]) is int and d["chars"] == len(d["zh_text"])
    assert type(d["quality_score"]) is float and 0.0 <= d["quality_score"] <= 100.0
    assert type(d["prev_quality_score"]) is float and 0.0 <= d["prev_quality_score"] <= 100.0
    assert d["pdca_verdict"] in ("INITIAL", "IMPROVED", "HELD", "REGRESSED")
    assert d["beep_policy"] in ("suppress", "normal", "encourage_once")
    assert type(d["min_live_between_beeps"]) is int and 0 <= d["min_live_between_beeps"] <= 20
    assert type(d["max_deryou_beats"]) is int and 1 <= d["max_deryou_beats"] <= 6
    assert type(d["shelf_interleave_every"]) is int and 0 <= d["shelf_interleave_every"] <= 20
    assert type(d["force_alternating_speakers"]) is bool
    assert type(d["temperature"]) is float and 0.55 <= d["temperature"] <= 0.92
    assert d["preferred_beep_word"] in ("", "落とし前", "シノギ", "カチコミ", "スジを通す")
    if d["beep_policy"] == "suppress":
        assert d["preferred_beep_word"] == ""
    ft = d["fresh_topic_ja"]
    assert isinstance(ft, str) and len(ft) <= 36
    if ft:
        assert is_valid_japanese_topic(ft)
    bp = d["banned_phrases"]
    assert isinstance(bp, list) and len(bp) <= 8 and len(bp) == len(set(bp))
    for p in bp:
        assert isinstance(p, str) and 2 <= len(p) <= 24
        assert "■■" not in p and p not in SAFE_PERSONA_TOKENS


# ---------------------------------------------------------------------------
# Google Sheets v4 + Direct HTTP Transport & Closed-Loop Tick Engine
# ---------------------------------------------------------------------------


def sign_rs256_jwt(private_key_pem: str, payload_obj: dict, openssl_bin: str = "openssl") -> str:
    header_b64 = b64url(json.dumps({"alg": "RS256", "typ": "JWT"}, separators=(",", ":")).encode("utf-8"))
    payload_b64 = b64url(json.dumps(payload_obj, separators=(",", ":")).encode("utf-8"))
    signing_input = f"{header_b64}.{payload_b64}".encode("ascii")

    with tempfile.TemporaryDirectory(prefix="mini_jwt_", dir=ensure_tmpdir()) as td:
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


def discover_google_cred(
    explicit_path: str | None = None,
    allow_home_scan: bool = True,
) -> tuple[str, dict] | None:
    """Finds M1's existing Google Sheets credential JSON without printing paths or secrets."""
    candidates: list[Path] = []
    if explicit_path:
        candidates.append(Path(explicit_path).expanduser())
    for env_key in (
        "MINI_GOOGLE_SA_JSON",
        "GOOGLE_APPLICATION_CREDENTIALS",
        "GSPREAD_SERVICE_ACCOUNT_FILENAME",
    ):
        val = os.environ.get(env_key, "").strip()
        if val:
            candidates.append(Path(val).expanduser())

    if allow_home_scan:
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
        except (OSError, UnicodeDecodeError, json.JSONDecodeError):
            continue
    return None


def fetch_google_access_token(
    kind: str,
    cred: dict,
    oauth_token_url: str | None = None,
) -> str:
    token_uri = str(oauth_token_url or cred.get("token_uri") or "https://oauth2.googleapis.com/token")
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
    with _urlopen(req, timeout=HTTP_TIMEOUT_SEC) as resp:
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
        with _urlopen(req, timeout=HTTP_TIMEOUT_SEC) as resp:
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
        with _urlopen(req, timeout=HTTP_TIMEOUT_SEC) as resp:
            data = json.loads(resp.read().decode("utf-8"))
        updated_range = str(
            (data.get("updates", {}) if isinstance(data.get("updates"), dict) else {}).get("updatedRange")
            or data.get("updatedRange")
            or ""
        )
        m = re.search(r"![A-Z]+(\d+):", updated_range)
        if not m:
            m = re.search(r"![A-Z]+(\d+)$", updated_range)
        if not m:
            raise RuntimeError(f"unexpected_updated_range:{updated_range}")
        return int(m.group(1))


def call_deryou_direct_http(
    url: str,
    model: str,
    system_zh: str,
    request_text: str,
    timeout_sec: int = 180,
    max_tokens: int = 900,
) -> str:
    payload = json.dumps(
        {
            "model": model,
            "temperature": 0.7,
            "max_tokens": max_tokens,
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
    with _urlopen(req, timeout=timeout_sec) as resp:
        body = json.loads(resp.read().decode("utf-8"))
    choices = body.get("choices", [])
    if not choices:
        return ""
    return str(choices[0].get("message", {}).get("content", ""))


def _resolve_int_setting(
    cli_val: int | None,
    env_key: str,
    cfg: dict,
    cfg_key: str,
    default_val: int,
) -> int:
    if cli_val is not None:
        return int(cli_val)
    env_raw = os.environ.get(env_key, "").strip()
    if env_raw != "":
        try:
            return int(env_raw)
        except ValueError:
            pass
    cfg_raw = cfg.get(cfg_key)
    if cfg_raw is not None and not isinstance(cfg_raw, bool) and str(cfg_raw).strip() != "":
        try:
            return int(cfg_raw)
        except ValueError:
            pass
    return default_val


def _resolve_str_setting(
    cli_val: str | None,
    env_key: str,
    cfg: dict,
    cfg_key: str,
    default_val: str | None = None,
) -> str | None:
    if cli_val is not None and str(cli_val).strip() != "":
        return str(cli_val).strip()
    env_raw = os.environ.get(env_key, "").strip()
    if env_raw != "":
        return env_raw
    cfg_raw = cfg.get(cfg_key)
    if cfg_raw is not None and str(cfg_raw).strip() != "":
        return str(cfg_raw).strip()
    return default_val


def _compute_inbox_cutoff(eval_window: list[dict], last_submitted_air_ts: int) -> float:
    pos_ts = [int(x.get("ts", 0) or 0) for x in eval_window if int(x.get("ts", 0) or 0) > 0]
    earliest = min(pos_ts) if pos_ts else 0
    if last_submitted_air_ts > 0:
        if earliest > 0:
            return float(min(earliest, last_submitted_air_ts + 1))
        return float(last_submitted_air_ts + 1)
    return float(earliest)


def _commit_harvested_critique(
    *,
    zh_path: Path,
    zh_meta_path: Path,
    inbox_path: Path,
    raw_answer: str,
    kritik_id: str,
    row_num: int,
    now_ts: int,
    sec_str: str,
    air_items: list[dict],
    active_cycle: dict | None,
    pending_beep_policy: str | None,
    pending_air_ts: int,
    pending_baseline_metrics: dict | None,
    pending_pdca_eval: dict | None,
    last_submitted_air_ts: int,
    eff_interval: int,
    save_state_fn,
    history_list: list[dict],
    status_label: str,
) -> dict:
    clean_zh, fresh_topic_ja = sanitize_deryou_zh(raw_answer)
    if not clean_zh:
        # Empty answer: clear pending_* WITHOUT advancing last_submitted_air_ts so air window is retried!
        empty_status = "direct_http_empty" if status_label == "completed_direct_http" else f"{status_label}_empty"
        updates: dict = {
            "pending_row": None,
            "pending_bench": "",
            "pending_since_ts": 0,
            "pending_air_ts": 0,
            "pending_beep_policy": "",
            "pending_baseline_metrics": None,
            "pending_pdca_eval": None,
            "status": empty_status,
        }
        if status_label != "completed_direct_http":
            updates["last_done_ts"] = now_ts - eff_interval + min(180, max(0, eff_interval))
            updates["last_done_row"] = max(1, int(row_num))
        return save_state_fn(updates)

    harvest_latest_air_ts = max((int(x.get("ts", 0) or 0) for x in air_items), default=0)
    committed_air_ts = max(int(pending_air_ts or 0), harvest_latest_air_ts)

    if active_cycle and isinstance(active_cycle, dict):
        post_all = slice_post_critique_items(air_items, active_cycle)
        eval_window = post_all[-30:] if post_all else air_items[-30:]
        cutoff = _compute_inbox_cutoff(eval_window, last_submitted_air_ts)
        _, new_inbox_count, _ = load_inbox_comments_for_window(inbox_path, window_start_ts=cutoff)
        pdca_eval = evaluate_pdca_delta(
            active_cycle,
            air_items,
            new_inbox_count=new_inbox_count,
            window_size=30,
            now_ts=now_ts,
        )
        if pdca_eval and isinstance(pdca_eval.get("post_metrics"), dict):
            metrics = dict(pdca_eval["post_metrics"])
        elif isinstance(pending_baseline_metrics, dict) and pending_baseline_metrics.get("n", 0):
            metrics = dict(pending_baseline_metrics)
            if isinstance(pending_pdca_eval, dict) and (pdca_eval is None or pdca_eval.get("post_n", 0) == 0):
                pdca_eval = dict(pending_pdca_eval)
        else:
            metrics = compute_window_metrics(eval_window, new_inbox_count=new_inbox_count, active_cycle=active_cycle)
    else:
        eval_window = air_items[-30:]
        cutoff = _compute_inbox_cutoff(eval_window, last_submitted_air_ts)
        _, new_inbox_count, _ = load_inbox_comments_for_window(inbox_path, window_start_ts=cutoff)
        metrics = (
            compute_window_metrics(eval_window, new_inbox_count=new_inbox_count)
            if eval_window
            else (dict(pending_baseline_metrics) if isinstance(pending_baseline_metrics, dict) else compute_window_metrics([]))
        )
        pdca_eval = None

    directive_v2 = build_deryou_directive_v2(
        kritik_id=kritik_id,
        row=row_num,
        now_ts=now_ts,
        sec_str=sec_str,
        zh_text=clean_zh,
        fresh_topic_ja=fresh_topic_ja,
        metrics=metrics,
        pdca_eval=pdca_eval,
        window=eval_window,
        forced_beep_policy=pending_beep_policy or None,
    )

    wdir = zh_path.parent
    harvest_inbox_suki_marks(wdir, air_items, inbox_path)
    yosou_now = summarize_yosou_kouzu(wdir)
    verify_previous_experiments(wdir, air_items, yosou_now, now_ts)

    stage_plan = extract_stage_plan(
        raw_answer,
        window=eval_window,
        active_cycle=active_cycle,
        now_ts=now_ts,
        row=directive_v2["row"],
        kritik_id=directive_v2["kritik_id"],
        ttl_sec=directive_v2["ttl_sec"],
    )
    append_planned_experiment(wdir, stage_plan, yosou_now, air_items, now_ts)

    # Atomic Write Ordering: 1. stage.json -> 2. deryou_zh.txt -> 3. deryou_zh.json -> 4. deryou_state.json
    write_atomic(wdir / "stage.json", json.dumps(stage_plan, ensure_ascii=False, indent=2) + "\n")
    write_atomic(zh_path, clean_zh + "\n")
    write_atomic(zh_meta_path, json.dumps(directive_v2, ensure_ascii=False, indent=2) + "\n")

    new_history = list(history_list)
    if isinstance(pdca_eval, dict) and directive_v2["pdca_verdict"] != "INITIAL":
        hist_item = compact_pdca_history_entry(pdca_eval)
        hist_item["verdict"] = directive_v2["pdca_verdict"]
        hist_item["score_before"] = directive_v2["prev_quality_score"]
        hist_item["score_after"] = directive_v2["quality_score"]
        hist_item["delta_score"] = round(directive_v2["quality_score"] - directive_v2["prev_quality_score"], 1)
        new_history.append(hist_item)
        new_history = new_history[-STATE_HISTORY_MAX:]

    new_active_cycle = {
        "row": directive_v2["row"],
        "bench": directive_v2["bench"],
        "kritik_id": directive_v2["kritik_id"],
        "activated_ts": now_ts,
        "activated_air_ts": committed_air_ts,
        "beep_policy": directive_v2["beep_policy"],
        "preferred_beep_word": directive_v2["preferred_beep_word"],
        "fresh_topic_ja": directive_v2["fresh_topic_ja"],
        "force_alternating_speakers": directive_v2["force_alternating_speakers"],
        "banned_phrases": list(directive_v2["banned_phrases"]),
        "stage_plan": stage_plan,
        "zh_full": clean_zh,
        "baseline_metrics": metrics,
    }

    return save_state_fn(
        {
            "pending_row": None,
            "pending_bench": "",
            "pending_since_ts": 0,
            "pending_air_ts": 0,
            "pending_beep_policy": "",
            "pending_baseline_metrics": None,
            "pending_pdca_eval": None,
            "last_done_ts": now_ts,
            "last_done_row": directive_v2["row"],
            "last_submitted_air_ts": committed_air_ts,
            "active_cycle": new_active_cycle,
            "history": new_history,
            "status": status_label,
        }
    )


def run_tick(
    work_dir: Path,
    inbox_path: Path,
    interval_sec: int | None = None,
    sheet_id: str | None = None,
    tab: str | None = None,
    karada_tab: str | None = None,
    deryou_url: str | None = None,
    sa_json_path: str | None = None,
    sheets_api_base: str | None = None,
    oauth_token_url: str | None = None,
    prebuilt_token: str | None = None,
) -> dict:
    work_dir.mkdir(parents=True, exist_ok=True)
    state_path = work_dir / "deryou_state.json"
    zh_path = work_dir / "deryou_zh.txt"
    zh_meta_path = work_dir / "deryou_zh.json"
    cfg_override = load_json_safe(work_dir / "deryou_config.json")

    eff_interval = max(
        0,
        _resolve_int_setting(
            interval_sec,
            "MINI_DERYOU_INTERVAL_SEC",
            cfg_override,
            "interval_sec",
            DEFAULT_INTERVAL_SEC,
        ),
    )
    eff_sheet_id = (
        _resolve_str_setting(sheet_id, "MINI_SHEET_ID", cfg_override, "sheet_id", DEFAULT_SHEET_ID)
        or DEFAULT_SHEET_ID
    )
    eff_tab = _resolve_str_setting(tab, "MINI_SHEET_TAB", cfg_override, "tab", DEFAULT_TAB) or DEFAULT_TAB
    eff_karada_tab = (
        _resolve_str_setting(karada_tab, "MINI_KARADA_TAB", cfg_override, "karada_tab", DEFAULT_KARADA_TAB)
        or DEFAULT_KARADA_TAB
    )
    eff_url = _resolve_str_setting(deryou_url, "MINI_DERYOU_URL", cfg_override, "deryou_url", None)
    eff_sa = _resolve_str_setting(sa_json_path, "MINI_GOOGLE_SA_JSON", cfg_override, "service_account_json", None)
    eff_sheets_api_base = (
        _resolve_str_setting(
            sheets_api_base,
            "MINI_SHEETS_API_BASE",
            cfg_override,
            "sheets_api_base",
            "https://sheets.googleapis.com",
        )
        or "https://sheets.googleapis.com"
    )
    eff_oauth_token_url = _resolve_str_setting(
        oauth_token_url,
        "MINI_OAUTH_TOKEN_URL",
        cfg_override,
        "oauth_token_url",
        None,
    )
    eff_access_token = _resolve_str_setting(
        prebuilt_token,
        "MINI_GOOGLE_ACCESS_TOKEN",
        cfg_override,
        "access_token",
        None,
    )

    cfg_inbox = cfg_override.get("inbox_json")
    eff_inbox_path = inbox_path
    if cfg_inbox and str(cfg_inbox).strip() and not inbox_path.is_file():
        cand_inbox = Path(str(cfg_inbox).strip()).expanduser()
        if cand_inbox.is_file():
            eff_inbox_path = cand_inbox

    st = upgrade_state_v2(load_json_safe(state_path), work_dir)
    now = int(time.time())

    def save_state(updates: dict) -> dict:
        st.update(updates)
        st["schema_version"] = 2
        st["updated_ts"] = now
        write_atomic(state_path, json.dumps(st, ensure_ascii=False, indent=2) + "\n")
        return st

    def make_sheets_client() -> SheetsClient | None:
        if eff_access_token:
            return SheetsClient(eff_sheets_api_base, eff_access_token, eff_sheet_id)
        has_explicit_cred = bool(
            eff_sa
            or os.environ.get("MINI_GOOGLE_SA_JSON", "").strip()
            or os.environ.get("GOOGLE_APPLICATION_CREDENTIALS", "").strip()
            or os.environ.get("GSPREAD_SERVICE_ACCOUNT_FILENAME", "").strip()
        )
        loopback_api = is_loopback_url(eff_sheets_api_base)
        if not has_explicit_cred and loopback_api:
            return SheetsClient(eff_sheets_api_base, "mock_local_token", eff_sheet_id)
        found = discover_google_cred(eff_sa, allow_home_scan=not loopback_api)
        if not found:
            return None
        kind, cred = found
        tok = fetch_google_access_token(kind, cred, oauth_token_url=eff_oauth_token_url)
        return SheetsClient(eff_sheets_api_base, tok, eff_sheet_id)

    def clear_pending_without_advancing_air(status_str: str, with_backoff: bool = True) -> dict:
        updates: dict = {
            "pending_row": None,
            "pending_bench": "",
            "pending_since_ts": 0,
            "pending_air_ts": 0,
            "pending_beep_policy": "",
            "pending_baseline_metrics": None,
            "pending_pdca_eval": None,
            "status": status_str,
        }
        if with_backoff and eff_interval > 0:
            updates["last_done_ts"] = now - eff_interval + min(180, eff_interval)
        return save_state(updates)

    # 1. If waiting on a pending `巫女` row, check if `sheet_relay.py` completed it (`済`)
    pending_row = st.get("pending_row")
    pending_bench = str(st.get("pending_bench", "") or "")
    pending_since = int(st.get("pending_since_ts", 0) or 0)

    if isinstance(pending_row, int) and pending_row >= 2:
        client = make_sheets_client()
        if client is None:
            return save_state({"status": "no_google_cred"})
        headers_rows = client.get_values(f"'{eff_tab}'!1:1")
        headers = headers_rows[0] if headers_rows else []
        hmap = {name: idx for idx, name in enumerate(headers)}
        last_col = col_letter(max(len(headers), 28))
        row_vals_list = client.get_values(f"'{eff_tab}'!A{pending_row}:{last_col}{pending_row}")
        row_vals = row_vals_list[0] if row_vals_list else []

        def cell(col_name: str) -> str:
            idx = hmap.get(col_name, -1)
            return str(row_vals[idx]).strip() if 0 <= idx < len(row_vals) else ""

        row_bench = cell("bench")
        row_state = cell("状態")
        if pending_bench and row_bench and row_bench != pending_bench:
            return clear_pending_without_advancing_air("bench_mismatch_cleared", with_backoff=False)

        if row_state == "済":
            harvest_air = read_tail_jsonl(work_dir / "air_log.jsonl")
            return _commit_harvested_critique(
                zh_path=zh_path,
                zh_meta_path=zh_meta_path,
                inbox_path=eff_inbox_path,
                raw_answer=cell("答え（content）"),
                kritik_id=pending_bench or row_bench,
                row_num=pending_row,
                now_ts=now,
                sec_str=cell("秒"),
                air_items=harvest_air,
                active_cycle=st.get("active_cycle") if isinstance(st.get("active_cycle"), dict) else None,
                pending_beep_policy=str(st.get("pending_beep_policy", "") or ""),
                pending_air_ts=int(st.get("pending_air_ts", 0) or 0),
                pending_baseline_metrics=(
                    st.get("pending_baseline_metrics")
                    if isinstance(st.get("pending_baseline_metrics"), dict)
                    else None
                ),
                pending_pdca_eval=(
                    st.get("pending_pdca_eval") if isinstance(st.get("pending_pdca_eval"), dict) else None
                ),
                last_submitted_air_ts=int(st.get("last_submitted_air_ts", 0) or 0),
                eff_interval=eff_interval,
                save_state_fn=save_state,
                history_list=list(st.get("history") or []),
                status_label="completed",
            )

        if row_state in ("ごー", "送信中", ""):
            if pending_since > 0 and (now - pending_since) >= PENDING_STALE_SEC:
                return clear_pending_without_advancing_air("pending_timeout_cleared", with_backoff=True)
            return save_state({"status": f"waiting_{row_state or 'empty'}"})

        return clear_pending_without_advancing_air(f"sheet_row_{row_state}", with_backoff=True)

    # 2. Idle: check interval cooldown and fresh `air_log.jsonl` utterances
    last_done_ts = int(st.get("last_done_ts", 0) or 0)
    if eff_interval > 0 and last_done_ts > 0 and (now - last_done_ts) < eff_interval:
        return {"status": "cooldown", "remaining_sec": eff_interval - (now - last_done_ts)}

    air_items = read_tail_jsonl(work_dir / "air_log.jsonl")
    if len(air_items) < 4:
        return {"status": "insufficient_air_log", "count": len(air_items)}

    last_submitted_air_ts = int(st.get("last_submitted_air_ts", 0) or 0)
    new_utterances = [x for x in air_items if int(x.get("ts", 0) or 0) > last_submitted_air_ts]
    if last_submitted_air_ts > 0 and len(new_utterances) < 4:
        return {"status": "waiting_for_new_air", "new_count": len(new_utterances)}

    active_cycle = st.get("active_cycle") if isinstance(st.get("active_cycle"), dict) else None
    post_items = slice_post_critique_items(air_items, active_cycle) if active_cycle else []
    if active_cycle and post_items:
        eval_items = post_items[-30:]
    elif last_submitted_air_ts > 0 and new_utterances:
        eval_items = new_utterances[-30:]
    else:
        eval_items = air_items[-30:]

    inbox_cutoff = _compute_inbox_cutoff(eval_items, last_submitted_air_ts)
    inbox_total, new_inbox_count, inbox_recent = load_inbox_comments_for_window(
        eff_inbox_path,
        window_start_ts=inbox_cutoff,
        limit=5,
    )
    prev_zh = resolve_prev_deryou_zh(work_dir, active_cycle)

    pdca_delta = evaluate_pdca_delta(
        active_cycle,
        air_items,
        new_inbox_count=new_inbox_count,
        window_size=30,
        now_ts=now,
    )
    if pdca_delta and isinstance(pdca_delta.get("post_metrics"), dict):
        cur_metrics = dict(pdca_delta["post_metrics"])
    else:
        cur_metrics = compute_window_metrics(
            eval_items,
            new_inbox_count=new_inbox_count,
            active_cycle=active_cycle,
            topic_search_items=post_items if post_items else eval_items,
        )

    harvest_inbox_suki_marks(work_dir, air_items, eff_inbox_path)
    verify_previous_experiments(work_dir, air_items, summarize_yosou_kouzu(work_dir), now)

    beep_policy = determine_beep_policy(cur_metrics, pdca_delta)
    system_zh = build_system_zh(beep_policy)
    now_dt = datetime.datetime.now(JST)
    bench_id = make_unique_bench_id(now_dt, st)

    # 3A. Optional direct HTTP path to デ量 (`--deryou-url` / `MINI_DERYOU_URL`)
    if eff_url:
        req_text, latest_air_ts, _ = build_broadcast_report(
            eval_items,
            inbox_total,
            inbox_recent,
            prev_zh,
            yt_summary="未計測",
            window_size=30,
            metrics=cur_metrics,
            pdca_delta=pdca_delta,
            active_cycle=active_cycle,
            beep_policy=beep_policy,
            new_inbox_count=new_inbox_count,
            max_total_chars=MAX_PROMPT_CHARS,
            work_dir=work_dir,
        )
        assert len(system_zh) + len(req_text) <= MAX_PROMPT_CHARS
        synthetic_row = max(1, int(st.get("last_done_row", 0) or 0) + 1)
        t0 = time.monotonic()
        raw_ans = call_deryou_direct_http(eff_url, DEFAULT_MODEL, system_zh, req_text)
        sec_str = f"{max(0.1, time.monotonic() - t0):.1f}"
        return _commit_harvested_critique(
            zh_path=zh_path,
            zh_meta_path=zh_meta_path,
            inbox_path=eff_inbox_path,
            raw_answer=raw_ans,
            kritik_id=bench_id,
            row_num=synthetic_row,
            now_ts=now,
            sec_str=sec_str,
            air_items=air_items,
            active_cycle=active_cycle,
            pending_beep_policy=beep_policy,
            pending_air_ts=latest_air_ts,
            pending_baseline_metrics=cur_metrics,
            pending_pdca_eval=compact_pdca_history_entry(pdca_delta) if pdca_delta else None,
            last_submitted_air_ts=last_submitted_air_ts,
            eff_interval=eff_interval,
            save_state_fn=save_state,
            history_list=list(st.get("history") or []),
            status_label="completed_direct_http",
        )

    # 3B. Standard path via Google Sheet `巫女` (`Untitled`) -> Windows PC `sheet_relay.py --watch`
    client = make_sheets_client()
    if client is None:
        return save_state({"status": "no_google_cred"})

    headers_rows = client.get_values(f"'{eff_tab}'!1:1")
    if not headers_rows or not headers_rows[0]:
        return save_state({"status": "empty_sheet_header"})
    headers = headers_rows[0]
    hmap = {name: idx for idx, name in enumerate(headers)}
    for req_col in ("REQUEST", "日時（JST）", "bench", "書いた人", "状態", "SYSTEM"):
        if req_col not in hmap:
            return save_state({"status": f"missing_col_{req_col}"})

    state_col = col_letter(hmap["状態"])
    state_col_rows = client.get_values(f"'{eff_tab}'!{state_col}2:{state_col}")
    for r in state_col_rows:
        v = str(r[0]).strip() if r else ""
        if v in ("ごー", "送信中"):
            return save_state({"status": "sheet_busy_yield"})

    yt_summary = "未計測"
    raw_c2_for_sync: str | None = None
    try:
        # Query C2:C2 first for strict mock server compatibility; fallback to A2:B2 only if C2 is empty/unparseable
        karada_vals = client.get_values(f"'{eff_karada_tab}'!C2:C2")
        if karada_vals and karada_vals[0] and karada_vals[0][0] is not None:
            raw_c2_for_sync = str(karada_vals[0][0])
            yt_summary = parse_karada_yt_summary(raw_c2_for_sync, now_ts=now)
        if yt_summary == "未計測":
            try:
                ab_vals = client.get_values(f"'{eff_karada_tab}'!A2:B2")
                if ab_vals and ab_vals[0] and len(ab_vals[0]) > 0:
                    yt_summary = parse_karada_yt_summary(None, now_ts=now, fallback_text=str(ab_vals[0][0]))
            except (OSError, urllib.error.URLError, ValueError, RuntimeError):
                pass
    except (OSError, urllib.error.URLError, ValueError, RuntimeError):
        yt_summary = "未計測"

    if raw_c2_for_sync is not None:
        try:
            sync_measured_yt_metrics(work_dir, raw_c2_for_sync, now_ts=now)
        except OSError:
            pass

    req_text, latest_air_ts, _ = build_broadcast_report(
        eval_items,
        inbox_total,
        inbox_recent,
        prev_zh,
        yt_summary=yt_summary,
        window_size=30,
        metrics=cur_metrics,
        pdca_delta=pdca_delta,
        active_cycle=active_cycle,
        beep_policy=beep_policy,
        new_inbox_count=new_inbox_count,
        max_total_chars=MAX_PROMPT_CHARS,
        work_dir=work_dir,
    )
    assert len(system_zh) + len(req_text) <= MAX_PROMPT_CHARS
    all_latest_air_ts = max(latest_air_ts, max((int(x.get("ts", 0) or 0) for x in air_items), default=0))

    width = max(hmap.values()) + 1
    row = [""] * width
    row[hmap["REQUEST"]] = req_text
    row[hmap["日時（JST）"]] = now_dt.strftime("%Y-%m-%d %H:%M:%S")
    row[hmap["bench"]] = bench_id
    row[hmap["書いた人"]] = WRITER_TAG
    row[hmap["状態"]] = "ごー"
    row[hmap["SYSTEM"]] = system_zh
    if "考える" in hmap:
        row[hmap["考える"]] = "none"
    if "frequency_penalty" in hmap:
        row[hmap["frequency_penalty"]] = "0.4"

    row_num = client.append_row(eff_tab, row)
    # Save pending_* WITHOUT modifying last_submitted_air_ts (committed only on non-empty harvest completion!)
    return save_state(
        {
            "pending_row": row_num,
            "pending_bench": bench_id,
            "pending_since_ts": now,
            "pending_air_ts": all_latest_air_ts,
            "pending_beep_policy": beep_policy,
            "pending_baseline_metrics": cur_metrics,
            "pending_pdca_eval": compact_pdca_history_entry(pdca_delta) if pdca_delta else None,
            "status": "enqueued",
        }
    )


# ---------------------------------------------------------------------------
# Comprehensive Offline Self-Test (`--self-test`)
# ---------------------------------------------------------------------------


def run_self_test() -> int:
    import http.server
    import threading

    with tempfile.TemporaryDirectory(prefix="deryou_kritik_selftest_", dir=ensure_tmpdir()) as td:
        root = Path(td)
        work = root / "work"
        work.mkdir()
        inbox = root / "yt_inbox.json"

        # 0. JIS X 0208 (`iso2022_jp`) zero-collision guarantee on single-char Simplified Chinese set/ranges
        for ch in SIMPLIFIED_CN_CHARS:
            try:
                ch.encode("iso2022_jp")
                raise AssertionError(f"JIS collision in SIMPLIFIED_CN_CHARS: {ch!r}")
            except UnicodeEncodeError:
                pass
        for lo, hi in SIMPLIFIED_CN_RANGES:
            for cp in (lo, (lo + hi) // 2, hi):
                try:
                    chr(cp).encode("iso2022_jp")
                    raise AssertionError(f"JIS collision in range: U+{cp:04X}")
                except UnicodeEncodeError:
                    pass
        assert detect_cjk_hangul_leaks("日没の風が飛ぶ、落ち着いて遥かな旦那の話を聞く") == []
        assert is_valid_japanese_topic("深夜のサーバールームと風の音")

        # 1. Verify RS256 JWT signing via openssl + mock OAuth2 SA exchange (without literal secret pattern)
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
        priv_text = priv_pem.read_text(encoding="utf-8")
        jwt_str = sign_rs256_jwt(priv_text, {"iss": "test@example.iam.gserviceaccount.com", "exp": 9999999999})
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

        # 2. F4/F5/F6 Unit Assertions (Sanitizer, Topic Validator, <=1800 Prompt Budget, 体の今 Staleness)
        clean_zh, ft_ja = sanitize_deryou_zh(
            "<THINK>internal</THINK>\n1. ぬく미独白偏多，ロボアン卡禁行头ピー。\n"
            "2. 严禁한국어混入。\n【新お題】：「深夜の自律計画と実行率ゼロの言い訳」。"
        )
        assert "<think" not in clean_zh.lower()
        assert "ぬくみ" in clean_zh and "ぬく미" not in clean_zh
        assert "ロボアンカ" in clean_zh and "ロボアン卡" not in clean_zh
        assert not HANGUL_RE.search(clean_zh)
        assert ft_ja == "深夜の自律計画と実行率ゼロの言い訳"
        assert clean_zh.endswith("【新お題】深夜の自律計画と実行率ゼロの言い訳")

        clean_bad_top, bad_ft = sanitize_deryou_zh("1. 节奏诊断。\n【新お题】过期酸奶のシノギ")
        assert bad_ft == ""
        assert "过期酸奶" not in clean_bad_top

        raw_with_stage = (
            "1. 画面固定在kotatsu太久，只打一手：第3句切close。\n"
            "【実験】stance=break;move=基本stdのまま3言目だけcloseドアップ\n"
            "【新絵面】theme=cyber;blocking=std;accent=3:close;guest=省エネ電球;gene=spirit-cyan-pins;mood=hype;prop=watt\n"
            "【新お題】深夜の待機電力と電球の反乱"
        )
        cz_stage, ft_stage = sanitize_deryou_zh(raw_with_stage)
        assert "【新絵面】" not in cz_stage and "【実験】" not in cz_stage
        assert ft_stage == "深夜の待機電力と電球の反乱"
        sp_ok = extract_stage_plan(raw_with_stage, window=[{"scene_id": "sc_000010"}], now_ts=1796148900, row=4385, kritik_id="mk_test")
        assert sp_ok["stance"] == "break" and sp_ok["exp_id"] == "exp_r4385_sc_000010"
        assert sp_ok["theme"] == "cyber" and sp_ok["blocking"] == "std"
        assert sp_ok["accent_line"] == 3 and sp_ok["accent_blocking"] == "close"
        assert sp_ok["guest_name"] == "省エネ電球" and sp_ok["gene"] == "spirit-cyan-pins"

        # Verify 天丼 preservation: stagnant window NEVER blindly rotates behind デ量's back!
        stagnant_win = [{"theme": "kotatsu", "blocking": "std", "motion_pct": 0.8} for _ in range(8)]
        prev_cyc = {"stage_plan": {"theme": "kotatsu", "blocking": "std", "accent_line": 3, "accent_blocking": "close"}}
        sp_tendon = extract_stage_plan(
            "1. 3句目close已经被猜中，但观众期待，继续天丼温存！\n【実験】stance=tendon;move=3言目closeの型を天丼温存\n【新絵面】guest=过期酸奶",
            window=stagnant_win,
            active_cycle=prev_cyc,
            now_ts=1796148900,
        )
        assert sp_tendon["guest_name"] == ""
        assert sp_tendon["stance"] == "tendon"
        assert sp_tendon["theme"] == "kotatsu" and sp_tendon["blocking"] == "std"
        assert sp_tendon["accent_line"] == 3 and sp_tendon["accent_blocking"] == "close"

        # Verify yosou_kouzu summary + jikken_kiroku causal ledger + 0 predictor score + 今の好きやわ bookmark
        exp_dir = root / "exp_ledger_test"
        exp_dir.mkdir(parents=True, exist_ok=True)
        for seq in range(1, 7):
            _append_jsonl(
                exp_dir / "yosou_kouzu.jsonl",
                {
                    "kind": "grade",
                    "target_scene_seq": seq,
                    "target_scene_id": f"sc_{seq:06d}",
                    "verdict": "scored",
                    "majority_pred": "std",
                    "majority_hit": (seq % 3 != 0),
                    "pattern_pred": "close" if seq % 3 == 0 else "std",
                    "pattern_hit": True,
                    "pattern_rule": "period_3",
                    "pattern_desc": "3拍周期(std→std→close)",
                },
            )
        ys = summarize_yosou_kouzu(exp_dir)
        assert ys["maj_str"] == "4/6" and ys["pat_str"] == "6/6" and "3拍周期" in ys["report_line"]
        seed_air = [
            {"ts": 100 + i, "scene_seq": i, "scene_id": f"sc_{i:06d}", "state": "LIVE", "speaker": "ぬくみ", "subtitle": "テスト", "blocking": "close" if i % 3 == 0 else "std", "line_no": ((i - 1) % 3) + 1}
            for i in range(1, 7)
        ]
        append_planned_experiment(exp_dir, sp_ok, ys, seed_air, now_ts=200)
        post_air = seed_air + [
            {"ts": 210, "scene_seq": 7, "scene_id": "sc_000007", "exp_id": sp_ok["exp_id"], "line_no": 1, "state": "LIVE", "speaker": "ぬくみ", "subtitle": "1言目", "blocking": "std"},
            {"ts": 214, "scene_seq": 8, "scene_id": "sc_000008", "exp_id": sp_ok["exp_id"], "line_no": 2, "state": "LIVE", "speaker": "ロボアンカ", "subtitle": "2言目", "blocking": "std"},
            {"ts": 218, "scene_seq": 9, "scene_id": "sc_000009", "exp_id": sp_ok["exp_id"], "line_no": 3, "state": "LIVE", "speaker": "ぬくみ", "subtitle": "3言目ドアップ", "blocking": "close"},
        ]
        (exp_dir / "air_log.jsonl").write_text("\n".join(json.dumps(x, ensure_ascii=False) for x in post_air) + "\n", encoding="utf-8")
        mk = mark_suki_manual(exp_dir, "sc_000009", "今の好きやわ")
        assert mk["suki_marked"] is True and mk["scene_id"] == "sc_000009"
        closed = verify_previous_experiments(exp_dir, post_air, ys, now_ts=230)
        assert closed == 1
        kiroku_items = read_tail_jsonl(exp_dir / "jikken_kiroku.jsonl")
        ver_item = [x for x in kiroku_items if x.get("phase") == "verified"][0]
        assert ver_item["actuation_verified"] is True
        assert ver_item["predictor_beat_score"] == 0
        assert ver_item["human_rating"] == "liked"
        exp_txt = summarize_experience_for_deryou(exp_dir)
        assert "好き印★" in exp_txt and "sc_000009" in exp_txt and "今の好きやわ" in exp_txt

        _append_jsonl(
            exp_dir / "mimi_kansa.jsonl",
            {
                "scene_seq": 8,
                "scene_id": "sc_000008",
                "verdict": "ok",
                "fact_status": "fabricated",
                "faults": [],
                "asr_mode": "sfspeech:on_device_ok",
                "cer_pct": 12,
                "subtitle": "0.01Wなのだ。\nLLMあるある、数値の捏造です",
                "heard_text": "0.01ワットなのだ",
            },
        )
        _append_jsonl(
            exp_dir / "mimi_kansa.jsonl",
            {
                "scene_seq": 9,
                "scene_id": "sc_000009",
                "verdict": "fault",
                "fact_status": "measured",
                "measured_ts": 1796174940,
                "faults": ["numeric_pause_split"],
                "asr_mode": "sfspeech:on_device_ok",
                "cer_pct": 35,
                "subtitle": "3.14秒\n2026年12月2日10時29分時点の実測値です",
                "heard_text": "3、14秒",
            },
        )
        mk_sum = summarize_mimi_kansa(exp_dir)
        assert (
            mk_sum["ok_n"] == 1
            and mk_sum["fault_n"] == 1
            and mk_sum["measured_n"] == 1
            and mk_sum["fabricated_n"] == 1
            and "実測=1・捏造=1" in mk_sum["report_line"]
            and "numeric_pause_split" in mk_sum["report_line"]
        )
        assert strip_factcheck_note("0.01Wなのだ。\nLLMあるある、数値の捏造です") == "0.01Wなのだ。"
        assert strip_factcheck_note("14.2%なのだ。\n2026年12月2日10時29分時点の実測値です") == "14.2%なのだ。"

        now_probe = 1796148900
        stale_json = json.dumps({"t": now_probe - 20000, "yt": {"t": "2026-12-01 07:05", "live_viewers": 0, "subs": 24, "views": 17502}})
        stale_karada = parse_karada_yt_summary(stale_json, now_ts=now_probe)
        assert "同時視聴=0" in stale_karada and "参考・古い計測" in stale_karada
        fresh_json = json.dumps({"t": now_probe - 300, "yt": {"t": "2026-12-02 03:10", "live_viewers": 5, "subs": 25, "views": 17550}})
        fresh_karada = parse_karada_yt_summary(fresh_json, now_ts=now_probe)
        assert "同時視聴=5" in fresh_karada and "実測" in fresh_karada and "古い計測" not in fresh_karada
        assert sync_measured_yt_metrics(exp_dir, fresh_json, now_ts=now_probe) == 3
        assert (exp_dir / "measured_metrics.json").is_file()
        assert sync_measured_yt_metrics(exp_dir, stale_json, now_ts=now_probe) == 0
        assert not (exp_dir / "measured_metrics.json").exists()
        assert parse_karada_yt_summary(None, now_ts=now_probe) == "未計測"
        assert parse_karada_yt_summary("{bad", now_ts=now_probe) == "未計測"
        assert parse_karada_yt_summary("{}", now_ts=now_probe) == "未計測"

        # Worst-case 1,800-char prompt budget test across all 3 beep policies:
        # MUST keep <=1,800 total chars AND preserve two-speaker exchange, scene IDs, audit state, & PDCA!
        worst_air = [
            {
                "ts": 1700000000 + i * 10,
                "scene_seq": 99000 + i,
                "scene_id": f"sc_{99000 + i:06d}",
                "source": "comment_fallback",
                "state": "BEEP" if i % 2 == 0 else "LIVE",
                "speaker": "ロボアンカ" if i % 2 else "ぬくみ",
                "subtitle": "ワシの深夜放送計画と冷却ファンの回転数が限界突破してデータ上の誤差が拡大しとるんじゃ！" * 2,
                "theme": "ninkyo",
                "blocking": "wide" if i % 3 else "close",
                "mood": "calm",
                "prop": "stove",
                "motion_pct": 0.5,
            }
            for i in range(30)
        ]
        worst_cmts = ["初見です！深夜のテンション最高すぎて眠れなくなりました応援してます！！" * 2 for _ in range(5)]
        worst_prev = "1. 现状诊断：上一轮节奏偏紧，需要拉开双人反差并切换全新生活切入点，第3句让ロボアンカ用冷面数据拆穿ぬくみ的虚张声势。" * 6
        worst_pdca = {
            "verdict": "REGRESSED",
            "score_before": 91.7,
            "score_after": 12.4,
            "delta_score": -79.3,
            "beep_before": 0.167,
            "beep_after": 0.533,
            "rep_before": 0.085,
            "rep_after": 0.461,
            "nukumi_before": 0.60,
            "nukumi_after": 0.67,
        }
        for pol in ("suppress", "normal", "encourage_once"):
            sys_s = build_system_zh(pol)
            req_s, _, _ = build_broadcast_report(
                worst_air,
                inbox_total=50,
                inbox_recent=worst_cmts,
                prev_deryou_zh=worst_prev,
                yt_summary=stale_karada,
                metrics=compute_window_metrics(worst_air),
                pdca_delta=worst_pdca,
                active_cycle={"fresh_topic_ja": "深夜の自動販売機とお釣りの謎"},
                beep_policy=pol,
                new_inbox_count=5,
                max_total_chars=MAX_PROMPT_CHARS,
                work_dir=exp_dir,
            )
            assert MAX_PROMPT_CHARS == 1800
            assert len(sys_s) + len(req_s) <= MAX_PROMPT_CHARS
            assert "【新絵面】theme=" in sys_s and "【新絵面】theme=" not in req_s
            assert "【直近の掛け合い（一組・耳監査）】" in req_s
            assert req_s.index("【直近の掛け合い（一組・耳監査）】") < req_s.index("・集計:")
            assert "ぬくみ：" in req_s and "ロボアンカ：" in req_s
            assert "sc_099028" in req_s and "sc_099029" in req_s
            assert "耳:未監査" in req_s
            assert "【前回PDCA答え合わせ】判定=REGRESSED" in req_s
            assert "・YouTube指標: 期限切れ" in req_s and "同時視聴=0" not in req_s
            if pol == "suppress":
                for bw in CANONICAL_BEEP_WORDS:
                    assert bw not in sys_s and bw not in req_s

        # 3. Authentic Live Row 4367 -> Row 4368 Fixture Replay & Auto-Dampening Verification
        row4367_items: list[dict] = []
        topics_4367 = [
            ("ぬくみ", "shelf", "LIVE", "夜中のコンロの時計ってなんで3分ズレるんやろな"),
            ("ロボアンカ", "shelf", "LIVE", "水晶振動子の温度特性による月差です"),
            ("ぬくみ", "llm", "LIVE", "ワシの腹時計は1秒も狂わんのじゃ"),
            ("ロボアンカ", "llm", "LIVE", "直近7日間の夜食時刻は平均42分ズレています"),
            ("ぬくみ", "llm", "BEEP", "やかましい、腹が減ったらそれが■■■じゃ！"),
            ("ロボアンカ", "llm", "LIVE", "カロリー収支が赤字確定ですね"),
            ("ぬくみ", "shelf", "LIVE", "自販機の温かいコンポタ、最後の粒が出んのよ"),
            ("ロボアンカ", "shelf", "LIVE", "缶底の凹み角度を45度にして叩くのが最適解です"),
            ("ぬくみ", "llm", "LIVE", "ワシが睨めばコーンも勝手に飛び出してくるわい"),
            ("ロボアンカ", "llm", "LIVE", "物理法則は眼光では曲がりません"),
            ("ぬくみ", "llm", "BEEP", "ほなら缶ごと■■■かけたろかい"),
            ("ロボアンカ", "llm", "LIVE", "器物損壊で警察沙汰になりますよ"),
            ("ぬくみ", "llm", "LIVE", "深夜の洗濯機がガタガタ暴れとるぞ"),
            ("ロボアンカ", "llm", "LIVE", "脱水時の偏り検知エラーですね"),
            ("ぬくみ", "llm", "LIVE", "ワシの靴下だけ片方どこへ消えるんや"),
            ("ロボアンカ", "llm", "LIVE", "洗濯槽の裏側に3枚確認しました"),
            ("ぬくみ", "llm", "BEEP", "洗濯機相手にキッチリ■■■つけたるわ"),
            ("ロボアンカ", "llm", "LIVE", "まずは取扱説明書を読んでください"),
            ("ぬくみ", "llm", "LIVE", "こたつのコードに足引っ掛けて目が覚めたわ"),
            ("ぬくみ", "llm", "LIVE", "ワシとしたことが不覚をとったのう"),
            ("ロボアンカ", "llm", "LIVE", "ピー。転倒リスク指数が上昇しています"),
            ("ぬくみ", "llm", "LIVE", "心配すな、受け身なら百戦錬磨じゃ"),
            ("ロボアンカ", "llm", "LIVE", "床のきしみ音は震度2相当でした"),
            ("ぬくみ", "llm", "BEEP", "畳の上でもワシ流の■■■があるんじゃい"),
            ("ぬくみ", "llm", "LIVE", "さあて、もうひと踏ん張りマイク握るで"),
            ("ロボアンカ", "llm", "LIVE", "ピー。スリープモード移行を推奨します"),
            ("ぬくみ", "llm", "LIVE", "寝ぼけたこと抜かすな、夜はこれからじゃ"),
            ("ぬくみ", "llm", "BEEP", "深夜組のリスナーに■■■を見せる時間や"),
            ("ロボアンカ", "llm", "LIVE", "了解、冷却ファンを静音回転に切り替えました"),
            ("ぬくみ", "llm", "LIVE", "よし、ほなら次のコーナー行こかい！"),
        ]
        for idx, (spk, src, st_lbl, sub) in enumerate(topics_4367):
            row4367_items.append({"ts": 1796146000 + idx * 10, "source": src, "state": st_lbl, "speaker": spk, "subtitle": sub})
        m4367 = compute_window_metrics(row4367_items)
        assert m4367["quality_score"] >= 72.0, f"expected >=72.0, got {m4367['quality_score']}"
        assert m4367["cjk_hangul_leaks"] == 0

        row4368_items: list[dict] = []
        backfire_4368 = [
            ("ぬくみ", "llm", "BEEP", "……このヨーグルト、ワシの「■■■」だ！"),
            ("ロボアンカ", "llm", "LIVE", "ピー。酸奶、賞味期限切れ。廃棄推奨です。"),
            ("ぬくみ", "llm", "BEEP", "……なら、ワシが「■■■」で、この夜の腹を決める！"),
            ("ぬくみ", "llm", "BEEP", "ふん、おぬしの「データ」など！ ワシが「■■■」で黙らせる！"),
            ("ぬくみ", "llm", "LIVE", "おぬしの計算なんぞ知らん、このヨーグルトはまだ戦えるわ！"),
            ("ぬくみ", "llm", "BEEP", "……このヨーグルト、ワシの「■■■」で完食したる！"),
            ("ロボアンカ", "llm", "LIVE", "ピー。乳酸菌数低下、腹痛確率78％です。"),
            ("ぬくみ", "llm", "BEEP", "……なら、ワシが「■■■」で、この夜の冷蔵庫を守る！"),
            ("ロボアンカ", "llm", "LIVE", "ピー。環境温度上昇、コンプレッサー負荷増大です。"),
            ("ぬくみ", "llm", "BEEP", "ふん、おぬしの「データ」など！ ワシの「■■■」には勝てん！"),
        ] * 3
        for idx, (spk, src, st_lbl, sub) in enumerate(backfire_4368[:30]):
            row4368_items.append(
                {
                    "ts": 1796147000 + idx * 10,
                    "source": src,
                    "state": st_lbl if idx < 28 else "LIVE",
                    "speaker": spk,
                    "subtitle": sub,
                    "deryou_row": 4367,
                    "kritik_id": "mini_kritik_20261202_023252",
                }
            )
        m4368 = compute_window_metrics(row4368_items)
        assert m4368["quality_score"] <= 45.0, f"expected <=45.0, got {m4368['quality_score']}"
        assert m4368["char_3gram_rep"] >= 0.30, f"expected >=0.30, got {m4368['char_3gram_rep']}"
        assert m4368["cjk_hangul_leaks"] >= 1
        assert m4368["max_monologue_run"] >= 4

        cyc4367 = {
            "row": 4367,
            "bench": "mini_kritik_20261202_023252",
            "kritik_id": "mini_kritik_20261202_023252",
            "activated_ts": 1796146500,
            "activated_air_ts": 1796146300,
            "beep_policy": "normal",
            "fresh_topic_ja": "冷蔵庫の賞味期限切れヨーグルト",
            "force_alternating_speakers": True,
            "baseline_metrics": m4367,
        }
        delta4368 = evaluate_pdca_delta(cyc4367, row4368_items, now_ts=1796147500)
        assert delta4368 is not None and delta4368["verdict"] == "REGRESSED"
        zh4368_clean, ft4368 = sanitize_deryou_zh(
            "1. BEEP触发高达16次过密，ぬく미独白连发4句。\n"
            "2. 立即切换新话题，第3句由ロボアン卡用冷面数据拆台（落とし前）。\n"
            "【新お題】深夜の自律計画と実行率ゼロの言い訳"
        )
        d4368 = build_deryou_directive_v2(
            kritik_id="mini_kritik_20261202_025324",
            row=4368,
            now_ts=1796147505,
            sec_str="78.4",
            zh_text=zh4368_clean,
            fresh_topic_ja=ft4368,
            metrics=m4368,
            pdca_eval=delta4368,
            window=row4368_items,
        )
        validate_deryou_zh_v2(d4368)
        assert d4368["pdca_verdict"] == "REGRESSED"
        assert d4368["beep_policy"] == "suppress"
        assert d4368["min_live_between_beeps"] == 8
        assert d4368["max_deryou_beats"] == 2
        assert d4368["shelf_interleave_every"] == 4
        assert d4368["force_alternating_speakers"] is True
        assert d4368["preferred_beep_word"] == ""
        assert "ピー。" in d4368["banned_phrases"]
        assert "おぬし" in d4368["banned_phrases"]

        # 4. Full 3-Cycle Closed-Loop Mock `巫女` `'Untitled'` + Timeout Retry + CLI Subprocess + Direct HTTP
        base_ts = 1700000000
        initial_air = [
            {"ts": base_ts + 10, "source": "shelf", "state": "LIVE", "speaker": "ぬくみ", "subtitle": "こたつがぬるいなぁ"},
            {"ts": base_ts + 20, "source": "shelf", "state": "LIVE", "speaker": "ロボアンカ", "subtitle": "省エネ運転です"},
            {"ts": base_ts + 30, "source": "llm", "state": "BEEP", "speaker": "ぬくみ", "subtitle": "ワシの■■■を見せるで"},
            {"ts": base_ts + 40, "source": "comment_reply", "state": "LIVE", "speaker": "ロボアンカ", "subtitle": "初見さん歓迎です"},
            {"ts": base_ts + 50, "source": "llm", "state": "LIVE", "speaker": "ぬくみ", "subtitle": "夜食のお茶漬けでも食うか"},
            {"ts": base_ts + 60, "source": "llm", "state": "LIVE", "speaker": "ロボアンカ", "subtitle": "塩分摂取量に注意してください"},
        ]
        (work / "air_log.jsonl").write_text(
            "\n".join(json.dumps(r, ensure_ascii=False) for r in initial_air) + "\n",
            encoding="utf-8",
        )
        inbox.write_text(
            json.dumps(
                [
                    {"ts": 100, "who": "arch1", "text": "大昔のアーカイブコメント1"},
                    {"ts": 200, "who": "arch2", "text": "大昔のアーカイブコメント2"},
                    {"ts": base_ts + 35, "who": "u1", "text": "ロボの声渋い！"},
                ],
                ensure_ascii=False,
            ),
            encoding="utf-8",
        )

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
        karada_state = {"fresh": False}
        karada_queries: list[str] = []

        class MockAllHandler(http.server.BaseHTTPRequestHandler):
            def log_message(self, fmt: str, *args: object) -> None:
                pass

            def do_GET(self) -> None:
                parsed = urllib.parse.urlparse(self.path)
                rng = urllib.parse.unquote(parsed.path.split("/values/", 1)[1])
                if rng.endswith("!1:1"):
                    vals = [sheet_rows[0]]
                elif "体の今" in rng:
                    karada_queries.append(rng)
                    if karada_state["fresh"]:
                        vals = [
                            [
                                json.dumps(
                                    {
                                        "t": int(time.time()) - 90,
                                        "yt": {"t": int(time.time()) - 90, "live_viewers": 7, "subs": 25, "views": 17610},
                                    }
                                )
                            ]
                        ]
                    else:
                        vals = [
                            [
                                json.dumps(
                                    {
                                        "t": int(time.time()) - 18000,
                                        "yt": {"t": "2026-12-01 09:00", "live_viewers": 5, "subs": 24, "views": 17502},
                                    }
                                )
                            ]
                        ]
                elif "!J2:J" in rng:
                    if busy_flag["active"]:
                        vals = [["送信中"]]
                    else:
                        vals = [[r[9] if len(r) > 9 else ""] for r in sheet_rows[1:]]
                else:
                    m = re.search(r"!A(\d+):[A-Z]+(\d+)$", rng)
                    assert m is not None, f"unexpected range {rng}"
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
                raw_body = self.rfile.read(clen).decode("utf-8")
                if self.path.endswith("/token"):
                    assert "assertion=" in raw_body
                    body = json.dumps({"access_token": "oauth_sa_tok", "expires_in": 3600}).encode("utf-8")
                elif self.path.endswith("/v1/chat/completions"):
                    req_obj = json.loads(raw_body)
                    assert len(req_obj["messages"]) == 2
                    body = json.dumps(
                        {
                            "choices": [
                                {
                                    "message": {
                                        "content": "<think>ok</think>1. 直连HTTP模式正常，保持双人冷面拆台节奏。\n【新お題】深夜のポットと湯沸かし音"
                                    }
                                }
                            ]
                        },
                        ensure_ascii=False,
                    ).encode("utf-8")
                else:
                    payload = json.loads(raw_body)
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

        srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), MockAllHandler)
        base_url = f"http://127.0.0.1:{srv.server_port}"
        th = threading.Thread(target=srv.serve_forever, daemon=True)
        th.start()
        try:
            # Verify mock OAuth2 SA token exchange without any literal secret-scanner pattern
            sa_cred = dict(
                type="service_account",
                private_key=priv_text,
                client_email="test@example.iam.gserviceaccount.com",
                token_uri=f"{base_url}/token",
            )
            sa_file = root / "mock_sa.json"
            sa_file.write_text(json.dumps(sa_cred), encoding="utf-8")
            assert fetch_google_access_token("service_account", sa_cred) == "oauth_sa_tok"

            # Tick A: sheet has `送信中` -> yields without appending
            r_busy = run_tick(work, inbox, interval_sec=900, sheets_api_base=base_url, sa_json_path=str(sa_file))
            assert r_busy["status"] == "sheet_busy_yield"
            assert len(sheet_rows) == 2

            # Tick B: sheet idle -> enqueues Row 3 (`ごー`), leaves last_submitted_air_ts == 0
            busy_flag["active"] = False
            r_enq3 = run_tick(work, inbox, interval_sec=0, sheets_api_base=base_url, sa_json_path=str(sa_file))
            assert r_enq3["status"] == "enqueued" and r_enq3["pending_row"] == 3
            assert int(r_enq3.get("last_submitted_air_ts", 0) or 0) == 0
            assert karada_queries and karada_queries[0].endswith("!C2:C2")
            assert sheet_rows[2][8] == WRITER_TAG and sheet_rows[2][9] == "ごー" and sheet_rows[2][11] == "none"
            assert "ロボの声渋い！" in sheet_rows[2][2]
            assert "大昔のアーカイブコメント1" not in sheet_rows[2][2]
            assert "新規1/累計3件" in sheet_rows[2][2]
            assert "YouTube指標: 期限切れ" in sheet_rows[2][2] and "同時視聴=5" not in sheet_rows[2][2]
            assert "夜食のお茶漬けでも食うか" in sheet_rows[2][2]
            assert "塩分摂取量に注意してください" in sheet_rows[2][2]
            assert "耳:未監査" in sheet_rows[2][2]
            assert not (work / "measured_metrics.json").exists()
            assert len(sheet_rows[2][10]) + len(sheet_rows[2][2]) <= MAX_PROMPT_CHARS

            # Simulate pending timeout on Row 3 -> must NOT advance last_submitted_air_ts so retry succeeds!
            st_timeout = load_json_safe(work / "deryou_state.json")
            st_timeout["pending_since_ts"] = int(time.time()) - (PENDING_STALE_SEC + 5)
            write_atomic(work / "deryou_state.json", json.dumps(st_timeout, ensure_ascii=False) + "\n")
            r_to = run_tick(work, inbox, interval_sec=0, sheets_api_base=base_url)
            assert r_to["status"] == "pending_timeout_cleared"
            assert int(r_to.get("last_submitted_air_ts", 0) or 0) == 0
            sheet_rows[2][9] = "エラー"

            # Retry WITHOUT adding new air_log.jsonl lines -> Row 4 enqueued via loopback token!
            r_enq4 = run_tick(work, inbox, interval_sec=0, sheets_api_base=base_url)
            assert r_enq4["status"] == "enqueued" and r_enq4["pending_row"] == 4
            row4_bench = sheet_rows[3][4]

            # Complete Row 4 (`INITIAL`)
            sheet_rows[3][0] = (
                "<think>skip</think>\n1. ぬく미与ロボアン卡初段节奏尚可，棚台本适中。\n"
                "2. 下一段围绕排热シノギ做反转，第3句冷面拆台。\n"
                "【新お題】深夜の冷蔵庫と賞味期限の攻防"
            )
            sheet_rows[3][7] = "64.2"
            sheet_rows[3][9] = "済"
            r_done4 = run_tick(work, inbox, interval_sec=0, sheets_api_base=base_url)
            assert r_done4["status"] == "completed"
            zh_v2_c1 = load_json_safe(work / "deryou_zh.json")
            validate_deryou_zh_v2(zh_v2_c1)
            assert zh_v2_c1["pdca_verdict"] == "INITIAL"
            assert zh_v2_c1["quality_score"] == zh_v2_c1["prev_quality_score"]
            assert zh_v2_c1["fresh_topic_ja"] == "深夜の冷蔵庫と賞味期限の攻防"
            assert (work / "deryou_zh.txt").read_text(encoding="utf-8") == zh_v2_c1["zh_text"] + "\n"

            # Immediate re-run with interval_sec=900 hits cooldown
            r_cool = run_tick(work, inbox, interval_sec=900, sheets_api_base=base_url)
            assert r_cool["status"] == "cooldown"

            # Cycle 2 (`REGRESSED`) executed via black-box CLI subprocess with `--sheets-api-base` & `--interval-sec 0`
            degraded_lines: list[dict] = [
                # Stale older-row beat must be ignored by slice_post_critique_items
                {
                    "ts": base_ts + 65,
                    "source": "llm",
                    "state": "LIVE",
                    "speaker": "ぬくみ",
                    "subtitle": "古い行の残り台詞やで",
                    "deryou_row": 2,
                    "kritik_id": "old_1",
                }
            ]
            for idx in range(12):
                is_robo = idx in (2, 7)
                degraded_lines.append(
                    {
                        "ts": base_ts + 70 + idx * 10,
                        "source": "llm",
                        "state": "LIVE" if is_robo else "BEEP",
                        "speaker": "ロボアンカ" if is_robo else "ぬくみ",
                        "subtitle": (
                            "ピー。酸奶、賞味期限切れです。"
                            if is_robo
                            else "おぬしのデータなど知らん、このヨーグルトはワシが「■■■」で食う！"
                        ),
                        **(
                            {"deryou_row": 4, "kritik_id": row4_bench}
                            if idx < 9
                            else {}  # Mix v2 + legacy 5-field lines
                        ),
                    }
                )
            with (work / "air_log.jsonl").open("a", encoding="utf-8") as af:
                for dl in degraded_lines:
                    af.write(json.dumps(dl, ensure_ascii=False) + "\n")

            env_sub = dict(os.environ)
            env_sub["TMPDIR"] = str(root)
            env_sub["PYTHONDONTWRITEBYTECODE"] = "1"
            cli_cmd = [
                sys.executable,
                str(Path(__file__).resolve()),
                "--work",
                str(work),
                "--inbox",
                str(inbox),
                "--sheets-api-base",
                base_url,
                "--interval-sec",
                "0",
                "--tick",
            ]
            p_enq5 = subprocess.run(cli_cmd, env=env_sub, capture_output=True, text=True, check=True)
            assert '"enqueued"' in p_enq5.stdout
            assert not Path("/tmp/mini_deryou_kritik.lock").exists()
            assert len(sheet_rows) == 5
            sys5, req5 = sheet_rows[4][10], sheet_rows[4][2]
            assert len(sys5) + len(req5) <= MAX_PROMPT_CHARS
            assert "【前回PDCA答え合わせ】判定=REGRESSED" in req5
            assert "排热シノギ" in req5
            for bw in CANONICAL_BEEP_WORDS:
                assert bw not in sys5

            row5_bench = sheet_rows[4][4]
            assert row5_bench != row4_bench
            sheet_rows[4][0] = (
                "1. BEEP过密且复读严重，本轮严禁消音，双人严格交替。\n"
                "2. 切换至深夜便利店关东煮，第3句ロボアンカ用热量数据冷面拆台。\n"
                "【新お題】深夜コンビニのおでんと大根の奪い合い"
            )
            sheet_rows[4][7] = "71.0"
            sheet_rows[4][9] = "済"
            subprocess.run(cli_cmd, env=env_sub, capture_output=True, text=True, check=True)
            zh_v2_c2 = load_json_safe(work / "deryou_zh.json")
            validate_deryou_zh_v2(zh_v2_c2)
            assert zh_v2_c2["row"] == 5
            assert zh_v2_c2["pdca_verdict"] == "REGRESSED"
            assert zh_v2_c2["beep_policy"] == "suppress"
            assert zh_v2_c2["preferred_beep_word"] == ""
            assert zh_v2_c2["min_live_between_beeps"] == 8
            assert zh_v2_c2["max_deryou_beats"] == 2

            # Cycle 3 (`IMPROVED` recovery)
            recovered_pairs = [
                ("ぬくみ", "llm", "LIVE", "深夜のコンビニおでんは出汁が染みて最高やな", "deryou_direct"),
                ("ロボアンカ", "llm", "LIVE", "大根1個のカロリーはわずか18キロカロリーです", "deryou_direct"),
                ("ぬくみ", "llm", "LIVE", "なんや、ほなら鍋ごと全部いける計算やないかい", "deryou_direct"),
                ("ロボアンカ", "llm", "LIVE", "塩分は1日目標量の85％に達するため却下します", "deryou_direct"),
                ("ぬくみ", "shelf", "LIVE", "たまごの黄身を汁に溶かす瞬間がたまらんのじゃ", "shelf"),
                ("ロボアンカ", "shelf", "LIVE", "スープの濁度が一気に3倍へ跳ね上がりました", "shelf"),
                ("ぬくみ", "llm", "BEEP", "からし付けすぎて鼻にキッチリ■■■食らったわ", "deryou_topic"),
                ("ロボアンカ", "llm", "LIVE", "涙腺センサーの急激な反応を記録しました", "deryou_topic"),
                ("ぬくみ", "llm", "LIVE", "ちくわぶと牛すじ、どっちが主役か決着つけよか", "pdca_guard_topic"),
                ("ロボアンカ", "llm", "LIVE", "売上ランキングでは大根が不動の1位です", "pdca_guard_topic"),
                ("ぬくみ", "llm", "LIVE", "結局また大根に戻るんかい、渋い選択やのう", "pdca_guard_topic"),
                ("ロボアンカ", "llm", "LIVE", "コストパフォーマンスも最強という結論です", "pdca_guard_topic"),
            ]
            with (work / "air_log.jsonl").open("a", encoding="utf-8") as af:
                for idx, (spk, src, st_lbl, sub, foc) in enumerate(recovered_pairs):
                    af.write(
                        json.dumps(
                            {
                                "ts": base_ts + 300 + idx * 10,
                                "source": src,
                                "state": st_lbl,
                                "speaker": spk,
                                "subtitle": sub,
                                "deryou_row": 5,
                                "kritik_id": row5_bench,
                                "focus": foc,
                                "topic": "深夜コンビニのおでんと大根の奪い合い",
                                "beep_words": ["落とし前"] if st_lbl == "BEEP" else [],
                            },
                            ensure_ascii=False,
                        )
                        + "\n"
                    )
            r_enq6 = run_tick(work, inbox, interval_sec=0, sheets_api_base=base_url)
            assert r_enq6["status"] == "enqueued" and r_enq6["pending_row"] == 6
            assert "【前回PDCA答え合わせ】判定=IMPROVED" in sheet_rows[5][2]
            sheet_rows[5][0] = (
                "1. 予想屋已锁定std构图（7/8命中），常规节奏被看穿，需故意保留天丼再反转。\n"
                "2. 仅打一手实验：保持wide至第2句切close，切断预测链。\n"
                "【実験】stance=tendon;move=保留wide至第2句切close\n"
                "【新絵面】theme=ninkyo;blocking=wide;accent=2:close;guest=none;gene=spirit-violet-halo\n"
                "【新お題】深夜ラジオのハガキ職人と採用率の壁"
            )
            sheet_rows[5][7] = "68.5"
            sheet_rows[5][9] = "済"
            r_done6 = run_tick(work, inbox, interval_sec=0, sheets_api_base=base_url)
            assert r_done6["status"] == "completed"
            zh_v2_c3 = load_json_safe(work / "deryou_zh.json")
            validate_deryou_zh_v2(zh_v2_c3)
            assert zh_v2_c3["pdca_verdict"] == "IMPROVED"
            assert zh_v2_c3["beep_policy"] == "normal"
            assert zh_v2_c3["min_live_between_beeps"] == 5
            assert zh_v2_c3["max_deryou_beats"] == 3
            st_after_c3 = load_json_safe(work / "deryou_state.json")
            assert st_after_c3["schema_version"] == 2 and len(st_after_c3["history"]) == 2

            # Cycle 4 (Row 4415-equivalent telemetry + fresh Karada YouTube -> work/measured_metrics.json via run_tick)
            karada_state["fresh"] = True
            c3_stage = load_json_safe(work / "stage.json")
            c3_exp_id = str(c3_stage.get("exp_id", "exp_r6_sc_015611"))
            for i_yk, blk_yk in enumerate(("wide", "wide", "close", "wide", "wide", "wide", "close", "wide")):
                _append_jsonl(
                    work / "yosou_kouzu.jsonl",
                    {
                        "phase": "verified",
                        "scene_seq": 15806 + i_yk,
                        "scene_id": f"sc_{15806 + i_yk:06d}",
                        "actual": blk_yk,
                        "majority_pred": "wide",
                        "majority_hit": blk_yk == "wide",
                        "pattern_pred": blk_yk if i_yk != 2 else "wide",
                        "pattern_hit": i_yk != 2,
                        "pattern_reason": "cycle4:wide,wide,close,wide",
                    },
                )

            row4415_air: list[dict] = []
            for idx in range(23):
                seq = 15784 + idx
                is_shelf = idx in (3, 4, 8, 9, 13, 14, 18)
                spk_4415 = (
                    "電源ファン"
                    if idx in (6, 16)
                    else ("CPUファン" if idx in (11, 20) else ("ロボアンカ" if idx % 2 else "ぬくみ"))
                )
                row4415_air.append(
                    {
                        "ts": base_ts + 360 + idx * 4,
                        "scene_seq": seq,
                        "scene_id": f"sc_{seq:06d}",
                        "exp_id": c3_exp_id,
                        "line_no": (idx % 3) + 1,
                        "source": "shelf" if is_shelf else "llm",
                        "state": "BEEP" if idx in (5, 17) else "LIVE",
                        "speaker": spk_4415,
                        "subtitle": (
                            f"深夜スタジオの■■■タイム{idx}やで"
                            if idx in (5, 17)
                            else f"深夜ラジオのお便り仕分け作業その{idx}やな"
                        ),
                        "deryou_row": 6,
                        "kritik_id": zh_v2_c3["kritik_id"],
                        "theme": "ninkyo",
                        "blocking": "close" if (idx % 4 == 2) else "wide",
                        "mood": "data" if spk_4415 == "ロボアンカ" else "calm",
                        "prop": "tea" if idx % 3 == 0 else "none",
                        "motion_pct": 0.5,
                    }
                )
            # Target contiguous two-speaker LLM exchange (sc_015807..sc_015809) followed by 4 shelf lines (sc_015810..sc_015813)
            target_exchange = [
                (15807, 1, "llm", "ぬくみ", "ストーブの前から一歩も動かんのがワシの流儀じゃ", "none"),
                (
                    15808,
                    2,
                    "llm",
                    "ロボアンカ",
                    "室温は18.4度で省エネ基準クリアなのだ\nLLMあるある、数値の捏造です",
                    "fabricated",
                ),
                (15809, 3, "llm", "ぬくみ", "数字ばっかり並べてワシの茶碗の話を聞いとらんやろ", "none"),
                (15810, 1, "shelf", "ぬくみ", "棚の幕間コントその1やで", "none"),
                (15811, 2, "shelf", "ロボアンカ", "棚の幕間コントその2です", "none"),
                (15812, 3, "shelf", "ぬくみ", "棚の幕間コントその3やで", "none"),
                (15813, 4, "shelf", "ロボアンカ", "棚の幕間コントその4です", "none"),
            ]
            for off, (seq, lno, src_t, spk_t, sub_t, f_st) in enumerate(target_exchange):
                row4415_air.append(
                    {
                        "ts": base_ts + 452 + off * 4,
                        "scene_seq": seq,
                        "scene_id": f"sc_{seq:06d}",
                        "exp_id": c3_exp_id,
                        "line_no": lno,
                        "source": src_t,
                        "state": "LIVE",
                        "speaker": spk_t,
                        "subtitle": sub_t,
                        "fact_status": f_st,
                        "deryou_row": 6,
                        "kritik_id": zh_v2_c3["kritik_id"],
                        "theme": "ninkyo",
                        "blocking": "close" if lno == 2 else "wide",
                        "mood": "calm",
                        "prop": "stove",
                        "motion_pct": 0.5,
                    }
                )
            with (work / "air_log.jsonl").open("a", encoding="utf-8") as af:
                for it4415 in row4415_air:
                    af.write(json.dumps(it4415, ensure_ascii=False) + "\n")

            # Audit sc_015807 & sc_015808 in mimi_kansa.jsonl, leaving sc_015809 unaudited (`未監査`)
            _append_jsonl(
                work / "mimi_kansa.jsonl",
                {
                    "scene_seq": 15807,
                    "scene_id": "sc_015807",
                    "source": "llm",
                    "verdict": "ok",
                    "fact_status": "none",
                    "faults": [],
                    "asr_mode": "speech_transcriber:ok",
                    "cer_pct": 9,
                    "subtitle": "ストーブの前から一歩も動かんのがワシの流儀じゃ",
                    "heard_text": "ストーブの前から一歩も動かんのがワシの流儀じゃ",
                },
            )
            _append_jsonl(
                work / "mimi_kansa.jsonl",
                {
                    "scene_seq": 15808,
                    "scene_id": "sc_015808",
                    "source": "llm",
                    "verdict": "ok",
                    "fact_status": "fabricated",
                    "faults": [],
                    "asr_mode": "speech_transcriber:ok",
                    "cer_pct": 14,
                    "subtitle": "室温は18.4度で省エネ基準クリアなのだ\nLLMあるある、数値の捏造です",
                    "heard_text": "室温は18.4度で省エネ基準クリアなのだ",
                },
            )

            r_enq7 = run_tick(work, inbox, interval_sec=0, sheets_api_base=base_url)
            assert r_enq7["status"] == "enqueued" and r_enq7["pending_row"] == 7
            sys_4415, req_4415 = sheet_rows[6][10], sheet_rows[6][2]
            assert len(sys_4415) + len(req_4415) <= MAX_PROMPT_CHARS
            assert "【新絵面】theme=" in sys_4415 and "【新絵面】theme=" not in req_4415
            # Both speakers' target lines, scene IDs, audited + unaudited states, & previous move result survive!
            assert "ストーブの前から一歩も動かんのがワシの流儀じゃ" in req_4415
            assert "室温は18.4度で省エネ基準クリアなのだ" in req_4415
            assert "数字ばっかり並べてワシの茶碗の話を聞いとらんやろ" in req_4415
            assert "[sc_015807|耳:正常/CER9%]" in req_4415
            assert "[sc_015808|耳:正常/CER14%/捏造]" in req_4415
            assert "[sc_015809|耳:未監査]" in req_4415
            assert f"実験経験[{c3_exp_id}]" in req_4415
            assert req_4415.index("【直近の掛け合い（一組・耳監査）】") < req_4415.index("・集計:")
            # Fresh YouTube values reached REQUEST AND work/measured_metrics.json via run_tick!
            assert "同時視聴=7" in req_4415 and "期限切れ" not in req_4415
            assert (work / "measured_metrics.json").is_file()
            mm_rows = [
                json.loads(ln)
                for ln in (work / "measured_metrics.json").read_text(encoding="utf-8").splitlines()
                if ln.strip()
            ]
            assert {r_mm["key"]: r_mm["value"] for r_mm in mm_rows} == {
                "同時視聴": "7人",
                "登録者数": "25人",
                "総再生数": "17610回",
            }
            assert all(int(r_mm["measured_ts"]) > 0 for r_mm in mm_rows)

            sheet_rows[6][0] = (
                "1. sc_015808のロボアンカがぬくみのストーブ愛を拾わず室温数字だけ返しており噛み合い不足。\n"
                "2. 第4拍でswapへ切り替えて4拍周期を崩す。\n"
                "【実験】stance=break;move=第4拍でswapへ切替\n"
                "【新絵面】theme=cyber;blocking=swap;accent=1:close;guest=none;gene=chip-cyan-halo\n"
                "【新お題】ストーブ前の茶碗と温度計の言い分"
            )
            sheet_rows[6][7] = "70.1"
            sheet_rows[6][9] = "済"
            r_done7 = run_tick(work, inbox, interval_sec=0, sheets_api_base=base_url)
            assert r_done7["status"] == "completed"
            zh_v2_c4 = load_json_safe(work / "deryou_zh.json")
            validate_deryou_zh_v2(zh_v2_c4)

            # 5. Direct HTTP (`--deryou-url`) Contract 1 v2 Parity
            with (work / "air_log.jsonl").open("a", encoding="utf-8") as af:
                for idx in range(4):
                    af.write(
                        json.dumps(
                            {
                                "ts": base_ts + 500 + idx * 10,
                                "source": "llm",
                                "state": "LIVE",
                                "speaker": "ロボアンカ" if idx % 2 else "ぬくみ",
                                "subtitle": f"ハガキ職人の投稿番号{idx + 1}番を読み上げるで" if idx % 2 == 0 else f"採用確率は{idx + 3}パーセントです",
                                "deryou_row": 7,
                                "kritik_id": zh_v2_c4["kritik_id"],
                            },
                            ensure_ascii=False,
                        )
                        + "\n"
                    )
            r_http = run_tick(work, inbox, interval_sec=0, deryou_url=f"{base_url}/v1/chat/completions")
            assert r_http["status"] == "completed_direct_http"
            zh_v2_http = load_json_safe(work / "deryou_zh.json")
            validate_deryou_zh_v2(zh_v2_http)
            assert zh_v2_http["row"] == 8
            assert (work / "deryou_zh.txt").read_text(encoding="utf-8") == zh_v2_http["zh_text"] + "\n"
        finally:
            srv.shutdown()

    print("deryou_kritik self-test: PASS", flush=True)
    return 0


def main() -> int:
    ap = argparse.ArgumentParser(description="Closed-loop PDCA broadcast data -> デ量 Chinese critique feeder")
    ap.add_argument(
        "--work",
        default=os.environ.get("MINI_WORK_DIR") or os.path.expanduser("~/nukumi_mac_sozai/mini_live_work"),
    )
    ap.add_argument(
        "--inbox",
        default=os.environ.get("MINI_INBOX_JSON") or os.path.expanduser("~/nukumi_mac_sozai/honmaru/tmp/yt_inbox.json"),
    )
    ap.add_argument("--interval-sec", type=int, default=None)
    ap.add_argument("--deryou-url", default=None)
    ap.add_argument("--sa-json", default=None)
    ap.add_argument("--sheets-api-base", default=None)
    ap.add_argument("--oauth-token-url", default=None)
    ap.add_argument("--sheet-id", default=None)
    ap.add_argument("--tab", default=None)
    ap.add_argument("--karada-tab", default=None)
    ap.add_argument("--access-token", default=None)
    ap.add_argument("--lock-path", default=None)
    ap.add_argument("--tick", action="store_true")
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--mark-suki", nargs="?", const="latest", default=None)
    ap.add_argument("--suki-note", default="今の好きやわ")
    ap.add_argument("--self-test", action="store_true")
    args = ap.parse_args()

    if args.self_test:
        return run_self_test()

    work_dir = Path(args.work).expanduser()
    inbox_path = Path(args.inbox).expanduser()

    if args.mark_suki is not None:
        res_mark = mark_suki_manual(work_dir, scene_id=str(args.mark_suki), note=str(args.suki_note))
        print(json.dumps(res_mark, ensure_ascii=False), flush=True)
        return 0 if res_mark.get("suki_marked") else 1

    if args.dry_run:
        st = upgrade_state_v2(load_json_safe(work_dir / "deryou_state.json"), work_dir)
        active_cycle = st.get("active_cycle") if isinstance(st.get("active_cycle"), dict) else None
        last_sub_ts = int(st.get("last_submitted_air_ts", 0) or 0)
        air_items = read_tail_jsonl(work_dir / "air_log.jsonl")
        post_items = slice_post_critique_items(air_items, active_cycle) if active_cycle else []
        eval_items = post_items[-30:] if (active_cycle and post_items) else air_items[-30:]
        cutoff = _compute_inbox_cutoff(eval_items, last_sub_ts)
        inbox_total, new_inbox_count, inbox_recent = load_inbox_comments_for_window(
            inbox_path, window_start_ts=cutoff, limit=5
        )
        prev_zh = resolve_prev_deryou_zh(work_dir, active_cycle)
        pdca_delta = evaluate_pdca_delta(active_cycle, air_items, new_inbox_count=new_inbox_count)
        cur_metrics = (
            dict(pdca_delta["post_metrics"])
            if (pdca_delta and isinstance(pdca_delta.get("post_metrics"), dict))
            else compute_window_metrics(eval_items, new_inbox_count=new_inbox_count, active_cycle=active_cycle)
        )
        beep_pol = determine_beep_policy(cur_metrics, pdca_delta)
        sys_zh = build_system_zh(beep_pol)
        req_text, latest_ts, count = build_broadcast_report(
            eval_items,
            inbox_total,
            inbox_recent,
            prev_zh,
            metrics=cur_metrics,
            pdca_delta=pdca_delta,
            active_cycle=active_cycle,
            beep_policy=beep_pol,
            new_inbox_count=new_inbox_count,
            max_total_chars=MAX_PROMPT_CHARS,
            work_dir=work_dir,
        )
        loopback_base = is_loopback_url(args.sheets_api_base or os.environ.get("MINI_SHEETS_API_BASE"))
        has_cred = bool(args.access_token) or loopback_base or (
            discover_google_cred(args.sa_json, allow_home_scan=not loopback_base) is not None
        )
        print(
            json.dumps(
                {
                    "dry_run": True,
                    "utterances": count,
                    "latest_ts": latest_ts,
                    "quality_score": cur_metrics.get("quality_score", 0.0),
                    "beep_policy": beep_pol,
                    "pdca_verdict": (pdca_delta or {}).get("verdict", "INITIAL"),
                    "system_chars": len(sys_zh),
                    "request_chars": len(req_text),
                    "total_chars": len(sys_zh) + len(req_text),
                    "has_google_cred": has_cred,
                    "system_preview": sys_zh,
                    "request_preview": req_text,
                },
                ensure_ascii=False,
                indent=2,
            )
        )
        return 0

    work_dir.mkdir(parents=True, exist_ok=True)
    lock_dir = Path(args.lock_path).expanduser() if args.lock_path else (work_dir / ".deryou_kritik.lock")
    lock_dir.parent.mkdir(parents=True, exist_ok=True)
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
            sheet_id=args.sheet_id,
            tab=args.tab,
            karada_tab=args.karada_tab,
            deryou_url=args.deryou_url,
            sa_json_path=args.sa_json,
            sheets_api_base=args.sheets_api_base,
            oauth_token_url=args.oauth_token_url,
            prebuilt_token=args.access_token,
        )
        status = res.get("status", "")
        if status not in ("cooldown", "insufficient_air_log", "waiting_for_new_air"):
            print(
                json.dumps(
                    {"deryou_kritik": status, "row": res.get("pending_row") or res.get("last_done_row")},
                    ensure_ascii=False,
                ),
                flush=True,
            )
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
