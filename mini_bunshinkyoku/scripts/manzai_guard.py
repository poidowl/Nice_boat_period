#!/usr/bin/env python3
"""漫才の行の見張り（ネタのループ、オウム返し、言語漏れ）。標準ライブラリだけ。

4-gram の重なりは deryou_kritik.py の grams4 と同じ考え方（文字4-gram の集合）。
"""
from __future__ import annotations

import json
import os
import re
import time
from pathlib import Path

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
    "M1": "えむわん", "M2": "えむつー", "M3": "えむすりー", "M4": "えむふぉー", "M5": "えむふぁいぶ",
    "M6": "えむしっくす", "VS": "ぶいえす", "MAC": "まっく",
    "ERROR": "えらー", "ERRORS": "えらー",
    # Summit MC / live-coding tech vocabulary so raw Latin never drops `summit_kana`
    "PYTHON": "ぱいそん", "RUST": "らすと", "JS": "じぇーえす", "JAVASCRIPT": "じゃばすくりぷと",
    "VISUAL": "びじゅある", "VISUALS": "びじゅある", "LOGIC": "ろじっく", "SHADER": "しぇーだー",
    "SHADERS": "しぇーだー", "LAYER": "れいやー", "LAYERS": "れいやー", "STAGE": "すてーじ",
    "STATE": "すてーと", "CANVAS": "きゃんばす", "CANVAS2D": "きゃんばすつーでぃー",
    "ENGINE": "えんじん", "ARENA": "ありーな", "SPEC": "すぺっく", "CODE": "こーど",
    "UPDATE": "あっぷでーと", "RENDER": "れんだー", "PIXEL": "ぴくせる", "PIXELS": "ぴくせる",
    "FRAME": "ふれーむ", "FRAMES": "ふれーむ", "FPS": "えふぴーえす", "RGB": "あーるじーびー",
    "RGBA": "あーるじーびーえー", "WEBGL": "うぇぶじーえる", "WEBGL2": "うぇぶじーえるつー",
    "THREE": "すりー", "CHROME": "くろーむ", "YOUTUBE": "ゆーちゅーぶ", "LIVE": "らいぶ",
    "DIFF": "でぃふ", "DIFFS": "でぃふ", "IDEA": "あいでぃあ", "IDEAS": "あいでぃあ",
    "REAL": "りある", "AUTO": "おーと", "SPLIT": "すぷりっと", "LOOP": "るーぷ",
    "FUNCTION": "ふぁんくしょん", "BUG": "ばぐ", "GLITCH": "ぐりっち", "MEMORY": "めもり",
    "STACK": "すたっく", "CACHE": "きゃっしゅ", "PROMISE": "ぷろみす", "RECURSION": "りかーしょん",
    "QWEN4": "くえんふぉー", "QWEN3": "くえんすりー", "GEMMA": "じぇま", "GEMMA4": "じぇまふぉー",
    "3D": "すりーでぃー", "2D": "つーでぃー", "4K": "よんけー", "8K": "はちけー",
    "35B": "さんじゅうごびー", "30B": "さんじゅうびー", "27B": "にじゅうななびー",
    "26B": "にじゅうろくびー", "150M": "ひゃくごじゅうえむ", "A3B": "えーすりーびー",
    "OBS": "おーびーえす", "RAM": "らむ", "ROM": "ろむ", "USB": "ゆーえすびー",
    "SNS": "えすえぬえす", "BGM": "びーじーえむ", "NG": "えぬじー", "SE": "えすいー",
    "MV": "えむぶい", "API": "えーぴーあい", "HUD": "はっど", "KO": "けーおー",
    "HP": "えいちぴー", "UI": "ゆーあい", "UX": "ゆーえっくす", "OS": "おーえす",
    "HTTP": "えいちてぃーてぃーぴー", "JSON": "じぇいそん", "HTML": "えいちてぃーえむえる",
    "CSS": "しーえすえす", "RTX": "あーるてぃーえっくす", "RTX4060": "あーるてぃーえっくすよんまるろくまる",
    "RTX4090": "あーるてぃーえっくすよんまるきゅうまる", "GEFO": "じーふぉ", "GEFO4060": "じーふぉよんまるろくまる",
    "TOK": "とーくん", "TPS": "てぃーぴーえす", "TTFT": "てぃーてぃーえふてぃー",
}

_LETTER_KANA = {
    "A": "えー", "B": "びー", "C": "しー", "D": "でぃー", "E": "いー", "F": "えふ", "G": "じー",
    "H": "えいち", "I": "あい", "J": "じぇー", "K": "けー", "L": "える", "M": "えむ", "N": "えぬ",
    "O": "おー", "P": "ぴー", "Q": "きゅー", "R": "あーる", "S": "えす", "T": "てぃー", "U": "ゆー",
    "V": "ぶい", "W": "だぶりゅー", "X": "えっくす", "Y": "わい", "Z": "ぜっと",
}

_CIRCLED_NUM_KANA = {
    chr(0x2460 + i): k
    for i, k in enumerate((
        "いち", "に", "さん", "よん", "ご", "ろく", "なな", "はち", "きゅう", "じゅう",
        "じゅういち", "じゅうに", "じゅうさん", "じゅうよん", "じゅうご",
        "じゅうろく", "じゅうなな", "じゅうはち", "じゅうきゅう", "にじゅう",
    ))
}

