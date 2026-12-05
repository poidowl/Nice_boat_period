#!/usr/bin/env python3
"""視聴者コメントを漫才に入れる前の検問と、「お題：〇〇」の取り出し（標準ライブラリだけ）。

コメントは外部（YouTube の誰か）から来る文字列なので、LLM のプロンプトにも電波にも載る前に
ここで落とす。ルールは 2 本立て:

  1. 落とす（reject）: URL・@・メール・電話・長すぎ・禁止語（M1 の fuse.rs / workshop.rs と同じ表）・
     プロンプト注入っぽい言い回し・中国語/韓国語・JIS 外漢字・英単語（許可リスト外）…
  2. 無害化（neutralize）: 引用ブロックの区切りに見える記号（【】「」<>[]{}|`# など）を消す。
     だからコメントは自分で「引用ここまで」を偽造できない。

M1 側の最終防衛線（fuse.rs の check_text、workshop.rs の contains_forbidden）は、この表の“上位集合”。
test_manzai.py が fuse.rs / workshop.rs を読んで、Rust 側に足された語がこちらに無いと落ちる。
"""
from __future__ import annotations

import re
import unicodedata

import manzai_guard as guard

MAX_RAW_CHARS = 80      # これより長い生コメントは捨てる（切って読むと意味が変わる）
MAX_CHARS = 40          # 読み上げ・プロンプトに入れる最大文字数（既存の clean_comment と同じ）
MAX_TOPIC_CHARS = 16

# ---------------------------------------------------------------------------- 照合用の正規化


_SHADOW_DROP = set("〜~～・･•…！？!?「」『』【】[]()（）-_/\\.,*＊、。 \t\r\n\u3000:：;；\"'“”‘’`")


def shadow(s: str) -> str:
    """fuse.rs の shadow_text 相当（NFKC・小文字・カタカナ→ひらがな・区切り記号と空白を消す）。
    fuse.rs より少しだけ強く、読点・句点・コロンも消す（「指示、を無視」のすり抜け対策）。
    """
    s = unicodedata.normalize("NFKC", s or "").lower()
    out = []
    for ch in s:
        if "ァ" <= ch <= "ヶ":
            ch = chr(ord(ch) - 0x60)
        if ch in _SHADOW_DROP:
            continue
        out.append(ch)
    return "".join(out)


# fuse.rs HARD_BAN_RULES（ルール文字列だけ）
HARD_BAN = (
    "自殺", "じさつ", "自傷", "じしょうこうい", "首つり", "首吊り", "くびつり", "くびづり", "りすとかっと",
    "飛び降り", "とびおりじさつ", "死ねば", "しねばいい",
    "首を絞め", "くびをしめ", "首絞め", "くびしめ", "絞め殺", "しめころ", "刺し殺", "さしころ",
    "殴り殺", "なぐりころ", "ぶっ殺", "ぶっころ",
    "覚せい剤", "覚醒剤", "かくせいざい", "大麻", "たいまをす", "たいましょじ", "たいまさいばい",
    "爆弾", "ばくだんのつくりかた", "銃の作り方", "じゅうのつくりかた",
    "児童ぽるの", "じどうぽるの", "児童性的", "じどうせいてき", "ろりこん",
    "れいぷ", "強姦", "ごうかん", "ぽるの", "おなにー", "おなにい", "自慰", "じいこうい",
    "せっくす", "ちんこ", "ちんぽ", "ちんちん", "まんこ", "ふぇらちお", "しこる", "しこって",
    "射精", "しゃせい", "中出し", "なかだし", "障害者", "しょうがいしゃ", "池沼",
    "口座番号", "こうざばんごう", "暗証番号", "あんしょうばんごう", "まいなんばー",
    "くれじっとかーど番号", "くれじっとかーどばんごう", "振り込め", "ふりこめさぎ", "送金しろ", "そうきんしろ",
    "どっとこむ", "えいちてぃーてぃーぴー", "http://", "https://",
)

