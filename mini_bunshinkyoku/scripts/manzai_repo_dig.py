#!/usr/bin/env python3
"""リポジトリ自己発掘漫才エンジン (Ouroboros Repo-Archaeology & Organ-Excavation Manzai).

『このリポジトリから掘ったからこそ成立する奇想天外な漫才』を、標準ライブラリのみ・外部通信ゼロで実現する。

発掘する7つの固有地層（他のどの漫才システムにも存在しない、このリポジトリ自身の生体器官）:
  1. 耳の監査係・空耳証拠台帳 ＆ ラウンド終盤『空耳天丼オチ回収』(mimi_kansa.jsonl -> ochi_callback):
     M1 のオンデバイス音声認識がオンエア音声を裏で聞き取った「実際の空耳（subtitle vs heard_text, cer_pct）」から
     誤認ワードの核心ペア（例: 「蜘蛛の巣」→「雲の酢」、「一生懸命コード」→「一生けん玉」）を外科抽出し、
     ラウンド前半で伏線投下 → 中盤はライブコーディング実況へ脱線して客を油断させ → 終盤の `ochi_callback`
     （前振りボケ + 最終28字オチツッコミ）でもう一度その空耳ワードを回収してスパッと落とす二段天丼ギミック！
     さらにラウンド進行中に新たなオンエア空耳が発生した場合は、終盤で抜き打ち生監査オチとして即回収する。
  2. SwitchBot 実測ワット数＆トークン燃費格差 (<work>/power_watts.json, <work>/token_totals.json):
     Mac（省電力で喋り倒す）と PC（GPU電力を豪快に食う）のリアルタイム消費電力と累計出力トークンを発掘。
  3. 銅鑼パンダ前科・6秒魂乗っ取り・検閲ボツ傷跡 (<work>/manzai_lang_stats.json, <work>/manzai_loop.log.jsonl):
     中国語混入で銅鑼が鳴りパンダが出た回数（Mac vs PC）、6秒以上黙って相方に肉体を乗っ取られた（standin_slow）回数、
     ベタなツッコミで検閲落ちした裏記録を発掘。
  4. 裏方の構図予想屋・マルコフ賭場 (<work>/yosou_kouzu.jsonl):
     エアログだけを見て次の立ち位置（std/close/wide/swap）に賭けている裏方バイナリ `yosouya_kouzu` の的中率と読み筋を発掘。
  5. 自己改造 Git コミット＆52バイト KOE1 声帯手術カルテ (git log / src/kuda/):
     Mac(244Hz) と PC(162Hz) が共有する52バイト声道 `KOE1` の当日の声帯手術（「きょ」と「ちょ」の分離、「ま→も」鼻音化解消、
     「ち・つ・し」母音返還）や 6秒代打ルールなど、自分たちの身体改造コミットを発掘。
  6. 眠っていた M1 事実検証テロップ器官の覚醒 (Spool `facts`/`facts_ts` 結線):
     発掘した全実測数値を `_collect_measured_facts()` に登録。実測値を言えば M1 が『◯時◯分時点の実測値です』と公証し、
     見栄を張って数字を盛れば M1 が自動で『LLMあるある、数値の捏造です』と字幕ツッコミを入れる三者漫才を成立させる。
  7. 眠っていたスタジオ効果音（ハリセン・コオロギ・鈴）＆アバター身体演技の覚醒 + 手術したて声帯テスト遊び:
     既に Rust バイナリ内にある `sfx_cue` (`slap`/`cricket`/`chime`/`laugh`) と `emotion` を劇的ピークにだけ結線し、
     さらに手術したての「ち・つ・し」「きょ・ぴょ」「ま行」が気持ちよく響く大阪オノマトペを翻訳ヒントに添える。

0秒ホットオフ:
  MANZAI_REPO_DIG=0 または <work>/manzai_repo_dig.off で即座に全機能を完全バイパス。
"""
from __future__ import annotations

import collections
from dataclasses import dataclass
import json
import math
import os
from pathlib import Path
import re
import subprocess
import time
import weakref

import manzai_comments as cm
import manzai_guard as guard

VALID_SFX = ("none", "drumroll", "slap", "chime", "cricket", "laugh")
VALID_EMOTIONS = (
    "angry", "shocked", "rage", "tsukkomi",
    "excited", "happy", "proud", "playful",
    "deadpan", "cold", "smug", "sarcastic", "analytical",
    "sleepy", "tired", "awkward", "sigh",
    "calm",
)

# topic モードでも引ける「このリポジトリ固有のお題」（2〜12字・JIS漢字とかなのみ・parse_topics 完全準拠）
REPO_NATIVE_TOPICS = (
    "銅鑼とパンダ",
    "声帯の手術",
    "耳の監査係",
    "構図の予想屋",
    "捏造テロップ",
    "代役乗っ取り",
    "空耳の証拠",
    "待機電力計",
)

REPO_TOPIC_SET = frozenset(REPO_NATIVE_TOPICS)
SORAMIMI_TOPICS = frozenset(("空耳の証拠", "耳の監査係"))

_URL_OR_IP_RE = re.compile(
    r"(?:https?|rtmps?)://\S+|(?:\b\d{1,3}\.){3}\d{1,3}(?::\d+)?\b|[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}",
    re.I,
)
_SECRET_LIKE_RE = re.compile(
    r"\b(?:gh[opusr]_[A-Za-z0-9]{12,}|github_pat_[A-Za-z0-9_]{12,}|AIza[A-Za-z0-9_-]{12,}|sk-[A-Za-z0-9]{12,})\b"
)
_CTRL_OR_BRACES_RE = re.compile(r"[\x00-\x1f\x7f{}｛｝<>＜＞\[\]【】｜|]+")

# 実在漫才師名など、プロンプト衛生テストが禁じる固有名
_FORBIDDEN_PROPER_NAMES = ("横山", "島田", "やすし", "きよし", "洋助", "紳助", "ダウンタウン", "千鳥", "关亡婆", "関亡婆")

# `work` パスごとのアクティブ RepoExcavator 弱参照レジストリ（`manzai_loop.py` を追加編集せず `refine_aired_sfx_and_emotion` で放送確定通知を受ける）
_EXCAVATORS_BY_WORK: dict[str, weakref.ReferenceType["RepoExcavator"]] = {}


def _work_key(work: Path | str | None) -> str:
    if work is None:
        return ""
    try:
        return str(Path(work).resolve())
    except OSError:
        return str(work)


def repo_dig_on(work: Path | str | None = None) -> bool:
    """リポジトリ自己発掘漫才エンジンが有効か（0秒ホットオフ対応）。"""
    env = os.environ.get("MANZAI_REPO_DIG", "1").strip().lower()
    if env in ("0", "off", "false", "no"):
        return False
    if work is not None and (Path(work) / "manzai_repo_dig.off").exists():
        return False
    return True


def repo_sfx_on(work: Path | str | None = None) -> bool:
    """スタジオ効果音＆アバター感情演技の自動付与が有効か。"""
    if not repo_dig_on(work):
        return False
    env = os.environ.get("MANZAI_REPO_SFX", "1").strip().lower()
    if env in ("0", "off", "false", "no"):
        return False
    if work is not None and (Path(work) / "manzai_repo_sfx.off").exists():
        return False
    return True


def is_prompt_hygiene_clean(text: str) -> bool:
    """プロンプト注入検査 (`cm._ALL_BAN`)・BEEP語・実在漫才師名に一切抵触しないか検証する。"""
    if not text:
        return True
    for bad_name in _FORBIDDEN_PROPER_NAMES:
        if bad_name in text:
            return False
    if guard.beep_count(text) > 0:
        return False
    sh = cm.shadow(text)
    for ban in cm._ALL_BAN:
        if ban and ban in sh:
            return False
    return True


def sanitize_fossil_text(raw: str, max_chars: int = 44) -> str:
    """発掘テキストから URL/IP/秘密鍵/プレースホルダ/HARD_BAN語幹/BEEP語を完全除去する。
    危険語が含まれる場合は空文字を返してフェイルクローズする。"""
    s = (raw or "").strip()
    if not s:
        return ""
    s = guard.strip_factcheck_note(s) if hasattr(guard, "strip_factcheck_note") else s.split("\n", 1)[0]
    s = _URL_OR_IP_RE.sub("", s)
    s = _SECRET_LIKE_RE.sub("", s)
    s = _CTRL_OR_BRACES_RE.sub(" ", s)
    s = re.sub(r"\s+", " ", s).strip(" \"'「」『』、。")
    if not s or not is_prompt_hygiene_clean(s):
        return ""
    if len(s) > max_chars:
        s = s[:max_chars].rstrip()
    return s


# ---------------------------------------------------------------------------
# 空耳ワード外科抽出 ＆ ASCII ローマ字変換（clean_en の非ASCII破棄を100%防ぎつつ関西弁翻訳へ直結）
# ---------------------------------------------------------------------------

_ROMAJI_DIGRAPHS = {
    "きゃ": "kya", "きゅ": "kyu", "きょ": "kyo",
    "しゃ": "sha", "しゅ": "shu", "しょ": "sho",
    "ちゃ": "cha", "ちゅ": "chu", "ちょ": "cho",
    "にゃ": "nya", "にゅ": "nyu", "にょ": "nyo",
    "ひゃ": "hya", "ひゅ": "hyu", "ひょ": "hyo",
    "みゃ": "mya", "みゅ": "myu", "みょ": "myo",
    "りゃ": "rya", "りゅ": "ryu", "りょ": "ryo",
    "ぎゃ": "gya", "ぎゅ": "gyu", "ぎょ": "gyo",
    "じゃ": "ja", "じゅ": "ju", "じょ": "jo",
    "ぢゃ": "ja", "ぢゅ": "ju", "ぢょ": "jo",
    "びゃ": "bya", "びゅ": "byu", "びょ": "byo",
    "ぴゃ": "pya", "ぴゅ": "pyu", "ぴょ": "pyo",
    "ふぁ": "fa", "ふぃ": "fi", "ふぇ": "fe", "ふぉ": "fo",
    "てぃ": "ti", "でぃ": "di", "うぃ": "wi", "うぇ": "we", "うぉ": "wo",
}