_NUM_UNIT_RE = re.compile(
    r"([0-9０-９]+(?:[.,．][0-9０-９]+)?)\s*"
    r"(tok/s|kHz|MHz|GHz|Hz|kW|mW|W|Ｗ|ms|fps|FPS|TB|GB|MB|KB|px|L|s|w)"
    r"(?![A-Za-zＡ-Ｚａ-ｚ])"
)
_UNIT_KANA = {
    "tok/s": "とーくんぱーびょう",
    "khz": "きろへるつ", "mhz": "めがへるつ", "ghz": "ぎがへるつ", "hz": "へるつ",
    "kw": "きろわっと", "mw": "みりわっと", "w_upper": "わっと", "w_lower": "わら",
    "ms": "みりびょう", "fps": "ふれーむ", "tb": "てらばいと", "gb": "ぎがばいと",
    "mb": "めがばいと", "kb": "きろばいと", "px": "ぴくせる", "l": "ぎょう", "s": "びょう",
}
_WIFI_RE = re.compile(r"(?i)(?<![A-Za-z])wi[-\u2010-\u2015]?fi(?![A-Za-z])")
_SMALL_VOWEL_MAP = {
    "ぁ": "あ", "ァ": "あ",
    "ぃ": "い", "ィ": "い",
    "ぅ": "う", "ゥ": "う",
    "ぇ": "え", "ェ": "え",
    "ぉ": "お", "ォ": "お",
}
_PURE_VOWEL_MAP = {
    "あ": "あ", "ア": "あ",
    "い": "い", "イ": "い",
    "う": "う", "ウ": "う",
    "え": "え", "エ": "え",
    "お": "お", "オ": "お",
}
_PAUSE_CHARS = set("、,。.!！?？・…，　 \n\t\r")
_FOLLOW_NO_COMMA = set("はがをにへでとやもかの、,。.!！?？・…，　 \n\t\r")


def _spell_ascii_letters(letters: str) -> str:
    return "".join(_LETTER_KANA.get(ch, "") for ch in letters.upper())


def _is_summit_safe_char(ch: str) -> bool:
    if ch in _PAUSE_CHARS or ch in ("ー", "%", "％", "℃", "々", "〆", "\\x00"):
        return True
    if "0" <= ch <= "9" or "０" <= ch <= "９":
        return True
    cp = ord(ch)
    if 0x3041 <= cp <= 0x3094 or cp == 0x3094:  # ぁ..ゔ
        return True
    if 0x30A1 <= cp <= 0x30F4:  # ァ..ヴ (ヵ/ヶ handled explicitly above)
        return True
    return _is_cjk_ideograph(ch)


def allow_latin_in(name: str) -> None:
    """芸名・略称に入っている英字を許可リストに足す（改名しても英字ガードに引っかからない）。"""
    import unicodedata

    for m in _LATIN_WORD.finditer(name or ""):
        LATIN_ALLOW.add(unicodedata.normalize("NFKC", m.group(0)).upper())


