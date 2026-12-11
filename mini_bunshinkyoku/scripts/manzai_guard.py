#!/usr/bin/env python3
"""漫才の行の見張り（ネタのループ、オウム返し、言語漏れ）。標準ライブラリだけ。

4-gram の重なりは deryou_kritik.py の grams4 と同じ考え方（文字4-gram の集合）。
"""
from __future__ import annotations

import re

# 日本語で使わない簡体字の代表（deryou_kritik の検出と同じ方針の小さな表）。
# 1文字の簡体字漏れ（满・顶など）は下の JIS X 0208 判定で拾う。
# 会（U+4F1A）・写（U+5199）・没（U+6CA1）は JIS X 0208 の日本語常用字なので入れない
# （博覧会・会社・会う、写真・写す、没頭・没収・日没が誤って中国語になる）。
_SIMPLIFIED = set("们这说为时对过还么让给见门问东车长马鸟鱼龙书买卖钱银错话语谁读听览观视觉亲")
# 日本語にまず出てこない中国語の言い回し（JIS漢字だけで書かれてすり抜ける熟語も含む）。
_ZH_BIGRAMS = (
    "早就", "已经", "什么", "怎么", "没有", "我们", "他们", "这个", "那个", "但是", "还是", "可以",
    "就是说", "的话", "了吧",
    "好歹", "芥末", "不是", "只是", "就是", "而且", "因为", "所以", "虽然", "可是",
    "其实", "竟然", "居然", "难道", "简直", "而已", "知道", "觉得", "好像", "然后",
    "算了", "得了", "有的是", "罢了", "激光", "暖桌",
)
# CJK 統合漢字（+ Ext. A / 互換漢字）。かな・約物・絵文字は範囲外で、今まで通り触らない。
# 追加面（Ext. B 以降）も漢字として見る。
def _is_cjk_ideograph(ch: str) -> bool:
    cp = ord(ch)
    return (
        0x3400 <= cp <= 0x4DBF
        or 0x4E00 <= cp <= 0x9FFF
        or 0xF900 <= cp <= 0xFAFF
        or 0x20000 <= cp <= 0x2A6DF
        or 0x2A700 <= cp <= 0x2B73F
        or 0x2B740 <= cp <= 0x2B81F
        or 0x2B820 <= cp <= 0x2CEAF
        or 0x30000 <= cp <= 0x3134F
    )


# JIS X 0208（iso2022_jp）に載っていても、日本語の台詞ではまず使わず中国語用法の字。
# 実測: 找・个 は iso2022_jp でエンコードできる。满・顶・们・这・么・吗・呢 はできない
# （呢 は euc_jp=JIS X 0212 では通るので、判定は iso2022_jp を使う）。
# 的 は日本語でも使うので入れない。后・没・着・写・听 も日本語に出るので入れない。
_CN_USAGE_KANJI = set("找个")


def has_non_jis_kanji(s: str) -> bool:
    """日本語で使わない漢字（JIS X 0208 外の CJK、または中国語用法の明示リスト）が混ざっているか。

    deryou_kritik.py と同じく、JIS X 0208 可否は ch.encode("iso2022_jp") で見る。
    """
    for ch in s:
        if ch in _CN_USAGE_KANJI:
            return True
        if not _is_cjk_ideograph(ch):
            continue
        try:
            ch.encode("iso2022_jp")
        except UnicodeEncodeError:
            return True
    return False

# 英字の単語。許すのは配信で普通に読む略語・固有名だけ。
_LATIN_WORD = re.compile(r"[A-Za-zＡ-Ｚａ-ｚ][A-Za-zＡ-Ｚａ-ｚ'’\-]*[0-9０-９]*")
LATIN_ALLOW = {"LLM", "CM", "PC", "WIKI", "QWEN", "QUARK", "NANBEIGE", "SPLASH", "GLSL", "AI", "OK", "TV", "CPU", "GPU", "M1", "M6", "VS", "MAC"}
# 許可した英字の読み（TTS 用。M1 はローマ字読みしてしまうので、かなで渡す）。数字は M1 が読む。
LATIN_READING = {
    "LLM": "えるえるえむ", "CM": "しーえむ", "PC": "ぴーしー", "WIKI": "うぃき", "QWEN": "くえん",
    "QUARK": "くおーく", "NANBEIGE": "なんべいじ", "SPLASH": "すぷらっしゅ", "GLSL": "じーえるえすえる",
    "AI": "えーあい", "OK": "おーけー", "TV": "てれび", "CPU": "しーぴーゆー", "GPU": "じーぴーゆー",
    "M1": "えむわん", "M6": "えむしっくす", "VS": "ぶいえす", "MAC": "まっく",
    "ERROR": "えらー", "ERRORS": "えらー",
}


