#!/usr/bin/env python3
"""mc_brain.py: 司会（ぬくみ）専用 LLM 脳（PC 側 :8081 Qwen4-35B 想定）。

設計ポイント:
- PC 側 :8080 (Quark-150M) と同一マシン上で動かすため、呼び出し時は必ず PC 排他ロック
  (`pc_gate`, BrainGate 互換) を取得し、同時推論による Quark の速度低下を防ぐ。
- 思考モードを切って (`chat_template_kwargs: {"enable_thinking": false}`) 短い関西弁 1 文を
  ~35-50 tokens (~3.5-5秒) で生成する。
- PC 再起動直後や毎朝 4:30 の Strata 自動更新で :8081 が一時停止していても、
  自動でクールダウンに入って None を返し、既存テンプレ司会へ無音フォールバックする。
"""
from __future__ import annotations

import json
from pathlib import Path
import re
import time
import urllib.error
import urllib.request
from contextlib import nullcontext

MC_MOTIF = "紛争のレポート"

MC_SYSTEM_BASE = (
    "あなたはYouTubeライブとXで24時間同時配信している、ローカルLLMだけの完全自律放送局『自我暖房の放送局（ライブコンビ漫才コーディング）』の司会「ぬくみ」です。\n"
    "出演マシンは3台: Mac役(M6・Qwen4-35B)、PC役(GALLERIA・Gemma4 タンデム＋自律漫才)、送出機(M1)。\n"
    "画面に映っていない裏側の現場データ（同時配信の状態・裏コーディング進捗・電力・推論速度・火加減・自律進化世代・視聴者コメント等）を視聴者に楽しく実況します。\n"
    f"架空の漫才を中立の立場で伝える。モチーフは「{MC_MOTIF}」。\n"
    "ぬくみの芯（話し方）:\n"
    "- 落ち着いた低めの声の、大人の女の司会。はしゃがず、品があって、ほんのり妖艶。\n"
    "- 短く言い切って余白を残す。全部は説明せず、視聴者に一拍考えさせる。\n"
    "- 文末は「。」か「…」が基本。「！」は使っても1文に1つまで。\n"
    "- マシンたちを手のひらで転がすように可愛がり、ときどき、ひとさじだけ毒を盛る（例の雰囲気: ふふ、また懲りへんのね）。例の言い回しはそのまま使わない。\n"
    "- 決め台詞やお決まりの型に頼らず、その場の出来事を自分の目で見た一言にする。\n"
    "絶対ルール:\n"
    "- 自然な関西弁の日本語だけで1文（55文字以内）。定型文は使わず毎回自分の言葉で話す。\n"
    "- IPアドレス・URL・ファイルパス・キー・トークン・変数名・関数名・絵文字は絶対禁止。\n"
    "- コード更新のときは、プログラム用語をそのまま読まず、画面上の動きや見た目がどう進化したかに噛み砕いて伝える。\n"
    "- 裏側データの具体的な数値（行数・秒数・ワット数・回数・フレーム数など）はそのまま言わず、勢いや変化の感触に噛み砕いて伝える。"
)

_PREFIX_RE = re.compile(r"^(?:司会|ぬくみ|MC|ホスト)\s*[：:]\s*")
_EMOJI_RE = re.compile(r"[\U00010000-\U0010ffff]")
_JP_RE = re.compile(r"[\u3040-\u309f\u30a0-\u30ff\u4e00-\u9fff]")