def tts_reading(text: str, name_kana: dict[str, str]) -> str:
    """読み上げ用: 芸名をかなに、英字・約物・記号を Summit MC / kuda が確実に読める形へ正規化する。

    置き換えた語（芸名・英字・閉じ括弧）の直後の「は」「へ」は助詞なので「わ」「え」で渡す
    （「ボケはMac」→「ボケはまっく」、「LLMは」→「えるえるえむわ」、「「回転寿司」は」→「回転寿司わ」）。
    それ以外の「は」の判定は Rust 側（kanji_kana::to_spoken_hiragana_tts）が元の文字種を見て行う。
    表示字幕は変えない。
    """
    import unicodedata

    if not text:
        return ""
    mark = "\x00"  # 置き換えた語の終わり（助詞判定用、最後に必ず消す）
    out = text.replace(mark, "")

    # 1. 丸数字 ①..⑳ → ひらがな（factcheck 側へ余計な数字を増やさず Summit でも落ちない）
    for c_num, k_num in _CIRCLED_NUM_KANA.items():
        if c_num in out:
            out = out.replace(c_num, k_num + mark)

    # 2. 小書き ヵ/ヶ/ゕ/ゖ: 助数詞（ヶ月/ヶ所/ヶ国/ヶ条）は正確な読みへ、地名等の単独 ヶ は「が」へ
    for k_src, k_dst in (
        ("ヶ月", "かげつ"), ("ヵ月", "かげつ"), ("ゕ月", "かげつ"), ("ゖ月", "かげつ"),
        ("ヶ所", "かしょ"), ("ヵ所", "かしょ"), ("ヶ国", "かこく"), ("ヵ国", "かこく"),
        ("ヶ条", "かじょう"), ("ヵ条", "かじょう"),
    ):
        if k_src in out:
            out = out.replace(k_src, k_dst)
    out = out.replace("ヵ", "か").replace("ヶ", "が").replace("ゕ", "か").replace("ゖ", "か")

    # 3. ハイフン付き定番語（Wi-Fi 等）と 芸名置換
    out = _WIFI_RE.sub("わいふぁい" + mark, out)
    for name, kana in sorted(name_kana.items(), key=lambda kv: -len(kv[0])):
        if name and kana:
            out = out.replace(name, kana + mark)

    # 4. 数値直後の単位（0.01W, 6.2ms, 60fps, 32GB, 180L 等）は数値部分を残して単位だけかな化
    def _rep_unit(m: re.Match[str]) -> str:
        num_part, u_raw = m.group(1), m.group(2)
        if u_raw in ("W", "Ｗ"):
            uk = _UNIT_KANA["w_upper"]
        elif u_raw == "w":
            uk = _UNIT_KANA["w_lower"]
        else:
            uk = _UNIT_KANA.get(u_raw.lower(), "")
        return f"{num_part}{uk}{mark}" if uk else m.group(0)

    out = _NUM_UNIT_RE.sub(_rep_unit, out)

    # 5. 数字範囲のハイフン/波ダッシュ（2〜12, 16-24）→ から
    out = re.sub(r"(?<=[0-9０-９])\s*[〜～~\-－–—]\s*(?=[0-9０-９])", "から", out)

    # 6. 残りの英数字混在トークン: 辞書一致 → 英字+数字分割 → アルファベット単文字読みフォールバック
    def _rep_alnum(m: re.Match[str]) -> str:
        tok = m.group(0)
        if not re.search(r"[A-Za-zＡ-Ｚａ-ｚ]", tok):
            return tok
        w = unicodedata.normalize("NFKC", tok).upper()
        r = LATIN_READING.get(w)
        if r is not None:
            return r + mark
        # Split into pure-letter vs pure-digit runs so e.g. `R2` -> `あーる2`, `Ep12` -> `いーぴー12`
        parts: list[str] = []
        for sub in re.findall(r"[A-Za-z]+|[0-9]+", unicodedata.normalize("NFKC", tok)):
            if sub.isdigit():
                parts.append(sub)
            else:
                up = sub.upper()
                parts.append(LATIN_READING.get(up) or _spell_ascii_letters(up))
        return "".join(parts) + mark

    out = re.sub(r"[A-Za-zＡ-Ｚａ-ｚ0-9０-９_]+", lambda m: _rep_alnum(m) if re.search(r"[A-Za-zＡ-Ｚａ-ｚ_]", m.group(0)) else m.group(0), out.replace("_", " "))

    # 6b. ロシア語キリル文字トークンのひらがな音写（顔文字 `(ﾟДﾟ)` の単独 Д は除外）
    if _CYRILLIC.search(out):
        rf = ru_flags(out)

        def _rep_cyr(m: re.Match[str]) -> str:
            st_i, ed_i = m.start(), m.end()
            if not any(rf[st_i:ed_i]):
                return m.group(0)
            k = cyrillic_word_to_kana(m.group(0))
            return (k + mark) if k else m.group(0)

        out = _CYRILLIC_RUN.sub(_rep_cyr, out)

    # 7. 引用符・括弧・記号の正規化（閉じ引用符直後の助詞「は」「へ」は mark で「わ」「え」を維持）
    out = re.sub(r"[「『“‘\"'‹«〈《【〔［\[]+", "", out)
    out = re.sub(r"[」』”’\"'›»〉》】〕］\]]+", mark, out)
    # 丸括弧は補足説明なので読点区切りにしつつ、閉じ括弧直後の助詞「は」「へ」も mark で保護
    out = re.sub(r"[（(]+", "、", out)

    def _rep_close_paren(m: re.Match[str]) -> str:
        end_idx = m.end()
        nxt = out[end_idx] if end_idx < len(out) else ""
        return mark if (not nxt or nxt in _FOLLOW_NO_COMMA) else (mark + "、")

    out = re.sub(r"[）)]+", _rep_close_paren, out)

    # 意味を持つ記号のかな化 & 区切り記号の読点化
    for sym, sym_kana in (
        ("+", "ぷらす"), ("＋", "ぷらす"),
        ("&", "あんど"), ("＆", "あんど"),
        ("@", "あっと"), ("＠", "あっと"),
        ("#", "しゃーぷ"), ("＃", "しゃーぷ"),
        ("×", "かける"),
        ("=", "いこーる"), ("＝", "いこーる"),
    ):
        if sym in out:
            out = out.replace(sym, sym_kana + mark)

    out = re.sub(r"[：:；;／/—―–−\-→⇒←↔｜|]+", "、", out)

    # 8. 波ダッシュ（〜 / ～ / ~）: 直前が母音を持つかな/漢字なら長音「ー」、それ以外は読点
    buf: list[str] = []
    for ch in out:
        if ch in ("〜", "～", "~"):
            prev_real = next((p for p in reversed(buf) if p != mark), "")
            if (
                prev_real
                and prev_real not in _PAUSE_CHARS
                and prev_real not in ("ん", "ン", "っ", "ッ", "ー")
                and not ("0" <= prev_real <= "9" or "０" <= prev_real <= "９")
            ):
                buf.append("ー")
            else:
                buf.append("、")
        else:
            buf.append(ch)
    out = "".join(buf)

    # 9. 助詞「は」「へ」の確定 & mark 除去
    out = out.replace(mark + "は", "わ").replace(mark + "へ", "え").replace(mark, "")

    # 10. Summit 非対応の残存絵文字・装飾記号（※★♪等）を除去/読点化
    cleaned_chars: list[str] = []
    for ch in out:
        if _is_summit_safe_char(ch):
            cleaned_chars.append(ch)
        else:
            if cleaned_chars and cleaned_chars[-1] not in _PAUSE_CHARS:
                cleaned_chars.append("、")
    out = "".join(cleaned_chars)

    # 11. 単独小書き母音（あぁ→あー、おぉ→おー、行頭ぁ→あ 等）と孤立長音「ー」（んー、っー、3ー、先頭ー）の安全化
    norm_chars: list[str] = []
    for ch in out:
        if ch in _SMALL_VOWEL_MAP:
            base_v = _SMALL_VOWEL_MAP[ch]
            prev = norm_chars[-1] if norm_chars else ""
            # summit_kana allows small vowels after consonant kana or `うぃ/うぇ/うぉ`
            if prev in ("う", "ウ") and base_v in ("い", "え", "お"):
                norm_chars.append(ch)
            elif (
                not prev
                or prev in _PAUSE_CHARS
                or prev in _PURE_VOWEL_MAP
                or prev in _SMALL_VOWEL_MAP
                or prev in ("ん", "ン", "っ", "ッ", "ー", "ゃ", "ゅ", "ょ", "ャ", "ュ", "ョ")
                or ("0" <= prev <= "9" or "０" <= prev <= "９")
            ):
                if _PURE_VOWEL_MAP.get(prev) == base_v:
                    norm_chars.append("ー")
                else:
                    norm_chars.append(base_v)
            else:
                norm_chars.append(ch)
        elif ch in ("ゃ", "ゅ", "ょ", "ャ", "ュ", "ョ"):
            prev = norm_chars[-1] if norm_chars else ""
            if not prev or prev in _PAUSE_CHARS or prev in ("ん", "ン", "っ", "ッ", "ー") or ("0" <= prev <= "9" or "０" <= prev <= "９"):
                norm_chars.append({"ゃ": "や", "ゅ": "ゆ", "ょ": "よ", "ャ": "や", "ュ": "ゆ", "ョ": "よ"}[ch])
            else:
                norm_chars.append(ch)
        elif ch == "ー":
            prev = norm_chars[-1] if norm_chars else ""
            if (
                not prev
                or prev in _PAUSE_CHARS
                or prev in ("ん", "ン", "っ", "ッ", "ー")
                or ("0" <= prev <= "9" or "０" <= prev <= "９")
            ):
                continue
            norm_chars.append(ch)
        else:
            norm_chars.append(ch)
    out = "".join(norm_chars)

    # 先頭・連続読点の軽い整頓（元の句読点は維持）
    out = re.sub(r"、{2,}", "、", out)
    out = re.sub(r"^、+", "", out)
    out = re.sub(r"、+(?=[。！？!?])", "", out)
    out = re.sub(r"、+$", "", out)
    return out


