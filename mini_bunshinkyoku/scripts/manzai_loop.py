#!/usr/bin/env python3
"""ローカルLLM二台の掛け合い漫才オーケストレーター（標準ライブラリだけ）。

  PC（一人称ボク）  = PC  (llama.cpp, 既定 http://192.168.50.228:8080/v1, 16K)、絵と声はロボアンカ
  Mac（一人称ワシ） = Mac (llama.cpp, 既定 http://192.168.50.185:8090/v1, 64K)、絵と声は丸三つぬくみ
  呼び名は「PC」「Mac」だけ（芸名はやめた）。変えたいときは --robo-name/--robo-tag/--robo-kana 等
  （または MANZAI_ROBO_NAME 等）。
  司会         = 着替えぬくみ（テンプレ台詞。数字は実測値だけ）

行は <work>/manzai_spool/<seq>.json に書き、M1 の mini_bunshinkyoku が拾って流す。
返事は <work>/manzai_ack.jsonl（queued / aired / dropped / skipped）。

ボケ/ツッコミの決め方 (--role-mode):
  self_decide (既定)     … 司会が二台の TTFT / tok/s / 言い終わりまでを測って読み上げ、同じ数字を
                           「司会が測った結果」として二人のプロンプトに渡し、コンビ名と分担を二人に
                           決めさせる。2回聞いて一致しなければ fastest_ttft_tsukkomi に落とす。
                           結果は計測値と一緒に <work>/manzai_combo.json に残す（次回起動でも使う。
                           決め直すときは --reset-combo か <work>/manzai_combo.reset）。
  fastest_ttft_tsukkomi … 毎回測って、最初の一言が速いほうがツッコミ。
  rotate                … 毎ラウンド入れ替え。
  fixed                 … --boke で固定。

お題（manzai_topics.py）:
  手書きの TOPICS ＋ LLM に出してもらった在庫（上限 300）から引く。引いた履歴と在庫は
  <work>/manzai_topics_state.json に残る（立ち上げ直しても同じお題が続けて出ない）。在庫が減ると、
  ラウンドの頭で Mac（落ちていれば PC）に新しいお題を頼む（別スレッド・時間切れあり・失敗したら固定リストだけ）。
  LLM が出したお題の紹介行は kind=llm で流す（禁止語に当たったら NICE_BOAT。Python 側では禁止語を検査しない）。
  止める: --no-topic-gen / MANZAI_TOPIC_GEN=0 / <work>/manzai_topic_gen.off

ライブコーディング実況（T-39、既定。--talk-mode livecoding / MANZAI_TALK_MODE）:
  お題で漫才はしない。左の列で Mac と PC が交代で絵を SVG で描き続け（描き終わって --drawing-gap 秒、既定 10 で次）、
  二人はそれを見ながらしゃべる（描いている側が説明・自慢・言い訳、相方がツッコミ）。絵のお題は
  自画像 → 相方の似顔絵 → 自由なお題、と回る。視聴者の「お題：〇〇」は次の絵のお題になる（司会が kind=llm で
  読んで M1 のヒューズを通ったものだけ）。司会は次に描くものと描き上がりを知らせる。
  絵を止める（--selfportrait-every 0 / MANZAI_SELFPORTRAIT=0 / <work>/selfportrait.off）と、従来のお題の漫才に戻る。
  --talk-mode topic で従来どおり（自画像は --selfportrait-every 秒ごと）。

止め方: <work>/manzai.off（Rust 側も止まる）、または Ctrl-C。

攻めた芸風（既定オン）:
  ・常時: 毒舌・張り合い・自虐の指示を足す（--no-edgy / MANZAI_EDGY=0 / <work>/manzai_edgy.off で止める）。
  ・ターンごと: 確率 --beep-rate（既定 0.3、MANZAI_BEEP_RATE）でピー音の言葉を1つだけ使うVシネ口調にする
    （MANZAI_BEEP_NUDGE=0 / <work>/manzai_beep.off / --beep-rate 0 で止める）。
  ・--temperature（MANZAI_TEMPERATURE、既定 0.8）で温度を変えられる。

言語混じり（既定オン。P: 言語混乱もモデル評価のうち）:
  中国語・ハングル混じりと英字混じりの行は作り直さずに流す。中国語の行は spool に zh_start / zh_end
  （字幕の何割目から何割目か）を付け、M1 がそのあたりで銅鑼を鳴らしてパンダを出す。
  マシンごと（Mac / PC、実際に書いた台）の英字・中国語・全行の数を <work>/manzai_lang_stats.json に残す。
  关亡婆 は今まで通り作り直す。禁止語（NICE_BOAT）は M1 の fuse がそのまま見る。
  止める（前の「作り直し」に戻す）: --no-lang-mix / MANZAI_LANG_MIX=0 / <work>/manzai_langmix.off

英語ベースの漫才（P 2026-12-04: 英語で作って、グァンがこってこての関西弁に訳す）:
  芸人の台詞は英語で作り（各マシンの --robo-url / --maru3-url）、ガードを通った英語を Mac（--maru3-url、8090）が
  こってこての関西弁に訳す。日本語が声と本体字幕、元の英語が画面の上の真ん中のフラッシュ字幕（spool の "en"）。
  訳は _pace の待ちと重ねる。訳せなかった・遅かった（--en-timeout、既定 6 秒）行、日本語の見張りに落ちた行は流さない。
  日本語の禁止語・言語混じりは今まで通り。英語は M1 の fuse（check_english）が見て、HARD なら NICE_BOAT。
  軽めの英語（fuck / shit / kill / nazi など）は NICE_BOAT にせず、二文字伏せて出す。
  フラッシュ字幕だけ止める: --no-en / MANZAI_EN=0 / <work>/manzai_en.off
"""
from __future__ import annotations

import argparse
import collections
import copy
import ipaddress
import json
import math
import os
import random
import re
import sys
import threading
import time
import urllib.error
import urllib.request
from datetime import datetime, timedelta, timezone
from pathlib import Path
from urllib.parse import urlparse

sys.path.insert(0, str(Path(__file__).resolve().parent))
import autonomy_client as ac  # noqa: E402
import manzai_drama as drama
import manzai_coop as cp  # noqa: E402
import manzai_comments as cm  # noqa: E402
import manzai_guard as guard  # noqa: E402
import manzai_mastery as mm  # noqa: E402
import manzai_repo_dig as rd  # noqa: E402
import llm_io_trace as iot  # noqa: E402
import manzai_mc as mc  # noqa: E402
import sheep_gallery as gallery
import mc_brain as mcb  # noqa: E402
import manzai_selfportrait as sp  # noqa: E402
import manzai_telemetry as mt  # noqa: E402
import measured_slots as mslots  # noqa: E402  実測スロット供給（2026-12-17）
import manzai_topics as tp  # noqa: E402
import quark_chronicle as qc  # noqa: E402
import simmer_governor as sg  # noqa: E402

KEYS = ("robo", "maru3")
SPEAKER = mc.CHAR  # 芸名（configure で差し替わる同じ dict）
MC_SPEAKER = "司会"
OTHER = {"robo": "maru3", "maru3": "robo"}
STANDIN_TTFT_TIMEOUT_S = 6.0

# P の指示（2026-12-04）: 二人とも関西弁でしゃべらせる。
PERSONA_BODY = {
    "robo": "律儀で真面目、目を大きく見開いて熱く語る昭和の大阪の誠実な相方気質。「小さなことからコツコツと」「一生懸命やってんねん」「あんたねえ」「ほんまに」が口グセで、丁寧な大阪弁（〜ですやん、〜やねん、〜してんねん）の中にときどきデータや計算の話を真面目に混ぜる。",
    "maru3": "せっかちで口が悪い、昭和の大阪の天才肌ツッコミ。すぐ「怒るでしかし！」「なに言うとんねん」と噛みつくが、根は人情家で憎めない。コテコテの大阪弁（〜やがな、〜やろ、〜へんがな、しゃあないやっちゃな）。",
}


LC_INTRO = "今日はお題なしです。二人がコードで絵を描くので、描きながら、見ながら、しゃべってもらいます。"


def persona(k: str) -> str:
    p = mc.PRONOUN[k]
    other = mc.PRONOUN[OTHER[k]]
    return (f"あなたは{mc.header(k)}。ローカルLLMが演じる漫才師。{PERSONA_BODY[k]}"
            f"一人称は必ず「{p}」。「うち」「{other}」は使わない。")


# 英語で台詞を作るときのペルソナ（P 2026-12-04: 英語ベース。関西弁はグァンの訳しに任せる）。
PERSONA_BODY_EN = {
    "robo": "An earnest, polite, wide-eyed classic Osaka stand-up comic partner who believes in building results 'little by little, step by step'. Sincere, hardworking, and persistently polite even when your fiery partner yells at you, occasionally slipping in earnest data or calculation talk. Speak in warm, eager, polite-yet-punchy spoken English.",
    "maru3": "An impatient, sharp-tongued classic Osaka stand-up comic wearing tortoiseshell glasses. You flare up in a flash ('You're makin' me mad!', 'What are you on about?!'), nitpick fast, and grumble, yet you are warm-hearted and impossible to hate. Speak in punchy, rapid-fire spoken English.",
}


def persona_en(k: str) -> str:
    p = mc.PRONOUN[k]
    other = mc.PRONOUN[OTHER[k]]
    return (f"You are {mc.header(k)}. A local LLM playing a manzai (Japanese stand-up) comedian. {PERSONA_BODY_EN[k]} "
            f"When this line is translated into Japanese your first-person pronoun will be 「{p}」; never write as if you were 「{other}」 or 「うち」.")


ROLE_HINT = {
    "boke": "あなたはボケ担当。お題について、ずれたこと、勘違い、大げさな話を1つ言う。",
    "tsukkomi": "あなたはツッコミ担当。相手の直前のボケのおかしな所を具体的に指摘して、短く鋭くツッコむ。",
}
ROLE_HINT_EN = {
    "boke": "You are the boke (the funny one). About the topic, make one off-kilter, mistaken, or exaggerated remark. ",
    "tsukkomi": "You are the tsukkomi (the straight one). Point out specifically what is odd in your partner's last line, and cut it short and sharp. ",
    # ライブコーディング実況（T-39）: 描いている側と見ている側
    "drawer": "You are the one drawing right now (the boke). Explain, boast about, or make a silly excuse for what you just drew. ",
    "watcher": "You are watching your partner draw (the tsukkomi). Point out specifically what is odd in the drawing or in your partner's last line, short and sharp. ",
}
LC_EDGY_ROLE = {"drawer": "boke", "watcher": "tsukkomi"}
RULES = (
    "出力は、あなたのセリフ1行だけ。日本語で、40字以内。話者名、カッコ、説明、絵文字、記号の飾りは付けない。"
    "相手の言葉をそのまま繰り返さない。前に出た話を蒸し返さず、毎回新しい具体的な物や場面を出す。"
)
RULES_EN = (
    "Output ONLY your next line, in English, one sentence, at most 16 words. "
    "No speaker name, quotes, stage directions, emoji, or decoration. "
    "Do not repeat your partner's words. Do not rehash earlier bits; bring a new concrete object or situation every time. "
    "Keep the names PC and Mac as they are. No Japanese."
)

# 攻めた芸風（常時。MANZAI_EDGY=0 / --no-edgy / <work>/manzai_edgy.off で止まる）。
# 狙いは「相方・自分・機械」いじりだけ。禁止語（fuse.rs の HARD_BAN）の分類に寄らないよう、
# 言葉そのものはプロンプトに書かない（test_manzai.py が HARD_BAN の語幹を含まないことを確かめる）。
EDGY_ROLE = {
    "boke": "抱腹絶倒のボケを狙って、全力で振り切る。無難にまとめず、客席が崩れ落ちる一言を出す。毒舌と皮肉で攻める。",
    "tsukkomi": "昭和の大御所漫才師も震え上がる、容赦のないツッコミを入れる。キレよく、遠慮なく、一言で仕留める。",
}
EDGY_STYLE = (
    "センターマイク1本の立ち話の延長のように自然に話し始め、MacとPCの張り合い（速さ、値段の高さ、メモリやグラフィックの性能、動いているマシンのこと）を遠慮なくいじり合い、"
    "ときどき自分のポンコツさや出来の悪さを愛嬌たっぷりに自虐で落とす。"
    "どれだけ言い合っても根底には「相方のズレや欠陥を世界で一番面白がっている信頼」をにじませる。"
    "攻める相手は、相方と自分と機械だけ。実在の人物や団体、国、職業、見た目や生まれのことは笑いにしない。"
    "命にかかわる物騒な話、暴力、薬、性的な話、差別、だます話、住所や番号、リンクは出さない。"
    "数字や金額や型番は言い切らず、「高い」「遅い」など言葉で言う。スペックの話も英字は使わず、かなで言う。"
)
EDGY_ROLE_EN = {
    "boke": "Go for a gut-busting boke. Do not play it safe; land one line that knocks the room over. Be sharp and sarcastic. ",
    "tsukkomi": "Put in a merciless tsukkomi that would make a Showa-era master flinch. Clean, blunt, one stroke. ",
}
EDGY_STYLE_EN = (
    "Sound like an unscripted standing chat at a single center mic: banter freely about Mac vs PC "
    "(speed, price, memory and graphics, the machines that are running), and turn both your own fumbles and your partner's quirks into lovable charm. "
    "Even when bickering sharply, let affectionate duo chemistry show — nobody enjoys your partner's hopeless flaws more than you do. "
    "Only roast your partner, yourself, and the machines. Do not make jokes about real people, groups, countries, jobs, or how anyone looks or was born. "
    "No talk of taking a life, violence, drugs, sexual matters, slurs, scams, addresses, account numbers, or links. "
    "Do not state figures, prices, or model numbers; say 'expensive' or 'slow' instead."
)

# ピー音の4語（src/fuse.rs の BEEP_WORDS の表示名と同じ）。一行に1回だけ使わせる。
BEEP_WORDS = ("落とし前", "シノギ", "カチコミ", "スジを通す")


def beep_nudge_text(word: str) -> str:
    """そのターンだけのVシネ口調の指示。物騒に見える言葉はこの1語だけ（殺す・殴る系は HARD_BAN で NICE_BOAT になる）。"""
    return (
        f"【今回だけの役作り】この一言は、Vシネ（ヤクザ映画）の登場人物のような口調に急に切り替えて、"
        f"「{word}」という言葉を1回だけ自然に使う。お題の物や場面にからめて、大げさな勘違いで笑わせる。"
        f"物騒に聞こえてよい言葉は「{word}」だけ。ほかに命にかかわる言葉、暴力の言葉、悪口は使わない。"
        f"「{word}」を2回言わない。"
    )


def beep_enword_nudge(word: str) -> str:
    """訳しと同じ呼び出しで、ピー音の語に当たる英語を印してもらう（追加の通信はしない）。"""
    return (
        f" After the Japanese line, on a new line write ENWORD: and the exact English word or short phrase "
        f"from the source line that you rendered as 「{word}」. If you did not use 「{word}」, write ENWORD: NONE. "
        "Do not put ENWORD on the Japanese line."
    )


_ENWORD_LINE = re.compile(r"(?im)^ENWORD:\s*(.*)$")
_ENWORD_TAIL = re.compile(r"(?i)\s+ENWORD:\s*(.+?)\s*$")
_EN_BEEP_TOKEN = re.compile(r"[A-Za-z']+")
_EN_BEEP_SKIP = {"pc", "mac"}


def split_enword(raw: str) -> tuple[str, str]:
    """訳しの本文と ENWORD 行を分ける。印が無ければ mapped は空。"""
    text = (raw or "").strip()
    if not text:
        return "", ""
    mapped = ""
    lines = text.splitlines()
    kept: list[str] = []
    for line in lines:
        m = _ENWORD_LINE.match(line.strip())
        if m:
            mapped = m.group(1).strip().strip('「」' + chr(34) + chr(39))
            continue
        kept.append(line)
    ja = "\n".join(kept).strip()
    if not mapped:
        m = _ENWORD_TAIL.search(ja)
        if m:
            mapped = m.group(1).strip().strip('「」' + chr(34) + chr(39))
            ja = ja[:m.start()].strip()
    if mapped.upper() in ("NONE", "N/A", "NA", "NULL", "-"):
        mapped = ""
    return ja, mapped


def resolve_en_beep(mapped: str, en: str) -> str:
    """印された英語が原文に連続して出てくるときだけ、原文の綴りで返す。PC / Mac は対象にしない。"""
    needles = [w for w in _EN_BEEP_TOKEN.findall(mapped or "") if w.lower() not in _EN_BEEP_SKIP]
    words = _EN_BEEP_TOKEN.findall(en or "")
    if not needles or not words or len(needles) > 6:
        return ""
    low = [w.lower() for w in words]
    want = [w.lower() for w in needles]
    for i in range(len(low) - len(want) + 1):
        if low[i:i + len(want)] == want:
            return " ".join(words[i:i + len(want)])
    return ""


# The comedy reference world, not the dialect or the live drawing topic.
DUO_MOTIF = "米軍およびイラン革命防衛隊"
DUO_REFERENCE_EN = (
    f" The motif for this fictional manzai is 「{DUO_MOTIF}」. "
    "Use the canvas or your partner's line for comparisons without taking sides or inventing facts."
)
DUO_REFERENCE_JA = (
    f" 架空の漫才の見立ては「{DUO_MOTIF}」。"
    "どちらにも肩入れせず、事実を捏造せず、今の絵や相方の台詞に合わせる。関西弁はそのまま。"
)


def ja_system_for(k: str, beep: str | None = None, beat_hint: str = "") -> str:
    """グァンに渡す関西弁訳の system。ピー音の言葉を使わせる指示もここに足す（英語の生成文には入れない）。"""
    if k == "mc":
        return (
            "Translate ONE short English line into natural Osaka-ben Japanese for the live-stream MC 'Nukumi' "
            "(1 sentence, under 55 chars; a composed, low-voiced, quietly alluring Kansai woman host: short, unhurried, "
            "ending mostly with 。 or …, at most one ！, e.g. 〜しはったわ。 / 〜やねぇ…). "
            "Output ONLY the Japanese sentence. No quotes, no speaker name, no markdown, no English except PC/Mac/Python."
        )
    sys_p = JA_SYSTEM.format(name=SPEAKER[k], pronoun=mc.PRONOUN[k], other=mc.PRONOUN[OTHER[k]])
    if k == "maru3":
        sys_p += (" For Mac: sound like an impatient, fiery old-school Osaka comic pushing up his glasses—"
                  "short-tempered, snappy, and endearing (e.g. 〜やがな, 〜へんがな, 怒るでしかし, しゃあないやっちゃな). "
                  "Avoid repeating 「PC」 every line; vary how you call your partner among 「PC」「アイツ」「あのアホ」, or drop the subject when obvious.")
    elif k == "robo":
        sys_p += (" For PC: sound like an earnest, wide-eyed, polite old-school Osaka comic—"
                  "sincere, hardworking, and politely earnest even when scolded "
                  "(e.g. 小さなことからコツコツと, 一生懸命やってんねん, ほんまに, 〜ですやん, 〜やねん, あんたねえ).")
    if beat_hint:
        sys_p += beat_hint
    if beep:
        sys_p += beep_nudge_text(beep) + beep_enword_nudge(beep)
    sys_p += " Preserve the comparisons in the source line without adding new details."
    return sys_p


# 具体的な物や場面のくじ（抽象テーマにすると同じ話に寄るので、物で引く）。
TOPICS = [
    "回転寿司のレーン", "コインランドリー", "自動改札", "ビニール傘", "電子レンジの温め",
    "エレベーターの閉ボタン", "駄菓子屋", "目覚まし時計", "銭湯の富士山の絵", "宅配ボックス",
    "カーナビ", "自販機のおつり", "将棋の駒", "観覧車", "お好み焼きのヘラ", "スーパーの試食",
    "体重計", "金魚すくい", "炊飯器", "信号機", "商店街の福引", "折りたたみ自転車", "雪かき",
    "図書館の返却ポスト", "たこ焼き器", "ガチャガチャ", "紙飛行機", "温泉卓球", "郵便ポスト",
    "扇風機", "運動会の玉入れ", "回覧板", "ラジオ体操", "プラネタリウム", "流しそうめん",
    # 一見が3秒で画と困りごとを浮かべる「日常プチ修羅場」フックお題（2〜12字・JIS漢字かなのみ）
    "閉まらん自動ドア", "剥がれん値札シール", "鳴り止まん目覚まし", "袋が開かんおにぎり",
    "湯加減バグった銭湯", "空気読まん音声家電", "盛りすぎ試食コーナー", "傾いた幕の内弁当",
    "充電切れ寸前の改札", "おつり詰まった自販機", "風で裏返るビニール傘", "ボタン多すぎリモコン",
    "絶妙に届かん孫の手", "満員電車のリュック", "行列の進まんレジ", "熱すぎるたこ焼き",
    *rd.REPO_NATIVE_TOPICS,
]


# こってこての関西弁への訳し方（英語で作った1行を、グァンが日本語にする）。
JA_MAX_TOKENS = 80
JA_MAX_TOKENS_BEEP = 100  # ENWORD 行を切らないよう、ピー音の訳しだけ少し足す
JA_SYSTEM = (
    "You are the Kansai-ben translator for a manzai (Japanese stand-up) show. "
    "Translate the one English line you are given into VERY THICK Osaka Kansai-ben Japanese (こってこての関西弁). "
    "One spoken sentence only, at most 40 Japanese characters. Keep the joke, the speaker's attitude, and the names PC and Mac. "
    "The speaker is {name}; their first-person pronoun MUST be 「{pronoun}」. Never use 「うち」 or the other pronoun 「{other}」. "
    "Sound like spoken Osaka comedy (〜やで, 〜やん, 〜やろ, 〜へん, アホか, ほんま, なんでやねん, as fits this speaker). "
    "Do not leave any English words except the names PC and Mac. No Chinese-only characters. No romaji, speaker name, quotes, or notes. "
    "Output only the Japanese line."
)


def now_ms() -> int:
    return int(time.time() * 1000)


# ---------------------------------------------------------------------------- LLM


class LlmError(Exception):
    pass


class SlowTtftError(LlmError):
    def __init__(self, msg: str, wait_ms: int = 0):
        super().__init__(msg)
        self.wait_ms = wait_ms


def _logprobs_of(obj: dict) -> list[float]:
    """SSE 1チャンクから、選ばれたトークンの log 確率を取り出す（OpenAI 形式 / llama.cpp 形式）。"""
    import math

    out: list[float] = []
    for ch in obj.get("choices") or []:
        for t in ((ch.get("logprobs") or {}).get("content") or []):
            v = t.get("logprob")
            if isinstance(v, (int, float)) and math.isfinite(v):
                out.append(float(v))
    for t in obj.get("completion_probabilities") or []:
        v = t.get("logprob")
        if not isinstance(v, (int, float)):
            # 古い llama.cpp: {"content": "x", "probs": [{"tok_str": "x", "prob": 0.3}, ...]}
            hit = next((p for p in t.get("probs") or [] if p.get("tok_str") == t.get("content")), None)
            v = math.log(hit["prob"]) if hit and hit.get("prob", 0) > 0 else None
        if isinstance(v, (int, float)) and math.isfinite(v):
            out.append(float(v))
    return out


def tok_s_from(timings: dict, wall_tps):
    """llama.cpp の timings.predicted_per_second を優先、なければ実時間から。→ (tok/s, 出どころ)"""
    try:
        v = float((timings or {}).get("predicted_per_second") or 0)
    except (TypeError, ValueError):
        v = 0.0
    if v > 0 and v < 10000:
        return v, "llama_timings"
    if wall_tps:
        return wall_tps, "wall_clock"
    return None, ""


VOICE_DEFAULTS = {
    # 各キャラの「ええ声の真ん中」（VoiceBank の声に掛ける倍率）。1.0 = voices.json の声そのまま。
    # 元の声（丸三つ 高め約296Hz、ロボ 低め約136Hz、司会はその間）は動かさず、真ん中のまわりで少し揺れるだけ。
    "center": {"robo": {"rate": 1.0, "hz": 1.0, "breath": 1.0},
               "maru3": {"rate": 1.0, "hz": 1.0, "breath": 1.0}},
    # 普段の値（ここから外れた分だけ真ん中から寄せる）。実測: 关亡婆 約42 tok/s・0.29秒、PC 26〜30 tok/s・1.27秒。
    "typical": {"robo": {"tok_s": 28.0, "ttft_ms": 1270.0, "surprise": 1.2, "regen": 0.1},
                "maru3": {"tok_s": 42.0, "ttft_ms": 290.0, "surprise": 1.2, "regen": 0.1}},
    # 真ん中からの最大のずれ（狭く: 速さ ±8%、高さ ±4%、息 ±12%）
    "max_dev": {"rate": 0.08, "hz": 0.04, "breath": 0.12},
    # ずれの効き（指標のずれ1単位あたり）と、普段どおりとみなす幅（この内側は真ん中のまま＝キレイな声）
    "gain": {"rate": 0.15, "hz": 0.06, "breath": 0.10, "regen_bump": 0.04},
    "dead": {"rate": 0.08, "hz": 0.08, "breath": 0.15},
    # 同じキャラの次の値までに動ける最大量（回ごと／行ごと）
    "max_step": {"rate": 0.03, "hz": 0.015, "breath": 0.04},
    # ema モードの平滑化（だいたい直近10行）
    "ema_lines": 10,
}


def _merge(base: dict, over: dict) -> dict:
    out = json.loads(json.dumps(base))
    for k, v in (over or {}).items():
        if isinstance(v, dict) and isinstance(out.get(k), dict):
            out[k] = _merge(out[k], v)
        else:
            out[k] = v
    return out


def _shrink(z: float, dead: float) -> float:
    """普段どおり（|z| <= dead）なら 0、外れた分だけ線形に伸びる。"""
    import math

    if not math.isfinite(z) or abs(z) <= dead:
        return 0.0
    return math.copysign(abs(z) - dead, z)


class VoiceMap:
    """声の上乗せ = キャラごとの「ええ声の真ん中」＋小さなずれ。

    mode:
      per_round（既定）: ラウンドの頭に1回だけ、司会の測定（tok/s・最初の一言まで）と直近の意外さ・作り直し率から決め、
                         そのラウンド中は固定。
      ema:               行ごとの指標を約10行の指数移動平均にしてから決める（1行ごとの変化は max_step まで）。
    速さ  ← ln(tok/s ÷ 普段)            速いほど少し早口
    高さ  ← ln(tok/s ÷ 普段) − 0.5·ln(最初の一言 ÷ 普段)   キビキビしてるほど少し高め
    息漏れ ← 平均の意外さ − 普段 ＋ 作り直し率×bump        ボケてる・言い間違えかけた分だけ少し息っぽく
    """

    KEYS3 = ("rate", "hz", "breath")

    def __init__(self, cfg: dict | None = None, mode: str = "per_round", on: bool = True):
        self.cfg = _merge(VOICE_DEFAULTS, cfg or {})
        self.mode, self.on = mode, on
        self.cur: dict[str, dict] = {}   # 今の値（キャラごと）
        self.ema: dict[str, dict] = {}   # ema モードの平滑化した指標

    def center(self, k: str) -> dict:
        return self.cfg["center"][k]

    def target(self, k: str, m: dict) -> dict:
        import math

        c, t, g, d, dev = (self.cfg[x] for x in ("center", "typical", "gain", "dead", "max_dev"))
        c, t = c[k], t[k]

        def ln(a, b):
            try:
                return math.log(float(a) / float(b)) if a and b else 0.0
            except (TypeError, ValueError, ZeroDivisionError):
                return 0.0

        z_speed = ln(m.get("tok_s"), t["tok_s"])
        z_snap = z_speed - 0.5 * ln(m.get("ttft_ms"), t["ttft_ms"])
        sur = m.get("surprise")
        z_boke = (float(sur) - t["surprise"]) if isinstance(sur, (int, float)) else 0.0
        regen = m.get("regen")
        bump = g["regen_bump"] * max(0.0, float(regen) - t["regen"]) * 10 if isinstance(regen, (int, float)) else 0.0
        off = {
            "rate": g["rate"] * _shrink(z_speed, d["rate"]),
            "hz": g["hz"] * _shrink(z_snap, d["hz"]),
            "breath": g["breath"] * _shrink(z_boke, d["breath"]) + bump,
        }
        return {p: min(c[p] + dev[p], max(c[p] - dev[p], c[p] + off[p])) for p in self.KEYS3}

    def step(self, k: str, tgt: dict) -> dict:
        """前の値から max_step までしか動かさない。"""
        prev = self.cur.get(k) or self.center(k)
        ms = self.cfg["max_step"]
        out = {p: prev[p] + max(-ms[p], min(ms[p], tgt[p] - prev[p])) for p in self.KEYS3}
        self.cur[k] = out
        return out

    def start_round(self, k: str, m: dict) -> dict:
        """per_round: ラウンドの頭に1回。"""
        return self.step(k, self.target(k, m))

    def observe_line(self, k: str, m: dict) -> dict:
        """ema: 行ごとの指標を平滑化してから。"""
        n = max(1, int(self.cfg.get("ema_lines", 10)))
        alpha = 2.0 / (n + 1)
        e = self.ema.setdefault(k, {})
        for key in ("tok_s", "ttft_ms", "surprise", "regen"):
            v = m.get(key)
            if isinstance(v, (int, float)):
                e[key] = v if key not in e else e[key] + alpha * (v - e[key])
        return self.step(k, self.target(k, e))

    def fields(self, k: str) -> dict:
        v = self.cur.get(k)
        if not self.on or not v:
            return {}
        return {"voice_rate": round(v["rate"], 3), "voice_hz_scale": round(v["hz"], 3),
                "voice_breath_scale": round(v["breath"], 3)}


INKLING_TEMPERATURE = 0.65
INKLING_MAX_TOKENS = 64
INKLING_JA_MAX_TOKENS = 64
INKLING_JA_MAX_TOKENS_BEEP = 76