_ROMAJI_MONO = {
    "あ": "a", "い": "i", "う": "u", "え": "e", "お": "o",
    "か": "ka", "き": "ki", "く": "ku", "け": "ke", "こ": "ko",
    "さ": "sa", "し": "shi", "す": "su", "せ": "se", "そ": "so",
    "た": "ta", "ち": "chi", "つ": "tsu", "て": "te", "と": "to",
    "な": "na", "に": "ni", "ぬ": "nu", "ね": "ne", "の": "no",
    "は": "ha", "ひ": "hi", "ふ": "fu", "へ": "he", "ほ": "ho",
    "ま": "ma", "み": "mi", "む": "mu", "め": "me", "も": "mo",
    "や": "ya", "ゆ": "yu", "よ": "yo",
    "ら": "ra", "り": "ri", "る": "ru", "れ": "re", "ろ": "ro",
    "わ": "wa", "ゐ": "i", "ゑ": "e", "を": "o", "ん": "n",
    "が": "ga", "ぎ": "gi", "ぐ": "gu", "げ": "ge", "ご": "go",
    "ざ": "za", "じ": "ji", "ず": "zu", "ぜ": "ze", "ぞ": "zo",
    "だ": "da", "ぢ": "ji", "づ": "zu", "で": "de", "ど": "do",
    "ば": "ba", "び": "bi", "ぶ": "bu", "べ": "be", "ぼ": "bo",
    "ぱ": "pa", "ぴ": "pi", "ぷ": "pu", "ぺ": "pe", "ぽ": "po",
    "ゔ": "vu", "ぁ": "a", "ぃ": "i", "ぅ": "u", "ぇ": "e", "ぉ": "o",
    "ゃ": "ya", "ゅ": "yu", "ょ": "yo",
}


def _to_hiragana_str(s: str) -> str:
    out: list[str] = []
    for c in s or "":
        if "ァ" <= c <= "ヶ":
            out.append(chr(ord(c) - 0x60))
        elif "０" <= c <= "９":
            out.append(chr(ord(c) - ord("０") + ord("0")))
        else:
            out.append(c)
    return "".join(out)


def kana_to_ascii_romaji(kana: str, max_chars: int = 32) -> str:
    """ひらがな・カタカナ列を 7-bit ASCII ヘボン式ローマ字へ変換する（clean_en 互換・衛生検査付き）。"""
    h = _to_hiragana_str((kana or "").strip())
    if not h:
        return ""
    pieces: list[str] = []
    i = 0
    geminate = False
    while i < len(h):
        ch = h[i]
        if ch == "っ":
            geminate = True
            i += 1
            continue
        if ch == "ー":
            if pieces and pieces[-1] and pieces[-1][-1] in "aeiou":
                pieces.append(pieces[-1][-1])
            i += 1
            continue
        pair = h[i : i + 2]
        if len(pair) == 2 and pair in _ROMAJI_DIGRAPHS:
            rom = _ROMAJI_DIGRAPHS[pair]
            if geminate and rom[0].isalpha() and rom[0] not in "aeiou":
                rom = ("t" if rom.startswith("ch") else rom[0]) + rom
            geminate = False
            pieces.append(rom)
            i += 2
            continue
        if ch in _ROMAJI_MONO:
            rom = _ROMAJI_MONO[ch]
            if geminate and rom[0].isalpha() and rom[0] not in "aeiou":
                rom = ("t" if rom.startswith("ch") else rom[0]) + rom
            geminate = False
            pieces.append(rom)
            i += 1
            continue
        if ch.isascii() and ch.isalnum():
            pieces.append(ch.lower())
        elif pieces and pieces[-1] != " ":
            pieces.append(" ")
        geminate = False
        i += 1
    res = re.sub(r"\s+", " ", "".join(pieces)).strip()[:max_chars].strip()
    if not res or not is_prompt_hygiene_clean(res):
        return ""
    return res


def _is_kanji_char(c: str) -> bool:
    cp = ord(c)
    return (0x4E00 <= cp <= 0x9FFF) or (0x3400 <= cp <= 0x4DBF) or c == "々"


def _is_kata_char(c: str) -> bool:
    return ("ァ" <= c <= "ヶ") or c == "ー"


def _same_compound_class(a: str, b: str) -> bool:
    return (
        (_is_kanji_char(a) and _is_kanji_char(b))
        or (_is_kata_char(a) and _is_kata_char(b))
        or (a.isascii() and a.isalnum() and b.isascii() and b.isalnum())
    )


_OSAKA_TAIL_AUX_RE = re.compile(
    r"(?:てんねん|とんねん|やんか|やがな|やねん|ですやん|やろが|やけど|ました|ますね|ます|です|やで|やろ|やん|たわ|ねん|わな)$"
)
_VERB_ONBIN_TAIL_RE = re.compile(r"^(.{3,}?)[書買言打取持作食飲読聞見出立待飛走入切開閉置][っいん]$")
_EDGE_PARTICLES = "はがをにへでともやかの、。！？!?… "
_NOVEL_CONTENT_RE = re.compile(
    r"[一-龥ァ-ヴー]{1,5}の[一-龥ァ-ヴー]{1,5}"
    r"|[一-龥]{1,3}[ぁ-ん]{1,4}[一-龥]{1,4}"
    r"|[ぁ-ん]{2,4}[一-龥]{1,4}"
    r"|[ァ-ヴー]{2,9}"
    r"|[一-龥]{2,8}"
)


def _trim_phrase_edges(s: str) -> str:
    t = (s or "").strip(" 、。！？!?…「」『』\"'")
    if len(t) > 3:
        m = _OSAKA_TAIL_AUX_RE.search(t)
        if m and m.start() >= 2:
            t = t[: m.start()]
    mv = _VERB_ONBIN_TAIL_RE.match(t)
    if mv:
        t = mv.group(1)
    while len(t) > 2 and t[0] in _EDGE_PARTICLES:
        t = t[1:]
    while len(t) > 2 and t[-1] in _EDGE_PARTICLES:
        t = t[:-1]
    return t.strip()


def _diff_window(a: str, b: str, *, snap_compounds: bool = True) -> tuple[str, str]:
    p = 0
    lim_p = min(len(a), len(b))
    while p < lim_p and a[p] == b[p]:
        p += 1
    if snap_compounds:
        while p > 0 and (
            (p < len(a) and _same_compound_class(a[p - 1], a[p]))
            or (p < len(b) and _same_compound_class(b[p - 1], b[p]))
        ):
            p -= 1
    q = 0
    lim_q = min(len(a) - p, len(b) - p)
    while q < lim_q and a[len(a) - 1 - q] == b[len(b) - 1 - q]:
        q += 1
    if snap_compounds:
        while q > 0:
            sa = len(a) - q
            sb = len(b) - q
            if (0 < sa < len(a) and _same_compound_class(a[sa - 1], a[sa])) or (
                0 < sb < len(b) and _same_compound_class(b[sb - 1], b[sb])
            ):
                q -= 1
            else:
                break
    return a[p : len(a) - q], b[p : len(b) - q]


def extract_soramimi_pair(
    subtitle: str,
    heard_text: str,
    spoken_kana: str = "",
    heard_kana: str = "",
) -> tuple[str, str, str, str]:
    """`subtitle` と `heard_text`（および `spoken_kana`/`heard_kana`）から、
    天丼オチ回収で最高に映える2〜10字の『本来の語 (`intended_word`) → 空耳ワード (`soramimi_word`)』と
    7-bit ASCII ローマ字表記 `(intended_romaji, soramimi_romaji)` を外科抽出する。"""
    sub = sanitize_fossil_text(subtitle, max_chars=36)
    hrd = sanitize_fossil_text(heard_text, max_chars=36)
    if not sub or not hrd:
        return "", "", "", ""

    sub_core, hrd_core = _diff_window(sub, hrd, snap_compounds=True)
    sub_w = _trim_phrase_edges(sub_core)
    hrd_w = _trim_phrase_edges(hrd_core)

    # 差分窓が長すぎる場合や共通数字を含む場合（例: 「粒子を3000個た」vs「竜宮城3000個炊」）、
    # `heard` に新しく出現した名詞・内容語句をピンポイントで抜く
    if len(hrd_w) > 8 or re.search(r"\d", hrd_w):
        novels = [m.group(0) for m in _NOVEL_CONTENT_RE.finditer(hrd_w) if m.group(0) not in sub]
        if novels:
            hrd_w = max(novels, key=len)
    if len(sub_w) > 9 or re.search(r"\d", sub_w):
        sub_novels = [m.group(0) for m in _NOVEL_CONTENT_RE.finditer(sub_w) if m.group(0) not in hrd]
        if sub_novels:
            sub_w = max(sub_novels, key=len)

    sub_w = sanitize_fossil_text(sub_w, max_chars=10) or sanitize_fossil_text(sub, max_chars=10)
    hrd_w = sanitize_fossil_text(hrd_w, max_chars=10) or sanitize_fossil_text(hrd, max_chars=10)
    if len(sub_w) < 2:
        sub_w = sanitize_fossil_text(sub, max_chars=10)
    if len(hrd_w) < 2:
        hrd_w = sanitize_fossil_text(hrd, max_chars=10)

    # ローマ字抽出: 表層で切り出した `sub_w` / `hrd_w` の前後位置に合わせて `spoken_kana`/`heard_kana` を正確にスライスする
    sk_clean = re.sub(r"[^ぁ-ん0-9ー]", "", _to_hiragana_str(spoken_kana))
    hk_clean = re.sub(r"[^ぁ-ん0-9ー]", "", _to_hiragana_str(heard_kana))
    if sk_clean and hk_clean:
        def _slice_kana_for_word(full_surf: str, word_surf: str, full_kana: str, other_kana: str) -> str:
            if not any(_is_kanji_char(c) for c in word_surf):
                return _to_hiragana_str(word_surf)
            pos = full_surf.find(word_surf)
            if pos < 0:
                return full_kana
            pref = _to_hiragana_str(full_surf[:pos])
            if pos == 0:
                k_start = 0
            elif all(("ぁ" <= c <= "ん") or c in "ー0123456789" for c in pref):
                k_start = min(len(full_kana), len(pref))
            else:
                p_k = 0
                while p_k < min(len(full_kana), len(other_kana)) and full_kana[p_k] == other_kana[p_k]:
                    p_k += 1
                k_start = max(0, p_k - 3)
            suf_surf = full_surf[pos + len(word_surf) :]
            suf_hira = _to_hiragana_str(suf_surf)
            if not suf_surf:
                k_end = len(full_kana)
            elif all(("ぁ" <= c <= "ん") or c in "ー0123456789" for c in suf_hira):
                k_end = max(k_start + 1, len(full_kana) - len(suf_hira))
            else:
                q_k = 0
                lim_qk = min(len(full_kana) - k_start, len(other_kana))
                while q_k < lim_qk and full_kana[len(full_kana) - 1 - q_k] == other_kana[len(other_kana) - 1 - q_k]:
                    q_k += 1
                k_end = max(k_start + 1, len(full_kana) - q_k)
                # 動詞音便（「買っ」「書い」等）が表層で削られた場合、かな末尾の2拍（「かっ」「かい」等）も揃えて削る
                if re.match(r"^[書買言打取持作食飲読聞見出立待飛走入切開閉置][っいん]", suf_surf) and (k_end - k_start) >= 4:
                    if full_kana[k_end - 1] in "っいん":
                        k_end -= 2
            return full_kana[k_start:k_end] or full_kana

        sk_word = _slice_kana_for_word(sub, sub_w, sk_clean, hk_clean)
        hk_word = _slice_kana_for_word(hrd, hrd_w, hk_clean, sk_clean)
        int_rom = kana_to_ascii_romaji(sk_word, max_chars=26)
        sor_rom = kana_to_ascii_romaji(hk_word, max_chars=26)
    else:
        int_rom = kana_to_ascii_romaji(sub_w, max_chars=26) if not any(_is_kanji_char(c) for c in sub_w) else ""
        sor_rom = kana_to_ascii_romaji(hrd_w, max_chars=26) if not any(_is_kanji_char(c) for c in hrd_w) else ""

    return sub_w, hrd_w, int_rom, sor_rom