_HANGUL = re.compile(r"[\uac00-\ud7af\u1100-\u11ff\u3130-\u318f]")
_CYRILLIC = re.compile(r"[\u0400-\u052f\u2de0-\u2dff\ua640-\ua69f]")
_CYRILLIC_RUN = re.compile(r"[\u0400-\u052f\u2de0-\u2dff\ua640-\ua69f]+")
_KAOMOJI_FLANK = set("ﾟ´｀°゜^＾・ω(（)）")
_KANA = re.compile(r"[\u3040-\u30ff]")
_THINK = re.compile(r"<think>.*?</think>", re.S)
SPEAKER_NAMES = ["PC", "Mac", "ロボアンカ", "ロボ", "丸三つぬくみ", "丸三つ", "着替えぬくみ", "ぬくみ", "司会", "まっく"]

# 頻出ロシア語単語の自然な日本語ひらがな読み（Summit / kuda 100% 安全な文字のみ）
_RU_WORD_KANA = {
    "привет": "ぷりびえと",
    "хорошо": "はらしょー",
    "спасибо": "すぱしーば",
    "пожалуйста": "ぱじゃーるすた",
    "да": "だー",
    "нет": "にえと",
    "это": "えーた",
    "очень": "おーちえん",
    "ура": "うらー",
    "товарищ": "たわーりしゅ",
    "борщ": "ぼるしち",
    "водка": "うぉっか",
    "пирожки": "ぴろしき",
    "матрёшка": "まとりょーしか",
    "матрешка": "まとりょーしか",
    "балалайка": "ばららいか",
    "мишка": "みーしか",
    "москва": "もすくわ",
    "россия": "ろしあ",
    "код": "こーど",
    "система": "しすてま",
    "работает": "らぼーたえと",
    "проблема": "ぷらぶれーま",
    "почему": "ぱちむー",
    "конечно": "かにえしな",
    "давай": "だばい",
}

