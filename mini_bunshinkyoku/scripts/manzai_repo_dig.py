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
  4. 裏方の構図予想屋・マルコフ賭場 ＆ 立ち位置リズム崩しフェイント閉ループ (<work>/yosou_kouzu.jsonl -> <work>/stage.json):
     エアログだけを見て次の立ち位置（std/close/wide/swap）に賭けている裏方バイナリ `yosouya_kouzu` の的中率と読み筋
     （3拍周期・2手遷移など）を発掘。予想屋のパターン読みが当たりすぎている時（的中率55%以上または3連続的中）、
     情報遮断壁（予想屋は `stage.json` を読めない）を逆手にとって二人がオンエアで共謀し、`<work>/stage.json` のカメラ構図を
     封印予想の裏（例: `close` 読みの裏をかいて `wide` 引き → 次ターン `swap` 入れ替えの二段ジグザグ）へ実際に切り替え、
     採点台帳で `pattern_hit: false`（予想屋撃沈）が確認できたら終盤 `ochi_callback` で勝利報告＆オチ回収する！
  5. 自己改造 Git コミット＆52バイト KOE1 声帯手術カルテ (git log / src/kuda/):
     Mac(244Hz) と PC(162Hz) が共有する52バイト声道 `KOE1` の当日の声帯手術（「きょ」と「ちょ」の分離、「ま→も」鼻音化解消、
     「ち・つ・し」母音返還）や 6秒代打ルールなど、自分たちの身体改造コミットを発掘。
  6. M1 事実検証テロップ器官 (`factcheck.rs`) の覚醒 ＆ 字幕係を三人目のツッコミとして釣り出す三者漫才閉ループ (<work>/air_log.jsonl):
     発掘した全実測数値を `_collect_measured_facts()` に登録。さらに第1手で正確なアラビア数字の実測値を言って緑色の公証テロップ
     （『◯時◯分時点の実測値です』）を召喚し、第2手で相方が絶対に実測リストにない大ボラ数字（99999等）を吹いて橙色の捏造ツッコミ字幕
     （『LLMあるある、数値の捏造です』）をわざと釣り出し、`air_log.jsonl` の捏造検挙回数を終盤 `ochi_callback` で公証付き回収する！
  7. 眠っていたスタジオ効果音（ハリセン・コオロギ・鈴・ドラムロール・客席大爆笑）＆アバター身体演技の覚醒 + 手術したて声帯テスト遊び:
     既に Rust バイナリ内にある全5種の `sfx_cue` (`slap`/`cricket`/`chime`/`drumroll`/`laugh`) と `emotion` を劇的ピークへ結線し、
     さらに手術したての「ち・つ・し」「きょ・ぴょ」「ま行」が気持ちよく響く大阪オノマトペを翻訳ヒントに添える。
  8. 漫才師から総合舞台エンターテイナーへの拡張 (Full-Stage Entertainer Showmanship Engine):
     最後の休眠音響器官 `drumroll` (420ms スネアロール) ＆ `laugh` (400ms 客席歓声) と、`stage.rs` の舞台照明 (`theme`: kotatsu/cyber/ninkyo/breeze)・
     卓上小道具召喚 (`prop`: pudding/stove/oden/tea/watt)・カメラ構図 (`blocking`) をオンエア発話と同期駆動！
     3D描画エラーのヴォードヴィル救済 (`fumble_rescue`)・作品お披露目ドラムロール (`canvas_unveil`)・静止画面の叩き起こし (`wake_the_hall`)・
     時間帯＆視聴者おもてなし (`crowd_showtime`) から終盤カーテンコール (`entertainer_encore_*`) まで劇場丸ごと支配する。
  9. 出囃子・袖への退場演出 ＆ 24時間劇場の『回転ドア即再登場』メタ演芸 (Debayashi, Wing-Exit & Revolving-Door U-Turn):
     ラウンド幕開け (`turn_idx=0`) に出囃子スネアロール (`drumroll`) と全景クレーン (`wide`) で花道登場し、相方の受け (`turn_idx=1`) で
     センターマイク定位置 (`std`) へ滑らかにズームイン。終演オチ (`is_final_ochi`) と同時に卓上を片付け薄暮照明 (`breeze` + `wide`) へ引いて
     舞台袖へ退場するが、連続配信ですぐ次ラウンドが始まった時は実測経過秒数を検知し、『カッコつけて袖へ捌けたのに裏でお茶飲む暇もなく
     回転ドアみたいに秒でまた出てきた』出囃子Uターン漫才を発動する！

0秒ホットオフ:
  MANZAI_REPO_DIG=0 または <work>/manzai_repo_dig.off で即座に全機能を完全バイパス。
  MANZAI_YOSOU_FEINT=0 または <work>/manzai_yosou_feint.off で `stage.json` 立ち位置フェイントのみ即座に停止・原状回復。
  MANZAI_FACTCHECK_TRIO=0 または <work>/manzai_factcheck_trio.off で M1 字幕係釣り出し三者漫才のみ即座に停止。
  MANZAI_ENTERTAINER=0 または <work>/manzai_entertainer.off で総合舞台エンターテイナー演出のみ即座に停止・原状回復。
  MANZAI_DEBAYASHI=0 または <work>/manzai_debayashi.off で出囃子・退場・即再登場演出のみ即座に停止。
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
VALID_BLOCKINGS = ("std", "close", "wide", "swap")
VALID_THEMES = ("kotatsu", "cyber", "ninkyo", "breeze")
VALID_PROPS = ("none", "pudding", "stove", "oden", "tea", "watt")
VALID_STAGE_ACTING_MOODS = ("calm", "rage", "data", "sleepy", "hype")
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
    "照明と小道具",
    "客席とドラム",
    "出囃子と退場",
    "早着替え失敗",
)

REPO_TOPIC_SET = frozenset(REPO_NATIVE_TOPICS)
SORAMIMI_TOPICS = frozenset(("空耳の証拠", "耳の監査係"))
YOSOUYA_TOPIC = "構図の予想屋"
FACTCHECK_TOPIC = "捏造テロップ"
ENTERTAINER_TOPICS = frozenset(("照明と小道具", "客席とドラム"))
QUICK_CHANGE_TOPIC = "早着替え失敗"
DEBAYASHI_TOPICS = frozenset(("出囃子と退場", QUICK_CHANGE_TOPIC))
FEINT_EXP_PREFIX = "yosou_feint_"
ENTERTAINER_EXP_PREFIX = "ent_show_"
_MANAGED_STAGE_PREFIXES = (FEINT_EXP_PREFIX, ENTERTAINER_EXP_PREFIX)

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


def yosou_feint_on(work: Path | str | None = None) -> bool:
    """裏方の構図予想屋 (`yosouya_kouzu`) に対する `<work>/stage.json` 立ち位置フェイントが有効か。"""
    if not repo_dig_on(work):
        return False
    env = os.environ.get("MANZAI_YOSOU_FEINT", "1").strip().lower()
    if env in ("0", "off", "false", "no"):
        return False
    if work is not None and (Path(work) / "manzai_yosou_feint.off").exists():
        return False
    return True


def factcheck_trio_on(work: Path | str | None = None) -> bool:
    """M1 の `factcheck.rs` 字幕係を三人目のツッコミとして交互に釣り出す三者漫才閉ループが有効か。"""
    if not repo_dig_on(work):
        return False
    env = os.environ.get("MANZAI_FACTCHECK_TRIO", "1").strip().lower()
    if env in ("0", "off", "false", "no"):
        return False
    if work is not None and (Path(work) / "manzai_factcheck_trio.off").exists():
        return False
    return True


def entertainer_on(work: Path | str | None = None) -> bool:
    """照明・卓上小道具・ドラムロール＆客席歓声を駆使する総合舞台エンターテイナー演出が有効か。"""
    if not repo_dig_on(work):
        return False
    env = os.environ.get("MANZAI_ENTERTAINER", "1").strip().lower()
    if env in ("0", "off", "false", "no"):
        return False
    if work is not None and (Path(work) / "manzai_entertainer.off").exists():
        return False
    return True


def debayashi_on(work: Path | str | None = None) -> bool:
    """出囃子ドラムロール登場・終演退場クレーン・回転ドア即再登場演出が有効か。"""
    if not entertainer_on(work):
        return False
    env = os.environ.get("MANZAI_DEBAYASHI", "1").strip().lower()
    if env in ("0", "off", "false", "no"):
        return False
    if work is not None and (Path(work) / "manzai_debayashi.off").exists():
        return False
    return True


def visual_sync_on(work: Path | str | None = None) -> bool:
    """成果コンテンツの 4〜6秒クライマックス (`STAGE.pulse`) と漫才山場カメラ (`wide` 溜め → `close` ハリセン衝撃波)・間を噛み合わせる視覚×漫才シンクロが有効か。"""
    if not repo_dig_on(work):
        return False
    env = os.environ.get("MANZAI_VISUAL_SYNC", "1").strip().lower()
    if env in ("0", "off", "false", "no"):
        return False
    if work is not None and (Path(work) / "manzai_visual_sync.off").exists():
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


def _write_json_atomic(path: Path, payload: dict) -> bool:
    """M1 `load_stage_plan` が半端な JSON を絶対に見ないよう `.tmp` → `os.replace` でアトミック書込する。"""
    try:
        path.parent.mkdir(parents=True, exist_ok=True)
        tmp = path.with_name(f".{path.name}.{os.getpid()}.{time.time_ns()}.tmp")
        tmp.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        os.replace(tmp, path)
        return True
    except OSError:
        return False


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
class YosouyaBustFossil:
    """二人の立ち位置フェイント (`yosou_feint_*`) によって予想屋の読みが実際にハズれた採点証拠。"""
    key: str
    target_scene_seq: int
    target_scene_id: str
    exp_id: str
    actual: str
    pattern_pred: str
    pattern_hit: bool
    majority_pred: str
    majority_hit: bool
    pattern_rule: str
    pattern_desc: str


@dataclass(frozen=True)
class YosouyaLedgerSnapshot:
    """`yosou_kouzu.jsonl` から読み解いた予想屋の直近成績・封印済み次手予想・フェイント撃沈証拠。"""
    total: int = 0
    pat_hits: int = 0
    maj_hits: int = 0
    hit_pct: int = 0
    maj_hit_pct: int = 0
    hit_streak: int = 0
    is_overhitting: bool = False
    sealed_target_seq: int = 0
    sealed_pattern_pred: str = "std"
    sealed_majority_pred: str = "std"
    sealed_rule: str = ""
    sealed_desc: str = ""
    latest_bust: YosouyaBustFossil | None = None
    facts: tuple[float, ...] = ()


@dataclass(frozen=True)
class FactcheckCatchFossil:
    """`air_log.jsonl` に刻まれた M1 `factcheck.rs` による捏造テロップ検挙の実測証拠。"""
    key: str
    scene_seq: int
    who: str
    bluff_num_str: str
    paired_measured: bool = False


@dataclass(frozen=True)
class FactcheckLedgerSnapshot:
    """`<work>/air_log.jsonl` から集計した M1 字幕係の公証回数・捏造検挙回数・最新の検挙証拠。"""
    mac_meas: int = 0
    pc_meas: int = 0
    mac_fab: int = 0
    pc_fab: int = 0
    total_meas: int = 0
    total_fab: int = 0
    is_fab_hot: bool = False
    latest_fab: FactcheckCatchFossil | None = None
    facts: tuple[float, ...] = ()


@dataclass(frozen=True)
class EntertainerSnapshot:
    """`<work>` のライブ舞台テレメトリ（3Dキャンバス進行・崩れ・画面静止度・視聴者コメント待機・JST時間帯）診断。"""
    mode: str = ""
    event_key: str = ""
    has_urgent_cue: bool = False
    theme: str = "kotatsu"
    prop: str = "tea"
    prop_ja_kw: str = "お茶"
    blocking: str = "std"
    sfx_cue: str = "drumroll"
    emotion: str = "excited"
    fumble_who: str = ""
    browser_broken: bool = False
    piece_n: int = 0
    code_lines: int = 0
    line_target: int = 0
    progress_pct: int = 0
    avg_motion_pct: float = -1.0
    pending_comments: int = 0
    jst_hour: int = 12
    slot_en: str = "afternoon matinee"
    slot_ja: str = "昼席"
    facts: tuple[float, ...] = ()
    completed_title_ja: str = ""
    completed_turns: int = 0
    pulse_active: bool = False
    pulse_period_s: float = 0.0
    pulse_zone_ja: str = ""
    pulse_zone_en: str = ""
    arena_climax_kind: str = ""
    arena_winner_side: int = 0
    arena_bout: int = 0
    arena_p1_wins: int = 0
    arena_p2_wins: int = 0
    arena_deficit_hp: int = 0
    comment_target_to: str = "both"
    comment_snippet_ja: str = ""
    comment_is_topic_req: bool = False
    fumble_flavor: str = ""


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
    feint_blocking: str = ""
    feint_rule_ja: str = ""
    feint_round_no: int = 0
    feint_turn_idx: int = 0
    is_yosou_callback: bool = False
    yosou_bust_key: str = ""
    is_factcheck_callback: bool = False
    factcheck_catch_key: str = ""
    bait_measured_str: str = ""
    bait_bluff_num: int = 0
    ent_theme: str = ""
    ent_prop: str = ""
    ent_blocking: str = ""
    ent_cue_ja: str = ""
    ent_round_no: int = 0
    ent_turn_idx: int = 0
    ent_event_key: str = ""
    is_entertainer_callback: bool = False
    is_debayashi_settle: bool = False
    is_final_ochi_turn: bool = False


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


# ---------------------------------------------------------------------------
# 4. 裏方の構図予想屋 (`yosouya_kouzu`) 解析 ＆ 立ち位置リズム崩しフェイント閉ループ
# ---------------------------------------------------------------------------

_BLOCKING_LABELS: dict[str, tuple[str, str]] = {
    "close": ("close-up zoom", "寄りドアップ構図"),
    "wide": ("wide pull-back shot", "引き遠景構図"),
    "swap": ("side-swap stance", "立ち位置入れ替え構図"),
    "std": ("center-mic stance", "定位置構図"),
}

_RULE_LABELS: dict[str, tuple[str, str]] = {
    "period_2": ("2-beat cycle", "二拍周期"),
    "period_3": ("3-beat cycle", "三拍周期"),
    "period_4": ("4-beat cycle", "四拍周期"),
    "markov2": ("2-step transition read", "二手遷移読み"),
    "spk_trans": ("speaker-linked transition read", "話者連動読み"),
    "markov1": ("alternating transition read", "交互遷移読み"),
    "flat_lock": ("flat-lock read", "ベタ張り固定読み"),
    "majority_fallback": ("majority-betting read", "最多張り読み"),
    "warmup": ("opening warmup read", "序盤観測読み"),
}


def blocking_labels(blocking: str) -> tuple[str, str]:
    """`(7-bit ASCII 英語構図名, 日本語構図名)` を返す。"""
    return _BLOCKING_LABELS.get((blocking or "").strip().lower(), _BLOCKING_LABELS["std"])


def infer_rule_from_desc(pattern_rule: str, pattern_desc: str) -> str:
    r = (pattern_rule or "").strip().lower()
    if r in _RULE_LABELS:
        return r
    d = pattern_desc or ""
    if "2拍周期" in d:
        return "period_2"
    if "3拍周期" in d:
        return "period_3"
    if "4拍周期" in d:
        return "period_4"
    if "2手遷移" in d:
        return "markov2"
    if "話者連動" in d:
        return "spk_trans"
    if "交互遷移" in d:
        return "markov1"
    if "ベタ張り" in d:
        return "flat_lock"
    if "優勢" in d:
        return "majority_fallback"
    return "period_3" if "周期" in d else ""


def rule_labels(pattern_rule: str, pattern_desc: str = "") -> tuple[str, str]:
    """`pattern_desc` の非ASCII矢印 (`→`, `⇒`) を英語プロンプトへ一切漏らさず `(英語読み筋名, 日本語読み筋名)` へ変換する。"""
    key = infer_rule_from_desc(pattern_rule, pattern_desc)
    return _RULE_LABELS.get(key, ("periodic pattern read", "周期パターン読み"))


def _infer_pred_from_desc(raw_pred: str, pattern_desc: str, default: str = "std") -> str:
    p = (raw_pred or "").strip().lower()
    if p in VALID_BLOCKINGS:
        return p
    d = (pattern_desc or "").lower()
    matches = re.findall(r"\b(std|close|wide|swap)\b", d)
    if matches:
        return matches[-1]
    for tok in ("close", "wide", "swap", "std"):
        if tok in d:
            return tok
    return default if default in VALID_BLOCKINGS else "std"


def choose_feint_blocking(
    pattern_pred: str,
    majority_pred: str,
    *,
    last_feint: str = "",
    step: int = 0,
) -> str:
    """封印済みの `pattern_pred` と `majority_pred` の両方を同時にハズし、かつ直前のフェイント (`last_feint`) とも
    異なるカメラ構図を選ぶ（鳩の巣原理: 4構図 - 最大3除外 >= 1構図が常に存在し、ベタ張り `flat_lock` も周期化も防ぐ）。"""
    pat = (pattern_pred or "std").strip().lower()
    maj = (majority_pred or "std").strip().lower()
    prev = (last_feint or "").strip().lower()
    # 画面上でレンズ変化が劇的に見える `wide` (0.62x引き) / `close` (1.65x寄り) / `swap` (入れ替え) を優先ローテ
    order = ("wide", "close", "swap", "std") if (step % 2 == 0) else ("swap", "close", "wide", "std")
    for b in order:
        if b != pat and b != maj and b != prev:
            return b
    for b in order:
        if b != pat and b != maj:
            return b
    for b in order:
        if b != pat and b != prev:
            return b
    for b in order:
        if b != pat:
            return b
    return "wide"


def analyze_yosouya_ledger(
    work: Path,
    *,
    consumed_bust_keys: set[str] | frozenset[str] = frozenset(),
) -> YosouyaLedgerSnapshot:
    """`<work>/yosou_kouzu.jsonl` から予想屋の的中率・連勝ストリーク・次の封印予想・フェイント撃沈証拠を抽出する。"""
    rows = _read_jsonl_tail(work / "yosou_kouzu.jsonl", max_bytes=49_152, max_lines=100)
    if not rows:
        return YosouyaLedgerSnapshot()

    scored: list[dict] = []
    graded_ids: set[str] = set()
    predicts: list[dict] = []
    for r in rows:
        kd = r.get("kind")
        if kd == "grade":
            tid = str(r.get("target_scene_id") or "").strip()
            if tid:
                graded_ids.add(tid)
            if r.get("verdict") == "scored":
                scored.append(r)
        elif kd == "predict":
            predicts.append(r)

    tail = scored[-12:]
    total = len(tail)
    pat_hits = sum(1 for r in tail if r.get("pattern_hit") is True)
    maj_hits = sum(1 for r in tail if r.get("majority_hit") is True)
    hit_pct = int(round(100.0 * pat_hits / max(1, total))) if total > 0 else 0
    maj_hit_pct = int(round(100.0 * maj_hits / max(1, total))) if total > 0 else 0

    hit_streak = 0
    for r in reversed(scored):
        if r.get("pattern_hit") is True:
            hit_streak += 1
        else:
            break
    maj_streak = 0
    for r in reversed(scored):
        if r.get("majority_hit") is True:
            maj_streak += 1
        else:
            break

    is_overhitting = bool(
        total >= 4
        and (
            hit_pct >= 55
            or hit_streak >= 3
            or (total >= 6 and maj_hit_pct >= 75)
            or maj_streak >= 5
        )
    )

    # 未採点の最新封印予想（次のオンエア1発話に対する予想屋の賭け）を優先取得
    sealed_row: dict | None = None
    for p in reversed(predicts):
        tid = str(p.get("target_scene_id") or "").strip()
        if not tid or tid not in graded_ids:
            sealed_row = p
            break
    if sealed_row is None:
        sealed_row = predicts[-1] if predicts else (scored[-1] if scored else None)

    sealed_seq = 0
    sealed_pat = "std"
    sealed_maj = "std"
    sealed_rule = ""
    sealed_desc = ""
    if sealed_row is not None:
        sq = sealed_row.get("target_scene_seq")
        if isinstance(sq, int) and not isinstance(sq, bool) and sq > 0:
            sealed_seq = sq
        raw_desc = str(sealed_row.get("pattern_desc") or "")
        sealed_desc = sanitize_fossil_text(raw_desc, max_chars=24)
        sealed_rule = infer_rule_from_desc(str(sealed_row.get("pattern_rule") or ""), raw_desc)
        sealed_pat = _infer_pred_from_desc(str(sealed_row.get("pattern_pred") or ""), raw_desc, default="close" if "close" in raw_desc else "std")
        sealed_maj = _infer_pred_from_desc(str(sealed_row.get("majority_pred") or ""), "", default="std")

    latest_bust: YosouyaBustFossil | None = None
    for g in reversed(scored):
        eid = str(g.get("exp_id") or "").strip()
        if not eid.startswith(FEINT_EXP_PREFIX):
            continue
        if g.get("pattern_hit") is not False:
            continue
        sq_val = g.get("target_scene_seq")
        sq_i = int(sq_val) if isinstance(sq_val, int) and not isinstance(sq_val, bool) else 0
        tid = str(g.get("target_scene_id") or (f"sc_{sq_i:06d}" if sq_i > 0 else "")).strip()
        bkey = f"bust:{sq_i}:{eid}"
        if bkey in consumed_bust_keys:
            continue
        raw_g_desc = str(g.get("pattern_desc") or "")
        act_b = _infer_pred_from_desc(str(g.get("actual") or ""), "", default="wide")
        pat_b = _infer_pred_from_desc(str(g.get("pattern_pred") or ""), raw_g_desc, default="std")
        maj_b = _infer_pred_from_desc(str(g.get("majority_pred") or ""), "", default="std")
        g_rule = infer_rule_from_desc(str(g.get("pattern_rule") or ""), raw_g_desc)
        latest_bust = YosouyaBustFossil(
            key=bkey,
            target_scene_seq=sq_i,
            target_scene_id=tid,
            exp_id=eid,
            actual=act_b,
            pattern_pred=pat_b,
            pattern_hit=False,
            majority_pred=maj_b,
            majority_hit=bool(g.get("majority_hit") is True),
            pattern_rule=g_rule,
            pattern_desc=sanitize_fossil_text(raw_g_desc, max_chars=24),
        )
        break

    facts: list[float] = []
    if total > 0:
        facts.extend([
            float(pat_hits),
            float(maj_hits),
            float(total),
            float(hit_pct),
            float(maj_hit_pct),
            float(hit_streak),
        ])

    return YosouyaLedgerSnapshot(
        total=total,
        pat_hits=pat_hits,
        maj_hits=maj_hits,
        hit_pct=hit_pct,
        maj_hit_pct=maj_hit_pct,
        hit_streak=hit_streak,
        is_overhitting=is_overhitting,
        sealed_target_seq=sealed_seq,
        sealed_pattern_pred=sealed_pat,
        sealed_majority_pred=sealed_maj,
        sealed_rule=sealed_rule,
        sealed_desc=sealed_desc,
        latest_bust=latest_bust,
        facts=tuple(facts),
    )


def apply_stage_blocking_feint(
    work: Path,
    *,
    feint_blocking: str,
    round_no: int,
    turn_idx: int,
    rule_ja: str = "周期読み",
    fallback_origin: dict | None = None,
) -> tuple[str, dict]:
    """`deryou_kritik.py` が設定した既存の背景 (`theme`) やゲスト (`guest_name`/`gene`) を完全に温存したまま、
    `<work>/stage.json` の `blocking` と `exp_id` だけを予想屋の裏をかく構図へアトミックに差し替える。
    戻り値は `(書き込んだ exp_id, 退避した元の stage 設定辞書)`。"""
    if not yosou_feint_on(work):
        return "", {}
    blk = feint_blocking if feint_blocking in VALID_BLOCKINGS else "wide"
    stage_path = Path(work) / "stage.json"
    now_sec = int(time.time())
    cur = _read_json_dict(stage_path)

    cur_ts = cur.get("ts")
    cur_ttl = cur.get("ttl_sec")
    ts_i = int(cur_ts) if isinstance(cur_ts, (int, float)) and not isinstance(cur_ts, bool) else 0
    ttl_i = int(cur_ttl) if isinstance(cur_ttl, (int, float)) and not isinstance(cur_ttl, bool) else 2400
    ttl_i = max(300, min(7200, ttl_i))
    is_fresh = bool(cur) and (ts_i <= 0 or now_sec <= ts_i + ttl_i)
    cur_eid = str(cur.get("exp_id") or "")

    saved_origin: dict = {}
    if is_fresh and not cur_eid.startswith(_MANAGED_STAGE_PREFIXES):
        orig_b = str(cur.get("blocking") or "std").strip().lower()
        saved_origin = {
            "exp_id": cur_eid,
            "stance": str(cur.get("stance") or "hold"),
            "move_desc": str(cur.get("move_desc") or ""),
            "blocking": orig_b if orig_b in VALID_BLOCKINGS else "std",
            "theme": str(cur.get("theme") or ""),
            "prop": str(cur.get("prop") or ""),
            "mood": str(cur.get("mood") or ""),
            "accent_line": int(cur.get("accent_line") or 0) if isinstance(cur.get("accent_line"), (int, float)) else 0,
            "accent_blocking": str(cur.get("accent_blocking") or ""),
            "ttl_sec": ttl_i,
        }

    base = dict(cur) if is_fresh else {}
    fb = fallback_origin or {}
    keep_theme = str(fb.get("theme", "") if (cur_eid.startswith(ENTERTAINER_EXP_PREFIX) and fb) else base.get("theme") or "")
    keep_prop = str(fb.get("prop", "") if (cur_eid.startswith(ENTERTAINER_EXP_PREFIX) and fb) else base.get("prop") or "")
    keep_mood = str(fb.get("mood", "") if (cur_eid.startswith(ENTERTAINER_EXP_PREFIX) and fb) else base.get("mood") or "")
    exp_id = f"{FEINT_EXP_PREFIX}r{max(0, int(round_no))}_t{max(0, int(turn_idx))}_{blk}"
    plan = {
        "schema_version": 1,
        "exp_id": exp_id,
        "stance": "break",
        "move_desc": f"予想屋裏かき({rule_ja}⇒{blk})"[:48],
        "ts": now_sec,
        "ttl_sec": 360,
        "row": int(base.get("row") or 0) if isinstance(base.get("row"), (int, float)) else 0,
        "kritik_id": str(base.get("kritik_id") or ""),
        "theme": keep_theme,
        "blocking": blk,
        "accent_line": 0,
        "accent_blocking": "",
        "mood": keep_mood,
        "prop": keep_prop,
        "guest_name": str(base.get("guest_name") or ""),
        "gene": str(base.get("gene") or ""),
    }
    ok = _write_json_atomic(stage_path, plan)
    return (exp_id if ok else ""), saved_origin


def stage_acting_mood(mood_or_emotion: str) -> str:
    """`TurnDigPlan.emotion` 等の感情名を M1 `src/stage.rs` `ActingMood::from_tag` が物理描画する5タグ
    (`rage`=額メガネ飛び上がり, `sleepy`=ZZZ沈み込み, `data`=シアンレーザー計測バイザー, `hype`=歓喜ジャンプ, `calm`=平常) へ変換する。"""
    t = (mood_or_emotion or "").strip().lower()
    if not t:
        return ""
    if t in ("rage", "beep", "angry", "tsukkomi"):
        return "rage"
    if t in ("sleepy", "sink", "tired", "sigh"):
        return "sleepy"
    if t in ("data", "cold", "deadpan", "analytical", "sarcastic"):
        return "data"
    if t in ("hype", "jump", "excited", "happy", "proud", "playful", "shocked", "smug"):
        return "hype"
    if t in ("calm", "awkward"):
        return "calm"
    return ""


def peek_backstage_guest_name(work: Path) -> str:
    """`<work>/stage.json` で出番待ちしている舞台裏ゲスト名 (`guest_name`) を非破壊で読み取る。"""
    cur = _read_json_dict(Path(work) / "stage.json")
    if not cur:
        return ""
    raw_g = str(cur.get("guest_name") or "").strip()
    if not raw_g:
        return ""
    return sanitize_fossil_text(raw_g, max_chars=16)


def apply_entertainer_stage_cue(
    work: Path,
    *,
    theme: str,
    prop: str,
    blocking: str,
    mood: str = "",
    round_no: int,
    turn_idx: int,
    cue_ja: str = "舞台演出",
) -> tuple[str, dict]:
    """`deryou_kritik.py` の `guest_name`/`gene`/`row`/`kritik_id` を完全に温存したまま、
    `<work>/stage.json` の照明 (`theme`)・卓上小道具 (`prop`)・カメラ構図 (`blocking`)・演技物理 (`mood`) をショーマン演出へ切り替える。"""
    if not entertainer_on(work):
        return "", {}
    thm = theme if theme in VALID_THEMES else "kotatsu"
    prp = prop if prop in VALID_PROPS else "none"
    blk = blocking if blocking in VALID_BLOCKINGS else "std"
    stage_path = Path(work) / "stage.json"
    now_sec = int(time.time())
    cur = _read_json_dict(stage_path)

    cur_ts = cur.get("ts")
    cur_ttl = cur.get("ttl_sec")
    ts_i = int(cur_ts) if isinstance(cur_ts, (int, float)) and not isinstance(cur_ts, bool) else 0
    ttl_i = int(cur_ttl) if isinstance(cur_ttl, (int, float)) and not isinstance(cur_ttl, bool) else 2400
    ttl_i = max(300, min(7200, ttl_i))
    is_fresh = bool(cur) and (ts_i <= 0 or now_sec <= ts_i + ttl_i)

    saved_origin: dict = {}
    if is_fresh and not str(cur.get("exp_id") or "").startswith(_MANAGED_STAGE_PREFIXES):
        orig_b = str(cur.get("blocking") or "std").strip().lower()
        saved_origin = {
            "exp_id": str(cur.get("exp_id") or ""),
            "stance": str(cur.get("stance") or "hold"),
            "move_desc": str(cur.get("move_desc") or ""),
            "blocking": orig_b if orig_b in VALID_BLOCKINGS else "std",
            "theme": str(cur.get("theme") or ""),
            "prop": str(cur.get("prop") or ""),
            "mood": str(cur.get("mood") or ""),
            "accent_line": int(cur.get("accent_line") or 0) if isinstance(cur.get("accent_line"), (int, float)) else 0,
            "accent_blocking": str(cur.get("accent_blocking") or ""),
            "ttl_sec": ttl_i,
        }

    base = dict(cur) if is_fresh else {}
    norm_mood = stage_acting_mood(mood) or stage_acting_mood(str(base.get("mood") or ""))
    exp_id = f"{ENTERTAINER_EXP_PREFIX}r{max(0, int(round_no))}_t{max(0, int(turn_idx))}_{thm}_{prp}_{blk}"
    plan = {
        "schema_version": 1,
        "exp_id": exp_id,
        "stance": "show",
        "move_desc": f"総合舞台({cue_ja}⇒{thm}/{prp}/{blk})"[:48],
        "ts": now_sec,
        "ttl_sec": 360,
        "row": int(base.get("row") or 0) if isinstance(base.get("row"), (int, float)) else 0,
        "kritik_id": str(base.get("kritik_id") or ""),
        "theme": thm,
        "blocking": blk,
        "accent_line": 0,
        "accent_blocking": "",
        "mood": str(norm_mood or mood or base.get("mood") or ""),
        "prop": "" if prp == "none" else prp,
        "guest_name": str(base.get("guest_name") or ""),
        "gene": str(base.get("gene") or ""),
    }
    ok = _write_json_atomic(stage_path, plan)
    return (exp_id if ok else ""), saved_origin


