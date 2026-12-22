"""漫才のお題くじ（manzai_loop.py から使う。標準ライブラリだけ・Python 3.9 で動く）。

  ・手書きの TOPICS（固定）＋ LLM に出してもらったお題の在庫（stock）から1つ引く。
  ・引いた履歴と在庫は <work>/manzai_topics_state.json に残す（ループを立ち上げ直しても覚えている）。
  ・直近 N 回／直近 H 時間に出たお題は引かない。プールが小さくて全部その窓に入ってしまうときは、
    いちばん長く出ていないものから引く（止まらない）。
  ・在庫の取り込み（add_stock）は「形式」だけを見る: 1行1個・2〜12字・日本語の名詞らしい字だけ・
    英数字なし・日本語で使わない漢字／中国語・韓国語の混入なし・重複なし・文っぽいものなし。
    禁止語の検査はここでは一切しない（外部／LLM 由来の文字列は、読み上げ行を kind=llm にして
    M1 の見張りに任せる。禁止語に当たったら NICE_BOAT）。

LLM を呼ぶのは manzai_loop.Show 側（既存の Brain を使う）。このファイルは通信しない。
"""
from __future__ import annotations

import json
import os
import random
import re
import unicodedata
from pathlib import Path
import threading

import manzai_guard as guard

STATE_NAME = "manzai_topics_state.json"
STATE_VERSION = 1
HISTORY_CAP = 200       # 残す「引いた履歴」の数
MIN_LEN, MAX_LEN = 2, 12

# 並べた字だけがお題に使える（かな・カナ・漢字・長音・中黒・々）。英数字・記号・空白は形式エラー。
_ALLOWED = re.compile(r"^[\u3041-\u3096\u30a1-\u30fa\u30fc\u30fb\u4e00-\u9fff\u3005\u3006\u30f6]+$")
_BULLET = re.compile(
    r"^\s*(?:[-*・•●◆■□▪‣◦]+|\(?[0-9０-９]{1,3}[.)）．、:：]|[①-⑳]|[一二三四五六七八九十]+[.．、])\s*")
_LABEL = re.compile(r"^(?:お題|題)\s*[:：]\s*")
_QUOTES = "「」『』“”\"'`*_ 　"
_TAIL = "。．、,.，！!？?…"
# 前置きや文っぽい返事（形式の判定。ことばの良し悪しではない）
_SENTENCE = re.compile(r"(?:です|ます|ました|ください|でしょう|ません|ですね)$|^(?:以下|以上|はい|了解|承知|こちら|お題)")

# 1回の生成ごとに混ぜるジャンルのヒント（毎回同じ所に寄らないように）
CATEGORY_HINTS = [
    "台所と食卓", "駅と電車", "学校", "商店街", "病院と薬局", "旅行と旅館", "季節の行事", "乗り物",
    "公園と遊具", "職場の備品", "銭湯と温泉", "コンビニ", "家電", "文房具", "スポーツ", "祭りと縁日",
    "天気と空", "動物と生き物", "洗面所と風呂場", "ベランダと庭", "町の施設", "郵便と配達", "おもちゃ",
    "道具と工具", "喫茶店と食堂", "冠婚葬祭", "趣味の道具", "冬の暮らし", "夏の暮らし", "ゲームセンター",
]

# P の指示（2026-12-04）: お題は「最新テクノロジー」寄りに煽る。生成のたびに TECH_RATE の確率でこちらから選ぶ。
# 英字・数字はお題に使えないので、ヒントもかな・漢字で書く（AI→人工知能 など）。
TECH_HINTS = [
    "最新テクノロジー", "人工知能とロボット", "スマホと最新ガジェット", "自動運転と未来の乗り物",
    "仮想空間とゲーム機", "宇宙開発とロケット", "家庭の最新家電", "ネット通販と配達ドローン",
    "キャッシュレス決済", "スマート家電と音声アシスタント",
]
TECH_RATE = 0.5


def pick_hint(rng=None, tech_rate: float = TECH_RATE) -> str:
    """お題生成のジャンルのヒントを1つ選ぶ。tech_rate の確率で最新テクノロジー系から。"""
    r = rng or random
    if r.random() < tech_rate:
        return r.choice(TECH_HINTS)
    return r.choice(CATEGORY_HINTS)


def _key(s: str) -> str:
    return unicodedata.normalize("NFKC", s).strip()


def clean_one(raw: str) -> str:
    """1行から箇条書き・ラベル・引用符・句点を外す（中身は変えない）。"""
    s = raw.strip()
    s = _BULLET.sub("", s, count=1)
    s = _LABEL.sub("", s, count=1)
    s = s.strip(_QUOTES).strip(_TAIL).strip(_QUOTES)
    return s


def format_reason(s: str) -> str | None:
    """お題として形式が合わない理由（合えば None）。禁止語は見ない。"""
    if not (MIN_LEN <= len(s) <= MAX_LEN):
        return "length"
    if not _ALLOWED.match(s):
        return "charset"          # 英数字・記号・空白など
    if guard.has_non_jis_kanji(s):
        return "non_jis_kanji"
    if guard.has_leak(s):
        return "lang_leak"
    if _SENTENCE.search(s):
        return "sentence"
    return None