# 任意のキリル文字混入をひらがなへ音写する汎用テーブル（子音＋母音結合も処理）
_RU_CV = {
    "б": ("ぶ", {"а": "ば", "и": "び", "у": "ぶ", "е": "べ", "э": "べ", "о": "ぼ", "ё": "びょ", "ю": "びゅ", "я": "びゃ"}),
    "в": ("ぶ", {"а": "ば", "и": "び", "у": "ぶ", "е": "べ", "э": "べ", "о": "ぼ", "ё": "びょ", "ю": "びゅ", "я": "びゃ"}),
    "г": ("ぐ", {"а": "が", "и": "ぎ", "у": "ぐ", "е": "げ", "э": "げ", "о": "ご", "ё": "ぎょ", "ю": "ぎゅ", "я": "ぎゃ"}),
    "д": ("ど", {"а": "だ", "и": "でい", "у": "どぅ", "е": "で", "э": "で", "о": "ど", "ё": "ぢょ", "ю": "ぢゅ", "я": "ぢゃ"}),
    "ж": ("じゅ", {"а": "じゃ", "и": "じ", "у": "じゅ", "е": "じえ", "э": "じえ", "о": "じょ", "ё": "じょ", "ю": "じゅ", "я": "じゃ"}),
    "з": ("ず", {"а": "ざ", "и": "じ", "у": "ず", "е": "ぜ", "э": "ぜ", "о": "ぞ", "ё": "じょ", "ю": "じゅ", "я": "じゃ"}),
    "к": ("く", {"а": "か", "и": "き", "у": "く", "е": "け", "э": "け", "о": "こ", "ё": "きょ", "ю": "きゅ", "я": "きゃ"}),
    "л": ("る", {"а": "ら", "и": "り", "у": "る", "е": "れ", "э": "れ", "о": "ろ", "ё": "りょ", "ю": "りゅ", "я": "りゃ"}),
    "м": ("む", {"а": "ま", "и": "み", "у": "む", "е": "め", "э": "め", "о": "も", "ё": "みょ", "ю": "みゅ", "я": "みゃ"}),
    "н": ("ん", {"а": "な", "и": "に", "у": "ぬ", "е": "ね", "э": "ね", "о": "の", "ё": "にょ", "ю": "にゅ", "я": "にゃ"}),
    "п": ("ぷ", {"а": "ぱ", "и": "ぴ", "у": "ぷ", "е": "ぺ", "э": "ぺ", "о": "ぽ", "ё": "ぴょ", "ю": "ぴゅ", "я": "ぴゃ"}),
    "р": ("る", {"а": "ら", "и": "り", "у": "る", "е": "れ", "э": "れ", "о": "ろ", "ё": "りょ", "ю": "りゅ", "я": "りゃ"}),
    "с": ("す", {"а": "さ", "и": "し", "у": "す", "е": "せ", "э": "せ", "о": "そ", "ё": "しょ", "ю": "しゅ", "я": "しゃ"}),
    "т": ("と", {"а": "た", "и": "ち", "у": "とぅ", "е": "て", "э": "て", "о": "と", "ё": "ちょ", "ю": "ちゅ", "я": "ちゃ"}),
    "ф": ("ふ", {"а": "ふあ", "и": "ふい", "у": "ふ", "е": "ふえ", "э": "ふえ", "о": "ふお", "ё": "ふよ", "ю": "ふゆ", "я": "ふや"}),
    "х": ("は", {"а": "は", "и": "ひ", "у": "ふ", "е": "へ", "э": "へ", "о": "ほ", "ё": "ひょ", "ю": "ひゅ", "я": "ひゃ"}),
    "ц": ("つ", {"а": "つあ", "и": "つい", "у": "つ", "е": "つえ", "э": "つえ", "о": "つお"}),
    "ч": ("ち", {"а": "ちゃ", "и": "ち", "у": "ちゅ", "е": "ちえ", "э": "ちえ", "о": "ちょ", "ё": "ちょ", "ю": "ちゅ", "я": "ちゃ"}),
    "ш": ("しゅ", {"а": "しゃ", "и": "し", "у": "しゅ", "е": "しえ", "э": "しえ", "о": "しょ", "ё": "しょ", "ю": "しゅ", "я": "しゃ"}),
    "щ": ("しゅ", {"а": "しゃ", "и": "し", "у": "しゅ", "е": "しえ", "э": "しえ", "о": "しょ", "ё": "しょ", "ю": "しゅ", "я": "しゃ"}),
}
_RU_SOLO_VOWEL = {
    "а": "あ", "е": "え", "ё": "よー", "и": "い", "й": "い",
    "о": "お", "у": "う", "ы": "うい", "э": "え", "ю": "ゆ", "я": "や",
    "ъ": "", "ь": "",
}


def cyrillic_word_to_kana(word: str) -> str:
    """キリル文字の単語を Summit / kuda 安全なひらがな読みへ変換する。"""
    low = (word or "").lower()
    if not low:
        return ""
    preset = _RU_WORD_KANA.get(low)
    if preset is not None:
        return preset
    out: list[str] = []
    i = 0
    n = len(low)
    while i < n:
        ch = low[i]
        if ch in _RU_CV:
            base_k, v_map = _RU_CV[ch]
            nxt = low[i + 1] if i + 1 < n else ""
            if nxt in v_map:
                # どぅ / とぅ の小書きぅは summit_kana 非対応なので「ど」「と」に寄せる
                mapped = v_map[nxt].replace("どぅ", "ど").replace("とぅ", "と")
                out.append(mapped)
                i += 2
                continue
            if nxt in ("ь", "ъ"):
                out.append(base_k)
                i += 2
                continue
            out.append(base_k)
        elif ch in _RU_SOLO_VOWEL:
            out.append(_RU_SOLO_VOWEL[ch])
        i += 1
    return "".join(out)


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


def is_ru_char(ch: str) -> bool:
    """キリル文字1文字か。"""
    return bool(_CYRILLIC.match(ch))


def ru_flags(s: str) -> list[bool]:
    """文字ごとに「ロシア語キリル文字か」（顔文字 `(ﾟДﾟ)` の単独 Д は除外）。"""
    n = len(s)
    flags = [False] * n
    for i, ch in enumerate(s):
        if not is_ru_char(ch):
            continue
        if ch == "Д":
            prev_c = s[i - 1] if i > 0 else ""
            next_c = s[i + 1] if i + 1 < n else ""
            if (prev_c in _KAOMOJI_FLANK or next_c in _KAOMOJI_FLANK) and not (is_ru_char(prev_c) or is_ru_char(next_c)):
                continue
        flags[i] = True
    return flags


def ru_span(s: str) -> tuple[int, int] | None:
    """キリル文字が混ざっている位置（最初の文字の位置, 最後の文字の次の位置）。無ければ None。"""
    idx = [i for i, f in enumerate(ru_flags(s)) if f]
    if not idx:
        return None
    return idx[0], idx[-1] + 1