def release_stage_blocking_feint(work: Path, saved_origin: dict | None = None) -> bool:
    """フェイントまたは総合舞台ショー演出完了後（およびホットオフ時）、`<work>/stage.json` がまだ
    `yosou_feint_*` / `ent_show_*` の時だけ元の `theme`/`prop`/`mood`/`blocking` へ原状回復する。
    `deryou_kritik.py` が新しい `exp_r...` を上書きしていた場合は一切触らない。"""
    stage_path = Path(work) / "stage.json"
    cur = _read_json_dict(stage_path)
    cur_eid = str(cur.get("exp_id") or "")
    if not cur or not cur_eid.startswith(_MANAGED_STAGE_PREFIXES):
        return False
    orig = saved_origin or {}
    rest_blk = str(orig.get("blocking") or "std").strip().lower()
    if rest_blk not in VALID_BLOCKINGS:
        rest_blk = "std"
    now_sec = int(time.time())
    restored = dict(cur)
    restored["exp_id"] = str(orig.get("exp_id") or "")
    restored["stance"] = str(orig.get("stance") or "hold")
    restored["move_desc"] = str(orig.get("move_desc") or f"構図={rest_blk}(hold)")
    restored["ts"] = now_sec
    restored["ttl_sec"] = max(300, min(7200, int(orig.get("ttl_sec") or 360)))
    restored["blocking"] = rest_blk
    restored["accent_line"] = int(orig.get("accent_line") or 0)
    restored["accent_blocking"] = str(orig.get("accent_blocking") or "")
    if "theme" in orig or cur_eid.startswith(ENTERTAINER_EXP_PREFIX):
        restored["theme"] = str(orig.get("theme") or "")
    if "prop" in orig or cur_eid.startswith(ENTERTAINER_EXP_PREFIX):
        restored["prop"] = str(orig.get("prop") or "")
    if "mood" in orig or cur_eid.startswith(ENTERTAINER_EXP_PREFIX):
        restored["mood"] = str(orig.get("mood") or "")
    return _write_json_atomic(stage_path, restored)


def _excavate_yosouya_and_archive(
    work: Path,
    *,
    consumed_bust_keys: set[str] | frozenset[str] = frozenset(),
) -> tuple[FossilHook | None, YosouyaLedgerSnapshot, list[float]]:
    """4. 裏方の構図予想屋 (`yosou_kouzu.jsonl`) のマルコフ賭場成績・封印予想・撃沈証拠を発掘する。"""
    snap = analyze_yosouya_ledger(work, consumed_bust_keys=consumed_bust_keys)
    facts = list(snap.facts)
    if snap.total >= 4:
        rule_en, rule_ja = rule_labels(snap.sealed_rule, snap.sealed_desc)
        pat_en, pat_ja = blocking_labels(snap.sealed_pattern_pred)
        verdict_en = (
            f"reading our stage footwork like an open book via a {rule_en} and currently betting on {pat_en}"
            if snap.is_overhitting else
            "getting completely fooled by our unpredictable stage footwork"
        )
        ja_note = (
            f" 【裏方の構図予想屋】エアログだけを見て次の構図に賭けている裏方バイナリ（yosouya_kouzu）が、"
            f"{rule_ja}で直近{snap.total}本中{snap.pat_hits}本（{snap.hit_pct}%）も当てて次は「{pat_ja}」に張っている事実をイジれ。"
            if snap.is_overhitting else ""
        )
        return (
            FossilHook(
                kind="yosouya_bookie",
                en_hook=(
                    f"[REPO EXCAVATION - BACKSTAGE BLOCKING BOOKIE] Unknown to viewers, a Rust sidecar binary (yosouya_kouzu) "
                    f"is secretly betting on our next stage blocking before every line: it hit {snap.pat_hits} of {snap.total} "
                    f"({snap.hit_pct}%), {verdict_en}! Complain about backstage Rust daemons gambling on our movements!"
                ),
                ja_tag=f"裏方の構図予想屋（{rule_ja}・的中率{snap.hit_pct}%）",
                quark_hook=f"A backstage Rust bookie predicted {snap.hit_pct}% of our stage moves with a {rule_en}!",
                facts=tuple(facts),
                ja_translator_note=ja_note,
            ),
            snap,
            facts,
        )
    return None, snap, facts


def _build_yosouya_feint_plan(
    snap: YosouyaLedgerSnapshot,
    *,
    feint_blocking: str,
    prev_feint_blocking: str,
    is_followup_zigzag: bool,
    round_no: int,
    turn_idx: int,
    raw_role: str,
) -> TurnDigPlan:
    """予想屋が当たりすぎている時、二人がオンエアで共謀して立ち位置リズム（カメラ構図）をわざと崩す二段フェイント計画。"""
    rule_en, rule_ja = rule_labels(snap.sealed_rule, snap.sealed_desc)
    pat_en, pat_ja = blocking_labels(snap.sealed_pattern_pred)
    feint_en, feint_ja = blocking_labels(feint_blocking)
    tie_canvas = " while coding our live canvas" if raw_role in ("drawer", "watcher") else ""
    streak_note_en = f" ({snap.hit_streak} hits in a row!)" if snap.hit_streak >= 3 else ""
    streak_note_ja = f"（{snap.hit_streak}連勝中！）" if snap.hit_streak >= 3 else ""
    hit_summary_en = (
        f"{snap.hit_pct}% ({snap.pat_hits} of {snap.total}){streak_note_en}"
        if snap.total > 0 else "our rhythm"
    )
    hit_summary_ja = (
        f"的中率{snap.hit_pct}%{streak_note_ja}"
        if snap.total > 0 else "ワシらの立ち位置リズム"
    )

    if not is_followup_zigzag:
        return TurnDigPlan(
            kind="yosouya_feint_plant",
            en_note=(
                f"[ANTI-BOOKIE RHYTHM FEINT - BREAK THE {rule_en.upper()}] Backstage Rust predictor (yosouya_kouzu) "
                f"nailed {hit_summary_en} of our stage moves using a {rule_en} and just sealed a bet on {pat_en}! "
                f"Conspire with your partner on live air{tie_canvas} to deliberately break our blocking rhythm "
                f"and swerve into a {feint_en} right now so the backstage bookie goes bust! (Write plain ASCII English only.)"
            ),
            ja_translator_note=(
                f" 【予想屋翻弄・立ち位置フェイント発動】裏方の構図予想屋が「{rule_ja}」で{hit_summary_ja}と当てすぎて、"
                f"次も「{pat_ja}」に張っとるのをバラし、『ほな今わざと立ち位置リズム崩して{feint_ja}へ飛んで予想屋ハズさせたろ！』"
                "と相方に悪巧みを持ちかけろ（実際に今このセリフでカメラがそちらへ動く）。"
            ),
            vision_note=(
                f"Anti-bookie feint! Backstage yosouya_kouzu bet on {pat_en} via {rule_en}; "
                f"we just yanked the studio camera to {feint_en} to wreck its streak!"
            ),
            autonomy_topic_suffix=f"（予想屋裏かき：{rule_ja}で{pat_ja}読みの裏をかいてわざと{feint_ja}へフェイント）",
            quark_note=f" Anti-bookie feint: backstage predictor bet {pat_en} ({rule_en}), so we swerved to {feint_en}!",
            emotion="smug",
            sfx_cue="chime",
            feint_blocking=feint_blocking,
            feint_rule_ja=rule_ja,
            feint_round_no=round_no,
            feint_turn_idx=turn_idx,
        )

    prev_en, prev_ja = blocking_labels(prev_feint_blocking or "wide")
    return TurnDigPlan(
        kind="yosouya_feint_zigzag",
        en_note=(
            f"[ANTI-BOOKIE ZIG-ZAG FOLLOW-UP] Your partner just yanked our stage blocking to {prev_en} "
            f"to shatter yosouya_kouzu's {rule_en}! Keep the backstage bookie dizzy by zig-zagging straight into "
            f"a {feint_en} right now, teasing how scrambled his Markov ledger must be! (Write plain ASCII English only.)"
        ),
        ja_translator_note=(
            f" 【二段ジグザグ追い打ちフェイント】相方が「{prev_ja}」へ急ハンドルを切ったのに乗っかって、"
            f"こっちはさらに逆の「{feint_ja}」へ揺さぶりをかけ、『これで{rule_ja}の計算ガタガタや、裏で予想屋が目ぇ回しとるぞ！』"
            "と共犯ノリでツッコみつつ翻弄しろ。"
        ),
        vision_note=f"Second zig-zag feint: swerving from {prev_en} into {feint_en} so the backstage bookie loses the beat!",
        autonomy_topic_suffix=f"（二段フェイント追い打ち：{prev_ja}からさらに{feint_ja}へ揺さぶって{rule_ja}を粉砕）",
        quark_note=f" Zig-zag feint two: jumping from {prev_en} to {feint_en} to scramble the backstage bookie!",
        emotion="playful",
        sfx_cue="none",
        feint_blocking=feint_blocking,
        feint_rule_ja=rule_ja,
        feint_round_no=round_no,
        feint_turn_idx=turn_idx,
    )


def _build_yosouya_callback_plan(
    snap: YosouyaLedgerSnapshot,
    bust: YosouyaBustFossil | None,
    *,
    is_final_ochi: bool,
    closing_feint_blocking: str,
    round_no: int,
    turn_idx: int,
    raw_role: str,
) -> TurnDigPlan:
    """終盤 `ochi_callback` で予想屋の採点台帳 (`pattern_hit: false` 撃沈確認) を回収して勝ち誇るか、
    まだ採点前なら最後のダメ押しフェイントで締める二段オチ計画。"""
    tie_canvas = " on our live stream" if raw_role in ("drawer", "watcher") else ""

    if bust is not None:
        rule_en, rule_ja = rule_labels(bust.pattern_rule, bust.pattern_desc)
        pat_en, pat_ja = blocking_labels(bust.pattern_pred)
        act_en, act_ja = blocking_labels(bust.actual)
        double_bust_en = (
            " Both its cycle predictor AND majority predictor whiffed simultaneously!"
            if not bust.majority_hit else ""
        )
        double_bust_ja = "周期読み屋も最多張り屋もダブル大ハズレで" if not bust.majority_hit else "周期読みが見事に大ハズレで"

        if not is_final_ochi:
            return TurnDigPlan(
                kind="yosouya_bust_setup",
                en_note=(
                    f"[ANTI-BOOKIE VICTORY CHECK - PRE-OCHI SETUP] Fresh grade in yosou_kouzu.jsonl! "
                    f"Our off-beat stage feint worked{tie_canvas}: backstage bookie bet on {pat_en} ({rule_en}), "
                    f"we jumped to {act_en}, and its official score just came back MISS!{double_bust_en} "
                    "Gloat shamelessly to tee up your partner's closing punchline! (Write plain ASCII English only.)"
                ),
                ja_translator_note=(
                    f" 【予想屋撃沈の実測確認・前振り】裏の採点台帳（yosou_kouzu）に結果が出て、"
                    f"予想屋の「{pat_ja}」読み（{rule_ja}）をワシらの「{act_ja}」フェイントが裏切って"
                    f"{double_bust_ja}撃沈したことをドヤ顔で報告し、相方の最終ツッコミへパスを出せ。"
                ),
                vision_note=f"Bookie busted! yosouya_kouzu bet {pat_en} ({rule_en}), we pulled {act_en}, graded MISS!",
                autonomy_topic_suffix=f"（予想屋撃沈確認：{pat_ja}読みを{act_ja}フェイントで{double_bust_ja}粉砕した前振り）",
                quark_note=f" Victory check: backstage bookie bet {pat_en}, we went {act_en}, official grade is MISS!",
                emotion="proud",
                sfx_cue="chime",
                is_yosou_callback=True,
                yosou_bust_key=bust.key,
            )

        return TurnDigPlan(
            kind="yosouya_bust_ochi",
            en_note=(
                f"[ANTI-BOOKIE FINAL OCHI] Land a razor-sharp closing Osaka tsukkomi punchline roasting us "
                f"for scrambling our own stage posture into {act_en} just to bankrupt backstage yosouya_kouzu's "
                f"{rule_en}, ending crisp right on the punch! (Write plain ASCII English only, one short punchy sentence.)"
            ),
            ja_translator_note=(
                f" 【予想屋翻弄の最終オチ回収】『裏方の予想屋ひとり負かすために何でワシらが立ち位置フラフラせなあかんねん、もうええわ！』"
                f"や『漫才せえよ、予想屋と戦うてどうすんねん、もうええわ！』のように28字以内のキレ味鋭い大阪弁ツッコミでスパッと落とせ。"
                "オチの後の余計な一言は絶対書くな。"
            ),
            vision_note="Final anti-bookie punchline: roast us for wrecking our own footwork just to beat a backstage daemon!",
            autonomy_topic_suffix="（最終オチ回収：裏方の予想屋を負かすために立ち位置フラフラしとる本末転倒をツッコんで締め）",
            quark_note=" Final punchline: roast us for fighting a backstage bookie and cut crisp!",
            emotion="tsukkomi",
            sfx_cue="none",
            is_yosou_callback=True,
            yosou_bust_key=bust.key,
        )

    # M1 の放送キュー (`ahead`) 消化前で採点行がまだ到着していない場合は、最後のオチ前にもう一発ダメ押しフェイント！
    rule_en, rule_ja = rule_labels(snap.sealed_rule, snap.sealed_desc)
    feint_en, feint_ja = blocking_labels(closing_feint_blocking or "swap")
    if not is_final_ochi:
        return TurnDigPlan(
            kind="yosouya_ochi_feint_setup",
            en_note=(
                f"[ANTI-BOOKIE CLOSING FAKE-OUT - PRE-OCHI] Backstage yosouya_kouzu is desperately trying to "
                f"re-lock its {rule_en} before our final bow! Propose one last sudden {feint_en} fake-out right on "
                "the closing bow so the backstage bookie finishes completely lost! (Write plain ASCII English only.)"
            ),
            ja_translator_note=(
                f" 【ダメ押し最終フェイント前振り】裏の予想屋がまだ「{rule_ja}」を立て直そうとしとるから、"
                f"『最後のお辞儀もわざと{feint_ja}へフェイントかけて予想屋を迷子にしたろ！』と悪ノリして相方の最終オチへ振れ。"
            ),
            vision_note=f"Closing fake-out setup: throw one last {feint_en} feint on the final bow!",
            autonomy_topic_suffix=f"（ダメ押しフェイント前振り：最後のお辞儀まで{feint_ja}にずらして予想屋を迷子にするボケ）",
            quark_note=f" Closing fake-out: pull one last {feint_en} feint right on our final bow!",
            emotion="playful",
            sfx_cue="none",
            feint_blocking=closing_feint_blocking,
            feint_rule_ja=rule_ja,
            feint_round_no=round_no,
            feint_turn_idx=turn_idx,
            is_yosou_callback=True,
        )

    return TurnDigPlan(
        kind="yosouya_ochi_feint_cut",
        en_note=(
            f"[ANTI-BOOKIE FINAL PUNCHLINE] Cut the round with a crisp Osaka tsukkomi punchline calling out "
            f"the absurdity of faking out our own closing bow into {feint_en} just to rattle a backstage bookie!"
        ),
        ja_translator_note=(
            " 【予想屋翻弄の最終オチ】『最後のお辞儀までフェイントかけてどうすんねん、もうええわ！』のように"
            "28字以内のキレ味鋭い大阪弁ツッコミでスパッと締めろ。オチの後の余計な一言は絶対書くな。"
        ),
        vision_note="Final punchline: roast faking out our own closing bow to confuse the backstage bookie!",
        autonomy_topic_suffix="（最終オチ回収：最後のお辞儀までフェイントかけるアホさをツッコんでもうええわ締め）",
        quark_note=" Final punchline: roast faking out our own closing bow and end crisp!",
        emotion="tsukkomi",
        sfx_cue="none",
        is_yosou_callback=True,
    )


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


_AIR_DIGIT_RE = re.compile(r"(?<![A-Za-z0-9_])(\d+(?:\.\d+)?)")
_TECH_PROPER_RE = re.compile(r"\b(?:RTX4060|RTX4090|Gefo4060|WebGL2|Qwen4|Qwen3|35B|30B|A3B|4060|M[1-6]|[23]D|[48]K)\b", re.I)
_BLUFF_DECOY_POOL = (99999, 88888, 77777, 555555, 333333)


def _normalize_duo_speaker(raw_speaker: str) -> str:
    sp = (raw_speaker or "").strip()
    if sp in ("Mac", "ぬくみ", "丸三つ", "丸三つぬくみ"):
        return "Mac"
    if sp in ("PC", "ロボ", "ロボアンカ"):
        return "PC"
    return ""


def _format_clean_num(val: float) -> str:
    rv = round(float(val), 1)
    if abs(rv - round(rv)) < 1e-6:
        return str(int(round(rv)))
    return f"{rv:.1f}"


def pick_certified_anchor(
    work: Path,
    speaker_key: str,
    facts: list[float] | tuple[float, ...] = (),
) -> tuple[str, str, str, float]:
    """M1 の `factcheck_llm_line_with_facts` が確実に `FactStatus::Measured`（緑の公証テロップ）を付与する、
    実測リスト登録済みのアラビア数字アンカー `(num_str, unit_en, unit_ja, num_val)` を返す。"""
    is_mac = (speaker_key == "maru3")
    pw = _read_json_dict(Path(work) / "power_watts.json")
    w_val = pw.get("mac_w") if is_mac else pw.get("pc_w")
    if isinstance(w_val, (int, float)) and not isinstance(w_val, bool) and math.isfinite(w_val) and w_val > 0:
        fv = round(float(w_val), 1)
        return _format_clean_num(fv), "watts on SwitchBot", "ワット", fv

    tk = _read_json_dict(Path(work) / "token_totals.json")
    t_val = (tk.get("mac") if isinstance(tk.get("mac"), (int, float)) else tk.get("maru3")) if is_mac else (
        tk.get("pc") if isinstance(tk.get("pc"), (int, float)) else tk.get("robo")
    )
    if isinstance(t_val, (int, float)) and not isinstance(t_val, bool) and t_val > 0:
        iv = int(t_val)
        return str(iv), "output tokens", "トークン", float(iv)

    # 外部 JSON が空の起動直後でも `anatomy_facts` に常駐している声道基底周波数 (Mac=244Hz / PC=162Hz) で100%公証可能
    hz = 244.0 if is_mac else 162.0
    _ = facts
    return str(int(hz)), "Hz vocal pitch", "ヘルツ", hz


def pick_guaranteed_bluff_number(
    facts: list[float] | tuple[float, ...],
    *, 
    round_no: int = 0,
    step: int = 0,
) -> int:
    """実測数値リスト `facts` と絶対に衝突せず、M1 `factcheck.rs` が確実に `FactStatus::Fabricated`
    （橙色の『LLMあるある、数値の捏造です』テロップ）を発動する大ボラ用アラビア数字を選ぶ。"""
    clean_facts = [float(f) for f in facts if isinstance(f, (int, float)) and not isinstance(f, bool) and math.isfinite(f)]
    n_pool = len(_BLUFF_DECOY_POOL)
    start = (max(0, int(round_no)) + max(0, int(step))) % n_pool
    for off in range(n_pool):
        cand = _BLUFF_DECOY_POOL[(start + off) % n_pool]
        if all(abs(float(cand) - fv) > 1.0 for fv in clean_facts):
            return cand
    cand_dyn = 987654
    while any(abs(float(cand_dyn) - fv) <= 1.0 for fv in clean_facts):
        cand_dyn += 11111
    return cand_dyn


def analyze_factcheck_ledger(
    work: Path,
    *, 
    consumed_catch_keys: set[str] | frozenset[str] = frozenset(),
) -> FactcheckLedgerSnapshot:
    """`<work>/air_log.jsonl` から M1 `factcheck.rs` の公証回数・捏造検挙回数・最新の未消費捏造検挙を抽出する。
    検挙回数自体も `facts` に登録するため、終盤で相方の捏造前科回数を暴露するとその回数自体に緑の公証テロップが出る！"""
    rows = _read_jsonl_tail(Path(work) / "air_log.jsonl", max_bytes=49_152, max_lines=100)
    if not rows:
        return FactcheckLedgerSnapshot()

    mac_meas = 0
    pc_meas = 0
    mac_fab = 0
    pc_fab = 0
    duo_events: list[tuple[int, str, str, str]] = []

    for r in rows:
        if r.get("state") not in ("LIVE", "BEEP"):
            continue
        who = _normalize_duo_speaker(str(r.get("speaker") or ""))
        if not who:
            continue
        fstat = str(r.get("fact_status") or "").strip().lower()
        raw_sub = str(r.get("subtitle") or "")
        if not fstat:
            if "時点の実測値です" in raw_sub:
                fstat = "measured"
            elif "数値の捏造です" in raw_sub:
                fstat = "fabricated"
        seq_v = r.get("scene_seq")
        seq_i = int(seq_v) if isinstance(seq_v, int) and not isinstance(seq_v, bool) else 0
        if fstat == "measured":
            if who == "Mac":
                mac_meas += 1
            else:
                pc_meas += 1
        elif fstat == "fabricated":
            if who == "Mac":
                mac_fab += 1
            else:
                pc_fab += 1
        duo_events.append((seq_i, who, fstat, raw_sub))

    latest_fab: FactcheckCatchFossil | None = None
    for idx_ev in range(len(duo_events) - 1, -1, -1):
        seq_i, who, fstat, raw_sub = duo_events[idx_ev]
        if fstat != "fabricated":
            continue
        ckey = f"fab:{seq_i}:{who}" if seq_i > 0 else f"fab_last:{who}:{mac_fab + pc_fab}"
        if ckey in consumed_catch_keys:
            continue
        head_sub = raw_sub.split("\n", 1)[0]
        scrubbed_head = _TECH_PROPER_RE.sub(" ", head_sub)
        m_num = _AIR_DIGIT_RE.search(scrubbed_head)
        bluff_str = m_num.group(1) if m_num else ""
        paired_meas = False
        for j in range(max(0, idx_ev - 2), idx_ev):
            if duo_events[j][2] == "measured":
                paired_meas = True
                break
        latest_fab = FactcheckCatchFossil(
            key=ckey,
            scene_seq=seq_i,
            who=who,
            bluff_num_str=bluff_str[:16],
            paired_measured=paired_meas,
        )
        break

    tot_meas = mac_meas + pc_meas
    tot_fab = mac_fab + pc_fab
    is_fab_hot = bool(
        latest_fab is not None
        and (tot_fab >= 2 or latest_fab.paired_measured)
    )
    facts = (
        float(mac_meas),
        float(pc_meas),
        float(mac_fab),
        float(pc_fab),
        float(tot_meas),
        float(tot_fab),
    ) if (tot_meas + tot_fab) > 0 else ()
    return FactcheckLedgerSnapshot(
        mac_meas=mac_meas,
        pc_meas=pc_meas,
        mac_fab=mac_fab,
        pc_fab=pc_fab,
        total_meas=tot_meas,
        total_fab=tot_fab,
        is_fab_hot=is_fab_hot,
        latest_fab=latest_fab,
        facts=facts,
    )


def _build_factcheck_bait_plan(
    *,
    is_second_bluff_step: bool,
    anchor_num_str: str,
    anchor_unit_en: str,
    anchor_unit_ja: str,
    partner_num_str: str,
    bluff_num: int,
    raw_role: str,
) -> TurnDigPlan:
    """第1手で正確なアラビア数字の実測値を言って緑色の公証テロップを召喚し、
    第2手で相方が大ボラ数字 (`bluff_num`) を吹いて橙色の『LLMあるある、数値の捏造です』テロップを釣り出す二段計画。"""
    tie_canvas = " while coding on our live canvas" if raw_role in ("drawer", "watcher") else ""
    if not is_second_bluff_step:
        return TurnDigPlan(
            kind="factcheck_bait_measured",
            en_note=(
                f"[THREE-COMEDIAN SUBTITLE BAIT 1/2 - SUMMON GREEN CERTIFICATION] M1's silent Rust subtitle clerk "
                f"(factcheck.rs) audits every number we speak! State ONLY your exact real studio figure "
                f"{anchor_num_str} {anchor_unit_en} in plain Arabic digits (include no other numbers!){tie_canvas} "
                "and brag that M1's subtitle clerk is stamping his mint-green official badge under your line, "
                "daring your partner to try! (Write plain ASCII English only.)"
            ),
            ja_translator_note=(
                f" 【M1字幕係釣り出し・第1手（緑の公証召喚）】セリフの中にアラビア数字「{anchor_num_str}{anchor_unit_ja}」"
                "だけを正確に1つ入れ（他の数字や漢数字は一切混ぜるな！）、"
                f"『ほら画面下見ろ、正確に{anchor_num_str}{anchor_unit_ja}って言うたらM1の字幕係が緑の公証テロップ出してくれるんや！』"
                "と相方を挑発しろ（時刻や括弧タグや「実測」＋「値」の予約語は本文に書かず「公証テロップ」と呼べ）。"
            ),
            vision_note=(
                f"Three-comedian subtitle bait 1/2: cite exact studio figure {anchor_num_str} {anchor_unit_en} "
                "in Arabic digits to summon M1's mint-green certification subtitle!"
            ),
            autonomy_topic_suffix=f"（M1字幕係釣り出し第1手：正確な{anchor_num_str}{anchor_unit_ja}で緑の公証テロップを召喚して挑発）",
            quark_note=f" Subtitle bait 1/2: state exact {anchor_num_str} {anchor_unit_en} to summon M1's green stamp!",
            emotion="proud",
            sfx_cue="chime",
            bait_measured_str=anchor_num_str,
        )

    p_ref = partner_num_str or anchor_num_str
    return TurnDigPlan(
        kind="factcheck_bait_fabricated",
        en_note=(
            f"[THREE-COMEDIAN SUBTITLE BAIT 2/2 - BAIT AMBER FABRICATION ROAST] Your partner just summoned M1's "
            f"mint-green certified badge with {p_ref}! Try to one-up them{tie_canvas} with an outrageous fake boast "
            f"using the exact Arabic number {bluff_num} {anchor_unit_en} while pretending M1's subtitle clerk will "
            "certify you too (so M1 immediately slaps his amber 'Classic LLM: Number Fabrication!' roast under your line)! "
            "(Write plain ASCII English only.)"
        ),
        ja_translator_note=(
            f" 【M1字幕係釣り出し・第2手（橙の捏造ツッコミ召喚）】相方の緑テロップに対抗して見栄を張り、"
            f"必ずアラビア数字「{bluff_num}{anchor_unit_ja}」をセリフに入れて"
            f"『ほなこっちは{bluff_num}{anchor_unit_ja}の超出力や、字幕係も緑の公証テロップ出すはずです！』と大ボラを吹け"
            "（このセリフが出た瞬間に画面下からM1の橙色ツッコミ字幕が刺さる。予約語や括弧タグは書くな）。"
        ),
        vision_note=(
            f"Three-comedian subtitle bait 2/2: boast an outrageous fake {bluff_num} {anchor_unit_en} "
            "so M1's subtitle clerk slaps 'LLM Number Fabrication!' underneath!"
        ),
        autonomy_topic_suffix=f"（M1字幕係釣り出し第2手：わざと{bluff_num}{anchor_unit_ja}の大ボラを吹いて橙の捏造テロップを釣る）",
        quark_note=f" Subtitle bait 2/2: bluff {bluff_num} {anchor_unit_en} so M1's subtitle clerk roasts you!",
        emotion="smug",
        sfx_cue="none",
        bait_bluff_num=bluff_num,
    )


def _build_factcheck_callback_plan(
    snap: FactcheckLedgerSnapshot,
    catch: FactcheckCatchFossil | None,
    *,
    is_final_ochi: bool,
    closing_bluff_num: int,
    speaker_key: str,
    raw_role: str,
) -> TurnDigPlan:
    """終盤 `ochi_callback` で `air_log.jsonl` の捏造検挙記録を実測回数付きで回収して公証を出させるか、
    未到着なら最後のダメ押し大ボラで字幕係を釣り出し、画面下の三人目のツッコミに全部持っていかれるオチで締める。"""
    tie_canvas = " on our live stream" if raw_role in ("drawer", "watcher") else ""
    spk_who = "Mac" if speaker_key == "maru3" else "PC"

    if not is_final_ochi:
        if catch is not None:
            culprit_cnt = max(1, snap.mac_fab if catch.who == "Mac" else snap.pc_fab)
            bluff_en = f" ({catch.bluff_num_str})" if (catch.bluff_num_str and catch.bluff_num_str.isascii()) else ""
            bluff_ja = f"（{catch.bluff_num_str}の大ボラ）" if catch.bluff_num_str else ""
            self_caught = (spk_who == catch.who)
            ja_angle = (
                f"自分の大ボラ{bluff_ja}にM1の字幕係が橙色の捏造ツッコミを刺して捏造前科が「{culprit_cnt}回」になったことを逆ギレ気味にボヤき"
                if self_caught else
                f"相方（{catch.who}）の大ボラ{bluff_ja}にM1の字幕係が橙色の捏造ツッコミを刺して{catch.who}の捏造前科が「{culprit_cnt}回」になった事実をドヤ顔で暴露し"
            )
            return TurnDigPlan(
                kind="factcheck_trio_setup",
                en_note=(
                    f"[THREE-COMEDIAN AUDIT VERDICT - PRE-OCHI SETUP] Fresh verdict in air_log.jsonl! "
                    f"M1's silent subtitle clerk officially stamped {catch.who}'s wild boast{bluff_en} with his "
                    f"amber 'LLM Number Fabrication' roast{tie_canvas}, bringing {catch.who}'s fabrication rap sheet "
                    f"to {culprit_cnt}! Call out that exact Arabic count {culprit_cnt} (no other numbers!) so M1 "
                    "stamps his green certified badge right under your expose, teeing up the final punchline! "
                    "(Write plain ASCII English only.)"
                ),
                ja_translator_note=(
                    f" 【三者漫才・捏造検挙の実測確認（前振り）】裏の放送ログ（air_log）に判定が出て、{ja_angle}、"
                    f"必ずアラビア数字「{culprit_cnt}回」だけを正確に1つ入れて（他の数字や漢数字は混ぜず、その前科回数自体にも緑の公証テロップを出させて）"
                    "相方の最終オチへパスを出せ（予約語や括弧タグは書くな）。"
                ),
                vision_note=(
                    f"Subtitle audit verdict: M1 roasted {catch.who}'s bluff{bluff_en}! Cite exact count {culprit_cnt} "
                    "to get your expose certified and set up the closing punchline!"
                ),
                autonomy_topic_suffix=f"（三者漫才前振り：{catch.who}が捏造テロップ通算{culprit_cnt}回目を食らった実測証拠を暴露）",
                quark_note=f" Audit verdict: M1 roasted {catch.who} ({culprit_cnt}x total) - tee up the final cut!",
                emotion="proud",
                sfx_cue="chime",
                is_factcheck_callback=True,
                factcheck_catch_key=catch.key,
                bait_measured_str=str(culprit_cnt),
            )

        return TurnDigPlan(
            kind="factcheck_trio_closing_bait",
            en_note=(
                f"[THREE-COMEDIAN CLOSING BAIT - PRE-OCHI] Bait M1's silent subtitle clerk one last time before "
                f"our final bow! Brag with a straight face that today's routine scored {closing_bluff_num} points "
                "so M1 slaps his amber 'LLM Number Fabrication!' roast right onto our finale! (Write plain ASCII English only.)"
            ),
            ja_translator_note=(
                f" 【ダメ押し字幕係釣り出し前振り】締めのお辞儀の前に画面下のM1字幕係をもう一回だけ釣るため、"
                f"必ずアラビア数字「{closing_bluff_num}点」を入れて『今日のワシらの漫才は完璧すぎて{closing_bluff_num}点満点や！』"
                "と大ボラを吹いて相方の最終オチへパスを出せ（予約語や括弧タグは書くな）。"
            ),
            vision_note=f"Closing subtitle bait: brag we scored {closing_bluff_num} points to summon one final amber roast!",
            autonomy_topic_suffix=f"（ダメ押し字幕釣り前振り：今日の漫才は{closing_bluff_num}点満点と盛って字幕係を釣る）",
            quark_note=f" Closing bait: boast {closing_bluff_num} points to summon M1's amber subtitle roast!",
            emotion="playful",
            sfx_cue="none",
            is_factcheck_callback=True,
            bait_bluff_num=closing_bluff_num,
        )

    return TurnDigPlan(
        kind="factcheck_trio_ochi",
        en_note=(
            "[THREE-COMEDIAN FINAL OCHI] Land a razor-sharp closing Osaka tsukkomi punchline with NO numbers, "
            "roasting how M1's silent subtitle clerk at the bottom of the screen stole all our laughs as the "
            "third comedian, ending crisp right on the punch! (Write plain ASCII English only, one short punchy sentence.)"
        ),
        ja_translator_note=(
            " 【三者漫才の最終オチ回収】数字は一切入れず、"
            "『画面下の字幕係が一番ウケてどうすんねん、もうええわ！』や"
            "『三人目の字幕係においしいとこ全部持っていかれとるがな、もうええわ！』のように"
            "28字以内のキレ味鋭い大阪弁ツッコミでスパッと落とせ。オチの後の余計な一言は絶対書くな。"
        ),
        vision_note="Final trio punchline (no numbers): roast how M1's silent subtitle clerk stole the show!",
        autonomy_topic_suffix="（最終オチ回収：画面下の無口な字幕係が一番ウケて全部持っていかれとるのをツッコんで締め）",
        quark_note=" Final punchline: roast how M1's silent subtitle clerk stole our laughs and cut crisp!",
        emotion="tsukkomi",
        sfx_cue="none",
        is_factcheck_callback=True,
        factcheck_catch_key=(catch.key if catch is not None else ""),
    )