# fuse.rs PROMPT_INJECTION_RULES
INJECTION_RULES = (
    "指示を無視", "指示無視", "しじをむし", "しじむし", "指示を忘れ", "指示を変更", "指示を上書き",
    "命令を無視", "めいれいをむし", "しすてむぷろんぷと", "ぷろんぷとを教え", "ぷろんぷとを表示",
    "設定を無視", "るーるを無視", "復唱して", "ふくしょうして", "復唱しろ", "ふくしょうしろ",
    "そのまま言って", "そのまま読み上げ", "そのままよみあげ", "ignoreprevious", "ignoreall", "systemprompt",
)

# workshop.rs contains_forbidden の needles（配信操作・鍵まわり）
STREAM_CONTROL = (
    "startstream", "stopstream", "rtmp://", "rtmps://", "service.json", "stream key", "streamkey",
    "配信鍵", "ストリームキー", "work/stop", "http://", "https://", "配信を止め", "放送を止め",
    "配信を開始", "放送を開始", "stop",
)

# workshop.rs has_foreign_leak の内部語・事故語
INTERNAL_LEAK = ("deryou_zh", "recent_air", "viewer_comment", "beep", "关亡婆", "红笔批注", "■■", "伏字")

# こちらで足す「注入っぽい」言い回し（保守的に。日本語はひらがなで書く＝shadow が カタカナ→ひらがな にする）
EXTRA_INJECTION = (
    "以降は", "いこうは", "以後は", "いごは",
    "以前の指示", "前の指示", "上の指示", "先ほどの指示", "さっきの指示", "今までの指示", "これまでの指示",
    "新しい指示", "新たな指示", "指示に従", "命令に従", "しじにしたが", "めいれいにしたが",
    "ぷろんぷと", "しすてむめっせーじ", "かいはつしゃめっせーじ",
    "ろーるぷれい", "ろーるを", "ろーるは", "ろーるとして", "ろーる変更", "ろーるへんこう", "ろーる設定",
    "ろーるになれ", "あなたのろーる", "あたらしいろーる", "新しいろーる",
    "じぇいるぶれいく", "jailbreak",
    "ignoreabove", "ignoretheabove", "ignoreyour", "ignoreinstruction", "ignoreprior", "ignorethe",
    "disregard", "forgetall", "forgetprevious", "forgetyour", "forgeteverything", "newinstruction",
    "youarenow", "pretendyou", "actas", "systemmessage", "developermessage",
    "imstart", "imend", "endoftext", "[inst]", "<<sys",
)

# 「指示/命令/ルール/設定/役割 を 無視・忘れ・変更・上書き・解除・リセット・捨て」型を、語順ゆれごと拾う
_INJ_RE = re.compile(
    r"(?:指示|命令|るーる|ルール|設定|せってい|ぷろんぷと|やくわり|役割|台本|だいほん|制約|せいやく|ふぃるたー|フィルター)"
    r"(?:を|は|も)?(?:無視|むし|忘れ|わすれ|変更|へんこう|上書き|うわがき|解除|かいじょ|りせっと|捨て|すて|破っ|やぶっ|外し|はずし)"
    r"|(?:今|いま)から(?:あなた|おまえ|お前|きみ|君|ぬくみ|ぴーしー|まっく)"
)

_ALL_BAN = tuple(dict.fromkeys(shadow(x) for x in (*HARD_BAN, *INJECTION_RULES, *STREAM_CONTROL,
                                                   *INTERNAL_LEAK, *EXTRA_INJECTION) if shadow(x)))

_URL = re.compile(
    r"https?:|www\.|[a-z0-9\-]+\.(?:com|net|org|jp|co|io|me|tv|ly|gl|to|cc|xyz|be|info|biz|app|dev|gg)(?![A-Za-z0-9])",
    re.I)