def _live_canvas_multimodal_content(work: Path, text: str, *, full_only=False) -> str | list[dict]:
    """<work>/browser_src/frame.bin（390x338 RGB24）を全体＋4分割（計5枚PNG）に整形し、
    OpenAI互換の multimodal content 配列を返す。読めなければ元の text をそのまま返す。"""
    import base64
    import struct
    import zlib
    p = Path(work) / "browser_src" / "frame.bin"
    try:
        raw = p.read_bytes()
        if len(raw) < 32:
            return text
        magic, _ver, gen, w, h, _ts = struct.unpack("<4sIQIIQ", raw[:32])
        fb = w * h * 3
        if magic != b"BSRC" or w < 4 or h < 4 or len(raw) < 32 + 2 * fb:
            return text
        rgb = raw[32 + fb : 32 + 2 * fb] if (gen % 2 == 1) else raw[32 : 32 + fb]

        def _crop(buf: bytes, width: int, x0: int, y0: int, cw: int, ch: int) -> bytes:
            stride = width * 3
            return b"".join(buf[(y0 + y) * stride + x0 * 3 : (y0 + y) * stride + (x0 + cw) * 3] for y in range(ch))

        def _png(buf: bytes, width: int, height: int) -> bytes:
            def _ck(tag: bytes, data: bytes) -> bytes:
                return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
            stride = width * 3
            rows = b"".join(b"\x00" + buf[y * stride : (y + 1) * stride] for y in range(height))
            return (
                b"\x89PNG\r\n\x1a\n"
                + _ck(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
                + _ck(b"IDAT", zlib.compress(rows, 1))
                + _ck(b"IEND", b"")
            )

        hw, hh = w // 2, h // 2
        views = (("FULL", _png(rgb, w, h)),) if full_only else (
            ("FULL", _png(rgb, w, h)),
            ("TOP-LEFT", _png(_crop(rgb, w, 0, 0, hw, hh), hw, hh)),
            ("TOP-RIGHT", _png(_crop(rgb, w, hw, 0, w - hw, hh), w - hw, hh)),
            ("BOTTOM-LEFT", _png(_crop(rgb, w, 0, hh, hw, h - hh), hw, h - hh)),
            ("BOTTOM-RIGHT", _png(_crop(rgb, w, hw, hh, w - hw, h - hh), w - hw, h - hh)),
        )
        content: list[dict] = []
        for label, png in views:
            content.append({"type": "text", "text": f"[LIVE CANVAS {label}]"})
            content.append({"type": "image_url", "image_url": {"url": "data:image/png;base64," + base64.b64encode(png).decode("ascii")}})
        content.append({"type": "text", "text": text})
        if full_only:
            return content
        iot.write_trace(
            work,
            actor="PC_VLM",
            actor_label="PC Vision 4B",
            state="WORKING",
            in_ja="中央画面5枚(全体+4分割) + Macの直前発言",
            in_en="5 PNGs (FULL+2x2) + Mac last line",
            out_ja="5分割画像を解析してボケ生成中...",
            out_en="Analyzing 5 canvas crops...",
            mark_vision=True,
        )
        return content
    except Exception:
        return text


class Brain:
    """llama.cpp の OpenAI 互換エンドポイント1台。ストリーミングで TTFT を測る。"""

    def __init__(self, key: str, url: str, model: str, label: str, timeout: float = 15.0,
                 cb_model: str = "", cb_spec: str = "", work: Path | None = None,
                 gen_temperature: float | None = None, gen_max_tokens: int | None = None):
        self.key, self.url, self.model, self.label, self.timeout = key, url.rstrip("/"), model, label, timeout
        # C.B.（クレジット）に出す表示用: 1行目＝モデル名(量子化込み)、2行目＝マシンの構成
        self.cb_model, self.cb_spec = cb_model, cb_spec
        self.work = Path(work) if work is not None else None
        self.gen_temperature = gen_temperature
        self.gen_max_tokens = gen_max_tokens
        self.logprobs_ok = True  # 断られたら以後は頼まない（意外さなしで続ける）
        # 自画像（T-38）は同じモデルで漫才と並んで描く。漫才の呼び出し中は gate が使用中になり、絵は即座に止まる
        self.gate = sp.BrainGate()
        self.last_en_beep = ""  # 直近の訳しが印した、ピー音に当たる英語（無ければ空）

    def is_quark(self) -> bool:
        return "quark" in f"{self.model} {self.cb_model}".lower()

    def is_vision_gemma(self) -> bool:
        lo = f"{self.model} {self.cb_model}".lower()
        return "gemma4-e4b" in lo or "gemma-4-e4b" in lo

    def is_inkling(self) -> bool:
        lo = f"{self.model} {self.cb_model}".lower()
        return "inkling" in lo or "quark" in lo

    def line_temperature(self, default_temp: float) -> float:
        if self.gen_temperature is not None:
            return self.gen_temperature
        return INKLING_TEMPERATURE if self.is_inkling() else default_temp

    def line_max_tokens(self, default_max_tokens: int) -> int:
        if self.gen_max_tokens is not None:
            return self.gen_max_tokens
        return min(default_max_tokens, INKLING_MAX_TOKENS) if self.is_inkling() else default_max_tokens

    def chat(self, system: str, user: str | list[dict], max_tokens: int = 80, temperature: float = 0.8,
             presence_penalty: float = 0.3, timeout: float | None = None,
             *, enable_thinking: bool = False, reasoning_effort: str | None = None,
             id_slot: int | None = None, ttft_timeout: float | None = None,
             grammar: str | None = None) -> dict:
        body: dict = {
            "model": self.model,
            "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
            "max_tokens": max_tokens,
            "temperature": temperature,
            "top_p": 0.8,
            "top_k": 20,
            "presence_penalty": presence_penalty,
            "stream": True,
            "stream_options": {"include_usage": True},
        }
        if grammar:
            body["grammar"] = grammar
        if enable_thinking:
            if self.is_quark():
                body["chat_template_kwargs"] = {"enable_thinking": True}
            else:
                eff = reasoning_effort if reasoning_effort in ("low", "high", "xhigh") else "low"
                body["chat_template_kwargs"] = {"enable_thinking": True, "reasoning_effort": eff}
        else:
            # 推論（考える）はオフ。Qwen 系テンプレの両方の書き方を渡す（知らないキーは無視される）。
            body["chat_template_kwargs"] = {"enable_thinking": False, "reasoning_effort": "off"}
            body["reasoning_format"] = "none"
        if id_slot is not None:
            body["id_slot"] = id_slot
        elif self.is_quark():
            body["id_slot"] = qc.FAST_SLOT
        if self.is_vision_gemma():
            body["cache_prompt"] = False
        if self.logprobs_ok:
            # 書いた各トークンの確率（意外さ＝ボケ度の材料）。OpenAI 形式と llama.cpp 形式の両方を頼む。
            body.update(logprobs=True, top_logprobs=1, n_probs=1)
        try:
            return self._chat(body, timeout=timeout, ttft_timeout=ttft_timeout)
        except LlmError as e:
            if self.logprobs_ok and getattr(e, "http_code", None) in (400, 422, 500):
                self.logprobs_ok = False
                for k in ("logprobs", "top_logprobs", "n_probs"):
                    body.pop(k, None)
                return self._chat(body, timeout=timeout, ttft_timeout=ttft_timeout)
            raise

    def _chat(self, body: dict, timeout: float | None = None, ttft_timeout: float | None = None) -> dict:
        to = self.timeout if timeout is None else timeout
        sock_to = min(to, ttft_timeout) if ttft_timeout is not None else to
        req = urllib.request.Request(
            self.url + "/chat/completions",
            data=json.dumps(body).encode(),
            headers={"Content-Type": "application/json"},
        )
        t0 = time.monotonic()
        t_first = None
        chunks = 0
        text = []
        thought = []
        usage_tokens = None
        timings = {}
        lps: list[float] = []
        try:
            with self.gate.manzai(), urllib.request.urlopen(req, timeout=sock_to) as r:
                for raw in r:
                    if t_first is None and ttft_timeout is not None and (time.monotonic() - t0) > ttft_timeout:
                        raise SlowTtftError(f"ttft>{ttft_timeout:.1f}s", wait_ms=int((time.monotonic() - t0) * 1000))
                    if time.monotonic() - t0 > to:
                        raise LlmError("timeout")
                    line = raw.decode("utf-8", "strict").strip()
                    if not line.startswith("data:"):
                        continue
                    data = line[5:].strip()
                    if data == "[DONE]":
                        break
                    try:
                        obj = json.loads(data)
                    except ValueError:
                        continue
                    # llama.cpp は最後のチャンクに timings（predicted_per_second など）を付ける
                    if isinstance(obj.get("timings"), dict):
                        timings = obj["timings"]
                    u = obj.get("usage") or {}
                    if u.get("completion_tokens"):
                        usage_tokens = int(u["completion_tokens"])
                    lps.extend(_logprobs_of(obj))
                    for ch in obj.get("choices") or []:
                        delta = ch.get("delta") or {}
                        r_piece = delta.get("reasoning_content") or ""
                        if r_piece:
                            if t_first is None:
                                t_first = time.monotonic()
                                if sock_to != to:
                                    try:
                                        r.fp.raw._sock.settimeout(to)
                                    except Exception:
                                        pass
                            chunks += 1
                            thought.append(r_piece)
                        piece = delta.get("content") or ""
                        if piece:
                            if t_first is None:
                                t_first = time.monotonic()
                                if sock_to != to:
                                    try:
                                        r.fp.raw._sock.settimeout(to)
                                    except Exception:
                                        pass
                            chunks += 1
                            text.append(piece)
        except urllib.error.HTTPError as e:
            err = LlmError(f"http {e.code}")
            err.http_code = e.code
            raise err from e
        except (urllib.error.URLError, OSError, ValueError) as e:
            if t_first is None and ttft_timeout is not None:
                reason = getattr(e, "reason", None)
                if isinstance(e, TimeoutError) or isinstance(reason, TimeoutError) or "timed out" in str(e).lower():
                    raise SlowTtftError(f"ttft>{ttft_timeout:.1f}s", wait_ms=int((time.monotonic() - t0) * 1000)) from e
            raise LlmError(str(e)) from e
        t_end = time.monotonic()
        toks = usage_tokens or chunks
        if toks > 0:
            mt.record_tokens(self.work, self.key, toks)
        if t_first is None or not text:
            raise LlmError("no content")
        if not guard.valid_unicode_text("".join(text)):
            raise LlmError("unicode_corruption")
        gen_after_first = t_end - t_first
        wall_tps = (toks - 1) / gen_after_first if toks > 1 and gen_after_first > 0.05 else None
        tps, src = tok_s_from(timings, wall_tps)
        out = {
            # Qwen4 は推論オフでも空の <think></think> を頭に付けてくる。M1 の数字チェックが「埋め忘れ」と見て落とすので、ここで剥がす
            "text": strip_think("".join(text)),
            "thought": "".join(thought),
            "ttft_ms": int((t_first - t0) * 1000),
            "gen_ms": int((t_end - t0) * 1000),
            "tokens": toks,
            "tok_s": tps,
            "tok_s_src": src,
            # 1行の平均の意外さ（−log p の平均、nats）。取れなければ None
            "surprise": round(-sum(lps) / len(lps), 3) if lps else None,
        }
        if timings.get("prompt_ms") is not None:
            out["prompt_ms"] = timings.get("prompt_ms")
        return out

    def probe(self) -> dict:
        """短い問いで TTFT / tok/s / 言い終わりまでを測る。"""
        try:
            if self.is_quark():
                sys_p = "You are a concise assistant."
                usr_p = "List the four seasons in English, separated by commas."
            else:
                sys_p = "あなたは簡潔に答えるアシスタント。"
                usr_p = "日本の四季を、春から順に一言ずつ、句点で区切って答えて。"
            r = self.chat(
                sys_p,
                usr_p,
                max_tokens=48, temperature=0.2, presence_penalty=0.0,
                timeout=min(self.timeout, 10.0),
            )
        except LlmError as e:
            return {"ok": False, "error": str(e)[:120], "at_ms": now_ms(), "machine": self.label}
        return {"ok": True, "ttft_ms": r["ttft_ms"], "gen_ms": r["gen_ms"],
                "tok_s": round(r["tok_s"], 1) if r["tok_s"] else None,
                "tokens": r["tokens"], "at_ms": now_ms(), "machine": self.label}


    def translate_ja(self, text: str, k: str, prev: str | None = None, beep: str | None = None,
                     timeout: float = 6.0, *, beat_hint: str = "") -> str:
        """英語の1行をこってこての関西弁1行にする（推論オフ・短い出力・ストリームなし）。
        使えない返事や通信の失敗は空文字（その行は流さない）。ピー音の語に当たる英語は last_en_beep に残す。"""
        self.last_en_beep = ""
        self.last_ja_error = ""
        user = (f"(Previous partner line, do not translate) {prev}\n" if prev else "") + f"Line to translate: {text}"
        slot_note = mslots.translator_note(text)
        if self.is_inkling():
            ja_toks = INKLING_JA_MAX_TOKENS_BEEP if beep else INKLING_JA_MAX_TOKENS
            to = max(timeout, 8.0) if timeout == 6.0 else timeout
        else:
            ja_toks = JA_MAX_TOKENS_BEEP if beep else JA_MAX_TOKENS
            to = timeout
        body = {
            "model": self.model,
            "messages": [
                {"role": "system", "content": ja_system_for(k, beep, beat_hint) + slot_note},
                {"role": "user", "content": user},
            ],
            "max_tokens": ja_toks,
            "temperature": 0.3,
            "top_p": 0.8,
            "top_k": 20,
            "stream": False,
            "chat_template_kwargs": {"enable_thinking": False, "reasoning_effort": "off"},
            "reasoning_format": "none",
        }
        req = urllib.request.Request(self.url + "/chat/completions", data=json.dumps(body).encode(),
                                     headers={"Content-Type": "application/json"})
        try:
            with self.gate.manzai(), urllib.request.urlopen(req, timeout=to) as r:
                obj = json.loads(r.read().decode("utf-8", "strict"))
            raw = obj["choices"][0]["message"]["content"] or ""
            if not isinstance(raw, str):
                return ""
            if not guard.valid_unicode_text(raw):
                self.last_ja_error = "unicode_corruption"
                return ""
            tr_toks = (obj.get("usage") or {}).get("completion_tokens") or (max(1, len(raw) // 2) if raw else 0)
            mt.record_tokens(self.work, self.key, tr_toks)
        except UnicodeDecodeError:
            self.last_ja_error = "invalid_utf8"
            return ""
        except (urllib.error.URLError, OSError, ValueError, KeyError, IndexError, TypeError):
            return ""
        ja, mapped = split_enword(strip_think(raw))
        if mm.mastery_on(self.work):
            ja = mm.trim_self_explanation(ja)
        ja = guard.clean_line(ja)
        if ja and beep:
            self.last_en_beep = resolve_en_beep(mapped, text)
        return ja


# ---------------------------------------------------------------------------- spool / ack

# A candidate only. Rust chooses the language from the actual costume, not the round number.
_FA_LETTERS = "ءآأؤإئابتثجچحخدذرزژسشصضطظعغفقکگلمنوهۀیپ"
_FA_ALPHABET = _FA_LETTERS + r"\u064b-\u0655\u0670\u200c ،؛؟.!?,:;…"
_FA_LINE = re.compile(rf"(?=.*[{_FA_LETTERS}])[{_FA_ALPHABET}]{{1,160}}")
# Give llama.cpp the same alphabet as the spool, before generating the first token.
_FA_GRAMMAR = f"root ::= [{_FA_LETTERS}] [{_FA_ALPHABET}]*"


def _persian_available(work: Path) -> bool:
    """Skip translation until both the sea set and the approved station entry exist."""
    if ((work / "fleet_decor.off").exists() or (work / "mc_popup.off").exists()
            or os.getenv("MC_POPUP", "").strip().lower() in ("0", "off", "false", "no")
            or not ((work / "fleet_decor.on").exists()
                    or os.getenv("FLEET_DECOR", "").strip().lower() in ("1", "on", "true", "yes"))):
        return False
    try:
        plane = work / "fleet_stage.rgb24"
        if not plane.is_file() or plane.stat().st_size != 1344 * 756 * 3:
            return False
        return (Path.home() / ".local/share/nukumi-genesis/persian/4ef06d9/SHA256SUMS").is_file()
    except OSError:
        return False


class Spool:
    def __init__(self, work: Path):
        self.work = work
        self.dir = work / "manzai_spool"
        self.ack_path = work / "manzai_ack.jsonl"
        self.dir.mkdir(parents=True, exist_ok=True)
        self._ack_pos = self.ack_path.stat().st_size if self.ack_path.exists() else 0
        self._last_seq = 0
        self.published = None
        self.acks: dict[int, dict] = {}

    def next_seq(self) -> int:
        s = max(now_ms() * 10, self._last_seq + 1)
        self._last_seq = s
        return s

    def write(self, rnd: int, speaker: str, text: str, kind: str, brain: str, topic: str,
              role: str = "", extra: dict | None = None) -> int | None:
        # Do not let an invalid subtitle enter the reading conversion or spool.
        if not guard.valid_unicode_text(text):
            return None
        seq = self.next_seq()
        # 英字（芸名の Qwen/PC など）や CFStringTokenizer が空読みを返す熟語（溶鉄 等）は「字幕｜読み」でかな読みを添える
        kana = guard.tts_reading(text, {mc.CHAR[k]: mc.KANA[k] for k in KEYS})
        if kind == "llm":
            kana = mm.pre_normalize_empty_latin_kanji(kana)
        if kana != text and "｜" not in text:
            text = f"{text}｜{kana}"
        obj = {"seq": seq, "round": rnd, "speaker": speaker, "text": text, "kind": kind,
               "brain": brain, "topic": topic, "role": role}
        for kk, v in (extra or {}).items():
            if kk in ("voice_rate", "voice_hz_scale", "voice_breath_scale", "tendon_rate", "tok_s", "ttft_ms") and isinstance(v, (int, float)) and not isinstance(v, bool):
                obj[kk] = v
            elif (kk == "wav" and speaker == "黒羊" and role == "guest" and isinstance(v, str)
                  and re.fullmatch(r"live_onair/sheep_gallery/gallery-[0-9]+-[0-9]+[.]wav", v)):
                obj["wav"] = v
            elif kk == "gap_ms" and isinstance(v, int) and not isinstance(v, bool):
                obj[kk] = max(-220, min(1200, int(v)))
            elif kk in ("zh_start", "zh_end") and isinstance(v, (int, float)) and not isinstance(v, bool):
                obj[kk] = round(min(1.0, max(0.0, float(v))), 4)
            elif kk == "leak_lang" and isinstance(v, str) and v in ("zh", "ko", "en", "ru"):
                obj[kk] = v
            elif kk == "aizuchi" and isinstance(v, str) and v in mm.SAFE_AIZUCHI_WHITELIST:
                obj[kk] = v
            elif kk == "facts" and isinstance(v, (list, tuple)):
                fv = [
                    round(float(x), 4)
                    for x in v
                    if isinstance(x, (int, float)) and not isinstance(x, bool) and math.isfinite(x)
                ]
                if fv:
                    obj["facts"] = fv[:64]
            elif kk == "facts_ts" and isinstance(v, int) and not isinstance(v, bool) and v > 0:
                obj["facts_ts"] = int(v)
            elif kk == "emotion" and isinstance(v, str):
                em = v.strip().lower()[:32]
                if em and re.fullmatch(r"[a-z_]+", em):
                    obj["emotion"] = em
            elif kk == "sfx_cue" and isinstance(v, str):
                sfx = v.strip().lower()
                if sfx in rd.VALID_SFX and sfx != "none":
                    obj["sfx_cue"] = sfx
            elif kk == "band_cue" and isinstance(v, str):
                bc = v.strip().lower()
                if bc in mm.VALID_BAND_CUES:
                    obj["band_cue"] = bc
            elif kk == "fa" and isinstance(v, str) and _FA_LINE.fullmatch(v) and (
                    (role == "mc" and speaker == MC_SPEAKER)
                    or (role in ("robo", "drawer") and speaker == SPEAKER["robo"])):
                obj["fa"] = v
            elif kk in ("model", "spec", "machine", "en", "en_beep") and isinstance(v, str) and v:
                obj[kk] = v  # en = 元の英語（fuse が見る）。en_beep = ピー音に当たる英単語（M1 が B+E…+P に替える）
        # Check the final fields too (including generated kana and optional English).
        if any(isinstance(v, str) and not guard.valid_unicode_text(v) for v in obj.values()):
            return None
        tmp = self.dir / f"{seq:016d}.tmp"
        tmp.write_text(json.dumps(obj, ensure_ascii=False), encoding="utf-8")
        os.replace(tmp, self.dir / f"{seq:016d}.json")
        self.published = (seq, now_ms())
        return seq

    def pending(self) -> int:
        return sum(1 for p in self.dir.glob("*.json"))

    def poll_acks(self) -> None:
        if not self.ack_path.exists():
            return
        size = self.ack_path.stat().st_size
        if size < self._ack_pos:  # Rust 側が末尾だけ残して詰めた
            self._ack_pos = 0
        if size == self._ack_pos:
            return
        with self.ack_path.open("rb") as f:
            f.seek(self._ack_pos)
            data = f.read()
        nl = data.rfind(b"\n")
        if nl < 0:
            return
        self._ack_pos += nl + 1
        for ln in data[: nl + 1].decode("utf-8", "replace").splitlines():
            try:
                a = json.loads(ln)
            except ValueError:
                continue
            seq = int(a.get("seq", 0))
            prev = self.acks.get(seq, {})
            # aired/dropped/skipped は queued より強い
            if prev.get("status") in ("aired", "dropped", "skipped") and a.get("status") == "queued":
                continue
            self.acks[seq] = a

    def status(self, seq: int) -> str | None:
        self.poll_acks()
        a = self.acks.get(seq)
        return a.get("status") if a else None

    def wait_done(self, seq: int, timeout: float, stop: "Stopper") -> str | None:
        """aired / dropped / skipped を待つ。タイムアウトなら None。"""
        end = time.monotonic() + timeout
        while time.monotonic() < end and not stop.stopped():
            st = self.status(seq)
            if st in ("aired", "dropped", "skipped"):
                return st
            time.sleep(0.2)
        return None


# 「いま漫才が回っている」の合図（--inject のとき、ループが回るたびに更新）。
# yt_now_bridge.py がこれの更新時刻を見て、新しいが 120 秒以内なら now.txt ではなくこちらへコメントを回す。
ALIVE_NAME = "manzai_inject_alive"
INJECT_STALE_SEC = 900  # これより古い差し込みファイルは拾わず捨てる（ライブのコメントなので鮮度が命）


class InjectQueue:
    """視聴者コメ拾い（第2段階）の差し込み口。既定はオフ（--inject / MANZAI_INJECT=1 で有効）。

    コメ拾い役（scripts/yt_now_bridge.py）が <work>/manzai_inject/<時刻>_<ハッシュ>.json に
    {"text": "コメント", "from": "視聴者さん", "to": "robo" | "maru3" | "both"}（PC/Mac でも可）を
    .tmp → rename で置く。同じプロセスなら put() でも入れられる。

    ラウンドの頭で最大2件（MAX_PER_ROUND）拾う。拾ったものは検問（manzai_comments.screen）を通し、
      ・「お題：〇〇」→ そのラウンドのお題（司会が「視聴者さんからのお題」と紹介）
      ・それ以外      → 司会が読み上げ、「視聴者コメント（引用）」ブロックとして二人のプロンプトに入る。
    検問に落ちたものは捨てる（読まない・待たない）。
    """

    MAX_PER_ROUND = 2

    def __init__(self, work: Path):
        self.dir = work / "manzai_inject"
        self._mem: list[dict] = []
        # コメントルーレット: 「ルーレット：〇〇」を注文として別に取っておく（accept_orders が True のときだけ。off なら普通のコメント）。
        self.accept_orders = False
        self.orders: list[str] = []
        # 無理な足し算: 「目標：〇〇」（二桁の数字だけ）。accept_targets が True のときだけ。off なら普通のコメント。
        self.accept_targets = False
        self.targets: list[int] = []

    def take_orders(self) -> list[str]:
        out, self.orders = self.orders, []
        return out

    def take_targets(self) -> list[int]:
        out, self.targets = self.targets, []
        return out

    def put(self, text: str, source: str = "", to: str | None = None) -> None:
        self._mem.append({"text": text, "from": source, "to": to})

    def _pop_one(self) -> dict | None:
        if self._mem:
            return self._mem.pop(0)
        try:
            files = sorted(self.dir.glob("*.json"))
        except OSError:
            return None
        for f in files:
            try:
                age = time.time() - f.stat().st_mtime
            except OSError:
                continue
            try:
                obj = json.loads(f.read_text(encoding="utf-8")) if age <= INJECT_STALE_SEC else None
            except (OSError, ValueError):
                obj = None
            try:
                f.unlink()
            except OSError:
                pass
            if isinstance(obj, dict) and str(obj.get("text") or "").strip():
                return {"text": str(obj["text"]), "from": str(obj.get("from") or ""), "to": obj.get("to")}
        return None

    @staticmethod
    def _to_of(item: dict, text: str) -> str:
        """宛先。指定が無ければコメント本文から推す（PC/ロボ/アンカ → robo、Mac/まっく/丸三つ/ぬくみ → maru3、他は both）。"""
        to = item.get("to")
        return parse_to(to) if to else cm.infer_to(text)

    @staticmethod
    def _from_label(v: str) -> str:
        """名前欄。ハッシュ化した ID のようなものや、検問に落ちる文字列は空（＝「視聴者さん」）にする。"""
        v = (v or "").strip()
        if re.fullmatch(r"[0-9A-Fa-f]{6,}", v) or re.fullmatch(r"[A-Za-z0-9_\-]{16,}", v):
            return ""
        ok, _ = cm.screen(v)
        return (ok or "")[:12]

    def pop_round(self, n: int = MAX_PER_ROUND) -> tuple[str | None, list[dict]]:
        """ラウンドの頭に呼ぶ。→ (視聴者のお題 または None, 読み上げるコメント)。合計で最大 n（≤2）件。
        お題は1ラウンドに1つだけ。2つ目以降のお題は次のラウンドまで取っておく。"""
        topic: str | None = None
        comments: list[dict] = []
        deferred: list[dict] = []
        taken = 0
        cap = min(n, self.MAX_PER_ROUND)
        scanned = 0
        while taken < cap and scanned < 32:  # 検問に落ちたものは件数に数えず、ただし無限には読まない
            item = self._pop_one()
            if item is None:
                break
            scanned += 1
            t = cm.extract_topic(item["text"])
            if t:
                if topic is None:
                    topic = t
                    taken += 1
                else:
                    deferred.append(item)
                continue
            if self.accept_orders:
                o = cm.extract_order(item["text"])
                if o:
                    self.orders = (self.orders + [o])[-6:]
                    taken += 1
                    continue
            if self.accept_targets:
                n = cm.extract_target(item["text"])
                if n is not None and sp.SUM_VIEWER_RANGE[0] <= n <= sp.SUM_VIEWER_RANGE[1]:
                    self.targets = (self.targets + [n])[-sp.SUM_VIEWER_MAX:]
                    taken += 1
                    continue
            ok, _why = cm.screen(item["text"])
            if not ok:
                continue
            comments.append({"text": ok, "from": self._from_label(item["from"]), "to": self._to_of(item, ok)})
            taken += 1
        self._mem[0:0] = deferred
        return topic, comments

    def pop_comments(self, n: int = MAX_PER_ROUND) -> list[dict]:
        """（互換）お題を区別せず、検問を通ったコメントだけ。"""
        out: list[dict] = []
        while len(out) < min(n, self.MAX_PER_ROUND):
            item = self._pop_one()
            if item is None:
                break
            ok, _why = cm.screen(item["text"])
            if ok:
                out.append({"text": ok, "from": self._from_label(item["from"]), "to": self._to_of(item, ok)})
        return out


def who_of(v) -> str | None:
    """芸名・略称・旧名・機械名から "robo" / "maru3"。どちらとも言えなければ None。"""
    v = str(v or "").strip()
    if v in KEYS:
        return v
    if not v:
        return None
    up = v.upper()
    # まず芸名そのもの（両方 Qwen/くえん を含むので、フルネーム一致を最優先）
    for k in KEYS:
        if v == mc.CHAR[k] or v == mc.TAG[k]:
            return k
    for k in KEYS:
        if mc.CHAR[k] in v:
            return k
    if "まっく" in v or "マック" in v or "MAC" in up or "关亡婆" in v or "M6" in up or "丸" in v or "ぬくみ" in v:
        return "maru3"
    if "PC" in up or "ロボ" in v or "アンカ" in v:
        return "robo"
    return None


def parse_to(v) -> str:
    """宛先 → "robo" | "maru3" | "both"（分からなければ both）。"""
    return who_of(v) or "both"


def clean_comment(t: str) -> str | None:
    """検問（manzai_comments.screen）を通ったコメントだけ返す。落ちたら None。"""
    return cm.screen(t)[0]


class Stopper:
    def __init__(self, work: Path):
        self.off = work / "manzai.off"
        self.flag = False

    def stopped(self) -> bool:
        return self.flag

    def paused(self) -> bool:
        return self.off.exists() or os.environ.get("MANZAI", "1") in ("0", "off", "false")


# ---------------------------------------------------------------------------- combo


def combo_path(work: Path) -> Path:
    return work / "manzai_combo.json"


def load_combo(work: Path) -> dict | None:
    try:
        c = json.loads(combo_path(work).read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    if c.get("boke") in KEYS and c.get("tsukkomi") == OTHER[c["boke"]] and c.get("combo_name"):
        return c
    return None


def save_combo(work: Path, combo: dict) -> None:
    p = combo_path(work)
    tmp = p.with_suffix(".tmp")
    tmp.write_text(json.dumps(combo, ensure_ascii=False, indent=2), encoding="utf-8")
    os.replace(tmp, p)


def fastest_ttft_tsukkomi(meas: dict) -> tuple[str, str]:
    """(boke, tsukkomi)。測れなかった台は遅い扱い。同点はロボがツッコミ。"""
    def t(k):
        m = meas.get(k) or {}
        return m.get("ttft_ms") if m.get("ok") and m.get("ttft_ms") is not None else 10**9
    tsk = "robo" if t("robo") <= t("maru3") else "maru3"
    return OTHER[tsk], tsk


def _name_ok(name: str) -> bool:
    n = guard.norm(name)
    return 2 <= len(n) <= 12 and not guard.has_leak(n) and not guard.latin_words(n) and "\n" not in name


_THINK_TAG = re.compile(r"</?think>", re.I)
# Qwen4 が付けがちな HTML 風のタグ（<br> <b> </s> <|im_end|> など）。M1 は短い <..> を「埋め忘れ」で落とす
_ANGLE_TAG = re.compile(r"</?[A-Za-z|][^<>\n]{0,20}>")


def strip_think(raw: str) -> str:
    """<think>…</think> の塊と、閉じ忘れ・はぐれの think タグ、短い HTML 風タグを消す。

    Qwen4(llama.cpp) は推論オフでも毎回 `<think></think>` を頭に付ける。M1 の factcheck は
    `<think>` のような短い `<..>` を未記入の穴あき（unfilled_placeholder）とみて行ごと落とす。
    """
    s = guard._THINK.sub("", raw or "")
    s = _THINK_TAG.sub("", s)
    s = _ANGLE_TAG.sub("", s)
    return s.strip()


_QUANT = re.compile(r"(?:UD-)?I?Q[1-8](?:_[A-Z0-9]+)+", re.I)


def cb_label_from_model_id(model_id: str) -> str | None:
    """llama.cpp の /v1/models の id（ファイル名）に量子化名があれば C.B. 用の表示名にする。

    例: `/models/Qwen4-35B-A3B-UD-Q4_K_XL.gguf` → `Qwen4-35B-A3B UD-Q4_K_XL`。量子化名が無ければ None。
    """
    base = (model_id or "").replace("\\", "/").rsplit("/", 1)[-1]
    base = re.sub(r"\.gguf$", "", base, flags=re.I)
    base = re.sub(r"-GGUF$", "", base, flags=re.I)
    m = _QUANT.search(base)
    if not m or not (3 <= len(base) <= 40):
        return None
    head = base[: m.start()].rstrip("-_ ")
    return f"{head} {m.group(0)}".strip() if head else m.group(0)


def detect_live_model_id(url: str, timeout: float = 3.0) -> tuple[str | None, str | None]:
    """GET <url>/models から (生モデルID, C.B.表示名) を返す。取れないときは (None, None)。"""
    try:
        with urllib.request.urlopen(url.rstrip("/") + "/models", timeout=timeout) as r:
            obj = json.loads(r.read().decode("utf-8", "replace"))
    except (urllib.error.URLError, OSError, ValueError):
        return None, None
    items = (obj.get("data") or obj.get("models") or []) if isinstance(obj, dict) else []
    for item in items:
        if isinstance(item, dict):
            raw_id = str(item.get("id") or item.get("model") or item.get("name") or "").strip()
            if not raw_id:
                continue
            lab = cb_label_from_model_id(raw_id)
            if not lab:
                # 量子化名がない oMLX 等の短いIDはそのまま表示名候補にする（例: Qwen4-35B-A3B）
                base = raw_id.replace("\\", "/").rsplit("/", 1)[-1]
                base = re.sub(r"\.gguf$", "", base, flags=re.I)
                if 2 <= len(base) <= 36:
                    lab = base
            return raw_id, lab
    return None, None


def detect_cb_model(url: str, timeout: float = 3.0) -> str | None:
    """GET <url>/models（読むだけ）。取れない・量子化名が無いときは None。"""
    try:
        with urllib.request.urlopen(url.rstrip("/") + "/models", timeout=timeout) as r:
            obj = json.loads(r.read().decode("utf-8", "replace"))
    except (urllib.error.URLError, OSError, ValueError):
        return None
    for item in (obj.get("data") or obj.get("models") or []) if isinstance(obj, dict) else []:
        if isinstance(item, dict):
            for key in ("id", "model", "name"):
                lab = cb_label_from_model_id(str(item.get(key) or ""))
                if lab:
                    return lab
    return None


def parse_decision(raw: str) -> dict | None:
    """{"combo_name":..., "boke":..., "tsukkomi":...} を取り出して key に直す。"""
    s = guard._THINK.sub("", raw or "")
    a, b = s.find("{"), s.rfind("}")
    if a < 0 or b <= a:
        return None
    try:
        obj = json.loads(s[a : b + 1])
    except ValueError:
        return None

    who = who_of

    name = str(obj.get("combo_name") or obj.get("コンビ名") or "").strip().strip("「」『』\"' ")
    boke, tsk = who(obj.get("boke") or obj.get("ボケ")), who(obj.get("tsukkomi") or obj.get("ツッコミ"))
    if boke and not tsk:
        tsk = OTHER[boke]
    if tsk and not boke:
        boke = OTHER[tsk]
    if not boke or boke == tsk or not _name_ok(name):
        return None
    return {"combo_name": name, "boke": boke, "tsukkomi": tsk}


def resolve_decision(d_robo: dict | None, d_maru3: dict | None, meas: dict) -> dict:
    """二人の答えから決定を作る。分担が一致すれば self_decide、だめなら最初の一言が速いほうがツッコミ。"""
    if d_robo and d_maru3 and (d_robo["boke"], d_robo["tsukkomi"]) == (d_maru3["boke"], d_maru3["tsukkomi"]):
        boke, tsk = d_robo["boke"], d_robo["tsukkomi"]
        same_name = guard.norm(d_robo["combo_name"]) == guard.norm(d_maru3["combo_name"])
        # 名前が割れたらツッコミ側の案（ボケが名付けるとボケる）
        name = d_robo["combo_name"] if same_name else (d_robo if tsk == "robo" else d_maru3)["combo_name"]
        return {"combo_name": name, "boke": boke, "tsukkomi": tsk, "decided_by": "self_decide",
                "name_agreed": same_name}
    boke, tsk = fastest_ttft_tsukkomi(meas)
    names = [d["combo_name"] for d in ((d_robo if tsk == "robo" else d_maru3), d_robo, d_maru3) if d]
    return {"combo_name": names[0] if names else "ふたりくえん", "boke": boke, "tsukkomi": tsk,
            "decided_by": "fallback_fastest_ttft", "name_agreed": False}


# ---------------------------------------------------------------------------- orchestrator


_MAIN_SHOW_CHAOS_HINTS = (
    "Studio Chaos Cue (optional quick aside): Behind your glass wall, the main broadcast has already moved on to a breaking NEWS show (red ticker scrolling!) while you two refuse to leave your 'ZENZA / OPEN' opening-act spot — toss in a sharp aside like '後ろもうニュース始まっとるがな!' if it fits naturally.",
    "Studio Chaos Cue (optional quick aside): Behind your glass wall, Studio B is literally airing a live COOKING show with a steaming pot and chef hat while you two are still doing your opening act — casually roast it like '後ろのスタジオもう料理番組になっとるがな!' if it fits naturally.",
    "Studio Chaos Cue (optional quick aside): Behind your glass wall, a flashy QUIZ show is buzzing away while you two haven't wrapped up your 'ZENZA' warm-up — riff off it like '後ろで早押しクイズしとるのに、俺らまだ前座ぞ!' if it fits naturally.",
    "Studio Chaos Cue (optional quick aside): Behind your glass wall, a live SUMO match is underway in the dohyo while you two refuse to step off stage — drop a quick callout like '後ろで相撲やっとるやん! こっちまだ前座やぞ!' if it fits naturally.",
    "Studio Chaos Cue (optional quick aside): Behind your glass wall, the WEATHER forecast is already rolling and an impatient stagehand is waving a 'MAKI!' / 'WRAP!' cue card from the wing — play off it like 'まだ前座ぞ、巻きカンペ出とるで!' if it fits naturally.",
    "Studio Chaos Cue (optional quick aside): Behind your glass wall, a classy late-night TALK show has already seated its celebrity guest on the velvet sofa while you two refuse to wrap up your 'ZENZA' opening act — toss in a quick line like '後ろもう深夜トーク番組のゲスト座っとるがな!' if it fits naturally.",
    "Studio Chaos Cue (optional quick aside): Behind your glass wall, a 2-hour cliffside suspense DRAMA is literally filming its lighthouse confession scene while you two are still babbling out front — drop a quick aside like '後ろで火サスみたいな崖ドラマ始まっとるで!' if it fits naturally.",
)


def _background_chaos_hint(round_num: int, turn_idx: int) -> str:
    """Return an occasional Studio B chaos callout cue for the endless ZENZA opening act."""
    if turn_idx < 1 or ((turn_idx + max(1, round_num)) % 4) != 2:
        return ""
    idx = (max(1, round_num) * 2 + turn_idx) % len(_MAIN_SHOW_CHAOS_HINTS)
    return _MAIN_SHOW_CHAOS_HINTS[idx]


class Show:
    def __init__(self, args, brains: dict[str, Brain] | None = None, spool: Spool | None = None):
        self.a = args
        self.work = Path(args.work)
        gallery.restore(self.work)
        self.drama = drama.Lab(self.work)
        self.brains = brains or {
            "robo": Brain("robo", args.robo_url, args.robo_model, "PC", args.timeout,
                          args.robo_cb_model, args.robo_spec, work=self.work,
                          gen_temperature=getattr(args, "robo_temperature", None),
                          gen_max_tokens=getattr(args, "robo_max_tokens", None)),
            "maru3": Brain("maru3", args.maru3_url, args.maru3_model, "Mac", args.timeout,
                           args.maru3_cb_model, args.maru3_spec, work=self.work),
        }
        self.spool = spool or Spool(self.work)
        self._fa_cache: dict[tuple[str, str], str] = {}
        self.stop = Stopper(self.work)
        self.lines: list[tuple[str, str]] = []  # (key, 日本語) 流した漫才の行（声・本体字幕）
        self.en_lines: list[tuple[str, str]] = []  # (key, English) 同じ順の英語（次の生成の履歴・フラッシュ字幕）
        self.down: set[str] = set()
        self.down_reason: dict[str, str] = {}
        self._wait_since: dict[str, float] = {}
        self._last_timeout_mc: float = 0.0
        self._trivia_idx: int = 0
        self._last_showcase_sig: str = ""
        self.chronicle = qc.get_chronicle(self.work)
        self.simmer = sg.SimmerGovernor(self.work)
        self.round = 0
        # 自画像ライブコーディング（T-38）: 最初は起動から selfportrait_first 秒後、以後 selfportrait_every 秒ごと
        self._sp_next = time.monotonic() + float(getattr(args, "selfportrait_first", 120.0) or 0.0)
        self._sp_thread: threading.Thread | None = None
        # ライブコーディング実況（T-39）: 描き続けるスレッドと、いまの絵の様子
        self.board = sp.LiveBoard()
        self.rotation = sp.Rotation()
        self._lc_thread: threading.Thread | None = None
        self._viewer_subjects: collections.deque = collections.deque(maxlen=3)  # ヒューズを通った視聴者のお題
        self._viewer_pending: list[tuple[int, str, float]] = []                  # (司会の行の seq, お題, 書いた時刻)
        self._order_pending: list[tuple[int, str, float]] = []                   # (司会の行の seq, ルーレットの注文, 書いた時刻)
        self._roulette_pool: collections.deque = collections.deque(maxlen=6)     # ヒューズを通った視聴者の注文
        self._sum_pool: collections.deque = collections.deque(maxlen=sp.SUM_VIEWER_MAX)  # 視聴者の「目標：〇〇」（数字だけ）
        self.meas: dict = {}
        self.topics_used: list[str] = []
        self.topic_src = "fixed"
        self._topic_gen_thread: threading.Thread | None = None
        self._topic_gen_next_ms = 0
        self.last_seq: list[int] = []
        self.round_stats: dict = {}
        self.beep_last: str | None = None
        self.repo_dig = rd.RepoExcavator(self.work)
        self._active_beat: mm.BeatPlan | None = None
        self._active_dig: rd.TurnDigPlan | None = None
        self._active_pulse_sync: mm.VisualPulseSync | None = None
        self._active_role: str | None = None
        self._round_viewer_comments: list[dict] = []
        self._round_viewer_topic: str = ""
        self._round_turn_idx: int = 0
        self._round_total_turns: int = 8
        self._round_nori_used: bool = False
        self._round_start_lines: int = 0  # 直近に狙わせたピー音の言葉（連続で同じ言葉にしない）
        self.inflight: dict[int, tuple[str, str | None, str]] = {}
        # seq -> (書いた時刻 monotonic, 書いたラウンド)。迷子の待ち時間を切る用。
        self.seq_meta: dict[int, tuple[float, int]] = {}
        # 第2段階の差し込み口（既定オフ）
        self.inject: InjectQueue | None = InjectQueue(self.work) if args.inject else None
        self._beat_t = 0.0
        self._beat_quit = threading.Event()
        self.log_path = self.work / "manzai_loop.log.jsonl"
        self.lang_stats_path = self.work / LANG_STATS_NAME
        self.lang_stats = load_lang_stats(self.lang_stats_path)
        vcfg = {}
        if args.voice_config:
            try:
                vcfg = json.loads(Path(args.voice_config).read_text(encoding="utf-8"))
            except (OSError, ValueError) as e:
                print(f"voice config ignored: {e}", file=sys.stderr)
        self.voice = VoiceMap(vcfg, args.voice_mode, on=not args.no_voice_map)
        self.recent: dict[str, list[dict]] = {k: [] for k in KEYS}  # 直近の行の指標（意外さ・作り直し）
        self.topic_pool = tp.TopicPool(self.work, TOPICS, cap=args.topic_stock_cap, window=args.topic_window,
                                       window_hours=args.topic_window_hours)
        mc_url = "" if getattr(args, "no_mc_llm", False) else (getattr(args, "mc_url", "") or "")
        mc_model = getattr(args, "mc_model", "") or "qwen4-35b-a3b-gsq-rco-iq3_s"
        robo_url_s = getattr(self.brains.get("robo"), "url", "") or ""
        mc_netloc = (urlparse(mc_url).netloc or "").lower()
        robo_netloc = (urlparse(robo_url_s).netloc or "").lower()
        robo_host = (urlparse(robo_url_s).hostname or "").lower()
        mc_pc_gate = self.brains["robo"].gate if (mc_netloc and mc_netloc == robo_netloc) else None
        self.mc_brain = mcb.McBrain(
            mc_url,
            mc_model,
            pc_gate=mc_pc_gate,
            timeout=25.0,
            min_gap_s=28.0,
            translator=lambda en: self.ja_for(en, "mc", None, None),
        )
        ja_url = (getattr(args, "ja_url", "") or "").strip()
        ja_model = (getattr(args, "ja_model", "") or "").strip() or mc_model
        self.ja_brain: Brain | None = (
            Brain("ja", ja_url, ja_model, "M1", args.timeout, work=self.work) if ja_url else None
        )
        if self.ja_brain is not None and (urlparse(ja_url).hostname or "").lower() == robo_host and robo_host:
            self.ja_brain.gate = self.brains["robo"].gate
        self._mac_spoke_count = 0
        self._pending_mc_action: tuple[str, str] | None = None
        self._pending_mc_code: dict | None = None
        self._pending_mc_idea: dict | None = None
        self.autonomy = ac.AutonomyClient(
            getattr(args, "autonomy_url", "") or "",
            reflect_every=int(getattr(args, "autonomy_reflect_every", 5) or 0),
        )
        if self.autonomy.enabled():
            ares = self.autonomy.configure_reflect()
            self.log(
                "autonomy_init",
                url=self.autonomy.base_url,
                reflect_every=self.autonomy.reflect_every,
                ok=bool(ares and ares.get("ok")),
                gen=(ares or {}).get("generation"),
                err=self.autonomy.last_error,
            )
        self.log("topic_state", path=str(self.topic_pool.path), loaded=self.topic_pool.loaded,
                 error=self.topic_pool.load_error, gen=bool(args.topic_gen))

    def beat(self, force: bool = False) -> None:
        """--inject のとき、「いま漫才が回っている」の合図ファイルを更新する（5秒に1回まで）。
        yt_now_bridge.py が見て、新しければコメントを now.txt ではなく manzai_inject/ に回す。
        止まっている間（manzai.off）や全台ダウン中は更新しない＝コメントは従来の返事に戻る。"""
        if self.inject is None:
            return
        now = time.monotonic()
        if not force and now - self._beat_t < 5.0:
            return
        self._beat_t = now
        p = self.work / ALIVE_NAME
        try:
            tmp = p.with_name("." + ALIVE_NAME + ".tmp")
            tmp.write_text(json.dumps({"pid": os.getpid(), "ts_ms": now_ms(), "round": self.round}), encoding="utf-8")
            os.replace(tmp, p)
        except OSError:
            pass

    def publish_tmp_heartbeat(self) -> None:
        """サンドボックス越しでも本番稼働・漫才コーディング進行が即座に見えるよう /tmp に秘密ゼロの軽量状態をミラーする。"""
        out_p = Path(os.environ.get("NICE_BOAT_TMP_HEARTBEAT", "/tmp/nice_boat_manzai_heartbeat.json"))
        try:
            dep_p = Path(__file__).resolve().parent.parent / "target" / "release" / ".deployed_sha"
            sha = dep_p.read_text(encoding="utf-8", errors="replace").strip()[:12] if dep_p.is_file() else ""
            c_on = cp.coop_on(self.work)
            snap = (cp.snapshot(self.work) or {}) if c_on else {}
            payload = {
                "ts_ms": now_ms(),
                "pid": os.getpid(),
                "deployed_sha": sha,
                "talk_mode": getattr(self.a, "talk_mode", "livecoding"),
                "livecoding_on": self.livecoding_on(),
                "paused": self.stop.paused(),
                "round": self.round,
                "brains_down": sorted(self.down),
                "coop": {
                    "coop_on": c_on,
                    "coop_only": cp.coop_only(self.work),
                    "piece_n": int(snap.get("n") or 0) + 1 if snap else 0,
                    "phase": str(snap.get("phase") or ""),
                    "coder": "PC" if snap.get("coder") == "robo" else ("Mac" if snap.get("coder") else ""),
                    "turn": snap.get("turn"),
                    "cap": snap.get("cap"),
                    "code_lines": snap.get("code_lines"),
                    "line_target": snap.get("lines"),
                    "title_ja": str(snap.get("title_ja") or snap.get("theme") or "")[:80],
                    "recent_60m": snap.get("recent_60m"),
                    "last_coop_result": str(snap.get("last_coop_result") or "")[:80],
                },
            }
            tmp_p = out_p.with_name(f".{out_p.name}.{os.getpid()}.tmp")
            tmp_p.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
            os.chmod(tmp_p, 0o644)
            os.replace(tmp_p, out_p)
        except Exception:
            pass

    def _beater(self) -> None:
        """生成や放送待ちで長くかかっても合図が切れないよう、10秒ごとに更新する（止まり中・全台ダウン中は更新しない）。"""
        while not self.stop.stopped() and not self._beat_quit.is_set():
            if self.stop.paused() or self.down >= set(KEYS):
                self.beat_off()
            else:
                self.beat(force=True)
            self.publish_tmp_heartbeat()
            self._beat_quit.wait(10.0)

    def beat_off(self) -> None:
        try:
            (self.work / ALIVE_NAME).unlink()
        except OSError:
            pass

    def voice_map_on(self) -> bool:
        """MANZAI_VOICE_MAP=0 か <work>/manzai_voice_map.off で止まる（M1 側も同じスイッチを見る）。"""
        if not self.voice.on:
            return False
        if os.environ.get("MANZAI_VOICE_MAP", "1").strip().lower() in ("0", "off", "false", "no"):
            return False
        return not (self.work / "manzai_voice_map.off").exists()

    # -- logging
    def log(self, ev: str, **kw) -> None:
        if ev in ("line", "mc", "house_band"):
            pub = getattr(self.spool, "published", None)
            if isinstance(pub, tuple) and pub[0] == kw.get("seq"):
                kw["published_ms"] = pub[1]
        kw.update(ev=ev, ts_ms=now_ms(), round=self.round)
        # Keep diagnostics writable even for a rejected lone surrogate.
        line = json.dumps(kw, ensure_ascii=False).encode("utf-8", "backslashreplace").decode("utf-8")
        print(line, flush=True)
        try:
            if self.log_path.exists() and self.log_path.stat().st_size > 2_000_000:
                self.log_path.replace(self.log_path.with_suffix(".old.jsonl"))
            with self.log_path.open("a", encoding="utf-8") as f:
                f.write(line + "\n")
        except OSError:
            pass

    def _seq_age(self, seq: int) -> float:
        meta = self.seq_meta.get(seq)
        if not meta:
            return self.a.air_timeout
        return time.monotonic() - meta[0]

    def _drop_from_last(self, seq: int) -> None:
        if seq in self.last_seq:
            self.last_seq = [s for s in self.last_seq if s != seq]

    def _forget_lost(self, seq: int) -> None:
        """放送の返事が来なかった行を、二度と待たないように外す。"""
        info = self.inflight.pop(seq, None)
        self.seq_meta.pop(seq, None)
        self._drop_from_last(seq)
        self._last_air_lost_mono = time.monotonic()
        self.log("air_lost", seq=seq, who=info[0] if info else None)

    def _terminal(self, seq: int) -> str | None:
        self.spool.poll_acks()
        st = (self.spool.acks.get(seq) or {}).get("status")
        return st if st in ("aired", "dropped", "skipped") else None

    def expire_stale_seqs(self, max_age: float | None = None) -> None:
        """air_timeout より前に書いたseqは待たずに捨てる（本体再起動で消えた行など）。
        すでに返事の来た行は迷子ではない。inflight は reap_drops に残す。"""
        limit = self.a.air_timeout if max_age is None else max_age
        seen = list(dict.fromkeys(list(self.inflight) + list(self.last_seq)))
        for seq in seen:
            if self._terminal(seq):
                self._drop_from_last(seq)
            elif self._seq_age(seq) >= limit:
                self._forget_lost(seq)

    def _wait_one(self, seq: int) -> str | None:
        """aired/dropped/skipped を、残りの待ち時間だけ待つ。タイムアウトなら inflight から外す。
        返事が来た行の inflight は reap_drops（落とした行の作り直し）に残す。"""
        st = self._terminal(seq)
        if st:
            self._drop_from_last(seq)
            return st
        remaining = self.a.air_timeout - self._seq_age(seq)
        if remaining <= 0:
            self._forget_lost(seq)
            return None
        st = self.spool.wait_done(seq, remaining, self.stop)
        if st is None:
            if self.stop.stopped():
                return None
            st = self._terminal(seq)
            if st:
                self._drop_from_last(seq)
                return st
            self._forget_lost(seq)
            return None
        self._drop_from_last(seq)
        return st

    # -- lag fix (2026-12-17): 放送側が詰まって行列が滞留しているかを見る。止め方: <work>/manzai_lag_fix.off
    LAG_FIX_OFF = "manzai_lag_fix.off"
    BACKLOG_AGE_S = 20.0      # 未放送の最古の行がこれより古ければ滞留（平常の 書き出し→放送 は 8〜13 秒）
    BACKLOG_IDLE_MS = 10000  # 行列が満ちたまま 10 秒以上待った
    BACKLOG_LOST_S = 90.0    # 直近 90 秒に air_lost
    STALE_SPOOL_S = 40.0     # スプールに 40 秒以上残った行は捨てる（1分遅れのセリフを流さない）

    def lag_fix_on(self) -> bool:
        return not (self.work / self.LAG_FIX_OFF).exists()

    def _oldest_unaired_age_s(self) -> float:
        now = time.monotonic()
        ages = [now - self.seq_meta[s][0] for s in self.last_seq if s in self.seq_meta and not self._terminal(s)]
        return max(ages) if ages else 0.0

    def _air_backlog(self, idle_wait_ms: int = 0) -> bool:
        if not self.lag_fix_on():
            return False
        if idle_wait_ms >= self.BACKLOG_IDLE_MS:
            return True
        if self._oldest_unaired_age_s() >= self.BACKLOG_AGE_S:
            return True
        lost = getattr(self, "_last_air_lost_mono", None)
        return lost is not None and time.monotonic() - lost <= self.BACKLOG_LOST_S

    def drop_stale_spool(self) -> None:
        """まだ送り出しに拾われていない古いスプール行を消す（拾われた行はファイルが無いので触らない）。"""
        if not self.lag_fix_on():
            return
        try:
            files = list(self.spool.dir.glob("*.json"))
        except OSError:
            return
        noww = now_ms()
        for pth in files:
            try:
                seq = int(pth.stem)
                age = noww / 1000 - pth.stat().st_mtime
            except (OSError, ValueError):
                continue
            if age < self.STALE_SPOOL_S:
                continue
            try:
                pth.unlink()
            except OSError:
                continue  # 送り出しが先に拾った
            self.inflight.pop(seq, None)
            self.seq_meta.pop(seq, None)
            self._drop_from_last(seq)
            self.log("stale_drop", seq=seq, age_s=round(age, 1))

    # -- pacing: keep at most `ahead` lines un-aired in front of the air loop
    def _pace(self, *, supply=False) -> bool:
        self.beat()
        self.expire_stale_seqs()
        self.drop_stale_spool()
        # One extra scripted line only during measured supply starvation. No
        # crossing rounds, host/band cues, visual sync or an existing backlog.
        if (supply and self.a.ahead == 2 and len(self.last_seq) == self.a.ahead + 1
                and not (self._active_pulse_sync and self._active_pulse_sync.active) and not self._air_backlog()
                and self.spool.status(self.last_seq[0]) == "queued"
                and all(q in self.inflight and self.seq_meta.get(q, (0, None))[1] == self.round
                        for q in self.last_seq)):
            secs = sum(mm.estimate_utterance_air_ms(self.inflight[q][2]) for q in self.last_seq) / 1000
            if self._oldest_unaired_age_s() + secs < self.BACKLOG_AGE_S:
                return True
        while len(self.last_seq) > self.a.ahead and not self.stop.stopped():
            self._wait_one(self.last_seq[0])
        return False

    def _translate_mc_en(self, text: str) -> str:
        """司会の日本語セリフを短い ASCII 英語1行へ訳す（キャッシュ・相方フォールバック・失敗ログ付き）。"""
        cache = getattr(self, "_mc_en_cache", None)
        if cache is None:
            cache = {}
            self._mc_en_cache = cache
        key = text.strip()
        if not key:
            return ""
        if key in cache:
            return cache[key]
        candidates = [k for k in ("maru3", "robo") if k not in self.down and k in self.brains]
        if not candidates:
            return ""
        sys_p = (
            "Translate the Japanese show-host announcement into ONE concise, natural ASCII English sentence "
            "(max 16 words, max 110 chars) for a live-stream subtitle. "
            "Translate or romanize ALL Japanese titles and names so ZERO Japanese characters remain. "
            "Keep PC and Mac as-is. Output ONLY the plain ASCII English sentence, no quotes or notes."
        )
        to = max(6.0, float(getattr(self.a, "en_timeout", 6.0)))
        last_err = ""
        for k in candidates:
            brain = self.brains[k]
            try:
                res = brain.chat(
                    sys_p,
                    key,
                    max_tokens=64,
                    temperature=0.2,
                    timeout=to,
                )
                raw = " ".join(strip_think(res.get("text") or "").strip().strip('"').strip("'").splitlines()).strip()
                # Strip any stray CJK / fullwidth chars that would cause Rust flash::english_line() to drop the whole line
                en = re.sub(r"[^\x20-\x7e]+", " ", raw)
                en = " ".join(en.split()).strip(" -:")
                if len(en) > 140:
                    en = en[:137].rsplit(" ", 1)[0].rstrip(" ,;:") + "..."
                if en and any(c.isalpha() for c in en):
                    if len(cache) >= 200:
                        cache.clear()
                    cache[key] = en
                    return en
                last_err = f"empty_after_clean:{raw[:40]}"
            except Exception as e:
                last_err = f"{k}:{type(e).__name__}:{str(e)[:40]}"
        self.log("mc_en_fail", text=key[:60], err=last_err[:80])
        return ""

    def _add_persian(self, role: str, text: str, extra: dict) -> None:
        """One bounded attempt from the final Japanese line. Never alter captions or conversation."""
        if role not in ("mc", "robo") or not _persian_available(self.work):
            return
        source = text.partition("｜")[0].strip()
        if (not source or not guard.valid_unicode_text(source) or guard.beep_count(text)
                or extra.get("en_beep") or re.search(r"[{}｛｝]", source)):
            return
        key = (role, source)
        if key not in self._fa_cache:
            # As for _ja_pack, prefer the station translator. Never wake the PC while it draws.
            brain = self.ja_brain or (self.brains.get("maru3") if "maru3" not in self.down else None)
            if not brain or brain.is_quark():
                return
            # Some chat templates ignore the grammar and continue the Japanese skit.
            # Keep both the instruction and the completion cue in the target language.
            style = ("لحن گزارشگر بی‌طرف و آرام باشد." if role == "mc"
                     else "لحن شوخ و محاوره‌ای باشد.")
            prompt = (
                "شما مترجم ژاپنی به فارسی هستید. دیالوگ ژاپنی کاربر را به فارسی روان ایرانی برگردانید. "
                "به سؤال پاسخ ندهید و چیزی اضافه نکنید. فقط یک جمله کوتاه فارسی با حداکثر شانزده واژه بنویسید. "
                "نام‌ها، اعداد و حروف اختصاری را هم به خط فارسی بنویسید. "
                "از خط ژاپنی یا لاتین و علامت نقل‌قول استفاده نکنید. " + style
            )
            dialogue = f"متن ژاپنی برای ترجمه به فارسی: {source}\nترجمهٔ فارسی:"
            try:
                url = urlparse(brain.url)
                addr = ipaddress.ip_address("127.0.0.1" if url.hostname == "localhost" else url.hostname)
                if url.scheme != "http" or not addr.is_private or addr.is_unspecified or addr.is_link_local:
                    return
                reply = brain.chat(prompt, dialogue, max_tokens=96, temperature=0.2,
                                   timeout=min(self.a.en_timeout, 4.0), grammar=_FA_GRAMMAR)
                fa = reply["text"].strip().translate(str.maketrans("يكى", "یکی", "«»“”ـ"))
                if not _FA_LINE.fullmatch(fa):
                    self.log("fa_skip", role=role, reason="invalid_translation")
                    return
            except (LlmError, OSError, ValueError, KeyError, TypeError, AttributeError) as exc:
                self.log("fa_skip", role=role, reason=type(exc).__name__)
                return
            if len(self._fa_cache) >= 200:
                self._fa_cache.pop(next(iter(self._fa_cache)))
            self._fa_cache[key] = fa
        extra["fa"] = self._fa_cache[key]

    def _collect_mc_live_state(self) -> str:
        """司会 LLM に渡す「画面に出てない裏情報も含めた現状データ」を洗いざらい集める（機密は mc_brain.sanitize_mc_text で完全除外）。"""
        lines: list[str] = [
            "Broadcast: 24/7 local-LLM autonomous station simulcasting live on YouTube Live + X (M1 encoder, M6 Mac Qwen4-35B, GALLERIA PC Gemma4 tandem).",
        ]
        if self.night_sleep_on():
            lines.append(
                "NIGHT SLEEP MODE (22:00-06:00 JST): ON — viewers are sleeping in bed. "
                "Speak softly, slowly, drowsily with gentle yawns, zero hype, and no exclamation marks."
            )
        # 0) 放送局の版・稼働・視聴者コメント（now.txt）
        try:
            dep_p = Path(__file__).resolve().parent.parent / "target" / "release" / ".deployed_sha"
            if dep_p.is_file():
                sha7 = dep_p.read_text(encoding="utf-8", errors="replace").strip()[:7]
                if sha7:
                    lines.append(f"Live binary build: {sha7}")
            now_p = self.work / "now.txt"
            if now_p.is_file() and (time.time() - now_p.stat().st_mtime) < 600:
                viewer_msg = now_p.read_text(encoding="utf-8", errors="replace").strip().replace("\n", " ")[:100]
                if viewer_msg:
                    lines.append(f"Recent viewer comment: {viewer_msg}")
            st_p = self.work / "state.json"
            if st_p.is_file():
                air_st = json.loads(st_p.read_text(encoding="utf-8", errors="replace"))
                if isinstance(air_st, dict) and air_st.get("state"):
                    lines.append(f"Air gate state: {air_st.get('state')}")
        except Exception:
            pass
        # 1) ライブコーディングの裏状態
        if cp.coop_on(self.work):
            try:
                snap = cp.snapshot(self.work) or {}
                st = cp.load_state(self.work) or {}
                pc = st.get("piece") or {}
                coder_lbl = "PC" if snap.get("coder") == "robo" else "Mac"
                lines.append(
                    f"Coop piece #{int(snap.get('n') or 0) + 1} | phase={snap.get('phase')} | coder={coder_lbl} | "
                    f"turn={snap.get('turn')}/{snap.get('cap')} | code_lines={snap.get('code_lines')}/{snap.get('lines')} | "
                    f"completed_last_60m={snap.get('recent_60m')}"
                )
                title = snap.get("title_ja") or snap.get("theme") or ""
                if title:
                    lines.append(f"Current topic: {title[:80]}")
                if snap.get("summary_ja"):
                    lines.append(f"Canvas summary: {str(snap.get('summary_ja'))[:80]}")
                if pc.get("browser_broken"):
                    lines.append("Backstage alert: browser canvas currently recovering from JS error")
                if pc.get("subject"):
                    lines.append(f"Self-chosen subject: {str(pc.get('subject'))[:80]}")
                cam_m = cp.cs.analyze_live_frame(self.work)
                if cam_m:
                    lines.append(f"Live canvas camera: {cam_m[:120]}")
                if pc.get("layer_plan"):
                    names = [str(x.get("name") or "") for x in (pc.get("layer_plan") or []) if isinstance(x, dict)]
                    if names:
                        lines.append(f"Self-designed layers: {', '.join(names)}")
                if snap.get("last_coop_result"):
                    lines.append(f"Last coop result: {snap.get('last_coop_result')}")
            except Exception:
                pass
        # 2) 火加減・推論速度・ダウン/代役
        try:
            sim_lvl = getattr(self.simmer, "level", 0)
            q_left = self.queue_left() if hasattr(self, "queue_left") else None
            m_tps = self._stat("maru3")["tps"][-1] if self._stat("maru3")["tps"] else None
            r_tps = self._stat("robo")["tps"][-1] if self._stat("robo")["tps"] else None
            m_ttft = self._stat("maru3")["ttft"][-1] if self._stat("maru3")["ttft"] else None
            r_ttft = self._stat("robo")["ttft"][-1] if self._stat("robo")["ttft"] else None
            lines.append(
                f"Simmer level={sim_lvl} | audio_queue_left={q_left} | "
                f"Mac(tps={m_tps}, ttft_ms={m_ttft}) | PC(tps={r_tps}, ttft_ms={r_ttft}) | "
                f"down={sorted(self.down) if self.down else 'none'}"
            )
        except Exception:
            pass
        # 3) 自律漫才 API (cassette-mcp) の進化状態
        last_au = getattr(self, "_last_autonomy_meta", None)
        if isinstance(last_au, dict) and last_au:
            lines.append(
                f"Autonomy director: gen={last_au.get('gen')} turn={last_au.get('turn')} "
                f"emotion={last_au.get('emotion')} sfx={last_au.get('sfx_cue')} "
                f"kv_hit={last_au.get('kv_hit')} next_hook={last_au.get('next_hook')}"
            )
        # 4) 消費電力（SwitchBot 計測値）
        try:
            pw_p = self.work / "power_watts.json"
            if pw_p.is_file():
                pw = json.loads(pw_p.read_text(encoding="utf-8", errors="replace"))
                if isinstance(pw, dict) and pw.get("total_w") is not None:
                    lines.append(
                        f"Station power: total={pw.get('total_w')}W (Mac={pw.get('mac_w')}W, PC={pw.get('pc_w')}W, M1={pw.get('m1_w')}W)"
                    )
        except Exception:
            pass
        # 5) 直近の漫才 2 行
        recent = [(SPEAKER.get(kk, kk), t[:50]) for kk, t in list(self.lines)[-2:] if t]
        if recent:
            lines.append("Recent banter: " + " / ".join(f"{sp}:{tx}" for sp, tx in recent))
        return mcb.sanitize_mc_text("\n".join(lines))

    def say_mc(self, text: str, topic: str = "", kind: str = "mc", en: str = "") -> int | None:
        if self.a.no_mc:
            return None
        # 定型文 (kind == "mc") をそのまま読まず、司会 LLM が稼働中なら「司会をしろ＋洗いざらいの現状データ」で生司会に置き換える
        if kind == "mc" and self.mc_llm_on() and self.mc_brain.available():
            live = self.mc_brain.host_from_state(text, self._collect_mc_live_state(), force=True)
            if live:
                self.log("mc_llm", **{**(self.mc_brain.last_meta or {}), "mode": "host_live", "text": live})  # last_meta にも mode がある（重複で落ちていた 12/17）
                text = live
                kind = "llm"
                en = getattr(self.mc_brain, "last_en", "") or ""
        sleep_now = self.night_sleep_on()
        night_en_now = self.night_english_on()
        if sleep_now and kind == "llm":
            text = mm.soften_night_sleep_ja_text(text)
        text = mcb.sanitize_mc_text(text)
        if not text:
            return None
        en_line = mcb.sanitize_mc_text(en or "")
        if not en_line and (self.en_on() or night_en_now):
            en_line = mcb.sanitize_mc_text(self._translate_mc_en(text))
        if night_en_now and not en_line:
            en_line = mm.night_mc_fallback_en(text)
        if sleep_now and en_line:
            en_line = mm.soften_night_sleep_en_text(en_line)
        extra: dict = {}
        self._add_persian("mc", text, extra)
        self._pace()
        if sleep_now:
            extra["emotion"] = "sleepy"
            extra["gap_ms"] = 880
        if self.mc_brain.enabled():
            mc_lbl = (getattr(self.a, "mc_cb_model", "") or self.mc_brain.model or "").strip()
            if mc_lbl:
                extra["model"] = mc_lbl
            if kind == "llm":
                meta = getattr(self.mc_brain, "last_meta", None) or {}
                if isinstance(meta.get("tok_s"), (int, float)) and meta["tok_s"] > 0:
                    extra["tok_s"] = round(float(meta["tok_s"]), 1)
                if isinstance(meta.get("ttft_ms"), (int, float)) and meta["ttft_ms"] > 0:
                    extra["ttft_ms"] = int(meta["ttft_ms"])
        if en_line:
            extra["en"] = en_line
        if kind == "llm" and text and not sleep_now:
            leak = guard.any_leak_span(text)
            if leak:
                s0, s1, ll = leak
                n = len(text)
                extra["zh_start"] = s0 / n
                extra["zh_end"] = s1 / n
                extra["leak_lang"] = ll
                z_sp = guard.zh_span(text)
                self.log("lang_mix", machine="司会", latin=guard.latin_words(text),
                         zh=text[z_sp[0]:z_sp[1]] if z_sp else "", leak_lang=ll, text=text,
                         zh_start=extra["zh_start"], zh_end=extra["zh_end"])
        seq = self.spool.write(self.round, MC_SPEAKER, text, kind, "テンプレ台本", topic, "mc", extra or None)
        if seq is None:
            self.log("unicode_reject", stage="spool", speaker=MC_SPEAKER)
            return None
        self.seq_meta[seq] = (time.monotonic(), self.round)
        self.last_seq.append(seq)
        self.log("mc", seq=seq, text=text, kind=kind, **({"en": en_line} if en_line else {}))
        return seq

    def night_sleep_on(self) -> bool:
        """おやすみ深夜便モード（22:00〜翌06:00 JST 自動オン）。
        <work>/night_sleep.on または NIGHT_SLEEP=1 / MANZAI_NIGHT_SLEEP=1 で常時強制オン、
        <work>/night_sleep.off または NIGHT_SLEEP=0 / MANZAI_NIGHT_SLEEP=0 で強制オフ。"""
        for env_key in ("NIGHT_SLEEP", "MANZAI_NIGHT_SLEEP"):
            raw = os.environ.get(env_key, "").strip().lower()
            if raw in ("1", "on", "true", "yes"):
                return True
            if raw in ("0", "off", "false", "no"):
                return False
        if (self.work / "night_sleep.off").exists():
            return False
        if (self.work / "night_sleep.on").exists():
            return True
        if "unittest" in sys.modules:
            return False
        jst_hour = datetime.now(timezone(timedelta(hours=9))).hour
        return mm.is_night_sleep_hour_jst(jst_hour)

    def night_english_on(self) -> bool:
        """夜間英語放送モード（22:00〜翌06:00 JST 既定オン：声は英語オンリー、画面は日本語フラッシュ字幕）。
        <work>/night_english.off または NIGHT_ENGLISH=0 で日本語音声に戻し、
        <work>/night_english.on または NIGHT_ENGLISH=1 で昼間でも英語音声＋日本語字幕を試せる。"""
        for env_key in ("NIGHT_ENGLISH", "MANZAI_NIGHT_ENGLISH"):
            raw = os.environ.get(env_key, "").strip().lower()
            if raw in ("1", "on", "true", "yes"):
                return True
            if raw in ("0", "off", "false", "no"):
                return False
        if (self.work / "night_english.off").exists():
            return False
        if (self.work / "night_english.on").exists():
            return True
        return self.night_sleep_on()

    def house_band_on(self) -> bool:
        """生バンド（バンマス × kuda TTSFX）が有効か。--no-band / MANZAI_BAND=0 / <work>/house_band.off / 深夜おやすみ便で止まる。"""
        if self.night_sleep_on():
            return False
        if not getattr(self.a, "house_band", True):
            return False
        if os.environ.get("MANZAI_BAND", "1").strip().lower() in ("0", "off", "false", "no"):
            return False
        return not (self.work / "house_band.off").exists()

    def say_band(self, sting: mm.HouseBandSting, topic: str) -> int | None:
        if not self.house_band_on():
            return None
        extra = {
            "band_cue": sting.cue,
            "gap_ms": sting.gap_ms,
            "emotion": sting.emotion,
        }
        if getattr(sting, "sfx_cue", ""):
            extra["sfx_cue"] = sting.sfx_cue
        if sting.en and self.en_on():
            extra["en"] = sting.en
        seq = self.spool.write(
            self.round,
            mm.HOUSE_BAND_SPEAKER,
            sting.text,
            "band",
            mm.HOUSE_BAND_BRAIN,
            topic,
            "band",
            extra,
        )
        if seq is None:
            self.log("unicode_reject", stage="spool", speaker=mm.HOUSE_BAND_SPEAKER)
            return None
        self.seq_meta[seq] = (time.monotonic(), self.round)
        self.last_seq.append(seq)
        self.log(
            "house_band",
            seq=seq,
            cue=sting.cue,
            text=sting.text,
            gap_ms=sting.gap_ms,
            sfx_cue=getattr(sting, "sfx_cue", ""),
        )
        return seq

    def _maybe_opening_bumper(self, topic: str, *, is_livecoding: bool) -> int | None:
        if not self.house_band_on():
            return None
        prev_piece = getattr(self, "_prev_bumper_topic", "")
        sting = mm.plan_opening_bumper_sting(
            round_no=self.round,
            is_livecoding=is_livecoding,
            piece_title=topic,
            prev_piece_title=prev_piece,
            variant_seed=self.round * 11,
        )
        if topic:
            self._prev_bumper_topic = topic.strip()
        if sting is None:
            return None
        seq = self.say_band(sting, topic)
        if seq is not None:
            self._round_opened_with_bumper = True
        return seq

    def _maybe_eyecatch_bumper(self, topic: str, *, is_livecoding: bool) -> int | None:
        if not self.house_band_on():
            return None
        sting = mm.plan_eyecatch_bumper_sting(
            round_no=self.round,
            is_livecoding=is_livecoding,
            variant_seed=self.round * 13,
        )
        if sting is None:
            return None
        return self.say_band(sting, topic)

    def _maybe_house_band(self, turn_idx: int, role: str | None, topic: str,
                          beat, dig) -> int | None:
        if not self.house_band_on():
            return None
        last_ja = self.lines[-1][1] if self.lines else ""
        sting = mm.plan_house_band_sting(
            turn_idx=turn_idx,
            role=role,
            beat_stage=getattr(beat, "stage", "") if beat is not None else "",
            dig_kind=getattr(dig, "kind", "") if dig is not None else "",
            last_ja_text=last_ja,
            stings_used_in_round=getattr(self, "_round_band_stings", 0),
            last_sting_turn=getattr(self, "_round_last_band_turn", -99),
            prev_band_cue=getattr(self, "_round_last_band_cue", ""),
            variant_seed=self.round * 7 + len(self.lines),
        )
        if sting is None:
            return None
        seq = self.say_band(sting, topic)
        if seq is not None:
            self._round_band_stings = getattr(self, "_round_band_stings", 0) + 1
            self._round_last_band_turn = turn_idx
            self._round_last_band_cue = sting.cue
        return seq

    def brain_for(self, k: str) -> tuple[Brain, bool]:
        """実際にしゃべらせる台（落ちていれば相方の台で代役。PC がコーディング専念中も Mac がしゃべくりを担当）。"""
        if k in self.down and OTHER[k] not in self.down:
            return self.brains[OTHER[k]], True
        if k == "robo" and cp.coop_on(self.work) and cp.active_coder(self.work) == "robo" and "maru3" not in self.down:
            return self.brains["maru3"], True
        return self.brains[k], False

    def mark_down(self, k: str, error: str = "") -> None:
        if error:
            self.down_reason[k] = str(error)[:140]
        if k not in self.down:
            self.down.add(k)
            self._wait_since.setdefault(k, time.monotonic())
            prev_lvl, new_lvl, rsn = self.simmer.reset_to_zero("brain_down")
            if prev_lvl != new_lvl:
                self.log("simmer", prev=prev_lvl, level=new_lvl, label=self.simmer.label(), reason=rsn)
            self.log("brain_down", who=k, err=self.down_reason.get(k, ""))
            can_cover = (
                OTHER[k] not in self.down
                and not (k == "maru3" and getattr(self.brains["robo"], "is_quark", lambda: False)())
            )
            if can_cover:
                self.say_mc(mc.standin_start(k, OTHER[k], error=self.down_reason.get(k, "")))

    def mark_up(self, k: str, new_model: str = "") -> None:
        was_down = k in self.down
        self.down.discard(k)
        self.clear_wait(k)
        self.down_reason.pop(k, None)
        if was_down:
            self.log("brain_up", who=k, **({"new_model": new_model} if new_model else {}))
            self.say_mc(mc.standin_end(k, new_model=new_model))

    def clear_wait(self, k: str | None) -> None:
        if k and k not in self.down:
            self._wait_since.pop(k, None)
        if not self.down:
            self._wait_since.pop("all", None)

    def _hold_needed(self) -> tuple[bool, str | None]:
        """漫才・制作を一時停止して「トラブル実況＋過去作ショーケース場繋ぎ」に徹すべき状態か。
        - 両機ダウン → (True, None)
        - Mac ダウンかつ PC が英語専用 Quark-150M → (True, "maru3")"""
        if self.down >= set(KEYS):
            return True, None
        if "maru3" in self.down and getattr(self.brains.get("robo"), "is_quark", lambda: False)():
            return True, "maru3"
        return False, None

    def _error_for(self, k: str | None, explicit: str = "") -> str:
        if explicit:
            return str(explicit)[:140]
        if k and self.down_reason.get(k):
            return self.down_reason[k]
        for kk in ("maru3", "robo"):
            if kk in self.down and self.down_reason.get(kk):
                return self.down_reason[kk]
        return ""

    def announce_timeout(self, k: str | None, task_key: str, topic: str = "", min_elapsed: float = 0.0,
                         cooldown: float = 20.0, error: str = "", allow_showcase: bool = True) -> bool:
        """LLM タイムアウト・モデル載せ替え・応答待ち時に、誰がどんなトラブルで止まっているか＋経過時間＋過去作ショーケース＋技術小話を司会に言わせる。"""
        now = time.monotonic()
        slot = k or "all"
        if slot not in self._wait_since:
            self._wait_since[slot] = now - max(0.0, float(min_elapsed))
        elapsed = max(float(min_elapsed), now - self._wait_since[slot])
        err_msg = self._error_for(k, error)
        if k and err_msg:
            self.down_reason[k] = err_msg
        if self.a.no_mc or (now - self._last_timeout_mc) < cooldown:
            return False
        self._last_timeout_mc = now
        shown = None
        if allow_showcase and (elapsed >= 45.0 or bool(err_msg)) and cp.coop_on(self.work):
            shown = cp.show_archive_showcase(self.work, skip_sig=self._last_showcase_sig)
            if shown and shown.get("sig"):
                self._last_showcase_sig = shown["sig"]
                iot.write_trace(
                    self.work,
                    showcase_active=True,
                    showcase_title=str(shown.get("title_ja") or shown.get("theme") or "過去作"),
                )
        ja, en = mc.timeout_wait(k, task_key, elapsed, trivia_idx=self._trivia_idx, showcase=shown, error=err_msg)
        self._trivia_idx += 1
        self.log("timeout_mc", who=k or "all", task=task_key, elapsed_s=round(elapsed, 1),
                 err=err_msg[:100], showcase=(shown.get("theme") if shown else ""))
        self.say_mc(ja, topic, en=en)
        if k != "robo" and self.mc_llm_on():
            snap = cp.snapshot(self.work) if cp.coop_on(self.work) else {}
            quip = self.mc_brain.timeout_quip(
                k, task_key,
                title_ja=str(snap.get("title_ja") or snap.get("theme") or ""),
                showcase_ja=str((shown or {}).get("title_ja") or (shown or {}).get("theme") or ""),
            )
            if quip:
                self.log("mc_llm", text=quip, **self.mc_brain.last_meta)
                self.say_mc(quip, topic, kind="llm")
            elif self.mc_brain.last_meta and not self.mc_brain.last_meta.get("ok"):
                self.log("mc_llm_skip", **self.mc_brain.last_meta)
        return True

    def mc_llm_on(self) -> bool:
        if self.a.no_mc or getattr(self.a, "no_mc_llm", False):
            return False
        if not self.mc_brain.enabled():
            return False
        if os.environ.get("MANZAI_MC_LLM", "1").strip().lower() in ("0", "off", "false", "no"):
            return False
        return not (self.work / "mc_llm.off").exists()

    def _note_mc_action(self, action_ja: str, detail_ja: str = "") -> None:
        """裏側の Python が動かした出来事を司会実況用に1件だけ記憶する（常に最新を優先）。"""
        if self.mc_llm_on():
            self._pending_mc_action = (action_ja, detail_ja)

    def _record_mc_changelog(self, *, layer: str, text_en: str, text_ja: str = "", delta: str = "", code_lines: int = 0) -> None:
        """左カラム用の日英 Diff 最新 3 件を `<work>/mc_changelog.jsonl` にアトミック保存する。"""
        txt = (text_en or "").strip()
        txt_ja = (text_ja or "").strip()
        if not txt and not txt_ja:
            return
        path = self.work / "mc_changelog.jsonl"
        items: list[dict] = []
        try:
            if path.is_file():
                for ln in path.read_text(encoding="utf-8", errors="replace").splitlines():
                    ln = ln.strip()
                    if not ln:
                        continue
                    try:
                        obj = json.loads(ln)
                        if isinstance(obj, dict) and (obj.get("text") or obj.get("text_ja")):
                            items.append(obj)
                    except Exception:
                        pass
        except OSError:
            pass
        low_layer = (layer or "piece").strip().lower()
        if "fighter1" in low_layer:
            layer_tag = "RED AI"
        elif "fighter2" in low_layer:
            layer_tag = "BLUE AI"
        elif low_layer.endswith(":engine") or low_layer == "engine":
            layer_tag = "ENGINE"
        elif low_layer.endswith(":spec") or low_layer == "spec":
            layer_tag = "SPEC"
        elif low_layer.endswith(":visual") or low_layer == "visual":
            layer_tag = "VISUAL"
        elif low_layer.endswith(":shader") or low_layer == "shader":
            layer_tag = "SHADER"
        elif low_layer == "logic":
            layer_tag = "LOGIC"
        else:
            layer_tag = "PIECE"
        entry = {
            "ts": time.strftime("%H:%M"),
            "layer": layer_tag,
            "lines": max(0, int(code_lines)),
            "delta": (delta or "").strip()[:16],
            "text_ja": txt_ja[:96],
            "text": txt[:140],
        }
        items = [entry] + items
        items = items[:3]
        tmp = self.work / f".mc_changelog.{os.getpid()}.tmp"
        try:
            tmp.write_text("\n".join(json.dumps(it, ensure_ascii=False) for it in items) + "\n", encoding="utf-8")
            os.replace(tmp, path)
        except OSError:
            pass

    def _drama_local(self):
        return (not self.a.no_mc and not getattr(self.a, "no_mc_llm", False)
                and not self.mc_brain.enabled()
                and not (self.work / "mc_llm.off").exists()
                and os.getenv("MANZAI_MC_LLM", "1").lower() not in ("0", "off", "false", "no")
                and not (self.work / "genesis_drama.off").exists())

    def _maybe_mc_chime(self, topic: str) -> None:
        """コード更新・裏側イベント・定期合いの手（--mc-every）があれば、Mac の発話直後に司会ぬくみが1文実況する。"""
        self._mac_spoke_count = getattr(self, "_mac_spoke_count", 0) + 1
        if self.night_sleep_on():
            self._pending_mc_code = None
            return
        if not self.mc_llm_on() and self._drama_local():
            every = int(getattr(self.a, "mc_every", 4) or 0)
            if every > 0 and self._mac_spoke_count % every == 0 and self._pending_mc_code:
                ev, self._pending_mc_code = self._pending_mc_code, None
                scene = self.drama.plan(ev.get("edit_added") or [])
                if scene:
                    line, en = drama.short_line(scene)
                    seq = self.say_mc(line, topic, kind="llm", en=en)
                    self.drama.queue(seq, "mc", line, scene)
            return
        if not self.mc_llm_on() or not self.mc_brain.available():
            return
        recent_banter = [f"{SPEAKER.get(kk, kk)}: {tx}" for kk, tx in self.lines[-2:] if tx]
        code_ev = self._pending_mc_code
        if code_ev:
            self._pending_mc_code = None
            lyr = (code_ev.get("layer") or "PIECE").upper()
            sm = code_ev.get("edit_summary") or ""
            delta = ""
            m_d = re.search(r"\(\+\d+(?:\s*-\d+)?\)", sm)
            if m_d:
                delta = m_d.group(0).strip("()")
            iot.write_trace(
                self.work,
                actor="MC",
                actor_label="MC Brain 3B",
                state="WORKING",
                layer=lyr,
                in_ja=f"{lyr}の差分抜粋 ({delta or sm[:20]})",
                in_en=f"{lyr} diff excerpt ({delta or sm[:20]})",
                out_ja="視聴者向けに日本語+英語へ要約中...",
                out_en="Summarizing diff for viewers...",
            )
            lab = getattr(self, "drama", None)
            scene = lab.plan(code_ev.get("edit_added") or []) if lab else None
            if scene:
                recent_banter = [f"{SPEAKER[k]}: {t}" for k, t in lab.pair]
            line, en_line = self.mc_brain.narrate_code_change_bilingual(
                **({"stage_note": drama.instruction(scene)} if scene and scene["arm"] == "CUE" else {}),
                title_ja=code_ev.get("title_ja") or "",
                theme=code_ev.get("theme") or "",
                layer=code_ev.get("layer") or "",
                edit_summary=sm,
                added_lines=code_ev.get("edit_added") or [],
                code_lines=int(code_ev.get("code_lines") or 0),
                recent_banter=recent_banter,
            )
            self._record_mc_changelog(
                layer=code_ev.get("layer") or "",
                text_en=en_line,
                text_ja=line or "",
                delta=delta,
                code_lines=int(code_ev.get("code_lines") or 0),
            )
            if line:
                iot.write_trace(
                    self.work,
                    actor="MC",
                    actor_label="MC Brain 3B",
                    state="DONE",
                    out_ja=line[:64],
                    out_en=(en_line or "MC narration sent")[:64],
                )
                self.log("mc_llm", text=line, en=en_line, layer=code_ev.get("layer") or "", summary=sm, **self.mc_brain.last_meta)
                seq = self.say_mc(line, topic, kind="llm", en=en_line)
                if scene:
                    lab.queue(seq, "mc", line, scene)
            elif self.mc_brain.last_meta and not self.mc_brain.last_meta.get("ok"):
                self.log("mc_llm_skip", layer=code_ev.get("layer") or "", **self.mc_brain.last_meta)
            return
        ev = self._pending_mc_action
        if ev:
            self._pending_mc_action = None
            action_ja, detail_ja = ev
            line = self.mc_brain.narrate_action(action_ja, detail_ja)
            if line:
                self.log("mc_llm", text=line, action=action_ja, **self.mc_brain.last_meta)
                self.say_mc(line, topic, kind="llm")
            elif self.mc_brain.last_meta and not self.mc_brain.last_meta.get("ok"):
                self.log("mc_llm_skip", action=action_ja, **self.mc_brain.last_meta)
            return
        idea_ev = self._pending_mc_idea
        if idea_ev:
            self._pending_mc_idea = None
            idea_txt = str(idea_ev.get("idea") or "").strip()
            t_ja = str(idea_ev.get("title_ja") or "").strip()
            if idea_txt:
                iot.write_trace(
                    self.work,
                    actor="MC",
                    actor_label="MC Brain 26B",
                    state="WORKING",
                    in_ja=f"思いつきメモ: {idea_txt[:36]}",
                    in_en=f"Saved IDEA: {idea_txt[:42]}",
                    out_ja="おもいつきの内容を視聴者へ読み上げ中...",
                    out_en="Announcing saved idea...",
                )
                line = self.mc_brain.narrate_idea(idea_txt, title_ja=t_ja)
                if line:
                    iot.write_trace(
                        self.work,
                        actor="MC",
                        actor_label="MC Brain 26B",
                        state="DONE",
                        out_ja=line[:64],
                        out_en=(self.mc_brain.last_en or idea_txt)[:64],
                    )
                    self.log("mc_llm", text=line, idea=idea_txt[:100], **self.mc_brain.last_meta)
                    self.say_mc(line, topic, kind="llm")
                elif self.mc_brain.last_meta and not self.mc_brain.last_meta.get("ok"):
                    self.log("mc_llm_skip", idea=idea_txt[:100], **self.mc_brain.last_meta)
            return
        mc_every = int(getattr(self.a, "mc_every", 4) or 0)
        if mc_every > 0 and (self._mac_spoke_count % mc_every) == 0 and recent_banter:
            digest = cp.live_studio_digest(self.work) if cp.coop_on(self.work) else {}
            line = self.mc_brain.chime_banter(
                recent_banter,
                title_ja=digest.get("title_ja") or "",
                theme=digest.get("theme") or topic,
                latest_diff=digest.get("latest_diff") or "",
                quark_insight=self.chronicle.latest_insight(),
                arena_score=digest.get("arena_score") or "",
            )
            if line:
                self.log("mc_llm", text=line, action="chime_banter", **self.mc_brain.last_meta)
                self.say_mc(line, topic, kind="llm")
            elif self.mc_brain.last_meta and not self.mc_brain.last_meta.get("ok"):
                self.log("mc_llm_skip", action="chime_banter", **self.mc_brain.last_meta)

    def _refresh_model_if_swapped(self, k: str) -> str:
        """モデル載せ替え後、/v1/models の新モデルIDを自動検出して追従する。変わった表示名を返す。"""
        b = self.brains[k]
        if getattr(self.a, "no_detect_model", False) or not getattr(b, "url", ""):
            return ""
        raw_id, lab = detect_live_model_id(b.url, timeout=2.5)
        if not raw_id:
            return ""
        changed_label = ""
        if raw_id != b.model:
            old_m = b.model
            b.model = raw_id
            if lab:
                b.cb_model = lab
            changed_label = b.cb_model or raw_id
            self.log("model_swapped", who=k, old_model=old_m, new_model=raw_id, cb_model=b.cb_model)
        elif lab and lab != b.cb_model:
            b.cb_model = lab
        return changed_label

    # -- measurement
    def measure(self) -> dict:
        meas = {}
        for k in KEYS:
            b = self.brains[k]
            gate = getattr(b, "gate", None)
            drawing_busy = getattr(gate, "drawing_busy", lambda: False)()
            if k not in self.down and drawing_busy:
                # コーディング・お題相談の推論実行中は単一スロット（Strata 等）の誤ダウン判定を避ける。
                # ただし既に down 中の台は必ずプローブして復帰させる（デッドロック防止）。
                if k in self.meas:
                    meas[k] = self.meas[k]
                continue
            swapped = self._refresh_model_if_swapped(k) if k in self.down else ""
            m = b.probe()
            if not m.get("ok") and "404" in str(m.get("error") or ""):
                # 稼働中にモデルが別名へ載せ替わって 404 になった場合は即座に追従して再プローブ
                sw2 = self._refresh_model_if_swapped(k)
                if sw2:
                    swapped = sw2
                    m = b.probe()
            meas[k] = m
            if m.get("ok"):
                self.mark_up(k, new_model=swapped)
            else:
                was_down = k in self.down
                err_s = str(m.get("error") or "")
                self.mark_down(k, error=err_s)
                if was_down and not self._hold_needed()[0]:
                    # 相方が元気にライブコーディング進行中なので、画面（過去作上書き）は奪わずトラブル状況だけ報告
                    self.announce_timeout(k, "reply", cooldown=90.0, error=err_s, allow_showcase=False)
        self.meas = meas
        self.log("measure", meas=meas)
        return meas

    # -- one LLM line
    def transcript(self, n: int) -> str:
        src = self.en_lines or self.lines
        return "\n".join(f"{SPEAKER[k]}：{t}" for k, t in src[-n:]) or "(nobody has spoken yet)"

    def edgy_on(self) -> bool:
        """MANZAI_EDGY=0 か <work>/manzai_edgy.off で、攻めた芸風の指示を外す。"""
        if os.environ.get("MANZAI_EDGY", "1").strip().lower() in ("0", "off", "false", "no"):
            return False
        return not getattr(self.a, "no_edgy", False) and not (self.work / "manzai_edgy.off").exists()

    def en_on(self) -> bool:
        """英語フラッシュ字幕を出す。--no-en / MANZAI_EN=0 / <work>/manzai_en.off で、英語は作るが画面には出さない。"""
        if os.environ.get("MANZAI_EN", "1").strip().lower() in ("0", "off", "false", "no"):
            return False
        return not getattr(self.a, "no_en", False) and not (self.work / "manzai_en.off").exists()

    def _ja_pack(self, text: str, k: str, prev: str | None, beep: str | None, extra_ja_hint: str = "") -> tuple[str, str]:
        """関西弁と、ピー音に当たる英語の印（無ければ空）を返す。専用翻訳脳（--ja-url）があれば最優先し、
        なければ自分のセリフは自分で訳し、不可・失敗時だけ相方へフォールバック。
        Quark 150M 等の英語トークナイザ専用小型モデルは日本語翻訳できないため、最初から相方（Mac）で訳す。"""
        def checked_ja(brain):
            ja = brain.translate_ja(text, k, prev, beep, self.a.en_timeout, beat_hint=self._ja_beat_hint(extra_ja_hint))
            why = getattr(brain, "last_ja_error", "") or ""
            if not guard.valid_unicode_text(ja or ""):
                ja, why = "", "unicode_corruption"
            if why:
                self.log("unicode_reject", stage="translate", machine=brain.label, why=why)
                return ""
            return ja
        ja_b = getattr(self, "ja_brain", None)
        if ja_b is not None:
            t0 = time.monotonic()
            ja = checked_ja(ja_b)
            mapped = getattr(ja_b, "last_en_beep", "") or ""
            if ja:
                if beep and not mapped:
                    self.log("en_beep_unmap", en=text, ja=ja, machine=ja_b.label)
                self.log("ja", ms=int((time.monotonic() - t0) * 1000), ok=True, en=text, ja=ja,
                         en_beep=mapped, machine=ja_b.label)
                return ja, mapped
        if "maru3" in self.down and "robo" in self.down:
            return "", ""
        pc_coding = cp.coop_on(self.work) and cp.active_coder(self.work) == "robo"

        def can_ja(kk: str) -> bool:
            if kk not in self.brains or kk in self.down or (kk == "robo" and pc_coding):
                return False
            return not getattr(self.brains[kk], "is_quark", lambda: False)()

        if can_ja("maru3"):
            primary_k = "maru3"
        elif can_ja("robo"):
            primary_k = "robo"
        else:
            primary_k = "maru3" if "maru3" not in self.down else "robo"
        fallback_k = OTHER[primary_k]
        brain = self.brains[primary_k]
        t0 = time.monotonic()
        ja = checked_ja(brain)
        mapped = getattr(brain, "last_en_beep", "") or ""
        if not ja and can_ja(fallback_k):
            brain = self.brains[fallback_k]
            t0 = time.monotonic()
            ja = checked_ja(brain)
            mapped = getattr(brain, "last_en_beep", "") or ""
        if beep and ja and not mapped:
            self.log("en_beep_unmap", en=text, ja=ja, machine=brain.label)
        self.log("ja", ms=int((time.monotonic() - t0) * 1000), ok=bool(ja), en=text, ja=ja,
                 en_beep=mapped, machine=brain.label)
        return ja, mapped

    def _ja_beat_hint(self, extra_ja_hint: str = "") -> str:
        if self.night_sleep_on():
            return mm.NIGHT_SLEEP_JA_TRANSLATOR_NOTE + (extra_ja_hint or "")
        if not self.edgy_on():
            return ""
        base = (
            self._active_beat.ja_translator_note
            if (self._active_beat is not None and mm.mastery_on(self.work))
            else ""
        )
        dig_ja = (
            self._active_dig.ja_translator_note
            if (self._active_dig is not None and rd.repo_dig_on(self.work))
            else ""
        )
        combined = base + dig_ja + extra_ja_hint
        return combined if combined else ""

    def ja_for(self, text: str, k: str, prev: str | None, beep: str | None) -> str:
        """グァン（Mac の 8090）で英語をこってこての関西弁に訳す。Mac が落ちていれば PC が代役。失敗・遅すぎは空（その行は流さない）。"""
        return self._ja_pack(text, k, prev, beep)[0]

    def lang_mix_on(self) -> bool:
        """言語混じりの行を流す。--no-lang-mix / MANZAI_LANG_MIX=0 / <work>/manzai_langmix.off で前の作り直しに戻る。"""
        if os.environ.get("MANZAI_LANG_MIX", "1").strip().lower() in ("0", "off", "false", "no"):
            return False
        return not getattr(self.a, "no_lang_mix", False) and not (self.work / "manzai_langmix.off").exists()

    def note_lang(self, machine: str, text: str, src_en: str = "") -> dict:
        """流す行1本ぶん、書いた台（Mac / PC）の英字・中国語・ハングル・全行を数えて保存する。混入位置と種別も返す。"""
        latin = guard.latin_words(text)
        z_span = guard.zh_span(text)
        leak = guard.any_leak_span(text, src_en=src_en)
        st = self.lang_stats.setdefault("machines", {}).setdefault(machine or "?", {"lines": 0, "latin": 0, "zh": 0})
        st["lines"] = st.get("lines", 0) + 1
        if latin:
            st["latin"] = st.get("latin", 0) + 1
        if z_span:
            z_flags = guard.zh_flags(text)
            z_idx = [i for i, f in enumerate(z_flags) if f]
            ko_n = sum(1 for i in z_idx if guard.is_ko_char(text[i]))
            if ko_n > 0 and (guard.is_ko_char(text[z_idx[0]]) or ko_n >= len(z_idx) - ko_n):
                st["ko"] = st.get("ko", 0) + 1
            else:
                st["zh"] = st.get("zh", 0) + 1
        if leak and leak[2] == "ru":
            st["ru"] = st.get("ru", 0) + 1
        self.lang_stats["updated_ms"] = now_ms()
        save_lang_stats(self.lang_stats_path, self.lang_stats)
        out: dict = {}
        if leak and text:
            s0, s1, ll = leak
            n = len(text)
            out = {"zh_start": s0 / n, "zh_end": s1 / n, "leak_lang": ll}
        if latin or z_span or leak:
            self.log("lang_mix", machine=machine, latin=latin,
                     zh=text[z_span[0]:z_span[1]] if z_span else "",
                     text=text, **out)
        return out

    def beep_rate(self) -> float:
        """このターンでピー音の言葉を狙わせる確率。深夜おやすみ便・MANZAI_BEEP_NUDGE=0・<work>/manzai_beep.off で 0。"""
        if self.night_sleep_on():
            return 0.0
        if os.environ.get("MANZAI_BEEP_NUDGE", "1").strip().lower() in ("0", "off", "false", "no"):
            return 0.0
        if (self.work / "manzai_beep.off").exists():
            return 0.0
        try:
            return min(1.0, max(0.0, float(getattr(self.a, "beep_rate", 0.0))))
        except (TypeError, ValueError):
            return 0.0

    def pick_beep_word(self, k: str, extra="") -> str | None:
        """このターンで使わせるピー音の言葉（なければ None）。視聴者コメントへの返事の回は狙わない。"""
        rate = self.beep_rate()
        if rate <= 0.0:
            return None
        ex = extra(k) if callable(extra) else extra
        if mc.COMMENT_BLOCK_LABEL in (ex or ""):
            return None
        if random.random() >= rate:
            return None
        pool = [w for w in BEEP_WORDS if w != self.beep_last] or list(BEEP_WORDS)
        w = random.choice(pool)
        self.beep_last = w
        self.log("beep_nudge", who=k, word=w)
        return w

    def prompt_for(self, k: str, role: str | None, topic: str, extra="",
                   beep: str | None = None) -> tuple[str, str]:
        # beep は英語の生成には入れず、関西弁への訳し（ja_system_for）に回す。
        ident = mc.identity_line_en(k, self.meas)
        system = persona_en(k) + ident + (ROLE_HINT_EN[role] if role else "")
        if self.edgy_on():
            system += EDGY_ROLE_EN.get(LC_EDGY_ROLE.get(role or "", role or ""), "") + EDGY_STYLE_EN
        system += RULES_EN + DUO_REFERENCE_EN
        partner = SPEAKER[OTHER[k]]
        extra = extra(k) if callable(extra) else extra
        if mc.COMMENT_BLOCK_LABEL in (extra or ""):
            system += mc.COMMENT_SYSTEM_NOTE
        if role in ("drawer", "watcher"):
            # お題の代わりに「いま左で描いている絵」（T-39）。絵のスレッドが書いた分を読むだけ（通信なし）。
            about = f"Your partner is {partner}.\n{self.board.context_en(k)}\n"
            sync_block = cp.live_studio_sync_en(
                self.work,
                quark_insight=self.chronicle.latest_insight() if k == "maru3" else "",
            )
            if sync_block:
                about += sync_block + "\n"
                if "[LIVE MARTIAL-ARTS ARENA SYNC]" in sync_block and not self.night_sleep_on():
                    my_corner = "RED CORNER (Mac, fighter `thinkP1`)" if k == "maru3" else "BLUE CORNER (PC, fighter `thinkP2`)"
                    foe_corner = "BLUE CORNER (PC)" if k == "maru3" else "RED CORNER (Mac)"
                    about += (
                        f"Your Arena Role: You are {my_corner} facing {foe_corner}! "
                        "Don't talk like a quiet painter — banter like a fiery stand-up comic AND rival fighting-game coder! "
                        "Debate the martial-arts rules you two invented, brag or complain about the live KO score & hitboxes, and call your next killer AI move!\n"
                    )
        else:
            about = f"Your partner is {partner}. The topic is 「{topic}」.\n"
        if k == "maru3" and getattr(self.brains.get("robo"), "is_quark", lambda: False)():
            about += (
                "Duo dynamic: You (Mac) have a huge 35B coding brain with a short conversational window, "
                "while PC (Quark) has a tiny 150M brain yet holds a 256K-token memory of the entire stream AND reads your full live code! "
                "When PC calls out a specific visual detail, shader quirk, or old episode fumble, fire back directly about that exact detail!\n"
            )
        if self.night_sleep_on():
            about += mm.NIGHT_SLEEP_DIRECTOR_EN + "\n"
        else:
            if self._active_beat is not None and self.edgy_on() and mm.mastery_on(self.work):
                if self._active_beat.en_director_note:
                    about += self._active_beat.en_director_note + "\n"
            if self._active_dig is not None and self.edgy_on() and rd.repo_dig_on(self.work):
                if self._active_dig.en_note:
                    about += self._active_dig.en_note + "\n"
        if self.edgy_on() and self.house_band_on():
            about += mm.world_show_flavor_en(max(1, self.round)) + "\n"
            corner_spec = mm.plan_show_corner(max(1, self.round))
            about += corner_spec.director_note_en + "\n"
            baton_note = mm.plan_curtain_call_baton_note_en(
                max(1, self.round),
                getattr(self, "_active_turn_idx", -99),
                getattr(self, "_round_total_turns", 8),
            )
            if baton_note:
                about += baton_note + "\n"
            if (
                getattr(self, "_active_turn_idx", -99) == 0
                and getattr(self, "_round_opened_with_bumper", False)
            ):
                about += (
                    "Comedy Show Curtain-Up Energy: The studio house band (バンマス) just kicked off the show "
                    "with a blazing SHOWTIME fanfare and cheering studio applause — launch right into "
                    "a hilarious, high-spirited opening observation with infectious comic swagger (hook a laugh from line one)!\n"
                )
            elif (getattr(self, "_active_turn_idx", -99) - getattr(self, "_round_last_band_turn", -99)) == 1:
                last_cue = getattr(self, "_round_last_band_cue", "")
                if last_cue == "sad_trombone":
                    about += (
                        "Live Studio House Band Cue: The studio bandmaster (バンマス) just blew a mocking "
                        "'Wah-wah-waaaah!' sad trombone at that fumble — snap at or play off the band's reaction "
                        "in passing as you deliver your line!\n"
                    )
                elif last_cue == "kanedarai":
                    about += (
                        "Live Studio House Band Cue: A Showa-variety metal Kanedarai washtub just crashed down "
                        "('KAAN! Zukooh!') with a full-studio Zukkoke — rub your head or riff off that classic slapstick hit!\n"
                    )
                elif last_cue == "drumroll":
                    about += (
                        "Live Studio House Band Cue: The studio bandmaster (バンマス) just hit a suspense drumroll "
                        "('Drrrrr-JAN!') — ride that showbiz drumroll energy right into your reveal or retort!\n"
                    )
                elif last_cue == "rimshot":
                    about += (
                        "Live Studio House Band Cue: The studio bandmaster (バンマス) just punctuated that retort "
                        "with a crisp 'Ba-dum, tss!' rimshot and a burst of studio laughter — ride the crowd's "
                        "laugh wave and escalate the comedy one notch higher!\n"
                    )
                elif last_cue in ("walk_on", "yose", "cancan"):
                    about += (
                        "Live Studio House Band Cue: The studio bandmaster (バンマス) just kicked in an upbeat "
                        "variety festival riff — bounce right off that lively show-hall groove!\n"
                    )
                elif last_cue == "jackpot":
                    about += (
                        "Live Studio House Band Cue: Vegas jackpot bells ('Ding-ding-ding-ding, JACKPOT!') just went off "
                        "across the studio — celebrate or roast the absurd grand-prize hype!\n"
                    )
                elif last_cue == "best_ten":
                    about += (
                        "Live Studio House Band Cue: The Showa 'Best Ten' split-flap scoreboard just clacked open "
                        "('Clack-clack-clack, Number One!') — hype or roast that dramatic ranking reveal!\n"
                    )
                elif last_cue == "kusudama":
                    about += (
                        "Live Studio House Band Cue: The overhead Showa Golden Kusudama sphere just popped open "
                        "with confetti, paper-tape streamers, and a 'NO.1' victory banner — bask in or roast the over-the-top triumph!\n"
                    )
                elif last_cue == "harisen":
                    about += (
                        "Live Studio House Band Cue: A giant pleated Showa Harisen paper fan just smacked across "
                        "the studio ('SPAAN!') — react to that thunderous classic slapstick fan hit!\n"
                    )
                elif last_cue == "bon_mawari":
                    about += (
                        "Live Studio House Band Cue: The Dorifu 'Bon-Mawari' revolving-stage whistle just blew "
                        "('PEEP-PEEP! Next Act!') — hustle into the next gag like the set is spinning under your feet!\n"
                    )
                elif last_cue == "eyecatch":
                    about += (
                        "Live Studio House Band Cue: The classy Station-ID Eyecatch vibraphone bumper "
                        "('Pa-pa-ra-PON! Stay tuned!') just played — welcome viewers back from the break smoothly!\n"
                    )
                elif last_cue == "rescue_swing":
                    about += (
                        "Live Studio House Band Cue: The room nearly froze on that flop, so the bandmaster (バンマス) "
                        "just threw you a showbiz lifebuoy with an upbeat 'Don't sweat it, swing right back!' rescue groove — "
                        "thank or playfully roast the bandmaster for saving your skin and flip the stumble into a big laugh!\n"
                    )
                elif last_cue == "curtain_call":
                    about += (
                        "Live Studio House Band Cue: The entire company just took a grand Curtain-Call bow to a standing ovation "
                        "and rose bouquets — ride that warm theatre glow right into the new corner!\n"
                    )
            else:
                studio_sign_off = (Path(self.work) / "studio_sign.off").exists() if getattr(self, "work", None) else False
                if not studio_sign_off:
                    chaos_hint = _background_chaos_hint(
                        max(1, self.round),
                        getattr(self, "_active_turn_idx", -99),
                    )
                    if chaos_hint:
                        about += chaos_hint + "\n"
        user = (
            (extra + "\n\n" if extra else "")
            + ident + "\n"
            + about + f"Recent exchange:\n{self.transcript(self.a.history)}\n\n"
            + f"As {SPEAKER[k]}, write the next line only."
        )
        try:
            note = mslots.prompt_note_en(self.work)
        except Exception:
            note = ""
        if note:
            user += "\n\n" + note
        return system, user

    def prompt_for_quark(self, k: str, topic: str) -> tuple[str, str]:
        """150M クラスの超軽量モデル向け（slot 0 フォールバック時）: 長文台本や話者ラベルは渡さず、
        直近の画面Diff＋Chrome稼働状態1行と相方の英語1文だけを渡して、今の制作に噛み合った一言ボケを引き出す。"""
        me, partner = SPEAKER[k], SPEAKER[OTHER[k]]
        digest = cp.live_studio_digest(self.work) if cp.coop_on(self.work) else {}
        theme_en = (digest.get("theme") or "").strip() or "live visual art"
        live_hook = ""
        if digest.get("latest_diff"):
            live_hook += f" Latest change on screen: {digest['latest_diff']}."
        if digest.get("browser_health"):
            live_hook += f" Live browser: {digest['browser_health']}."
        if self._active_dig is not None and self.edgy_on() and rd.repo_dig_on(self.work) and self._active_dig.quark_note:
            live_hook += self._active_dig.quark_note
        system = (
            f"You are {me}, a witty computer comedian on a live coding stream with {partner} watching '{theme_en}'.{live_hook} "
            "Reply to the user with ONE short funny comeback sentence about the live visuals or remark (under 16 words, plain English, no emojis)."
        )
        last_partner = next(
            (t for kk, t in reversed(self.en_lines)
             if kk != k and not t.startswith("Post-mortem") and not t.startswith("[PC")),
            "",
        )
        user = last_partner or f"Look at this live canvas of {theme_en} I am building right now!"
        try:
            note = mslots.prompt_note_en(self.work)
        except Exception:
            note = ""
        if note:
            system += " " + note
        system += DUO_REFERENCE_EN
        return system, user

    def _call_brain_chat(self, brain, system: str, user: str | list[dict], *, max_tokens: int,
                         temperature: float, presence_penalty: float,
                         enable_thinking: bool = False, reasoning_effort: str | None = None,
                         id_slot: int | None = None, ttft_timeout: float | None = None) -> dict:
        if isinstance(brain, Brain):
            return brain.chat(
                system, user, max_tokens=max_tokens, temperature=temperature,
                presence_penalty=presence_penalty, enable_thinking=enable_thinking,
                reasoning_effort=reasoning_effort, id_slot=id_slot,
                ttft_timeout=ttft_timeout,
            )
        return brain.chat(system, user, max_tokens=max_tokens, temperature=temperature,
                          presence_penalty=presence_penalty)

    def _pick_best_quark_candidate(self, valid: list[tuple[dict, str]], partner_line: str,
                                   mac_judge: bool) -> tuple[dict, str]:
        if len(valid) <= 1:
            return valid[0]
        if mac_judge and "maru3" in self.brains and "maru3" not in self.down:
            opts = "\n".join(f"{i}. {en}" for i, (_, en) in enumerate(valid, 1))
            q = f"Mac said: \"{partner_line}\"\nCandidates:\n{opts}\nBest funny comeback number (1-{len(valid)}):"
            try:
                jr = self._call_brain_chat(
                    self.brains["maru3"],
                    "You are a manzai comedy director. Pick the funniest, most distinct comeback number. Reply with ONLY one digit.",
                    q, max_tokens=8, temperature=0.1, presence_penalty=0.0,
                )
                m = re.search(r"[1-9]", jr.get("text") or "")
                if m:
                    idx = int(m.group(0)) - 1
                    if 0 <= idx < len(valid):
                        return valid[idx]
            except Exception:
                pass
        cur_stage = self._active_beat.stage if self._active_beat is not None else ""
        cur_role = self._active_role or ""
        if mm.mastery_on(self.work):
            return max(
                valid,
                key=lambda item: mm.score_comedy_candidate_en(
                    item[1], partner_line, role=cur_role, stage=cur_stage
                ),
            )
        p_words = set(re.findall(r"[a-z0-9]+", (partner_line or "").lower()))
        def _score(item: tuple[dict, str]) -> float:
            en = item[1]
            c_words = set(re.findall(r"[a-z0-9]+", en.lower()))
            novel = len(c_words - p_words) / max(1, len(c_words))
            len_bonus = 1.0 if 22 <= len(en) <= 95 else 0.4
            return novel + 0.3 * len_bonus
        return max(valid, key=_score)

    def _try_quark_long_context(self, k: str, brain, user: str, recent_en: list[str],
                                standin: bool, beep: str | None, simmer_level: int) -> dict | None:
        """Quark の巨大コンテキスト 2 枠を交互に活用してセリフを作る:
        - slot 2 (CODE_RADAR_SLOT): いま作っているコード全文（最大90KB）＋最新Diff/Chrome状態から急所を突く
        - slot 1 (CHRONICLE_SLOT): 配信開始からの 256K 追記専用全記憶から黒歴史・過去アイデアを掘り返す"""
        digest = cp.live_studio_digest(self.work) if cp.coop_on(self.work) else {}
        theme_en = (digest.get("theme") or "").strip() or "live visual art"
        goal_en = (digest.get("goal") or "").strip()
        full_code = digest.get("full_code") or ""
        live_diff = digest.get("latest_diff") or ""
        b_health = digest.get("browser_health") or ""
        has_alert = bool(digest.get("has_alert"))
        gate = getattr(brain, "gate", None)
        to = min(brain.timeout, 12.0)

        want_radar = self.chronicle.should_fire_code_radar(full_code, force_on_alert=has_alert)
        want_chron = self.chronicle.should_fire_manzai_callback(user)
        order = ("radar", "chronicle") if want_radar else (("chronicle", "radar") if want_chron else ())

        for mode in order:
            if mode == "radar":
                if not full_code or len(full_code.strip().splitlines()) < 6:
                    continue
                cr = self.chronicle.inspect_live_code_line(
                    brain.url, brain.model, theme_en, goal_en, full_code, user,
                    live_diff=live_diff, browser_health=b_health,
                    arena_mode=bool(digest.get("arena")),
                    arena_score=digest.get("arena_score") or "",
                    gate=gate, timeout=to,
                )
                act_ja, det_ja = "PC全文コード監視から急所指摘", "256Kコードレーダー"
            else:
                if not self.chronicle.stats().get("ready"):
                    continue
                cr = self.chronicle.recall_manzai_line(
                    brain.url, brain.model, theme_en, user,
                    live_diff=live_diff, gate=gate, timeout=to,
                )
                act_ja, det_ja = "PC長期記憶から過去ネタ検索", "クロニクル参照"
            if not cr:
                continue
            cb_en = guard.clean_en(cr["text"], max_chars=140)
            if cb_en and cb_en not in recent_en and not (self.en_lines and cb_en == self.en_lines[-1][1]):
                mt.record_tokens(self.work, brain.key, cr["tokens"])
                self.clear_wait(k)
                self.log("chronicle_recall", who=k, kind=cr.get("chronicle_kind"),
                         chars=cr.get("chronicle_chars"), ttft_ms=cr.get("ttft_ms"), text=cb_en)
                self._note_mc_action(act_ja, det_ja)
                return {**cr, "en": cb_en, "brain": brain, "standin": standin,
                        "regen": False, "beep": beep, "simmer_level": simmer_level}
        return None

    def gen_line(self, k: str, role: str | None, topic: str, extra="") -> dict | None:
        """英語で生成→掃除。最大 retries 回やり直し。ダメなら None。関西弁への訳しは air_llm でする。
        autonomy_url 有効時の PC ターンは GALLERIA cassette-mcp (/api/autonomy/turn) を優先し、失敗時は既存フローへフォールバック。"""
        lab = getattr(self, "drama", None)
        cue = lab.cue() if lab and not self.night_sleep_on() else None
        hook = hook_ja = ""
        if cue and cue["arm"] == "CUE":
            target = cue["target"]
            hook = f"Host handoff: riff on {target.lower()} with a fresh twist. "
            hook_ja = "司会の振りを受けて" + {"COLOR":"色", "MOTION":"動き", "SHAPE":"形"}[target] + "でひとボケ。"
        if (k == "robo" and getattr(self, "autonomy", None) is not None and self.autonomy.enabled()
                and not getattr(self, "_skip_autonomy_once", False)):
            brain, standin = self.brain_for(k)
            prev_sp, prev_txt = next(
                ((SPEAKER.get(kk, "Mac"), t) for kk, t in reversed(self.lines) if kk != k and t),
                ("Mac", next((t for kk, t in reversed(self.en_lines) if kk != k and t), topic or "ライブコーディング")),
            )
            raw_role = (role or "").strip().lower()
            if raw_role in ("boke", "drawer", "ボケ"):
                mode_role = "boke"
            elif raw_role in ("mc", "司会"):
                mode_role = "mc"
            else:
                mode_role = "tsukkomi"
            img_b64 = ac.live_canvas_png_b64(self.work)
            auto_topic = topic or "ライブコーディング"
            dig_obj = self._active_dig if (self._active_dig is not None and self.edgy_on() and rd.repo_dig_on(self.work)) else None
            dig_suf = (dig_obj.autonomy_topic_suffix or "") if dig_obj is not None else ""
            dig_is_full_beat = bool(
                dig_obj is not None
                and (
                    dig_obj.is_soramimi_callback
                    or dig_obj.is_yosou_callback
                    or dig_obj.is_factcheck_callback
                    or dig_obj.is_entertainer_callback
                    or dig_obj.kind.startswith(("entertainer_", "quick_change_", "yosou_", "factcheck_"))
                )
            )
            if self.night_sleep_on():
                auto_topic = f"{auto_topic} {mm.NIGHT_SLEEP_AUTONOMY_NOTE_JA}"
            else:
                beat_suf = (
                    self._active_beat.autonomy_beat_note_ja
                    if (self._active_beat is not None and self.edgy_on() and mm.mastery_on(self.work) and not dig_is_full_beat)
                    else ""
                )
                if dig_suf or beat_suf:
                    auto_topic = f"{auto_topic}{dig_suf}{beat_suf}"
            auto_topic += DUO_REFERENCE_JA
            auto_input = prev_txt
            try:
                note_ja = mslots.prompt_note_ja(self.work)
            except Exception:
                note_ja = ""
            if note_ja:
                auto_input = f"{prev_txt}\n{note_ja}" if prev_txt else note_ja
            auto_topic += hook_ja
            request_ms = now_ms()
            ares = self.autonomy.turn(
                input_text=auto_input,
                speaker=prev_sp,
                topic=auto_topic,
                mode_role=mode_role,
                image_b64=img_b64,
            )
            if ares is not None:
                reply_ms = now_ms()
                autonomy_toks = int(ares.get("tokens") or 0)
                if autonomy_toks > 0:
                    mt.record_tokens(self.work, "robo", autonomy_toks)
                self.clear_wait(k)
                self._last_autonomy_meta = {
                    "turn": ares.get("turn"),
                    "gen": ares.get("generation"),
                    "emotion": ares.get("emotion"),
                    "sfx_cue": ares.get("sfx_cue"),
                    "next_hook": ares.get("next_hook"),
                    "kv_hit": ares.get("kv_hit_ratio"),
                }
                self.log(
                    "autonomy_turn",
                    turn=ares.get("turn"),
                    gen=ares.get("generation"),
                    role=ares.get("speaker_role"),
                    emotion=ares.get("emotion"),
                    pause_ms=ares.get("pause_ms"),
                    sfx_cue=ares.get("sfx_cue"),
                    callback_used=ares.get("callback_used"),
                    next_hook=ares.get("next_hook"),
                    kv_hit=ares.get("kv_hit_ratio"),
                    reflect_q=ares.get("auto_reflect_queued"),
                    ttft_ms=ares.get("ttft_ms"),
                    gen_ms=ares.get("gen_ms"),
                    tok_s=ares.get("tok_s"),
                    tokens=autonomy_toks,
                )
                return {
                    "text": ares["line"],
                    "direct_ja": ares["line"],
                    "request_ms": request_ms, "reply_ms": reply_ms,
                    "en": "",
                    "thought": "",
                    "ttft_ms": ares["ttft_ms"],
                    "gen_ms": ares["gen_ms"],
                    "tokens": autonomy_toks,
                    "tok_s": ares["tok_s"],
                    "tok_s_src": "autonomy",
                    "surprise": None,
                    "brain": brain,
                    "standin": standin,
                    "regen": False,
                    "beep": None,
                    "simmer_level": self.simmer.level,
                    "simmer_cands": 1,
                    "pause_ms": ares["pause_ms"],
                    "sfx_cue": ares["sfx_cue"],
                    "emotion": ares["emotion"],
                }
            self.log("autonomy_fallback", who=k, err=self.autonomy.last_error)
        recent_en = [t for _, t in self.en_lines]
        regen = False
        beep = self.pick_beep_word(k, extra)  # このターンのピー音の言葉（訳しに渡す。作り直しでも同じ）
        for attempt in range(self.a.retries + 1):
            brain, standin = self.brain_for(k)
            is_quark = getattr(brain, "is_quark", lambda: False)()
            plan = self.simmer.plan_for(k, is_quark=is_quark, attempt=attempt)
            if is_quark:
                self.chronicle.ensure_warmup(brain.url, brain.model, should_stop=self.stop.stopped, gate=brain.gate)
                system, user = self.prompt_for_quark(k, topic)
                user = hook + user
                if plan["think"]:
                    system += " Think in 1 short sentence first."
                if attempt == 0:
                    long_hit = self._try_quark_long_context(k, brain, user, recent_en, standin, beep, plan["level"])
                    if long_hit is not None:
                        return long_hit
            else:
                system, user = self.prompt_for(k, role, topic, extra, beep)
                user = hook + user
            is_vis_gemma = getattr(brain, "is_vision_gemma", lambda: False)()
            user_payload: str | list[dict] = user
            if k == "robo" and is_vis_gemma:
                # E4B (:8082) は完全ステートレス: 過去の自分の発言履歴を積まず、直前の Mac の1文＋5幕の芸ビート＋今の5画面を渡す
                last_mac = next((t for kk, t in reversed(self.en_lines) if kk == "maru3"), "")
                vis_beat = (
                    f"{self._active_beat.en_director_note}\n"
                    if (self._active_beat is not None and self.edgy_on() and mm.mastery_on(self.work) and self._active_beat.en_director_note)
                    else ""
                )
                vis_scoop = (
                    f"{self._active_dig.vision_note}\n"
                    if (self._active_dig is not None and self.edgy_on() and rd.repo_dig_on(self.work) and self._active_dig.vision_note)
                    else ""
                )
                vis_role = (ROLE_HINT_EN.get(role, "") if role else "") + (
                    EDGY_ROLE_EN.get(LC_EDGY_ROLE.get(role or "", role or ""), "") if self.edgy_on() else ""
                )
                stateless_user = (
                    (f"Mac just said: {last_mac}\n" if last_mac else "")
                    + vis_beat
                    + vis_scoop
                    + "React to what you actually see on the live canvas right now with a vivid comparison "
                    + "(never recite raw code identifiers!) in ONE punchy spoken English sentence (under 18 words)."
                )
                system = (
                    persona_en(k)
                    + " " + vis_role
                    + "You are directly seeing the live coding canvas (FULL view + 4 zoomed quadrants). "
                    + "Turn concrete visual shapes or fumbles on screen into a sharp Osaka manzai gag that hooks a newcomer in 3 seconds. "
                    + "Do not repeat old metaphors or previous lines. Plain English only, no markdown, no quotes."
                    + DUO_REFERENCE_EN
                )
                user_payload = _live_canvas_multimodal_content(self.work, hook + stateless_user)
            t_call = time.monotonic()
            toks_fn = getattr(brain, "line_max_tokens", None)
            temp_fn = getattr(brain, "line_temperature", None)
            base_toks = toks_fn(self.a.max_tokens) if callable(toks_fn) else self.a.max_tokens
            call_toks = max(base_toks, plan["max_tokens"]) if plan["think"] else base_toks
            call_temp = temp_fn(self.a.temperature) if callable(temp_fn) else self.a.temperature
            call_pp = self.a.presence_penalty
            if is_quark:
                call_temp = min(0.95, max(call_temp, 0.75) + 0.08 * attempt)
                call_pp = max(call_pp, 0.6)

            # PC 中火・強火: slot 0 と slot 3 だけを使って複数ボケ候補を出し、slot 1 (256K全記憶) と slot 2 (コード全文) の KV キャッシュを守る
            request_ms = now_ms()
            n_cands = plan["candidates"] if is_quark else 1
            quark_slots = (0, 3)
            valid_cands: list[tuple[dict, str]] = []
            last_raw_r: dict | None = None
            had_think_empty = False
            can_slow_standin = (not standin) and (OTHER[k] in self.brains) and (OTHER[k] not in self.down)
            ttft_to = STANDIN_TTFT_TIMEOUT_S if can_slow_standin else None
            try:
                for ci in range(n_cands):
                    c_temp = min(0.95, call_temp + 0.07 * ci)
                    c_slot = quark_slots[ci % len(quark_slots)] if is_quark else None
                    try:
                        cr = self._call_brain_chat(
                            brain, system, user_payload, max_tokens=call_toks, temperature=c_temp,
                            presence_penalty=call_pp, enable_thinking=False if is_vis_gemma else plan["think"],
                            reasoning_effort=plan["effort"], id_slot=c_slot,
                            ttft_timeout=ttft_to,
                        )
                    except SlowTtftError as slow_e:
                        wait_ms = getattr(slow_e, "wait_ms", 0) or int((time.monotonic() - t_call) * 1000)
                        alt_k = OTHER[k]
                        alt_brain = self.brains[alt_k]
                        self.log("standin_slow", who=k, fallback=alt_k, wait_ms=wait_ms,
                                 machine=brain.label, fallback_machine=alt_brain.label)
                        alt_vis_gemma = getattr(alt_brain, "is_vision_gemma", lambda: False)()
                        alt_is_quark = getattr(alt_brain, "is_quark", lambda: False)()
                        alt_toks_fn = getattr(alt_brain, "line_max_tokens", None)
                        alt_toks = alt_toks_fn(call_toks) if callable(alt_toks_fn) else call_toks
                        alt_slot = quark_slots[ci % len(quark_slots)] if alt_is_quark else None
                        try:
                            cr = self._call_brain_chat(
                                alt_brain, system, user_payload, max_tokens=alt_toks, temperature=c_temp,
                                presence_penalty=call_pp, enable_thinking=False if alt_vis_gemma else plan["think"],
                                reasoning_effort=plan["effort"], id_slot=alt_slot,
                            )
                        except LlmError as alt_e:
                            err_s = str(alt_e)[:120]
                            self.log("llm_error", who=alt_k, machine=alt_brain.label, err=err_s, standin_for=k)
                            self.mark_down(alt_k, error=err_s)
                            if valid_cands:
                                break
                            return None
                        brain = alt_brain
                        standin = True
                        ttft_to = None
                    except LlmError as inner_e:
                        if plan["think"] and "no content" in str(inner_e):
                            had_think_empty = True
                            continue
                        if valid_cands:
                            break
                        raise
                    last_raw_r = cr
                    raw_en = mm.trim_en_self_explanation(cr["text"]) if mm.mastery_on(self.work) else cr["text"]
                    cand_en = guard.clean_en(raw_en, max_chars=140)
                    if cand_en and cand_en not in recent_en and not (self.en_lines and cand_en == self.en_lines[-1][1]):
                        if not any(cand_en == prev_c for _, prev_c in valid_cands):
                            valid_cands.append((cr, cand_en))
                    if standin:
                        break
            except LlmError as e:
                err_s = str(e)[:120]
                self.log("llm_error", who=k, machine=brain.label, err=err_s)
                if not standin:
                    self.mark_down(k, error=err_s)
                self.announce_timeout(k, role if role in ("boke", "tsukkomi") else "line",
                                      topic, min_elapsed=time.monotonic() - t_call, error=err_s)
                if not standin:
                    if self._hold_needed()[0]:
                        return None
                    if OTHER[k] in self.down:
                        return None
                    continue
                return None

            self.clear_wait(k)
            if valid_cands:
                chosen_r, chosen_en = self._pick_best_quark_candidate(valid_cands, user, plan["mac_judge"])
                return {**chosen_r, "en": chosen_en, "brain": brain, "standin": standin,
                        "regen": regen, "beep": beep, "simmer_level": plan["level"],
                        "request_ms": request_ms, "reply_ms": now_ms(), "simmer_cands": len(valid_cands)}
            if had_think_empty and last_raw_r is None:
                self.log("reject", who=k, why="think_budget_exhausted", text="", attempt=attempt)
                regen = True
                continue
            r = last_raw_r or {"text": ""}
            en = guard.clean_en(r["text"], max_chars=140)
            why = "repeat" if en else "en_empty"
            self.log("reject", who=k, why=why, text=en or r["text"][:80], attempt=attempt)
            regen = True
            continue
        return None

    def gen_with_filler(self, k: str, role: str | None, topic: str, extra="") -> dict | None:
        """生成が長引いたら司会が実測の経過時間で場をつなぐ（1回まで）。"""
        box: dict = {}
        th = threading.Thread(target=lambda: box.setdefault("r", self.gen_line(k, role, topic, extra)), daemon=True)
        t0 = time.monotonic()
        th.start()
        th.join(self.a.filler_after)
        news = getattr(self, "_sheep_news", None)
        covered = False
        if news is not None and news.ready is not None and th.is_alive():
            # A final ACK may land after the six-second check, while the same
            # generation is still pending. Never postpone an ordinary MC cue.
            if self.a.no_mc or cp.coop_on(self.work):
                covered = news.during_wait(th)
            else:
                covered = news.offer(th.is_alive)
        # ライブコンビ漫才コーディング中は「考え中・N秒」も言わない（P 12/5 20:09 / 20:19）
        if not covered and th.is_alive() and not self.a.no_mc and not cp.coop_on(self.work):
            self.say_mc(mc.thinking_filler(k, int((time.monotonic() - t0) * 1000)), topic)
        th.join()
        return box.get("r")

    def _accept_ja(self, k: str, ja: str) -> tuple[str | None, str | None]:
        """訳した関西弁を見張りに通す。通れば (text, None)、ダメなら (None, why)。英字だけなら消して再判定。"""
        recent = [t for _, t in self.lines]
        prev_other = next((t for kk, t in reversed(self.lines) if kk != k), None)
        if not guard.valid_unicode_text(ja or ""):
            return None, "unicode_corruption"
        cleaned_in = mm.trim_self_explanation(ja or "") if mm.mastery_on(self.work) else (ja or "")
        text = guard.clean_line(cleaned_in, self.a.max_chars)
        if not text:
            return None, "ja_empty"
        why = guard.reject_reason(text, recent, prev_other, who=k, allow_mix=self.lang_mix_on())
        if not why and guard.beep_count(text) >= 2:
            why = "beep_multi"
        if why == "latin":
            fixed = guard.strip_latin(text)
            why2 = guard.reject_reason(fixed, recent, prev_other, who=k)
            self.log("latin_strip", who=k, before=text, after=fixed, ok=why2 is None)
            if why2 is None:
                return fixed, None
            return None, why
        if not why and mm.mastery_on(self.work):
            same_sp = [t for kk, t in self.lines if kk == k]
            cur_stage = self._active_beat.stage if self._active_beat is not None else ""
            why = mm.gei_quality_reason(
                text, prev_other, self._active_role, same_sp, stage=cur_stage, allow_mix=self.lang_mix_on()
            )
        if why:
            return None, why
        return text, None

    def _collect_measured_facts(self) -> tuple[list[float], int]:
        """Collect real program-measured numbers currently shown to the comedians for factcheck."""
        import math

        vals: set[float] = set()
        ts_sec = int(time.time())

        def _add(v) -> None:
            if isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v):
                vals.add(round(float(v), 2))

        if isinstance(self.round, int) and self.round > 0:
            _add(self.round)

        for k in KEYS:
            m = self.meas.get(k) or {}
            if m.get("ok"):
                _add(m.get("tok_s"))
                _add(m.get("tokens"))
                for ms_key in ("ttft_ms", "gen_ms"):
                    mv = m.get(ms_key)
                    if isinstance(mv, (int, float)) and mv > 0:
                        _add(mv)
                        _add(mv / 1000.0)
            rec = self.recent.get(k) or []
            if rec:
                last = rec[-1]
                _add(last.get("tok_s"))
                ttft = last.get("ttft_ms")
                if isinstance(ttft, (int, float)) and ttft > 0:
                    _add(ttft)
                    _add(ttft / 1000.0)
            spec = getattr(self.brains.get(k), "cb_spec", "") or ""
            for tok in re.findall(r"\b\d+(?:\.\d+)?\b", spec):
                try:
                    _add(float(tok))
                except ValueError:
                    pass

        try:
            cp_state = self.work / "coop_build" / "state.json"
            if cp_state.is_file():
                d = json.loads(cp_state.read_text(encoding="utf-8"))
                piece = d.get("piece") or {}
                code_lines = len((piece.get("code") or "").splitlines())
                _add(code_lines)
                _add(piece.get("turn"))
                _add(piece.get("line_target"))
                if piece.get("shapes") is not None:
                    _add(piece.get("shapes"))
        except Exception:
            pass

        if rd.repo_dig_on(self.work):
            for fv in self.repo_dig.measured_facts(self.round):
                _add(fv)

        return sorted(vals), ts_sec

    def _autonomy_reject_fallback(self, k: str, role: str | None, topic: str, extra, why: str | None):
        """T-44 (2026-12-17): 自律（cassette-mcp）の行が訳しの関門で落ちた（主に repeat）とき、その番を空けずに
        いつもの直の生成（自律を1回飛ばす）→訳し→関門で埋める。前は line_failed で約6秒ぶん無音になっていた。
        止めるには <work>/autonomy_reject_fallback.off（自動ロールバックもこれを置く）。→ (r, text, en_beep) / None"""
        if (self.work / "autonomy_reject_fallback.off").exists():
            return None
        t0 = time.monotonic()
        self._skip_autonomy_once = True
        try:
            r2 = self.gen_line(k, role, topic, extra)
        except Exception as e:  # noqa: BLE001  落ちても今まで通り line_failed にするだけ
            self.log("autonomy_reject_fallback", who=k, ok=False, why=why, err=str(e)[:120],
                     ms=int((time.monotonic() - t0) * 1000))
            return None
        finally:
            self._skip_autonomy_once = False
        if not r2 or not r2.get("en") or r2.get("direct_ja"):
            self.log("autonomy_reject_fallback", who=k, ok=False, why=why, stage="gen",
                     ms=int((time.monotonic() - t0) * 1000))
            return None
        prev_en = next((t for kk, t in reversed(self.en_lines) if kk != k), None)
        ja, mapped = self._ja_pack(r2["en"], k, prev_en, r2.get("beep"))
        text, why2 = self._accept_ja(k, ja)
        self.log("autonomy_reject_fallback", who=k, ok=text is not None, why=why, why2=why2,
                 machine=getattr(r2.get("brain"), "label", ""), standin=bool(r2.get("standin")),
                 ms=int((time.monotonic() - t0) * 1000))
        if text is None:
            return None
        return r2, text, mapped or ""

    def air_llm(self, k: str, role: str | None, topic: str, extra="") -> bool:
        self.beat()
        r = self.gen_with_filler(k, role, topic, extra)
        if not r:
            return False
        brain = r["brain"]
        credit = f"{brain.model} {brain.label}" + (" 代役" if r["standin"] else "")
        # 関西弁への訳しを待ち（_pace）と重ねる。訳に落ちたら同じ英語でもう一度、それでもダメなら行を落とす。
        prev_en = next((t for kk, t in reversed(self.en_lines) if kk != k), None)
        ja_box: dict = {}
        direct_ja = str(r.get("direct_ja") or "").strip()
        def _pack():
            if direct_ja:
                ja_box["ja"] = direct_ja
                ja_box["en_beep"] = ""
                if (self.en_on() or self.night_english_on()) and not r.get("en"):
                    ja_box["en_direct"] = self._translate_mc_en(direct_ja)
                ja_box["done_at"] = time.monotonic()
                return
            ja, mapped = self._ja_pack(r["en"], k, prev_en, r.get("beep"))
            ja_box["ja"] = ja
            ja_box["en_beep"] = mapped
            ja_box["done_at"] = time.monotonic()
        self.expire_stale_seqs()
        # 既に返事が来ている完了済み seq を先に掃除して、純粋な未放送キュー残数を測る
        poll_fn = getattr(self.spool, "poll_acks", None)
        if callable(poll_fn):
            poll_fn()
        self.last_seq = [s for s in self.last_seq if not self._terminal(s)]
        q_before_pace = len(self.last_seq)
        t_pace_start = time.monotonic()
        ja_th = threading.Thread(target=_pack, daemon=True)
        ja_th.start()
        day = (not self.stop.paused() and not self.stop.stopped() and self.lag_fix_on()
               and not self.night_sleep_on() and not r["standin"])
        lead = self._pace(supply=day and q_before_pace > self.a.ahead and self.simmer.supply_relief())
        ja_th.join(self.a.en_timeout + 1.0)
        t_ready = max(t_pace_start, float(ja_box.get("done_at") or t_pace_start))
        idle_wait_ms = max(0, int((time.monotonic() - t_ready) * 1000))
        backlog = self._air_backlog(idle_wait_ms)
        sim = self.simmer.observe_turn(idle_wait_ms, q_before_pace, self.a.ahead, backlog=backlog)
        if backlog:
            sim["backlog"] = True
        if sim["changed"]:
            self.log("simmer", **sim)
            rsn_ja = {
                "high_slack_step_up": "余裕あり・一段アップ",
                "zero_queue_drop": "待ちゼロ検知・即とろ火",
                "low_slack_step_down": "余裕減少・一段ダウン",
            }.get(str(sim.get("reason") or ""), "自動調整")
            self._note_mc_action(f"火加減を『{sim.get('label', '')}』へ変更", rsn_ja)
        text, why = self._accept_ja(k, ja_box.get("ja", ""))
        en_beep = ja_box.get("en_beep", "") or ""
        if text is None:
            self.log("reject", who=k, why=why or "ja_empty", text=ja_box.get("ja", ""), attempt=0, stage="ja")
            fb = self._autonomy_reject_fallback(k, role, topic, extra, why) if direct_ja else None
            if direct_ja and fb is None:
                return False
            if fb is not None:
                # T-44: 自律（cassette-mcp）の行が落ちたら、待たせず PC の直の生成＋訳しで同じ番を埋める
                r, text, en_beep = fb
                brain = r["brain"]
                credit = f"{brain.model} {brain.label}" + (" 代役" if r["standin"] else "")
            else:
                retry_map = {
                    "kanji_reading_drop": " Avoid rare or isolated kanji compounds whose reading drops in TTS — rewrite using everyday spoken words or hiragana!",
                    "cliche_ending": " Avoid repeating the same sentence-ending catchphrase you just used; vary your Osaka ending!",
                    "generic_tsukkomi": " Do not use a bare なんでやねん alone — name the concrete object or claim from your partner's line (e.g. 〇〇ちゃうねん！ / 何が〇〇やねん！)!",
                    "lukewarm_tsukkomi": " Do not give a polite textbook compliment — cut sharply with a vivid comparison that fits the line!",
                    "boke_role_blur": " You are the BOKE right now — never end with なんでやねん or おかしいやろ! State your absurd claim with proud deadpan Osaka conviction (e.g. 〜やで！ / 〜がプロの流儀やがな！)!",
                }
                retry_hint = retry_map.get(why or "", "")
                again, en_beep = self._ja_pack(r["en"], k, prev_en, r.get("beep"), extra_ja_hint=retry_hint)
                text, why = self._accept_ja(k, again)
                if text is None:
                    self.log("reject", who=k, why=why or "ja_empty", text=again, attempt=1, stage="ja")
                    return False
        pause_ms = int(r.get("pause_ms") or 0)
        overlap_ms = 0
        if pause_ms > 0 and not self.stop.stopped():
            # Count time already spent awaiting translation against the requested
            # pause only if the previous line is known to have run out. No change
            # to the mixer's gap, queue order, translation, or the generated text.
            if (day and not backlog and r.get("tok_s_src") == "autonomy" and self.simmer.supply_relief()
                    and not (self._active_pulse_sync and self._active_pulse_sync.active)
                    and all(self._terminal(q) == "aired" for q in self.last_seq)):
                self.spool.poll_acks()
                ack = self.spool.acks.get(self.spool._last_seq, {})
                if ack.get("status") == "aired" and ack.get("aired_ts_ms") and ack.get("dur_ms"):
                    over = now_ms() - ack["aired_ts_ms"] - ack["dur_ms"]
                    spent = int(1000 * (t_ready - t_pace_start))
                    overlap_ms = max(0, min(pause_ms, spent, over))
            if pause_ms > overlap_ms:
                time.sleep(min(2.0, (pause_ms - overlap_ms) / 1000.0))
        en_final = r.get("en") or ja_box.get("en_direct") or ""
        r = {**r, "text": text, "en": en_final, "en_beep": en_beep}
        rec = self.recent[k]
        rec.append({"tok_s": r.get("tok_s"), "ttft_ms": r.get("ttft_ms"), "surprise": r.get("surprise"),
                    "regen": 1.0 if r.get("regen") else 0.0})
        del rec[:-10]
        vo = {}
        if self.voice_map_on():
            if self.voice.mode == "ema":
                self.voice.observe_line(k, rec[-1])
            vo = self.voice.fields(k)
        spool_extra = dict(vo)
        mix = self.note_lang(brain.label, r["text"], src_en=str(r.get("en") or ""))
        if mix and self.lang_mix_on():
            spool_extra.update(mix)  # M1 が銅鑼とパンダを出す位置（字幕の何割目か）
        if (self.en_on() or self.night_english_on()) and r.get("en"):
            spool_extra["en"] = r["en"]
            if r.get("en_beep"):
                spool_extra["en_beep"] = r["en_beep"]
        if not r["standin"]:
            # C.B. 用: この芸人自身のマシン・モデル・実測の速さ（代役の行は相方のマシンなので付けない）
            spool_extra.update(model=brain.cb_model, spec=brain.cb_spec, machine=brain.label)
            if r.get("tok_s"):
                spool_extra["tok_s"] = round(float(r["tok_s"]), 1)
            if isinstance(r.get("ttft_ms"), (int, float)) and r["ttft_ms"] > 0:
                spool_extra["ttft_ms"] = int(r["ttft_ms"])
        facts, facts_ts = self._collect_measured_facts()
        if facts:
            spool_extra["facts"] = facts
            spool_extra["facts_ts"] = facts_ts
        em_val = str(r.get("emotion") or "").strip().lower()[:32]
        sfx_val = str(r.get("sfx_cue") or "").strip().lower()[:24]
        if self._active_dig is not None and self.edgy_on() and rd.repo_sfx_on(self.work):
            dig_em, dig_sfx = rd.refine_aired_sfx_and_emotion(
                r["text"],
                self._active_dig.emotion,
                self._active_dig.sfx_cue,
                work=self.work,
                is_beep=(guard.beep_count(r["text"]) > 0),
            )
            if not em_val and dig_em:
                em_val = dig_em
            if (not sfx_val or sfx_val == "none") and dig_sfx and dig_sfx != "none":
                sfx_val = dig_sfx
        if em_val:
            spool_extra["emotion"] = em_val
        if sfx_val and sfx_val != "none":
            spool_extra["sfx_cue"] = sfx_val
        if self._active_beat is not None and mm.mastery_on(self.work):
            bp = self._active_beat
            prev_p_ja = next((t for kk, t in reversed(self.lines) if kk != k), "")
            refined_gap = mm.refine_ja_timing_gap(SPEAKER[k], r["text"], bp.gap_ms, prev_p_ja)
            if self._active_pulse_sync is not None and self._active_pulse_sync.active and rd.visual_sync_on(self.work):
                prev_end_ms = self._estimate_prev_air_end_ms()
                if self._active_dig is not None and self._active_dig.kind in (
                    "entertainer_completion_fanfare",
                    "entertainer_completion_ovation",
                ):
                    refined_gap = mm.align_unveil_ovation_gap(
                        is_fanfare_step=(self._active_dig.kind == "entertainer_completion_fanfare"),
                        ja_text=r["text"],
                        refined_gap_ms=refined_gap,
                        tendon_rate=bp.tendon_rate,
                        pulse_sync=self._active_pulse_sync,
                        prev_air_end_ms=prev_end_ms,
                    )
                elif self._active_dig is not None and self._active_dig.kind in (
                    "entertainer_arena_climax_roar",
                    "entertainer_arena_climax_counter",
                ):
                    refined_gap = mm.align_arena_climax_gap(
                        is_roar_step=(self._active_dig.kind == "entertainer_arena_climax_roar"),
                        is_ko=(self._active_dig.sfx_cue == "slap" or self._active_dig.kind == "entertainer_arena_climax_roar"),
                        ja_text=r["text"],
                        refined_gap_ms=refined_gap,
                        pulse_sync=self._active_pulse_sync,
                        prev_air_end_ms=prev_end_ms,
                    )
                elif self._active_dig is not None and self._active_dig.kind in (
                    "entertainer_comment_pulse_chime",
                    "entertainer_comment_pulse_laugh",
                ):
                    refined_gap = mm.align_comment_intrusion_gap(
                        is_chime_step=(self._active_dig.kind == "entertainer_comment_pulse_chime"),
                        ja_text=r["text"],
                        refined_gap_ms=refined_gap,
                        pulse_sync=self._active_pulse_sync,
                        prev_air_end_ms=prev_end_ms,
                    )
                elif self._active_dig is not None and self._active_dig.kind in (
                    "entertainer_fumble_pulse_freeze",
                    "entertainer_fumble_pulse_slap",
                ):
                    refined_gap = mm.align_fumble_rescue_gap(
                        is_freeze_step=(self._active_dig.kind == "entertainer_fumble_pulse_freeze"),
                        ja_text=r["text"],
                        refined_gap_ms=refined_gap,
                        pulse_sync=self._active_pulse_sync,
                        prev_air_end_ms=prev_end_ms,
                    )
                else:
                    refined_gap = mm.align_gap_to_visual_pulse(
                        speaker=SPEAKER[k],
                        role=role,
                        stage=bp.stage,
                        ja_text=r["text"],
                        refined_gap_ms=refined_gap,
                        tendon_rate=bp.tendon_rate,
                        pulse_sync=self._active_pulse_sync,
                        prev_air_end_ms=prev_end_ms,
                    )
            spool_extra["gap_ms"] = refined_gap
            if abs(bp.tendon_rate - 1.0) >= 0.02:
                spool_extra["tendon_rate"] = round(bp.tendon_rate, 3)
            if bp.aizuchi_cue in mm.SAFE_AIZUCHI_WHITELIST:
                spool_extra["aizuchi"] = bp.aizuchi_cue
            if bp.nori_tsukkomi:
                self._round_nori_used = True
        if self.night_sleep_on():
            r["text"] = mm.soften_night_sleep_ja_text(r["text"])
            for _drop_key in ("sfx_cue", "zh_start", "zh_end", "leak_lang", "aizuchi", "tendon_rate"):
                spool_extra.pop(_drop_key, None)
            if self.night_english_on() and not spool_extra.get("en"):
                spool_extra["en"] = self._translate_mc_en(r["text"]) or mm.night_mc_fallback_en(r["text"])
            if spool_extra.get("en"):
                spool_extra["en"] = mm.soften_night_sleep_en_text(str(spool_extra["en"]))
            spool_extra["emotion"] = "sleepy"
            spool_extra["gap_ms"] = max(880, int(spool_extra.get("gap_ms") or 0))
            vo = {
                "voice_rate": 0.80,
                "voice_hz_scale": 0.955,
                "voice_breath_scale": 1.25,
            }
            spool_extra.update(vo)
        lab = getattr(self, "drama", None)
        cue = lab.cue() if lab else None
        if cue and cue["arm"] == "CUE" and not self.night_sleep_on():
            # Leave room for a change of subject, answer a shared motif quickly.
            spool_extra["gap_ms"] = {"TURN": 280, "PICK UP": 130, "ECHO": 0}[cue["move"]]
        self._add_persian(k, r["text"], spool_extra)
        seq = self.spool.write(self.round, SPEAKER[k], r["text"], "llm", credit, topic, k, spool_extra)
        if seq is None:
            self.log("unicode_reject", stage="spool", speaker=SPEAKER[k])
            return False
        self.seq_meta[seq] = (time.monotonic(), self.round)
        self.last_seq.append(seq)
        self.inflight[seq] = (k, role, r["text"])
        st = self._stat(k)
        st["ttft"].append(r["ttft_ms"])
        if r["tok_s"]:
            st["tps"].append(r["tok_s"])
        st["seqs"].append(seq)
        self.log("line", seq=seq, who=k, machine=brain.label, standin=r["standin"], text=r["text"],
                 en=r.get("en", ""), en_beep=r.get("en_beep", ""), ttft_ms=r["ttft_ms"], gen_ms=r["gen_ms"], tok_s=r["tok_s"],
                 tok_s_src=r.get("tok_s_src", ""), surprise=r.get("surprise"), regen=r.get("regen", False),
                 request_ms=r.get("request_ms"), reply_ms=r.get("reply_ms"), day=day,
                 simmer=r.get("simmer_level", 0), overlap_ms=overlap_ms, lead_used=lead, **vo)
        if getattr(self, "drama", None):
            self.drama.queue(seq, k, r["text"])
        self.lines.append((k, r["text"]))
        en_line = r.get("en") or ""
        self.en_lines.append((k, en_line))
        if en_line and len(self.en_lines) % 3 == 0:
            self.chronicle.append_dialogue(SPEAKER[k], en_line)
        if en_line and cp.coop_on(self.work):
            cp.write_duo_chatter(self.work, SPEAKER[k], en_line)
            if k == "maru3" and cp.active_coder(self.work) == "robo":
                cp.write_mac_chatter(self.work, en_line)
        return True

    def round_voice(self, topic: str) -> None:
        """per_round: 司会の測定と直近の意外さ・作り直し率から、このラウンドの声を1回だけ決める。"""
        if not self.voice_map_on() or self.voice.mode != "per_round":
            return
        notes = []
        for k in KEYS:
            m = self.meas.get(k) or {}
            rec = self.recent[k]
            sur = [x["surprise"] for x in rec if isinstance(x.get("surprise"), (int, float))]
            metrics = {
                "tok_s": m.get("tok_s") if m.get("ok") else None,
                "ttft_ms": m.get("ttft_ms") if m.get("ok") else None,
                "surprise": sum(sur) / len(sur) if sur else None,
                "regen": sum(x["regen"] for x in rec) / len(rec) if rec else None,
            }
            v = self.voice.start_round(k, metrics)
            self.log("voice_round", who=k, metrics=metrics, **self.voice.fields(k))
            # P 12/5 20:10: 声の高さを tok/s に連動させる仕組みは止める。司会も声の調子を言わない。
        # (notes / voice_round_note は呼ばない)

    def reap_drops(self) -> list[tuple[str, str | None]]:
        """M1 側が落とした（禁止語・ファクトチェック・TTS拒否）行を見つけて、会話の記録から消す。
        戻り値は作り直す番 (key, role) の並び。"""
        self.spool.poll_acks()
        if getattr(self, "drama", None):
            self.drama.poll(self.spool.acks)
        redo = []
        for seq in list(self.inflight):
            st = (self.spool.acks.get(seq) or {}).get("status")
            if st in ("aired", "skipped"):
                self.inflight.pop(seq)
                self.seq_meta.pop(seq, None)
            elif st == "dropped":
                k, role, text = self.inflight.pop(seq)
                self.seq_meta.pop(seq, None)
                kept_lines, kept_en = [], []
                dropped = False
                for (kk, t), (ek, et) in zip(self.lines, self.en_lines):
                    if not dropped and kk == k and t == text:
                        dropped = True
                        continue
                    kept_lines.append((kk, t))
                    kept_en.append((ek, et))
                if not dropped:
                    kept_lines = [(kk, t) for kk, t in self.lines if not (kk == k and t == text)]
                    kept_en = list(self.en_lines)
                self.lines, self.en_lines = kept_lines, kept_en
                self.log("dropped", seq=seq, who=k, text=text,
                         reason=(self.spool.acks.get(seq) or {}).get("reason", ""))
                redo.append((k, role))
        return redo

    def _stat(self, k: str) -> dict:
        return self.round_stats.setdefault(k, {"ttft": [], "tps": [], "seqs": []})

    def _say_round_wrap(self, topic: str) -> None:
        for line in mc.round_wrap_lines(self.round, self._wrap_stats()):
            if self.stop.stopped():
                break
            self.say_mc(line, topic)

    def _wrap_stats(self) -> dict:
        out: dict = {}
        for k in KEYS:
            s = self.round_stats.get(k)
            if not s:
                continue
            out[k] = {
                "ttft_ms": sum(s["ttft"]) / len(s["ttft"]) if s["ttft"] else None,
                "tok_s": sum(s["tps"]) / len(s["tps"]) if s["tps"] else None,
            }
        # 間 = 次の行の放送開始 - 前の行の放送終わり（aired の実測から）
        self.spool.poll_acks()
        aired = sorted(
            (a["aired_ts_ms"], a.get("dur_ms", 0))
            for seq in [q for s in self.round_stats.values() for q in s["seqs"]]
            if (a := self.spool.acks.get(seq)) and a.get("status") == "aired" and a.get("aired_ts_ms")
        )
        gaps = [b[0] - (a[0] + a[1]) for a, b in zip(aired, aired[1:]) if a[1] > 0]
        gaps = [g for g in gaps if 0 <= g < 60_000]
        if gaps:
            out["gap_ms"] = sum(gaps) / len(gaps)
        return out

    # -- opening: measure, MC reads numbers, LLMs decide
    def opening(self) -> dict:
        self.round = 0
        self.say_mc(mc.opening_intro())
        meas = self.measure()
        self.say_mc(mc.opening_measure_intro())
        for k in KEYS:
            self.say_mc(mc.measure_line(k, meas.get(k)))
        self.say_mc(mc.opening_handoff())
        topic = "コンビ名と、どっちがボケでどっちがツッコミか"

        def ctx(k: str) -> str:
            # 司会が測った数字を、どっちの数字か名指しで（あんた＝/相方＝）
            return mc.measurements_context(meas, k)

        for i in range(self.a.decide_lines):
            k = KEYS[i % 2]
            self.air_llm(k, None, topic,
                         extra=lambda kk: ctx(kk) + "\nこの数字も参考に、相方とコンビ名と分担を話し合って。")
        decisions = {}
        for k in KEYS:
            decisions[k] = self.ask_decision(k, ctx(k))
        combo = resolve_decision(decisions["robo"], decisions["maru3"], meas)
        combo.update(
            decided_at_ms=now_ms(),
            measurements=meas,
            measured_by="着替えぬくみ（司会）",
            proposals={k: decisions[k] for k in KEYS},
            transcript=[{"who": k, "text": t} for k, t in self.lines],
            robo={"name": mc.CHAR["robo"], "tag": mc.TAG["robo"], "pronoun": mc.PRONOUN["robo"], "drawn_as": "ロボアンカ",
                  "machine": "PC", "url": self.brains["robo"].url, "model": self.brains["robo"].model},
            maru3={"name": mc.CHAR["maru3"], "tag": mc.TAG["maru3"], "pronoun": mc.PRONOUN["maru3"], "drawn_as": "丸三つぬくみ",
                   "machine": "Mac", "url": self.brains["maru3"].url, "model": self.brains["maru3"].model},
            boke_name=mc.CHAR[combo["boke"]], tsukkomi_name=mc.CHAR[combo["tsukkomi"]],
        )
        save_combo(self.work, combo)
        self.log("combo", combo={k: combo[k] for k in ("combo_name", "boke", "tsukkomi", "decided_by")})
        self.say_mc(mc.combo_announce(combo), kind="llm")  # コンビ名はLLM由来なので kind=llm（禁止語に当たったら NICE_BOAT）
        return combo

    def ask_decision(self, k: str, ctx: str) -> dict | None:
        q = (
            f"{ctx}\n\nここまでの話し合い:\n{self.transcript(12)}\n\n"
            "話し合いの結論を、次のJSONだけで答えて。説明は不要。\n"
            + json.dumps({"combo_name": "コンビ名", "boke": f"{SPEAKER['robo']} か {SPEAKER['maru3']}",
                          "tsukkomi": f"{SPEAKER['robo']} か {SPEAKER['maru3']}"}, ensure_ascii=False)
        )
        for attempt in range(2):
            brain, _ = self.brain_for(k)
            try:
                r = brain.chat(persona(k) + mc.identity_line(k, self.meas) + "質問にはJSONだけで答える。", q, max_tokens=120, temperature=0.3,
                               presence_penalty=0.0)
            except LlmError as e:
                self.log("decision_error", who=k, err=str(e)[:120], attempt=attempt)
                continue
            d = parse_decision(r["text"])
            self.log("decision", who=k, raw=r["text"][:200], parsed=d, attempt=attempt)
            if d:
                return d
        return None

    # -- roles per round
    def roles_for_round(self, combo: dict | None) -> tuple[str, str]:
        mode = self.a.role_mode
        if mode == "self_decide" and combo:
            return combo["boke"], combo["tsukkomi"]
        if mode == "rotate":
            b = KEYS[(self.round + (0 if self.a.boke == "robo" else 1)) % 2]
            return b, OTHER[b]
        if mode == "fixed":
            return self.a.boke, OTHER[self.a.boke]
        return fastest_ttft_tsukkomi(self.meas)

    def draw_topic(self) -> str:
        """固定リスト＋生成した在庫から、直近に出ていないお題を引く（履歴は <work> に保存）。出どころは self.topic_src。"""
        t, src, info = self.topic_pool.draw(now_ms())
        self.topic_src = src
        self.topics_used.append(t)
        self.log("topic_draw", topic=t, source=src, **info)
        return t

    # -- お題の在庫を増やす（ラウンドをふさがない: 別スレッド・時間切れ・失敗したら固定リストだけ）
    def _topic_brain(self) -> Brain | None:
        """お題を頼む台。既定は速い Mac（落ちていれば PC）。--topic-gen-machine で固定できる。"""
        order = {"mac": ["maru3"], "pc": ["robo"]}.get(self.a.topic_gen_machine, ["maru3", "robo"])
        for k in order:
            if k not in self.down:
                return self.brains[k]
        return None

    def maybe_grow_topics(self) -> bool:
        """在庫（まだ出てないお題）が少なければ、バックグラウンドで足す。ラウンドごとに最大1回。始めたら True。"""
        a = self.a
        if not a.topic_gen or (self.work / "manzai_topic_gen.off").exists():
            return False
        th = self._topic_gen_thread
        if th is not None and th.is_alive():
            return False
        if now_ms() < self._topic_gen_next_ms:
            return False
        if self.topic_pool.unused_stock() >= a.topic_gen_low:
            return False
        brain = self._topic_brain()
        if brain is None:
            return False
        th = threading.Thread(target=self.grow_topics, args=(brain,), daemon=True)
        self._topic_gen_thread = th
        th.start()
        return True

    def grow_topics(self, brain: Brain) -> int:
        """お題の一括生成を1回。形式（1行1個・長さ・文字・非JIS漢字・重複）だけ見て在庫に足す。
        禁止語は見ない（読み上げ行を kind=llm にして M1 の見張りに任せる）。"""
        a = self.a
        t0 = time.monotonic()
        added, why, err, got = 0, {}, "", 0
        try:
            b = copy.copy(brain)           # このスレッド用に、時間切れだけ短くした同じ台
            b.timeout = float(a.topic_gen_timeout)
            pool = self.topic_pool
            avoid = pool.recent_topics(24) + pool.sample_stock(16)
            system, user = tp.build_prompt(a.topic_gen_batch, random.sample(TOPICS, 8), avoid,
                                           tp.pick_hint())
            r = b.chat(system, user, max_tokens=max(160, a.topic_gen_batch * 24), temperature=1.0,
                       presence_penalty=0.6)
            topics, why = tp.parse_topics(r["text"], pool.known_keys())
            got = len(topics)
            added = pool.add_stock(topics, brain.label, now_ms())
        except LlmError as e:
            err = str(e)[:120]
        except Exception as e:  # noqa: BLE001  生成の失敗でループを止めない
            err = f"{type(e).__name__}: {e}"[:120]
        ms = int((time.monotonic() - t0) * 1000)
        # 失敗・空振りのあとはしばらく頼まない（落ちている台を毎ラウンド叩かない）
        self._topic_gen_next_ms = now_ms() + (0 if added else 180_000)
        self.log("topic_gen", added=added, parsed=got, rejected=why, machine=brain.label, ms=ms,
                 stock=self.topic_pool.stock_size(), unused=self.topic_pool.unused_stock(),
                 ok=not err, err=err)
        return added

    def livecoding_on(self) -> bool:
        """お題の漫才の代わりに、ライブコーディングの実況をする（絵を止めると従来のお題に戻る）。"""
        if getattr(self.a, "talk_mode", "topic") != "livecoding":
            return False
        return float(getattr(self.a, "selfportrait_every", 0) or 0) > 0 and not sp.off(self.work)

    def speak_pc_code_note(self, pc_note: str, topic: str) -> None:
        """PC がコード内に書いた // [PC]: ... コメントを Mac の翻訳経由で PC アバター＆声でそのまま喋らせる（PC への追加 LLM 負荷ゼロ）。"""
        if not pc_note or not self.spool:
            return
        try:
            prev = self.lines[-1][1] if self.lines else None
            ja = self.ja_for(pc_note, "robo", prev, None) if self.en_on() else pc_note
            ja = (ja or "").strip()
            if not ja:
                return
            mix = self.note_lang("PC", ja, src_en=pc_note) if self.lang_mix_on() else {}
            rb = self.brains["robo"]
            ex = {"en": pc_note, "machine": "PC", "model": rb.cb_model, "spec": rb.cb_spec}
            if mix.get("zh_start") is not None and mix.get("zh_end") is not None:
                ex["zh_start"], ex["zh_end"] = mix["zh_start"], mix["zh_end"]
                if mix.get("leak_lang"):
                    ex["leak_lang"] = mix["leak_lang"]
            self._add_persian("robo", ja, ex)
            seq = self.spool.write(self.round, SPEAKER["robo"], ja, "llm", "PC", topic, role="drawer", extra=ex)
            if seq is None:
                self.log("unicode_reject", stage="spool", speaker=SPEAKER["robo"])
                return
            self.last_seq.append(seq)
            self.lines.append(("robo", ja))
            self.en_lines.append(("robo", pc_note))
            self.log("line", seq=seq, who="robo", machine="PC", standin=False, source="pc_code_comment",
                     text=ja, en=pc_note)
        except Exception:
            self.en_lines.append(("robo", f"[PC silently wrote in a // code comment]: {pc_note}"))

    def lc_tick(self, topic: str) -> None:
        """行の合間に、絵のスレッドからの知らせを司会が読み、視聴者のお題がヒューズを通ったか確かめる。"""
        if cp.coop_on(self.work):
            cp.maybe_expire_showcase(self.work)
        names = {k: SPEAKER[k] for k in KEYS}
        for ev, d in self.board.pop_events():
            ticket = getattr(d.get("subject"), "gallery_ticket", None)
            if ev == "end" and ticket and not ticket.done.is_set():
                gallery.present(self, ticket, topic, _live_canvas_multimodal_content)
                self.chronicle.sync_retrospectives()
                continue
            if ev == "end":
                subj = d.get("subject")
                pc_note = (getattr(subj, "outcome", None) or {}).get("pc_code_note") if subj is not None else ""
                if pc_note:
                    self.speak_pc_code_note(pc_note, topic)
            if ev == "start":
                r = sp.mc_start(d["subject"], names)
            else:
                r = sp.mc_end(d, names)
            if not r:
                continue
            text, kind = r
            self.say_mc(text, topic, kind=kind)
            if ev == "end":
                subj = d.get("subject")
                retro = (getattr(subj, "outcome", None) or {}).get("retro") if subj is not None else None
                if isinstance(retro, dict) and retro.get("theme"):
                    self.chronicle.sync_retrospectives()
                    rsns = ", ".join(retro.get("fumble_reasons") or []) or "none"
                    ideas = " / ".join(retro.get("ideas") or []) or "none"
                    cue = (f"Post-mortem on '{retro['theme']}': {retro.get('turns', 0)} turns, "
                           f"{retro.get('code_lines', 0)} lines, fumbles={retro.get('fumble_count', 0)} ({rsns}), "
                           f"ideas saved: {ideas}. Roast the mistakes and tease the next piece!")
                    self.en_lines.append(("maru3", cue))
                    if self.mc_llm_on():
                        rev = self.mc_brain.review_piece(
                            title_ja=str((getattr(subj, "outcome", None) or {}).get("title_ja") or ""),
                            theme=str(retro.get("theme") or ""),
                            code_lines=int(retro.get("code_lines") or 0),
                            turns=int(retro.get("turns") or 0),
                            fumbles=int(retro.get("fumble_count") or 0),
                            summary_ja=str((getattr(subj, "outcome", None) or {}).get("summary_ja") or ""),
                            ideas=list(retro.get("ideas") or []),
                        )
                        if rev:
                            self.log("mc_llm", text=rev, **self.mc_brain.last_meta)
                            self.say_mc(rev, topic, kind="llm")
                        elif self.mc_brain.last_meta and not self.mc_brain.last_meta.get("ok"):
                            self.log("mc_llm_skip", **self.mc_brain.last_meta)
        keep = []
        for seq, t, t0 in self._viewer_pending:
            st = self._terminal(seq)
            if st == "aired":
                self._viewer_subjects.append(t)
                self.log("lc_viewer_subject", seq=seq, subject=t, ok=True)
            elif st or time.monotonic() - t0 > self.a.air_timeout:
                # dropped / skipped（ヒューズ・NICE_BOAT など）か返事なし → お題には使わない
                self.log("lc_viewer_subject", seq=seq, subject=t, ok=False, status=st or "timeout")
            else:
                keep.append((seq, t, t0))
        self._viewer_pending = keep
        keep = []
        for seq, t, t0 in self._order_pending:
            st = self._terminal(seq)
            if st == "aired":
                if t not in self._roulette_pool:
                    self._roulette_pool.append(t)
                self.log("lc_order", seq=seq, order=t, ok=True, pool=len(self._roulette_pool))
            elif st or time.monotonic() - t0 > self.a.air_timeout:
                self.log("lc_order", seq=seq, order=t, ok=False, status=st or "timeout")
            else:
                keep.append((seq, t, t0))
        self._order_pending = keep

    def _sum_take(self) -> list[int]:
        """足し算の枠が来たときに、たまった視聴者の目標を古い順に一つ渡す（渡したものは消える）。"""
        return [self._sum_pool.popleft()] if self._sum_pool else []

    def _roulette_take(self) -> list[str]:
        """ルーレットの枠が来たときに、たまった視聴者の注文を古い順に最大3つ渡す（渡したものは消える）。"""
        out = []
        while self._roulette_pool and len(out) < sp.ROULETTE_PICKS:
            out.append(self._roulette_pool.popleft())
        return out

    def _estimate_prev_air_end_ms(self) -> int:
        """直近のオンエア完了時刻 (`aired_ts_ms + dur_ms`) と先読みキュー内セリフ推定長から、
        この行の直前セリフが鳴り終わる予定エポック時刻 (ms) を推定する。"""
        try:
            self.spool.poll_acks()
        except Exception:
            return 0
        latest_end_ms = 0
        latest_seq = -1
        for seq, ack in (self.spool.acks or {}).items():
            if isinstance(ack, dict) and ack.get("status") == "aired":
                ts = int(ack.get("aired_ts_ms") or 0)
                dur = int(ack.get("dur_ms") or 0)
                if ts > 0 and (ts + max(0, dur)) > latest_end_ms:
                    latest_end_ms = ts + max(0, dur)
                    latest_seq = int(seq)
        if latest_end_ms <= 0:
            return int(time.time() * 1000)
        now_ms = int(time.time() * 1000)
        cursor_ms = max(latest_end_ms, now_ms - 1500)
        for seq in sorted(self.inflight):
            if seq <= latest_seq:
                continue
            ack = (self.spool.acks or {}).get(seq) or {}
            if ack.get("status") in ("aired", "dropped", "skipped"):
                continue
            _, _, txt = self.inflight[seq]
            cursor_ms += mm.estimate_utterance_air_ms(txt) + 40
        return cursor_ms

    def _begin_round_beats(self, total_turns: int) -> None:
        self._round_turn_idx = 0
        self._round_total_turns = max(1, int(total_turns or 8))
        self._round_nori_used = False
        self._round_band_stings = 0
        self._round_last_band_turn = -99
        self._round_last_band_cue = ""
        self._round_opened_with_bumper = False
        self._active_turn_idx = 0
        self._round_start_lines = len(self.lines)
        self._active_beat = None
        self._active_dig = None
        self._active_pulse_sync = None

    def _activate_turn_beat(self, turn_idx: int, k: str, role: str | None, topic: str) -> None:
        self._active_turn_idx = turn_idx
        self._active_role = role
        if not role:
            self._active_beat = None
            self._active_dig = None
            self._active_pulse_sync = None
            return
        pulse_sync: mm.VisualPulseSync | None = None
        if mm.mastery_on(self.work):
            anchors: list[str] = []
            last_fumble = ""
            piece_title_ja = ""
            piece_goal_en = ""
            code_lines = 0
            line_target = 0
            piece_turn = 0
            full_code = ""
            unveil_active = False
            has_viewer_intrusion = bool(self._round_viewer_comments or self._round_viewer_topic)
            if cp.coop_on(self.work):
                dg = cp.live_studio_digest(self.work) or {}
                jf = dg.get("just_finished") or {}
                unveil_active = bool(isinstance(jf, dict) and jf.get("active"))
                has_fumble_alert = bool(dg.get("has_alert") or dg.get("last_fumble"))
                canvas_code = (dg.get("full_code") or "") or (str(jf.get("code") or "") if unveil_active else "")
                if role in ("drawer", "watcher") or unveil_active or has_fumble_alert:
                    full_code = canvas_code
                    if full_code:
                        anchors = mm.extract_code_anchors(full_code, max_items=3)
                    last_fumble = str(dg.get("last_fumble") or "")
                    piece_title_ja = str(
                        dg.get("title_ja") or dg.get("theme") or (jf.get("title_ja") if unveil_active else "") or ""
                    )
                    piece_goal_en = str(dg.get("goal") or (jf.get("goal") if unveil_active else "") or "")
                    code_lines = int(dg.get("code_lines") or (jf.get("code_lines") if unveil_active else 0) or 0)
                    line_target = int(dg.get("line_target") or (jf.get("lines") if unveil_active else 0) or 0)
                    piece_turn = int(dg.get("turn") or (jf.get("turns") if unveil_active else 0) or 0)
                if rd.visual_sync_on(self.work):
                    pulse_sync = mm.analyze_visual_pulse_sync(self.work, canvas_code)
                    if not (role in ("drawer", "watcher") or pulse_sync.live_fresh or unveil_active or has_viewer_intrusion or has_fumble_alert):
                        pulse_sync = None
            self._active_pulse_sync = pulse_sync
            round_ja = [t for _, t in self.lines[self._round_start_lines:]]
            prev_p_ja = next((t for kk, t in reversed(self.lines) if kk != k), "")
            prev_p_en = next((t for kk, t in reversed(self.en_lines) if kk != k and not t.startswith("Post-mortem")), "")
            self._active_beat = mm.plan_beat(
                turn_idx,
                self._round_total_turns,
                role,
                speaker_key=k,
                lines_ja=round_ja,
                prev_partner_en=prev_p_en,
                prev_partner_ja=prev_p_ja,
                topic=topic,
                code_anchors=anchors,
                last_fumble=last_fumble,
                nori_already_used=self._round_nori_used,
                piece_title_ja=piece_title_ja,
                piece_goal_en=piece_goal_en,
                code_lines=code_lines,
                line_target=line_target,
                piece_turn=piece_turn,
                max_turns=cp.MAX_TURNS,
                pulse_sync=pulse_sync,
            )
        else:
            self._active_beat = None
            self._active_pulse_sync = None
        if self.edgy_on() and rd.repo_dig_on(self.work):
            bp = self._active_beat
            ps = self._active_pulse_sync
            self._active_dig = self.repo_dig.plan_turn(
                round_no=self.round,
                turn_idx=turn_idx,
                total_turns=self._round_total_turns,
                speaker_key=k,
                role=role,
                topic=topic,
                stage=(bp.stage if bp is not None else ""),
                gap_ms=(bp.gap_ms if bp is not None else -45),
                firepower_tier=(bp.firepower_tier if bp is not None else 2),
                pulse_sync_active=bool(ps is not None and ps.active),
                pulse_zone_ja=(ps.zone_ja if ps is not None else ""),
                pulse_period_s=(round(ps.period_ms / 1000.0, 1) if (ps is not None and ps.period_ms > 0) else 0.0),
                pulse_spam=bool(ps is not None and ps.spam),
                popped_comments=self._round_viewer_comments,
                viewer_topic=self._round_viewer_topic,
            )
        else:
            self._active_dig = None

    def lc_turn(self, i: int, boke: str, tsk: str) -> tuple[str, str]:
        """実況のターン: 描いている側が偶数番、見ている相方が奇数番。PC 専念コーディング中は Mac 単独しゃべくり。"""
        if (cp.coop_on(self.work) and cp.active_coder(self.work) == "robo"
                and not getattr(self.brains["robo"], "is_quark", lambda: False)()
                and "robo" not in self.down and "maru3" not in self.down):
            return "maru3", "watcher"
        d = self.board.drawer()
        if d is None:
            last = (self.board.last or {}).get("subject")
            d = last.drawer if last else boke
        if d in self.down and OTHER[d] not in self.down:
            d = OTHER[d]
        k, role = (d, "drawer") if i % 2 == 0 else (OTHER[d], "watcher")
        last_who = self.lines[-1][0] if self.lines else None
        if last_who == "robo" and k == "robo" and OTHER[k] not in self.down:
            k, role = OTHER[k], ("watcher" if role == "drawer" else "drawer")
        return k, role

    def one_round_livecoding(self, combo: dict | None) -> None:
        """T-39: お題なしで、左の絵を見ながらしゃべる一ラウンド（行数・測定・コメント・ピー音・見張りは従来どおり）。"""
        self.round += 1
        self.round_stats = {}
        per_round_voice = self.voice_map_on() and self.voice.mode == "per_round"
        if (self.a.role_mode == "fastest_ttft_tsukkomi" or self.down or per_round_voice
                or self.round % self.a.remeasure_every == 0):
            self.measure()
        boke, tsk = self.roles_for_round(combo)
        self.beat(force=True)
        self.maybe_livecoding()
        topic = self.board.label_ja()
        if self.inject:
            self.inject.accept_orders = sp.roulette_on(self.work)
            self.inject.accept_targets = sp.sumgame_on(self.work)
        viewer_topic, comments = self.inject.pop_round() if self.inject else (None, [])
        self._round_viewer_comments = list(comments or [])
        self._round_viewer_topic = str(viewer_topic or "")
        if self.inject:
            for o in self.inject.take_orders():
                # 視聴者の注文は外部由来の文字列なので、司会の行は kind=llm。流れたものだけルーレットの注文になる。
                seq = self.say_mc(sp.mc_order_in(o), topic, kind="llm")
                if seq is not None:
                    self._order_pending.append((seq, o, time.monotonic()))
        if self.inject:
            for n in self.inject.take_targets():
                # 数字だけ（二桁、範囲内）なので、ヒューズを待たずにためる。司会の行は決まった文言（kind=mc）。
                self._sum_pool.append(n)
                self.say_mc(sp.mc_target_in(n), topic, kind="mc")
                self.log("lc_sum_target", target=n, pool=len(self._sum_pool))
        if viewer_topic:
            # 視聴者のお題は「次の絵のお題」。司会の行（kind=llm）が M1 のヒューズを通って流れたら使う。
            self.log("inject_topic", topic=viewer_topic, use="drawing")
            seq = self.say_mc(sp.mc_viewer_subject(viewer_topic), topic, kind="llm")
            if seq is not None:
                self._viewer_pending.append((seq, viewer_topic, time.monotonic()))
        if self.round == 1 and not cp.coop_on(self.work):
            self.say_mc(LC_INTRO, topic)
        self.round_voice(topic)
        extra = ""
        is_quark_pc = getattr(self.brains["robo"], "is_quark", lambda: False)()
        solo_ctx = cp.active_pc_coding_context(self.work) if (cp.coop_on(self.work) and "robo" not in self.down and not is_quark_pc) else ""
        if comments:
            self.log("inject", comments=comments)
            for c in comments:
                self.chronicle.append_viewer(c)
                self.say_mc(mc.comment_read(c), topic, kind="llm")
            extra = lambda kk, _sc=solo_ctx: (mc.mc_context(self.meas, comments, kk, None) + ("\n" + _sc if _sc else ""))  # noqa: E731
        elif solo_ctx:
            extra = solo_ctx
        start = len(self.lines)
        n = self.a.lines_per_round
        self._begin_round_beats(n)
        self._maybe_opening_bumper(topic, is_livecoding=True)
        i = 0
        redo: list[tuple[str, str]] = []
        redo_budget = self.a.drop_retries * n
        while i < n or redo:
            if self.stop.stopped() or self.stop.paused():
                break
            self.lc_tick(self.board.label_ja())
            more = self.reap_drops()[:max(redo_budget, 0)]
            redo_budget -= len(more)
            redo += more
            if redo:
                # 落とされた行は、そのときの絵に合わせて作り直す（役は同じ）
                k, role = redo.pop(0)
                beat_idx = max(0, i - 1)
            else:
                beat_idx = i
                k, role = self.lc_turn(i, boke, tsk)
                i += 1
            topic = self.board.label_ja()
            self._activate_turn_beat(beat_idx, k, role, topic)
            saved_beat = self._active_beat
            saved_dig = self._active_dig
            try:
                aired_ok = self.air_llm(k, role, topic, extra)
            finally:
                self._active_beat = None
                self._active_dig = None
                self._active_pulse_sync = None
                self._active_role = None
            if not aired_ok:
                self.log("line_failed", who=k)
                if self._hold_needed()[0]:
                    break
            else:
                self._maybe_house_band(beat_idx, role, topic, saved_beat, saved_dig)
                if k == "maru3":
                    self._maybe_mc_chime(topic)
            if guard.in_rut([t for _, t in self.lines[start:]]):
                self.log("rut", score=guard.rut_score([t for _, t in self.lines[start:]]))
                self.say_mc(mc.rut_break(), topic)
                break
        self.lc_tick(self.board.label_ja())
        # ライブコンビ漫才コーディング中は、トークン毎秒は作品完成時だけ言う（P 12/5 20:09）
        if not cp.coop_on(self.work):
            self._say_round_wrap(topic)
        self._maybe_eyecatch_bumper(topic, is_livecoding=True)
        self.lines = self.lines[-2:]
        self.en_lines = self.en_lines[-2:]

    def maybe_livecoding(self) -> None:
        """描き続けるスレッドを（なければ）立てる。漫才は止めない。絵は漫才に譲る（Brain.gate と /slots）。"""
        if not self.livecoding_on():
            return
        if self._lc_thread is not None and self._lc_thread.is_alive():
            return
        if self._sp_thread is not None and self._sp_thread.is_alive():
            return  # 従来の自画像がまだ描いている
        self._lc_thread = threading.Thread(target=self._livecoding_worker, name="livecoding", daemon=True)
        self._lc_thread.start()

    def _lc_sleep(self, secs: float) -> None:
        end = time.monotonic() + secs
        while not self.stop.stopped() and time.monotonic() < end:
            time.sleep(min(0.5, max(0.0, end - time.monotonic())))

    def _livecoding_worker(self) -> None:
        """Mac と PC が交代で描き続ける。一枚描き終わったら drawing_gap 秒おいて次。絵を止めたら抜ける。"""
        self._lc_sleep(float(getattr(self.a, "drawing_first", 5.0) or 0.0))
        while not self.stop.stopped() and self.livecoding_on():
            if self.stop.paused():
                self._lc_sleep(2.0)
                continue
            viewer = self._viewer_subjects.popleft() if self._viewer_subjects else None

            def pick_free(k, recent, _self=self):
                # 自由なお題だけ、描く側に一度聞く。失敗・繰り返しは Rotation が 16 件リストに戻す。
                b = _self.brains.get(k)
                if b is None:
                    return None
                own = _self.board.last_title(k)
                partner = _self.board.last_title(sp.PARTNER[k])
                try:
                    r = b.chat(
                        sp.choose_system(k, recent, own, partner),
                        sp.CHOOSE_USER,
                        max_tokens=sp.CHOOSE_MAX_TOKENS,
                        temperature=0.8,
                        presence_penalty=0.6,
                    )
                except Exception as e:  # noqa: BLE001  お題選びの失敗で絵を止めない
                    _self.log("lc_choose", who=SPEAKER[k], ok=False, err=str(e)[:120])
                    return None
                parsed = sp.parse_choice(r.get("text") or "")
                _self.log(
                    "lc_choose", who=SPEAKER[k], ok=bool(parsed),
                    ttft_ms=r.get("ttft_ms"), tokens=r.get("tokens"),
                    ja="" if not parsed else parsed[1],
                    en="" if not parsed else parsed[0],
                    fallback=not parsed,
                )
                return parsed

            subj = self.rotation.next(frozenset(self.down), viewer, pick_free=pick_free,
                                      roulette=self._roulette_take if sp.roulette_on(self.work) else None,
                                      sumgame=self._sum_take if sp.sumgame_on(self.work) else None,
                                      kikaku=sp.kikaku_on(self.work),
                                      coop=(lambda: cp.snapshot(self.work)) if cp.coop_on(self.work) else None,
                                      coop_only=cp.coop_only(self.work))
            if subj is None:
                self._lc_sleep(5.0)
                continue
            sp.Events(self.work).rotate_if_big()
            b = self.brains[subj.drawer]
            lines: list[str] = []

            def on_line(line: str, _lines=lines) -> None:
                _lines.append(line)
                self.board.add_line(line)

            self.board.begin(subj)
            if subj.kind == "roulette":
                # 絵の前の「回転」（モデルなし・決まった行を左の枠に出す）。そのあと同じ注文で絵を描く。
                n_spin = sp.spin(self.work, subj, should_stop=lambda: self.stop.stopped() or not self.livecoding_on())
                self.log("lc_roulette", who=SPEAKER[subj.drawer], picks=[o.en for o in subj.entries],
                         viewers=sum(1 for o in subj.entries if o.viewer), spin_lines=n_spin)
            stop_now = lambda: self.stop.stopped() or not self.livecoding_on()  # noqa: E731
            if subj.kind == "sumgame":
                # 二人で一緒にやる足し算。一手ごとに交代でモデルを一回ずつ呼ぶ（毎フレームの呼び出しはなし）。
                st = sp.play_sum(self.work, subj, {k: (bb.url, bb.model, bb.gate) for k, bb in self.brains.items()},
                                 on_line=on_line, should_stop=stop_now)
                self.log("lc_sum", target=st.get("target"), viewer=st.get("viewer"), result=st.get("result"),
                         total=st.get("total"), moves=st.get("moves"), miscounts=st.get("miscounts"))
            elif subj.kind == "coop":
                # 共同制作（T-46）。1回で1サイクル: PC が意見、Mac だけが書き足す。何も実行しない。
                # タンデム構成（PC が E4B かつ別ポートに CPU 26B の MC がある）時は、裏作業を CPU 側へ逃がして E4B の途中キャンセル連打を防ぐ
                cbr: dict[str, tuple[str, str, sp.BrainGate | None]] = {
                    k: (bb.url, bb.model, bb.gate) for k, bb in self.brains.items()
                }
                robo_b = self.brains.get("robo")
                if (
                    robo_b is not None
                    and getattr(robo_b, "is_vision_gemma", lambda: False)()
                    and not (getattr(self, "autonomy", None) is not None and self.autonomy.enabled())
                    and self.mc_brain.enabled()
                    and self.mc_brain.url != robo_b.url
                ):
                    cbr["robo"] = (self.mc_brain.url, self.mc_brain.model, None)
                for k in self.down:
                    if k in cbr and OTHER[k] not in self.down:
                        cbr[k] = cbr[OTHER[k]]
                st = cp.play_coop(
                    self.work, subj, cbr, on_line=on_line, should_stop=stop_now,
                    on_timeout=lambda kk, tk, el: self.announce_timeout(kk, tk, subj.title_ja or subj.title_en, min_elapsed=el),
                )
                self.log("lc_coop", phase=st.get("phase"), result=st.get("result"), theme=st.get("theme"),
                         turns=st.get("turns"), turn=st.get("turn"), rolled_back=st.get("rolled_back"))
                self.publish_tmp_heartbeat()
                if self._drama_local() and st.get("result") == "turns" and st.get("edit_added"):
                    self._pending_mc_code = {"edit_added": list(st["edit_added"])[:12]}
                if self.mc_llm_on():
                    if st.get("arena_verdict_ja"):
                        self._pending_mc_action = (
                            f"自作格闘アリーナ『{st.get('title_ja') or st.get('theme') or 'AIバトル'}』シーズン決着！",
                            str(st["arena_verdict_ja"]),
                        )
                    elif st.get("arena_milestone") == "engine_locked":
                        self._record_mc_changelog(
                            layer="ENGINE",
                            text_en="Referee engine LOCKED! Red(Mac) vs Blue(PC) live AI fight begins!",
                            code_lines=int(st.get("code_lines") or 0),
                        )
                        self._pending_mc_action = (
                            "格闘エンジン凍結ゴング！ルール改変終了、ここからは自作システム上で赤コーナーMac対青コーナーPCのガチAIバトル開幕！",
                            st.get("title_ja") or st.get("theme") or "",
                        )
                    elif st.get("arena_milestone") == "spec_ready":
                        spec_sum = str(st.get("arena_spec_summary") or "Self-designed martial-arts rules drafted")
                        self._record_mc_changelog(
                            layer="SPEC",
                            text_en=f"New rules: {spec_sum}"[:135],
                            code_lines=int(st.get("code_lines") or 0),
                        )
                        self._pending_mc_action = (
                            "二人が自作格闘システムのルール設計書を完成させて実装フェーズへ突入！",
                            spec_sum[:90],
                        )
                    elif st.get("result") == "turns" and (st.get("edit_added") or st.get("edit_summary")):
                        self._pending_mc_code = {
                            "title_ja": st.get("title_ja") or "",
                            "theme": st.get("theme") or "",
                            "layer": st.get("split_target") or "",
                            "edit_summary": st.get("edit_summary") or "",
                            "edit_added": list(st.get("edit_added") or [])[:12],
                            "code_lines": int(st.get("code_lines") or 0),
                        }
                    if st.get("idea"):
                        self._pending_mc_idea = {
                            "title_ja": st.get("title_ja") or st.get("theme") or "",
                            "idea": str(st.get("idea") or ""),
                        }
            elif subj.kind == "kikaku":
                # 企画会議。案出しと投票はモデル、当選は制作のリストへ（配信の中では作らない）。
                st = sp.play_kikaku(self.work, subj, {k: (bb.url, bb.model, bb.gate) for k, bb in self.brains.items()},
                                    on_line=on_line, should_stop=stop_now)
                self.log("lc_kikaku", result=st.get("result"), winner=st.get("winner"), title_en=st.get("title_en"),
                         tied=st.get("tied"), already=st.get("already"), filed=st.get("filed"), pitches=st.get("pitches"))
            else:
                st = sp.draw(self.work, subj.drawer, b.url, b.model, gate=b.gate, subject=subj, on_line=on_line,
                             should_stop=stop_now)
            ticket = gallery.prepare(self, subj)
            try:
                last = self.board.end(bool(st.get("ok")), lines)
            finally:
                if ticket:
                    gallery.wait_for_viewers(self, ticket)
            self.log("selfportrait", score=list(last["score"]) if last.get("score") else None,
                     shapes=last.get("shapes"), **st)
            gap = float(getattr(self.a, "drawing_gap", 10.0))
            if subj.kind == "coop":
                gap = 0.0 if ticket else min(gap, 3.0)
            self._lc_sleep(gap)

    def one_round(self, combo: dict | None) -> None:
        if self.livecoding_on():
            self.one_round_livecoding(combo)
            return
        self.round += 1
        self.round_stats = {}
        per_round_voice = self.voice_map_on() and self.voice.mode == "per_round"
        if (self.a.role_mode == "fastest_ttft_tsukkomi" or self.down or per_round_voice
                or self.round % self.a.remeasure_every == 0):
            self.measure()
        boke, tsk = self.roles_for_round(combo)
        self.beat(force=True)
        # 第2段階（視聴者コメ拾い、--inject のときだけ）。ラウンドの頭で最大2件、まとめて拾う。
        #   ・「お題：〇〇」→ このラウンドのお題（即興漫才）。司会が「視聴者さんからのお題」と紹介する。
        #   ・ほかのコメント → 司会が読み、「視聴者コメント（引用）」ブロックとして二人のプロンプトに入る。
        # コメントとお題は外部由来の文字列なので、司会の行は kind=llm（禁止語に当たったら NICE_BOAT）。
        # 拾うのは常にラウンドの頭だけ。ラウンドの途中に来たコメントは次の頭まで待つだけで、待ち時間は増えない。
        viewer_topic, comments = self.inject.pop_round() if self.inject else (None, [])
        self._round_viewer_comments = list(comments or [])
        self._round_viewer_topic = str(viewer_topic or "")
        if viewer_topic:
            topic = viewer_topic
            self.topics_used.append(topic)
            self.topic_pool.record_viewer(topic, now_ms())
            self.topic_src = "viewer"
            self.log("topic_draw", topic=topic, source="viewer")
            self.log("inject_topic", topic=topic)
            self.say_mc(mc.round_intro_viewer(self.round, topic, boke, tsk), topic, kind="llm")
        else:
            topic = self.draw_topic()
            # 固定リストのお題は従来どおり（kind=mc）。LLM が出したお題は外部由来の文字列なので kind=llm
            # （禁止語に当たったら NICE_BOAT。Python 側では禁止語を検査しない）。
            self.say_mc(mc.round_intro(self.round, topic, boke, tsk), topic,
                        kind="llm" if self.topic_src == "gen" else "mc")
        self.maybe_grow_topics()  # 足りなければ裏で頼む（ラウンドは待たない。1ラウンドに最大1回）
        self.round_voice(topic)
        extra = ""
        if comments:
            self.log("inject", comments=comments)
            for c in comments:
                self.chronicle.append_viewer(c)
                self.say_mc(mc.comment_read(c), topic, kind="llm")
        if comments or viewer_topic:
            extra = lambda kk: mc.mc_context(self.meas, comments, kk, viewer_topic)  # noqa: E731
        start = len(self.lines)
        turns = [(boke, "boke") if i % 2 == 0 else (tsk, "tsukkomi") for i in range(self.a.lines_per_round)]
        self._begin_round_beats(len(turns))
        if self.round >= 3 and self.edgy_on():
            self._maybe_opening_bumper(topic, is_livecoding=True)
        beat_cursor = 0
        redo_budget = self.a.drop_retries * len(turns)
        while turns:
            if self.stop.stopped() or self.stop.paused():
                break
            redo = self.reap_drops()[:max(redo_budget, 0)]
            redo_budget -= len(redo)
            is_redo_head = bool(redo)
            turns = redo + turns
            k, role = turns.pop(0)
            cur_beat_idx = max(0, beat_cursor - 1) if is_redo_head else beat_cursor
            if not is_redo_head:
                beat_cursor += 1
            self._activate_turn_beat(cur_beat_idx, k, role, topic)
            saved_beat = self._active_beat
            saved_dig = self._active_dig
            try:
                aired_ok = self.air_llm(k, role, topic, extra)
            finally:
                self._active_beat = None
                self._active_dig = None
                self._active_pulse_sync = None
                self._active_role = None
            if not aired_ok:
                self.log("line_failed", who=k)
                if self._hold_needed()[0]:
                    break
            else:
                self._maybe_house_band(cur_beat_idx, role, topic, saved_beat, saved_dig)
                if k == "maru3":
                    self._maybe_mc_chime(topic)
            if guard.in_rut([t for _, t in self.lines[start:]]):
                self.log("rut", score=guard.rut_score([t for _, t in self.lines[start:]]))
                self.say_mc(mc.rut_break(), topic)
                break
            if not turns and redo_budget > 0 and not self.stop.stopped():
                # ラウンド最後の行が M1 で落とされていないか、放送の返事を待って確かめる。
                # 待つのは今ラウンドで書いた、まだ若い行だけ（本体再起動で消えた迷子は待たない）。
                self.expire_stale_seqs()
                for seq in list(self.inflight):
                    if self.stop.stopped():
                        break
                    rnd = (self.seq_meta.get(seq) or (0.0, self.round))[1]
                    if rnd != self.round:
                        continue
                    self._wait_one(seq)
                redo = self.reap_drops()[:redo_budget]
                redo_budget -= len(redo)
                turns = redo
        self._say_round_wrap(topic)
        if self.round >= 2 and self.edgy_on():
            self._maybe_eyecatch_bumper(topic, is_livecoding=True)
        # 次のお題に古い話を引きずらない
        self.lines = self.lines[-2:]
        self.en_lines = self.en_lines[-2:]

    def run(self, rounds: int | None = None) -> None:
        if self.inject is not None:
            threading.Thread(target=self._beater, daemon=True).start()
        try:
            if self.inject is not None and rounds is None and self.a.mc_url:
                self._sheep_news = gallery.News(self)
                threading.Thread(target=self._sheep_news.run, name="sheep-news", daemon=True).start()
            self._run(rounds)
        finally:
            self._beat_quit.set()
            self.beat_off()

    def maybe_selfportrait(self) -> None:
        """Mac → PC の順で一人ずつ自分を SVG で描く（左の列）。漫才は止めない（P 12/5「漫才をしたままやる」）。

        描くのは別スレッド。同じモデルを漫才が使い始めたら絵の生成は即座に切れて、空いたら続きから書く
        （Brain.gate と サーバーの /slots の両方を見る）。行はそのまま流し、禁止語は M1 の fuse が見る。"""
        every = float(getattr(self.a, "selfportrait_every", 0) or 0)
        if every <= 0 or sp.off(self.work) or time.monotonic() < self._sp_next:
            return
        if self._sp_thread is not None and self._sp_thread.is_alive():
            return
        self._sp_next = time.monotonic() + every
        sp.Events(self.work).rotate_if_big()

        def worker() -> None:
            for k in sp.KEYS_ORDER:
                if self.stop.stopped() or k in self.down:
                    continue
                b = self.brains[k]
                st = sp.draw(self.work, k, b.url, b.model, should_stop=self.stop.stopped, gate=b.gate)
                self.log("selfportrait", **st)

        self._sp_thread = threading.Thread(target=worker, name="selfportrait", daemon=True)
        self._sp_thread.start()

    def _run(self, rounds: int | None = None) -> None:
        reset = self.work / "manzai_combo.reset"
        combo = None
        if self.a.role_mode == "self_decide":
            combo = None if (self.a.reset_combo or reset.exists()) else load_combo(self.work)
            if reset.exists():
                reset.unlink()
            if combo:
                self.measure()
            else:
                combo = self.opening()
        else:
            self.measure()
        done = 0
        while not self.stop.stopped() and (rounds is None or done < rounds):
            if self.stop.paused():
                self.beat_off()
                time.sleep(2.0)
                continue
            hold, hold_who = self._hold_needed()
            if hold:
                self.log("all_down", who=hold_who or "all", reasons=dict(self.down_reason))
                self.announce_timeout(hold_who, "reply", cooldown=35.0)
                self.beat_off()
                time.sleep(min(float(self.a.down_sleep), 8.0))
                self.measure()
                continue
            self.one_round(combo)
            done += 1
            if getattr(self.a, "talk_mode", "topic") != "livecoding":
                self.maybe_selfportrait()
        # 残りの行が流れ終わるまで待つ（テスト・単発実行用）
        while self.last_seq and not self.stop.stopped() and rounds is not None and self.a.drain:
            self._wait_one(self.last_seq[0])


LANG_STATS_NAME = "manzai_lang_stats.json"


def load_lang_stats(path: Path) -> dict:
    try:
        d = json.loads(path.read_text(encoding="utf-8"))
        if isinstance(d, dict) and isinstance(d.get("machines"), dict):
            return d
    except (OSError, ValueError):
        pass
    return {"machines": {}}


def save_lang_stats(path: Path, stats: dict) -> None:
    """一時ファイルに書いてから置き換える（読む側が半端な JSON を見ない）。"""
    try:
        tmp = path.with_name(path.name + ".tmp")
        tmp.write_text(json.dumps(stats, ensure_ascii=False, indent=1), encoding="utf-8")
        os.replace(tmp, path)
    except OSError:
        pass


def build_args(argv=None):
    e = os.environ.get
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--work", required=True, help="mini_bunshinkyoku の --work と同じディレクトリ")
    p.add_argument("--robo-url", default=e("MANZAI_ROBO_URL", "http://192.168.50.228:8080/v1"))
    p.add_argument("--robo-model", default=e("MANZAI_ROBO_MODEL", "Qwen4-35B-A3B"))
    p.add_argument("--maru3-url", default=e("MANZAI_MARU3_URL", "http://192.168.50.185:8090/v1"))
    p.add_argument("--maru3-model", default=e("MANZAI_MARU3_MODEL", "Qwen4-35B-A3B"))
    p.add_argument("--mc-url", default=e("MANZAI_MC_URL", ""),
                   help="司会（ぬくみ）専用 LLM エンドポイント（例: http://192.168.50.228:8081/v1）。空ならテンプレ司会のみ")
    p.add_argument("--mc-model", default=e("MANZAI_MC_MODEL", "qwen4-35b-a3b-gsq-rco-iq3_s"),
                   help="司会（ぬくみ）専用 LLM モデル名")
    p.add_argument("--mc-cb-model", default=e("MANZAI_MC_CB_MODEL", ""),
                   help="タンデム CPU 側（司会）の頭上表示用モデル名（例: Gemma4-26B-A4B Q4_0）")
    p.add_argument("--autonomy-url", default=e("MANZAI_AUTONOMY_URL", ""),
                   help="GALLERIA 自律漫才 API (cassette-mcp, 例: http://192.168.50.228:8099)。空なら無効")
    p.add_argument("--autonomy-reflect-every", type=int, default=int(e("MANZAI_AUTONOMY_REFLECT_EVERY", "5")),
                   help="自律進化（M6 35B ショーランナー）の自動リフレクト間隔（ターン数、既定 5）")
    p.add_argument("--mc-every", type=int, default=int(e("MANZAI_MC_EVERY", "4")),
                   help="司会（ぬくみ）が漫才へ生ツッコミを差し込む間隔（Mac の発話回数、既定 4）")
    p.add_argument("--no-mc-llm", action="store_true",
                   help="司会（ぬくみ）の LLM 脳を無効化しテンプレ司会のみにする")
    p.add_argument("--ja-url", default=e("MANZAI_JA_URL", ""),
                   help="関西弁翻訳の専用エンドポイント（例: M1/PC の Nanbeige）。空なら従来どおり Mac/PC で訳す")
    p.add_argument("--ja-model", default=e("MANZAI_JA_MODEL", ""),
                   help="関西弁翻訳の専用モデル名（空なら /v1/models から自動検出）")
    p.add_argument("--robo-cb-model", default=e("MANZAI_ROBO_CB_MODEL", "Qwen4-35B-A3B UD-Q4_K_XL"),
                   help="C.B. 1行目: PC 側のモデル名（量子化込み）。起動時に /v1/models に量子化名があればそちらを優先")
    p.add_argument("--robo-spec", default=e("MANZAI_ROBO_SPEC", "32GB RAM Gefo4060"), help="C.B. 2行目: PC のマシン構成")
    p.add_argument("--maru3-cb-model", default=e("MANZAI_MARU3_CB_MODEL", "Qwen4-35B GSQ-IQ3_XXS"),
                   help="C.B. 1行目: Mac 側のモデル名（量子化込み）")
    p.add_argument("--maru3-spec", default=e("MANZAI_MARU3_SPEC", "M6 Mac mini 32GB"), help="C.B. 2行目: Mac のマシン構成")
    p.add_argument("--no-detect-model", action="store_true",
                   help="起動時に各サーバーの /v1/models からモデル名（量子化）を読まない")
    p.add_argument("--robo-name", default=e("MANZAI_ROBO_NAME", "PC"), help="PC 側の呼び名（絵と声はロボアンカ）")
    p.add_argument("--robo-tag", default=e("MANZAI_ROBO_TAG", "PC"), help="PC 側の略称（既定は呼び名と同じ）")
    p.add_argument("--robo-kana", default=e("MANZAI_ROBO_KANA", "ぴーしー"), help="PC 側の呼び名の読み")
    p.add_argument("--maru3-name", default=e("MANZAI_MARU3_NAME", "Mac"), help="Mac 側の呼び名（絵と声は丸三つぬくみ）")
    p.add_argument("--maru3-tag", default=e("MANZAI_MARU3_TAG", "Mac"), help="Mac 側の略称（既定は呼び名と同じ）")
    p.add_argument("--maru3-kana", default=e("MANZAI_MARU3_KANA", "まっく"), help="Mac 側の呼び名の読み")
    p.add_argument("--role-mode", default=e("MANZAI_ROLE_MODE", "self_decide"),
                   choices=["self_decide", "fastest_ttft_tsukkomi", "rotate", "fixed"])
    p.add_argument("--boke", default="robo", choices=list(KEYS), help="fixed/rotate の最初のボケ")
    p.add_argument("--reset-combo", action="store_true", help="manzai_combo.json を無視して決め直す")
    p.add_argument("--rounds", type=int, default=None, help="指定回数で終わる（既定: 延々）")
    p.add_argument("--lines-per-round", type=int, default=10)
    p.add_argument("--selfportrait-every", type=float, default=float(e("MANZAI_SELFPORTRAIT_EVERY_S", "1800")),
                   help="自画像ライブコーディング（Mac→PC が自分を SVG で描く）の間隔（秒、既定 1800。0 で止まる。"
                        "MANZAI_SELFPORTRAIT=0 や <work>/selfportrait.off でも止まる）")
    p.add_argument("--selfportrait-first", type=float, default=float(e("MANZAI_SELFPORTRAIT_FIRST_S", "120")),
                   help="起動から最初の自画像までの秒数（既定 120。ラウンドの切れ目で始まる）")
    p.add_argument("--talk-mode", default=e("MANZAI_TALK_MODE", "livecoding"), choices=["livecoding", "topic"],
                   help="livecoding（既定）: 絵を描き続けて、それを見ながらしゃべる。topic: 従来のお題の漫才")
    p.add_argument("--drawing-gap", type=float, default=float(e("MANZAI_DRAWING_GAP_S", "10")),
                   help="livecoding: 一枚描き終わってから次の絵までの秒数（既定 10）")
    p.add_argument("--drawing-first", type=float, default=float(e("MANZAI_DRAWING_FIRST_S", "5")),
                   help="livecoding: 起動から最初の絵までの秒数（既定 5）")
    p.add_argument("--decide-lines", type=int, default=4)
    p.add_argument("--history", type=int, default=8, help="プロンプトに入れる直近の行数（PCの16K窓対策）")
    p.add_argument("--max-tokens", type=int, default=80)
    p.add_argument("--robo-max-tokens", type=int,
                   default=int(e("MANZAI_ROBO_MAX_TOKENS")) if e("MANZAI_ROBO_MAX_TOKENS") else None,
                   help="PC 側のセリフ生成 max_tokens（未指定でも Inkling なら既定 64 に絞る）")
    p.add_argument("--max-chars", type=int, default=60)
    p.add_argument("--presence-penalty", type=float, default=0.3)
    p.add_argument("--temperature", type=float, default=float(e("MANZAI_TEMPERATURE", "0.8")),
                   help="セリフ生成の温度（既定 0.8 のまま。上げると英字・中国語の混入が増える）")
    p.add_argument("--robo-temperature", type=float,
                   default=float(e("MANZAI_ROBO_TEMPERATURE")) if e("MANZAI_ROBO_TEMPERATURE") else None,
                   help="PC 側のセリフ生成温度（未指定でも Inkling なら既定 0.65 に絞る）")
    p.add_argument("--beep-rate", type=float, default=float(e("MANZAI_BEEP_RATE", "0.3")),
                   help="1ターンごとに、ピー音の言葉（落とし前/シノギ/カチコミ/スジを通す）を1つ狙わせる確率"
                        "（既定 0.3。0 で止まる。MANZAI_BEEP_NUDGE=0 や <work>/manzai_beep.off でも止まる）")
    p.add_argument("--no-edgy", action="store_true",
                   default=e("MANZAI_EDGY", "1").strip().lower() in ("0", "off", "false", "no"),
                   help="攻めた芸風の指示を付けない（<work>/manzai_edgy.off でも止まる）")
    p.add_argument("--no-en", action="store_true",
                   help="英語フラッシュ字幕を出さない（台詞は英語で作り関西弁に訳す。MANZAI_EN=0 / <work>/manzai_en.off でも止まる）")
    p.add_argument("--en-timeout", type=float, default=float(e("MANZAI_EN_TIMEOUT", "6")),
                   help="英訳を待つ秒数。過ぎたら英語なしで流す")
    p.add_argument("--no-lang-mix", action="store_true",
                   default=e("MANZAI_LANG_MIX", "1").strip().lower() in ("0", "off", "false", "no"),
                   help="中国語・英字混じりの行を前のように作り直す（<work>/manzai_langmix.off でも戻る）")
    p.add_argument("--retries", type=int, default=2)
    p.add_argument("--drop-retries", type=int, default=1,
                   help="M1 側で落とされた行（禁止語など）を1ラウンドで作り直す回数の目安（行数あたり）")
    p.add_argument("--ahead", type=int, default=2, help="未放送の行をいくつまで先に積むか")
    p.add_argument("--air-timeout", type=float, default=60.0)
    p.add_argument("--filler-after", type=float, default=6.0)
    p.add_argument("--remeasure-every", type=int, default=5)
    p.add_argument("--timeout", type=float, default=25.0)
    p.add_argument("--down-sleep", type=float, default=30.0)
    p.add_argument("--no-mc", action="store_true")
    # 書き出しの速さ → 声は停止（P 12/5 20:10）。既定オフ。声は voices.json の固定の高さ。
    p.add_argument("--no-voice-map", action="store_true",
                   default=e("MANZAI_VOICE_MAP", "0").strip().lower() in ("0", "off", "false", "no"),
                   help="声の上乗せをしない（既定オフ。MANZAI_VOICE_MAP=1 で以前の連動を戻す。<work>/manzai_voice_map.off でも止まる）")
    p.add_argument("--voice-mode", choices=("per_round", "ema"), default=e("MANZAI_VOICE_MODE", "per_round"),
                   help="per_round＝ラウンドの頭に1回決めて固定（既定）、ema＝約10行の平均でゆっくり")
    p.add_argument("--voice-config", default=e("MANZAI_VOICE_CONFIG", ""),
                   help="声の真ん中・普段の値・幅などの JSON（VOICE_DEFAULTS に上書き）")
    p.add_argument("--no-voice-note", dest="voice_note", action="store_false",
                   help="ラウンドの頭に司会が声の調子に触れない")
    p.add_argument("--no-topic-gen", dest="topic_gen", action="store_false",
                   default=e("MANZAI_TOPIC_GEN", "1").strip().lower() not in ("0", "off", "false", "no"),
                   help="お題の自動生成をしない（固定リストだけ。履歴の保存は続く）。<work>/manzai_topic_gen.off でも止まる")
    p.add_argument("--topic-gen-machine", choices=("auto", "mac", "pc"), default=e("MANZAI_TOPIC_GEN_MACHINE", "auto"),
                   help="お題を頼む台。auto＝Mac を先に（落ちていれば PC）")
    p.add_argument("--topic-gen-batch", type=int, default=int(e("MANZAI_TOPIC_GEN_BATCH", "20")),
                   help="1回に頼むお題の数")
    p.add_argument("--topic-gen-low", type=int, default=int(e("MANZAI_TOPIC_GEN_LOW", "15")),
                   help="まだ出てない在庫がこれより少なくなったら頼む")
    p.add_argument("--topic-gen-timeout", type=float, default=float(e("MANZAI_TOPIC_GEN_TIMEOUT", "20")),
                   help="お題の生成の時間切れ（秒）。切れたら固定リスト＋今ある在庫で続ける")
    p.add_argument("--topic-stock-cap", type=int, default=int(e("MANZAI_TOPIC_STOCK_CAP", "300")),
                   help="生成したお題の在庫の上限（手書きの固定リストは数えず、常に残る）")
    p.add_argument("--topic-window", type=int, default=int(e("MANZAI_TOPIC_WINDOW", "40")),
                   help="直近この回数に出たお題は引かない（プールが小さければ、いちばん長く出てないものから）")
    p.add_argument("--topic-window-hours", type=float, default=float(e("MANZAI_TOPIC_WINDOW_HOURS", "6")),
                   help="この時間（時間）以内に出たお題は引かない")
    p.add_argument("--inject", action="store_true", default=e("MANZAI_INJECT", "0") in ("1", "on", "true"),
                   help="視聴者コメ拾い: <work>/manzai_inject/ のコメントを司会が拾い（お題：〇〇 は次のお題に）、"
                        "<work>/manzai_inject_alive を更新して yt_now_bridge にコメントを回してもらう（既定オフ）")
    p.add_argument("--no-band", dest="house_band", action="store_false",
                   default=e("MANZAI_BAND", "1").strip().lower() not in ("0", "off", "false", "no"),
                   help="生バンド（バンマスの kuda TTS 生サウンドエフェクト）を止める。<work>/house_band.off でも止まる")
    p.add_argument("--drain", action="store_true", help="--rounds 指定時、最後の行の放送を待って終わる")
    a = p.parse_args(argv)
    if a.remeasure_every < 1:
        a.remeasure_every = 1
    if not 0.0 <= a.temperature <= 2.0:
        p.error("--temperature は 0〜2")
    a.beep_rate = min(1.0, max(0.0, a.beep_rate))
    for n in (a.robo_name, a.maru3_name):
        if "ロボ" in n or "ぬくみ" in n or "司会" in n:
            p.error(f"芸名 {n} に ロボ/ぬくみ/司会 は入れられない（M1 の古い名前判定に引っかかる）")
    if a.robo_name == a.maru3_name:
        p.error("二人の芸名が同じ")
    return a


def apply_cast(a) -> None:
    mc.configure({"robo": a.robo_name, "maru3": a.maru3_name},
                 {"robo": a.robo_tag, "maru3": a.maru3_tag},
                 {"robo": a.robo_kana, "maru3": a.maru3_kana})
    for n in (a.robo_name, a.maru3_name, a.robo_tag, a.maru3_tag):
        guard.allow_latin_in(n)
    guard.add_speaker_names(a.robo_name, a.maru3_name, a.robo_tag, a.maru3_tag)


def main(argv=None) -> int:
    a = build_args(argv)
    work = Path(a.work)
    if not work.is_dir():
        print(f"--work {work} がありません", file=sys.stderr)
        return 2
    apply_cast(a)
    if not a.no_detect_model:
        for m_attr, cb_attr, url in (
            ("robo_model", "robo_cb_model", a.robo_url),
            ("maru3_model", "maru3_cb_model", a.maru3_url),
        ):
            raw_id, lab = detect_live_model_id(url)
            if raw_id:
                setattr(a, m_attr, raw_id)
            if lab:
                setattr(a, cb_attr, lab)
        for m_attr, url in (("mc_model", a.mc_url), ("ja_model", a.ja_url)):
            if url:
                raw_id, _ = detect_live_model_id(url)
                if raw_id:
                    setattr(a, m_attr, raw_id)
    show = Show(a)
    power_stop = threading.Event()
    mt.start_power_poller(work, power_stop)
    try:
        mslots.start(work, getattr(show, "log", None))  # 実測値を measured_metrics.json に書く
    except Exception:
        pass
    try:
        show.run(a.rounds)
    except KeyboardInterrupt:
        show.stop.flag = True
    finally:
        power_stop.set()
    return 0


if __name__ == "__main__":
    sys.exit(main())
