#!/usr/bin/env python3
"""漫才の行の見張り（ネタのループ、オウム返し、言語漏れ）。標準ライブラリだけ。

4-gram の重なりは deryou_kritik.py の grams4 と同じ考え方（文字4-gram の集合）。
"""
from __future__ import annotations

import re

# 日本語で使わない簡体字の代表（deryou_kritik の検出と同じ方針の小さな表）。
_SIMPLIFIED = set("们这说为时对会过还没么让给们见门问东车长马鸟鱼龙书买卖钱银错话语谁读写听览观视觉亲")
# 日本語にまず出てこない中国語の言い回し（例: 試走で出た「早就い」）。
_ZH_BIGRAMS = ("早就", "已经", "什么", "怎么", "没有", "我们", "他们", "这个", "那个", "但是", "还是", "可以", "就是说", "的话", "了吧")
# 英字の単語。許すのは配信で普通に読む略語・固有名だけ。
_LATIN_WORD = re.compile(r"[A-Za-zＡ-Ｚａ-ｚ][A-Za-zＡ-Ｚａ-ｚ'’\-]*[0-9０-９]*")
LATIN_ALLOW = {"LLM", "CM", "PC", "WIKI", "QWEN", "AI", "OK", "TV", "CPU", "GPU", "M1", "M6", "VS", "MAC"}
# 許可した英字の読み（TTS 用。M1 はローマ字読みしてしまうので、かなで渡す）。数字は M1 が読む。
LATIN_READING = {
    "LLM": "えるえるえむ", "CM": "しーえむ", "PC": "ぴーしー", "WIKI": "うぃき", "QWEN": "くえん", "AI": "えーあい",
    "OK": "おーけー", "TV": "てれび", "CPU": "しーぴーゆー", "GPU": "じーぴーゆー", "M1": "えむわん", "M6": "えむしっくす",
    "VS": "ぶいえす", "MAC": "まっく",
}


def allow_latin_in(name: str) -> None:
    """芸名・略称に入っている英字を許可リストに足す（改名しても英字ガードに引っかからない）。"""
    import unicodedata

    for m in _LATIN_WORD.finditer(name or ""):
        LATIN_ALLOW.add(unicodedata.normalize("NFKC", m.group(0)).upper())


def tts_reading(text: str, name_kana: dict[str, str]) -> str:
    """読み上げ用: 芸名をかなに、許可リストの英字をかなにする（数字はそのまま、M1 が読む）。"""
    import unicodedata

    out = text
    for name, kana in sorted(name_kana.items(), key=lambda kv: -len(kv[0])):
        if name and kana:
            out = out.replace(name, kana)

    def rep(m):
        w = unicodedata.normalize("NFKC", m.group(0)).upper()
        return LATIN_READING.get(w, m.group(0))

    return re.sub(r"[A-Za-zＡ-Ｚａ-ｚ0-9０-９]+", lambda m: rep(m) if re.search(r"[A-Za-zＡ-Ｚａ-ｚ]", m.group(0)) else m.group(0), out)


_HANGUL = re.compile(r"[\uac00-\ud7af\u1100-\u11ff]")
_KANA = re.compile(r"[\u3040-\u30ff]")
_THINK = re.compile(r"<think>.*?</think>", re.S)
SPEAKER_NAMES = ["PC", "Mac", "ロボアンカ", "ロボ", "丸三つぬくみ", "丸三つ", "着替えぬくみ", "ぬくみ", "司会", "まっく"]


def add_speaker_names(*names: str) -> None:
    """LLMが行頭に付けがちな話者名（芸名・略称）を外す対象に足す。"""
    for n in names:
        if n and n not in SPEAKER_NAMES:
            SPEAKER_NAMES.append(n)


def _speaker_prefix() -> re.Pattern:
    alts = "|".join(re.escape(n) for n in sorted(SPEAKER_NAMES, key=len, reverse=True))
    return re.compile(r"^\s*[【\[]?\s*(" + alts + r")\s*[】\]]?\s*[：:]\s*")


def norm(s: str) -> str:
    s = re.sub(r"[\s、。！？!?「」『』（）()…ー〜~・,.\"']", "", s)
    return s


def grams4(s: str) -> set[str]:
    s = norm(s)
    return {s[i : i + 4] for i in range(len(s) - 3)} if len(s) >= 4 else set()


def jaccard4(a: str, b: str) -> float:
    ga, gb = grams4(a), grams4(b)
    if not ga or not gb:
        return 0.0
    return len(ga & gb) / len(ga | gb)


def has_leak(s: str) -> bool:
    """中国語・韓国語の混入。"""
    return bool(_HANGUL.search(s)) or any(c in _SIMPLIFIED for c in s) or any(b in s for b in _ZH_BIGRAMS)


def latin_words(s: str) -> list[str]:
    """許可リスト外の英字の単語（already, also, released, chart in …）。"""
    import unicodedata

    out = []
    for m in _LATIN_WORD.finditer(s):
        w = unicodedata.normalize("NFKC", m.group(0))
        if w.upper().strip("'’-") not in LATIN_ALLOW:
            out.append(m.group(0))
    return out