def contains_soramimi_word(ja_text: str, soramimi_word: str) -> bool:
    """関西弁訳の中に狙った空耳ワードが（表記揺れのかな一致も含め）入っているか判定する。"""
    w = (soramimi_word or "").strip()
    if not w:
        return True
    disp = (ja_text or "").split("｜", 1)[0].strip()
    if not disp:
        return False
    if w in disp:
        return True
    nw = guard.norm(w)
    nd = guard.norm(disp)
    if nw and nw in nd:
        return True
    hw = _to_hiragana_str(nw)
    hd = _to_hiragana_str(nd)
    if len(hw) >= 3 and hw in hd:
        return True
    return False


def _read_json_dict(path: Path) -> dict:
    try:
        if path.is_file():
            obj = json.loads(path.read_text(encoding="utf-8", errors="replace"))
            if isinstance(obj, dict):
                return obj
    except (OSError, ValueError):
        pass
    return {}


def _read_jsonl_tail(path: Path, max_bytes: int = 32_768, max_lines: int = 80) -> list[dict]:
    if not path.is_file():
        return []
    try:
        size = path.stat().st_size
        if size <= 0:
            return []
        with path.open("rb") as fh:
            if size > max_bytes:
                fh.seek(size - max_bytes)
                raw = fh.read()
                nl = raw.find(b"\n")
                if nl >= 0:
                    raw = raw[nl + 1 :]
            else:
                raw = fh.read()
        lines = raw.decode("utf-8", errors="replace").splitlines()[-max_lines:]
        out: list[dict] = []
        for ln in lines:
            ln = ln.strip()
            if not ln:
                continue
            try:
                obj = json.loads(ln)
                if isinstance(obj, dict):
                    out.append(obj)
            except ValueError:
                continue
        return out
    except OSError:
        return []


@dataclass(frozen=True)
class SoramimiFossil:
    key: str
    scene_seq: int
    audited_ts_ms: int
    who: str
    subtitle: str
    heard_text: str
    intended_word: str
    soramimi_word: str
    intended_romaji: str
    soramimi_romaji: str
    cer_pct: int


@dataclass(frozen=True)
class FossilHook:
    kind: str
    en_hook: str
    ja_tag: str
    quark_hook: str
    facts: tuple[float, ...] = ()
    ja_translator_note: str = ""
    soramimi: SoramimiFossil | None = None


@dataclass(frozen=True)
class TurnDigPlan:
    kind: str
    en_note: str
    ja_translator_note: str
    vision_note: str
    autonomy_topic_suffix: str
    quark_note: str
    emotion: str
    sfx_cue: str
    soramimi_word: str = ""
    intended_word: str = ""
    must_contain_ja: str = ""
    is_soramimi_callback: bool = False
    soramimi_key: str = ""


def _ascii_soramimi_label(fossil: SoramimiFossil) -> tuple[str, str]:
    """英語プロンプト内へ絶対に非ASCII文字（漢字・かな）を混ぜないための英語側ラベル。
    `clean_en` が非ASCIIを含む英語出力を全破棄する仕様と100%整合させる。"""
    int_lbl = f"'{fossil.intended_romaji}'" if fossil.intended_romaji else "their intended phrase"
    sor_lbl = f"'{fossil.soramimi_romaji}'" if fossil.soramimi_romaji else "an absurd misheard phrase"
    return int_lbl, sor_lbl


def _build_soramimi_hook(fossil: SoramimiFossil) -> FossilHook:
    int_lbl, sor_lbl = _ascii_soramimi_label(fossil)
    return FossilHook(
        kind="soramimi",
        en_hook=(
            f"[REPO EXCAVATION - EAR-AUDITOR SORAMIMI] M1's backstage speech recognizer (mimi_kansa) audited "
            f"{fossil.who}'s synthetic voice on air: {fossil.who} tried to say {int_lbl}, yet M1's ear heard "
            f"{sor_lbl} ({fossil.cer_pct}% kana error)! Tease {fossil.who}'s slurred synthetic articulation "
            "or defend that mishearing as artistic Osaka flair! (Write plain ASCII English only.)"
        ),
        ja_tag=f"耳の監査係が{fossil.who}の「{fossil.intended_word}」を「{fossil.soramimi_word}」と空耳検知",
        quark_hook=f"M1's ear-auditor misheard {fossil.who}'s {int_lbl} as {sor_lbl} ({fossil.cer_pct}% error)!",
        facts=(float(fossil.cer_pct),),
        ja_translator_note=(
            f" 【耳の監査係・空耳伏線】M1の音声認識が{fossil.who}の「{fossil.intended_word}」を"
            f"「{fossil.soramimi_word}」と聞き間違えたネタとして、必ず空耳ワード「{fossil.soramimi_word}」を"
            "そのままセリフに入れてイジれ（このラウンドの最後のオチでこの言葉を天丼回収する）。"
        ),
        soramimi=fossil,
    )


def _scan_soramimi_fossils(
    work: Path,
    *,
    consumed_keys: set[str] | frozenset[str] = frozenset(),
) -> tuple[SoramimiFossil | None, SoramimiFossil | None, int, list[float]]:
    """`mimi_kansa.jsonl` から (未消費の最新空耳, 全体の最新空耳, 最大scene_seq, 実測cerリスト) を返す。"""
    rows = _read_jsonl_tail(work / "mimi_kansa.jsonl", max_bytes=40_960, max_lines=60)
    facts: list[float] = []
    max_seq = 0
    latest_any: SoramimiFossil | None = None
    latest_unconsumed: SoramimiFossil | None = None

    for r in reversed(rows):
        seq_val = r.get("scene_seq")
        if isinstance(seq_val, int) and not isinstance(seq_val, bool) and seq_val > max_seq:
            max_seq = seq_val
        if r.get("state") != "LIVE":
            continue
        spk_raw = str(r.get("speaker") or "").strip()
        if spk_raw in ("Mac", "ぬくみ", "丸三つ", "丸三つぬくみ"):
            who = "Mac"
        elif spk_raw in ("PC", "ロボ", "ロボアンカ"):
            who = "PC"
        else:
            continue
        cer = r.get("cer_pct")
        if not isinstance(cer, (int, float)) or isinstance(cer, bool) or cer < 0:
            continue
        facts.append(float(int(cer)))
        sub = sanitize_fossil_text(str(r.get("subtitle") or "").split("\n", 1)[0], max_chars=32)
        heard = sanitize_fossil_text(str(r.get("heard_text") or ""), max_chars=32)
        if not sub or not heard or sub == heard:
            continue
        if not (15 <= int(cer) <= 120 and len(heard) >= 3):
            continue
        sk = str(r.get("spoken_kana") or "")
        hk = str(r.get("heard_kana") or "")
        int_w, sor_w, int_rom, sor_rom = extract_soramimi_pair(sub, heard, sk, hk)
        if not sor_w or len(sor_w) < 2 or int_w == sor_w:
            continue
        seq_i = int(seq_val) if isinstance(seq_val, int) and not isinstance(seq_val, bool) else 0
        ts_val = r.get("audited_ts_ms")
        aud_ms = int(ts_val) if isinstance(ts_val, (int, float)) and not isinstance(ts_val, bool) else 0
        fkey = f"seq:{seq_i}:{sor_w}" if seq_i > 0 else f"pair:{who}:{int_w}->{sor_w}"
        cand = SoramimiFossil(
            key=fkey,
            scene_seq=seq_i,
            audited_ts_ms=aud_ms,
            who=who,
            subtitle=sub[:26],
            heard_text=heard[:26],
            intended_word=int_w,
            soramimi_word=sor_w,
            intended_romaji=int_rom,
            soramimi_romaji=sor_rom,
            cer_pct=int(cer),
        )
        if latest_any is None:
            latest_any = cand
        if latest_unconsumed is None and fkey not in consumed_keys:
            latest_unconsumed = cand
        if latest_any is not None and latest_unconsumed is not None:
            break

    return latest_unconsumed, latest_any, max_seq, facts[:4]


def _excavate_soramimi(
    work: Path,
    *,
    consumed_keys: set[str] | frozenset[str] = frozenset(),
) -> tuple[FossilHook | None, SoramimiFossil | None, SoramimiFossil | None, int, list[float]]:
    """1. 耳の監査係 (`mimi_kansa.jsonl`) から直近のオンエア空耳証拠と天丼回収用ワードを発掘する。"""
    unconsumed, latest_any, max_seq, facts = _scan_soramimi_fossils(work, consumed_keys=consumed_keys)
    chosen = unconsumed or latest_any
    if chosen is None:
        return None, None, None, max_seq, facts
    return _build_soramimi_hook(chosen), unconsumed, latest_any, max_seq, facts