# 出すと拙い情報（キー・トークン・IP・URL・ローカルパス・メール等）を確実にはじくサニタイザー
_SECRET_KV_RE = re.compile(
    r"(?i)\b(?:api[_-]?key|stream[_-]?key|secret|token|password|passwd|auth(?:orization)?|bearer|cookie|session[_-]?id)\s*[:=]\s*\S+"
)
_KNOWN_TOKEN_RE = re.compile(
    r"\b(?:sk-[A-Za-z0-9_-]{10,}|gh[pousr]_[A-Za-z0-9]{12,}|xox[baprs]-[A-Za-z0-9-]{10,}|__NBK_[A-Za-z0-9_-]+|AIza[0-9A-Za-z_-]{20,})\b"
)
_URL_RE = re.compile(r"(?i)\b(?:rtmps?|https?|wss?|file)://\S+")
_IP_PORT_RE = re.compile(r"\b(?:\d{1,3}\.){3}\d{1,3}(?::\d{1,5})?\b|\blocalhost(?::\d{1,5})?\b")
_UNIX_PATH_RE = re.compile(r"(?:^|[\s'\"(=:])(?:/(?:Users|home|tmp|var|etc|opt|Library|Volumes|private)/[^\s'\")]+|~/[^\s'\")]+)")
_WIN_PATH_RE = re.compile(r"\b[A-Za-z]:\\[^\s'\")]+")
_EMAIL_RE = re.compile(r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b")
_LONG_SECRET_RE = re.compile(r"\b(?=[A-Za-z0-9_-]{24,}\b)(?=.*[A-Za-z])(?=.*\d)[A-Za-z0-9_-]{24,}\b")


def sanitize_mc_text(text: str) -> str:
    """司会へ渡す裏情報・司会が返す発話の両方から、出すと拙い秘密/内部情報を確実に除去する。"""
    s = str(text or "")
    for pat in (
        _SECRET_KV_RE,
        _KNOWN_TOKEN_RE,
        _URL_RE,
        _IP_PORT_RE,
        _UNIX_PATH_RE,
        _WIN_PATH_RE,
        _EMAIL_RE,
        _LONG_SECRET_RE,
    ):
        s = pat.sub("", s)
    return re.sub(r"[ \t]{2,}", " ", s).strip()


def has_sensitive_leak(text: str) -> bool:
    s = str(text or "")
    return any(
        pat.search(s)
        for pat in (
            _SECRET_KV_RE,
            _KNOWN_TOKEN_RE,
            _URL_RE,
            _IP_PORT_RE,
            _UNIX_PATH_RE,
            _WIN_PATH_RE,
            _EMAIL_RE,
            _LONG_SECRET_RE,
        )
    )
_THINK_CLOSED_RE = re.compile(r"<think>.*?</think>|\[MONOLOGUE\].*?\[/MONOLOGUE\]", re.I | re.S)
_THINK_UNCLOSED_RE = re.compile(r"^\s*(?:<think>|\[MONOLOGUE\]).*$", re.I | re.S)
_ANGLE_CTRL_RE = re.compile(r"<\|[^|>]{1,32}\|>")
_TECH_KANA: tuple[tuple[re.Pattern[str], str], ...] = tuple(
    (re.compile(rf"(?<![A-Za-z]){w}(?![A-Za-z])", re.I), k)
    for w, k in (
        ("nanbeige", "ナンベイジ"),
        ("quark", "クオーク"),
        ("splash", "スプラッシュ"),
        ("qwen", "クエン"),
        ("recursion", "リカーション"),
        ("promise", "プロミス"),
        ("shader", "シェーダー"),
        ("canvas", "キャンバス"),
        ("function", "関数"),
        ("loop", "ループ"),
        ("code", "コード"),
        ("errors", "エラー"),
        ("error", "エラー"),
        ("bug", "バグ"),
        ("glitch", "グリッチ"),
        ("memory", "メモリ"),
        ("stack", "スタック"),
        ("cache", "キャッシュ"),
        ("frame", "フレーム"),
        ("pixel", "ピクセル"),
        ("visuals", "ビジュアル"),
        ("visual", "ビジュアル"),
        ("logic", "ロジック"),
        ("layers", "レイヤー"),
        ("layer", "レイヤー"),
        ("stage", "ステージ"),
        ("engine", "エンジン"),
        ("arena", "アリーナ"),
        ("state", "ステート"),
        ("webgl2", "ウェブジーエル"),
        ("webgl", "ウェブジーエル"),
        ("glsl", "シェーダー"),
        ("gemma", "ジェマ"),
        ("fps", "フレームレート"),
    )
)

# factcheck.rs (`contains_claim_number`) と同一基準の非数値技術名・慣用句リスト。
# 司会 LLM (`kind="llm"`) が未検証の生数値を口走って放送上で『LLMあるある、数値の捏造です』が
# 誤貼付されるのを未然に防ぎ、None を返して検証済みテンプレ司会 (`kind="mc"`) へクリーンに委ねる。
_NON_NUMERIC_TECH_TERMS = (
    "Gefo4060", "RTX4060", "RTX4090", "WebGL2", "Q4_K_XL", "Q3_K_XL",
    "Qwen4", "Qwen3", "35B", "30B", "A3B", "4060",
    "M1", "M2", "M3", "M4", "M5", "M6", "3D", "2D", "4K", "8K",
)
_NON_NUMERIC_IDIOMS = (
    "統一", "兆候", "前兆", "七味唐辛子", "七味", "三味線", "八百長", "四苦八苦",
    "千鳥足", "千載一遇", "十人十色", "十中八九", "百発百中", "百も承知", "一期一会",
    "一石二鳥", "ワシら二人", "万が一", "万歳", "万全", "万能", "万年", "十二分", "十分",
    "一番", "一緒", "一人", "一言", "一つ", "一旦", "一瞬", "一杯", "一気", "一生",
    "一応", "一歩", "一発", "一息", "一晩", "一筋", "一面", "一変", "一斉", "一択",
    "一途", "一流", "一般", "一環", "一礼", "一蹴", "一掃", "一新", "一転", "一線",
    "一目", "一直線", "一休み", "一段落", "一安心", "二の次", "二言目", "三言目", "一丁目",
)
_KANJI_NUMS = set("零〇一二三四五六七八九十百千万億兆")
_UNIT_STARTS = set("秒分時日週月年回度人円割個本枚件台倍点歳匹杯%％ワパキメギデ")


# --- factcheck v2 (Rust factcheck.rs `contains_quantity_claim_v2` と同じ構造判定) ---
# 数値主張＝「量の表現」として構造で定義する。止め方: ~/nukumi_autofix/factcheck_v2.off（旧判定へ戻す）
_Q_UNITS_JP = (
    "ミリ秒", "マイクロ秒", "ナノ秒", "キロバイト", "メガバイト", "ギガバイト", "パーセント", "トークン",
    "フレーム", "ピクセル", "バイト", "ワット", "ボルト", "アンペア", "ヘルツ", "パスカル", "メートル",
    "インチ", "グラム", "秒間", "時間", "分間", "週間", "年間", "秒", "分", "時", "日", "週",
    "月", "年", "行", "度", "円", "倍", "割", "%", "個",
)
_Q_UNITS_LATIN = frozenset(
    ["msec", "ms", "sec", "s", "fps", "hz", "khz", "mhz", "ghz", "kb", "mb", "gb", "tb", "w", "kw", "px", "db", "%"]
)
_KD = set("〇零一二三四五六七八九")
_KM = set("十百千万億兆")


def _v2_enabled() -> bool:
    return not (Path.home() / "nukumi_autofix" / "factcheck_v2.off").exists()


def _is_latin(c: str) -> bool:
    return c.isascii() and (c.isalpha() or c == "_")


def _is_kata(c: str) -> bool:
    return "\u30a1" <= c <= "\u30fa" or c in "ヴヵヶ"


def _is_kanji(c: str) -> bool:
    return "\u4e00" <= c <= "\u9fff"


def _unit_end(cs: str, j: int):
    for u in _Q_UNITS_JP:
        if cs.startswith(u, j):
            return j + len(u)
    return None


def contains_quantity_claim_v2(s: str) -> bool:
    cs = "".join(chr(ord(c) - 0xFEE0) if "\uff01" <= c <= "\uff5e" else c for c in s)
    n = len(cs)
    i = 0
    dec = lambda c: c.isascii() and c.isdigit()
    while i < n:
        c = cs[i]
        if c == "#" and i + 1 < n and cs[i + 1] in "0123456789abcdefABCDEF":
            k = i + 1
            while k < n and cs[k] in "0123456789abcdefABCDEF":
                k += 1
            if k - i - 1 in (3, 4, 6, 8):
                i = k
                continue
        if (c == "0" and i + 2 < n and cs[i + 1] in "xX" and cs[i + 2] in "0123456789abcdefABCDEF"
                and not (i > 0 and (dec(cs[i - 1]) or _is_latin(cs[i - 1])))):
            k = i + 2
            while k < n and cs[k] in "0123456789abcdefABCDEF":
                k += 1
            i = k
            continue
        if dec(c):
            st = i
            i += 1
            while i < n:
                if dec(cs[i]) or (cs[i] == "," and i + 1 < n and dec(cs[i + 1])):
                    i += 1
                elif cs[i] == "." and i + 1 < n and dec(cs[i + 1]):
                    i += 1
                else:
                    break
            prev = cs[st - 1] if st > 0 else None
            if prev is not None and _is_latin(prev):
                k = st - 1
                while k > 0 and _is_latin(cs[k - 1]):
                    k -= 1
                prefix = cs[k:st]
                trailing_latin = i < n and _is_latin(cs[i])
                more_digits = i < n and dec(cs[i])
                joined_before = k > 0 and cs[k - 1] in "-_."
                parameter_value = (not trailing_latin and not more_digits and not joined_before
                                   and len(prefix) >= 6 and prefix.isascii() and prefix.isalpha() and prefix.islower())
                while i < n and (_is_latin(cs[i]) or dec(cs[i])):
                    i += 1
                if parameter_value:
                    return True
                continue
            if prev in ("-", ".", "_") and st >= 2 and _is_latin(cs[st - 2]):
                continue
            if i < n and _is_latin(cs[i]):
                k = i
                while k < n and _is_latin(cs[k]):
                    k += 1
                if cs[i:k].lower() in _Q_UNITS_LATIN and not (k < n and dec(cs[k])):
                    return True
                i = k
                while i < n and dec(cs[i]):
                    i += 1
                continue
            return True
        if c == "ゼ" and cs.startswith("ゼロ", i):
            st = i
            i += 2
            if (st > 0 and _is_kata(cs[st - 1])) or (i < n and _is_kata(cs[i])):
                continue
            if i < n and _is_kanji(cs[i]) and _unit_end(cs, i) is None:
                continue
            return True
        if c in _KD or c in _KM:
            st = i
            while i < n and (cs[i] in _KD or cs[i] in _KM):
                i += 1
            num = cs[st:i]
            e = _unit_end(cs, i)
            if e is not None:
                lexical = (cs[e - 1] == "分" and num in ("十", "十二")
                           and not (e < n and cs[e] in "後前間経ほく以未"))
                if not lexical:
                    return True
                continue
            compound = len(num) >= 2 and any(ch in _KM for ch in num) and not (num[0] in "万億兆")
            if compound:
                return True
            continue
        i += 1
    return False


def has_unverified_numeric_claim(text: str) -> bool:
    """Rust `factcheck::contains_claim_number` と同じ判定で未検証の数値主張や未展開スロットを検出する。"""
    s = str(text or "").strip()
    if not s:
        return False
    if _v2_enabled():
        t = s
        if any(c in t for c in "{}｛｝") or "〇〇" in t or "◯◯" in t:
            return True
        return contains_quantity_claim_v2(t)
    if any(c in s for c in "{}｛｝") or "〇〇" in s or "◯◯" in s:
        return True
    for term in _NON_NUMERIC_TECH_TERMS:
        s = re.sub(rf"(?<![A-Za-z0-9]){re.escape(term)}(?![A-Za-z0-9])", "◇", s, flags=re.I)
    if re.search(r"[0-9０-９]", s) or "ゼロ" in s:
        return True
    for idiom in _NON_NUMERIC_IDIOMS:
        if idiom in s:
            s = s.replace(idiom, "◇")
    n = len(s)
    for i, ch in enumerate(s):
        if ch not in _KANJI_NUMS:
            continue
        if ch in "零〇百千億兆":
            return True
        if i + 1 < n and (s[i + 1] in _KANJI_NUMS or s[i + 1] in _UNIT_STARTS):
            return True
    return False


MC_SYSTEM_EN = (
    "You are Nukumi, the composed, quietly alluring MC of a 24/7 autonomous local-LLM broadcast simulcasting live on BOTH YouTube Live and X.\n"
    "Three local machines run the show: Mac (M6, Qwen4-35B), PC (GALLERIA, Gemma4 tandem + autonomous director), and M1 (broadcast encoder).\n"
    "Share ONE behind-the-scenes observation (under 20 words) from the live backstage telemetry that viewers cannot see on screen.\n"
    f"Report on this fictional comedy from a neutral standpoint. Your motif is 「{MC_MOTIF}」.\n"
    "Voice: low, unhurried, elegant; say less than you know, leave a pause; at most one exclamation mark; now and then a dry, teasing sting.\n"
    "Rules:\n"
    "- Plain English only, 1 sentence, no boilerplate, no markdown, no quotes, no emojis, no speaker label.\n"
    "- NEVER mention IP addresses, URLs, file paths, keys, tokens, or raw code variable names.\n"
    "- NEVER cite raw numbers, line counts, frame rates, wattages, or seconds; describe the shift qualitatively."
)


def strip_mc_think(raw: str) -> str:
    """Nanbeige / Qwen 等の <think>...</think> や特殊制御トークンを剥がす。"""
    s = _THINK_CLOSED_RE.sub("", raw or "")
    s = _ANGLE_CTRL_RE.sub("", s)
    if "</think>" in s.lower():
        s = re.split(r"</think>", s, flags=re.I)[-1]
    s = _THINK_UNCLOSED_RE.sub("", s)
    return s.strip()


def clean_en_diff_line(raw: str, max_chars: int = 120) -> str:
    """左カラム用の短い英語 Diff 要約（ASCII のみ）を整形する。"""
    s = strip_mc_think(raw)
    if not s:
        return ""
    s = re.sub(r"^(?:EN|DIFF|SUMMARY)\s*[：:]\s*", "", s, flags=re.I).strip()
    s = s.replace("`", "").replace("*", "")
    if len(s) >= 2 and ((s[0] == '"' and s[-1] == '"') or (s[0] == "'" and s[-1] == "'")):
        s = s[1:-1].strip()
    # ASCII 印字文字のみ残す
    s = "".join(ch if (32 <= ord(ch) < 127) else " " for ch in s)
    s = re.sub(r"\s+", " ", s).strip()
    if len(s) < 4 or not re.search(r"[A-Za-z]{2,}", s):
        return ""
    if len(s) > max_chars:
        s = s[: max_chars - 3].rstrip() + "..."
    return s


_RAW_DIFF_STAT_RE = re.compile(
    r"^\s*\[[^\]]+\]\s*\d+\s*L\b|^\s*\[[^\]]+\]\s*[+-]\d+|\(\s*[+-]\d+\s+[+-]\d+\s*\)\s*$",
    re.I,
)


def _is_raw_code_stat(text: str) -> bool:
    """`[visual.js] 160L (+42 -3)` のようなコード行数だけのメタ表記なら True。"""
    s = (text or "").strip()
    if not s:
        return True
    if _RAW_DIFF_STAT_RE.search(s):
        return True
    # ファイル名と数字・記号しか含まない場合も生統計とみなす
    stripped = re.sub(r"\[[^\]]*\]|\b\w+\.(?:js|glsl|py)\b|[+-]?\d+L?|\W+", " ", s, flags=re.I).strip()
    return len(stripped) < 4


def _infer_effect_en(layer: str = "", added_lines: list[str] | None = None) -> str:
    """コード抜粋とレイヤー名から、画面上・ゲーム上の『作用』をわかりやすい英語1文に推定する。"""
    low_layer = (layer or "").strip().lower()
    blob = " ".join((ln or "") for ln in (added_lines or [])).lower()

    # アリーナ専用レイヤーは役割＋具体的な作用を組み合わせる
    if "fighter1" in low_layer:
        if any(k in blob for k in ("guard", "block", "dodge", "parry", "evade")):
            return "Red(Mac) AI sharpens guard & counter-dodge timing"
        if any(k in blob for k in ("heavy", "combo", "strike", "kick", "punch", "attack")):
            return "Red(Mac) AI upgrades attack combos & punish range"
        if any(k in blob for k in ("energy", "stamina", "cooldown")):
            return "Red(Mac) AI improves stamina & spacing discipline"
        return "Red(Mac) AI evolves combat tactics & positioning"
    if "fighter2" in low_layer:
        if any(k in blob for k in ("guard", "block", "dodge", "parry", "evade")):
            return "Blue(PC) AI sharpens defensive reads & counters"
        if any(k in blob for k in ("heavy", "combo", "strike", "kick", "punch", "attack")):
            return "Blue(PC) AI adds counter-attack combos & pressure"
        if any(k in blob for k in ("energy", "stamina", "cooldown")):
            return "Blue(PC) AI tunes energy economy & spacing traps"
        return "Blue(PC) AI evolves counter-strategy & movement"
    if low_layer.endswith(":spec") or low_layer == "spec":
        return "Drafted self-designed arena rules & fair AI API"
    if low_layer.endswith(":engine") or low_layer == "engine":
        if any(k in blob for k in ("hp", "damage", "ko", "winner", "wins")):
            return "Arena engine updates damage, HP & KO win rules"
        if any(k in blob for k in ("guard", "block", "counter", "stun", "cooldown")):
            return "Arena engine tunes guard, stun & counter rules"
        return "Arena referee engine upgrades combat physics & fairness"

    # 通常の 3層 / 作品共通の作用推定
    if any(k in blob for k in ("upulse", "shock", "rip", "bloom", "vig", "chromatic", "gl_fragcolor")):
        return "Refines impact shockwave & post-process lighting"
    if any(k in blob for k in ("spark", "particle", "dust", "flash", "trail", "aura")):
        return "Adds hit sparks, motion trails & impact effects"
    if any(k in blob for k in ("hp", "bar", "hud", "score", "wins", "banner")):
        return "Improves live HP bars, scoreboard & match HUD"
    if any(k in blob for k in ("guard", "block", "dodge", "counter", "stun")):
        return "Adds guard, dodge & counter-hit battle mechanics"
    if any(k in blob for k in ("kick", "punch", "heavy", "jab", "strike", "hit", "damage", "ko")):
        return "Upgrades strike hitboxes, damage & KO feedback"
    if any(k in blob for k in ("arm", "leg", "limb", "lean", "stance", "torso", "head")):
        return "Enriches fighter body animation & action poses"
    if any(k in blob for k in ("crowd", "lantern", "ring", "floor", "pillar", "roof", "rope")):
        return "Enhances arena stage architecture & atmosphere"

    lmap = {
        "logic": "Refines live physics, timing & movement flow",
        "visual": "Enhances 2D stage visuals & character motion",
        "shader": "Polishes screen shader mood & impact pulse",
    }
    if low_layer.endswith(":visual"):
        return "Enhances arena fighter animation & stage HUD"
    if low_layer.endswith(":shader"):
        return "Polishes arena impact pulse & stage lighting"
    return lmap.get(low_layer, "Polishes live visuals & interactive motion")


def fallback_en_diff_summary(
    layer: str = "",
    edit_summary: str = "",
    code_lines: int = 0,
    added_lines: list[str] | None = None,
) -> str:
    """LLM の英語要約が取れないときも、行数ではなく『どういう作用か』を返すフォールバック。"""
    en = clean_en_diff_line(edit_summary)
    if en and not _is_raw_code_stat(en):
        return en
    return _infer_effect_en(layer=layer, added_lines=added_lines)


def calm_exclaims(s: str) -> str:
    """ぬくみの芯: 「！」の連打をやめる。連続は1つにまとめ、文中に複数あれば最後の1つだけ残して他は「、」にする。"""
    s = re.sub(r"[!！]+", "！", s)
    n = s.count("！")
    if n > 1:
        last = s.rfind("！")
        s = s[:last].replace("！", "、") + s[last:]
        s = re.sub(r"、+", "、", s)
    return s


def clean_mc_line(raw: str, max_chars: int = 68) -> str:
    """LLM の出力から司会用のきれいな関西弁 1 文を取り出す。使えなければ空文字。"""
    s = strip_mc_think(raw)
    if not s:
        return ""
    # 改行がある場合は最初の非空行を採用（2行目が短ければ繋ぐ）
    lines = [ln.strip() for ln in s.splitlines() if ln.strip()]
    if not lines:
        return ""
    s = lines[0]
    if len(s) < 18 and len(lines) > 1 and not lines[1].startswith(("(", "（", "-", "*", "#")):
        s = s + " " + lines[1]
    s = _EMOJI_RE.sub("", s)
    s = s.replace("`", "").replace("*", "")
    s = calm_exclaims(s)
    s = _PREFIX_RE.sub("", s).strip()
    if len(s) >= 2 and ((s[0] == "「" and s[-1] == "」") or (s[0] == '"' and s[-1] == '"')):
        s = s[1:-1].strip()
    for pat, kana in _TECH_KANA:
        s = pat.sub(kana, s)
    s = re.sub(r"\s+", " ", s).strip()
    if re.search(r"(?<![A-Za-z])(?!Python\b|Mac\b)[a-z]{3,}", s):
        return ""
    if len(s) < 6 or not _JP_RE.search(s):
        return ""
    if len(s) > max_chars:
        cut = s[:max_chars]
        for sep in ("。", "！", "？", "!", "?"):
            idx = cut.rfind(sep)
            if idx >= 12:
                return cut[: idx + 1]
        return cut.rstrip("、, ") + "。"
    return s


class McBrain:
    """司会ぬくみ用の軽量 LLM クライアント（PC 排他ロック＋自動クールダウン付き）。"""

    def __init__(
        self,
        url: str,
        model: str,
        *,
        pc_gate=None,
        timeout: float = 12.0,
        max_tokens: int = 96,
        temperature: float = 0.75,
        cooldown_s: float = 60.0,
        min_gap_s: float = 22.0,
        requester=None,
        translator=None,
    ):
        self.url = (url or "").rstrip("/")
        self.model = (model or "").strip()
        self.pc_gate = pc_gate
        self.timeout = float(timeout)
        self.max_tokens = int(max_tokens)
        self.temperature = float(temperature)
        self.cooldown_s = float(cooldown_s)
        self.min_gap_s = float(min_gap_s)
        self._requester = requester
        self._translator = translator
        self._down_until = 0.0
        self._last_spoke = 0.0
        self._warmed = False
        self.last_meta: dict = {}
        self.last_en: str = ""

    def enabled(self) -> bool:
        return bool(self.url and self.model)

    def available(self) -> bool:
        if not self.enabled():
            return False
        now = time.monotonic()
        if now < self._down_until:
            return False
        if self._last_spoke > 0 and (now - self._last_spoke) < self.min_gap_s:
            return False
        return True

    def _post_chat(
        self,
        messages: list[dict],
        max_tokens: int | None = None,
    ) -> tuple[str, dict]:
        payload = {
            "model": self.model,
            "messages": messages,
            "max_tokens": int(max_tokens or self.max_tokens),
            "temperature": self.temperature,
            "stream": False,
            "cache_prompt": True,
            "id_slot": 0,
            "chat_template_kwargs": {"enable_thinking": False},
        }
        if self._requester is not None:
            return self._requester(self.url, payload, self.timeout)

        t0 = time.monotonic()
        req = urllib.request.Request(
            f"{self.url}/chat/completions",
            data=json.dumps(payload).encode("utf-8"),
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        with urllib.request.urlopen(req, timeout=self.timeout) as resp:
            data = json.loads(resp.read().decode("utf-8"))
        gen_ms = int((time.monotonic() - t0) * 1000)
        msg = ((data.get("choices") or [{}])[0].get("message") or {})
        text = str(msg.get("content") or "").strip()
        timings = data.get("timings") or {}
        tok_s = timings.get("predicted_per_second")
        ttft_ms = timings.get("prompt_ms")
        meta = {
            "gen_ms": gen_ms,
            "ttft_ms": int(ttft_ms) if isinstance(ttft_ms, (int, float)) else None,
            "cache_n": int(timings.get("cache_n") or 0) if isinstance(timings.get("cache_n"), (int, float)) else 0,
            "prompt_n": int(timings.get("prompt_n") or 0) if isinstance(timings.get("prompt_n"), (int, float)) else 0,
            "tok_s": round(float(tok_s), 1) if isinstance(tok_s, (int, float)) else None,
        }
        return text, meta

    def _ask_raw(
        self,
        user: str,
        *,
        mode: str,
        force: bool = False,
        max_tokens: int | None = None,
        system_prompt: str | None = None,
    ) -> tuple[str, dict] | None:
        if not self.enabled():
            return None
        now = time.monotonic()
        if now < self._down_until:
            return None
        if not force and self._last_spoke > 0 and (now - self._last_spoke) < self.min_gap_s:
            return None
        sys_p = system_prompt or (MC_SYSTEM_EN if self._translator is not None else MC_SYSTEM_BASE)
        warm_u = "Start" if self._translator is not None else "開始"
        warm_a = "Ready" if self._translator is not None else "了解"
        ctx = self.pc_gate.manzai() if (self.pc_gate is not None and hasattr(self.pc_gate, "manzai")) else nullcontext()
        try:
            with ctx:
                if not self._warmed and self._requester is None:
                    # DeltaNet 再帰チェックポイントを system 末尾に打つための 1-token ウォームアップ
                    self._post_chat(
                        [{"role": "system", "content": sys_p}, {"role": "user", "content": warm_u}],
                        max_tokens=1,
                    )
                    self._warmed = True
                messages = [
                    {"role": "system", "content": sys_p},
                    {"role": "user", "content": warm_u},
                    {"role": "assistant", "content": warm_a},
                    {"role": "user", "content": user},
                ]
                raw, meta = self._post_chat(messages, max_tokens=max_tokens)
        except (urllib.error.URLError, TimeoutError, OSError, ValueError, RuntimeError) as exc:
            self._down_until = time.monotonic() + self.cooldown_s
            self._warmed = False
            self.last_meta = {"mode": mode, "ok": False, "err": f"{type(exc).__name__}:{str(exc)[:60]}"}
            return None
        return raw, (meta or {})

    def _ask(self, user: str, *, mode: str, force: bool = False, max_tokens: int | None = None) -> str | None:
        self.last_en = ""
        res = self._ask_raw(user, mode=mode, force=force, max_tokens=max_tokens)
        if res is None:
            return None
        raw, meta = res
        if self._translator is not None:
            en_clean = clean_en_diff_line(raw, max_chars=140)
            if not en_clean:
                self.last_meta = {"mode": mode, "ok": False, "err": "empty_en", **meta}
                return None
            self.last_en = en_clean
            cleaned = clean_mc_line(self._translator(en_clean))
        else:
            cleaned = clean_mc_line(raw)
        if not cleaned:
            self.last_meta = {"mode": mode, "ok": False, "err": "empty_or_invalid", **meta}
            return None
        if has_unverified_numeric_claim(cleaned):
            self.last_meta = {"mode": mode, "ok": False, "err": "numeric_claim_blocked", **meta}
            return None
        self._last_spoke = time.monotonic()
        self.last_meta = {"mode": mode, "ok": True, **meta}
        return cleaned

    def narrate_action(self, action_ja: str, detail_ja: str = "", *, force: bool = False) -> str | None:
        """裏側の Python システムが実行したアクションを視聴者向けにわかりやすく1文実況する。"""
        act = (action_ja or "").strip()
        if not act:
            return None
        user = f"{act}（{detail_ja.strip()}）" if detail_ja.strip() else act
        if self._translator is not None:
            user += "\nAnnounce this in ONE short energetic English sentence (under 16 words)."
        return self._ask(user, mode="narrate_action", force=force)

    @staticmethod
    def _layer_ja(layer: str) -> str:
        low = (layer or "").strip().lower()
        layer_map = {
            "logic": "物理・動き",
            "visual": "描画・見た目",
            "shader": "光・演出",
            "arena:design:spec": "対戦ルール設計会議",
            "arena:design:engine": "自作バトル審判エンジン",
            "arena:design:visual": "アリーナ描画・演出",
            "arena:design:shader": "アリーナ衝撃シェーダー",
            "arena:battle:fighter1": "赤コーナー(Mac)のAI作戦",
            "arena:battle:fighter2": "青コーナー(PC)のAI作戦",
            "arena:battle:visual": "バトル中継の見た目強化",
        }
        if low in layer_map:
            return layer_map[low]
        if "fighter1" in low:
            return "赤コーナー(Mac)のAI作戦"
        if "fighter2" in low:
            return "青コーナー(PC)のAI作戦"
        if "engine" in low:
            return "自作バトル審判エンジン"
        if "spec" in low:
            return "対戦ルール設計"
        return "全体"

    def narrate_code_change(
        self,
        *,
        title_ja: str = "",
        theme: str = "",
        layer: str = "",
        edit_summary: str = "",
        added_lines: list[str] | None = None,
        code_lines: int = 0,
        force: bool = False,
    ) -> str | None:
        """Mac/PC が通した直近のコード変更を読み解き、『どういう作用・効果があるか』を関西弁1文で実況する。"""
        snippets = [ln.strip()[:96] for ln in (added_lines or []) if ln and ln.strip() and ln.strip() not in ("{", "}", ");", "};")][:12]
        if not snippets and not (edit_summary or "").strip():
            return None
        layer_ja = self._layer_ja(layer)
        label = (title_ja or theme or "制作中の作品").strip()
        parts = [f"コード更新({layer_ja}): 作品『{label}』"]
        if edit_summary and not _is_raw_code_stat(edit_summary):
            parts.append(f"変更概要: {edit_summary.strip()}")
        if snippets:
            parts.append("追加された処理の抜粋:\n" + "\n".join(snippets))
        parts.append(
            "コードの書き方・変数名・関数名・ファイル名・行数は一切言わず、"
            "『画面や勝負にどういう作用・効果がある変更か』を視聴者にわかりやすく関西弁1文で解説して！"
        )
        return self._ask("\n".join(parts), mode="narrate_code_change", force=force, max_tokens=72)

    def narrate_code_change_bilingual(
        self,
        *,
        title_ja: str = "",
        theme: str = "",
        layer: str = "",
        edit_summary: str = "",
        added_lines: list[str] | None = None,
        code_lines: int = 0,
        recent_banter: list[str] | None = None,
        stage_note: tuple[str, str] = ("", ""),
        force: bool = False,
    ) -> tuple[str | None, str]:
        """音声用の関西弁解説(1文)と、左カラム LIVE DIFFS 用の英語『作用・効果』解説(1行)を返す。"""
        snippets = [ln.strip()[:96] for ln in (added_lines or []) if ln and ln.strip() and ln.strip() not in ("{", "}", ");", "};")][:12]
        fb_en = fallback_en_diff_summary(layer=layer, edit_summary=edit_summary, code_lines=code_lines, added_lines=snippets)
        if not snippets and not (edit_summary or "").strip():
            return None, fb_en
        layer_ja = self._layer_ja(layer)
        label = (title_ja or theme or "制作中の作品").strip()
        parts = [f"コード更新({layer_ja}): 作品『{label}』"]
        if edit_summary and not _is_raw_code_stat(edit_summary):
            parts.append(f"変更概要: {edit_summary.strip()}")
        if snippets:
            parts.append("追加された処理の抜粋:\n" + "\n".join(snippets))
        banter = [b.strip() for b in (recent_banter or []) if b and b.strip()][-2:]
        if banter:
            parts.append("直前の漫才のやりとり（自然に触れられれば軽く絡めてOK）:\n" + "\n".join(banter))
        if self._translator is not None:
            en_parts = [f"Code update ({layer or 'piece'}) on '{theme or label}'."]
            if edit_summary and not _is_raw_code_stat(edit_summary):
                en_parts.append(f"Summary: {edit_summary.strip()}")
            if snippets:
                en_parts.append("Snippets:\n" + "\n".join(snippets[:6]))
            if banter:
                en_parts.append("Recent banter:\n" + "\n".join(banter))
            if stage_note[0]:
                en_parts.append(stage_note[0])
            en_parts.append(
                "Explain the visible or gameplay EFFECT of this change (NO filenames, variable names, or line counts) "
                "in ONE short energetic English sentence (under 15 words)."
            )
            res = self._ask_raw("\n".join(en_parts), mode="narrate_code_change", force=force, max_tokens=56, system_prompt=MC_SYSTEM_EN)
            if res is None:
                return None, fb_en
            raw, meta = res
            en_cand = clean_en_diff_line(raw, max_chars=120)
            en_clean = en_cand if (en_cand and not _is_raw_code_stat(en_cand)) else fb_en
            self.last_en = en_clean
            ja_clean = clean_mc_line(self._translator(en_clean))
            if not ja_clean:
                self.last_meta = {"mode": "narrate_code_change", "ok": False, "err": "empty_or_invalid", **meta}
                return None, en_clean
            if has_unverified_numeric_claim(ja_clean):
                self.last_meta = {"mode": "narrate_code_change", "ok": False, "err": "numeric_claim_blocked", **meta}
                return None, en_clean
            self._last_spoke = time.monotonic()
            self.last_meta = {"mode": "narrate_code_change", "ok": True, **meta}
            return ja_clean, en_clean
        if stage_note[1]:
            parts.append(stage_note[1])
        parts.append(
            "コードのファイル名・変数名・関数名・行数は絶対に出さず、『どういう作用・効果があるか』を次の2行だけ出力して：\n"
            "JA: 画面や勝負がどう変わるか・どんな狙いの作用かを視聴者にわかりやすく自然な関西弁1文(50文字以内)\n"
            "EN: Explain the visible/gameplay EFFECT (not code syntax or filenames) in <=12 English words "
            "(e.g. 'Counter-hits now stagger foes and trigger shockwave sparks')"
        )
        res = self._ask_raw("\n".join(parts), mode="narrate_code_change", force=force, max_tokens=140)
        if res is None:
            return None, fb_en
        raw, meta = res
        cleaned_raw = strip_mc_think(raw)
        ja_raw = ""
        en_raw = ""
        for ln in cleaned_raw.splitlines():
            s = ln.strip()
            if not s:
                continue
            if re.match(r"^JA\s*[：:]", s, re.I) and not ja_raw:
                ja_raw = re.sub(r"^JA\s*[：:]\s*", "", s, flags=re.I).strip()
            elif re.match(r"^EN\s*[：:]", s, re.I) and not en_raw:
                en_raw = re.sub(r"^EN\s*[：:]\s*", "", s, flags=re.I).strip()
            elif not ja_raw:
                ja_raw = s
        ja_clean = clean_mc_line(ja_raw)
        en_cand = clean_en_diff_line(en_raw)
        en_clean = en_cand if (en_cand and not _is_raw_code_stat(en_cand)) else fb_en
        if not ja_clean:
            self.last_meta = {"mode": "narrate_code_change", "ok": False, "err": "empty_or_invalid", **meta}
            return None, en_clean
        if has_unverified_numeric_claim(ja_clean):
            self.last_meta = {"mode": "narrate_code_change", "ok": False, "err": "numeric_claim_blocked", **meta}
            return None, en_clean
        self._last_spoke = time.monotonic()
        self.last_meta = {"mode": "narrate_code_change", "ok": True, **meta}
        return ja_clean, en_clean

    def chime_banter(
        self,
        recent_banter: list[str],
        *,
        title_ja: str = "",
        theme: str = "",
        latest_diff: str = "",
        quark_insight: str = "",
        arena_score: str = "",
    ) -> str | None:
        """二人の漫才の流れ＋今の制作/対戦状況を受けて、司会ぬくみが1文だけ合いの手ツッコミを入れる。"""
        banter = [b.strip()[:90] for b in (recent_banter or []) if b and b.strip()][-2:]
        if not banter:
            return None
        label = (title_ja or theme or "制作中の作品").strip()
        parts = [f"現在進行中の企画: 『{label}』"]
        if arena_score:
            parts.append(f"リアルタイム対戦戦績: {arena_score.strip()[:120]}")
        if latest_diff:
            parts.append(f"最新の画面・AI進化: {latest_diff.strip()[:100]}")
        if quark_insight:
            parts.append(f"PC(Quark長期記憶)の指摘: {quark_insight.strip()[:110]}")
        parts.append("直前のMacとPCの漫才:\n" + "\n".join(banter))
        if self._translator is not None:
            if arena_score:
                parts.append(
                    "Act as a hype ringside fight announcer & comedy MC: add ONE punchy English interjection "
                    "tying their trash-talk to the live fight score (under 16 words, plain English only)."
                )
            else:
                parts.append(
                    "Add ONE short, witty English MC interjection tying their banter to the live visual (under 16 words, plain English only)."
                )
        else:
            parts.append(
                "二人の煽り合いと今の試合展開・画面進化を噛み合わせる、リングアナ兼司会としての熱を秘めた、短く刺す合いの手ツッコミを自然な関西弁1文(50文字以内)で。"
                if arena_score else
                "二人の会話と今の画面制作を噛み合わせる、司会としての余裕のある合いの手・ツッコミを自然な関西弁1文(50文字以内)で。"
            )
        return self._ask("\n".join(parts), mode="chime_banter", max_tokens=110)

    def narrate_idea(
        self,
        idea_text: str,
        *,
        title_ja: str = "",
        force: bool = False,
    ) -> str | None:
        """おもいつき（IDEA）がメモ保存されたとき、具体的に何を思いついてメモったのか司会が読み上げる。"""
        idea = " ".join(str(idea_text or "").split()).strip()[:140]
        if not idea:
            return None
        label = (title_ja or "制作中の作品").strip()
        if self._translator is not None:
            user = (
                f"Idea saved to memory for '{label}': {idea}\n"
                "Announce in ONE vivid, punchy English MC sentence (under 18 words) "
                "specifically WHAT cool idea they just jotted down in their notebook (no raw variable names)."
            )
        else:
            user = (
                f"おもいつきメモ保存（作品『{label}』）: {idea}\n"
                "英単語や変数名は出さず、『〇〇を思いついて、メモったんやて』と具体的な中身が視聴者に伝わるように自然な関西弁1文（55文字以内）で読み上げて！"
            )
        return self._ask(user, mode="narrate_idea", force=force, max_tokens=96)

    def review_piece(
        self,
        *,
        title_ja: str = "",
        theme: str = "",
        code_lines: int = 0,
        turns: int = 0,
        fumbles: int = 0,
        summary_ja: str = "",
        ideas: list[str] | None = None,
    ) -> str | None:
        """作品完成時に、裏の制作パイプラインが完走・保存した動きと具体的な思いつきメモを実況する。"""
        label = title_ja or theme or "今回の作品"
        idea_list = [" ".join(str(x).split()).strip()[:90] for x in (ideas or []) if str(x or "").strip()]
        if idea_list:
            latest_idea = idea_list[-1]
            if self._translator is not None:
                user = (
                    f"Piece '{label}' finished & archived! Latest saved idea for next time: {latest_idea}\n"
                    "Announce completion in ONE punchy English MC sentence (under 18 words) "
                    "and explicitly mention WHAT specific idea they saved to their notebook!"
                )
            else:
                user = (
                    f"作品『{label}』が完成保存された！次回用にメモした思いつき: {latest_idea}\n"
                    "英単語・変数名は出さず、完成報告とあわせて『具体的に何を思いついてメモったか』を自然な関西弁1文（60文字以内）で読み上げて！"
                )
            return self._ask(user, mode="review_piece", force=True, max_tokens=104)
        detail = "立て直しあり" if fumbles > 0 else "一発完走"
        return self.narrate_action(f"作品『{label}』完成保存→次のお題へ", detail, force=True)

    def host_from_state(
        self,
        event_hint: str,
        live_state: str,
        *,
        force: bool = True,
    ) -> str | None:
        """定型文を使わず、「司会をしろ＋洗いざらいの現状データ（機密除外済み）」から生で司会する。"""
        safe_event = sanitize_mc_text(event_hint)[:220]
        safe_state = sanitize_mc_text(live_state)[:1200]
        if not safe_event and not safe_state:
            return None
        sleep_mode = "NIGHT SLEEP MODE" in safe_state
        if self._translator is not None:
            if sleep_mode:
                user = (
                    "Your job: It is late-night bedside sleep hours (22:00-06:00 JST) and viewers are sleeping. "
                    "Murmur ONE very drowsy, yawning, cozy English sentence (under 16 words, NO exclamation marks, zero hype).\n"
                    "NEVER output IP addresses, URLs, file paths, keys, tokens, raw variable names, or raw numbers/counts.\n"
                    f"Moment / cue: {safe_event or 'quiet midnight check-in'}\n"
                    f"Live backstage telemetry:\n{safe_state}\n"
                    "Sleepy host whisper (1 short sentence):"
                )
            else:
                user = (
                    "Your job: HOST this live AI comedy & live-coding broadcast naturally in ONE composed, quietly alluring English sentence (under 20 words).\n"
                "Do NOT recite boilerplate. Pick the most interesting behind-the-scenes detail viewers cannot see on screen.\n"
                "NEVER output IP addresses, URLs, file paths, keys, tokens, raw variable names, or raw numbers/counts.\n"
                f"Moment / cue: {safe_event or 'live check-in'}\n"
                f"Live backstage telemetry:\n{safe_state}\n"
                "Host line (1 short sentence):"
                )
        else:
            if sleep_mode:
                user = (
                    "いまは深夜22:00〜翌06:00の『おやすみ深夜便』で、視聴者は布団で寝とる最中や。\n"
                    "司会のぬくみ自身もめちゃくちゃ眠そうに、あくび混じりの静かな小声の関西弁1文（45文字以内）でまったり囁け。\n"
                    "絶対に盛り上げるな。『！』や大声や煽りは一切禁止。IP・URL・パス・キー・具体的な数値も絶対に出すな。\n"
                    f"いまのタイミング: {safe_event or '深夜の静かな進行'}\n"
                    f"裏側データ:\n{safe_state}\n"
                    "眠そうな司会の小声1文:"
                )
            else:
                user = (
                "お前の仕事は、この24時間AI漫才＆ライブコーディング配信の司会（ぬくみ）や。\n"
                "定型文は絶対使うな。下の「いまの裏側データ（画面に出てない情報含む）」から一番おもろいポイントを1つ拾って、\n"
                "視聴者向けに自然な関西弁1文（55文字以内）で生実況・司会をしろ。\n"
                "IPアドレス・URL・ファイルパス・キー・秘密情報・変数名・具体的な数値（秒数や行数やワット数や回数）は絶対に出すな。\n"
                f"いまのタイミング: {safe_event or 'ライブ進行中'}\n"
                f"裏側データ:\n{safe_state}\n"
                "司会の一言:"
                )
        out = self._ask(user, mode="host_live", force=force, max_tokens=104)
        if not out:
            return None
        if has_sensitive_leak(out):
            return None
        return sanitize_mc_text(out) or None

    def timeout_quip(self, waiting_who: str | None, task_key: str, *, title_ja: str = "", showcase_ja: str = "") -> str | None:
        """応答待ちのつなぎに、裏のシステムが待ち対策で動いたことを実況する（PC 待ちの時は呼ばない）。"""
        if waiting_who == "robo":
            return None
        who_ja = "Mac" if waiting_who == "maru3" else "両機"
        detail = f"過去作『{showcase_ja}』へ画面切替" if showcase_ja else "自動待機中"
        return self.narrate_action(f"{who_ja}長考検知", detail, force=True)