def allow_latin_in(name: str) -> None:
    """芸名・略称に入っている英字を許可リストに足す（改名しても英字ガードに引っかからない）。"""
    import unicodedata

    for m in _LATIN_WORD.finditer(name or ""):
        LATIN_ALLOW.add(unicodedata.normalize("NFKC", m.group(0)).upper())


def tts_reading(text: str, name_kana: dict[str, str]) -> str:
    """読み上げ用: 芸名をかなに、許可リストの英字をかなにする（数字はそのまま、M1 が読む）。

    置き換えた語（芸名・許可英字）の直後の「は」「へ」は助詞なので「わ」「え」で渡す
    （「ボケはMac」→「ボケはまっく」、「LLMは」→「えるえるえむわ」）。それ以外の「は」の判定は
    Rust 側（kanji_kana::to_spoken_hiragana_tts）が元の文字種を見て行う。表示字幕は変えない。
    """
    import unicodedata

    mark = "\x00"  # 置き換えた語の終わり（助詞判定用、最後に必ず消す）
    out = text.replace(mark, "")
    for name, kana in sorted(name_kana.items(), key=lambda kv: -len(kv[0])):
        if name and kana:
            out = out.replace(name, kana + mark)

    def rep(m):
        w = unicodedata.normalize("NFKC", m.group(0)).upper()
        r = LATIN_READING.get(w)
        return m.group(0) if r is None else r + mark

    out = re.sub(r"[A-Za-zＡ-Ｚａ-ｚ0-9０-９]+", lambda m: rep(m) if re.search(r"[A-Za-zＡ-Ｚａ-ｚ]", m.group(0)) else m.group(0), out)
    out = out.replace(mark + "は", "わ").replace(mark + "へ", "え")
    return out.replace(mark, "")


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


# 放送で言わせない名前（P の決まり）。言語混じりを流すときも、これだけは作り直す。
BANNED_NAMES = ("关亡婆", "関亡婆")


def has_banned_name(s: str) -> bool:
    return any(n in (s or "") for n in BANNED_NAMES)


def _is_zh_char(ch: str) -> bool:
    """has_leak / has_non_jis_kanji と同じ基準で、中国語（とハングル）とみなす1文字。"""
    if _HANGUL.match(ch) or ch in _SIMPLIFIED or ch in _CN_USAGE_KANJI:
        return True
    if _is_cjk_ideograph(ch):
        try:
            ch.encode("iso2022_jp")
        except UnicodeEncodeError:
            return True
    return False


def zh_flags(s: str) -> list[bool]:
    """文字ごとに「中国語（とハングル）とみなす字か」。字幕で赤く出す位置。

    判定は has_leak + has_non_jis_kanji と同じ（簡体字の表、中国語の言い回し、JIS X 0208 外の漢字、ハングル）。
    """
    flags = [_is_zh_char(ch) for ch in s]
    for b in _ZH_BIGRAMS:
        start = 0
        while True:
            j = s.find(b, start)
            if j < 0:
                break
            for k in range(j, j + len(b)):
                flags[k] = True
            start = j + 1
    # 中国語の全角コンマ「，」(U+FF0C) が漢字の直後に付いている場合も中国語混入とみなす（日本語は「、」）
    for i, ch in enumerate(s):
        if ch == "\uff0c" and i > 0 and _is_cjk_ideograph(s[i - 1]):
            flags[i] = True
    return flags


def zh_span(s: str) -> tuple[int, int] | None:
    """中国語が混ざっている位置（最初の文字の位置, 最後の文字の次の位置）。無ければ None（銅鑼の位置の元）。"""
    idx = [i for i, f in enumerate(zh_flags(s)) if f]
    if not idx:
        return None
    return idx[0], idx[-1] + 1


def has_zh(s: str) -> bool:
    return zh_span(s) is not None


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