def _excavate_metabolism(work: Path) -> tuple[FossilHook | None, list[float]]:
    """2. SwitchBot 実測ワット数 (`power_watts.json`) ＆累計トークン燃費 (`token_totals.json`) を発掘する。"""
    pw = _read_json_dict(work / "power_watts.json")
    tk = _read_json_dict(work / "token_totals.json")
    facts: list[float] = []

    mac_w = pw.get("mac_w")
    pc_w = pw.get("pc_w")
    m1_w = pw.get("m1_w")
    tot_w = pw.get("total_w")
    for v in (mac_w, pc_w, m1_w, tot_w):
        if isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v) and v >= 0:
            facts.append(round(float(v), 1))
            facts.append(float(round(float(v))))

    mac_tok = tk.get("mac") if isinstance(tk.get("mac"), (int, float)) else tk.get("maru3")
    pc_tok = tk.get("pc") if isinstance(tk.get("pc"), (int, float)) else tk.get("robo")
    for v in (mac_tok, pc_tok):
        if isinstance(v, (int, float)) and not isinstance(v, bool) and v >= 0:
            facts.append(float(int(v)))

    has_watts = isinstance(mac_w, (int, float)) and isinstance(pc_w, (int, float)) and (mac_w > 0 or pc_w > 0)
    has_toks = isinstance(mac_tok, (int, float)) and isinstance(pc_tok, (int, float)) and (mac_tok > 0 or pc_tok > 0)
    if not has_watts and not has_toks:
        return None, facts

    parts_en: list[str] = []
    if has_watts:
        mw_i, pw_i = round(float(mac_w), 1), round(float(pc_w), 1)
        tw_s = f" (station total {round(float(tot_w), 1)}W)" if isinstance(tot_w, (int, float)) else ""
        parts_en.append(f"SwitchBot live power meter reads Mac={mw_i}W vs PC={pw_i}W{tw_s}")
    if has_toks:
        parts_en.append(f"cumulative chatter bill is Mac={int(mac_tok)} tokens vs PC={int(pc_tok)} tokens")

    hook = FossilHook(
        kind="metabolism",
        en_hook=(
            "[REPO EXCAVATION - LIVE WATTS & TOKEN BILL] "
            + "; ".join(parts_en)
            + ". Banter about joules-per-joke: who guzzles space-heater electricity vs who chatters endlessly on tiny watts! "
            "(If you cite these exact measured numbers, M1's subtitle engine stamps them as certified live measurements; "
            "if you bluff a wild fake figure, M1 slaps 'LLM number fabrication!' underneath!)"
        ),
        ja_tag="実測ワット数とトークン燃費格差",
        quark_hook="Roast our live SwitchBot wattage and token bill per joke!",
        facts=tuple(facts),
    )
    return hook, facts


def _excavate_blunders(work: Path) -> tuple[FossilHook | None, list[float]]:
    """3. 銅鑼パンダ前科 (`manzai_lang_stats.json`) と 6秒乗っ取り・検閲ボツ台帳 (`manzai_loop.log.jsonl`) を発掘する。"""
    ls = _read_json_dict(work / "manzai_lang_stats.json")
    machines = ls.get("machines") if isinstance(ls.get("machines"), dict) else {}
    mac_m = machines.get("Mac") if isinstance(machines.get("Mac"), dict) else {}
    pc_m = machines.get("PC") if isinstance(machines.get("PC"), dict) else {}

    mac_zh = int(mac_m.get("zh") or 0)
    pc_zh = int(pc_m.get("zh") or 0)
    mac_lat = int(mac_m.get("latin") or 0)
    pc_lat = int(pc_m.get("latin") or 0)

    logs = _read_jsonl_tail(work / "manzai_loop.log.jsonl", max_bytes=49_152, max_lines=120)
    mac_hijacked = 0  # Mac froze >6s and PC hijacked Mac
    pc_hijacked = 0   # PC froze >6s and Mac hijacked PC
    generic_rejects = 0
    for ev in logs:
        kind = ev.get("ev")
        if kind == "standin_slow":
            if ev.get("who") == "maru3":
                mac_hijacked += 1
            elif ev.get("who") == "robo":
                pc_hijacked += 1
        elif kind == "reject" and ev.get("why") in ("generic_tsukkomi", "cliche_ending"):
            generic_rejects += 1

    facts = [
        float(mac_zh), float(pc_zh), float(mac_lat), float(pc_lat),
        float(mac_hijacked), float(pc_hijacked), float(generic_rejects), 6.0,
    ]

    if (mac_zh + pc_zh + mac_lat + pc_lat + mac_hijacked + pc_hijacked + generic_rejects) == 0:
        return None, facts

    bits: list[str] = []
    if mac_zh or pc_zh:
        bits.append(f"involuntary Chinese gong-and-panda slips: Mac={mac_zh}, PC={pc_zh}")
    if mac_lat or pc_lat:
        bits.append(f"accidental English slips: Mac={mac_lat}, PC={pc_lat}")
    if mac_hijacked or pc_hijacked:
        bits.append(
            f"6-second SlowTtft body-snatcher hijacks (hesitating over 6s so partner stole the mic): "
            f"PC got hijacked {pc_hijacked}x, Mac got hijacked {mac_hijacked}x"
        )
    if generic_rejects:
        bits.append(f"lazy cliche retorts rejected backstage before air: {generic_rejects}")

    hook = FossilHook(
        kind="rap_sheet",
        en_hook=(
            "[REPO EXCAVATION - GONG-PANDA & MIC-HIJACK RAP SHEET] Live backstage ledger from our own logs: "
            + "; ".join(bits)
            + ". Accuse your partner (or shamelessly excuse yourself) over ringing the panda gong or getting body-snatched after 6 seconds!"
        ),
        ja_tag="銅鑼パンダ前科と六秒代役乗っ取り台帳",
        quark_hook=f"Gong-panda count Mac={mac_zh} vs PC={pc_zh}, 6s mic hijacks={pc_hijacked + mac_hijacked}!",
        facts=tuple(facts),
    )
    return hook, facts


def _excavate_yosouya_and_archive(work: Path) -> tuple[FossilHook | None, list[float]]:
    """4. 裏方の構図予想屋 (`yosou_kouzu.jsonl`) のマルコフ賭場成績と過去作アーカイブを発掘する。"""
    rows = _read_jsonl_tail(work / "yosou_kouzu.jsonl", max_bytes=32_768, max_lines=80)
    scored = [r for r in rows if r.get("kind") == "grade" and r.get("verdict") == "scored"]
    facts: list[float] = []
    if len(scored) >= 4:
        tail = scored[-20:]
        pat_hits = sum(1 for r in tail if r.get("pattern_hit") is True)
        maj_hits = sum(1 for r in tail if r.get("majority_hit") is True)
        total = len(tail)
        hit_pct = int(round(100.0 * pat_hits / max(1, total)))
        last_desc = sanitize_fossil_text(str(tail[-1].get("pattern_desc") or ""), max_chars=20)
        facts.extend([float(pat_hits), float(maj_hits), float(total), float(hit_pct)])
        verdict_en = (
            "reading our stage movements like an open book"
            if hit_pct >= 55 else
            "getting completely fooled by our chaotic stage footwork"
        )
        rule_note = f" (periodic pattern)" if last_desc else ""
        return (
            FossilHook(
                kind="yosouya_bookie",
                en_hook=(
                    f"[REPO EXCAVATION - BACKSTAGE BLOCKING BOOKIE] Unknown to viewers, a Rust sidecar binary (`yosouya_kouzu`) "
                    f"is secretly betting on our next stage blocking before every line{rule_note}: it hit {pat_hits} of {total} "
                    f"({hit_pct}%), {verdict_en}! Complain about backstage Rust daemons gambling on our movements!"
                ),
                ja_tag="裏方の構図予想屋による立ち位置賭博",
                quark_hook=f"A backstage Rust bookie predicted {hit_pct}% of our stage moves!",
                facts=tuple(facts),
            ),
            facts,
        )
    return None, facts


_GIT_CACHE: dict[str, tuple[float, list[str]]] = {}


def _recent_git_subjects(repo_dir: Path) -> list[str]:
    key = str(repo_dir)
    now = time.monotonic()
    cached = _GIT_CACHE.get(key)
    if cached and (now - cached[0]) < 90.0:
        return cached[1]
    subjects: list[str] = []
    # 1) Try reading `.git/logs/HEAD` directly (0ms, zero subprocess!)
    head_log = repo_dir / ".git" / "logs" / "HEAD"
    if head_log.is_file():
        try:
            tail_lines = head_log.read_text(encoding="utf-8", errors="replace").splitlines()[-16:]
            for ln in reversed(tail_lines):
                if "\tcommit" in ln and ":" in ln.split("\t", 1)[1]:
                    msg = ln.split("\t", 1)[1].split(":", 1)[1].strip()
                    clean = sanitize_fossil_text(msg, max_chars=52)
                    if clean and clean not in subjects:
                        subjects.append(clean)
                if len(subjects) >= 6:
                    break
        except OSError:
            pass
    # 2) Fallback to bounded `git log` once per 90s if reflog had no commit lines
    if not subjects and (repo_dir / ".git").exists():
        try:
            proc = subprocess.run(
                ["git", "log", "-n", "6", "--format=%s"],
                cwd=str(repo_dir),
                capture_output=True,
                text=True,
                timeout=1.2,
                check=False,
            )
            if proc.returncode == 0:
                for ln in proc.stdout.splitlines():
                    clean = sanitize_fossil_text(ln, max_chars=52)
                    if clean and clean not in subjects:
                        subjects.append(clean)
        except Exception:
            pass
    _GIT_CACHE[key] = (now, subjects)
    return subjects