def has_ru(s: str) -> bool:
    return ru_span(s) is not None


def has_leak(s: str) -> bool:
    """中国語・韓国語・ロシア語キリル文字の混入。"""
    return bool(_HANGUL.search(s)) or has_ru(s) or any(c in _SIMPLIFIED for c in s) or any(b in s for b in _ZH_BIGRAMS)


# 放送で言わせない名前（P の決まり）。言語混じりを流すときも、これだけは作り直す。
BANNED_NAMES = ("关亡婆", "関亡婆")


def has_banned_name(s: str) -> bool:
    return any(n in (s or "") for n in BANNED_NAMES)


def is_ko_char(ch: str) -> bool:
    """ハングル1文字か。"""
    return bool(_HANGUL.match(ch))


def ko_flags(s: str) -> list[bool]:
    """文字ごとに「ハングルか」。字幕で太極カラー（青＋紅縁）に出す位置。"""
    return [is_ko_char(ch) for ch in s]


def ko_span(s: str) -> tuple[int, int] | None:
    """ハングルが混ざっている位置（最初の文字の位置, 最後の文字の次の位置）。無ければ None。"""
    idx = [i for i, f in enumerate(ko_flags(s)) if f]
    if not idx:
        return None
    return idx[0], idx[-1] + 1


def has_ko(s: str) -> bool:
    return ko_span(s) is not None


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
    """文字ごとに「中国語（とハングル）とみなす字か」。字幕で強調する位置。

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
    """中国語・ハングルが混ざっている位置（最初の文字の位置, 最後の文字の次の位置）。無ければ None。"""
    idx = [i for i, f in enumerate(zh_flags(s)) if f]
    if not idx:
        return None
    return idx[0], idx[-1] + 1


def has_zh(s: str) -> bool:
    return zh_span(s) is not None


# コード識別子・予約語・リポジトリ固有語（関数名やライブコーディング用語で自由の女神が誤爆しないための除外表）。
# 一般英単語（stew, already, fridge, delicious 等）はここに入れず、英日言語混乱（'en'）として検出する。
_CODE_TECH_ALLOW = {
    # 言語予約語・型・頻出コード語
    "CONST", "LET", "VAR", "MUT", "PUB", "IMPL", "STRUCT", "ENUM", "MATCH", "ASYNC", "AWAIT",
    "RETURN", "IMPORT", "FROM", "CLASS", "DEF", "SELF", "TRUE", "FALSE", "NULL", "NONE", "VOID",
    "STATIC", "TRAIT", "WHERE", "CRATE", "SUPER", "MOD", "TYPE", "EXTERN", "UNSAFE", "DYN",
    "EXPORT", "DEFAULT", "MODULE", "ARRAY", "OBJECT", "STRING", "NUMBER", "BOOLEAN", "FLOAT",
    "VEC", "OPTION", "RESULT", "SOME", "ERR", "BOX", "ARC", "RC", "PATH", "HASH", "MAP", "SET",
    # 描画・シェーダ・ライブコーディング頻出識別子
    "PARTICLE", "PARTICLES", "VELOCITY", "RADIUS", "ANGLE", "ALPHA", "COLOR", "COLORS",
    "WIDTH", "HEIGHT", "WINDOW", "DOCUMENT", "CONTEXT", "UNIFORM", "VARYING", "ATTRIBUTE",
    "VERTEX", "FRAGMENT", "TEXTURE", "BUFFER", "MATRIX", "CAMERA", "MESH", "SCENE", "MATH",
    # リポジトリ・ブランチ・音声系固有名
    "MAIN", "MINIMAL", "CORE", "CARBON", "CARGO", "GIT", "COMMIT", "BRANCH", "MERGE", "PULL", "PUSH",
    "NEON", "GENESIS", "SUMMIT", "HELIUM", "KUDA", "TOKIKO", "YATA", "ROWOTS", "CHIGO",
    "MANZAI", "BUNSHINKYOKU", "SLOP", "ASTRA", "NUKUMI", "AKINA", "MARU", "ROBO", "NEMOTAN",
    "MAC", "LINUX", "WINDOWS", "DARWIN", "APPKIT", "PILLOW", "FFMPEG", "WIFI",
}

def _discover_repo_fn_allow() -> set[str]:
    """このリポジトリ自身の Rust `fn` / Python `def` 単一語関数名を起動時に自動収集して誤爆を防ぐ。
    ただし英語原文 `src_en` に同じ英単語が含まれていて訳し残した場合は、翻訳漏れとして優先検出する。"""
    here = Path(__file__).resolve().parent
    found: set[str] = set()
    pat = re.compile(r"\b(?:fn|def)\s+([a-z]{3,})\b")
    for sub, ext in ((here.parent / "src", "*.rs"), (here, "*.py")):
        if not sub.is_dir():
            continue
        for fp in sub.rglob(ext):
            try:
                txt = fp.read_text(encoding="utf-8", errors="ignore")
            except OSError:
                continue
            for m in pat.finditer(txt):
                found.add(m.group(1).upper())
    return found


_REPO_FN_ALLOW = _discover_repo_fn_allow()
_ALPHA_RUN = re.compile(r"[A-Za-zＡ-Ｚａ-ｚ]+")
_EN_SRC_WORD = re.compile(r"[A-Za-z]+")
_IDENT_PREV_CHARS = set("_./\\:-#@$`'([{<0123456789０１２３４５６７８９")
_IDENT_NEXT_CHARS = set("_/\\-([{<)]}>`'0123456789０１２３４５６７８９")
_CALL_SPAN_RE = re.compile(r"[A-Za-z_][A-Za-z0-9_]*\([^()]*\)")


def _backtick_mask(s: str) -> list[bool]:
    """バッククォート `...` で囲まれたコード断片や `fn(arg1, arg2)` の呼び出し引数位置を True にする。"""
    mask = [False] * len(s)
    ticks = [i for i, ch in enumerate(s) if ch == "`"]
    for idx in range(0, len(ticks) - 1, 2):
        for k in range(ticks[idx], ticks[idx + 1] + 1):
            mask[k] = True
    for m in _CALL_SPAN_RE.finditer(s):
        for k in range(m.start(), m.end()):
            mask[k] = True
    return mask


def en_leak_spans(s: str, src_en: str = "") -> list[tuple[int, int]]:
    """日本語の台詞にうっかり混入した一般英単語（stew, already 等）の区間一覧を返す。

    関数名・ファイル名・コード識別子・技術略語・単位・草（www）を除外する規則:
      1. 3文字以上のみ（1〜2文字の記号・単位・変数 x, fn, rs, AI, OK, M1 等は除外）
      2. 小文字のみ（`stew`）または先頭のみ大文字（`Stew`）の自然語形のみ
         （`ALL_CAPS` の略語 `ASR`/`RMS` や、途中に大文字を含む `camelCase`/`PascalCase` の `drawMotif`/`AirState`/`WebGL` は除外）
      3. 前後に `_` `(` `[` `/` `::` `-` 数字 バッククォート等のコード構文や単位結合が無いこと、
         直後が `.rs` `.py` `.sin` 等の拡張子・メンバ参照（`.` + ASCII英数字/`_`）でないこと
      4. `www` 等の笑い表現でないこと
      5. `LATIN_ALLOW`・`LATIN_READING`・`_CODE_TECH_ALLOW` に登録された技術語・固有名でないこと
    """
    import unicodedata

    if not s:
        return []
    bt = _backtick_mask(s)
    src_words = {m.group(0).upper() for m in _EN_SRC_WORD.finditer(src_en or "") if len(m.group(0)) >= 3}
    n = len(s)
    spans: list[tuple[int, int]] = []
    for m in _ALPHA_RUN.finditer(s):
        st, ed = m.start(), m.end()
        if any(bt[st:ed]):
            continue
        word = unicodedata.normalize("NFKC", m.group(0))
        if len(word) < 3 or not word.isascii() or not word.isalpha():
            continue
        # ALL_CAPS acronym or camelCase / PascalCase identifier -> not an untranslated prose word
        if word.isupper() or any(ch.isupper() for ch in word[1:]):
            continue
        low = word.lower()
        if set(low) == {"w"}:
            continue
        prev_ch = s[st - 1] if st > 0 else ""
        next_ch = s[ed] if ed < n else ""
        if prev_ch and prev_ch in _IDENT_PREV_CHARS:
            continue
        if next_ch and next_ch in _IDENT_NEXT_CHARS:
            continue
        # File extensions / member access (`factcheck.rs`, `Math.sin`, `manzai_en.off`), while keeping sentence-end `stew.`
        if next_ch in (".", "．") and ed + 1 < n and s[ed + 1].isascii() and (s[ed + 1].isalnum() or s[ed + 1] == "_"):
            continue
        # Rust path separator `foo::bar`
        if s[ed:ed + 2] == "::":
            continue
        up = word.upper()
        if up in LATIN_ALLOW or up in LATIN_READING or up in _CODE_TECH_ALLOW:
            continue
        # リポジトリ内の裸の単一語関数名（parse, blit, tokenize 等）は除外。
        # ただし英語原文 src_en にその単語があり日本語へ訳し忘れた場合（例: smile / warm の訳し漏れ）は検出する。
        if up in _REPO_FN_ALLOW and up not in src_words:
            continue
        spans.append((st, ed))
    return spans


def en_leak_words(s: str, src_en: str = "") -> list[str]:
    """日本語の台詞に混入した一般英単語（自由の女神モチーフ対象）のリスト。"""
    return [s[st:ed] for st, ed in en_leak_spans(s, src_en=src_en)]


def en_flags(s: str, src_en: str = "") -> list[bool]:
    """文字ごとに「混入した一般英単語か」。字幕で自由の女神カラー（緑青ミント＋ロイヤルブルー縁）に出す位置。"""
    flags = [False] * len(s)
    for st, ed in en_leak_spans(s, src_en=src_en):
        for k in range(st, ed):
            flags[k] = True
    return flags


def en_span(s: str, src_en: str = "") -> tuple[int, int] | None:
    """混入した一般英単語の位置（最初の文字の位置, 最後の文字の次の位置）。無ければ None。"""
    spans = en_leak_spans(s, src_en=src_en)
    if not spans:
        return None
    return spans[0][0], spans[-1][1]


def has_en_leak(s: str, src_en: str = "") -> bool:
    return bool(en_leak_spans(s, src_en=src_en))


def any_leak_span(s: str, src_en: str = "") -> tuple[int, int, str] | None:
    """ロシア語キリル(`'ru'`)・中国語(`'zh'`)・ハングル(`'ko'`)・一般英単語(`'en'`)の混入区間 `(start, end, lang)` を返す。
    キリル文字または中国語・ハングル混入がある場合は先に現れた方を優先し、どちらも無い行のみ一般英単語(`'en'`)を見る。"""
    r_sp = ru_span(s)
    z_sp = zh_span(s)
    if r_sp is not None and (z_sp is None or r_sp[0] <= z_sp[0]):
        return r_sp[0], r_sp[1], "ru"
    if z_sp is not None:
        flags = zh_flags(s)
        idx = [i for i, f in enumerate(flags) if f]
        ko_n = sum(1 for i in idx if is_ko_char(s[i]))
        cjk_lang = "ko" if (ko_n > 0 and (is_ko_char(s[idx[0]]) or ko_n >= len(idx) - ko_n)) else "zh"
        return z_sp[0], z_sp[1], cjk_lang
    e_sp = en_span(s, src_en=src_en)
    if e_sp is not None:
        return e_sp[0], e_sp[1], "en"
    return None


def leak_lang(s: str, src_en: str = "") -> str:
    """言語混入の種別を返す: ロシア語キリルなら `'ru'`、ハングルなら `'ko'`、中国語なら `'zh'`、一般英単語なら `'en'`、混入なしなら `''`。"""
    hit = any_leak_span(s, src_en=src_en)
    return hit[2] if hit is not None else ""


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


def valid_unicode_text(text: str) -> bool:
    """Reject a replacement character or an unpaired UTF-16 surrogate; never guess the lost text."""
    return all(ch != "\ufffd" and not 0xd800 <= ord(ch) <= 0xdfff for ch in text)


def clean_line(raw: str, max_chars: int = 60) -> str:
    """LLMの返事から1行だけ取り出す。思考タグ、話者名、引用符、マークダウンを外す。"""
    if not valid_unicode_text(raw or ""):
        return ""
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


# 実測スロット {描画時間} などを関門で落とさない（2026-12-17）。
# 原因: clean_en は ASCII 以外を含む英語行を捨てるので、日本語キーの枠を含む英語の下書きが
# 全部 en_empty で落ちていた。さらに reject_reason は { } を全部 placeholder として落とす。
# 番組が今 measured_metrics.json で供給している枠だけを通す。止めるには <work>/slot_passthrough.off。
SLOT_WORK = Path(os.environ.get("NUKUMI_WORK", str(Path.home() / "nukumi_mac_sozai" / "mini_live_work")))
_SLOT_RE = re.compile(r"[{｛]([^{}｛｝]{1,24})[}｝]")


def _norm_slot_key(k: str) -> str:
    """Rust factcheck::normalize_slot_key と同じ正規化（全角英数→半角、ASCII 小文字、空白除去）。"""
    out = []
    for c in k.strip():
        o = ord(c)
        if 0xFF21 <= o <= 0xFF3A or 0xFF41 <= o <= 0xFF5A or 0xFF10 <= o <= 0xFF19:
            c = chr(o - 0xFEE0)
        if c.isascii():
            c = c.lower()
        if c.isspace():
            continue
        out.append(c)
    return "".join(out)


def _cast_names() -> list:
    names = ["PC", "Mac"]
    try:
        combo = json.loads((SLOT_WORK / "manzai_combo.json").read_text(encoding="utf-8"))
        for role in ("robo", "maru3"):
            n = (combo.get(role) or {}).get("name")
            if n and n not in names:
                names.append(str(n))
    except Exception:
        pass
    return names


def slot_passthrough_keys() -> set:
    """いま放送側の実測バンクが埋められる枠（正規化済みキー）。
    放送バイナリが fb.measurements のスナップショットを書き出すたびに
    measured_bank_slots.json を更新するので、それを正とする。無い／古い（90秒超）ときだけ
    measured_metrics.json に戻り、その場合は芸人名（PC / Mac など）を含むキーを外す
    （旧バイナリは factcheck 前に芸人名を伏せ字へ置換するので、その枠は埋められない）。
    止める: slot_passthrough.off（全部通さない）/ slot_bank_snapshot.off（常に旧来の判定）。"""
    if (SLOT_WORK / "slot_passthrough.off").exists():
        return set()
    if not (SLOT_WORK / "slot_bank_snapshot.off").exists():
        try:
            snap = json.loads((SLOT_WORK / "measured_bank_slots.json").read_text(encoding="utf-8"))
            if time.time() - float(snap.get("ts", 0)) <= 90:
                return {_norm_slot_key(str(k)) for k in snap.get("keys", []) if str(k).strip()}
        except Exception:
            pass
    try:
        import measured_slots as _ms
        names = _cast_names()
        return {_norm_slot_key(str(r["key"])) for r in _ms.available(SLOT_WORK)
                if r.get("key") and not any(n in str(r["key"]) for n in names)}
    except Exception:
        return set()


def mask_live_slots(s: str) -> str:
    """供給中の枠 {キー} を取り除いた文字列（判定用。本文は変えない）。"""
    keys = slot_passthrough_keys()
    if not keys or not s:
        return s
    return _SLOT_RE.sub(lambda m: "" if _norm_slot_key(m.group(1)) in keys else m.group(0), s)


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
    checked = mask_live_slots(s)
    if any(ord(c) > 126 or ord(c) < 32 for c in checked):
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
    if not valid_unicode_text(line or ""):
        return "unicode_corruption"
    if not line or len(norm(line)) < 2:
        return "empty"
    if has_banned_name(line):
        return "banned_name"
    if not _KANA.search(line):
        return "no_kana"
    if has_unfilled_placeholder(mask_live_slots(line)):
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