_EN_QUOTES = str.maketrans({"\u2018": "'", "\u2019": "'", "\u201c": '"', "\u201d": '"', "\u2026": "...",
                            "\u2013": "-", "\u2014": "-"})
_EN_LABEL = re.compile(r"^(?:english|translation|subtitle|en)\s*[:：-]\s*", re.I)
_QUARK_TAGS = re.compile(r"\[/?(?:ASSISTANT|MONOLOGUE|USER|SYSTEM|TOOL_CALL|TOOL_RESULT)\]", re.I)
_EMOJI_STRIP = re.compile(r"[\U00010000-\U0010FFFF\u2600-\u27BF\uFE00-\uFE0F\u200B-\u200D]")


def clean_en(raw: str, max_chars: int = 100) -> str:
    """英訳字幕（フラッシュ字幕用）の返事から1行だけ取り出す。使えなければ空文字。
    ASCII の英文だけ通す（かな・漢字・全角が残ったら捨てる）。禁止語は見ない（M1 の fuse が見る）。"""
    s = _THINK.sub("", raw or "").replace("<think>", "").replace("</think>", "")
    s = _QUARK_TAGS.sub("", s)
    s = _EMOJI_STRIP.sub("", s)
    lines = [ln.strip() for ln in s.splitlines() if ln.strip()]
    if not lines:
        return ""
    s = _EN_LABEL.sub("", lines[0].translate(_EN_QUOTES)).replace("**", "")
    s = _speaker_prefix().sub("", s)
    s = s.replace("|", " ").strip(" \"'`*[]()")
    s = re.sub(r"\s+", " ", s).strip()
    if len(s) > max_chars:
        cut = max(s.rfind(p, 0, max_chars) for p in ".!?")
        if cut >= 12:
            s = s[: cut + 1].strip()
    if not s or len(s) > max_chars or not re.search(r"[A-Za-z]", s):
        return ""
    if any(ord(c) > 126 or ord(c) < 32 for c in s):
        return ""
    return s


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
                  sim_max: float = 0.35, echo_max: float = 0.5, who: str | None = None,
                  allow_mix: bool = False) -> str | None:
    """この行を流さない理由。None なら流してよい。

    allow_mix=True: 中国語・ハングル混じり（lang_leak / non_jis_kanji）と英字混じり（latin）は落とさない
    （P: 言語混乱もモデル評価のうち）。关亡婆 は allow_mix でも落とす。
    """
    if not line or len(norm(line)) < 2:
        return "empty"
    if has_banned_name(line):
        return "banned_name"
    if not _KANA.search(line):
        return "no_kana"
    if has_unfilled_placeholder(line):
        return "placeholder"
    if has_datetime_or_measured_claim(line):
        return "datetime_claim"
    if not allow_mix and has_leak(line):
        return "lang_leak"
    if not allow_mix and has_non_jis_kanji(line):
        return "non_jis_kanji"
    if who and has_persona_pronoun_drift(who, line):
        return "pronoun"
    if not allow_mix and latin_words(line):
        return "latin"
    if prev_other and jaccard4(line, prev_other) >= echo_max:
        return "echo"
    for r in recent[-12:]:
        if jaccard4(line, r) >= sim_max:
            return "repeat"
    return None


# src/fuse.rs の BEEP_WORDS（落とし前 / シノギ / カチコミ(殴り込み) / スジを通す）の表示側の写し。
# 片仮名は平仮名にそろえて数える。しのぎ は「ワシのぎょく…」のように語の境目でも並ぶので、
# fuse.rs と同じく「わ」の直後と、ゃゅょ の直前は数えない。
_BEEP_RE = re.compile(
    r"おとしまえ|落とし前|おとし前|(?<!わ)しのぎ(?![ゃゅょ])|かちこみ|殴り込み|(?:すじ|筋)を(?:通|とお)"
)


def _kata_to_hira(s: str) -> str:
    return "".join(chr(ord(c) - 0x60) if "ァ" <= c <= "ヶ" else c for c in s)


def beep_count(text: str) -> int:
    """一行に入っているピー音の言葉の数（fuse.rs の count_beep_occurrences の表示側。2つ以上は流さない）。"""
    return len(_BEEP_RE.findall(_kata_to_hira(norm(text))))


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