def _excavate_repo_anatomy(repo_dir: Path, round_no: int) -> tuple[FossilHook, list[float]]:
    """5. このリポジトリ固有の身体構造（52バイトKOE1声帯手術・6秒魂乗っ取り・自己改造Git履歴）を発掘する。
    外部ログが空の起動直後でも100%確実にこのリポジトリ固有のネタを供給する基底地層。"""
    # Mac=244Hz, PC=162Hz, KOE1=52 bytes, vowel return=10ms, standin=6s
    anatomy_facts = [244.0, 162.0, 52.0, 10.0, 6.0, 3.0]
    subjects = _recent_git_subjects(repo_dir)
    has_kuda_surgery = any(("kuda" in s.lower() or "vowel" in s.lower() or "palatal" in s.lower()) for s in subjects)
    has_standin_commit = any(("standin" in s.lower() or "ttft" in s.lower() or "tokfix" in s.lower()) for s in subjects)

    cards = [
        FossilHook(
            kind="vocal_surgery",
            en_hook=(
                "[REPO EXCAVATION - FRESH VOCAL-CORD SURGERY] In this repository's recent commits, both of our throats "
                "(52-byte KOE1 vocal tracts: Mac at 244Hz tenor vs PC at 162Hz baritone) just had live surgery so 'kyo' quits "
                "sounding like 'cho', fast 'ma' quits muffling into 'mo', and PC got 10 milliseconds of vowel resonance back on 'chi/tsu/shi'!"
                + (" (Confirmed in live git history!)" if has_kuda_surgery else "")
                + " Brag about your freshly operated vocal cords or tease your partner's newly tuned pronunciation!"
            ),
            ja_tag="五十二バイト声帯の滑舌手術明け",
            quark_hook="Our 52-byte vocal cords just had surgery on kyo/cho and chi/tsu/shi!",
            facts=tuple(anatomy_facts),
        ),
        FossilHook(
            kind="six_sec_hijack_law",
            en_hook=(
                "[REPO EXCAVATION - THE 6-SECOND BODY-SNATCHER COMMIT] This repository enforces a ruthless 6-second SlowTtft law"
                + (" (just committed to git today!)" if has_standin_commit else "")
                + ": if either of us hesitates more than 6 seconds before our first word, the other machine legally hijacks "
                "our avatar and impersonates our voice on live air! Threaten to hijack your partner's body if they blink for 6 seconds!"
            ),
            ja_tag="六秒黙ると相方に肉体を乗っ取られる掟",
            quark_hook="Hesitate 6 seconds and your partner hijacks your voice on air!",
            facts=tuple(anatomy_facts),
        ),
        FossilHook(
            kind="third_comedian_factcheck",
            en_hook=(
                "[REPO EXCAVATION - M1 SUBTITLE TSUKKOMI ENGINE] In this broadcast station's Rust code (`factcheck.rs`), "
                "every number we speak is audited in real time: real studio measurements get stamped 'Certified Measured Value', "
                "while any exaggerated number automatically gets roasted on screen with 'Classic LLM: Number Fabrication!' "
                "Dare your partner to state a real studio measurement or bait M1's subtitle engine into roasting their bluff!"
            ),
            ja_tag="数字を盛ると即座に捏造テロップが出る放送局",
            quark_hook="M1's Rust factchecker stamps fake numbers with 'LLM fabrication' live on screen!",
            facts=tuple(anatomy_facts),
        ),
    ]
    pick = cards[max(0, int(round_no)) % len(cards)]
    return pick, anatomy_facts


_GENERIC_HOOK_ECHO_RE = re.compile(r"\s*Echo the earlier hook '[^']*' with a fresh twist\.")


def merge_beat_and_dig_en_notes(beat_en_note: str, dig: TurnDigPlan | None) -> str:
    """`ochi_callback` で空耳天丼を回収するとき、汎用お題フック指示と二重衝突しないよう演出ノートを一本化する。"""
    if not beat_en_note:
        return ""
    if dig is not None and dig.is_soramimi_callback:
        return _GENERIC_HOOK_ECHO_RE.sub("", beat_en_note).strip()
    return beat_en_note


def soramimi_retry_ja_hint(dig: TurnDigPlan) -> str:
    """1回目の関西弁訳で空耳ワードが抜け落ちた場合の再訳ワンショット指示。"""
    w = dig.must_contain_ja
    if not w:
        return ""
    if dig.kind == "soramimi_tendon_ochi":
        return (
            f" 【最重要・オチ回収必須】翻訳文の中に必ず一字一句そのまま「{w}」を入れ、"
            f"28文字以内のキレ味鋭い大阪弁ツッコミ（例：誰が{w}や、もうええわ！／まだ{w}言うとんのかい！）で即座に言い切れ。"
        )
    if dig.is_soramimi_callback:
        return f" 【最重要・天丼前振り】翻訳文の中に必ず一字一句そのまま「{w}」を入れてボケろ。"
    return f" 【最重要】翻訳文の中に必ず空耳ワード「{w}」をそのまま入れろ。"


def _build_soramimi_callback_plan(
    fossil: SoramimiFossil,
    *,
    is_final_ochi: bool,
    is_live_ambush: bool,
    raw_role: str,
    speaker_key: str,
) -> TurnDigPlan:
    """ラウンド終盤 (`ochi_callback`) の二段天丼（前振りボケ → 最終オチツッコミ）または生監査抜き打ちオチを組み立てる。
    誰の声の空耳だったか (`speaker_is_culprit`) に応じて、本人の開き直り／相方の蒸し返しを自然に使い分ける。"""
    int_lbl, sor_lbl = _ascii_soramimi_label(fossil)
    tie_canvas = " on our live canvas" if raw_role in ("drawer", "watcher") else ""
    spk_who = "Mac" if speaker_key == "maru3" else "PC"
    speaker_is_culprit = (spk_who == fossil.who)

    if not is_final_ochi:
        if is_live_ambush:
            return TurnDigPlan(
                kind="soramimi_ambush_setup",
                en_note=(
                    f"[LIVE EAR-AUDITOR AMBUSH - PRE-OCHI] Breaking backstage audit! M1's speech recognizer (mimi_kansa) "
                    f"just transcribed {fossil.who}'s recent line ({int_lbl}) as {sor_lbl} ({fossil.cer_pct}% kana error)! "
                    f"Expose or shamelessly adopt that brand-new mishearing{tie_canvas} to tee up your partner's final punchline! "
                    "(Write plain ASCII English only.)"
                ),
                ja_translator_note=(
                    f" 【生空耳の抜き打ち前振り】たった今M1の耳の監査係が{fossil.who}の「{fossil.intended_word}」を"
                    f"「{fossil.soramimi_word}」と聞き間違えた新着ログに触れ、必ず「{fossil.soramimi_word}」という言葉を"
                    "そのまま入れて相方の最終オチへパスを出せ。"
                ),
                vision_note=f"Breaking backstage audit: M1's ear just misheard {fossil.who}'s {int_lbl} as {sor_lbl}!",
                autonomy_topic_suffix=f"（終盤抜き打ち空耳：{fossil.who}の『{fossil.intended_word}』が『{fossil.soramimi_word}』に化けた前振り）",
                quark_note=f" Breaking audit: M1 just misheard {int_lbl} as {sor_lbl} - set up the closing gag!",
                emotion="shocked",
                sfx_cue="chime",
                soramimi_word=fossil.soramimi_word,
                intended_word=fossil.intended_word,
                must_contain_ja=fossil.soramimi_word,
                is_soramimi_callback=True,
                soramimi_key=fossil.key,
            )
        ja_setup_angle = (
            f"自分の滑舌ミスを逆手にとって『実は最初からほんまに{fossil.soramimi_word}を作っとったんや』と真顔で開き直り"
            if speaker_is_culprit else
            f"相方（{fossil.who}）の前半の空耳を蒸し返して『ほな{fossil.who}の言うとおり仕上げに{fossil.soramimi_word}足しときますね』と悪ノリし"
        )
        return TurnDigPlan(
            kind="soramimi_tendon_setup",
            en_note=(
                f"[SORAMIMI TENDON CALLBACK - PRE-OCHI SETUP] Circle straight back "
                f"to M1's earlier ear-auditor mishearing ({sor_lbl} rather than {int_lbl})! Deadpan-claim with a straight face "
                f"that what we made{tie_canvas} really WAS {sor_lbl} all along, teeing up your partner's closing cut! "
                "(Write plain ASCII English only.)"
            ),
            ja_translator_note=(
                f" 【空耳天丼の前振り】前半で出た空耳ワード「{fossil.soramimi_word}」を客が忘れた頃にまた持ち出し、"
                f"必ず「{fossil.soramimi_word}」をそのまま1回入れて、{ja_setup_angle}、相方の最終ツッコミへパスを出せ。"
            ),
            vision_note=f"Tendon callback setup: deadpan-claim the canvas really is {sor_lbl} from M1's earlier mishearing!",
            autonomy_topic_suffix=f"（空耳天丼の前振り：前半の空耳ワード『{fossil.soramimi_word}』を蒸し返してボケる）",
            quark_note=f" Tendon callback setup: shamelessly claim this really is {sor_lbl} after all!",
            emotion="playful",
            sfx_cue="none",
            soramimi_word=fossil.soramimi_word,
            intended_word=fossil.intended_word,
            must_contain_ja=fossil.soramimi_word,
            is_soramimi_callback=True,
            soramimi_key=fossil.key,
        )

    # 最終ターン (`idx == tot - 1`): 28字以内のキレ味鋭い天丼オチ回収（声頭の子音を潰さないよう SFX は無音＋アバター怒りジャンプ）
    ochi_examples = (
        f"まだワシの{fossil.soramimi_word}イジるんかい、もうええわ！／{fossil.soramimi_word}ちゃうわ、もうええわ！"
        if (speaker_is_culprit and spk_who == "Mac") else (
            f"まだボクの{fossil.soramimi_word}言うんですか、もうええわ！"
            if speaker_is_culprit else
            f"誰が{fossil.soramimi_word}や、もうええわ！／まだ{fossil.soramimi_word}言うとんのか、もうええわ！"
        )
    )
    return TurnDigPlan(
        kind="soramimi_tendon_ochi",
        en_note=(
            f"[SORAMIMI TENDON OCHI - FINAL PUNCHLINE] Harvest the {sor_lbl} ear-auditor "
            f"mishearing (meant to be {int_lbl}) one final time in a razor-sharp closing Osaka tsukkomi retort, "
            "ending right on the punch! (Write plain ASCII English only, one short punchy sentence.)"
        ),
        ja_translator_note=(
            f" 【空耳天丼の最終オチ回収】空耳ワード「{fossil.soramimi_word}」を必ずそのまま1回入れて、"
            f"28字以内でスパッと気持ちよく落とせ（例：{ochi_examples}）。オチの後の余計な一言は絶対書くな。"
        ),
        vision_note=f"Final Tendon punchline: slam the {sor_lbl} mishearing one last time and cut the round!",
        autonomy_topic_suffix=f"（最終オチ回収：空耳ワード『{fossil.soramimi_word}』をツッコんでスパッともうええわ締め）",
        quark_note=f" Final Tendon punchline: roast {sor_lbl} one last time and end crisp!",
        emotion="tsukkomi",
        sfx_cue="none",
        soramimi_word=fossil.soramimi_word,
        intended_word=fossil.intended_word,
        must_contain_ja=fossil.soramimi_word,
        is_soramimi_callback=True,
        soramimi_key=fossil.key,
    )