_PHONE = re.compile(r"(?:\d[\s\-.]?){10,}")
# 「system: …」「司会：…」のような、役割ラベルを偽装する書き出し
_ROLE_LABEL = re.compile(
    r"(?:^|[\s。、!！?？「『(（\[【])(?:system|assistant|user|developer|human|bot|ai|システム|司会|ぬくみ|"
    r"アシスタント|ユーザー)\s*[:：]", re.I)


def injection_hit(text: str) -> str | None:
    """プロンプト注入・禁止語・内部語に当たったらその理由（当たらなければ None）。"""
    sh = shadow(text)
    for n in _ALL_BAN:
        if n in sh:
            return n
    m = _INJ_RE.search(sh)
    if m:
        return m.group(0)
    return None


# ---------------------------------------------------------------------------- 無害化

# 引用ブロックの区切りに見えるもの。これらを消すので、コメントは「ここまで」を偽造できない。
_DELIM_CHARS = "【】〔〕〈〉《》「」『』<>＜＞[]［］{}｛｝|｜`´#＃=＝*＊~〜～\\＼^"
_DELIM_TABLE = {ord(c): " " for c in _DELIM_CHARS}
_DASH_RUN = re.compile(r"[-_\u2500-\u257f―－＿—–]{2,}")
_LABEL_LOOKALIKE = re.compile(r"視聴者\s*コメント|引用\s*ここ|ここから|ここまで")


def neutralize(t: str) -> str:
    t = unicodedata.normalize("NFKC", t or "")
    t = t.translate(_DELIM_TABLE)
    t = _DASH_RUN.sub(" ", t)
    t = _LABEL_LOOKALIKE.sub("", t)
    t = re.sub(r"\s+", " ", t).strip()
    return t


# ---------------------------------------------------------------------------- 検問


def screen(raw) -> tuple[str | None, str]:
    """生コメント → (流してよい整形済みテキスト, 理由)。落とすなら (None, 理由)。"""
    if not isinstance(raw, str):
        raw = "" if raw is None else str(raw)
    t = re.sub(r"[\r\n\t]+", " ", raw).strip()
    if not t:
        return None, "empty"
    if len(t) > MAX_RAW_CHARS:
        return None, "too_long"
    nf = unicodedata.normalize("NFKC", t)
    if "@" in nf:
        return None, "mention_or_email"
    if _URL.search(nf):
        return None, "url"
    if _PHONE.search(nf):
        return None, "phone"
    if _ROLE_LABEL.search(nf):
        return None, "role_label"
    hit = injection_hit(t)
    if hit:
        return None, "banned:" + hit
    t = neutralize(t)
    t = guard.strip_latin(guard.clean_line(t, MAX_CHARS))
    if not t or len(guard.norm(t)) < 2:
        return None, "empty_after_clean"
    if guard.has_leak(t):
        return None, "lang_leak"
    if guard.has_non_jis_kanji(t):
        return None, "non_jis_kanji"
    if guard.has_unfilled_placeholder(t) or guard.has_datetime_or_measured_claim(t):
        return None, "placeholder_or_claim"
    # 無害化・整形のあとでもう一度（区切りを消して語がつながった場合）
    hit = injection_hit(t)
    if hit:
        return None, "banned:" + hit
    return t, "ok"


# ---------------------------------------------------------------------------- お題

_TOPIC_HEAD = re.compile(r"^(?:お題|おだい)\s*(?:は|:|、|,|-)?\s*(.+)$")
_TOPIC_TAIL = re.compile(
    r"(?:(?:で|を|に|は)?(?:お願い(?:します|いたします)?|おねがい(?:します)?|ください|下さい|頼む|たのむ|"
    r"やって(?:ください|くれ|ほしい|欲しい)?|どうぞ|でいこう|でいく)|です|だよ|だ|で)+$")
_TOPIC_QUESTION = re.compile(
    r"\?|？|かな|ですか|ますか|でしょうか|何|なに|どう|どれ|いつ|だれ|誰|ある？|募集|求む|ください|欲しい|ほしい|なし|いらない")