def parse_topics(raw: str, known: set[str] | None = None) -> tuple[list[str], dict]:
    """LLM の返事から、新しいお題の候補だけを取り出す。戻り値は (お題の並び, 落とした理由ごとの数)。
    known は既にあるお題（_key で比べる）。返事の中の重複も落とす。"""
    seen = set(known or ())
    out: list[str] = []
    why: dict = {}
    for ln in (raw or "").replace("\r", "").split("\n"):
        if not ln.strip():
            continue
        s = clean_one(ln)
        r = format_reason(s)
        if r is None and _key(s) in seen:
            r = "dup"
        if r:
            why[r] = why.get(r, 0) + 1
            continue
        seen.add(_key(s))
        out.append(s)
    return out, why


def build_prompt(n: int, examples: list[str], avoid: list[str], hint: str) -> tuple[str, str]:
    system = ("あなたは日本語の漫才のお題を考える放送作家。"
              "一見さんが3秒で情景とプチ修羅場を思い浮かべて足を止める、エッジの効いた日常のお題を出す。"
              "出力は、お題だけを1行に1個。番号・記号・説明・前置きは付けない。")
    user = (
        f"漫才のお題のくじを{n}個作って。\n"
        "条件:\n"
        "・具体的な物や場面（気持ちや概念のような抽象的なテーマは不可）。日本の日常にあり、聞いた瞬間に画と困りごと・プチ修羅場が浮かんで思わずツッコミたくなるもの（無味乾燥な一般名詞1語より状況が見える名詞句を優先）。\n"
        f"・短い日本語の名詞、{MIN_LEN}〜{MAX_LEN}字（状況付きの名詞句も可）。英字や数字は使わない（「です」「ます」等の文末も不可）。\n"
        "・1行に1個だけ。番号・かぎかっこ・説明は付けない。\n"
        f"・今回のジャンルのヒント: {hint}\n"
        "例（この例と似たものは出さない）:\n" + "\n".join(examples) + "\n"
        + ("すでにあるもの（これらは出さない）: " + "、".join(avoid) + "\n" if avoid else "")
        + f"お題を{n}行で。"
    )
    return system, user