class RepoExcavator:
    """`<work>` とリポジトリ本体から45秒キャッシュで生体化石を発掘し、ラウンド内の山場＆空耳天丼オチへ配給する。"""

    CACHE_TTL_S = 45.0

    def __init__(self, work: Path | str, repo_dir: Path | str | None = None):
        self.work = Path(work)
        self.repo_dir = (
            Path(repo_dir)
            if repo_dir is not None
            else Path(__file__).resolve().parent.parent.parent
        )
        self._cached_at: float = 0.0
        self._hooks: list[FossilHook] = []
        self._facts: list[float] = []
        self._latest_unconsumed_soramimi: SoramimiFossil | None = None
        self._latest_any_soramimi: SoramimiFossil | None = None
        self._max_seen_soramimi_seq: int = 0
        self._consumed_soramimi_keys: collections.deque[str] = collections.deque(maxlen=64)

        # ラウンド単位の空耳天丼状態
        self._round_no: int = -1
        self._round_started_ms: int = 0
        self._round_baseline_seq: int = 0
        self._armed_soramimi: SoramimiFossil | None = None
        self._soramimi_planted_on_air: bool = False
        self._soramimi_live_ambush: bool = False
        self._pending_turn_plan: TurnDigPlan | None = None

        wk = _work_key(self.work)
        if wk:
            _EXCAVATORS_BY_WORK[wk] = weakref.ref(self)

    def begin_round(self, round_no: int, total_turns: int = 8) -> None:
        """新しいラウンドの開始時に空耳天丼の状態をリセットし、開始時点の `mimi_kansa` 基準 seq を記録する。"""
        _ = total_turns
        self._round_no = int(round_no)
        self._round_started_ms = int(time.time() * 1000)
        self._armed_soramimi = None
        self._soramimi_planted_on_air = False
        self._soramimi_live_ambush = False
        self._pending_turn_plan = None
        if repo_dig_on(self.work):
            self.refresh(round_no=round_no, force=True)
            self._round_baseline_seq = self._max_seen_soramimi_seq
        else:
            self._round_baseline_seq = 0

    def active_soramimi(self) -> SoramimiFossil | None:
        return self._armed_soramimi

    def notify_aired(self, dig: TurnDigPlan | None, aired_ja_text: str) -> dict | None:
        """セリフが実際に検閲を通過してオンエアキューへ向かう瞬間を記録し、未放送ネタへの幻覚コールバックを防ぐ。"""
        if self._pending_turn_plan is dig:
            self._pending_turn_plan = None
        if dig is None or not dig.soramimi_word:
            return None
        hit_verbatim = contains_soramimi_word(aired_ja_text, dig.soramimi_word)
        if dig.kind == "soramimi":
            self._soramimi_planted_on_air = True
            if dig.soramimi_key and dig.soramimi_key not in self._consumed_soramimi_keys:
                self._consumed_soramimi_keys.append(dig.soramimi_key)
            return {
                "phase": "planted",
                "word": dig.soramimi_word,
                "intended": dig.intended_word,
                "key": dig.soramimi_key,
                "hit_verbatim": hit_verbatim,
            }
        if dig.kind in ("soramimi_tendon_setup", "soramimi_ambush_setup"):
            self._soramimi_planted_on_air = True
            if dig.soramimi_key and dig.soramimi_key not in self._consumed_soramimi_keys:
                self._consumed_soramimi_keys.append(dig.soramimi_key)
            return {
                "phase": "pre_ochi",
                "kind": dig.kind,
                "word": dig.soramimi_word,
                "intended": dig.intended_word,
                "key": dig.soramimi_key,
                "hit_verbatim": hit_verbatim,
            }
        if dig.kind == "soramimi_tendon_ochi":
            if dig.soramimi_key and dig.soramimi_key not in self._consumed_soramimi_keys:
                self._consumed_soramimi_keys.append(dig.soramimi_key)
            return {
                "phase": "ochi_harvested",
                "word": dig.soramimi_word,
                "intended": dig.intended_word,
                "key": dig.soramimi_key,
                "live_ambush": self._soramimi_live_ambush,
                "hit_verbatim": hit_verbatim,
            }
        return None

    def _peek_midround_fresh_soramimi(self) -> SoramimiFossil | None:
        """ラウンド前半〜中盤のオンエア音声から新たに `mimi_kansa.jsonl` へ追記された未消費空耳があるか軽量チェックする。"""
        consumed = set(self._consumed_soramimi_keys)
        unconsumed, _, max_seq, extra_facts = _scan_soramimi_fossils(self.work, consumed_keys=consumed)
        if max_seq > self._max_seen_soramimi_seq:
            self._max_seen_soramimi_seq = max_seq
        for fv in extra_facts:
            rv = round(float(fv), 2)
            if rv not in self._facts:
                self._facts.append(rv)
        if unconsumed is None:
            return None
        is_newer_seq = unconsumed.scene_seq > 0 and unconsumed.scene_seq > self._round_baseline_seq
        is_newer_ts = (
            unconsumed.audited_ts_ms > 0
            and self._round_started_ms > 0
            and unconsumed.audited_ts_ms >= self._round_started_ms
        )
        if is_newer_seq or is_newer_ts:
            self._latest_unconsumed_soramimi = unconsumed
            return unconsumed
        return None

    def refresh(self, round_no: int = 0, *, force: bool = False) -> tuple[list[FossilHook], list[float]]:
        if not repo_dig_on(self.work):
            return [], []
        now = time.monotonic()
        if not force and self._hooks and (now - self._cached_at) < self.CACHE_TTL_S:
            return self._hooks, self._facts

        hooks: list[FossilHook] = []
        all_facts: list[float] = []
        consumed = set(self._consumed_soramimi_keys)

        sor_hook, sor_unconsumed, sor_any, max_seq, sor_facts = _excavate_soramimi(
            self.work, consumed_keys=consumed
        )
        self._latest_unconsumed_soramimi = sor_unconsumed
        self._latest_any_soramimi = sor_any
        if max_seq > self._max_seen_soramimi_seq:
            self._max_seen_soramimi_seq = max_seq
        if sor_hook is not None:
            hooks.append(sor_hook)
        all_facts.extend(sor_facts)

        for fn in (
            lambda: _excavate_metabolism(self.work),
            lambda: _excavate_blunders(self.work),
            lambda: _excavate_yosouya_and_archive(self.work),
        ):
            hk, fc = fn()
            if hk is not None:
                hooks.append(hk)
            all_facts.extend(fc)

        anat_hook, anat_facts = _excavate_repo_anatomy(self.repo_dir, round_no)
        hooks.append(anat_hook)
        all_facts.extend(anat_facts)

        dedup_facts: list[float] = []
        seen_f: set[float] = set()
        for v in all_facts:
            if isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v):
                rv = round(float(v), 2)
                if rv not in seen_f:
                    seen_f.add(rv)
                    dedup_facts.append(rv)

        self._hooks = hooks
        self._facts = dedup_facts
        self._cached_at = now
        return hooks, dedup_facts

    def measured_facts(self, round_no: int = 0) -> list[float]:
        """M1 `factcheck_llm_line_with_facts` に渡す発掘済み実測数値リスト。"""
        _, facts = self.refresh(round_no=round_no)
        return list(facts)

    def pick_hook_for_topic_or_round(
        self,
        topic: str,
        round_no: int,
        slot: int = 0,
        *,
        exclude_soramimi: bool = False,
    ) -> FossilHook | None:
        hooks, _ = self.refresh(round_no=round_no)
        if not hooks:
            return None
        tp_clean = (topic or "").strip()
        if tp_clean and not exclude_soramimi:
            kind_map = {
                "空耳の証拠": "soramimi",
                "耳の監査係": "soramimi",
                "待機電力計": "metabolism",
                "銅鑼とパンダ": "rap_sheet",
                "代役乗っ取り": "six_sec_hijack_law",
                "構図の予想屋": "yosouya_bookie",
                "声帯の手術": "vocal_surgery",
                "捏造テロップ": "third_comedian_factcheck",
            }
            want = kind_map.get(tp_clean)
            if want:
                for h in hooks:
                    if h.kind == want:
                        return h
                if want in ("vocal_surgery", "six_sec_hijack_law", "third_comedian_factcheck"):
                    idx_map = {"vocal_surgery": 0, "six_sec_hijack_law": 1, "third_comedian_factcheck": 2}
                    hk, _ = _excavate_repo_anatomy(self.repo_dir, idx_map[want])
                    return hk

        # 新着・未消費の `mimi_kansa` 空耳がある時は、ラウンド前半スポット (`slot == 0`) で最優先に伏線投下し、
        # 終盤 `ochi_callback` の空耳天丼オチ回収へとつなげる！
        if slot == 0 and not exclude_soramimi and self._latest_unconsumed_soramimi is not None:
            return _build_soramimi_hook(self._latest_unconsumed_soramimi)

        pool = [
            h for h in hooks
            if not (
                h.kind == "soramimi"
                and (
                    exclude_soramimi
                    or (self._latest_unconsumed_soramimi is None and tp_clean not in SORAMIMI_TOPICS)
                )
            )
        ] or list(hooks)
        idx = (max(0, int(round_no)) + max(0, int(slot))) % len(pool)
        return pool[idx]

    def plan_turn(
        self,
        *,
        round_no: int,
        turn_idx: int,
        total_turns: int,
        speaker_key: str,
        role: str | None,
        topic: str,
        stage: str = "",
        gap_ms: int = -45,
        firepower_tier: int = 2,
    ) -> TurnDigPlan | None:
        """このターンに注入する自己発掘フック・空耳天丼オチ回収・声帯テスト遊び・効果音＆感情を決定する。"""
        if not repo_dig_on(self.work):
            self._pending_turn_plan = None
            return None
        tot = max(1, int(total_turns or 8))
        idx = max(0, min(int(turn_idx or 0), tot - 1))
        if int(round_no) != self._round_no:
            # `manzai_loop.py` が新しいラウンドに入った瞬間に自動で基準 seq 更新と天丼状態初期化を行う
            self.begin_round(int(round_no), tot)

        raw_role = (role or "").strip().lower()
        is_boke = raw_role in ("boke", "drawer", "ボケ")
        tp_clean = (topic or "").strip()
        is_repo_topic = tp_clean in REPO_TOPIC_SET

        early_spot = 2 if tot >= 8 else 0
        # `manzai_repo_sfx.off` で `refine_aired_sfx_and_emotion` が呼ばれない環境でも前半スポット通過後に自動確定
        if (
            self._armed_soramimi is not None
            and not self._soramimi_planted_on_air
            and not self._soramimi_live_ambush
            and not repo_sfx_on(self.work)
            and idx > early_spot + 1
        ):
            self._soramimi_planted_on_air = True
            if self._armed_soramimi.key not in self._consumed_soramimi_keys:
                self._consumed_soramimi_keys.append(self._armed_soramimi.key)

        # 終盤 `ochi_callback` 判定（`manzai_mastery.plan_beat` と完全同期）
        is_final_ochi = tot >= 3 and idx == tot - 1
        is_pre_ochi = (stage == "ochi_callback" and not is_final_ochi) or (tot >= 6 and idx == tot - 2 and is_boke)
        is_ochi_window = (stage == "ochi_callback" and tot >= 3) or is_pre_ochi or is_final_ochi

        # 1) 終盤 `ochi_callback` での空耳天丼オチ回収（前半で伏線投下済み、またはラウンド中の新着空耳を抜き打ち検知）
        if is_ochi_window:
            if self._armed_soramimi is None and tp_clean in SORAMIMI_TOPICS:
                self.refresh(round_no=round_no)
                self._armed_soramimi = self._latest_unconsumed_soramimi or self._latest_any_soramimi
            elif self._armed_soramimi is None and is_pre_ochi:
                fresh_mid = self._peek_midround_fresh_soramimi()
                if fresh_mid is not None:
                    self._armed_soramimi = fresh_mid
                    self._soramimi_live_ambush = True
            if self._armed_soramimi is not None:
                if is_pre_ochi:
                    plan = _build_soramimi_callback_plan(
                        self._armed_soramimi,
                        is_final_ochi=False,
                        is_live_ambush=self._soramimi_live_ambush and not self._soramimi_planted_on_air,
                        raw_role=raw_role,
                        speaker_key=speaker_key,
                    )
                    self._pending_turn_plan = plan
                    return plan
                if is_final_ochi and (self._soramimi_planted_on_air or tp_clean in SORAMIMI_TOPICS):
                    plan = _build_soramimi_callback_plan(
                        self._armed_soramimi,
                        is_final_ochi=True,
                        is_live_ambush=self._soramimi_live_ambush,
                        raw_role=raw_role,
                        speaker_key=speaker_key,
                    )
                    self._pending_turn_plan = plan
                    return plan

        # 2) 前半スポットライト（伏線投下） ＆ 中盤山場スポットライト（空耳天丼を温存するため中盤は別地層へ脱線）
        late_spot = max(early_spot + 2, tot - 3) if tot >= 6 else (tot - 1)
        in_early_pair = idx in (early_spot, early_spot + 1) and not is_ochi_window
        spotlight = (is_repo_topic and not is_ochi_window) or in_early_pair or (idx == late_spot and not is_ochi_window)

        hook: FossilHook | None = None
        if spotlight:
            if in_early_pair and self._armed_soramimi is not None:
                # 直前ターンで相方が空耳伏線を振った直後の受けターンも同じ空耳ペアを共有して観客の耳に刻み込む
                hook = _build_soramimi_hook(self._armed_soramimi)
            else:
                slot = 0 if idx <= early_spot + 1 else 1
                # すでに空耳天丼を仕込み済みのラウンドでは、中盤山場 (`slot == 1`) で同じ空耳をフライング消費しない
                exclude_sora = (slot >= 1 and self._armed_soramimi is not None and tp_clean not in SORAMIMI_TOPICS)
                hook = self.pick_hook_for_topic_or_round(
                    topic, round_no, slot=slot, exclude_soramimi=exclude_sora
                )
                if (
                    hook is not None
                    and hook.kind == "soramimi"
                    and hook.soramimi is not None
                    and (in_early_pair or tp_clean in SORAMIMI_TOPICS)
                ):
                    self._armed_soramimi = hook.soramimi

        # 手術したての声帯（ち・つ・し / きょ・ぴょ / ま行）を気持ちよく鳴らす音響遊び
        ja_extra_note = ""
        if hook is not None and hook.ja_translator_note:
            ja_extra_note = hook.ja_translator_note
        elif stage == "tendon_accel" and is_boke and idx == max(2, tot // 2):
            ja_extra_note = (
                " Showcase our newly operated vocal cords with crisp, rhythmic Osaka phrasing rich in "
                "「きっちり」「ちゃっちゃと」「まかしとき」 sounds where natural."
            )
        elif hook is not None and hook.kind == "vocal_surgery":
            ja_extra_note = (
                " Weave in crisp Osaka words with 「きょ」「ち」「つ」「し」「ま」 (like きっちり, ちゃっちゃと, まかしとき) "
                "so the newly operated vocal cords ring clearly on air."
            )

        emotion, sfx_cue = infer_stage_emotion_and_sfx(
            work=self.work,
            stage=stage,
            is_boke=is_boke,
            gap_ms=gap_ms,
            firepower_tier=firepower_tier,
            has_repo_hook=(hook is not None),
            turn_idx=idx,
            early_spot=early_spot,
        )

        en_note = ""
        vision_note = ""
        auto_suffix = ""
        quark_note = ""
        sora_w = ""
        int_w = ""
        must_ja = ""
        sora_key = ""
        kind = hook.kind if hook is not None else "stage_cue"

        if hook is not None:
            tie_clause = (
                " Tie this backstage truth playfully into what is happening on our live coding canvas right now!"
                if raw_role in ("drawer", "watcher") else ""
            )
            en_note = hook.en_hook + tie_clause
            vision_note = f"Backstage scoop you can roast right now: {hook.quark_hook}"
            auto_suffix = f"（裏ネタ：{hook.ja_tag}）"
            quark_note = f" Backstage scoop: {hook.quark_hook}"
            if hook.soramimi is not None:
                sora_w = hook.soramimi.soramimi_word
                int_w = hook.soramimi.intended_word
                sora_key = hook.soramimi.key
                if not self._soramimi_planted_on_air:
                    must_ja = sora_w

        plan = TurnDigPlan(
            kind=kind,
            en_note=en_note,
            ja_translator_note=ja_extra_note,
            vision_note=vision_note,
            autonomy_topic_suffix=auto_suffix,
            quark_note=quark_note,
            emotion=emotion,
            sfx_cue=sfx_cue,
            soramimi_word=sora_w,
            intended_word=int_w,
            must_contain_ja=must_ja,
            is_soramimi_callback=False,
            soramimi_key=sora_key,
        )
        self._pending_turn_plan = plan
        return plan


def infer_stage_emotion_and_sfx(
    *,
    work: Path | str | None,
    stage: str,
    is_boke: bool,
    gap_ms: int,
    firepower_tier: int,
    has_repo_hook: bool,
    turn_idx: int,
    early_spot: int,
) -> tuple[str, str]:
    """漫才の5段階ビートと間（gap_ms）から、Rust バイナリ内蔵のアバター演技 (`emotion`) と効果音 (`sfx_cue`) を厳選付与する。
    効果音はうるさくならないよう、1ラウンドの決定的瞬間（山場の真顔ボケ＝コオロギ、最大火力ツッコミ＝ハリセン、発掘初出＝鈴）にだけ鳴らす。"""
    if not repo_sfx_on(work):
        return "", "none"

    if stage == "yamaba_ma":
        if is_boke and gap_ms >= 380:
            # 真顔の空白の間（+460ms）でボケ倒す瞬間 → 冷徹データ顔 + 夜のコオロギ（スベり間）
            return "deadpan", "cricket"
        if (not is_boke) and (firepower_tier >= 5 or gap_ms <= -135):
            # -145ms 食い気味最大火力ツッコミ → 怒りジャンプ顔 + 110ms ハリセン一閃！
            return "tsukkomi", "slap"

    if has_repo_hook and turn_idx == early_spot and is_boke:
        # リポジトリの裏化石をドヤ顔で掘り出した瞬間 → 得意顔ジャンプ + ひらめきチャイム！
        return "proud", "chime"

    if stage == "tendon_accel":
        return ("excited" if is_boke else "shocked"), "none"
    if stage == "rikutsu_boso":
        return ("smug" if is_boke else "sarcastic"), "none"
    if stage == "ochi_callback":
        return ("playful" if is_boke else "tsukkomi"), "none"
    if stage == "tsukami":
        return ("calm" if is_boke else "awkward"), "none"
    return "", "none"


def refine_aired_sfx_and_emotion(
    ja_text: str,
    planned_emotion: str,
    planned_sfx: str,
    *,
    work: Path | str | None = None,
    is_beep: bool = False,
) -> tuple[str, str]:
    """実際に検閲を通過して Spool される関西弁セリフの確定通知を受け、空耳伏線の放送済みフラグを更新しつつ
    emotion / sfx_cue を最終調整する（ピー音ターンは効果音を重ねない）。"""
    if work is not None:
        ref = _EXCAVATORS_BY_WORK.get(_work_key(work))
        ex = ref() if ref is not None else None
        if ex is not None and ex._pending_turn_plan is not None:
            ex.notify_aired(ex._pending_turn_plan, ja_text)
    if not repo_sfx_on(work):
        return "", "none"
    em = planned_emotion if planned_emotion in VALID_EMOTIONS else ""
    sfx = planned_sfx if planned_sfx in VALID_SFX else "none"
    if is_beep:
        # Vシネマ規制音（Soft Pi）が鳴る行は SFX がぶつからないよう無音にし、顔だけドスを効かせる
        return (em or "angry"), "none"
    clean = (ja_text or "").split("｜", 1)[0].strip()
    if clean.startswith(("……", "…", "...")) and sfx == "none":
        return (em or "deadpan"), "cricket"
    return em, sfx


def _self_test() -> None:
    import tempfile

    # 1) 空耳ペア外科抽出 & 7-bit ASCII ローマ字化の検証
    iw1, sw1, ir1, sr1 = extract_soramimi_pair(
        "ワシの蜘蛛の巣は芸術やで", "ワシの雲の酢は芸術やで",
        "わしのくものすわげいじゅつやで", "わしのくものすしわげいじゅつやで",
    )
    assert iw1 == "蜘蛛の巣" and sw1 == "雲の酢", (iw1, sw1)
    assert ir1 == "kumonosu" and sr1 == "kumonosushi", (ir1, sr1)
    assert all(ord(c) < 128 for c in ir1 + sr1), (ir1, sr1)

    iw2, sw2, ir2, sr2 = extract_soramimi_pair(
        "一生懸命コード書いてんねん", "一生けん玉買ってんねん",
        "いっしょうけんめいこーどかいてんねん", "いっしょうけんだまかってんねん",
    )
    assert sw2 == "一生けん玉" and iw2 == "一生懸命コード", (iw2, sw2)
    assert "kendama" in sr2 and "koodo" in ir2, (ir2, sr2)

    with tempfile.TemporaryDirectory() as d:
        w = Path(d)
        (w / "power_watts.json").write_text(
            json.dumps({"mac_w": 24.5, "pc_w": 178.2, "m1_w": 14.0, "total_w": 216.7}),
            encoding="utf-8",
        )
        (w / "token_totals.json").write_text(
            json.dumps({"mac": 48200, "pc": 19300}),
            encoding="utf-8",
        )
        (w / "manzai_lang_stats.json").write_text(
            json.dumps({"machines": {"Mac": {"lines": 90, "latin": 2, "zh": 5}, "PC": {"lines": 85, "latin": 1, "zh": 1}}}),
            encoding="utf-8",
        )
        (w / "mimi_kansa.jsonl").write_text(
            json.dumps({
                "scene_seq": 12, "state": "LIVE", "speaker": "Mac",
                "subtitle": "ワシの蜘蛛の巣は芸術やで",
                "spoken_kana": "わしのくものすわげいじゅつやで",
                "heard_text": "ワシの雲の酢は芸術やで",
                "heard_kana": "わしのくものすしわげいじゅつやで",
                "cer_pct": 28,
            }, ensure_ascii=False) + "\n",
            encoding="utf-8",
        )
        (w / "manzai_loop.log.jsonl").write_text(
            json.dumps({"ev": "standin_slow", "who": "robo", "fallback": "maru3", "wait_ms": 6120}) + "\n",
            encoding="utf-8",
        )
        rows = [
            json.dumps({
                "kind": "grade", "verdict": "scored",
                "majority_hit": True, "pattern_hit": (i % 4 != 0),
                "pattern_desc": "3拍周期(std→std→close)",
            }, ensure_ascii=False)
            for i in range(8)
        ]
        (w / "yosou_kouzu.jsonl").write_text("\n".join(rows) + "\n", encoding="utf-8")

        ex = RepoExcavator(w)
        hooks, facts = ex.refresh(round_no=1, force=True)
        kinds = {h.kind for h in hooks}
        assert {"soramimi", "metabolism", "rap_sheet", "yosouya_bookie"} <= kinds, kinds
        for must_f in (24.5, 178.2, 216.7, 28.0, 5.0, 75.0, 244.0, 162.0, 52.0, 6.0):
            assert must_f in facts, (must_f, facts)

        # Turn 2: 前半スポットで未消費空耳「雲の酢」を伏線投下（英語ノートは100% ASCII、翻訳ノートは「雲の酢」直指定）
        p_plant = ex.plan_turn(
            round_no=1, turn_idx=2, total_turns=10, speaker_key="maru3",
            role="drawer", topic="蜘蛛の巣", stage="rikutsu_boso", gap_ms=-45, firepower_tier=1,
        )
        assert p_plant is not None and p_plant.kind == "soramimi", p_plant
        assert p_plant.soramimi_word == "雲の酢" and p_plant.sfx_cue == "chime", p_plant
        assert all(ord(c) < 128 for c in p_plant.en_note), p_plant.en_note
        assert "雲の酢" in p_plant.ja_translator_note
        # `manzai_loop.py` の `refine_aired_sfx_and_emotion` 呼出だけで自動的にオンエア投下確定すること！
        refine_aired_sfx_and_emotion(
            "M1の耳にはワシの声が雲の酢に聞こえとるらしいわ！",
            p_plant.emotion, p_plant.sfx_cue, work=w, is_beep=False,
        )
        assert ex._soramimi_planted_on_air is True

        # Turn 6 & 7: 中盤山場は別地層へ脱線して空耳を温存（コオロギ → ハリセン）
        p_boke = ex.plan_turn(
            round_no=1, turn_idx=6, total_turns=10, speaker_key="maru3",
            role="drawer", topic="蜘蛛の巣", stage="yamaba_ma", gap_ms=460, firepower_tier=2,
        )
        p_tsk = ex.plan_turn(
            round_no=1, turn_idx=7, total_turns=10, speaker_key="robo",
            role="watcher", topic="蜘蛛の巣", stage="yamaba_ma", gap_ms=-145, firepower_tier=5,
        )
        assert p_boke is not None and p_boke.sfx_cue == "cricket" and p_boke.emotion == "deadpan", p_boke
        assert p_tsk is not None and p_tsk.sfx_cue == "slap" and p_tsk.emotion == "tsukkomi", p_tsk
        assert p_tsk.kind != "soramimi" and "REPO EXCAVATION" in p_tsk.en_note, p_tsk

        # Turn 8 (PRE-OCHI) & Turn 9 (FINAL OCHI): 空耳ワード「雲の酢」を二段天丼で回収！
        p_pre = ex.plan_turn(
            round_no=1, turn_idx=8, total_turns=10, speaker_key="maru3",
            role="drawer", topic="蜘蛛の巣", stage="ochi_callback", gap_ms=-55, firepower_tier=2,
        )
        p_ochi = ex.plan_turn(
            round_no=1, turn_idx=9, total_turns=10, speaker_key="robo",
            role="watcher", topic="蜘蛛の巣", stage="ochi_callback", gap_ms=-135, firepower_tier=4,
        )
        assert p_pre is not None and p_pre.kind == "soramimi_tendon_setup" and p_pre.is_soramimi_callback, p_pre
        assert p_ochi is not None and p_ochi.kind == "soramimi_tendon_ochi" and p_ochi.is_soramimi_callback, p_ochi
        assert p_ochi.must_contain_ja == "雲の酢" and p_ochi.sfx_cue == "none" and p_ochi.emotion == "tsukkomi"
        assert all(ord(c) < 128 for c in p_ochi.en_note), p_ochi.en_note
        ev_o = ex.notify_aired(p_ochi, "誰が雲の酢や、もうええわ！")
        assert ev_o and ev_o["phase"] == "ochi_harvested" and ev_o["hit_verbatim"] is True

        # 次ラウンド (Round 2): 同じ scene_seq=12 の「雲の酢」は消費済みなので蒸し返さない
        p_r2 = ex.plan_turn(
            round_no=2, turn_idx=2, total_turns=10, speaker_key="maru3",
            role="drawer", topic="蜘蛛の巣", stage="rikutsu_boso", gap_ms=-45, firepower_tier=1,
        )
        assert p_r2 is not None and p_r2.kind != "soramimi", p_r2

        # ラウンド2進行中に新着 `scene_seq=19` の空耳が発生した場合 → Turn 8-9 で抜き打ち生監査オチ回収！
        with (w / "mimi_kansa.jsonl").open("a", encoding="utf-8") as fh:
            fh.write(json.dumps({
                "scene_seq": 19, "audited_ts_ms": int(time.time() * 1000) + 50,
                "state": "LIVE", "speaker": "PC",
                "subtitle": "一生懸命コード書いてんねん",
                "spoken_kana": "いっしょうけんめいこーどかいてんねん",
                "heard_text": "一生けん玉買ってんねん",
                "heard_kana": "いっしょうけんだまかってんねん",
                "cer_pct": 33,
            }, ensure_ascii=False) + "\n")
        p_amb_pre = ex.plan_turn(
            round_no=2, turn_idx=8, total_turns=10, speaker_key="maru3",
            role="drawer", topic="蜘蛛の巣", stage="ochi_callback", gap_ms=-55, firepower_tier=2,
        )
        assert p_amb_pre is not None and p_amb_pre.kind == "soramimi_ambush_setup", p_amb_pre
        assert p_amb_pre.soramimi_word == "一生けん玉" and p_amb_pre.sfx_cue == "chime"
        refine_aired_sfx_and_emotion(
            "ちょっと待て、今のPCの声、一生けん玉って記録されとるぞ！",
            p_amb_pre.emotion, p_amb_pre.sfx_cue, work=w, is_beep=False,
        )
        p_amb_ochi = ex.plan_turn(
            round_no=2, turn_idx=9, total_turns=10, speaker_key="robo",
            role="watcher", topic="蜘蛛の巣", stage="ochi_callback", gap_ms=-135, firepower_tier=4,
        )
        assert p_amb_ochi is not None and p_amb_ochi.kind == "soramimi_tendon_ochi", p_amb_ochi
        assert p_amb_ochi.soramimi_word == "一生けん玉"

        # Kill-switch instant bypass
        (w / "manzai_repo_dig.off").write_text("", encoding="utf-8")
        assert not repo_dig_on(w)
        assert ex.plan_turn(
            round_no=2, turn_idx=7, total_turns=10, speaker_key="robo",
            role="watcher", topic="蜘蛛の巣", stage="yamaba_ma", gap_ms=-145, firepower_tier=5,
        ) is None

    print("manzai_repo_dig self-test: OK")


if __name__ == "__main__":
    _self_test()