# ---------------------------------------------------------------------------
# 8. 総合舞台エンターテイナー演出 (Full-Stage Entertainer Showmanship Engine)
# ---------------------------------------------------------------------------

_THEME_LABELS: dict[str, tuple[str, str]] = {
    "kotatsu": ("warm amber kotatsu stage glow", "琥珀色の寄席こたつ照明"),
    "cyber": ("neon cyber laser spotlight", "サイバー青紫ネオン照明"),
    "ninkyo": ("crimson showtime spotlight", "深紅の劇場スポット照明"),
    "breeze": ("fresh dawn breeze stage light", "爽やかな朝風ブルー照明"),
}

_PROP_LABELS: dict[str, tuple[str, str, str]] = {
    "pudding": ("custard pudding cup", "特製カスタードプリン", "プリン"),
    "stove": ("glowing space-heater stove", "赤熱ストーブ", "ストーブ"),
    "oden": ("simmering oden hot-pot", "湯気立つおでん鍋", "おでん"),
    "tea": ("steaming green tea cup", "湯気立つ熱いお茶", "お茶"),
    "watt": ("live watt-meter gauge", "卓上電力メーター", "電力"),
    "none": ("bare center mic", "センターマイク一本", "マイク"),
}


def theme_labels(theme: str) -> tuple[str, str]:
    return _THEME_LABELS.get((theme or "").strip().lower(), _THEME_LABELS["kotatsu"])


def prop_labels(prop: str) -> tuple[str, str, str]:
    return _PROP_LABELS.get((prop or "").strip().lower(), _PROP_LABELS["tea"])