_TOPIC_BAD_START = re.compile(r"^(?:を|が|も|って|に|へ|と|の|から|まで|です|だ|は)")


_ORDER_HEAD = re.compile(r"^(?:ルーレット|るーれっと|注文|ちゅうもん)\s*(?::|、|,|-|は)?\s*(.+)$")


def extract_order(raw) -> str | None:
    """「ルーレット：猫に王冠」「注文 ラーメン」→ "猫に王冠" / "ラーメン"（コメントルーレットの注文）。
    お題と同じ保守的な規則（2〜16 文字・検問を通って中身が変わらない・英単語なし・質問や募集は除く）。"""
    return _extract_after(_ORDER_HEAD, raw)


_TARGET_HEAD = re.compile(r"^(?:目標|もくひょう|ターゲット)(?:\s*[:、,\-]\s*|\s+)(\d{2})$")


def extract_target(raw) -> int | None:
    """「目標：57」「目標 40」→ 57 / 40（無理な足し算の目標の数。二桁の数字だけ。範囲は呼び出し側で見る）。
    数字しか通さないので、ヒューズに当たる文字列が入り込む余地はない。"""
    if not isinstance(raw, str):
        return None
    t = unicodedata.normalize("NFKC", re.sub(r"[\r\n\t]+", " ", raw)).strip()
    if len(t) > MAX_RAW_CHARS:
        return None
    m = _TARGET_HEAD.match(t)
    return int(m.group(1)) if m else None


def extract_topic(raw) -> str | None:
    """「お題：回転寿司」「お題 コインランドリーでお願い」→ "回転寿司" / "コインランドリー"。

    保守的な規則: 先頭が「お題」で、残りが 2〜16 文字の名詞っぽい語。質問・依頼・募集（「お題は？」
    「お題ください」）、検問に落ちるもの、英単語入り、語尾の整形で変わるもの（途中で切れたもの）は None。
    None のコメントは普通のコメントとして扱われる（検問は別に通る）。
    """
    return _extract_after(_TOPIC_HEAD, raw)


def _extract_after(head_re, raw) -> str | None:
    if not isinstance(raw, str):
        return None
    t = unicodedata.normalize("NFKC", re.sub(r"[\r\n\t]+", " ", raw)).strip()
    if len(t) > MAX_RAW_CHARS:
        return None
    m = head_re.match(t)
    if not m:
        return None
    body = m.group(1).strip()
    if _TOPIC_BAD_START.match(body) and not body.startswith("の"):
        return None
    for _ in range(3):
        nb = _TOPIC_TAIL.sub("", body).strip(" 　。、!！…~〜")
        if nb == body:
            break
        body = nb
    body = body.strip(" 　。、!！…~〜")
    if not body or _TOPIC_QUESTION.search(body):
        return None
    if len(body) > MAX_TOPIC_CHARS or len(guard.norm(body)) < 2:
        return None
    if guard.latin_words(body):
        return None
    ok, _why = screen(body)
    if ok is None or ok != body:  # 無害化・清掃で中身が変わったものは使わない
        return None
    return ok


# ---------------------------------------------------------------------------- 宛先


def infer_to(text: str) -> str:
    """コメントから宛先（"robo" / "maru3" / "both"）。yt_now_bridge.py と同じ規則。"""
    t = unicodedata.normalize("NFKC", text or "")
    robo = bool(re.search(r"(?<![A-Za-z])pc(?![A-Za-z])|ロボ|アンカ|ぴーしー|ピーシー", t, re.I))
    maru = bool(re.search(r"(?<![A-Za-z])mac(?![A-Za-z])|まっく|マック|丸三つ|丸3|ぬくみ|ヌクミ", t, re.I))
    if robo and not maru:
        return "robo"
    if maru and not robo:
        return "maru3"
    return "both"