class TopicPool:
    """お題の記憶。スレッド安全（生成スレッドと引く側が同時に触る）。"""

    def __init__(self, work: Path, fixed: list[str], cap: int = 300, window: int = 40,
                 window_hours: float = 6.0, rng: random.Random | None = None):
        self.path = Path(work) / STATE_NAME
        self.fixed = list(fixed)
        self.fixed_keys = {_key(t) for t in self.fixed}
        self.cap = max(1, int(cap))  # 在庫（LLM 生成ぶん）の上限。手書きの固定リストは数えず、常にプールに残る
        self.window = max(0, int(window))
        self.window_ms = max(0.0, float(window_hours)) * 3600 * 1000
        self.rng = rng or random
        self.lock = threading.RLock()
        self.stock: list[dict] = []     # [{"t","ts_ms","machine"}]
        self.history: list[dict] = []   # [{"t","ts_ms","src"}] 古い順
        self.load_error = ""
        self.loaded = {"stock": 0, "history": 0}
        self.load()

    # ---- 保存・読み込み
    def load(self) -> None:
        try:
            obj = json.loads(self.path.read_text(encoding="utf-8"))
        except FileNotFoundError:
            return
        except (OSError, ValueError) as e:
            self.load_error = str(e)[:120]
            return
        if not isinstance(obj, dict):
            self.load_error = "not an object"
            return
        known = set(self.fixed_keys)
        for it in obj.get("stock") or []:
            t = it.get("t") if isinstance(it, dict) else None
            if not isinstance(t, str):
                continue
            t = t.strip()
            # 手で書き換えられても壊れないよう、形式だけは読み込み時にも見る（禁止語は見ない）
            if format_reason(t) or _key(t) in known:
                continue
            known.add(_key(t))
            self.stock.append({"t": t, "ts_ms": int(it.get("ts_ms") or 0), "machine": str(it.get("machine") or "")})
        for it in obj.get("used") or []:
            if isinstance(it, dict) and isinstance(it.get("t"), str) and it["t"].strip():
                self.history.append({"t": it["t"], "ts_ms": int(it.get("ts_ms") or 0), "src": str(it.get("src") or "")})
        del self.history[:-HISTORY_CAP]
        del self.stock[:-self.cap]
        self.loaded = {"stock": len(self.stock), "history": len(self.history)}

    def save(self) -> bool:
        with self.lock:
            obj = {"version": STATE_VERSION, "used": self.history, "stock": self.stock}
            tmp = self.path.with_name(f".{STATE_NAME}.{os.getpid()}.{threading.get_ident()}.tmp")
            try:
                tmp.write_text(json.dumps(obj, ensure_ascii=False), encoding="utf-8")
                os.replace(tmp, self.path)
                return True
            except OSError:
                try:
                    tmp.unlink()
                except OSError:
                    pass
                return False

    # ---- 状態
    def pool(self) -> list[str]:
        with self.lock:
            return self.fixed + [s["t"] for s in self.stock]

    def source_of(self, topic: str) -> str:
        if _key(topic) in self.fixed_keys:
            return "fixed"
        with self.lock:
            if any(_key(s["t"]) == _key(topic) for s in self.stock):
                return "gen"
        return "viewer"

    def stock_size(self) -> int:
        with self.lock:
            return len(self.stock)

    def unused_stock(self) -> int:
        """在庫のうち、履歴（直近 HISTORY_CAP 回）にまだ出てこないもの。"""
        with self.lock:
            used = {_key(h["t"]) for h in self.history}
            return sum(1 for s in self.stock if _key(s["t"]) not in used)

    def known_keys(self) -> set[str]:
        with self.lock:
            return set(self.fixed_keys) | {_key(s["t"]) for s in self.stock} | {_key(h["t"]) for h in self.history}

    def recent_topics(self, n: int) -> list[str]:
        with self.lock:
            return [h["t"] for h in self.history[-n:]]

    def sample_stock(self, n: int) -> list[str]:
        with self.lock:
            ts = [s["t"] for s in self.stock]
        return self.rng.sample(ts, min(n, len(ts)))

    # ---- 引く
    def draw(self, now_ms: int) -> tuple[str, str, dict]:
        """(お題, 出どころ fixed|gen, 内訳) を返し、履歴に足して保存する。"""
        with self.lock:
            pool = self.pool()
            last_idx: dict[str, int] = {}
            last_ts: dict[str, int] = {}
            count: dict[str, int] = {}
            for i, h in enumerate(self.history):
                k = _key(h["t"])
                last_idx[k] = i
                last_ts[k] = h["ts_ms"]
                count[k] = count.get(k, 0) + 1
            recent = {_key(h["t"]) for h in self.history[-self.window:]} if self.window else set()
            if self.window_ms:
                recent |= {k for k, ts in last_ts.items() if now_ms - ts < self.window_ms}
            eligible = [t for t in pool if _key(t) not in recent]
            how = "window"
            if eligible:
                # 出た回数がいちばん少ないものから（まだ出てないお題が先）。同じ回数の中ではランダム。
                lo = min(count.get(_key(t), 0) for t in eligible)
                cands = [t for t in eligible if count.get(_key(t), 0) == lo]
            else:
                # 窓に全部入ってしまった（プールが小さい）→ いちばん長く出ていないほうの三分の一から。直近3回は避ける。
                how = "lru"
                ranked = sorted(pool, key=lambda t: last_idx.get(_key(t), -1))
                if len(ranked) > 4:
                    last3 = {_key(h["t"]) for h in self.history[-3:]}
                    ranked = [t for t in ranked if _key(t) not in last3]
                cands = ranked[:max(1, len(ranked) // 3)]
            topic = self.rng.choice(cands)
            src = "fixed" if _key(topic) in self.fixed_keys else "gen"
            self.history.append({"t": topic, "ts_ms": int(now_ms), "src": src})
            del self.history[:-HISTORY_CAP]
            info = {"pool": len(pool), "eligible": len(eligible), "how": how, "stock": len(self.stock)}
            self.save()
            return topic, src, info

    def record_viewer(self, topic: str, now_ms: int) -> None:
        """視聴者のお題は在庫には入れない。履歴にだけ残す（しばらく同じお題を引かない）。"""
        with self.lock:
            self.history.append({"t": topic, "ts_ms": int(now_ms), "src": "viewer"})
            del self.history[:-HISTORY_CAP]
            self.save()

    # ---- 在庫を足す
    def add_stock(self, topics: list[str], machine: str, now_ms: int) -> int:
        """形式を通ったお題を足す（重複は足さない）。上限を超えたら、出たことのある古いものから外す。"""
        with self.lock:
            known = self.known_keys()
            new = []
            for t in topics:
                t = t.strip()
                if format_reason(t) or _key(t) in known:
                    continue
                known.add(_key(t))
                new.append({"t": t, "ts_ms": int(now_ms), "machine": machine})
            if not new:
                return 0
            over = len(self.stock) + len(new) - self.cap
            if over > 0:
                used_at: dict[str, int] = {}
                for i, h in enumerate(self.history):
                    used_at[_key(h["t"])] = i
                # 出たことのあるもの（古い順）→ まだ出てないもの（古い順）の順に外す
                order = sorted(range(len(self.stock)),
                               key=lambda i: (0 if _key(self.stock[i]["t"]) in used_at else 1,
                                              used_at.get(_key(self.stock[i]["t"]), -1), self.stock[i]["ts_ms"]))
                drop = set(order[:over])
                self.stock = [s for i, s in enumerate(self.stock) if i not in drop]
            self.stock.extend(new)
            self.save()
            return len(new)