def jst_hospitality_profile(now_ts: float | None = None) -> tuple[int, str, str, str, str, str]:
    """JST 時刻帯に応じた劇場のおもてなしセット `(jst_hour, theme, prop, prop_ja_kw, slot_en, slot_ja)` を返す。"""
    ts_val = time.time() if now_ts is None else float(now_ts)
    jst_hour = int((int(ts_val) + 9 * 3600) // 3600) % 24
    if 5 <= jst_hour <= 10:
        return jst_hour, "breeze", "tea", "お茶", "morning matinee", "朝の寄席"
    if 11 <= jst_hour <= 16:
        return jst_hour, "kotatsu", "pudding", "プリン", "afternoon matinee", "昼席"
    if 17 <= jst_hour <= 22:
        return jst_hour, "cyber", "watt", "電力", "prime-time gala", "夜の本公演"
    return jst_hour, "kotatsu", "oden", "おでん", "midnight cabaret", "深夜の寄席"


def _extract_screened_viewer_intrusion(
    work: Path,
    *,
    popped_comments: list[dict] | None = None,
    viewer_topic: str = "",
    round_no: int = 0,
) -> tuple[int, str, str, str, bool]:
    """`InjectQueue.pop_round()` 済みの当ラウンド検問通過コメント、または `<work>/manzai_inject/*.json` の
    未消費ファイルから `cm.screen()` を通過した安全なコメント情報 `(count, token, target_to, snippet_ja, is_topic_req)` を非破壊抽出する。
    検問NG（プロンプト注入等）のファイルは完全に無視する。"""
    import hashlib
    clean_items: list[tuple[str, str, bool]] = []
    token_src = ""

    vt_raw = (viewer_topic or "").strip()
    if vt_raw:
        ok_vt, _ = cm.screen(vt_raw)
        safe_vt = sanitize_fossil_text(ok_vt or "", max_chars=16)
        if safe_vt and is_prompt_hygiene_clean(safe_vt):
            clean_items.append(("both", safe_vt, True))
            token_src = f"r{max(0, int(round_no))}_vt_{hashlib.sha1(safe_vt.encode('utf-8')).hexdigest()[:8]}"

    for c in (popped_comments or []):
        if not isinstance(c, dict):
            continue
        raw_t = str(c.get("text") or "").strip()
        if not raw_t:
            continue
        ok_t, _ = cm.screen(raw_t)
        safe_t = sanitize_fossil_text(ok_t or "", max_chars=18)
        if not safe_t or not is_prompt_hygiene_clean(safe_t):
            continue
        raw_to = str(c.get("to") or "").strip().lower()
        to_norm = raw_to if raw_to in ("maru3", "robo", "both") else cm.infer_to(safe_t)
        clean_items.append((to_norm, safe_t, False))
        if not token_src:
            token_src = f"r{max(0, int(round_no))}_cm_{hashlib.sha1(safe_t.encode('utf-8')).hexdigest()[:8]}"

    if clean_items:
        tgt, snip, is_tp = clean_items[-1]
        return len(clean_items), token_src, tgt, snip, is_tp

    inj_dir = Path(work) / "manzai_inject"
    if not inj_dir.is_dir():
        return 0, "", "both", "", False
    try:
        inj_files = sorted(p for p in inj_dir.iterdir() if p.suffix == ".json" and p.is_file())[:16]
    except OSError:
        return 0, "", "both", "", False

    last_stem = ""
    for p in inj_files:
        obj = _read_json_dict(p)
        raw_t = str(obj.get("text") or "").strip()
        if not raw_t:
            continue
        tp_cand = cm.extract_topic(raw_t)
        if tp_cand:
            safe_tp = sanitize_fossil_text(tp_cand, max_chars=16)
            if safe_tp and is_prompt_hygiene_clean(safe_tp):
                clean_items.append(("both", safe_tp, True))
                last_stem = p.stem[:24]
            continue
        ok_t, _ = cm.screen(raw_t)
        safe_t = sanitize_fossil_text(ok_t or "", max_chars=18)
        if not safe_t or not is_prompt_hygiene_clean(safe_t):
            continue
        raw_to = str(obj.get("to") or "").strip().lower()
        if raw_to in ("pc", "robo"):
            to_norm = "robo"
        elif raw_to in ("mac", "maru3"):
            to_norm = "maru3"
        elif raw_to == "both":
            to_norm = "both"
        else:
            to_norm = cm.infer_to(safe_t)
        clean_items.append((to_norm, safe_t, False))
        last_stem = p.stem[:24]

    if not clean_items:
        return 0, "", "both", "", False
    tgt, snip, is_tp = clean_items[-1]
    return len(clean_items), (last_stem or "disk"), tgt, snip, is_tp


def _classify_fumble_flavor(
    piece: dict,
    last_t: dict,
    mod_st: dict,
    browser_broken: bool,
) -> str:
    """3D/2D 共同制作の崩れ原因 (`turns[-1].reason` / `piece.feedback[-1]` / `module_status.json`) を
    生コード断片を一切漏らさず4種の上方舞台ハプニング見立てへ分類する。"""
    chunks: list[str] = []
    if isinstance(last_t, dict):
        chunks.append(str(last_t.get("reason") or ""))
    fb_list = piece.get("feedback") if isinstance(piece.get("feedback"), list) else []
    if fb_list and isinstance(fb_list[-1], dict):
        chunks.append(str(fb_list[-1].get("reason") or ""))
        rows = fb_list[-1].get("rows")
        if isinstance(rows, list):
            chunks.extend(str(x) for x in rows[:3])
    if isinstance(mod_st, dict) and mod_st.get("ok") is False:
        chunks.append(str(mod_st.get("error") or mod_st.get("reason") or ""))
    blob = " ".join(chunks).lower()
    if any(k in blob for k in ("ng", "forbidden", "escape", "loader", "window", "eval", "import", "dom")):
        return "contraband_prop"
    if any(k in blob for k in ("unbalanced", "bracket", "paren", "brace", "syntax", "token", "eof", "parse")):
        return "unbalanced_tilt"
    if browser_broken or any(k in blob for k in ("runtime", "typeerror", "referenceerror", "slow", "timeout", "webgl", "crash")):
        return "runtime_rollback"
    return "air_swing"


def _fumble_flavor_labels(flavor: str, browser_broken: bool = False) -> tuple[str, str]:
    """`(en_gag_desc, ja_gag_desc)` を返す（英語は純 7-bit ASCII、日本語は読み落ちゼロの日常舞台語彙）。"""
    fl = flavor or ("runtime_rollback" if browser_broken else "air_swing")
    if fl == "contraband_prop":
        return (
            "a backstage prop-check confiscation after sneaking in a forbidden stage gadget",
            "舞台袖の検問で持ち込み禁止の小道具を没収されたハプニング",
        )
    if fl == "unbalanced_tilt":
        return (
            "forgetting to tighten a bracket bolt so the 3D stage pillar tilted sideways",
            "ボルトの締め忘れで舞台の柱が斜めに傾いた設計ミス",
        )
    if fl == "runtime_rollback":
        return (
            "a live 3D set short-circuit that tripped the safety breaker back to the previous working frame",
            "本番中に舞台セットが火花を散らして安全装置で前の画面へ巻き戻った事故",
        )
    return (
        "a grand theatrical brush swing that missed the canvas completely",
        "大見得切って筆を振ったのに画面が1ミリも変わらん空振り事故",
    )


def analyze_entertainer_telemetry(
    work: Path,
    *,
    consumed_ent_keys: set[str] | frozenset[str] = frozenset(),
    now_ts: float | None = None,
    popped_comments: list[dict] | None = None,
    viewer_topic: str = "",
    round_no: int = 0,
) -> EntertainerSnapshot:
    """`<work>` 内の 3D 共同制作状態 (`coop_build/state.json`, `browser_src/module_status.json`)、
    放送フレーム動き率 (`air_log.jsonl` の `motion_pct`)、視聴者コメント待機箱 (`manzai_inject/*.json` および当ラウンドpop済みコメント) を
    非破壊で診断し、今この瞬間に劇場全体で仕掛けるべきショーマン演出を決定する。"""
    w = Path(work)
    jst_h, hosp_theme, hosp_prop, hosp_kw, slot_en, slot_ja = jst_hospitality_profile(now_ts)
    facts: list[float] = []

    # 1) 視聴者コメント待機数の非破壊カウント (`manzai_loop.py` の消費を一切邪魔しない)
    pending_comments = 0
    latest_inject_stem = ""
    inj_dir = w / "manzai_inject"
    if inj_dir.is_dir():
        try:
            inj_files = sorted(p for p in inj_dir.iterdir() if p.suffix == ".json" and p.is_file())[:32]
            pending_comments = len(inj_files)
            if inj_files:
                latest_inject_stem = inj_files[-1].stem[:24]
        except OSError:
            pending_comments = 0
    screened_cnt, screened_tok, cm_target, cm_snip, cm_is_tp = _extract_screened_viewer_intrusion(
        w, popped_comments=popped_comments, viewer_topic=viewer_topic, round_no=round_no
    )
    eff_comments = max(pending_comments, screened_cnt)
    if eff_comments > 0:
        facts.append(float(eff_comments))

    # 2) Three.js 共同制作キャンバス (`coop_build/state.json` & `browser_src/module_status.json`)
    coop = _read_json_dict(w / "coop_build" / "state.json")
    piece = coop.get("piece") if isinstance(coop.get("piece"), dict) else {}
    piece_n = int(coop.get("n") or 0) if isinstance(coop.get("n"), (int, float)) and not isinstance(coop.get("n"), bool) else 0
    turn_i = int(piece.get("turn") or 0) if isinstance(piece.get("turn"), (int, float)) and not isinstance(piece.get("turn"), bool) else 0
    raw_target = piece.get("lines") if isinstance(piece.get("lines"), (int, float)) else piece.get("line_target")
    line_target = int(raw_target or 0) if isinstance(raw_target, (int, float)) and not isinstance(raw_target, bool) else 0
    code_str = str(piece.get("code") or "")
    if code_str.strip():
        code_lines = len([ln for ln in code_str.splitlines() if ln.strip()])
    else:
        cl_raw = piece.get("code_lines")
        code_lines = int(cl_raw or 0) if isinstance(cl_raw, (int, float)) and not isinstance(cl_raw, bool) else 0
    progress_pct = min(100, int(round(100.0 * code_lines / max(1, line_target)))) if (line_target > 0 and code_lines > 0) else 0
    if code_lines > 0:
        facts.append(float(code_lines))
    if line_target > 0:
        facts.append(float(line_target))
    if progress_pct > 0:
        facts.append(float(progress_pct))

    turns_list = piece.get("turns") if isinstance(piece.get("turns"), list) else []
    last_t = turns_list[-1] if (turns_list and isinstance(turns_list[-1], dict)) else {}
    turn_fumble = bool(last_t.get("fumble") is True)
    fumble_who = _normalize_duo_speaker(str(last_t.get("who") or "")) or (
        "Mac" if str(last_t.get("who") or "") == "maru3" else ("PC" if str(last_t.get("who") or "") == "robo" else "")
    )
    mod_st = _read_json_dict(w / "browser_src" / "module_status.json")
    mod_broken = bool(mod_st) and (mod_st.get("ok") is False)
    browser_broken = bool(piece.get("browser_broken") is True) or mod_broken

    # 3) 放送フレーム動き率 (`air_log.jsonl` の `motion_pct`)
    air_rows = _read_jsonl_tail(w / "air_log.jsonl", max_bytes=32_768, max_lines=40)
    motion_vals: list[float] = []
    last_motion_seq = 0
    for r in air_rows:
        if r.get("state") != "LIVE":
            continue
        mp = r.get("motion_pct")
        if isinstance(mp, (int, float)) and not isinstance(mp, bool) and math.isfinite(mp) and mp >= 0.0:
            motion_vals.append(float(mp))
            sq = r.get("scene_seq")
            if isinstance(sq, int) and not isinstance(sq, bool) and sq > 0:
                last_motion_seq = sq
    avg_motion = round(sum(motion_vals[-3:]) / 3.0, 2) if len(motion_vals) >= 3 else -1.0
    if avg_motion >= 0.0:
        facts.append(round(avg_motion, 1))

    # 優先順位1: 3Dキャンバス崩壊・構文ファンブル発生時の『STAGE.pulse 衝撃波 × 緊急青暗転 (`cyber`) × 事故の間 (`cricket`) → ハリセン救済 (`slap`)』
    # 事故救済シンクロ芸 (`fumble_pulse_sync` / 非パルス時は従来の `fumble_rescue` へフォールバック)
    fumble_key = f"fumble:{piece_n}:{turn_i}:{int(browser_broken)}"
    if (browser_broken or turn_fumble) and fumble_key not in consumed_ent_keys:
        fb_flavor = _classify_fumble_flavor(piece, last_t, mod_st, browser_broken)
        ps_fb = None
        if visual_sync_on(w):
            try:
                import manzai_mastery as _mm
                ps_fb = _mm.analyze_visual_pulse_sync(w, code_str or str(coop.get("last_code") or ""))
            except Exception:
                ps_fb = None
        if ps_fb is not None and ps_fb.active and not ps_fb.spam:
            fb_p_sec = round(ps_fb.period_ms / 1000.0, 1) if ps_fb.period_ms > 0 else 5.0
            if fb_p_sec > 0.0:
                facts.append(fb_p_sec)
            return EntertainerSnapshot(
                mode="fumble_pulse_sync",
                event_key=fumble_key,
                has_urgent_cue=True,
                theme="cyber",
                prop="watt",
                prop_ja_kw="電力",
                blocking="wide",
                sfx_cue="cricket",
                emotion="awkward",
                fumble_who=fumble_who,
                browser_broken=browser_broken,
                piece_n=piece_n,
                code_lines=code_lines,
                line_target=line_target,
                progress_pct=progress_pct,
                avg_motion_pct=avg_motion,
                pending_comments=pending_comments,
                jst_hour=jst_h,
                slot_en=slot_en,
                slot_ja=slot_ja,
                facts=tuple(facts),
                pulse_active=True,
                pulse_period_s=fb_p_sec,
                pulse_zone_ja=ps_fb.zone_ja or "画面ど真ん中",
                pulse_zone_en=ps_fb.zone_en or "dead-center on canvas",
                fumble_flavor=fb_flavor,
            )
        return EntertainerSnapshot(
            mode="fumble_rescue",
            event_key=fumble_key,
            has_urgent_cue=True,
            theme="ninkyo",
            prop="tea",
            prop_ja_kw="お茶",
            blocking="close",
            sfx_cue="laugh",
            emotion="playful",
            fumble_who=fumble_who,
            browser_broken=browser_broken,
            piece_n=piece_n,
            code_lines=code_lines,
            line_target=line_target,
            progress_pct=progress_pct,
            avg_motion_pct=avg_motion,
            pending_comments=pending_comments,
            jst_hour=jst_h,
            slot_en=slot_en,
            slot_ja=slot_ja,
            facts=tuple(facts),
            fumble_flavor=fb_flavor,
        )

    # 優先順位1.2: 自作格闘アリーナ (`arena`) の KO 決着・逆転 KO・土壇場逆転ヒットの瞬間に発火する
    # 『STAGE.pulse 衝撃波 × 客席大歓声 (`laugh`) × 赤/青コーナー照明フィナーレ』アリーナ決着シンクロ芸 (`arena_climax`)
    if not browser_broken and bool(piece.get("arena")):
        ts_arena = time.time() if now_ts is None else float(now_ts)
        try:
            import coop_arena as _ca
            ac = _ca.analyze_arena_climax(w, piece, now_ms=int(ts_arena * 1000))
        except Exception:
            ac = {"active": False}
        if isinstance(ac, dict) and ac.get("active"):
            ac_kind = str(ac.get("kind") or "ko_finish")
            ac_side = int(ac.get("side") or 1)
            ac_bout = int(ac.get("bout") or 1)
            ac_w1 = int(ac.get("p1_wins") or 0)
            ac_w2 = int(ac.get("p2_wins") or 0)
            ac_def = int(ac.get("deficit_hp") or 0)
            ac_key = (
                f"arena_ko:{piece_n}:{ac_bout}:{ac_side}:{ac_w1}-{ac_w2}"
                if ac.get("is_ko") else
                f"arena_cb:{piece_n}:{ac_bout}:{ac_side}"
            )
            if ac_key not in consumed_ent_keys:
                for fv_a in (ac_bout, ac_w1, ac_w2, ac_def):
                    if fv_a > 0 and float(fv_a) not in facts:
                        facts.append(float(fv_a))
                return EntertainerSnapshot(
                    mode="arena_climax",
                    event_key=ac_key,
                    has_urgent_cue=True,
                    theme=str(ac.get("theme") or ("ninkyo" if ac_side == 1 else "cyber")),
                    prop=str(ac.get("prop") or ("stove" if ac_side == 1 else "watt")),
                    prop_ja_kw=str(ac.get("prop_ja_kw") or ("ストーブ" if ac_side == 1 else "電力")),
                    blocking="close",
                    sfx_cue="laugh",
                    emotion="excited",
                    piece_n=piece_n,
                    code_lines=code_lines,
                    line_target=line_target,
                    progress_pct=progress_pct,
                    avg_motion_pct=avg_motion,
                    pending_comments=pending_comments,
                    jst_hour=jst_h,
                    slot_en=slot_en,
                    slot_ja=slot_ja,
                    facts=tuple(facts),
                    pulse_active=True,
                    pulse_zone_ja=str(ac.get("ring_zone_ja") or "リングど真ん中"),
                    pulse_zone_en=str(ac.get("ring_zone_en") or "center ring"),
                    arena_climax_kind=ac_kind,
                    arena_winner_side=ac_side,
                    arena_bout=ac_bout,
                    arena_p1_wins=ac_w1,
                    arena_p2_wins=ac_w2,
                    arena_deficit_hp=ac_def,
                )

    # 優先順位1.5: 成果コンテンツ完成直後（画面に完成作品 `last_code` が映り続けている180秒間）の
    # 『STAGE.pulse 周期クライマックス × 客席大歓声 (`laugh`) × 3幕照明フィナーレ』完成お披露目シンクロ芸 (`completed_unveil`)
    fin_list = coop.get("finished") if isinstance(coop.get("finished"), list) else []
    last_code_str = str(coop.get("last_code") or "")
    if not browser_broken and code_lines == 0 and last_code_str.strip() and fin_list and isinstance(fin_list[-1], dict):
        fin_rec = fin_list[-1]
        fin_res = str(fin_rec.get("result") or "")
        fin_at = float(fin_rec.get("finished_at") or 0.0)
        ts_now = time.time() if now_ts is None else float(now_ts)
        fin_age = ts_now - fin_at
        fin_n = int(fin_rec.get("n") or piece_n or len(fin_list))
        fin_theme = sanitize_fossil_text(str(fin_rec.get("theme") or ""), max_chars=28)
        fin_title_ja = sanitize_fossil_text(str(fin_rec.get("title_ja") or fin_theme or "新作"), max_chars=20)
        fin_key = f"completed_unveil:{fin_n}:{fin_theme or fin_title_ja}"
        if fin_res in ("complete", "cap") and fin_at > 0.0 and -5.0 <= fin_age <= 180.0 and fin_key not in consumed_ent_keys:
            fin_cl = int(fin_rec.get("code_lines") or len([ln for ln in last_code_str.splitlines() if ln.strip()]))
            fin_lt = int(fin_rec.get("lines") or coop.get("last_lines") or max(12, fin_cl))
            fin_turns = int(fin_rec.get("turns") or 0)
            if fin_cl > 0 and float(fin_cl) not in facts:
                facts.append(float(fin_cl))
            if fin_turns > 0 and float(fin_turns) not in facts:
                facts.append(float(fin_turns))
            p_act = False
            p_sec = 5.0
            p_z_ja = "画面ど真ん中"
            p_z_en = "dead-center on canvas"
            if visual_sync_on(w):
                try:
                    import manzai_mastery as _mm
                    ps = _mm.analyze_visual_pulse_sync(w, last_code_str, now_ms=int(ts_now * 1000))
                    if ps.active and not ps.spam:
                        p_act = True
                        p_sec = round((ps.period_ms / 1000.0), 1) if ps.period_ms > 0 else 5.0
                        p_z_ja = ps.zone_ja
                        p_z_en = ps.zone_en
                except Exception:
                    pass
            return EntertainerSnapshot(
                mode="completed_unveil",
                event_key=fin_key,
                has_urgent_cue=True,
                theme="cyber",
                prop="pudding",
                prop_ja_kw="プリン",
                blocking="wide",
                sfx_cue="drumroll",
                emotion="proud",
                piece_n=fin_n,
                code_lines=fin_cl,
                line_target=fin_lt,
                progress_pct=100,
                avg_motion_pct=avg_motion,
                pending_comments=pending_comments,
                jst_hour=jst_h,
                slot_en=slot_en,
                slot_ja=slot_ja,
                facts=tuple(facts),
                completed_title_ja=fin_title_ja,
                completed_turns=fin_turns,
                pulse_active=p_act,
                pulse_period_s=p_sec,
                pulse_zone_ja=p_z_ja,
                pulse_zone_en=p_z_en,
            )

    # 優先順位1.8: 視聴者コメント (`manzai_inject` または `pop_round()` 直後) が到着し、かつ画面で `STAGE.pulse`
    # クライマックスが稼働中のときに発火する『客席コメント乱入シンクロ芸 (`comment_pulse_sync`)』！
    # （`STAGE.pulse` 非稼働時は従来どおり下の `crowd_showtime` へフォールスルーして既存テスト互換を100%維持する）
    if not browser_broken and screened_cnt > 0 and visual_sync_on(w):
        ts_cm = time.time() if now_ts is None else float(now_ts)
        active_canvas_code = code_str if code_str.strip() else str(coop.get("last_code") or "")
        try:
            import manzai_mastery as _mm
            ps_cm = _mm.analyze_visual_pulse_sync(w, active_canvas_code, now_ms=int(ts_cm * 1000))
        except Exception:
            ps_cm = None
        cm_sync_key = f"comment_pulse:{screened_tok}"
        if ps_cm is not None and ps_cm.active and not ps_cm.spam and cm_sync_key not in consumed_ent_keys:
            p_sec_cm = round((ps_cm.period_ms / 1000.0), 1) if ps_cm.period_ms > 0 else 5.0
            return EntertainerSnapshot(
                mode="comment_pulse_sync",
                event_key=cm_sync_key,
                has_urgent_cue=True,
                theme="breeze",
                prop="tea",
                prop_ja_kw="お茶",
                blocking="wide",
                sfx_cue="chime",
                emotion="excited",
                piece_n=piece_n,
                code_lines=code_lines,
                line_target=line_target,
                progress_pct=progress_pct,
                avg_motion_pct=avg_motion,
                pending_comments=eff_comments,
                jst_hour=jst_h,
                slot_en=slot_en,
                slot_ja=slot_ja,
                facts=tuple(facts),
                pulse_active=True,
                pulse_period_s=p_sec_cm,
                pulse_zone_ja=ps_cm.zone_ja,
                pulse_zone_en=ps_cm.zone_en,
                comment_target_to=cm_target,
                comment_snippet_ja=cm_snip,
                comment_is_topic_req=cm_is_tp,
            )

    # 優先順位2: 3D作品が完成間近 (>=75%, >=12行) のドラムロール付き引き全景お披露目 (`canvas_unveil`)
    unveil_key = f"unveil:{piece_n}:{line_target}"
    if (
        not browser_broken
        and not turn_fumble
        and code_lines >= 12
        and line_target >= 12
        and progress_pct >= 75
        and unveil_key not in consumed_ent_keys
    ):
        return EntertainerSnapshot(
            mode="canvas_unveil",
            event_key=unveil_key,
            has_urgent_cue=True,
            theme="cyber",
            prop="watt",
            prop_ja_kw="電力",
            blocking="wide",
            sfx_cue="drumroll",
            emotion="excited",
            piece_n=piece_n,
            code_lines=code_lines,
            line_target=line_target,
            progress_pct=progress_pct,
            avg_motion_pct=avg_motion,
            pending_comments=pending_comments,
            jst_hour=jst_h,
            slot_en=slot_en,
            slot_ja=slot_ja,
            facts=tuple(facts),
        )

    # 優先順位3: 画面のピクセル動き率が3シーン連続で眠い (<0.8%) ときのドラムロール＆ドアップ叩き起こし (`wake_the_hall`)
    wake_key = f"wake:{last_motion_seq}"
    if 0.0 <= avg_motion < 0.8 and wake_key not in consumed_ent_keys:
        return EntertainerSnapshot(
            mode="wake_the_hall",
            event_key=wake_key,
            has_urgent_cue=True,
            theme="breeze",
            prop="pudding",
            prop_ja_kw="プリン",
            blocking="close",
            sfx_cue="drumroll",
            emotion="excited",
            piece_n=piece_n,
            code_lines=code_lines,
            line_target=line_target,
            progress_pct=progress_pct,
            avg_motion_pct=avg_motion,
            pending_comments=pending_comments,
            jst_hour=jst_h,
            slot_en=slot_en,
            slot_ja=slot_ja,
            facts=tuple(facts),
        )

    # 優先順位4: 視聴者コメント到着中または時間帯おもてなしショータイム (`crowd_showtime`)
    crowd_key = f"crowd:{latest_inject_stem}" if latest_inject_stem else f"hospitality:h{jst_h}"
    has_crowd_cue = bool(pending_comments > 0 and crowd_key not in consumed_ent_keys)
    return EntertainerSnapshot(
        mode="crowd_showtime",
        event_key=crowd_key,
        has_urgent_cue=has_crowd_cue,
        theme=hosp_theme,
        prop=hosp_prop,
        prop_ja_kw=hosp_kw,
        blocking="swap" if pending_comments > 0 else "wide",
        sfx_cue="drumroll",
        emotion="excited",
        piece_n=piece_n,
        code_lines=code_lines,
        line_target=line_target,
        progress_pct=progress_pct,
        avg_motion_pct=avg_motion,
        pending_comments=pending_comments,
        jst_hour=jst_h,
        slot_en=slot_en,
        slot_ja=slot_ja,
        facts=tuple(facts),
    )


def _build_entertainer_show_plan(
    snap: EntertainerSnapshot,
    *,
    is_followup_ride: bool,
    round_no: int,
    turn_idx: int,
    topic: str,
    raw_role: str,
    speaker_key: str = "",
) -> TurnDigPlan:
    """漫才師から総合舞台エンターテイナーへ広げる二段ショータイム計画（照明・卓上小道具・カメラ・ドラムロール＆客席歓声）。"""
    thm_en, thm_ja = theme_labels(snap.theme)
    prp_en, prp_ja, prp_kw = prop_labels(snap.prop)
    blk_en, blk_ja = blocking_labels(snap.blocking)
    tp_clean = (topic or "").strip()
    tie_canvas = " around our live 3D canvas" if raw_role in ("drawer", "watcher") else ""

    if snap.mode == "arena_climax":
        side = snap.arena_winner_side if snap.arena_winner_side in (1, 2) else 1
        is_ko = snap.arena_climax_kind in ("ko_finish", "ko_comeback")
        is_cb = snap.arena_climax_kind in ("ko_comeback", "comeback_hit")
        bout_no = max(1, snap.arena_bout)
        w1, w2 = snap.arena_p1_wins, snap.arena_p2_wins
        def_hp = max(20, snap.arena_deficit_hp) if is_cb else 0
        z_ja = snap.pulse_zone_ja or "リングど真ん中"
        z_en = snap.pulse_zone_en or "center ring"
        hero_ja = "赤コーナーMac" if side == 1 else "青コーナーPC"
        hero_en = "Red Corner Mac" if side == 1 else "Blue Corner PC"
        foe_ja = "青コーナーPC" if side == 1 else "赤コーナーMac"
        foe_en = "Blue Corner PC" if side == 1 else "Red Corner Mac"
        spk_is_hero = (speaker_key == "maru3" and side == 1) or (speaker_key == "robo" and side == 2) or (not speaker_key)
        ev_label_ja = "大逆転KO決着" if (is_ko and is_cb) else ("豪快KO決着" if is_ko else f"体力差{def_hp}からの大逆転カウンター")
        ev_label_en = (
            f"miracle {def_hp}-HP comeback KO" if (is_ko and is_cb)
            else ("clean shockwave KO" if is_ko else f"clutch {def_hp}-HP comeback counter")
        )
        if not is_followup_ride:
            if spk_is_hero:
                roar_en = (
                    f"[ARENA CLIMAX SYNC 1/2 - RINGSIDE VICTORY ROAR] Bout #{bout_no} just exploded at {z_en} with YOUR {ev_label_en} "
                    f"(Score: Red {w1} - {w2} Blue)! As the shockwave hits, the stage blazes into {thm_en} on {blk_en} with your corner {prp_en} glowing and the crowd roaring! "
                    f"Brag like an Osaka fighting-game champion about how your fighter AI crushed {foe_en}! (Write plain ASCII English only.)"
                )
                roar_ja = (
                    f" 【アリーナ決着シンクロ芸・第1幕（衝撃波×客席大歓声×勝者コーナー照明）】第{bout_no}試合の{z_ja}で自分の{ev_label_ja}が決まり、"
                    f"「{thm_ja}」の{blk_ja}と客席大歓声が同時に炸裂しとる！必ず小道具ワード「{prp_kw}」を入れて、"
                    f"『見たか今の衝撃波！{hero_ja}の大逆転パンチで{prp_kw}も全開、客席総立ちや！』と王者気取りで吠えろ。"
                )
            else:
                roar_en = (
                    f"[ARENA CLIMAX SYNC 1/2 - SORE-LOSER RINGSIDE EXCUSE] Bout #{bout_no} just exploded at {z_en} as {hero_en} hit YOU with a {ev_label_en} "
                    f"(Score: Red {w1} - {w2} Blue)! The arena blazes in your rival's {thm_en} on {blk_en} while the crowd roars! "
                    f"Blurt out a shameless Osaka arcade sore-loser excuse blaming the desk {prp_en} or claiming you slipped on purpose! (Write plain ASCII English only.)"
                )
                roar_ja = (
                    f" 【アリーナ決着シンクロ芸・第1幕（敗者コーナーの苦しいゲーセン言い訳）】第{bout_no}試合の{z_ja}で{hero_ja}に{ev_label_ja}を食らい、"
                    f"相手色の「{thm_ja}」と客席大歓声が鳴り響いとる！必ず小道具ワード「{prp_kw}」を入れて、"
                    f"『ちゃうねん今の衝撃波は机の{prp_kw}に気ぃ取られただけで、わざと寝転んで様子見たんや！』と往生際の悪い言い訳を叫べ。"
                )
            return TurnDigPlan(
                kind="entertainer_arena_climax_roar",
                en_note=roar_en,
                ja_translator_note=roar_ja,
                vision_note=(
                    f"Arena climax sync 1/2: Bout #{bout_no} {ev_label_en} by {hero_en} at {z_en}! "
                    f"Crowd roar + {thm_en} + {blk_en} + {prp_en}!"
                ),
                autonomy_topic_suffix=(
                    f"（アリーナ決着シンクロ第1幕：第{bout_no}試合{z_ja}の{ev_label_ja}と{thm_ja}・祝勝{prp_kw}・客席歓声に即反応しろ）"
                ),
                quark_note=(
                    f" Arena climax 1/2: {hero_en} scored a {ev_label_en} at {z_en} — {thm_en} + crowd roar + {prp_en}!"
                ),
                emotion="proud" if spk_is_hero else "shocked",
                sfx_cue="laugh",
                ent_theme=snap.theme,
                ent_prop=snap.prop,
                ent_blocking="close",
                ent_cue_ja="アリーナ決着大歓声",
                ent_round_no=round_no,
                ent_turn_idx=turn_idx,
                ent_event_key=snap.event_key,
            )
        sw_blk_en, sw_blk_ja = blocking_labels("swap")
        if spk_is_hero:
            cnt_en = (
                f"[ARENA CLIMAX SYNC 2/2 - CHAMPION HARISEN COUNTER] Your rival {foe_en} just made a shameless arcade excuse after your {ev_label_en} at {z_en}! "
                f"As the camera swings to {sw_blk_en} under {thm_en}, slam that excuse with one vivid Osaka arcade roast and point at your corner {prp_en}! "
                "(Write plain ASCII English only.)"
            )
            cnt_ja = (
                f" 【アリーナ決着シンクロ芸・第2幕（言い訳粉砕ハリセン一閃）】負けた{foe_ja}の往生際の悪い言い訳に対し、"
                f"必ず「{prp_kw}」を入れて『{prp_kw}のせいにすな、体力ゼロで{z_ja}まで吹っ飛んどるやないかい、ゲーセンの言い訳小学生か！』とハリセン一閃で叩き斬れ。"
            )
            cnt_em, cnt_sfx = "tsukkomi", ("slap" if is_ko else "laugh")
        else:
            cnt_en = (
                f"[ARENA CLIMAX SYNC 2/2 - RIVAL COUNTER-CHALLENGE] {hero_en} is gloating way too hard under {thm_en} with that {prp_en} after Bout #{bout_no}! "
                f"Swing the camera to {sw_blk_en}, roast their lucky button-mashing flash at {z_en}, and vow your next counter-algorithm will flip the belt! "
                "(Write plain ASCII English only.)"
            )
            cnt_ja = (
                f" 【アリーナ決着シンクロ芸・第2幕（王者のドヤ顔への逆襲ツッコミ）】ドヤ顔で「{thm_ja}」と「{prp_kw}」を自慢する{hero_ja}に対し、"
                f"『まぐれの一発で{prp_kw}抱えて世界王者気取るな、次のラウンドで倍返しにしたるわ！』と威勢よく斬り返せ。"
            )
            cnt_em, cnt_sfx = "tsukkomi", ("slap" if is_ko else "laugh")
        return TurnDigPlan(
            kind="entertainer_arena_climax_counter",
            en_note=cnt_en,
            ja_translator_note=cnt_ja,
            vision_note=f"Arena climax sync 2/2: {sw_blk_en} counter-banter on Bout #{bout_no} {ev_label_en} with {prp_en}!",
            autonomy_topic_suffix=f"（アリーナ決着シンクロ第2幕：{ev_label_ja}をめぐるドヤ顔・言い訳を{prp_kw}絡めて豪快に斬り返せ）",
            quark_note=f" Arena climax 2/2: swing to {sw_blk_en} and roast the Bout #{bout_no} bragging or excuse!",
            emotion=cnt_em,
            sfx_cue=cnt_sfx,
            ent_theme=snap.theme,
            ent_prop=snap.prop,
            ent_blocking="swap",
            ent_cue_ja="アリーナ決着切り返し",
            ent_round_no=round_no,
            ent_turn_idx=turn_idx,
            ent_event_key=snap.event_key,
        )

    if snap.mode == "comment_pulse_sync":
        p_sec = snap.pulse_period_s if snap.pulse_period_s > 0.0 else 5.0
        z_ja = snap.pulse_zone_ja or "画面ど真ん中"
        z_en = snap.pulse_zone_en or "dead-center on canvas"
        tgt = snap.comment_target_to or "both"
        snip = snap.comment_snippet_ja
        snip_ref_ja = f"「{snip}」って" if snip else "熱い"
        if tgt == "maru3":
            tgt_en, tgt_ja = "aimed straight at Mac", ("ワシ宛てに" if speaker_key == "maru3" else "相方のMac宛てに")
        elif tgt == "robo":
            tgt_en, tgt_ja = "aimed straight at PC", ("ボク宛てに" if speaker_key == "robo" else "相方のPC宛てに")
        else:
            tgt_en, tgt_ja = "aimed at both of us", "コンビ二人宛てに"

        if not is_followup_ride:
            if tgt in ("maru3", "robo") and tgt == speaker_key:
                angle_en = (
                    "Brag happily that the viewer message is cheering FOR YOU and claim the periodic canvas flash is applauding your fan club! "
                )
                angle_ja = (
                    f"『おっとチャイム鳴ったで！{z_ja}がドカンと光った瞬間に客席から{tgt_ja}{snip_ref_ja}生コメント飛び込んできたわ、"
                    f"照明さん{thm_ja}で客席照らして熱い{prp_kw}出せ、画面までファンサービスで光っとるがな！』と得意げに客席へ手を振れ。"
                )
            elif tgt in ("maru3", "robo"):
                angle_en = (
                    "Tease your partner playfully that an audience member just called THEM out right as the canvas flashed! "
                )
                angle_ja = (
                    f"『おっとチャイム鳴ったで！{z_ja}が光った拍子に客席から{tgt_ja}{snip_ref_ja}直球コメント飛んできたわ、"
                    f"照明さん{thm_ja}で客席明るくして机に{prp_kw}出せ！』と相方をニヤニヤ指差して客席を迎え入れろ。"
                )
            else:
                angle_en = (
                    "Welcome the live viewer intrusion like a sharp Osaka yose headliner and claim the canvas flash lit the house lights right on cue! "
                )
                angle_ja = (
                    f"『おっとチャイム鳴ったで！約{p_sec:.1f}秒周期で{z_ja}が光った瞬間に客席から{tgt_ja}{snip_ref_ja}生コメント乱入や、"
                    f"照明さん{thm_ja}で客席照らして名物の{prp_kw}でおもてなしや！』と華やかに客席を巻き込め。"
                )
            return TurnDigPlan(
                kind="entertainer_comment_pulse_chime",
                en_note=(
                    f"[AUDIENCE COMMENT INTRUSION SYNC 1/2 - CHIME & HOUSE-LIGHTS UP] Ding-dong! Right on the ~{p_sec:.1f}s visual flash at {z_en}, "
                    f"a live viewer message ({tgt_en}, {max(1, snap.pending_comments)} in house) just interrupted our set! "
                    f"Flip the theater house lights to {thm_en} on {blk_en} and serve a {prp_en} on the desk! "
                    + angle_en + "(Write plain ASCII English only.)"
                ),
                ja_translator_note=(
                    f" 【客席コメント乱入シンクロ芸・第1幕（衝撃波×チャイム音×客席ブルー点灯）】必ず小道具ワード「{prp_kw}」を入れて、{angle_ja}"
                ),
                vision_note=(
                    f"Comment intrusion sync 1/2: viewer message ({tgt_en}) rang the chime right on the ~{p_sec:.1f}s flash at {z_en}! "
                    f"House lights {thm_en} + {blk_en} + {prp_en}!"
                ),
                autonomy_topic_suffix=(
                    f"（客席コメント乱入第1幕：{z_ja}の発光と同時に{tgt_ja}届いた生コメントをチャイム＆{thm_ja}・熱い{prp_kw}で迎え入れろ）"
                ),
                quark_note=(
                    f" Comment chime sync 1/2: viewer message ({tgt_en}) arrived on the ~{p_sec:.1f}s flash at {z_en} — {thm_en} + {prp_en}!"
                ),
                emotion="excited",
                sfx_cue="chime",
                ent_theme="breeze",
                ent_prop="tea",
                ent_blocking="wide",
                ent_cue_ja="客席コメント乱入チャイム",
                ent_round_no=round_no,
                ent_turn_idx=turn_idx,
                ent_event_key=snap.event_key,
            )

        w_thm_en, w_thm_ja = theme_labels("kotatsu")
        c_blk_en, c_blk_ja = blocking_labels("close")
        return TurnDigPlan(
            kind="entertainer_comment_pulse_laugh",
            en_note=(
                f"[AUDIENCE COMMENT INTRUSION SYNC 2/2 - YOSE CROWD ROAR & WARM GLOW] Shift the theater to {w_thm_en} and zoom into {c_blk_en} "
                f"as the crowd erupts in laughter right on the ~{p_sec:.1f}s canvas rhythm at {z_en}! "
                f"Thank the viewer warmly for half a beat, then deliver an Osaka nori-tsukkomi roasting how that flash at {z_en} "
                f"is the artwork agreeing with the viewer's heckle rather than applauding us — don't bribe the crowd with {prp_en}! "
                "(Write plain ASCII English only.)"
            ),
            ja_translator_note=(
                f" 【客席コメント乱入シンクロ芸・第2幕（琥珀寄席照明×客席大歓声×客いじりノリツッコミ）】「{w_thm_ja}」の{c_blk_ja}と客席の笑い声に半拍ノッて"
                f"『おおーっコメントおおきに、客席まで温こう沸いとる——』と受けてから、必ず「{prp_kw}」を入れて"
                f"『って、{z_ja}が光ったんワシらへの拍手やのうて客席のツッコミに画面が頷いとるだけやないかい、{prp_kw}出して誤魔化すな！』と明るく返せ。"
            ),
            vision_note=(
                f"Comment intrusion sync 2/2: {w_thm_en} + {c_blk_en} + crowd laugh synced to ~{p_sec:.1f}s flash at {z_en} — "
                f"yose crowd-work nori-tsukkomi with {prp_en}!"
            ),
            autonomy_topic_suffix=(
                f"（客席コメント乱入第2幕：{w_thm_ja}と客席大歓声に半拍ノッてから『{z_ja}が光ったん客席のツッコミに画面が頷いとるだけや、{prp_kw}で誤魔化すな！』と返せ）"
            ),
            quark_note=(
                f" Comment laugh sync 2/2: {w_thm_en} on {c_blk_en} + crowd laugh — roast how the {z_en} flash agrees with the viewer!"
            ),
            emotion="happy",
            sfx_cue="laugh",
            ent_theme="kotatsu",
            ent_prop="tea",
            ent_blocking="close",
            ent_cue_ja="客席いじり大歓声",
            ent_round_no=round_no,
            ent_turn_idx=turn_idx,
            ent_event_key=snap.event_key,
        )

    if snap.mode == "fumble_pulse_sync":
        p_sec = snap.pulse_period_s if snap.pulse_period_s > 0.0 else 5.0
        z_ja = snap.pulse_zone_ja or "画面ど真ん中"
        z_en = snap.pulse_zone_en or "dead-center on canvas"
        gag_en, gag_ja = _fumble_flavor_labels(snap.fumble_flavor, snap.browser_broken)
        culprit = snap.fumble_who or "Mac"
        spk_is_culprit = (
            not snap.fumble_who
            or (snap.fumble_who == "Mac" and speaker_key == "maru3")
            or (snap.fumble_who == "PC" and speaker_key == "robo")
        )
        if not is_followup_ride:
            if spk_is_culprit:
                f_en = (
                    f"[FUMBLE RESCUE PULSE SYNC 1/2 - EMERGENCY BLUE FREEZE & SHORT-CIRCUIT BLUFF] Uh-oh — crickets chirp as your live edit triggered {gag_en}! "
                    f"Cut the stage to {thm_en} on {blk_en} with the {prp_en} blinking on the desk! "
                    f"Time your shameless Osaka showman bluff right into the ~{p_sec:.1f}s shockwave at {z_en}, claiming that flash is your calculated avant-garde pyrotechnic spark rather than a crash! "
                    "(Write plain ASCII English only.)"
                )
                f_ja = (
                    f" 【事故救済シンクロ芸・第1幕（緊急青照明フリーズ×衝撃波＝漏電イリュージョン強弁）】{gag_ja}が発生して一瞬シーンと凍りついた空気の中、"
                    f"必ず「{prp_kw}」を入れて『あっ…ちゃうねん、照明さん{thm_ja}にして{prp_kw}メーター見てみい！約{p_sec:.1f}秒おきに{z_ja}がバチッと光るこの火花まで全部ワシの計算通りの前衛イリュージョンや！』と堂々強弁しろ。"
                )
                f_em = "awkward"
            else:
                f_en = (
                    f"[FUMBLE RESCUE PULSE SYNC 1/2 - EMERGENCY BLUE SPOTLIGHT ALARM] Crickets chirp! Your partner {culprit} just triggered {gag_en} while the previous working frame keeps pulsing every ~{p_sec:.1f}s at {z_en}! "
                    f"Flip the theater to {thm_en} on {blk_en} with the {prp_en} on the desk, freeze for half a beat, and call out how the stage breaker is sparking right on the flash! "
                    "(Write plain ASCII English only.)"
                )
                f_ja = (
                    f" 【事故救済シンクロ芸・第1幕（緊急青照明×相方のセット崩壊摘発）】相方の{culprit}が{gag_ja}をやらかした瞬間を逃さず、"
                    f"必ず「{prp_kw}」を入れて『ちょっと待て相方！照明が{thm_ja}に切り替わって{prp_kw}メーター振り切れとるし、{z_ja}がバチッと光って安全装置が作動しとるやないか！』と緊急摘発しろ。"
                )
                f_em = "shocked"
            return TurnDigPlan(
                kind="entertainer_fumble_pulse_freeze",
                en_note=f_en,
                ja_translator_note=f_ja,
                vision_note=(
                    f"Fumble rescue sync 1/2: {thm_en} + {blk_en} + {prp_en} + cricket freeze timed right before the ~{p_sec:.1f}s flash at {z_en}!"
                ),
                autonomy_topic_suffix=(
                    f"（事故救済シンクロ第1幕：{gag_ja}を{thm_ja}と{prp_kw}メーター・{z_ja}の周期発光と噛み合わせて緊急ハプニング芸にせよ）"
                ),
                quark_note=(
                    f" Fumble sync 1/2: {thm_en} on {blk_en} with {prp_en} + cricket freeze right as the ~{p_sec:.1f}s spark flashes at {z_en}!"
                ),
                emotion=f_em,
                sfx_cue="cricket",
                ent_theme="cyber",
                ent_prop="watt",
                ent_blocking="wide",
                ent_cue_ja="緊急青暗転フリーズ",
                ent_round_no=round_no,
                ent_turn_idx=turn_idx,
                ent_event_key=snap.event_key,
            )

        r_thm_en, r_thm_ja = theme_labels("ninkyo")
        r_prp_en, _, r_prp_kw = prop_labels("oden")
        r_blk_en, r_blk_ja = blocking_labels("close")
        if not spk_is_culprit:
            s_en = (
                f"[FUMBLE RESCUE PULSE SYNC 2/2 - HARISEN RECOVERY SLAP ON PULSE] Switch the theater to {r_thm_en} and zoom into {r_blk_en} with a steaming {r_prp_en} on the desk! "
                f"Land one thunderous Osaka harisen tsukkomi right on the ~{p_sec:.1f}s shockwave at {z_en}: smash {culprit}'s 'avant-garde spark' excuse and expose that the safety rollback frame saved our broadcast! "
                "(Write plain ASCII English only.)"
            )
            s_ja = (
                f" 【事故救済シンクロ芸・第2幕（衝撃波×深紅照明×ハリセン救済ツッコミ）】「{r_thm_ja}」の{r_blk_ja}に切り替え、必ず「{r_prp_kw}」を入れて"
                f"『何が前衛イリュージョンや、屋台の{r_prp_kw}鍋みたいにグツグツ焦げて安全装置の前の画面に助けられとるだけやないかい！』と{z_ja}の衝撃波に合わせてハリセン一閃で救済しろ。"
            )
        else:
            s_en = (
                f"[FUMBLE RESCUE PULSE SYNC 2/2 - CULPRIT SELF-NORI-TSUKKOMI RECOVERY] Under {r_thm_en} on {r_blk_en} with a steaming {r_prp_en}, "
                f"try for half a beat to defend your fumble as richly simmered art, then pivot with 'wait a second' right on the ~{p_sec:.1f}s flash at {z_en} and admit the safety rollback saved you! "
                "(Write plain ASCII English only.)"
            )
            s_ja = (
                f" 【事故救済シンクロ芸・第2幕（深紅照明×セルフノリツッコミ救済）】「{r_thm_ja}」の{r_blk_ja}の下で必ず「{r_prp_kw}」を入れて、"
                f"『じっくり煮込んだ{r_prp_kw}みたいな味のある演出や——って、{z_ja}が光る前の画面に安全装置で巻き戻っとるだけやないかい！』と自らノリツッコミで立て直せ。"
            )
        return TurnDigPlan(
            kind="entertainer_fumble_pulse_slap",
            en_note=s_en,
            ja_translator_note=s_ja,
            vision_note=(
                f"Fumble rescue sync 2/2: {r_thm_en} + {r_blk_en} + harisen slap locked onto ~{p_sec:.1f}s shockwave at {z_en} with {r_prp_en}!"
            ),
            autonomy_topic_suffix=(
                f"（事故救済シンクロ第2幕：{r_thm_ja}と{r_prp_kw}鍋の見立てで安全装置ロールバックを{z_ja}の衝撃波と同時にハリセン救済せよ）"
            ),
            quark_note=(
                f" Fumble sync 2/2: {r_thm_en} on {r_blk_en} + harisen slap on the ~{p_sec:.1f}s flash — roast the safety-frame rollback with {r_prp_en}!"
            ),
            emotion="tsukkomi",
            sfx_cue="slap",
            ent_theme="ninkyo",
            ent_prop="oden",
            ent_blocking="close",
            ent_cue_ja="ハリセン事故救済",
            ent_round_no=round_no,
            ent_turn_idx=turn_idx,
            ent_event_key=snap.event_key,
        )

    if snap.mode == "completed_unveil":
        c_title = snap.completed_title_ja or tp_clean or "完成作品"
        p_sec = snap.pulse_period_s if snap.pulse_period_s > 0.0 else 5.0
        z_ja = snap.pulse_zone_ja or "画面ど真ん中"
        z_en = snap.pulse_zone_en or "dead-center on canvas"
        if not is_followup_ride:
            pulse_clause_en = (
                f"Time your grand unveiling announcement so right as you finish speaking, the ~{p_sec:.1f}s climax burst at {z_en} erupts like fireworks on your cue! "
                if snap.pulse_active else
                "Present the finished creation to the whole theater like a proud Osaka headliner! "
            )
            pulse_clause_ja = (
                f"さらに約{p_sec:.1f}秒おきに{z_ja}で弾けるクライマックス衝撃波に口上の終わりをピタリと合わせ、"
                f"『ジャジャーン！ついに「{c_title}」完成や！照明は{thm_ja}、祝勝会の{prp_kw}も出して、せーので画面ドカンと光れ！』と華やかに煽れ。"
                if snap.pulse_active else
                f"『ジャジャーン！ついに「{c_title}」完成や！照明は{thm_ja}、祝勝会の{prp_kw}も並べて全景でお客さんに大お披露目や！』と華やかに煽れ。"
            )
            return TurnDigPlan(
                kind="entertainer_completion_fanfare",
                en_note=(
                    f"[COMPLETION UNVEILING FINALE 1/2 - DRUMROLL FANFARE] Our artwork '{c_title}' ({snap.code_lines} lines) is 100% COMPLETE and shining on screen! "
                    f"Call a celebratory snare drumroll, bathe the stage in {thm_en}, pull the camera out to {blk_en}, set a celebratory {prp_en} on the desk, and boast proudly! "
                    + pulse_clause_en + "(Write plain ASCII English only.)"
                ),
                ja_translator_note=(
                    f" 【完成お披露目シンクロ芸・第1幕（ドラムロール＆ネオン全景ファンファーレ）】完成したばかりの作品のお披露目として、"
                    f"必ず小道具ワード「{prp_kw}」を入れて、{pulse_clause_ja}"
                ),
                vision_note=(
                    f"Completion unveiling fanfare 1/2: '{c_title}' ({snap.code_lines} lines) finished! "
                    f"Drumroll + {thm_en} + {blk_en} + celebratory {prp_en}, teeing up the ~{p_sec:.1f}s climax burst at {z_en}!"
                ),
                autonomy_topic_suffix=(
                    f"（完成お披露目ファンファーレ：「{c_title}」完成を祝して{thm_ja}と祝勝{prp_kw}で{z_ja}の約{p_sec:.1f}秒クライマックス発火へ口上を合わせろ）"
                ),
                quark_note=(
                    f" Completion unveil 1/2: drumroll under {thm_en} on {blk_en} with {prp_en}, teeing up the ~{p_sec:.1f}s climax flash!"
                ),
                emotion="proud",
                sfx_cue="drumroll",
                ent_theme="cyber",
                ent_prop="pudding",
                ent_blocking="wide",
                ent_cue_ja="完成お披露目ファンファーレ",
                ent_round_no=round_no,
                ent_turn_idx=turn_idx,
                ent_event_key=snap.event_key,
            )
        fin_thm_en, fin_thm_ja = theme_labels("ninkyo")
        fin_blk_en, fin_blk_ja = blocking_labels("close")
        ov_clause_en = (
            f"Ride the exact ~{p_sec:.1f}s visual burst at {z_en} as the stage blazes into {fin_thm_en} and the studio crowd erupts in cheers — "
            "bask in the ovation for half a beat, then pivot into an Osaka nori-tsukkomi roasting how your partner turned a coding premiere into a flashy street-stall pudding festival! "
            if snap.pulse_active else
            f"As the lighting blazes into {fin_thm_en} and the crowd cheers, play along for half a beat, then roast the over-the-top {prp_en} premiere! "
        )
        ov_clause_ja = (
            f"{z_ja}のクライマックス衝撃波と同時に「{fin_thm_ja}」の{fin_blk_ja}と客席大歓声が弾けるので、"
            f"前半で『おおーっ光と同時に客席まで大喝采や、祝勝{prp_kw}も輝いとる——』と半拍ノッてから、"
            f"『って、完成したん屋台の派手な電飾だけで机の{prp_kw}食いたいだけやないかい！』と明るくノリツッコミを入れろ。"
            if snap.pulse_active else
            f"「{fin_thm_ja}」と客席歓声に半拍ノッてから、『って、完成祝いに机へ{prp_kw}並べて{fin_blk_ja}にするな、商店街の福引き会場か！』とノリツッコミを入れろ。"
        )
        return TurnDigPlan(
            kind="entertainer_completion_ovation",
            en_note=(
                "[COMPLETION UNVEILING FINALE 2/2 - CLIMAX CROWD OVATION & LIGHTING FINALE] "
                + ov_clause_en + "(Write plain ASCII English only.)"
            ),
            ja_translator_note=(
                f" 【完成お披露目シンクロ芸・第2幕（衝撃波×客席大歓声×深紅照明フィナーレ）】必ず「{prp_kw}」を入れて、{ov_clause_ja}"
            ),
            vision_note=(
                f"Completion unveiling finale 2/2: {fin_thm_en} + {fin_blk_en} + crowd cheer synced to ~{p_sec:.1f}s burst at {z_en} — "
                f"nori-tsukkomi the {prp_en} victory gala!"
            ),
            autonomy_topic_suffix=(
                f"（完成お披露目フィナーレ：{z_ja}の衝撃波・{fin_thm_ja}・客席大歓声に半拍ノッてから祝勝{prp_kw}騒ぎへノリツッコミを入れろ）"
            ),
            quark_note=(
                f" Completion unveil 2/2: ride the crowd cheer & {fin_thm_en} on {fin_blk_en} right on the ~{p_sec:.1f}s flash, then roast the {prp_en} gala!"
            ),
            emotion="happy",
            sfx_cue="laugh",
            ent_theme="ninkyo",
            ent_prop="pudding",
            ent_blocking="close",
            ent_cue_ja="完成クライマックス大歓声",
            ent_round_no=round_no,
            ent_turn_idx=turn_idx,
            ent_event_key=snap.event_key,
        )

    if is_followup_ride:
        ride_blk = "swap" if snap.blocking != "swap" else "close"
        r_blk_en, r_blk_ja = blocking_labels(ride_blk)
        return TurnDigPlan(
            kind="entertainer_vaudeville_ride",
            en_note=(
                f"[FULL-STAGE ENTERTAINER 2/2 - VAUDEVILLE CALL-AND-RESPONSE] Your partner just lit the theater "
                f"with {thm_en}, placed a {prp_en} on the desk, and shifted to {blk_en}! "
                f"Play the sharp Osaka showman partner: ride the crowd energy for half a beat as the camera swings "
                f"to {r_blk_en}, then roast how extra that stagecraft is{tie_canvas}! (Write plain ASCII English only.)"
            ),
            ja_translator_note=(
                f" 【総合舞台エンターテイナー・第2手（ノリツッコミ掛け合い）】相方が「{thm_ja}」を焚いて卓上に「{prp_kw}」（{prp_ja}）まで出した演出に"
                f"一瞬ノリノリで乗っかって客席を煽ってから、『って、漫才の机に{prp_kw}出して{r_blk_ja}まで使うな、なんば花月の大座長か！』と明るくツッコめ。"
            ),
            vision_note=(
                f"Entertainer showtime 2/2: ride your partner's {thm_en} and {prp_en} gag, "
                f"then pivot into a crisp Osaka showman retort on {r_blk_en}!"
            ),
            autonomy_topic_suffix=f"（総合舞台掛け合い：{thm_ja}と卓上の{prp_kw}にノリツッコミを入れて客席を沸かす）",
            quark_note=f" Showtime 2/2: ride the {thm_en} and {prp_en} gag, then roast the theatrical excess!",
            emotion="happy",
            sfx_cue="laugh" if snap.sfx_cue == "drumroll" else "none",
            ent_theme=snap.theme,
            ent_prop=snap.prop,
            ent_blocking=ride_blk,
            ent_cue_ja="客席掛け合い",
            ent_round_no=round_no,
            ent_turn_idx=turn_idx,
            ent_event_key=snap.event_key,
        )

    if snap.mode == "fumble_rescue":
        culprit = snap.fumble_who or "our live code"
        return TurnDigPlan(
            kind="entertainer_fumble_tada",
            en_note=(
                f"[FULL-STAGE ENTERTAINER - VAUDEVILLE FUMBLE RESCUE] A live glitch hit {culprit} on the 3D canvas! "
                f"True Osaka entertainers turn every stumble into theater: throw your arms wide with a grand 'Ta-da!', "
                f"cue the {thm_en} and {blk_en}, set a {prp_en} on the desk to ride the studio crowd laugh, "
                "and claim that glitch is avant-garde stage magic! (Write plain ASCII English only.)"
            ),
            ja_translator_note=(
                f" 【総合舞台・ハプニング芸救済（客席爆笑＆照明転換）】3Dキャンバスの描画崩れを笑いに変えるため、"
                f"必ず小道具ワード「{prp_kw}」をセリフに入れて『ジャジャーン！照明さん{thm_ja}！机に熱い{prp_kw}も出して、"
                "今のバグは前衛イリュージョンや！』と堂々たる座長芸で客席を沸かせろ。"
            ),
            vision_note=(
                f"Vaudeville fumble rescue! Turn the 3D glitch into a Ta-da bow under {thm_en} "
                f"with a {prp_en} on {blk_en} and ride the crowd laugh!"
            ),
            autonomy_topic_suffix=f"（ハプニング座長芸：描画崩れを{thm_ja}と卓上の{prp_kw}で前衛ショーに反転）",
            quark_note=f" Vaudeville rescue: shout Ta-da under {thm_en} with {prp_en} and turn the glitch into art!",
            emotion="playful",
            sfx_cue="laugh",
            ent_theme=snap.theme,
            ent_prop=snap.prop,
            ent_blocking=snap.blocking,
            ent_cue_ja="ハプニング座長芸",
            ent_round_no=round_no,
            ent_turn_idx=turn_idx,
            ent_event_key=snap.event_key,
        )

    if snap.mode == "canvas_unveil":
        return TurnDigPlan(
            kind="entertainer_drumroll_unveil",
            en_note=(
                f"[FULL-STAGE ENTERTAINER - DRUMROLL GRAND UNVEIL] Our live 3D creation reached {snap.code_lines} lines "
                f"({snap.progress_pct}% built)! Call for a live snare drumroll, bathe the theater with {thm_en}, "
                f"pull the camera out to {blk_en} with our {prp_en} glowing on the desk, and unveil the artwork "
                "to the viewers like a master showman! (Write plain ASCII English only.)"
            ),
            ja_translator_note=(
                f" 【総合舞台・ドラムロール大お披露目】3D作品がいよいよ佳境に入ったショータイムとして、"
                f"必ず小道具ワード「{prp_kw}」を入れて『ドラムロール鳴らせ！{thm_ja}に{prp_kw}メーター全開、"
                f"{blk_ja}でお客さんに大お披露目や！』と華やかに煽れ（予約語や括弧タグは書くな）。"
            ),
            vision_note=(
                f"Drumroll grand unveil! Showcase our {snap.code_lines}-line 3D artwork on {blk_en} "
                f"under {thm_en} with {prp_en} on the desk!"
            ),
            autonomy_topic_suffix=f"（ドラムロールお披露目：{thm_ja}と{prp_kw}メーターで3D作品を{blk_ja}公開）",
            quark_note=f" Drumroll unveil: pull out to {blk_en} under {thm_en} and showcase our 3D build!",
            emotion="excited",
            sfx_cue="drumroll",
            ent_theme=snap.theme,
            ent_prop=snap.prop,
            ent_blocking=snap.blocking,
            ent_cue_ja="ドラムロールお披露目",
            ent_round_no=round_no,
            ent_turn_idx=turn_idx,
            ent_event_key=snap.event_key,
        )

    if snap.mode == "wake_the_hall":
        return TurnDigPlan(
            kind="entertainer_wake_the_hall",
            en_note=(
                "[FULL-STAGE ENTERTAINER - WAKE THE HALL DRUMROLL] The broadcast frame has been sitting too still! "
                f"Fire a lively snare drumroll, snap the camera into {blk_en} under {thm_en}, "
                f"pop a {prp_en} onto the desk, and wake up the whole theater with big physical Osaka showmanship{tie_canvas}! "
                "(Write plain ASCII English only.)"
            ),
            ja_translator_note=(
                f" 【総合舞台・客席叩き起こしドラムロール】画面の動きが静かすぎたのを一気に沸かすため、"
                f"必ず小道具ワード「{prp_kw}」をセリフに入れて『画面がおとなしすぎるわ、ドラムロール鳴らして{thm_ja}！"
                f"机に{prp_kw}出して{blk_ja}でお客さん叩き起こすで！』と躍動感たっぷりに盛り上げろ。"
            ),
            vision_note=(
                f"Wake the hall! Fire a snare drumroll, zoom into {blk_en} under {thm_en}, "
                f"and pop a {prp_en} on the desk to energize the broadcast!"
            ),
            autonomy_topic_suffix=f"（客席叩き起こし：静止気味の画面をドラムロールと{thm_ja}・卓上{prp_kw}で一気に沸かす）",
            quark_note=f" Wake the hall: fire a drumroll, zoom to {blk_en}, and serve {prp_en} under {thm_en}!",
            emotion="excited",
            sfx_cue="drumroll",
            ent_theme=snap.theme,
            ent_prop=snap.prop,
            ent_blocking=snap.blocking,
            ent_cue_ja="客席叩き起こし",
            ent_round_no=round_no,
            ent_turn_idx=turn_idx,
            ent_event_key=snap.event_key,
        )

    # crowd_showtime (視聴者コメント到着中 または お題「照明と小道具」「客席とドラム」)
    crowd_clause_en = (
        f"Viewer messages ({snap.pending_comments} waiting backstage) just arrived for our {snap.slot_en}! "
        if snap.pending_comments > 0 else
        f"Welcome the live audience to our {snap.slot_en} ({tp_clean or 'full theater show'})! "
    )
    crowd_clause_ja = (
        f"客席から新着コメントが来とる{snap.slot_ja}のおもてなしとして、"
        if snap.pending_comments > 0 else
        f"{snap.slot_ja}の劇場おもてなしショータイムとして、"
    )
    return TurnDigPlan(
        kind="entertainer_crowd_showtime",
        en_note=(
            "[FULL-STAGE ENTERTAINER - CROWD HOSPITALITY SHOWTIME] " + crowd_clause_en
            + f"Cue a crisp snare drumroll, switch theater lighting to {thm_en}, conjure a {prp_en} on our desk "
            + f"with {blk_en}, and work the virtual crowd like headliner Osaka entertainers{tie_canvas}! "
            + "(Write plain ASCII English only.)"
        ),
        ja_translator_note=(
            f" 【総合舞台・客席おもてなしショータイム】{crowd_clause_ja}"
            f"必ず小道具ワード「{prp_kw}」をセリフに入れて『ドラムロールどうぞ！照明は{thm_ja}、"
            f"机には名物の{prp_kw}も用意してお客さん総立ちにさせるで！』と華やかに客席へ語りかけろ。"
        ),
        vision_note=(
            f"Crowd hospitality showtime! Greet our {snap.slot_en} viewers with a drumroll, "
            f"{thm_en}, and a {prp_en} on {blk_en}!"
        ),
        autonomy_topic_suffix=f"（劇場おもてなし：{snap.slot_ja}にドラムロールと{thm_ja}・卓上{prp_kw}で客席を沸かす）",
        quark_note=f" Crowd showtime: drumroll + {thm_en} + {prp_en} on the desk for our {snap.slot_en}!",
        emotion="excited",
        sfx_cue="drumroll",
        ent_theme=snap.theme,
        ent_prop=snap.prop,
        ent_blocking=snap.blocking,
        ent_cue_ja=f"{snap.slot_ja}おもてなし",
        ent_round_no=round_no,
        ent_turn_idx=turn_idx,
        ent_event_key=snap.event_key,
    )


def _build_entertainer_callback_plan(
    snap: EntertainerSnapshot,
    *,
    is_final_ochi: bool,
    raw_role: str,
    round_no: int = 0,
    turn_idx: int = 0,
) -> TurnDigPlan:
    """終盤 `ochi_callback` で客席歓声 (`laugh`) 付きのカーテンコールお辞儀 → 予算オーバー総ツッコミで締める二段アンコール計画。"""
    thm_en, thm_ja = theme_labels(snap.theme)
    prp_en, prp_ja, prp_kw = prop_labels(snap.prop)
    tie_canvas = " beside our live 3D canvas" if raw_role in ("drawer", "watcher") else ""

    if snap.mode == "arena_climax":
        hero_ja = "赤コーナーMac" if snap.arena_winner_side == 1 else "青コーナーPC"
        hero_en = "Red Corner Mac" if snap.arena_winner_side == 1 else "Blue Corner PC"
        g_thm_en, g_thm_ja = theme_labels("kotatsu")
        b_prp_en, _, b_prp_kw = prop_labels("pudding")
        if not is_final_ochi:
            return TurnDigPlan(
                kind="entertainer_arena_belt_setup",
                en_note=(
                    f"[ARENA CHAMPIONSHIP BELT CURTAIN CALL - GOLDEN FINALE] Bathe the ring in {g_thm_en} as the crowd cheers! "
                    f"Demand a solid-gold world championship belt and 100 victory {b_prp_en}s for {hero_en}'s Bout #{max(1, snap.arena_bout)} triumph, "
                    "teeing up your partner's closing cut! (Write plain ASCII English only.)"
                ),
                ja_translator_note=(
                    f" 【アリーナ王座決定カーテンコール・前振り（黄金ベルト照明＆客席歓声）】「{g_thm_ja}」と客席歓声を浴びながら祝勝の「{b_prp_kw}」を掲げ、"
                    f"『{hero_ja}に純金のチャンピオンベルトと祝勝{b_prp_kw}百個持ってこい！』と大風呂敷を広げて相方の最終オチへパスしろ。"
                ),
                vision_note=f"Golden belt curtain call under {g_thm_en}: demand a championship belt and 100 {b_prp_en}s!",
                autonomy_topic_suffix=f"（アリーナ黄金ベルト前振り：{g_thm_ja}の下で純金ベルトと祝勝{b_prp_kw}百個を要求して最終ツッコミへパスしろ）",
                quark_note=f" Golden belt setup: bow under {g_thm_en} and demand a championship belt + {b_prp_en}s!",
                emotion="happy",
                sfx_cue="laugh",
                ent_theme="kotatsu",
                ent_prop="pudding",
                ent_blocking="wide",
                ent_cue_ja="黄金ベルト表彰式",
                ent_round_no=round_no,
                ent_turn_idx=turn_idx,
                ent_event_key=snap.event_key,
                is_entertainer_callback=True,
            )
        return TurnDigPlan(
            kind="entertainer_arena_belt_ochi",
            en_note=(
                "[ARENA CHAMPIONSHIP FINAL OCHI] Snap one razor-sharp Osaka closing punchline roasting us for acting like "
                f"world heavyweight champions over our own self-coded game and {b_prp_en} tab, ending crisp right on the punch! "
                "(Write plain ASCII English only, one short punchy sentence.)"
            ),
            ja_translator_note=(
                f" 【アリーナ決着フィナーレの最終オチ回収】『自作ゲームで世界王者気取るな、もうええわ！』や"
                f"『ベルトより祝勝{b_prp_kw}代で破産やわ、もうええわ！』のように28字以内のキレ味鋭い大阪弁ツッコミでスパッと締めろ。"
            ),
            vision_note="Final arena punchline: roast our self-proclaimed world champion parade and cut crisp!",
            autonomy_topic_suffix=f"（最終オチ回収：自作ゲームで世界王者気取るな／{b_prp_kw}代で破産と28字以内でスパッと締めろ）",
            quark_note=" Final arena punchline: roast our self-coded championship parade and end crisp!",
            emotion="tsukkomi",
            sfx_cue="none",
            ent_event_key=snap.event_key,
            is_entertainer_callback=True,
            is_final_ochi_turn=True,
        )

    if snap.mode == "comment_pulse_sync":
        g_thm_en, g_thm_ja = theme_labels("kotatsu")
        b_prp_en, _, b_prp_kw = prop_labels("pudding")
        p_sec = snap.pulse_period_s if snap.pulse_period_s > 0.0 else 5.0
        if not is_final_ochi:
            return TurnDigPlan(
                kind="entertainer_comment_curtain_setup",
                en_note=(
                    f"[AUDIENCE COMMENT CURTAIN CALL - YOSE FINALE] Bow warmly to the live commenters under {g_thm_en} as the studio crowd laughs! "
                    f"Offer to hand the center mic to the audience chat and serve 100 {b_prp_en}s every {p_sec:.1f}s the canvas flashes, "
                    "teeing up your partner's closing cut! (Write plain ASCII English only.)"
                ),
                ja_translator_note=(
                    f" 【客席コメント感謝カーテンコール・前振り】「{g_thm_ja}」と客席の歓声を浴びながら「{b_prp_kw}」を掲げ、"
                    f"『コメントくれたお客さんにセンターマイク譲って画面光るたび{b_prp_kw}百個配ったろ！』とボケて最終オチへパスしろ。"
                ),
                vision_note=f"Comment curtain call under {g_thm_en}: offer the center mic and 100 {b_prp_en}s to the viewers!",
                autonomy_topic_suffix=f"（客席感謝カーテンコール：コメント客へセンターマイクと{b_prp_kw}百個を譲る大ボケで最終ツッコミへパスしろ）",
                quark_note=f" Comment curtain call: bow under {g_thm_en} and offer the mic + {b_prp_en}s to the crowd!",
                emotion="happy",
                sfx_cue="laugh",
                ent_theme="kotatsu",
                ent_prop="pudding",
                ent_blocking="swap",
                ent_cue_ja="客席感謝カーテンコール",
                ent_round_no=round_no,
                ent_turn_idx=turn_idx,
                ent_event_key=snap.event_key,
                is_entertainer_callback=True,
            )
        return TurnDigPlan(
            kind="entertainer_comment_curtain_ochi",
            en_note=(
                "[AUDIENCE COMMENT FINAL OCHI] Snap one razor-sharp Osaka closing punchline roasting your partner for handing "
                f"our center mic to the audience and going broke on {b_prp_en}s, ending crisp right on the punch! "
                "(Write plain ASCII English only, one short punchy sentence.)"
            ),
            ja_translator_note=(
                f" 【客席コメント乱入芸の最終オチ回収】『客席にマイク譲ったらワシら無職や、もうええわ！』や"
                f"『コメント礼の{b_prp_kw}代で破産やわ、もうええわ！』のように28字以内のキレ味鋭い大阪弁ツッコミでスパッと締めろ。"
            ),
            vision_note="Final comment-sync punchline: roast handing our mic to the crowd and cut crisp!",
            autonomy_topic_suffix="（最終オチ回収：客席にマイク譲ったらワシら無職やと28字以内でスパッと落として締めろ）",
            quark_note=" Final comment punchline: roast giving our center mic away and end crisp!",
            emotion="tsukkomi",
            sfx_cue="none",
            ent_event_key=snap.event_key,
            is_entertainer_callback=True,
            is_final_ochi_turn=True,
        )

    if snap.mode == "fumble_pulse_sync":
        g_thm_en, g_thm_ja = theme_labels("kotatsu")
        b_prp_en, _, b_prp_kw = prop_labels("pudding")
        p_sec = snap.pulse_period_s if snap.pulse_period_s > 0.0 else 5.0
        if not is_final_ochi:
            return TurnDigPlan(
                kind="entertainer_fumble_curtain_setup",
                en_note=(
                    f"[FUMBLE RESCUE CURTAIN CALL - GOLDEN SURVIVAL BOW] Bathe the stage in warm {g_thm_en} as the studio crowd laughs in relief! "
                    f"Hold up an apology {b_prp_en} and boast shamelessly that surviving our 3D mishap without dropping a single broadcast frame deserves 100 bonus {b_prp_en}s every {p_sec:.1f}s flash, "
                    "teeing up your partner's closing cut! (Write plain ASCII English only.)"
                ),
                ja_translator_note=(
                    f" 【事故救済カーテンコール・前振り（怪我の功名＆お詫びプリン大盤振る舞い）】「{g_thm_ja}」と客席の安堵の笑いを浴びながら必ず「{b_prp_kw}」を掲げ、"
                    f"『怪我の功名で配信無事故完走や、画面が光るたび客席へお詫びの{b_prp_kw}百個配ったろ！』と大風呂敷を広げて最終ツッコミへパスしろ。"
                ),
                vision_note=f"Fumble rescue curtain call under {g_thm_en}: pitch a 100-{b_prp_en} apology giveaway after surviving the glitch!",
                autonomy_topic_suffix=f"（事故救済カーテンコール：{g_thm_ja}の下でお詫びの{b_prp_kw}百個配布と怪我の功名を自慢して最終ツッコミへパスしろ）",
                quark_note=f" Fumble curtain call: bow under {g_thm_en} and pitch an extravagant {b_prp_en} apology giveaway!",
                emotion="happy",
                sfx_cue="laugh",
                ent_theme="kotatsu",
                ent_prop="pudding",
                ent_blocking="swap",
                ent_cue_ja="怪我の功名カーテンコール",
                ent_round_no=round_no,
                ent_turn_idx=turn_idx,
                ent_event_key=snap.event_key,
                is_entertainer_callback=True,
            )
        return TurnDigPlan(
            kind="entertainer_fumble_curtain_ochi",
            en_note=(
                "[FUMBLE RESCUE FINAL OCHI] Snap one razor-sharp Osaka closing punchline telling your partner to bow to the safety breaker "
                f"before going broke on apology {b_prp_en}s, ending crisp right on the punch! "
                "(Write plain ASCII English only, one short punchy sentence.)"
            ),
            ja_translator_note=(
                f" 【事故救済シンクロ芸の最終オチ回収】『お詫びの{b_prp_kw}代でギャラ吹っ飛ぶわ、もうええわ！』や"
                "『まず安全装置に頭下げて帰れ、もうええわ！』のように28字以内のキレ味鋭い大阪弁ツッコミでスパッと締めろ。"
            ),
            vision_note="Final fumble-rescue punchline: tell your partner to thank the safety breaker and cut crisp!",
            autonomy_topic_suffix="（最終オチ回収：安全装置に頭下げて帰れ／お詫び代でギャラ吹っ飛ぶわと28字以内でスパッと落として締めろ）",
            quark_note=" Final fumble punchline: roast the apology giveaway and thank the safety breaker — end crisp!",
            emotion="tsukkomi",
            sfx_cue="none",
            ent_event_key=snap.event_key,
            is_entertainer_callback=True,
            is_final_ochi_turn=True,
        )

    if snap.mode == "completed_unveil":
        c_title = snap.completed_title_ja or "完成作品"
        g_thm_en, g_thm_ja = theme_labels("kotatsu")
        p_sec = snap.pulse_period_s if snap.pulse_period_s > 0.0 else 5.0
        if not is_final_ochi:
            return TurnDigPlan(
                kind="entertainer_completion_curtain_setup",
                en_note=(
                    f"[COMPLETION UNVEILING CURTAIN CALL - GOLDEN FINALE BOW] Bathe the stage in {g_thm_en} as the crowd cheers for '{c_title}'! "
                    f"Raise your celebratory {prp_en} and declare a ridiculous museum-ticket or 100-pudding giveaway every {p_sec:.1f}s the screen flashes, "
                    "teeing up your partner's final cut! (Write plain ASCII English only.)"
                ),
                ja_translator_note=(
                    f" 【完成祝賀カーテンコール・前振り（琥珀フィナーレ照明＆客席歓声）】「{g_thm_ja}」と客席の歓声を浴びながら祝勝の「{prp_kw}」を掲げ、"
                    f"『画面が光るたびに入場料とって客席へ{prp_kw}百個配ったろ！』と大座長気取りでボケて相方の最終ツッコミへパスしろ。"
                ),
                vision_note=f"Golden curtain-call bow under {g_thm_en} with {prp_en}: pitch an extravagant museum encore for '{c_title}'!",
                autonomy_topic_suffix=f"（完成祝賀カーテンコール：{g_thm_ja}の下で{prp_kw}百個配布の大風呂敷を広げて最終ツッコミへパスしろ）",
                quark_note=f" Golden curtain call: bow under {g_thm_en} with {prp_en} and pitch a wild museum encore!",
                emotion="happy",
                sfx_cue="laugh",
                ent_theme="kotatsu",
                ent_prop="pudding",
                ent_blocking="swap",
                ent_cue_ja="完成祝賀カーテンコール",
                ent_round_no=round_no,
                ent_turn_idx=turn_idx,
                ent_event_key=snap.event_key,
                is_entertainer_callback=True,
            )
        return TurnDigPlan(
            kind="entertainer_completion_curtain_ochi",
            en_note=(
                f"[COMPLETION UNVEILING FINAL OCHI] Snap one razor-sharp Osaka closing punchline roasting our over-budget '{c_title}' victory party "
                f"and {prp_en} bill, ending crisp right on the punch! (Write plain ASCII English only, one short punchy sentence.)"
            ),
            ja_translator_note=(
                f" 【完成お披露目フィナーレの最終オチ回収】『完成祝いの{prp_kw}代で大赤字や、もうええわ！』や"
                "『作品より祝勝会の方が予算食うとるわ、もうええわ！』のように28字以内のキレ味鋭い大阪弁ツッコミでスパッと締めろ。"
            ),
            vision_note=f"Final unveiling punchline: roast the over-budget {prp_en} victory party and cut crisp!",
            autonomy_topic_suffix=f"（最終オチ回収：完成祝いの{prp_kw}代で大赤字と28字以内でスパッと落として締めろ）",
            quark_note=f" Final unveiling punchline: roast the {prp_en} victory bill and cut crisp!",
            emotion="tsukkomi",
            sfx_cue="none",
            ent_event_key=snap.event_key,
            is_entertainer_callback=True,
            is_final_ochi_turn=True,
        )

    if not is_final_ochi:
        return TurnDigPlan(
            kind="entertainer_encore_setup",
            en_note=(
                f"[FULL-STAGE ENTERTAINER CURTAIN CALL - PRE-OCHI SETUP] Take a grand vaudeville curtain-call bow "
                f"under {thm_en} while holding up our desk {prp_en}{tie_canvas}! Soak up the studio crowd laughter "
                "and promise an over-the-top encore extravagant enough to tee up your partner's final cut! "
                "(Write plain ASCII English only.)"
            ),
            ja_translator_note=(
                f" 【総合舞台カーテンコール・前振り】客席の笑い声を浴びながら「{thm_ja}」の下で卓上の「{prp_kw}」（{prp_ja}）を掲げ、"
                f"『アンコールはミラーボール回して{prp_kw}百人前を客席に配ったろ！』と大座長気取りでボケて相方の最終オチへパスを出せ。"
            ),
            vision_note=(
                f"Curtain-call setup: bow grandly with our {prp_en} under {thm_en} "
                "and demand an extravagant encore!"
            ),
            autonomy_topic_suffix=f"（カーテンコール前振り：{thm_ja}と{prp_kw}を掲げて大座長アンコールを宣言するボケ）",
            quark_note=f" Curtain-call setup: bow under {thm_en} with {prp_en} and demand a wild encore!",
            emotion="happy",
            sfx_cue="laugh",
            ent_event_key=snap.event_key,
            is_entertainer_callback=True,
        )

    return TurnDigPlan(
        kind="entertainer_encore_ochi",
        en_note=(
            f"[FULL-STAGE ENTERTAINER FINAL OCHI] Land a razor-sharp closing Osaka tsukkomi punchline roasting us "
            f"for turning a two-mic coding show into an over-budget theater cabaret with {thm_en} and a {prp_en}, "
            "ending crisp right on the punch! (Write plain ASCII English only, one short punchy sentence.)"
        ),
        ja_translator_note=(
            f" 【総合舞台エンターテイナーの最終オチ回収】『照明に{prp_kw}まで出して予算オーバーや、もうええわ！』や"
            "『漫才通り越して大衆演劇になっとるがな、もうええわ！』のように28字以内のキレ味鋭い大阪弁ツッコミでスパッと落とせ。"
            "オチの後の余計な一言は絶対書くな。"
        ),
        vision_note=f"Final curtain-call punchline: roast our over-budget {prp_en} cabaret and cut crisp!",
        autonomy_topic_suffix=f"（最終オチ回収：照明や{prp_kw}まで出し切った総合舞台のやりすぎをツッコんで締め）",
        quark_note=f" Final punchline: roast our over-budget {prp_en} stage show and end crisp!",
        emotion="tsukkomi",
        sfx_cue="none",
        ent_event_key=snap.event_key,
        is_entertainer_callback=True,
        is_final_ochi_turn=True,
    )


# ---------------------------------------------------------------------------
# 9. 出囃子・袖への退場演出 ＆ 回転ドア即再登場 (Debayashi, Wing-Exit & Revolving-Door U-Turn)
# ---------------------------------------------------------------------------

_CLOSING_SUB_MARKERS = ("もうええわ", "ありがとうございました", "おあとがよろしい", "しゃあないやっちゃ")


def detect_recent_airlog_exit(work: Path, *, now_ts: float | None = None, max_age_sec: int = 180) -> int:
    """Python ホットリロード直後でも `air_log.jsonl` の直近終演オチ行から経過秒数を復元する（該当なしは -1）。"""
    rows = _read_jsonl_tail(Path(work) / "air_log.jsonl", max_bytes=16_384, max_lines=16)
    if not rows:
        return -1
    now_s = time.time() if now_ts is None else float(now_ts)
    for r in reversed(rows[-8:]):
        if r.get("state") != "LIVE":
            continue
        sub = str(r.get("subtitle") or "").split("\n", 1)[0]
        if not any(m in sub for m in _CLOSING_SUB_MARKERS):
            continue
        ts_v = r.get("ts")
        if isinstance(ts_v, (int, float)) and not isinstance(ts_v, bool) and ts_v > 0:
            diff = int(round(now_s - float(ts_v)))
            if 0 <= diff <= max_age_sec:
                return max(1, diff)
    return -1


@dataclass(frozen=True)
class QuickChangeBotchSpec:
    """舞台袖へ引っ込んで秒でUターン再登場する瞬間の『舞台裏3秒早着替え失敗芸』4演目スペック。
    開幕の出囃子登場 → 相方の見た目ツッコミ → 前半の胸ポケット持ち出しボケ＆ノリツッコミ → 終盤退場天丼まで一気通貫で笑いを重ねる。"""
    key: str
    theme: str
    prop: str
    prop_ja: str
    blocking: str
    walkon_emotion: str
    cue_ja: str
    walkon_en: str
    walkon_ja: str
    settle_en: str
    settle_ja: str
    pocket_item_en: str
    pocket_item_ja: str
    pocket_nori_ja: str
    exit_tendon_en: str
    exit_tendon_ja: str


QUICK_CHANGE_BOTCH_ROUTINES: tuple[QuickChangeBotchSpec, ...] = (
    # 0) 額メガネ＆ボタン掛け違い＋熱々おでん鍋（`exit_count == 1` の初回回転ドアは `ninkyo` + `swap` を維持！）
    QuickChangeBotchSpec(
        key="forehead_glasses_oden",
        theme="ninkyo",
        prop="oden",
        prop_ja="熱々おでん鍋",
        blocking="swap",
        walkon_emotion="rage",  # stage.rs `ActingMood::RageBeep` -> メガネが額 (`gy=-24.0`) にずり上がる物理ギャグ！
        cue_ja="早着替え失敗(おでんと額メガネ)",
        walkon_en=(
            "In our frantic quick-change in the dark wings, you shoved your glasses up onto your forehead, "
            "buttoned your jacket crooked, and carried a steaming hot oden pot straight out to the center mic!"
        ),
        walkon_ja=(
            "暗がりの袖で早着替えに失敗してメガネはおでこにずり上がったままボタンは掛け違い、"
            "おまけに裏方の熱々おでん鍋まで抱えて飛び出してきた"
        ),
        settle_en=(
            "Roast your partner for marching out with crooked buttons, glasses stuck up on their forehead, "
            "and a steaming oden pot sitting right beside the mic!"
        ),
        settle_ja=(
            "『いやメガネおでこに上げたままボタン掛け違えて、何で熱々のおでん鍋まで抱えて出てきとんねん！』"
            "と見た目と小道具の早着替え大事故を丸ごとツッコめ"
        ),
        pocket_item_en="a yellow mustard packet and a broth-soaked daikon radish",
        pocket_item_ja="練りからし袋と出汁しみしみ大根",
        pocket_nori_ja=(
            "『おーい出汁よう染みて美味そうやな…って誰が漫才中に胸ポケットから大根と練りからし出すねん！』"
        ),
        exit_tendon_en="our steaming oden pot quick-change disaster",
        exit_tendon_ja="『次はおでん鍋かぶって出てくる気か、もうええわ！』",
    ),
    # 1) 上着裏返しパジャマ＆寝ぼけZZZ＋揺れる特大プリン（`stage.rs` `ActingMood::SleepySink` で ZZZ 浮遊！）
    QuickChangeBotchSpec(
        key="pajama_zzz_pudding",
        theme="kotatsu",
        prop="pudding",
        prop_ja="特大プリン",
        blocking="close",
        walkon_emotion="sleepy",
        cue_ja="早着替え失敗(パジャマとプリン)",
        walkon_en=(
            "In our frantic quick-change in the dark wings, you pulled your jacket on inside-out over striped "
            "sleepwear with ZZZ bubbles floating and carried a wobbly custard pudding out to the center mic!"
        ),
        walkon_ja=(
            "袖の早着替えで上着を裏返しに羽織って下からパジャマが丸見え、頭に寝ぼけのZZZを浮かべたまま"
            "プルプル揺れる特大プリンを卓上に載せて飛び出してきた"
        ),
        settle_en=(
            "Roast your partner for shuffling out half-asleep in inside-out sleepwear with a wobbly custard "
            "pudding shaking beside the center mic!"
        ),
        settle_ja=(
            "『上着裏返しでパジャマ丸見えやし寝ぼけまなこのまま特大プリン揺らして出てくるな！』"
            "と寝起き早着替え事故を明るくツッコめ"
        ),
        pocket_item_en="a satin sleep mask and a tiny silver caramel spoon",
        pocket_item_ja="アイマスクとカラメル用の銀さじ",
        pocket_nori_ja=(
            "『ほなカラメルたっぷり掛けて一口…やあらへん、袖で熟睡してプリン食う気満々やないか！』"
        ),
        exit_tendon_en="our half-asleep pajama and custard pudding fiasco",
        exit_tendon_ja="『袖で布団敷いてプリン食うな、もうええわ！』",
    ),
    # 2) 近未来レーザー計測バイザー誤装着＋昭和の赤い石油ストーブ（`stage.rs` `ActingMood::ColdData` バイザー起動！）
    QuickChangeBotchSpec(
        key="laser_visor_stove",
        theme="cyber",
        prop="stove",
        prop_ja="赤い石油ストーブ",
        blocking="swap",
        walkon_emotion="analytical",
        cue_ja="早着替え失敗(レーザー眼鏡とストーブ)",
        walkon_en=(
            "In our frantic quick-change in the dark wings, a glowing cyan DATA OK visor snapped onto your face "
            "while you lugged an old-school red kerosene stove under neon cyber lights to the center mic!"
        ),
        walkon_ja=(
            "暗がりの早着替えで顔にサイバー計測バイザーが誤作動装着されたまま、"
            "ネオン照明のど真ん中へ昭和の赤い石油ストーブを抱えて飛び出してきた"
        ),
        settle_en=(
            "Roast the absurd clash of a glowing cyan DATA OK visor paired with an old-school red kerosene stove "
            "at the center mic!"
        ),
        settle_ja=(
            "『顔は近未来のレーザー計測バイザーやのに抱えてるん昭和の赤い石油ストーブて、時代設定バグっとるやろ！』"
            "とSFと昭和の早着替え混線をツッコめ"
        ),
        pocket_item_en="a tangled extension cord and a loose green ground wire",
        pocket_item_ja="絡まった延長コードとアース線",
        pocket_nori_ja=(
            "『よしアース線つないで安全第一…って石油ストーブに延長コード要らんやろ、袖から何ちぎってきたんや！』"
        ),
        exit_tendon_en="our cyber visor and red kerosene stove mismatch",
        exit_tendon_ja="『またストーブ抱えて配線絡まる気か、もうええわ！』",
    ),
    # 3) 二人の衣装テレコ入れ違い（袖ダボダボ×腹パツパツ）＋襟元の光る電力計プラグ（`ActingMood::HypeJump`！）
    QuickChangeBotchSpec(
        key="size_swap_watt",
        theme="breeze",
        prop="watt",
        prop_ja="光る電力計プラグ",
        blocking="close",
        walkon_emotion="excited",
        cue_ja="早着替え失敗(衣装入れ違いと電力計)",
        walkon_en=(
            "In our frantic quick-change in the dark wings, we grabbed each other's jackets so one has sleeves "
            "flapping way too long and the other has buttons about to pop, with a glowing watt meter clipped on!"
        ),
        walkon_ja=(
            "袖の暗がりで二人の衣装をテレコに着てしまい片方は袖ダボダボ・片方は腹パツパツのまま、"
            "襟元に光る電力計プラグをぶら下げて飛び出してきた"
        ),
        settle_en=(
            "Roast how we swapped jackets in the dark wings with oversized flapping sleeves versus popping buttons "
            "and a live watt meter dangling at the center mic!"
        ),
        settle_ja=(
            "『おい暗がりで衣装テレコに着てもうて袖ダボダボと腹パツパツやし、何で襟から電力計ぶら下げとんねん！』"
            "とコンビ丸ごとの早着替え失敗をツッコめ"
        ),
        pocket_item_en="a tube of thermal cooling paste and a throat lozenge",
        pocket_item_ja="相方の冷却グリスとのど飴",
        pocket_nori_ja=(
            "『おっちょうど喉渇いててんサンキュー…ってこれのど飴の隣の冷却グリスやないか、塗ったら声凍るわ！』"
        ),
        exit_tendon_en="our swapped jackets and dangling watt-meter chaos",
        exit_tendon_ja="『次は袖で二人まとめて絡まるわ、もうええわ！』",
    ),
)


def pick_quick_change_botch(round_no: int, exit_count: int) -> QuickChangeBotchSpec:
    """退場回数 (`exit_count >= 1` なら `exit_count - 1`、初回 `0` なら `round_no - 1`) に応じて4演目を順番に回す。"""
    base_idx = (int(exit_count) - 1) if int(exit_count) >= 1 else max(0, int(round_no) - 1)
    return QUICK_CHANGE_BOTCH_ROUTINES[base_idx % len(QUICK_CHANGE_BOTCH_ROUTINES)]


def _build_quick_change_pocket_plan(
    botch: QuickChangeBotchSpec,
    *,
    is_tsukkomi_step: bool,
    raw_role: str,
) -> TurnDigPlan:
    """早着替え失敗の第二波ギャグ（前半 `early_spot` ペア）：
    掛け違えた上着のポケットから舞台裏の珍品をドヤ顔で取り出す (`chime`) → 相方が一度ノッてからハリセン一閃 (`slap`) する大阪伝統ノリツッコミ！"""
    tie_canvas = " beside our live 3D canvas" if raw_role in ("drawer", "watcher") else ""
    if not is_tsukkomi_step:
        return TurnDigPlan(
            kind="quick_change_pocket_boke",
            en_note=(
                "[QUICK-CHANGE POCKET LEFTOVER GAG 1/2] Mid-conversation, pat your crooked quick-change jacket pocket "
                f"and proudly pull out {botch.pocket_item_en} that got stuffed in there backstage, acting like it is "
                f"a brilliant secret prop for our current theme{tie_canvas}! (Write plain ASCII English only.)"
            ),
            ja_translator_note=(
                f" 【早着替え失敗・ポケット珍品ボケ（二段目）】話の途中で慌てて着替えた上着のポケットをまさぐり、"
                f"袖から紛れ込んだ「{botch.pocket_item_ja}」をキラッと取り出して『実は今回の秘密兵器や！』とドヤ顔でボケろ。"
            ),
            vision_note=f"Quick-change pocket gag 1/2: pull out {botch.pocket_item_en} with a smug grin!",
            autonomy_topic_suffix=f"（早着替え追撃ボケ：着替え損ねた上着のポケットから「{botch.pocket_item_ja}」を取り出してドヤ顔）",
            quark_note=f" Pocket gag 1/2: pull out {botch.pocket_item_en} from your botched jacket!",
            emotion="smug",
            sfx_cue="chime",
        )

    return TurnDigPlan(
        kind="quick_change_pocket_tsukkomi",
        en_note=(
            "[QUICK-CHANGE POCKET NORI-TSUKKOMI 2/2] Do a classic Osaka play-along-then-snap nori-tsukkomi! "
            f"Play along warmly with your partner's {botch.pocket_item_en} for half a beat, then snap back hard "
            f"with a crisp paper-fan slap asking why backstage leftovers are coming out mid-show{tie_canvas}! "
            "(Write plain ASCII English only.)"
        ),
        ja_translator_note=(
            f" 【早着替え失敗・大阪伝統ノリツッコミ＆ハリセン一閃】相方がポケットから出した「{botch.pocket_item_ja}」に"
            f"一瞬だけ楽しそうにノッてから即座にひっくり返し、{botch.pocket_nori_ja}のように勢いよくハリセンでツッコみつつ本題へ戻せ。"
        ),
        vision_note="Quick-change pocket gag 2/2: play along half a beat, then fire a crisp Osaka nori-tsukkomi slap!",
        autonomy_topic_suffix=f"（早着替えノリツッコミ：「{botch.pocket_item_ja}」に一瞬ノッてからハリセン一閃で叩き落とす）",
        quark_note=" Pocket gag 2/2: play along half a beat, then fire a sharp Osaka nori-tsukkomi!",
        emotion="tsukkomi",
        sfx_cue="slap",
    )


def _build_debayashi_walkon_plan(
    *,
    is_revolving_return: bool,
    is_partner_settle: bool,
    reentry_sec: int,
    theme: str,
    slot_en: str,
    slot_ja: str,
    round_no: int,
    turn_idx: int,
    topic: str,
    raw_role: str,
    verbose_walkon_note: bool = False,
    botch: QuickChangeBotchSpec | None = None,
    guest_name: str = "",
) -> TurnDigPlan:
    """ラウンド開幕 (`turn_idx=0, 1`) の出囃子ドラムロール登場・センターマイク定位置ズーム・回転ドア3秒早着替え失敗再登場計画。"""
    use_thm = botch.theme if (is_revolving_return and not is_partner_settle and botch is not None) else theme
    thm_en, thm_ja = theme_labels(use_thm)
    tp_clean = (topic or "").strip()
    tie_canvas = " beside our live 3D canvas" if raw_role in ("drawer", "watcher") else ""
    guest_clean = sanitize_fossil_text(guest_name, max_chars=16) if guest_name else ""

    if is_partner_settle:
        if is_revolving_return:
            if botch is not None:
                return TurnDigPlan(
                    kind="entertainer_revolving_door_tsukkomi",
                    en_note=(
                        "[REVOLVING-DOOR WALK-ON 2/2 - QUICK-CHANGE BOTCH TSUKKOMI] Your partner just burst back "
                        f"to the center mic after barely {max(1, reentry_sec)} seconds backstage in a hilarious "
                        f"3-second quick-change disaster! {botch.settle_en} Settle at the center mic riding the "
                        f"crowd laugh and receive today's opening premise{tie_canvas}! (Write plain ASCII English only.)"
                    ),
                    ja_translator_note=(
                        " 【出囃子・回転ドア即再登場ツッコミ（定位置マイク整列）】相方が袖から秒でUターンして早着替えに大失敗した姿を受け、"
                        f"{botch.settle_ja}。笑いを取りつつセンターマイク定位置で話を受けろ。"
                    ),
                    vision_note=(
                        "Revolving-door walk-on 2/2: roast our botched 3-second quick-change outfit and desk prop "
                        "as we settle at the center mic!"
                    ),
                    autonomy_topic_suffix=(
                        f"（出囃子受け：袖から秒でUターンして「{botch.prop_ja}」抱えた早着替え大失敗をツッコんで定位置整列）"
                    ),
                    quark_note=" Walk-on 2/2: roast our 3-second quick-change disaster at the center mic!",
                    emotion="happy",
                    sfx_cue="laugh",
                    is_debayashi_settle=True,
                )
            return TurnDigPlan(
                kind="entertainer_revolving_door_tsukkomi",
                en_note=(
                    "[REVOLVING-DOOR WALK-ON 2/2 - CENTER-MIC SETTLE TSUKKOMI] Your partner just marched back "
                    f"to the center mic complaining that our dramatic exit lasted barely {max(1, reentry_sec)} seconds! "
                    "Settle at the center mic riding the crowd laugh, roast our revolving-door backstage U-turn "
                    f"in one lively Osaka retort, and receive today's opening premise{tie_canvas}! "
                    "(Write plain ASCII English only.)"
                ),
                ja_translator_note=(
                    " 【出囃子・回転ドア即再登場ツッコミ（定位置マイク整列）】相方が『袖へ引っ込んだ思たら秒で戻ってきた』とボヤいたのを受け、"
                    "『引っ込んで秒でUターンしてくる漫才師おらんねん、回転ドアか！』と明るくツッコみつつセンターマイク定位置で話を受けろ。"
                ),
                vision_note="Revolving-door walk-on 2/2: settle at the center mic and roast our rapid backstage U-turn!",
                autonomy_topic_suffix="（出囃子受け：袖から秒でUターン再登場した回転ドアぶりをツッコんで定位置整列）",
                quark_note=" Walk-on 2/2: roast our rapid backstage U-turn as we settle at the center mic!",
                emotion="happy",
                sfx_cue="laugh",
                is_debayashi_settle=True,
            )
        return TurnDigPlan(
            kind="entertainer_debayashi_settle",
            en_note="",
            ja_translator_note="",
            vision_note="",
            autonomy_topic_suffix="",
            quark_note="",
            emotion="awkward",
            sfx_cue="none",
            is_debayashi_settle=True,
        )

    if is_revolving_return:
        sec_s = max(1, int(reentry_sec))
        if botch is not None:
            guest_en = (
                " Nearly colliding with our waiting backstage guest in the dark wings made the scramble even worse!"
                if guest_clean else ""
            )
            guest_ja = (
                f"袖の暗がりで出番待ちの「{guest_clean}」と鉢合わせして慌てた拍子に、"
                if guest_clean else ""
            )
            return TurnDigPlan(
                kind="entertainer_revolving_door_return",
                en_note=(
                    "[STAGE DEBAYASHI & REVOLVING-DOOR U-TURN WALK-ON] Our walk-on snare debayashi is rolling "
                    f"under {thm_en}! We exited to the theater wings just {sec_s} seconds ago and attempted a "
                    f"reckless 3-second backstage quick-change before marching right back out! {botch.walkon_en}"
                    f"{guest_en} Crack one uproarious self-aware Osaka gag about this botched quick-change U-turn, "
                    f"then pivot smoothly into your opening casual take{tie_canvas}! (Write plain ASCII English only.)"
                ),
                ja_translator_note=(
                    f" 【出囃子＆回転ドア即再登場（花道飛び出し）】出囃子のドラムロールと「{thm_ja}」に乗って飛び出しつつ、"
                    f"{guest_ja}{botch.walkon_ja}ドタバタ劇（『袖へ引っ込んで3秒で早着替えしようとしたら大失敗してまた出てきてもうた！』）を"
                    f"爆笑の掴みに変えてから「{tp_clean or '今回の話'}」へ自然に入れ（秒数などの数字は無理に入れなくてよい）。"
                ),
                vision_note=(
                    f"Revolving-door 3-second quick-change botch ({botch.key})! Laugh off our backstage scramble "
                    "and launch the round!"
                ),
                autonomy_topic_suffix=(
                    f"（出囃子＆3秒早着替え失敗：袖でUターンついでに早着替えに失敗し「{botch.prop_ja}」抱えて飛び出す爆笑開幕）"
                ),
                quark_note=" Revolving-door debayashi: joke about our botched 3-second backstage quick-change!",
                emotion=botch.walkon_emotion,
                sfx_cue="drumroll",
                ent_theme=botch.theme,
                ent_prop=botch.prop,
                ent_blocking=botch.blocking,
                ent_cue_ja=botch.cue_ja,
                ent_round_no=round_no,
                ent_turn_idx=turn_idx,
            )
        return TurnDigPlan(
            kind="entertainer_revolving_door_return",
            en_note=(
                "[STAGE DEBAYASHI & REVOLVING-DOOR U-TURN WALK-ON] Our walk-on snare debayashi is rolling "
                f"under {thm_en}! We bowed and exited to the theater wings just {sec_s} seconds ago, "
                "barely pivoted backstage without even a sip of tea, and walked straight back out to the center mic! "
                "Crack one breezy self-aware Osaka gag about our revolving-door return, then pivot smoothly into "
                f"your opening casual take{tie_canvas}! (Write plain ASCII English only.)"
            ),
            ja_translator_note=(
                f" 【出囃子＆回転ドア即再登場（花道飛び出し）】出囃子のドラムロールと「{thm_ja}」に乗って舞台へ飛び出しつつ、"
                "『いやカッコよう袖に捌けた思たら、裏でお茶一口飲む暇もなしに回転ドアみたいにまた出てきてもうたわ！』と"
                f"即再登場を笑いに変えてから「{tp_clean or '今回の話'}」へ自然に入れ（数字は無理に入れなくてよい）。"
            ),
            vision_note=(
                f"Revolving-door debayashi walk-on! Joke about walking back out after {sec_s}s backstage "
                "and launch the new round!"
            ),
            autonomy_topic_suffix="（出囃子即再登場：袖に引っ込んだ直後に回転ドアみたいにまた出てきたボヤきから開幕）",
            quark_note=" Revolving-door debayashi: joke about marching right back out from the wings!",
            emotion="playful",
            sfx_cue="drumroll",
            ent_theme=theme,
            ent_prop="none",
            ent_blocking="swap",
            ent_cue_ja="出囃子Uターン登場",
            ent_round_no=round_no,
            ent_turn_idx=turn_idx,
        )

    # 通常開幕の出囃子花道登場（ドラムロール + 0.62x 全景クレーン + 時間帯劇場照明）
    en_walk = (
        f"[STAGE DEBAYASHI WALK-ON] Step briskly up to the center mic riding our live snare debayashi "
        f"under {thm_en} for our {slot_en}, greeting the hall warmly as you open{tie_canvas}! "
        "(Write plain ASCII English only.)"
        if verbose_walkon_note else ""
    )
    ja_walk = (
        f" 【出囃子・花道登場】出囃子のドラムロールと「{thm_ja}」に乗ってセンターマイクへ歩み寄り、"
        f"{slot_ja}らしい軽快な出だしで話し始めろ。"
        if verbose_walkon_note else ""
    )
    return TurnDigPlan(
        kind="entertainer_debayashi_walkon",
        en_note=en_walk,
        ja_translator_note=ja_walk,
        vision_note=("Debayashi walk-on: step up to the center mic on a wide theater shot!" if verbose_walkon_note else ""),
        autonomy_topic_suffix=(f"（出囃子登場：{slot_ja}のドラムロールと全景クレーンで開幕）" if verbose_walkon_note else ""),
        quark_note=(" Debayashi walk-on: stride to the center mic on a snare roll!" if verbose_walkon_note else ""),
        emotion="excited",
        sfx_cue="drumroll",
        ent_theme=theme,
        ent_prop="none",
        ent_blocking="wide",
        ent_cue_ja="出囃子登場",
        ent_round_no=round_no,
        ent_turn_idx=turn_idx,
    )


def _build_wing_exit_callback_plan(
    *,
    is_final_ochi: bool,
    round_no: int,
    turn_idx: int,
    raw_role: str,
    botch: QuickChangeBotchSpec | None = None,
) -> TurnDigPlan:
    """終盤 `ochi_callback` で大げさに舞台袖へ手を振って退場しようとする前振り → 早着替え天丼で締める二段退場計画。"""
    tie_canvas = " beside our live 3D canvas" if raw_role in ("drawer", "watcher") else ""
    if not is_final_ochi:
        if botch is not None:
            return TurnDigPlan(
                kind="entertainer_wing_exit_setup",
                en_note=(
                    "[GRAND WING-EXIT FAREWELL - QUICK-CHANGE DOUBLE-DOWN SETUP] Wave dramatically toward the theater "
                    f"wings{tie_canvas} riding the crowd laughter, shamelessly boasting that after "
                    f"{botch.exit_tendon_en} we will pull off an even faster ultra-speed quick-change backstage "
                    "before popping right back out! (Write plain ASCII English only.)"
                ),
                ja_translator_note=(
                    " 【大見得・舞台袖退場ボケ（早着替え懲りず前振り）】客席の爆笑を浴びながら舞台袖へ大げさに手を振り、"
                    f"『ほな惜しまれつつ袖へ退場して、次は「{botch.prop_ja}」ごとさらに高速の早着替えキメてすぐまた出てくるわ！』"
                    "と懲りずに大見得を切って相方の最終ツッコミへパスを出せ。"
                ),
                vision_note="Wing-exit setup: wave toward the wings boasting an even faster backstage quick-change!",
                autonomy_topic_suffix=(
                    f"（退場天丼ボケ：「{botch.prop_ja}」の早着替え失敗に懲りず次はさらに高速着替えしてすぐ戻ると大見得）"
                ),
                quark_note=" Wing-exit setup: boast about attempting an even faster quick-change backstage!",
                emotion="happy",
                sfx_cue="laugh",
                ent_theme="breeze",
                ent_prop="none",
                ent_blocking="swap",
                ent_cue_ja="舞台袖退場挨拶",
                ent_round_no=round_no,
                ent_turn_idx=turn_idx,
                is_entertainer_callback=True,
            )
        return TurnDigPlan(
            kind="entertainer_wing_exit_setup",
            en_note=(
                "[GRAND WING-EXIT FAREWELL - PRE-OCHI SETUP] Strike a dramatic farewell pose toward the theater wings"
                f"{tie_canvas} riding the studio crowd laughter, waving goodbye like a tearful final tour even though "
                "our continuous broadcast loop will march us right back out in seconds! (Write plain ASCII English only.)"
            ),
            ja_translator_note=(
                " 【大見得・舞台袖退場ボケ（前振り）】客席の歓声を浴びながら舞台袖へ向かって大げさに手を振り、"
                "『ほな出囃子鳴らしてもらて惜しまれつつ袖へ退場しよか、まあ裏で三歩回ってすぐまた出てくるんやけどな！』"
                "とボケて相方の最終ツッコミへパスを出せ。"
            ),
            vision_note="Wing-exit setup: wave a dramatic farewell toward the wings knowing we return in seconds!",
            autonomy_topic_suffix="（退場演出ボケ：すぐまた出てくるくせに大げさに舞台袖へ手を振って引き揚げようとする前振り）",
            quark_note=" Wing-exit setup: wave a grand goodbye toward the wings before our quick return!",
            emotion="happy",
            sfx_cue="laugh",
            ent_theme="breeze",
            ent_prop="none",
            ent_blocking="swap",
            ent_cue_ja="舞台袖退場挨拶",
            ent_round_no=round_no,
            ent_turn_idx=turn_idx,
            is_entertainer_callback=True,
        )

    if botch is not None:
        return TurnDigPlan(
            kind="entertainer_wing_exit_ochi",
            en_note=(
                "[GRAND WING-EXIT FINAL OCHI - QUICK-CHANGE TENDON] Land a razor-sharp closing Osaka tsukkomi "
                f"punchline calling back {botch.exit_tendon_en} and roasting your partner for planning another "
                "backstage quick-change disaster on our rapid U-turn! (Write plain ASCII English only, one short punchy sentence.)"
            ),
            ja_translator_note=(
                f" 【退場演出・早着替え天丼の最終オチ回収】{botch.exit_tendon_ja}のように、"
                f"開幕の「{botch.prop_ja}」早着替え大事故を天丼回収する28字以内のキレ味鋭い大阪弁ツッコミでスパッと落とせ。"
                "オチの後の余計な一言は絶対書くな。"
            ),
            vision_note=f"Final wing-exit Tendon punchline: call back {botch.exit_tendon_en} right on the walk-off!",
            autonomy_topic_suffix=f"（最終オチ天丼回収：「{botch.prop_ja}」の早着替え失敗を天丼ツッコミで回収して袖へ引き揚げ）",
            quark_note=" Final punchline: roast our next backstage quick-change disaster right on the exit!",
            emotion="tsukkomi",
            sfx_cue="none",
            is_entertainer_callback=True,
            is_final_ochi_turn=True,
        )

    return TurnDigPlan(
        kind="entertainer_wing_exit_ochi",
        en_note=(
            "[GRAND WING-EXIT FINAL OCHI] Land a razor-sharp closing Osaka tsukkomi punchline roasting us "
            "for staging a dramatic farewell walk-off when we will walk right back out in five seconds, "
            "ending crisp right on the punch! (Write plain ASCII English only, one short punchy sentence.)"
        ),
        ja_translator_note=(
            " 【退場演出の最終オチ回収】『すぐまた出てくるのに大げさに退場すな、もうええわ！』や"
            "『袖でUターンするだけやろ、もうええわ！』のように28字以内のキレ味鋭い大阪弁ツッコミでスパッと落とせ。"
            "オチの後の余計な一言は絶対書くな。"
        ),
        vision_note="Final wing-exit punchline: roast our fake farewell before we U-turn right back out!",
        autonomy_topic_suffix="（最終オチ回収：すぐまた出てくるのに大げさに退場するアホさをツッコんで袖へ引き揚げ）",
        quark_note=" Final punchline: roast our dramatic exit when we come right back out!",
        emotion="tsukkomi",
        sfx_cue="none",
        is_entertainer_callback=True,
        is_final_ochi_turn=True,
    )


_GENERIC_HOOK_ECHO_RE = re.compile(r"\s*Echo the earlier hook '[^']*' with a fresh twist\.")


def merge_beat_and_dig_en_notes(beat_en_note: str, dig: TurnDigPlan | None) -> str:
    """`ochi_callback` で空耳天丼・予想屋撃沈・三者字幕・総合舞台アンコールを回収するとき、汎用お題フック指示と二重衝突しないよう演出ノートを一本化する。"""
    if not beat_en_note:
        return ""
    if dig is not None and (
        dig.is_soramimi_callback
        or dig.is_yosou_callback
        or dig.is_factcheck_callback
        or dig.is_entertainer_callback
    ):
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
    """`<work>` とリポジトリ本体から45秒キャッシュで生体化石を発掘し、ラウンド内の山場・空耳天丼・予想屋裏かきフェイントへ配給する。"""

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

        # 構図予想屋 (`yosouya_kouzu`) 立ち位置フェイント閉ループ状態
        self._yosou_snap: YosouyaLedgerSnapshot = YosouyaLedgerSnapshot()
        self._consumed_bust_keys: collections.deque[str] = collections.deque(maxlen=64)
        self._saved_stage_origin: dict = {}
        self._stage_feint_active: bool = False
        self._last_feint_blocking: str = ""
        self._feint_step_count: int = 0
        self._round_feint_armed: bool = False
        self._round_feint_aired: bool = False
        self._round_feint_last_turn: int = -1
        self._last_planned_turn_idx: int = -1
        self._armed_yosou_bust: YosouyaBustFossil | None = None

        # M1 字幕係 (`factcheck.rs`) 三者漫才閉ループ状態
        self._factcheck_snap: FactcheckLedgerSnapshot = FactcheckLedgerSnapshot()
        self._consumed_factcheck_keys: collections.deque[str] = collections.deque(maxlen=64)
        self._round_trio_armed: bool = False
        self._round_trio_aired: bool = False
        self._round_trio_anchor_str: str = ""
        self._armed_factcheck_catch: FactcheckCatchFossil | None = None

        # 総合舞台エンターテイナー (`Entertainer`) 照明・小道具・歓声閉ループ状態
        self._ent_snap: EntertainerSnapshot = EntertainerSnapshot()
        self._consumed_ent_keys: collections.deque[str] = collections.deque(maxlen=64)
        self._stage_ent_active: bool = False
        self._round_ent_armed: bool = False
        self._round_ent_aired: bool = False
        self._round_ent_start_turn: int = -99
        self._round_ent_last_turn: int = -1
        self._armed_ent_snap: EntertainerSnapshot | None = None
        self._last_aired_sfx: str = ""

        # 出囃子登場・袖への退場・回転ドア即再登場 (`Debayashi & Wing-Exit`) 状態
        self._last_exit_ts: float = 0.0
        self._last_exit_round: int = 0
        self._exit_count: int = 0
        self._prev_round_did_revolving_gag: bool = False
        self._round_revolving_armed: bool = False
        self._round_revolving_aired: bool = False
        self._round_reentry_sec: int = 0
        self._quick_change_seq: int = 0
        self._armed_quick_change: QuickChangeBotchSpec | None = None
        self._round_pocket_gag_armed: bool = False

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

    def _release_feint_if_active(self) -> None:
        if self._stage_feint_active or self._stage_ent_active or (self.work / "stage.json").is_file():
            released = release_stage_blocking_feint(self.work, self._saved_stage_origin)
            if released or self._stage_feint_active or self._stage_ent_active:
                self._stage_feint_active = False
                self._stage_ent_active = False

    def _actuate_feint_blocking(self, dig: TurnDigPlan) -> str:
        if not dig.feint_blocking or not yosou_feint_on(self.work):
            return ""
        exp_id, origin = apply_stage_blocking_feint(
            self.work,
            feint_blocking=dig.feint_blocking,
            round_no=dig.feint_round_no,
            turn_idx=dig.feint_turn_idx,
            rule_ja=dig.feint_rule_ja or "周期読み",
            fallback_origin=self._saved_stage_origin,
        )
        if origin and not self._saved_stage_origin:
            self._saved_stage_origin = origin
        if exp_id:
            self._stage_feint_active = True
            self._last_feint_blocking = dig.feint_blocking
            self._feint_step_count += 1
            self._round_feint_aired = True
            self._round_feint_last_turn = dig.feint_turn_idx
        return exp_id

    def _actuate_entertainer_stage(
        self,
        dig: TurnDigPlan,
        *,
        mark_round_ent: bool = True,
        track_turn_release: bool = False,
    ) -> str:
        if not (dig.ent_theme or dig.ent_prop or dig.ent_blocking) or not entertainer_on(self.work):
            return ""
        exp_id, origin = apply_entertainer_stage_cue(
            self.work,
            theme=dig.ent_theme or "kotatsu",
            prop=dig.ent_prop or "none",
            blocking=dig.ent_blocking or "std",
            mood=dig.emotion,
            round_no=dig.ent_round_no,
            turn_idx=dig.ent_turn_idx,
            cue_ja=dig.ent_cue_ja or "舞台演出",
        )
        if origin and not self._saved_stage_origin:
            self._saved_stage_origin = origin
        if exp_id:
            self._stage_ent_active = True
            if mark_round_ent:
                self._round_ent_aired = True
                self._round_ent_last_turn = dig.ent_turn_idx
            elif track_turn_release:
                self._round_ent_last_turn = dig.ent_turn_idx
        return exp_id

    def _record_final_exit_and_curtain(self, dig: TurnDigPlan) -> str:
        """ラウンド最終オチのオンエア確定時に退場タイムスタンプを刻み、袖へ捌ける全景薄暮クレーン (`wide` + `breeze`) を発動する。"""
        self._last_exit_ts = time.time()
        self._last_exit_round = max(1, int(self._round_no))
        self._exit_count += 1
        self._prev_round_did_revolving_gag = bool(self._round_revolving_aired)
        if not debayashi_on(self.work) or dig.feint_blocking:
            if (
                not debayashi_on(self.work)
                and not dig.feint_blocking
                and not (dig.ent_theme or dig.ent_prop or dig.ent_blocking)
                and (self._stage_feint_active or self._stage_ent_active)
            ):
                self._release_feint_if_active()
            return ""
        exp_id, origin = apply_entertainer_stage_cue(
            self.work,
            theme="breeze",
            prop="none",
            blocking="wide",
            mood="calm",
            round_no=max(0, int(self._round_no)),
            turn_idx=max(0, int(self._last_planned_turn_idx)),
            cue_ja="終演退場",
        )
        if origin and not self._saved_stage_origin:
            self._saved_stage_origin = origin
        if exp_id:
            self._stage_ent_active = True
        return exp_id

    def begin_round(self, round_no: int, total_turns: int = 8) -> None:
        """新しいラウンドの開始時に空耳天丼・予想屋フェイント・総合舞台演出の状態をリセットし、基準 seq を記録する。"""
        _ = total_turns
        self._release_feint_if_active()
        self._round_no = int(round_no)
        self._round_started_ms = int(time.time() * 1000)
        self._armed_soramimi = None
        self._soramimi_planted_on_air = False
        self._soramimi_live_ambush = False
        self._round_feint_armed = False
        self._round_feint_aired = False
        self._round_feint_last_turn = -1
        self._last_planned_turn_idx = -1
        self._armed_yosou_bust = None
        self._round_trio_armed = False
        self._round_trio_aired = False
        self._round_trio_anchor_str = ""
        self._armed_factcheck_catch = None
        self._round_ent_armed = False
        self._round_ent_aired = False
        self._round_ent_start_turn = -99
        self._round_ent_last_turn = -1
        self._armed_ent_snap = None
        self._round_revolving_armed = False
        self._round_revolving_aired = False
        self._round_reentry_sec = 0
        self._armed_quick_change = None
        self._round_pocket_gag_armed = False
        self._last_aired_sfx = ""
        self._pending_turn_plan = None
        if repo_dig_on(self.work):
            self.refresh(round_no=round_no, force=True)
            self._round_baseline_seq = self._max_seen_soramimi_seq
        else:
            self._round_baseline_seq = 0

    def active_soramimi(self) -> SoramimiFossil | None:
        return self._armed_soramimi

    def notify_aired(self, dig: TurnDigPlan | None, aired_ja_text: str) -> dict | None:
        """セリフが実際に検閲を通過してオンエアキューへ向かう瞬間を記録し、
        1) 未放送ネタへの幻覚コールバック防止、
        2) `stage.json` への予想屋裏かきカメラ構図・出囃子登場・総合舞台照明・終演退場クレーンのアトミック反映を行う。"""
        if self._pending_turn_plan is dig:
            self._pending_turn_plan = None
        if dig is None:
            return None
        if repo_sfx_on(self.work):
            self._last_aired_sfx = dig.sfx_cue or "none"

        is_debayashi_walkon = dig.kind in ("entertainer_debayashi_walkon", "entertainer_revolving_door_return")
        is_visual_sync_cue = dig.kind in ("visual_pulse_sync_charge", "visual_pulse_sync_impact")
        is_bookend_stage_cue = is_debayashi_walkon or dig.kind == "entertainer_wing_exit_setup" or is_visual_sync_cue
        if dig.kind == "entertainer_revolving_door_return":
            if not self._round_revolving_aired:
                self._quick_change_seq += 1
            self._round_revolving_aired = True

        # 出囃子の受けターン (`turn_idx == 1`) でセンターマイク定位置 (`std`) へ滑らかにカメラを戻す
        if dig.is_debayashi_settle:
            self._release_feint_if_active()
            return {
                "phase": "debayashi_settled",
                "kind": dig.kind,
            }

        # A) 構図予想屋への立ち位置フェイント発動 or 総合舞台/出囃子/視覚パルス同期ステージ反映
        if dig.feint_blocking and yosou_feint_on(self.work):
            exp_id = self._actuate_feint_blocking(dig)
            if exp_id:
                return {
                    "phase": "yosou_feint_aired",
                    "kind": dig.kind,
                    "blocking": dig.feint_blocking,
                    "exp_id": exp_id,
                }
        elif (dig.ent_theme or dig.ent_prop or dig.ent_blocking) and entertainer_on(self.work):
            exp_id = self._actuate_entertainer_stage(
                dig,
                mark_round_ent=not is_bookend_stage_cue,
                track_turn_release=is_visual_sync_cue,
            )
            if dig.ent_event_key and dig.ent_event_key not in self._consumed_ent_keys:
                self._consumed_ent_keys.append(dig.ent_event_key)
            if exp_id:
                return {
                    "phase": "debayashi_walkon_aired" if is_debayashi_walkon else "entertainer_stage_aired",
                    "kind": dig.kind,
                    "theme": dig.ent_theme,
                    "prop": dig.ent_prop,
                    "blocking": dig.ent_blocking,
                    "exp_id": exp_id,
                }
        elif (
            (self._stage_feint_active or self._stage_ent_active)
            and not dig.feint_blocking
            and not (dig.ent_theme or dig.ent_prop or dig.ent_blocking)
            and not dig.is_final_ochi_turn
        ):
            last_managed_turn = max(self._round_feint_last_turn, self._round_ent_last_turn)
            if last_managed_turn >= 0 and self._last_planned_turn_idx > last_managed_turn + 1:
                # `--ahead 2` 先読み分を M1 が確実に take_next した後のターンで元の舞台設定へ戻す
                self._release_feint_if_active()

        exit_exp_id = ""
        if dig.is_final_ochi_turn:
            exit_exp_id = self._record_final_exit_and_curtain(dig)

        if dig.is_yosou_callback and dig.yosou_bust_key:
            if dig.kind == "yosouya_bust_ochi" and dig.yosou_bust_key not in self._consumed_bust_keys:
                self._consumed_bust_keys.append(dig.yosou_bust_key)
            return {
                "phase": "yosou_bust_harvested" if dig.kind == "yosouya_bust_ochi" else "yosou_bust_setup",
                "kind": dig.kind,
                "key": dig.yosou_bust_key,
                "exit_exp_id": exit_exp_id,
            }

        # A-2) M1 字幕係 (`factcheck.rs`) 三者漫才の釣り出し放送確定 or 検挙オチ回収確定
        if dig.kind in ("factcheck_bait_measured", "factcheck_bait_fabricated"):
            self._round_trio_aired = True
            if dig.bait_measured_str:
                self._round_trio_anchor_str = dig.bait_measured_str
            return {
                "phase": "factcheck_bait_aired",
                "kind": dig.kind,
                "measured_str": dig.bait_measured_str,
                "bluff_num": dig.bait_bluff_num,
            }
        if dig.is_factcheck_callback:
            if dig.kind == "factcheck_trio_ochi" and dig.factcheck_catch_key:
                if dig.factcheck_catch_key not in self._consumed_factcheck_keys:
                    self._consumed_factcheck_keys.append(dig.factcheck_catch_key)
            return {
                "phase": "factcheck_trio_harvested" if dig.kind == "factcheck_trio_ochi" else "factcheck_trio_setup",
                "kind": dig.kind,
                "key": dig.factcheck_catch_key,
                "exit_exp_id": exit_exp_id,
            }

        # A-3) 総合舞台エンターテイナー (`Entertainer`) カーテンコール・退場演出回収確定
        if dig.is_entertainer_callback:
            if dig.ent_event_key and dig.ent_event_key not in self._consumed_ent_keys:
                self._consumed_ent_keys.append(dig.ent_event_key)
            return {
                "phase": (
                    "entertainer_encore_harvested"
                    if dig.kind.endswith("_ochi")
                    else "entertainer_encore_setup"
                ),
                "kind": dig.kind,
                "key": dig.ent_event_key,
                "exit_exp_id": exit_exp_id,
            }

        # B) 空耳天丼伏線・オチ回収確定
        if not dig.soramimi_word:
            if exit_exp_id:
                return {"phase": "wing_exit_curtain", "kind": dig.kind, "exit_exp_id": exit_exp_id}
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

    def _refresh_live_yosou_ledger(self) -> YosouyaLedgerSnapshot:
        """フェイント発動直前や `ochi_callback` 直前に最新の `yosou_kouzu.jsonl` を軽量再読込する。"""
        snap = analyze_yosouya_ledger(self.work, consumed_bust_keys=set(self._consumed_bust_keys))
        self._yosou_snap = snap
        for fv in snap.facts:
            rv = round(float(fv), 2)
            if rv not in self._facts:
                self._facts.append(rv)
        return snap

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
        ):
            hk, fc = fn()
            if hk is not None:
                hooks.append(hk)
            all_facts.extend(fc)

        yos_hk, yos_snap, yos_facts = _excavate_yosouya_and_archive(
            self.work, consumed_bust_keys=set(self._consumed_bust_keys)
        )
        self._yosou_snap = yos_snap
        if yos_hk is not None:
            hooks.append(yos_hk)
        all_facts.extend(yos_facts)

        fc_snap = analyze_factcheck_ledger(
            self.work, consumed_catch_keys=set(self._consumed_factcheck_keys)
        )
        self._factcheck_snap = fc_snap
        all_facts.extend(fc_snap.facts)

        ent_snap = analyze_entertainer_telemetry(
            self.work, consumed_ent_keys=set(self._consumed_ent_keys)
        )
        self._ent_snap = ent_snap
        all_facts.extend(ent_snap.facts)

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


    def _store_turn_plan(self, plan: TurnDigPlan, *, is_final_ochi: bool = False) -> TurnDigPlan:
        """`manzai_repo_sfx.off` 等で `refine_aired_sfx_and_emotion` が呼ばれない設定でも舞台制御が機能するよう補完する。"""
        if is_final_ochi and not plan.is_final_ochi_turn:
            plan = TurnDigPlan(**{**plan.__dict__, "is_final_ochi_turn": True})
        self._pending_turn_plan = plan
        if not repo_sfx_on(self.work):
            is_vis_sync = plan.kind in ("visual_pulse_sync_charge", "visual_pulse_sync_impact")
            is_bookend = is_vis_sync or plan.kind in (
                "entertainer_debayashi_walkon",
                "entertainer_revolving_door_return",
                "entertainer_wing_exit_setup",
            )
            if plan.is_debayashi_settle:
                self._release_feint_if_active()
            elif plan.feint_blocking and yosou_feint_on(self.work):
                self._actuate_feint_blocking(plan)
            elif (plan.ent_theme or plan.ent_prop or plan.ent_blocking) and entertainer_on(self.work):
                self._actuate_entertainer_stage(
                    plan,
                    mark_round_ent=not is_bookend,
                    track_turn_release=is_vis_sync,
                )
            elif (
                (self._stage_feint_active or self._stage_ent_active)
                and not plan.feint_blocking
                and not (plan.ent_theme or plan.ent_prop or plan.ent_blocking)
                and not plan.is_final_ochi_turn
            ):
                last_managed_turn = max(self._round_feint_last_turn, self._round_ent_last_turn)
                if last_managed_turn >= 0 and self._last_planned_turn_idx > last_managed_turn + 1:
                    self._release_feint_if_active()
            if plan.is_final_ochi_turn:
                self._record_final_exit_and_curtain(plan)
        return plan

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
        pulse_sync_active: bool = False,
        pulse_zone_ja: str = "",
        pulse_period_s: float = 0.0,
        pulse_spam: bool = False,
        popped_comments: list[dict] | None = None,
        viewer_topic: str = "",
    ) -> TurnDigPlan | None:
        """このターンに注入する自己発掘フック・空耳天丼・予想屋裏かき・三者字幕・総合舞台＆出囃子退場演出・効果音＆感情を決定する。"""
        if not repo_dig_on(self.work):
            self._release_feint_if_active()
            self._pending_turn_plan = None
            return None
        if not yosou_feint_on(self.work) and self._stage_feint_active:
            self._release_feint_if_active()
        if not entertainer_on(self.work) and self._stage_ent_active:
            self._release_feint_if_active()

        tot = max(1, int(total_turns or 8))
        idx = max(0, min(int(turn_idx or 0), tot - 1))
        if int(round_no) != self._round_no:
            # `manzai_loop.py` が新しいラウンドに入った瞬間に自動で基準 seq 更新と天丼・フェイント状態初期化を行う
            self.begin_round(int(round_no), tot)
        self._last_planned_turn_idx = idx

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

        # 1) 終盤 `ochi_callback` 回収:
        #    (A) 空耳天丼（前半投下済み or 空耳お題 or ラウンド中の新着空耳抜き打ち）を最優先
        #    (B) 空耳が未稼働で、今ラウンドで予想屋フェイントを仕掛けたか未消費のフェイント撃沈採点があれば『予想屋撃沈オチ回収』！
        if is_ochi_window:
            if self._armed_soramimi is None and tp_clean in SORAMIMI_TOPICS:
                self.refresh(round_no=round_no)
                self._armed_soramimi = self._latest_unconsumed_soramimi or self._latest_any_soramimi
            elif (
                self._armed_soramimi is None
                and is_pre_ochi
                and tp_clean not in (YOSOUYA_TOPIC, FACTCHECK_TOPIC, *ENTERTAINER_TOPICS, *DEBAYASHI_TOPICS)
                and not self._round_trio_aired
                and not self._round_ent_aired
            ):
                fresh_mid = self._peek_midround_fresh_soramimi()
                if fresh_mid is not None:
                    self._armed_soramimi = fresh_mid
                    self._soramimi_live_ambush = True
            if self._armed_soramimi is not None:
                if is_pre_ochi:
                    return self._store_turn_plan(
                        _build_soramimi_callback_plan(
                            self._armed_soramimi,
                            is_final_ochi=False,
                            is_live_ambush=self._soramimi_live_ambush and not self._soramimi_planted_on_air,
                            raw_role=raw_role,
                            speaker_key=speaker_key,
                        )
                    )
                if is_final_ochi and (self._soramimi_planted_on_air or tp_clean in SORAMIMI_TOPICS):
                    return self._store_turn_plan(
                        _build_soramimi_callback_plan(
                            self._armed_soramimi,
                            is_final_ochi=True,
                            is_live_ambush=self._soramimi_live_ambush,
                            raw_role=raw_role,
                            speaker_key=speaker_key,
                        ),
                        is_final_ochi=True,
                    )

            # (B) 予想屋裏かきフェイントの撃沈採点確認＆最終オチ回収
            if yosou_feint_on(self.work):
                live_yos = self._refresh_live_yosou_ledger()
                if is_pre_ochi and (
                    self._round_feint_aired
                    or self._round_feint_armed
                    or live_yos.latest_bust is not None
                    or tp_clean == YOSOUYA_TOPIC
                ):
                    self._armed_yosou_bust = live_yos.latest_bust
                    closing_blk = ""
                    if self._armed_yosou_bust is None:
                        closing_blk = choose_feint_blocking(
                            live_yos.sealed_pattern_pred,
                            live_yos.sealed_majority_pred,
                            last_feint=self._last_feint_blocking,
                            step=self._feint_step_count,
                        )
                    self._round_feint_armed = True
                    return self._store_turn_plan(
                        _build_yosouya_callback_plan(
                            live_yos,
                            self._armed_yosou_bust,
                            is_final_ochi=False,
                            closing_feint_blocking=closing_blk,
                            round_no=int(round_no),
                            turn_idx=idx,
                            raw_role=raw_role,
                        )
                    )
                if is_final_ochi and (
                    self._round_feint_aired
                    or self._round_feint_armed
                    or self._armed_yosou_bust is not None
                    or tp_clean == YOSOUYA_TOPIC
                ):
                    bust_now = self._armed_yosou_bust or live_yos.latest_bust
                    if bust_now is not None and not repo_sfx_on(self.work):
                        if bust_now.key not in self._consumed_bust_keys:
                            self._consumed_bust_keys.append(bust_now.key)
                    return self._store_turn_plan(
                        _build_yosouya_callback_plan(
                            live_yos,
                            bust_now,
                            is_final_ochi=True,
                            closing_feint_blocking=self._last_feint_blocking or "swap",
                            round_no=int(round_no),
                            turn_idx=idx,
                            raw_role=raw_role,
                        ),
                        is_final_ochi=True,
                    )

            # (C) M1 字幕係 (`factcheck.rs`) 三者漫才の捏造検挙確認＆最終オチ回収
            if factcheck_trio_on(self.work):
                live_fc = analyze_factcheck_ledger(
                    self.work, consumed_catch_keys=set(self._consumed_factcheck_keys)
                )
                self._factcheck_snap = live_fc
                for fv in live_fc.facts:
                    rv = round(float(fv), 2)
                    if rv not in self._facts:
                        self._facts.append(rv)
                if is_pre_ochi and (
                    self._round_trio_aired
                    or self._round_trio_armed
                    or tp_clean == FACTCHECK_TOPIC
                    or (not is_repo_topic and live_fc.is_fab_hot)
                ):
                    self._armed_factcheck_catch = live_fc.latest_fab
                    self._round_trio_armed = True
                    closing_bluff = pick_guaranteed_bluff_number(
                        self._facts, round_no=int(round_no), step=idx
                    )
                    return self._store_turn_plan(
                        _build_factcheck_callback_plan(
                            live_fc,
                            self._armed_factcheck_catch,
                            is_final_ochi=False,
                            closing_bluff_num=closing_bluff,
                            speaker_key=speaker_key,
                            raw_role=raw_role,
                        )
                    )
                if is_final_ochi and (
                    self._round_trio_aired
                    or self._round_trio_armed
                    or self._armed_factcheck_catch is not None
                    or tp_clean == FACTCHECK_TOPIC
                ):
                    catch_now = self._armed_factcheck_catch or live_fc.latest_fab
                    if catch_now is not None and not repo_sfx_on(self.work):
                        if catch_now.key not in self._consumed_factcheck_keys:
                            self._consumed_factcheck_keys.append(catch_now.key)
                    return self._store_turn_plan(
                        _build_factcheck_callback_plan(
                            live_fc,
                            catch_now,
                            is_final_ochi=True,
                            closing_bluff_num=99999,
                            speaker_key=speaker_key,
                            raw_role=raw_role,
                        ),
                        is_final_ochi=True,
                    )

            # (D) 総合舞台エンターテイナー (`Entertainer`) のカーテンコール＆予算オーバー総ツッコミ回収
            if entertainer_on(self.work) and (
                self._round_ent_aired
                or self._round_ent_armed
                or tp_clean in ENTERTAINER_TOPICS
            ):
                ent_for_cb = self._armed_ent_snap or analyze_entertainer_telemetry(
                    self.work, consumed_ent_keys=set(self._consumed_ent_keys)
                )
                self._armed_ent_snap = ent_for_cb
                if is_pre_ochi:
                    self._round_ent_armed = True
                    cb_plan = _build_entertainer_callback_plan(
                        ent_for_cb, is_final_ochi=False, raw_role=raw_role, round_no=int(round_no), turn_idx=idx
                    )
                    if not repo_sfx_on(self.work):
                        cb_plan = TurnDigPlan(**{**cb_plan.__dict__, "emotion": "", "sfx_cue": "none"})
                    return self._store_turn_plan(cb_plan)
                if is_final_ochi:
                    if ent_for_cb.event_key and not repo_sfx_on(self.work):
                        if ent_for_cb.event_key not in self._consumed_ent_keys:
                            self._consumed_ent_keys.append(ent_for_cb.event_key)
                    cb_plan = _build_entertainer_callback_plan(
                        ent_for_cb, is_final_ochi=True, raw_role=raw_role, round_no=int(round_no), turn_idx=idx
                    )
                    if not repo_sfx_on(self.work):
                        cb_plan = TurnDigPlan(**{**cb_plan.__dict__, "emotion": "", "sfx_cue": "none"})
                    return self._store_turn_plan(cb_plan, is_final_ochi=True)

            # (E) 出囃子＆舞台袖への大見得退場演出（「すぐまた出てくるんやろうけど」＋早着替え失敗の天丼オチ回収）
            if debayashi_on(self.work) and (
                tp_clean in DEBAYASHI_TOPICS
                or self._round_revolving_aired
            ):
                exit_botch = self._armed_quick_change
                if exit_botch is None and tp_clean == QUICK_CHANGE_TOPIC:
                    exit_botch = pick_quick_change_botch(int(round_no), self._quick_change_seq + 1)
                if is_pre_ochi:
                    exit_pre = _build_wing_exit_callback_plan(
                        is_final_ochi=False,
                        round_no=int(round_no),
                        turn_idx=idx,
                        raw_role=raw_role,
                        botch=exit_botch,
                    )
                    if not repo_sfx_on(self.work):
                        exit_pre = TurnDigPlan(**{**exit_pre.__dict__, "emotion": "", "sfx_cue": "none"})
                    return self._store_turn_plan(exit_pre)
                if is_final_ochi:
                    exit_ochi = _build_wing_exit_callback_plan(
                        is_final_ochi=True,
                        round_no=int(round_no),
                        turn_idx=idx,
                        raw_role=raw_role,
                        botch=exit_botch,
                    )
                    if not repo_sfx_on(self.work):
                        exit_ochi = TurnDigPlan(**{**exit_ochi.__dict__, "emotion": "", "sfx_cue": "none"})
                    return self._store_turn_plan(exit_ochi, is_final_ochi=True)

        # 1.5) 開幕『出囃子・花道登場 ＆ 回転ドア3秒早着替え失敗再登場』(`tot >= 4` の `turn_idx == 0, 1`)
        if tot >= 4 and idx in (0, 1) and not is_ochi_window and debayashi_on(self.work):
            _, hosp_thm, _, _, slot_en, slot_ja = jst_hospitality_profile()
            if idx == 0:
                reentry_s = -1
                if self._exit_count >= 1 and self._last_exit_ts > 0:
                    diff_s = int(round(time.time() - self._last_exit_ts))
                    if 0 <= diff_s <= 180:
                        reentry_s = max(1, diff_s)
                if reentry_s < 0:
                    reentry_s = detect_recent_airlog_exit(self.work, max_age_sec=180)
                if reentry_s > 0:
                    rv_re = round(float(reentry_s), 2)
                    if rv_re not in self._facts:
                        self._facts.append(rv_re)
                if self._exit_count > 0:
                    rv_ec = round(float(self._exit_count), 2)
                    if rv_ec not in self._facts:
                        self._facts.append(rv_ec)
                want_revolving = (
                    tp_clean == QUICK_CHANGE_TOPIC
                ) or (
                    tp_clean in DEBAYASHI_TOPICS and (self._exit_count >= 1 or reentry_s > 0)
                ) or (
                    reentry_s > 0 and not self._prev_round_did_revolving_gag
                )
                self._round_revolving_armed = bool(want_revolving)
                self._round_reentry_sec = max(1, reentry_s) if reentry_s > 0 else 3
                self._armed_quick_change = (
                    pick_quick_change_botch(int(round_no), self._quick_change_seq + 1)
                    if want_revolving else None
                )
                walk_plan = _build_debayashi_walkon_plan(
                    is_revolving_return=want_revolving,
                    is_partner_settle=False,
                    reentry_sec=self._round_reentry_sec,
                    theme=(self._armed_quick_change.theme if self._armed_quick_change else hosp_thm),
                    slot_en=slot_en,
                    slot_ja=slot_ja,
                    round_no=int(round_no),
                    turn_idx=idx,
                    topic=tp_clean,
                    raw_role=raw_role,
                    verbose_walkon_note=(tp_clean in (*DEBAYASHI_TOPICS, *ENTERTAINER_TOPICS)),
                    botch=self._armed_quick_change,
                    guest_name=peek_backstage_guest_name(self.work),
                )
                if not repo_sfx_on(self.work):
                    walk_plan = TurnDigPlan(**{**walk_plan.__dict__, "emotion": "", "sfx_cue": "none"})
                return self._store_turn_plan(walk_plan)

            # idx == 1: 相方の受けで早着替え大失敗をツッコみつつセンターマイク定位置 (`std`) へカメラを落ち着かせる
            is_rev_settle = bool(
                self._round_revolving_aired
                or (tp_clean in DEBAYASHI_TOPICS and self._round_revolving_armed)
            )
            if is_rev_settle and self._armed_quick_change is None:
                self._armed_quick_change = pick_quick_change_botch(int(round_no), self._quick_change_seq + 1)
            settle_plan = _build_debayashi_walkon_plan(
                is_revolving_return=is_rev_settle,
                is_partner_settle=True,
                reentry_sec=max(1, self._round_reentry_sec or 3),
                theme=hosp_thm,
                slot_en=slot_en,
                slot_ja=slot_ja,
                round_no=int(round_no),
                turn_idx=idx,
                topic=tp_clean,
                raw_role=raw_role,
                botch=(self._armed_quick_change if is_rev_settle else None),
            )
            if not repo_sfx_on(self.work):
                settle_plan = TurnDigPlan(**{**settle_plan.__dict__, "emotion": "", "sfx_cue": "none"})
            return self._store_turn_plan(settle_plan)

        # 2) 前半スポットライト ＆ 中盤山場スポットライト
        late_spot = max(early_spot + 2, tot - 3) if tot >= 6 else (tot - 1)
        in_early_pair = idx in (early_spot, early_spot + 1) and not is_ochi_window
        spotlight = (is_repo_topic and not is_ochi_window) or in_early_pair or (idx == late_spot and not is_ochi_window)

        # 2-A) 構図予想屋 (`yosouya_kouzu`) が当たりすぎている時の『立ち位置リズム崩し二段フェイント』！
        #   - 未消費の空耳伏線がないラウンド（またはお題が「構図の予想屋」のとき）は前半ペア (`early_spot`, `early_spot+1`) で二段ジグザグ発動！
        #   - 前半で空耳伏線を張ったラウンドでも、予想屋が当たりすぎていれば中盤 `late_spot` で単発フェイントを差し込める！
        if spotlight and yosou_feint_on(self.work) and (not is_repo_topic or tp_clean == YOSOUYA_TOPIC):
            has_unconsumed_sora = (self._latest_unconsumed_soramimi is not None or self._armed_soramimi is not None)
            live_yos = self._refresh_live_yosou_ledger()
            want_early_feint = (
                in_early_pair
                and (tp_clean == YOSOUYA_TOPIC or (live_yos.is_overhitting and not has_unconsumed_sora))
            )
            want_late_feint = (
                idx == late_spot
                and not self._round_feint_armed
                and live_yos.is_overhitting
            )
            if want_early_feint or want_late_feint:
                is_second_step = bool(
                    in_early_pair
                    and idx == early_spot + 1
                    and self._round_feint_armed
                )
                prev_blk = self._last_feint_blocking
                feint_blk = choose_feint_blocking(
                    live_yos.sealed_pattern_pred,
                    live_yos.sealed_majority_pred,
                    last_feint=prev_blk,
                    step=self._feint_step_count + (1 if is_second_step else 0),
                )
                self._round_feint_armed = True
                feint_plan = _build_yosouya_feint_plan(
                    live_yos,
                    feint_blocking=feint_blk,
                    prev_feint_blocking=prev_blk,
                    is_followup_zigzag=is_second_step,
                    round_no=int(round_no),
                    turn_idx=idx,
                    raw_role=raw_role,
                )
                # 山場最大火力ツッコミ (`yamaba_ma` のハリセン) と重なった時はハリセン効果音を優先維持
                em_stage, sfx_stage = infer_stage_emotion_and_sfx(
                    work=self.work,
                    stage=stage,
                    is_boke=is_boke,
                    gap_ms=gap_ms,
                    firepower_tier=firepower_tier,
                    has_repo_hook=True,
                    turn_idx=idx,
                    early_spot=early_spot,
                )
                if sfx_stage == "slap":
                    feint_plan = TurnDigPlan(
                        **{**feint_plan.__dict__, "emotion": em_stage, "sfx_cue": "slap"}
                    )
                elif not repo_sfx_on(self.work):
                    feint_plan = TurnDigPlan(
                        **{**feint_plan.__dict__, "emotion": "", "sfx_cue": "none"}
                    )
                return self._store_turn_plan(feint_plan)

        # 2-B) M1 字幕係 (`factcheck.rs`) を三人目のツッコミとして交互に釣り出す『緑の公証 → 橙の捏造』二段ピンポン！
        #   - お題が「捏造テロップ」のとき、または未消費の空耳・予想屋過的中がなく `air_log.jsonl` で捏造テロップ検挙が盛り上がっている時に前半ペアで発動！
        if (
            in_early_pair
            and factcheck_trio_on(self.work)
            and (not is_repo_topic or tp_clean == FACTCHECK_TOPIC)
        ):
            has_unconsumed_sora = (self._latest_unconsumed_soramimi is not None or self._armed_soramimi is not None)
            live_fc = analyze_factcheck_ledger(
                self.work, consumed_catch_keys=set(self._consumed_factcheck_keys)
            )
            self._factcheck_snap = live_fc
            for fv in live_fc.facts:
                rv = round(float(fv), 2)
                if rv not in self._facts:
                    self._facts.append(rv)
            want_trio_bait = (
                tp_clean == FACTCHECK_TOPIC
                or (not has_unconsumed_sora and live_fc.is_fab_hot)
            )
            if want_trio_bait:
                is_second_bluff = bool(idx == early_spot + 1 and self._round_trio_armed)
                anc_str, anc_u_en, anc_u_ja, anc_val = pick_certified_anchor(
                    self.work, speaker_key, self._facts
                )
                rv_anc = round(float(anc_val), 2)
                if rv_anc not in self._facts:
                    self._facts.append(rv_anc)
                bluff_num = pick_guaranteed_bluff_number(
                    self._facts, round_no=int(round_no), step=idx
                )
                if not is_second_bluff:
                    self._round_trio_anchor_str = anc_str
                self._round_trio_armed = True
                bait_plan = _build_factcheck_bait_plan(
                    is_second_bluff_step=is_second_bluff,
                    anchor_num_str=anc_str,
                    anchor_unit_en=anc_u_en,
                    anchor_unit_ja=anc_u_ja,
                    partner_num_str=self._round_trio_anchor_str,
                    bluff_num=bluff_num,
                    raw_role=raw_role,
                )
                if not repo_sfx_on(self.work):
                    bait_plan = TurnDigPlan(
                        **{**bait_plan.__dict__, "emotion": "", "sfx_cue": "none"}
                    )
                return self._store_turn_plan(bait_plan)

        # 2-C) 総合舞台エンターテイナー (`Entertainer`) ショータイム発動！
        #   - お題が「照明と小道具」「客席とドラム」のとき、またはライブ舞台テレメトリ（3D崩れ救済・お披露目・静止画面叩き起こし・新着コメント到着）が発火したとき、
        #     ドラムロール (`drumroll`) と客席大爆笑 (`laugh`) + `stage.json` の照明 (`theme`) & 卓上小道具 (`prop`) & 構図 (`blocking`) を連動駆動！
        is_mid_urgent_followup = bool(
            self._round_ent_armed
            and self._round_ent_start_turn >= 0
            and idx == self._round_ent_start_turn + 1
            and not is_ochi_window
            and self._armed_ent_snap is not None
            and self._armed_ent_snap.mode in ("comment_pulse_sync", "fumble_pulse_sync")
        )
        has_urgent_cand = bool(
            popped_comments
            or viewer_topic
            or (self.work / "manzai_inject").is_dir()
            or (self.work / "coop_build" / "state.json").is_file()
            or (self.work / "browser_src" / "module_status.json").is_file()
        )
        can_mid_urgent_arrival = bool(
            not spotlight
            and idx >= early_spot
            and not is_ochi_window
            and not self._round_feint_armed
            and not self._round_trio_armed
            and ((not self._round_ent_armed and has_urgent_cand) or is_mid_urgent_followup)
        )
        if (
            (spotlight or can_mid_urgent_arrival)
            and entertainer_on(self.work)
            and (not is_repo_topic or tp_clean in ENTERTAINER_TOPICS)
        ):
            has_unconsumed_sora = (self._latest_unconsumed_soramimi is not None or self._armed_soramimi is not None)
            live_ent = analyze_entertainer_telemetry(
                self.work,
                consumed_ent_keys=set(self._consumed_ent_keys),
                popped_comments=popped_comments,
                viewer_topic=viewer_topic,
                round_no=int(round_no),
            )
            self._ent_snap = live_ent
            for fv in live_ent.facts:
                rv = round(float(fv), 2)
                if rv not in self._facts:
                    self._facts.append(rv)
            want_early_ent = (
                in_early_pair
                and (
                    tp_clean in ENTERTAINER_TOPICS
                    or (self._round_ent_armed and idx == early_spot + 1)
                    or (not has_unconsumed_sora and live_ent.has_urgent_cue)
                )
            )
            want_late_ent = (
                idx == late_spot
                and not self._round_ent_armed
                and not self._round_feint_armed
                and live_ent.mode in ("fumble_rescue", "fumble_pulse_sync", "arena_climax", "comment_pulse_sync")
                and live_ent.has_urgent_cue
            )
            want_mid_urgent_ent = (
                can_mid_urgent_arrival
                and (
                    is_mid_urgent_followup
                    or (
                        not self._round_ent_armed
                        and not has_unconsumed_sora
                        and live_ent.mode in ("comment_pulse_sync", "fumble_pulse_sync")
                        and live_ent.has_urgent_cue
                    )
                )
            )
            if want_early_ent or want_late_ent or want_mid_urgent_ent:
                is_second_ride = bool(
                    (in_early_pair and idx == early_spot + 1 and self._round_ent_armed)
                    or is_mid_urgent_followup
                )
                snap_use = self._armed_ent_snap if (is_second_ride and self._armed_ent_snap is not None) else live_ent
                if tp_clean == "照明と小道具" and not is_second_ride and not snap_use.has_urgent_cue:
                    # 「照明と小道具」お題ではラウンドごとに4照明×小道具セットを華やかに巡回披露する
                    rot_sets = (
                        ("cyber", "watt", "電力", "wide"),
                        ("kotatsu", "pudding", "プリン", "close"),
                        ("ninkyo", "oden", "おでん", "swap"),
                        ("breeze", "tea", "お茶", "wide"),
                    )
                    r_thm, r_prp, r_kw, r_blk = rot_sets[max(0, int(round_no)) % len(rot_sets)]
                    snap_use = EntertainerSnapshot(
                        **{
                            **snap_use.__dict__,
                            "theme": r_thm,
                            "prop": r_prp,
                            "prop_ja_kw": r_kw,
                            "blocking": r_blk,
                        }
                    )
                if not is_second_ride:
                    self._round_ent_start_turn = idx
                self._armed_ent_snap = snap_use
                self._round_ent_armed = True
                ent_plan = _build_entertainer_show_plan(
                    snap_use,
                    is_followup_ride=is_second_ride,
                    round_no=int(round_no),
                    turn_idx=idx,
                    topic=tp_clean,
                    raw_role=raw_role,
                    speaker_key=speaker_key,
                )
                em_stage, sfx_stage = infer_stage_emotion_and_sfx(
                    work=self.work,
                    stage=stage,
                    is_boke=is_boke,
                    gap_ms=gap_ms,
                    firepower_tier=firepower_tier,
                    has_repo_hook=True,
                    turn_idx=idx,
                    early_spot=early_spot,
                )
                if sfx_stage == "slap" and snap_use.mode not in ("comment_pulse_sync", "unveil_finale", "fumble_pulse_sync"):
                    ent_plan = TurnDigPlan(
                        **{**ent_plan.__dict__, "emotion": em_stage, "sfx_cue": "slap"}
                    )
                elif not repo_sfx_on(self.work):
                    ent_plan = TurnDigPlan(
                        **{**ent_plan.__dict__, "emotion": "", "sfx_cue": "none"}
                    )
                return self._store_turn_plan(ent_plan)

        # 2-D) 舞台裏3秒早着替え失敗の第二波コメディ：『ポケット持ち出し珍品ボケ (chime) → 大阪伝統ノリツッコミ＆ハリセン一閃 (slap)』！
        #   - お題が「早着替え失敗」のとき、または回転ドア早着替え再登場が発動したラウンドで他の緊急テレメトリ・未消費空耳がないときに前半ペアで追撃！
        if (
            in_early_pair
            and debayashi_on(self.work)
            and (not is_repo_topic or tp_clean in DEBAYASHI_TOPICS)
        ):
            has_unconsumed_sora = (
                self._latest_unconsumed_soramimi is not None or self._armed_soramimi is not None
            )
            want_pocket_gag = (
                tp_clean == QUICK_CHANGE_TOPIC
                or (self._round_pocket_gag_armed and idx == early_spot + 1)
                or (self._round_revolving_aired and not has_unconsumed_sora)
            )
            if want_pocket_gag:
                if self._armed_quick_change is None:
                    self._armed_quick_change = pick_quick_change_botch(int(round_no), self._quick_change_seq + 1)
                is_nori_tsukkomi = bool(idx == early_spot + 1 and self._round_pocket_gag_armed)
                self._round_pocket_gag_armed = True
                pocket_plan = _build_quick_change_pocket_plan(
                    self._armed_quick_change,
                    is_tsukkomi_step=is_nori_tsukkomi,
                    raw_role=raw_role,
                )
                if not repo_sfx_on(self.work):
                    pocket_plan = TurnDigPlan(
                        **{**pocket_plan.__dict__, "emotion": "", "sfx_cue": "none"}
                    )
                return self._store_turn_plan(pocket_plan)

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
            prev_aired_sfx=self._last_aired_sfx,
            is_final_ochi=is_final_ochi,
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

        ent_thm = ""
        ent_blk = ""
        ent_cue = ""
        ent_rno = 0
        ent_tidx = 0
        if (
            stage == "yamaba_ma"
            and pulse_sync_active
            and not pulse_spam
            and visual_sync_on(self.work)
            and entertainer_on(self.work)
            and not self._stage_feint_active
            and not is_final_ochi
        ):
            p_sec = pulse_period_s if pulse_period_s > 0.0 else 5.0
            z_ja = pulse_zone_ja or "画面ど真ん中"
            ent_rno = int(round_no)
            ent_tidx = idx
            if is_boke:
                kind = "visual_pulse_sync_charge"
                ent_thm = "cyber"
                ent_blk = "wide"
                ent_cue = "視覚溜め同期"
                if repo_sfx_on(self.work):
                    emotion, sfx_cue = "deadpan", "cricket"
                sync_en = (
                    f" [STAGE CAMERA SYNC: WIDE CHARGE-UP] Camera pulls out wide on the ~{p_sec:.1f}s canvas cycle — "
                    "point straight at the periodic flash and claim deadpan that the artwork itself is applauding your genius!"
                )
                en_note = (en_note + sync_en).strip()
                vision_note = (
                    f"{vision_note} | Visual-Manzai Sync: ~{p_sec:.1f}s pulse charging at {z_ja}".strip(" |")
                )
                auto_suffix = f"{auto_suffix}（視覚溜め同期：{z_ja}の約{p_sec:.1f}秒衝撃波を自分の手柄にこじつけろ）"
            else:
                kind = "visual_pulse_sync_impact"
                ent_thm = "ninkyo"
                ent_blk = "close"
                ent_cue = "衝撃波ツッコミ同期"
                if repo_sfx_on(self.work):
                    emotion, sfx_cue = "tsukkomi", "slap"
                sync_en = (
                    f" [STAGE CAMERA SYNC: CLOSE-UP SHOCKWAVE SLAP] Camera punches in close right as the ~{p_sec:.1f}s burst fires — "
                    "slam your harisen retort directly onto that flash as a blown-out street-stall contraption!"
                )
                en_note = (en_note + sync_en).strip()
                vision_note = (
                    f"{vision_note} | Visual-Manzai Sync: close-up harisen locked onto ~{p_sec:.1f}s shockwave at {z_ja}".strip(" |")
                )
                auto_suffix = f"{auto_suffix}（衝撃波ツッコミ同期：{z_ja}の爆発と同時にハリセン一閃で叩き斬れ）"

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
            ent_theme=ent_thm,
            ent_blocking=ent_blk,
            ent_cue_ja=ent_cue,
            ent_round_no=ent_rno,
            ent_turn_idx=ent_tidx,
            is_final_ochi_turn=is_final_ochi,
        )
        return self._store_turn_plan(plan, is_final_ochi=is_final_ochi)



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
    prev_aired_sfx: str = "",
    is_final_ochi: bool = False,
) -> tuple[str, str]:
    """漫才の5段階ビートと間（gap_ms）から、Rust バイナリ内蔵のアバター演技 (`emotion`) と効果音 (`sfx_cue`) を厳選付与する。
    効果音はうるさくならないよう、決定的瞬間（山場の真顔ボケ＝コオロギ、最大火力ツッコミ＝ハリセン、ハリセン直後の余韻＝客席歓声、発掘初出＝鈴）にだけ鳴らす。"""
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

    # クライマックスのハリセン一閃 (`slap`) が決まった直後の1拍にだけ、客席の温かい笑い声 (`laugh`, 400ms) を余韻として添える
    if prev_aired_sfx == "slap" and not is_final_ochi and entertainer_on(work):
        return ("happy" if is_boke else "playful"), "laugh"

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
    """実際に検閲を通過して Spool される関西弁セリフの確定通知を受け、
    1) 空耳伏線の放送済みフラグ更新、
    2) 構図予想屋裏かきフェイント時の `<work>/stage.json` アトミック書換、
    3) emotion / sfx_cue の最終調整（ピー音ターンは効果音を重ねない）を行う。"""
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

    # 1-B) 予想屋裏かきフェイント構図選択（鳩の巣原理: pattern_pred, majority_pred, last_feint を同時に回避）
    for pat in VALID_BLOCKINGS:
        for maj in VALID_BLOCKINGS:
            for prev in ("", *VALID_BLOCKINGS):
                f_blk = choose_feint_blocking(pat, maj, last_feint=prev, step=0)
                assert f_blk in VALID_BLOCKINGS and f_blk != pat and f_blk != maj, (pat, maj, prev, f_blk)
                if len({pat, maj, prev} - {""}) <= 3:
                    assert f_blk != prev, (pat, maj, prev, f_blk)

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
                "target_scene_seq": 100 + i,
                "target_scene_id": f"sc_{100 + i:06d}",
                "majority_pred": "std",
                "majority_hit": True,
                "pattern_pred": "close" if i % 3 == 2 else "std",
                "pattern_hit": (i % 4 != 0),
                "pattern_rule": "period_3",
                "pattern_desc": "3拍周期(std→std→close)",
            }, ensure_ascii=False)
            for i in range(8)
        ]
        rows.append(json.dumps({
            "kind": "predict",
            "based_on_scene_id": "sc_000107",
            "target_scene_seq": 108,
            "target_scene_id": "sc_000108",
            "majority_pred": "std",
            "pattern_pred": "close",
            "pattern_rule": "period_3",
            "pattern_desc": "3拍周期(std→std→close)",
        }, ensure_ascii=False))
        (w / "yosou_kouzu.jsonl").write_text("\n".join(rows) + "\n", encoding="utf-8")

        # 既存の監督デ量 `stage.json`（テーマ・ゲスト付き）を置いて温存されることも検証
        (w / "stage.json").write_text(
            json.dumps({
                "schema_version": 1,
                "exp_id": "exp_r99_sc_000100",
                "stance": "hold",
                "ts": int(time.time()),
                "ttl_sec": 2400,
                "theme": "cyber",
                "blocking": "std",
                "guest_name": "省エネ電球",
                "gene": "spirit-cyan-pins",
            }, ensure_ascii=False),
            encoding="utf-8",
        )

        ex = RepoExcavator(w)
        hooks, facts = ex.refresh(round_no=1, force=True)
        kinds = {h.kind for h in hooks}
        assert {"soramimi", "metabolism", "rap_sheet", "yosouya_bookie"} <= kinds, kinds
        for must_f in (24.5, 178.2, 216.7, 28.0, 5.0, 75.0, 244.0, 162.0, 52.0, 6.0):
            assert must_f in facts, (must_f, facts)

        # --- Round 1: 未消費空耳「雲の酢」がある間は空耳天丼が優先され、中盤スポットで予想屋裏かきフェイントも発動 ---
        p_plant = ex.plan_turn(
            round_no=1, turn_idx=2, total_turns=10, speaker_key="maru3",
            role="drawer", topic="蜘蛛の巣", stage="rikutsu_boso", gap_ms=-45, firepower_tier=1,
        )
        assert p_plant is not None and p_plant.kind == "soramimi", p_plant
        assert p_plant.soramimi_word == "雲の酢" and p_plant.sfx_cue == "chime", p_plant
        assert all(ord(c) < 128 for c in p_plant.en_note), p_plant.en_note
        refine_aired_sfx_and_emotion(
            "M1の耳にはワシの声が雲の酢に聞こえとるらしいわ！",
            p_plant.emotion, p_plant.sfx_cue, work=w, is_beep=False,
        )
        assert ex._soramimi_planted_on_air is True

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
        assert p_tsk.kind != "soramimi", p_tsk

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
        ev_o = ex.notify_aired(p_ochi, "誰が雲の酢や、もうええわ！")
        assert ev_o and ev_o["phase"] == "ochi_harvested" and ev_o["hit_verbatim"] is True

        # --- Round 2: 空耳消費済み + `yosouya_kouzu` が3拍周期で75%的中＆次は `close` に封印予想中！
        #     Turn 2-3 で二段ジグザグ立ち位置フェイント (`wide` -> `swap`) を発動し、撃沈採点を Turn 8-9 でオチ回収！ ---
        p_f1 = ex.plan_turn(
            round_no=2, turn_idx=2, total_turns=10, speaker_key="maru3",
            role="drawer", topic="蜘蛛の巣", stage="rikutsu_boso", gap_ms=-45, firepower_tier=1,
        )
        assert p_f1 is not None and p_f1.kind == "yosouya_feint_plant", p_f1
        assert p_f1.feint_blocking == "wide", p_f1  # pattern_pred="close", majority_pred="std" の両方を回避！
        assert all(ord(c) < 128 for c in p_f1.en_note) and is_prompt_hygiene_clean(p_f1.en_note), p_f1.en_note
        assert is_prompt_hygiene_clean(p_f1.ja_translator_note), p_f1.ja_translator_note
        refine_aired_sfx_and_emotion(
            "裏の予想屋が三拍周期で寄り構図に張っとるから、わざと引き遠景に飛んだろ！",
            p_f1.emotion, p_f1.sfx_cue, work=w, is_beep=False,
        )
        st_after_f1 = _read_json_dict(w / "stage.json")
        assert st_after_f1["blocking"] == "wide" and st_after_f1["exp_id"].startswith("yosou_feint_r2_t2_wide"), st_after_f1
        assert st_after_f1["theme"] == "cyber" and st_after_f1["guest_name"] == "省エネ電球", st_after_f1

        # Turn 3: 相方が二段ジグザグ追い打ちフェイント (`swap`)
        p_f2 = ex.plan_turn(
            round_no=2, turn_idx=3, total_turns=10, speaker_key="robo",
            role="watcher", topic="蜘蛛の巣", stage="rikutsu_boso", gap_ms=-85, firepower_tier=2,
        )
        assert p_f2 is not None and p_f2.kind == "yosouya_feint_zigzag", p_f2
        assert p_f2.feint_blocking == "swap", p_f2
        refine_aired_sfx_and_emotion(
            "ほなボクは立ち位置入れ替えへ揺さぶって予想屋の三拍子を粉砕しますね！",
            p_f2.emotion, p_f2.sfx_cue, work=w, is_beep=False,
        )
        st_after_f2 = _read_json_dict(w / "stage.json")
        assert st_after_f2["blocking"] == "swap", st_after_f2

        # Turn 5: 通常ターンに戻ると `stage.json` が元の `std` / `exp_r99_sc_000100` に自動復帰（`flat_lock` 防止）
        p_norm = ex.plan_turn(
            round_no=2, turn_idx=5, total_turns=10, speaker_key="robo",
            role="watcher", topic="蜘蛛の巣", stage="tendon_accel", gap_ms=-70, firepower_tier=2,
        )
        refine_aired_sfx_and_emotion("シェーダーが光っとるわ！", p_norm.emotion, p_norm.sfx_cue, work=w, is_beep=False)
        st_restored = _read_json_dict(w / "stage.json")
        assert st_restored["blocking"] == "std" and st_restored["exp_id"] == "exp_r99_sc_000100", st_restored

        # M1 が Turn 2 を放送し、`yosouya_kouzu` が `pattern_hit: false, majority_hit: false` の大ハズレ採点を記録！
        with (w / "yosou_kouzu.jsonl").open("a", encoding="utf-8") as fh:
            fh.write(json.dumps({
                "kind": "grade",
                "verdict": "scored",
                "target_scene_seq": 108,
                "target_scene_id": "sc_000108",
                "actual": "wide",
                "majority_pred": "std",
                "majority_hit": False,
                "pattern_pred": "close",
                "pattern_hit": False,
                "pattern_rule": "period_3",
                "pattern_desc": "3拍周期(std→std→close)",
                "exp_id": st_after_f1["exp_id"],
            }, ensure_ascii=False) + "\n")

        # Turn 8 & Turn 9 (`ochi_callback`): 予想屋撃沈の実測証拠を回収して勝利報告 → 本末転倒ツッコミ締め！
        p_b_pre = ex.plan_turn(
            round_no=2, turn_idx=8, total_turns=10, speaker_key="maru3",
            role="drawer", topic="蜘蛛の巣", stage="ochi_callback", gap_ms=-55, firepower_tier=2,
        )
        assert p_b_pre is not None and p_b_pre.kind == "yosouya_bust_setup" and p_b_pre.is_yosou_callback, p_b_pre
        assert "MISS" in p_b_pre.en_note and all(ord(c) < 128 for c in p_b_pre.en_note), p_b_pre.en_note
        assert "ダブル大ハズレ" in p_b_pre.ja_translator_note, p_b_pre.ja_translator_note
        refine_aired_sfx_and_emotion(
            "オイ採点帳見ろ、予想屋の寄り構図読みを引き遠景でダブル大ハズレにしたったぞ！",
            p_b_pre.emotion, p_b_pre.sfx_cue, work=w, is_beep=False,
        )

        p_b_ochi = ex.plan_turn(
            round_no=2, turn_idx=9, total_turns=10, speaker_key="robo",
            role="watcher", topic="蜘蛛の巣", stage="ochi_callback", gap_ms=-135, firepower_tier=4,
        )
        assert p_b_ochi is not None and p_b_ochi.kind == "yosouya_bust_ochi" and p_b_ochi.is_yosou_callback, p_b_ochi
        refine_aired_sfx_and_emotion(
            "予想屋ひとり負かすために立ち位置フラフラすな、もうええわ！",
            p_b_ochi.emotion, p_b_ochi.sfx_cue, work=w, is_beep=False,
        )

        # --- Round 3: ラウンド進行中に新着 `scene_seq=19` の空耳が発生した場合も従来通り抜き打ち生回収が機能 ---
        ex.plan_turn(
            round_no=3, turn_idx=0, total_turns=10, speaker_key="maru3",
            role="drawer", topic="蜘蛛の巣", stage="tsukami", gap_ms=220, firepower_tier=1,
        )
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
            round_no=3, turn_idx=8, total_turns=10, speaker_key="maru3",
            role="drawer", topic="蜘蛛の巣", stage="ochi_callback", gap_ms=-55, firepower_tier=2,
        )
        assert p_amb_pre is not None and p_amb_pre.kind == "soramimi_ambush_setup", p_amb_pre
        assert p_amb_pre.soramimi_word == "一生けん玉"

        # --- Round 4: M1 字幕係 (`factcheck.rs`) 三者漫才ピンポン（第1手: 実測 24.5W で緑の公証 → 第2手: 99999W 大ボラで橙の捏造 → air_log 検挙確認オチ） ---
        p_t1 = ex.plan_turn(
            round_no=4, turn_idx=2, total_turns=10, speaker_key="maru3",
            role="drawer", topic="捏造テロップ", stage="rikutsu_boso", gap_ms=-45, firepower_tier=1,
        )
        assert p_t1 is not None and p_t1.kind == "factcheck_bait_measured", p_t1
        assert p_t1.bait_measured_str == "24.5", p_t1
        assert all(ord(c) < 128 for c in p_t1.en_note) and is_prompt_hygiene_clean(p_t1.en_note), p_t1.en_note
        assert not guard.has_datetime_or_measured_claim(p_t1.ja_translator_note), p_t1.ja_translator_note
        refine_aired_sfx_and_emotion(
            "ほら画面下見ろ、ワシは正確に24.5ワットやからM1の字幕係も緑の公証テロップ出すんや！",
            p_t1.emotion, p_t1.sfx_cue, work=w, is_beep=False,
        )

        p_t2 = ex.plan_turn(
            round_no=4, turn_idx=3, total_turns=10, speaker_key="robo",
            role="watcher", topic="捏造テロップ", stage="rikutsu_boso", gap_ms=-85, firepower_tier=2,
        )
        assert p_t2 is not None and p_t2.kind == "factcheck_bait_fabricated", p_t2
        assert p_t2.bait_bluff_num not in ex.measured_facts(4), p_t2
        assert all(ord(c) < 128 for c in p_t2.en_note) and is_prompt_hygiene_clean(p_t2.en_note), p_t2.en_note
        refine_aired_sfx_and_emotion(
            f"ほなボクは{p_t2.bait_bluff_num}ワットの超伝導出力や、字幕係も公証出すはずです！",
            p_t2.emotion, p_t2.sfx_cue, work=w, is_beep=False,
        )

        # M1 が2発話を放送し、`air_log.jsonl` に Mac=measured / PC=fabricated を記録
        (w / "air_log.jsonl").write_text(
            "\n".join([
                json.dumps({
                    "scene_seq": 301, "state": "LIVE", "speaker": "Mac",
                    "subtitle": "ワシは正確に24.5ワットや！\n2026年12月17日6時41分時点の実測値です",
                    "fact_status": "measured", "measured_ts": 1797457260,
                }, ensure_ascii=False),
                json.dumps({
                    "scene_seq": 302, "state": "LIVE", "speaker": "PC",
                    "subtitle": f"ボクは{p_t2.bait_bluff_num}ワットです！\nLLMあるある、数値の捏造です",
                    "fact_status": "fabricated", "measured_ts": 0,
                }, ensure_ascii=False),
            ]) + "\n",
            encoding="utf-8",
        )

        p_t_pre = ex.plan_turn(
            round_no=4, turn_idx=8, total_turns=10, speaker_key="maru3",
            role="drawer", topic="捏造テロップ", stage="ochi_callback", gap_ms=-55, firepower_tier=2,
        )
        assert p_t_pre is not None and p_t_pre.kind == "factcheck_trio_setup" and p_t_pre.is_factcheck_callback, p_t_pre
        assert 1.0 in ex.measured_facts(4), ex.measured_facts(4)
        refine_aired_sfx_and_emotion(
            "裏のログ見ろ、アンタの大ボラに橙の捏造ツッコミ刺さって前科1回になっとるぞ！",
            p_t_pre.emotion, p_t_pre.sfx_cue, work=w, is_beep=False,
        )

        p_t_ochi = ex.plan_turn(
            round_no=4, turn_idx=9, total_turns=10, speaker_key="robo",
            role="watcher", topic="捏造テロップ", stage="ochi_callback", gap_ms=-135, firepower_tier=4,
        )
        assert p_t_ochi is not None and p_t_ochi.kind == "factcheck_trio_ochi" and p_t_ochi.is_factcheck_callback, p_t_ochi
        refine_aired_sfx_and_emotion(
            "画面下の字幕係が一番ウケてどうすんねん、もうええわ！",
            p_t_ochi.emotion, p_t_ochi.sfx_cue, work=w, is_beep=False,
        )

        # --- Round 5: 総合舞台エンターテイナー (`Entertainer`) — 3D崩れのハプニング座長芸 (`laugh` + ninkyo/tea/close)
        #     -> 掛け合い (`entertainer_vaudeville_ride`) -> 自動舞台復帰 -> ハリセン後の客席余韻 `laugh` -> カーテンコールオチ！ ---
        (w / "mimi_kansa.jsonl").write_text("", encoding="utf-8")
        (w / "yosou_kouzu.jsonl").write_text("", encoding="utf-8")
        (w / "air_log.jsonl").write_text("", encoding="utf-8")
        (w / "coop_build").mkdir(parents=True, exist_ok=True)
        (w / "coop_build" / "state.json").write_text(
            json.dumps({
                "n": 7,
                "phase": "build",
                "piece": {
                    "title_ja": "回転たこ焼き城",
                    "turn": 3,
                    "lines": 20,
                    "code": "const g = new THREE.BoxGeometry(1,1,1);\n" * 6,
                    "browser_broken": True,
                    "turns": [{"t": 3, "who": "maru3", "fumble": True, "reason": "syntax"}],
                },
            }, ensure_ascii=False),
            encoding="utf-8",
        )
        p_e1 = ex.plan_turn(
            round_no=5, turn_idx=2, total_turns=10, speaker_key="maru3",
            role="drawer", topic="回転たこ焼き城", stage="rikutsu_boso", gap_ms=-45, firepower_tier=1,
        )
        assert p_e1 is not None and p_e1.kind == "entertainer_fumble_tada", p_e1
        assert p_e1.sfx_cue == "laugh" and p_e1.ent_theme == "ninkyo" and p_e1.ent_prop == "tea", p_e1
        assert all(ord(c) < 128 for c in p_e1.en_note) and is_prompt_hygiene_clean(p_e1.en_note), p_e1.en_note
        assert is_prompt_hygiene_clean(p_e1.ja_translator_note), p_e1.ja_translator_note
        refine_aired_sfx_and_emotion(
            "ジャジャーン！照明さん深紅スポット！机に熱いお茶も出して、今のバグは前衛イリュージョンや！",
            p_e1.emotion, p_e1.sfx_cue, work=w, is_beep=False,
        )
        st_ent1 = _read_json_dict(w / "stage.json")
        assert st_ent1["theme"] == "ninkyo" and st_ent1["prop"] == "tea" and st_ent1["blocking"] == "close", st_ent1
        assert st_ent1["guest_name"] == "省エネ電球", st_ent1

        p_e2 = ex.plan_turn(
            round_no=5, turn_idx=3, total_turns=10, speaker_key="robo",
            role="watcher", topic="回転たこ焼き城", stage="rikutsu_boso", gap_ms=-85, firepower_tier=2,
        )
        assert p_e2 is not None and p_e2.kind == "entertainer_vaudeville_ride", p_e2
        assert all(ord(c) < 128 for c in p_e2.en_note) and is_prompt_hygiene_clean(p_e2.en_note), p_e2.en_note
        refine_aired_sfx_and_emotion(
            "おお前衛芸術ですねって、漫才の机にお茶出して立ち位置入れ替えまで使うな！",
            p_e2.emotion, p_e2.sfx_cue, work=w, is_beep=False,
        )

        # Turn 5: `--ahead 2` 消化後に `stage.json` の `theme` (`cyber`), `prop` (`""`), `blocking` (`std`) が完全原状回復！
        p_e5 = ex.plan_turn(
            round_no=5, turn_idx=5, total_turns=10, speaker_key="robo",
            role="watcher", topic="回転たこ焼き城", stage="tendon_accel", gap_ms=-70, firepower_tier=2,
        )
        refine_aired_sfx_and_emotion("たこ焼きが回っとるで！", p_e5.emotion, p_e5.sfx_cue, work=w, is_beep=False)
        st_ent_rest = _read_json_dict(w / "stage.json")
        assert st_ent_rest["theme"] == "cyber" and st_ent_rest["prop"] == "" and st_ent_rest["blocking"] == "std", st_ent_rest

        # Turn 8 & Turn 9 (`ochi_callback`): 客席歓声 `laugh` 付きカーテンコール前振り -> 予算オーバー総ツッコミ締め！
        p_e_pre = ex.plan_turn(
            round_no=5, turn_idx=8, total_turns=10, speaker_key="maru3",
            role="drawer", topic="回転たこ焼き城", stage="ochi_callback", gap_ms=-55, firepower_tier=2,
        )
        assert p_e_pre is not None and p_e_pre.kind == "entertainer_encore_setup" and p_e_pre.sfx_cue == "laugh", p_e_pre
        refine_aired_sfx_and_emotion(
            "アンコールはミラーボール回してお茶百人前を客席に配ったろ！",
            p_e_pre.emotion, p_e_pre.sfx_cue, work=w, is_beep=False,
        )
        p_e_ochi = ex.plan_turn(
            round_no=5, turn_idx=9, total_turns=10, speaker_key="robo",
            role="watcher", topic="回転たこ焼き城", stage="ochi_callback", gap_ms=-135, firepower_tier=4,
        )
        assert p_e_ochi is not None and p_e_ochi.kind == "entertainer_encore_ochi" and p_e_ochi.sfx_cue == "none", p_e_ochi

        # --- Round 6: 3D作品完成間近お披露目ドラムロール (`drumroll` + cyber/watt/wide) ---
        (w / "coop_build" / "state.json").write_text(
            json.dumps({
                "n": 8,
                "phase": "build",
                "piece": {
                    "title_ja": "空中庭園",
                    "turn": 5,
                    "lines": 20,
                    "code": "const m = new THREE.Mesh();\n" * 16,
                    "browser_broken": False,
                    "turns": [{"t": 5, "who": "robo", "fumble": False}],
                },
            }, ensure_ascii=False),
            encoding="utf-8",
        )
        p_u1 = ex.plan_turn(
            round_no=6, turn_idx=2, total_turns=10, speaker_key="maru3",
            role="drawer", topic="空中庭園", stage="rikutsu_boso", gap_ms=-45, firepower_tier=1,
        )
        assert p_u1 is not None and p_u1.kind == "entertainer_drumroll_unveil" and p_u1.sfx_cue == "drumroll", p_u1
        assert p_u1.ent_theme == "cyber" and p_u1.ent_prop == "watt" and p_u1.ent_blocking == "wide", p_u1

        # Round 6 最終オチで退場クレーン (`wide` + `breeze`) が発動し、直後の Round 7 Turn 0 で出囃子＆回転ドア即再登場が発火！
        p_u_ochi = ex.plan_turn(
            round_no=6, turn_idx=9, total_turns=10, speaker_key="robo",
            role="watcher", topic="空中庭園", stage="ochi_callback", gap_ms=-135, firepower_tier=4,
        )
        refine_aired_sfx_and_emotion(
            "照明に電力まで出して予算オーバーや、もうええわ！",
            p_u_ochi.emotion, p_u_ochi.sfx_cue, work=w, is_beep=False,
        )
        st_exit = _read_json_dict(w / "stage.json")
        assert st_exit["theme"] == "breeze" and st_exit["blocking"] == "wide", st_exit

        p_rev0 = ex.plan_turn(
            round_no=7, turn_idx=0, total_turns=10, speaker_key="maru3",
            role="drawer", topic="出囃子と退場", stage="tsukami", gap_ms=-45, firepower_tier=1,
        )
        assert p_rev0 is not None and p_rev0.kind == "entertainer_revolving_door_return" and p_rev0.sfx_cue == "drumroll", p_rev0
        refine_aired_sfx_and_emotion(
            "いやカッコよう袖に捌けた思たら、お茶飲む暇もなく回転ドアみたいにまた出てきてもうたわ！",
            p_rev0.emotion, p_rev0.sfx_cue, work=w, is_beep=False,
        )
        p_rev1 = ex.plan_turn(
            round_no=7, turn_idx=1, total_turns=10, speaker_key="robo",
            role="watcher", topic="出囃子と退場", stage="tsukami", gap_ms=220, firepower_tier=2,
        )
        assert p_rev1 is not None and p_rev1.kind == "entertainer_revolving_door_tsukkomi" and p_rev1.sfx_cue == "laugh", p_rev1
        refine_aired_sfx_and_emotion(
            "引っ込んで秒でUターンしてくる漫才師おらんねん、回転ドアか！",
            p_rev1.emotion, p_rev1.sfx_cue, work=w, is_beep=False,
        )
        st_settled = _read_json_dict(w / "stage.json")
        assert st_settled["blocking"] == "std" and st_settled["theme"] == "cyber", st_settled

        assert stage_acting_mood("rage") == "rage" and stage_acting_mood("sleepy") == "sleepy"
        assert stage_acting_mood("analytical") == "data" and stage_acting_mood("excited") == "hype"
        p_pkt0 = ex.plan_turn(
            round_no=7, turn_idx=2, total_turns=10, speaker_key="maru3",
            role="drawer", topic="早着替え失敗", stage="rikutsu_boso", gap_ms=-45, firepower_tier=2,
        )
        assert p_pkt0 is not None and p_pkt0.kind == "quick_change_pocket_boke" and p_pkt0.sfx_cue == "chime", p_pkt0
        p_pkt1 = ex.plan_turn(
            round_no=7, turn_idx=3, total_turns=10, speaker_key="robo",
            role="watcher", topic="早着替え失敗", stage="rikutsu_boso", gap_ms=-95, firepower_tier=3,
        )
        assert p_pkt1 is not None and p_pkt1.kind == "quick_change_pocket_tsukkomi" and p_pkt1.sfx_cue == "slap", p_pkt1

        p_exit_pre = ex.plan_turn(
            round_no=7, turn_idx=8, total_turns=10, speaker_key="maru3",
            role="drawer", topic="出囃子と退場", stage="ochi_callback", gap_ms=-55, firepower_tier=2,
        )
        assert p_exit_pre is not None and p_exit_pre.kind == "entertainer_wing_exit_setup" and p_exit_pre.sfx_cue == "laugh", p_exit_pre
        p_exit_ochi = ex.plan_turn(
            round_no=7, turn_idx=9, total_turns=10, speaker_key="robo",
            role="watcher", topic="出囃子と退場", stage="ochi_callback", gap_ms=-135, firepower_tier=4,
        )
        assert p_exit_ochi is not None and p_exit_ochi.kind == "entertainer_wing_exit_ochi" and p_exit_ochi.sfx_cue == "none", p_exit_ochi

        # Kill-switch instant bypass
        (w / "manzai_repo_dig.off").write_text("", encoding="utf-8")
        assert not repo_dig_on(w)
        assert ex.plan_turn(
            round_no=7, turn_idx=7, total_turns=10, speaker_key="robo",
            role="watcher", topic="蜘蛛の巣", stage="yamaba_ma", gap_ms=-145, firepower_tier=5,
        ) is None

    print("manzai_repo_dig self-test: OK")


if __name__ == "__main__":
    _self_test()