def strip_latin(s: str) -> str:
    """許可リスト外の英字の単語を消して、空白と読点を整える。"""
    def rep(m):
        import unicodedata

        w = unicodedata.normalize("NFKC", m.group(0))
        return m.group(0) if w.upper().strip("'’-") in LATIN_ALLOW else ""

    t = _LATIN_WORD.sub(rep, s)
    t = re.sub(r"[ \u3000]+", " ", t)
    t = re.sub(r" ?([、。！？…]) ?", r"\1", t)
    t = re.sub(r"(?<=[\u3040-\u30ff\u4e00-\u9fff]) (?=[\u3040-\u30ff\u4e00-\u9fffA-Za-z0-9])", "", t)
    t = re.sub(r"(?<=[A-Za-z0-9]) (?=[\u3040-\u30ff\u4e00-\u9fff])", "", t)
    t = re.sub(r"、{2,}", "、", t)
    return t.strip(" 、")


def clean_line(raw: str, max_chars: int = 60) -> str:
    """LLMの返事から1行だけ取り出す。思考タグ、話者名、引用符、マークダウンを外す。"""
    s = _THINK.sub("", raw or "")
    s = s.replace("<think>", "").replace("</think>", "")
    lines = [ln.strip() for ln in s.splitlines() if ln.strip()]
    if not lines:
        return ""
    s = lines[0]
    for _ in range(2):
        s = _speaker_prefix().sub("", s)
    s = s.replace("**", "").replace("｜", "").replace("|", "").strip()
    s = s.strip("「」『』\"' ")
    if len(s) > max_chars:
        cut = max(s.rfind(p, 0, max_chars) for p in "。！？!?")
        s = s[: cut + 1] if cut >= 8 else s[:max_chars]
    return s.strip()


# 一人称の決まり（リポジトリの既存ペルソナと同じ: src/workshop.rs persona_drift、
# deryou_interview.py「ロボアンカの一人称は「ボク」」、ぬくみは「ワシ」）。
# 試走では二人とも「うち」と言い出して取り違えたので、「うち」も両方に禁止。
# 試走で二人とも使った「うち」。「うちは/うちが…」と、文頭・句読点の後の「うち」（「うちツッコミ…」）。
# 「そのうち」「うちわ」「うちあげ」「うちに（〜するうちに）」は残す。
_UCHI = re.compile(r"(?<![そのこ内])うち(?:は|が|の|も|ら|、|や|に言)|(?:^|[、。！？!?\s「『…])うち(?![にわあ])")
_PRONOUN_BANNED = {
    "robo": (re.compile(r"ワシ|わしは|わしが|オラは|おらは"), _UCHI),
    "maru3": (re.compile(r"ボクは|ボクが|ボクの|ぼくは|オラは|おらは"), _UCHI),
}


def has_persona_pronoun_drift(who: str, line: str) -> bool:
    """who ("robo" | "maru3") が相方や別人の一人称を使ったか。"""
    return any(r.search(line) for r in _PRONOUN_BANNED.get(who, ()))


def has_unfilled_placeholder(s: str) -> bool:
    """M1 の factcheck.rs has_unfilled_placeholder と同じ判定（{ } ｛ ｝、〇〇/◯◯、短い <..> ＜..＞）。
    これに当たる行は M1 が unfilled_placeholder で落とす。"""
    if any(c in s for c in "{}｛｝"):
        return True
    if "〇〇" in s or "◯◯" in s:
        return True
    for o, c in (("<", ">"), ("＜", "＞")):
        i = s.find(o)
        if i >= 0:
            j = s.find(c, i + 1)
            if j >= 0:
                inner = s[i + 1:j].strip()
                if inner and len(inner) <= 12:
                    return True
    return False


_YEAR = re.compile(r"[0-9０-９]{4}\s*年")


def has_datetime_or_measured_claim(s: str) -> bool:
    """M1 が llm_wrote_datetime_or_fake_measured で落とす典型（「実測値」を名乗る、2026年 のような西暦）。"""
    return "実測値" in s or "時点の実測" in s or bool(_YEAR.search(s))


def reject_reason(line: str, recent: list[str], prev_other: str | None,
                  sim_max: float = 0.35, echo_max: float = 0.5, who: str | None = None) -> str | None:
    """この行を流さない理由。None なら流してよい。"""
    if not line or len(norm(line)) < 2:
        return "empty"
    if not _KANA.search(line):
        return "no_kana"
    if has_unfilled_placeholder(line):
        return "placeholder"
    if has_datetime_or_measured_claim(line):
        return "datetime_claim"
    if has_leak(line):
        return "lang_leak"
    if who and has_persona_pronoun_drift(who, line):
        return "pronoun"
    if latin_words(line):
        return "latin"
    if prev_other and jaccard4(line, prev_other) >= echo_max:
        return "echo"
    for r in recent[-12:]:
        if jaccard4(line, r) >= sim_max:
            return "repeat"
    return None


def rut_score(lines: list[str], window: int = 16) -> float:
    """直近の行の distinct-4gram 比（1.0 = 全部新しい、低いほどループ気味）。"""
    tail = lines[-window:]
    allg: list[str] = []
    for ln in tail:
        allg.extend(grams4(ln))
    if len(allg) < 20:
        return 1.0
    return len(set(allg)) / len(allg)


def in_rut(lines: list[str], threshold: float = 0.55, window: int = 16) -> bool:
    return len(lines) >= 8 and rut_score(lines, window) < threshold
