#!/usr/bin/env python3
"""漫才構成ディレクター & 真髄（Shinzui v4）エンジン & SemEval-2026 アンチ・スベリ検閲器（標準ライブラリのみ）。

漫才の4つの真髄（Shinzui Architecture）のコード実装:
  1. 立ち話の錯覚と「3度のズレ」雪だるま増幅 (Standing-Talk Illusion & 3-Degree Warp):
     舞台用の作り話や宣言調を禁じ、「さっき裏で見てたんやけどな」とセンターマイクの立ち話の地続きで入り、
     日常の補助線をほんの3度だけズラして会話ごとに雪だるま式にねじれを増幅させる。
  2. 客席の違和感を0.1秒先に代弁する座標復元ツッコミ (0.1s Pre-emptive Audience-Proxy Tsukkomi):
     直前のボケから「ズレた具体語・数字（warp_token）」を抽出し、客が頭の中でモヤッとした瞬間の0.1秒先に
     一番気持ちいい日常名詞（「加湿器ちゃうねん！」等）で常識の座標へ引き戻す。中身のない空疎な
     単発「なんでやねん！」だけの返答は generic_tsukkomi として具体ツッコミへ再訳誘導する。
  3. 文字ではなく「呼吸の音楽」(Breathing Jazz Groove & 3-Color Musical Aizuchi):
     食い気味裏拍（-145ms）・客の脳内にツッコミを湧かせる空白の間（+240〜+480ms）・天丼話速加速・
     1文内ノリツッコミ急反転に加え、聞き手の相槌を進行に応じて「肯定(はい/おう) → 疑問上昇(ん？/あぁ？)
     → 制止(いや/おい)」の音楽的コール＆レスポンスとしてスプールへ注釈する。
  4. 欠陥が愛嬌と武器に反転する非対称な相方愛 (Flaw-to-Charm Asymmetric Chemistry):
     Mac（35Bの親分肌・見栄っ張りだが直前のミスをすぐ忘れる・構文エラーを粋と言い張る）と
     PC（律儀で丁寧・256K記憶や実測数字で無邪気に核心を突く）の「ポンコツさの噛み合い」を、
     冷たい罵倒ではなく「こいつのアホさを世界で一番面白がっている信頼関係」へと変換する。

ホット切替:
  MANZAI_MASTERY=0 または <work>/manzai_mastery.off で即座に全機能を完全バイパス（0秒復旧）。
"""
from __future__ import annotations

from dataclasses import dataclass
import os
from pathlib import Path
import re
import sys

SAFE_AIZUCHI_WHITELIST = (
    "はい", "おん", "おう", "うん", "ええ", "ほう",
    "ん？", "え？", "えっ？", "あぁ？", "いや", "おい",
)


def mastery_on(work: Path | str | None = None) -> bool:
    """漫才真髄ディレクター＆アンチ・スベリ検閲が有効か（0秒ホットオフ対応）。"""
    env = os.environ.get("MANZAI_MASTERY", "1").strip().lower()
    if env in ("0", "off", "false", "no"):
        return False
    if work is not None and (Path(work) / "manzai_mastery.off").exists():
        return False
    return True


@dataclass(frozen=True)
class BeatPlan:
    stage: str
    turn_idx: int
    total_turns: int
    firepower_tier: int
    tendon_step: int
    tendon_rate: float
    gap_ms: int
    nori_tsukkomi: bool
    aizuchi_cue: str
    en_director_note: str
    ja_translator_note: str
    autonomy_beat_note_ja: str = ""


_HOOK_STOPWORDS = {
    "ワシ", "ボク", "アンタ", "オマエ", "アイツ", "コイツ", "ホンマ", "ソレ", "コレ", "アレ",
    "ドコ", "ナニ", "ナンデ", "今日", "今回", "自分", "相手", "相方", "計算", "画面", "普通",
}
_HOOK_TOKEN_RE = re.compile(r"[ァ-ヴー]{3,10}|[一-龥]{2,6}")


def extract_hook_keyword(lines_ja: list[str], topic: str = "") -> str:
    """序盤1〜3行またはお題から、後半の天丼・伏線回収オチで回収できる具体名詞フックを1語抜く。"""
    candidates: list[str] = []
    for src in list(lines_ja[:3]) + ([topic] if topic else []):
        clean = (src or "").split("｜", 1)[0]
        for m in _HOOK_TOKEN_RE.finditer(clean):
            tok = m.group(0)
            if tok not in _HOOK_STOPWORDS and len(tok) >= 2:
                candidates.append(tok)
    if not candidates:
        return ""
    return candidates[0]


_EN_WARP_STOP = {
    "the", "and", "that", "this", "with", "from", "your", "have", "just", "like", "what",
    "when", "into", "only", "make", "made", "look", "looks", "very", "more", "some", "here",
    "there", "about", "every", "always", "never", "really", "actually", "because", "mac", "pc",
}


def extract_boke_warp(prev_en: str = "", prev_ja: str = "") -> str:
    """直前のボケ発言から『日常から3度ズレた具体物・数字（ツッコミが狙い撃つべき違和感の核）』を抽出する。"""
    ja_clean = (prev_ja or "").split("｜", 1)[0].strip()
    if ja_clean:
        hits = [m.group(0) for m in _HOOK_TOKEN_RE.finditer(ja_clean) if m.group(0) not in _HOOK_STOPWORDS]
        if hits:
            return hits[-1]
    if prev_en:
        nums = re.findall(r"\b\d+[A-Za-z%]*\b", prev_en)
        words = [
            w for w in re.findall(r"\b[A-Za-z][A-Za-z0-9\-]{3,18}\b", prev_en)
            if w.lower() not in _EN_WARP_STOP
        ]
        if nums and words:
            return f"{nums[0]} {words[-1]}"
        if words:
            return words[-1]
    return ""


_STANDING_PILLOWS = {
    "maru3": ("いやさっきな、", "ちょお聞いてや、", "せやけどな、", "ほんでな、"),
    "robo": ("あのですね、", "さっき見てたら、", "実はですね、", "あんたねえ、"),
}


def pick_standing_talk_pillow(speaker_key: str, recent_ja: list[str] | None = None) -> str:
    """立ち話の自然な入り（枕詞）を直近の重複なしで1つ選ぶ。"""
    pool = _STANDING_PILLOWS.get(speaker_key, _STANDING_PILLOWS["maru3"])
    rec_text = " ".join((x or "").split("｜", 1)[0] for x in (recent_ja or [])[-4:])
    for p in pool:
        stem = p.rstrip("、")
        if stem not in rec_text:
            return p
    return pool[0]


def build_chemistry_context(
    speaker_key: str,
    role: str | None,
    *,
    last_fumble: str = "",
    partner_slow: bool = False,
    is_quark_partner: bool = False,
) -> str:
    """真髄④: 互いのポンコツさ・非対称スペックを『世界で一番面白がっている相方愛』に変換する1行演出。"""
    fumble_clean = re.sub(r"[\r\n]+", " ", (last_fumble or "")).strip()[:64]
    if speaker_key == "maru3":
        if fumble_clean:
            return (
                f"Flaw-to-Charm Chemistry: Your last code edit stumbled ({fumble_clean}) — bluff shamelessly like a lovable "
                "veteran artisan claiming that slip-up was deliberate artistic ventilation!"
            )
        if is_quark_partner or partner_slow:
            return (
                "Flaw-to-Charm Chemistry: Grumble fondly at PC's earnest number-obsessed literalism like an impatient big brother "
                "who secretly adores his oddball junior partner."
            )
        return (
            "Flaw-to-Charm Chemistry: Even while bickering, let warm Osaka partner fondness show — you find PC's earnest quirks endlessly amusing."
        )
    # speaker_key == "robo" (PC)
    if fumble_clean:
        return (
            f"Flaw-to-Charm Chemistry: Earnestly admire Mac's confidence despite the live slip-up ({fumble_clean}), "
            "accidentally exposing the blunder twice as hilariously with polite sincerity!"
        )
    return (
        "Flaw-to-Charm Chemistry: Stay wide-eyed, polite, and sincerely impressed by Mac even while your literal truth-bombs "
        "expose Mac's crooked logic — you love working with this chaotic master."
    )


def pick_aizuchi_cue(speaker_key: str, stage: str, is_boke: bool) -> str:
    """真髄③: この発話の読点ブレスポケットに相方が差し込む音楽的相槌を選ぶ。"""
    partner_is_pc = (speaker_key == "maru3")
    if stage == "tsukami":
        return "はい" if partner_is_pc else "おう"
    if stage == "rikutsu_boso":
        return "ん？" if (partner_is_pc and is_boke) else ("はい" if partner_is_pc else "おん")
    if stage == "tendon_accel":
        return "えっ？" if partner_is_pc else "あぁ？"
    if stage == "yamaba_ma":
        return "いや" if partner_is_pc else "おい"
    return "ええ" if partner_is_pc else "おう"


_THREE_TOKEN_RE = re.compile(
    r"\bTHREE\.([A-Za-z][A-Za-z0-9_]{2,28})\b"
    r"|\bSTAGE\.([A-Za-z][A-Za-z0-9_]{1,20})\b"
    r"|\b(0x[0-9a-fA-F]{6})\b"
)
_IDENT_DECL_RE = re.compile(r"\b(?:const|let|var|function)\s+([A-Za-z_][A-Za-z0-9_]{2,24})\b")
_LOOP_COUNT_RE = re.compile(r"[<>]=?\s*(\d{2,5})\b")
_GENERIC_IDENTS = {
    "THREE", "scene", "camera", "Math", "document", "STAGE", "update", "build",
    "geo", "mat", "mesh", "group", "light", "color", "pos", "idx", "len", "tmp",
}


def extract_code_anchors(code: str, max_items: int = 5) -> list[str]:
    """Three.js ライブコードから漫才の具体ツッコミ・見立てボケに使える固有名・数値トークンを抜く。"""
    if not code or not code.strip():
        return []
    out: list[str] = []
    seen: set[str] = set()

    def _push(tok: str) -> None:
        if tok and tok not in seen and len(out) < max_items:
            seen.add(tok)
            out.append(tok)

    for m in _THREE_TOKEN_RE.finditer(code):
        tok = m.group(1) or (f"STAGE.{m.group(2)}" if m.group(2) else m.group(3))
        if tok:
            _push(tok)
    for m in _LOOP_COUNT_RE.finditer(code):
        n = int(m.group(1))
        if n >= 60:
            _push(f"loop={n}")
    for m in _IDENT_DECL_RE.finditer(code):
        ident = m.group(1)
        if ident not in _GENERIC_IDENTS:
            _push(ident)
    return out


def translate_anchor_to_mitate(anchor: str) -> tuple[str, str]:
    """真髄⑤『見立て芸』: 画面の Three.js / コード識別子をそのまま専門用語として棒読みさせず、
    途中入場の初見視聴者が3秒で絵を思い浮かべて笑える『大阪の日常物・屋台グルメ』の見立てへ翻訳する。"""
    a = (anchor or "").strip()
    low = a.lower()
    if not a:
        return "", ""
    if "torusknot" in low or "torus" in low:
        return ("a tangled konnyaku knot or twisted donut", "おでんのねじりこんにゃく")
    if "instancedmesh" in low:
        return ("a rush-hour conveyor-belt sushi pileup", "満員御礼の回転寿司大渋滞")
    if "sphere" in low or "icosa" in low or "dodeca" in low:
        return ("a sizzling jumbo takoyaki ball", "屋台の大玉たこ焼き")
    if "cylinder" in low or "capsule" in low or "cone" in low:
        return ("an oden chikuwa tube or street pylon", "おでんのちくわ")
    if "box" in low or "plane" in low or "ring" in low:
        return ("a blocks-of-tofu street stall", "木綿豆腐の屋台")
    if low.startswith("0x"):
        return ("garish shopping-arcade neon paint", "商店街のド派手ネオン看板色")
    if low.startswith("loop="):
        return ("an overworked factory conveyor belt", "煙ふくフル回転コンベア")
    if "stage." in low or "sin" in low or "cos" in low or "rot" in low:
        return ("a rattling spin-cycle washing machine", "ガタガタ揺れる昭和の脱水洗濯機")
    if "light" in low or "shader" in low or "emissive" in low or "material" in low:
        return ("blinding festival-stall floodlights", "夜店の眩しすぎる裸電球")
    return ("a handmade shopping-arcade contraption", "商店街の手作りカラクリ屋台")


def format_mitate_hints_en(anchors: list[str]) -> str:
    """コード上の識別子リストから、英語プロンプト用の『専門用語丸読み禁止・見立て変換ヒント』を組み立てる。"""
    pairs: list[str] = []
    for a in (anchors or [])[:3]:
        mit_en, _ = translate_anchor_to_mitate(a)
        if a and mit_en:
            pairs.append(f"`{a}` -> roast it visually like {mit_en}")
    if not pairs:
        return ""
    return "; ".join(pairs)


def build_live_appeal_stakes(
    *,
    piece_title_ja: str = "",
    piece_goal_en: str = "",
    code_lines: int = 0,
    line_target: int = 0,
    piece_turn: int = 0,
    max_turns: int = 16,
    last_fumble: str = "",
    topic: str = "",
) -> tuple[str, str]:
    """真髄⑥『一見さん3秒訴求（賭け金と修羅場フック）』:
    配信の途中からふらっと入ってきた視聴者が『今このAI二台は何にプライドを賭けて揉めているのか』を
    3秒で掴めるよう、現在の制作進捗・失敗・ノルマ残数からドラマの賭け金 (en, ja) を生成する。"""
    fumble_clean = re.sub(r"[\r\n]+", " ", (last_fumble or "")).strip()[:48]
    t_ja = (piece_title_ja or topic or "").strip()[:20]
    tgt = max(0, int(line_target or 0))
    cur = max(0, int(code_lines or 0))
    has_live_piece = bool(tgt > 0 or piece_goal_en.strip() or piece_title_ja.strip())

    if fumble_clean:
        return (
            " 3-Second Cold-Viewer Hook: Our last live edit just stumbled on air while viewers watch—pit shameless "
            "artisan bluffing versus merciless damage exposure so any newcomer immediately feels the live stakes!",
            "（3秒訴求：生放送で直前の編集がコケて画面据え置きの修羅場！見栄っ張りな言い訳と現場暴露の落差で初見客を掴め）",
        )
    if has_live_piece and tgt > 0:
        if cur * 4 < tgt:
            return (
                f" 3-Second Cold-Viewer Hook: Two local AIs boasted a grand 3D showpiece ({cur}/{tgt} lines built, "
                f"cycle {max(1, int(piece_turn))}/{max(1, int(max_turns))}), yet the screen is still nearly bare lot—"
                "clash shameless big-mouth pride versus cutoff panic!",
                f"（3秒訴求：人間ゼロのAI二台放送で大見得切った「{t_ja or '新作'}」がまだ更地同然！見栄と打ち切り焦りの落差で沸かせ）",
            )
        if cur * 4 >= tgt * 3:
            return (
                f" 3-Second Cold-Viewer Hook: Our live 3D build ({cur}/{tgt} lines) is one stroke from completion "
                "or total collapse—make every viewer feel the final-stretch tension!",
                f"（3秒訴求：「{t_ja or '新作'}」が完成目前か大崩壊かの瀬戸際！最後の仕上げを巡る意地の張り合いで惹き込め）",
            )
        return (
            f" 3-Second Cold-Viewer Hook: Two local AIs building live 3D art ({cur}/{tgt} lines) with zero human code—"
            "hook newcomers immediately with the gap between grand artisan vision and the weird contraption on screen!",
            f"（3秒訴求：人間ゼロで生制作中の「{t_ja or '新作'}」の理想と目の前の珍妙な出来栄えのギャップで初見客を3秒で掴め）",
        )
    return (
        " 3-Second Cold-Viewer Hook: Hook any passerby within 3 seconds with a vivid first-person Osaka everyday scene "
        "and shameless pride versus sharp common sense—zero dry textbook generalities!",
        f"（3秒訴求：一般論や解説を禁じ、「{t_ja or '身近な話'}」の実体験ボケと常識ツッコミの落差で初見客を一発で引き込め）",
    )


@dataclass(frozen=True)
class VisualPulseSync:
    """成果コンテンツ側の 4〜6秒周期クライマックス (`STAGE.pulse` / `STATE.events` / `t % P`) と
    漫才の山場 (`yamaba_ma`)・ツッコミ間 (`gap_ms`) を噛み合わせる視覚×漫才シンクロ解析結果。"""
    active: bool
    live_fresh: bool
    source: str                # "live", "live+static", "static", "none"
    period_ms: int             # 推定クライマックス周期 (例: 4500..5200 ms)
    last_pulse_ms: int         # 直近の STAGE.pulse 発火エポック時刻 (ms, 0=未観測)
    pulse_count: int
    pulse_x: float
    pulse_y: float
    pulse_power: float
    zone_ja: str               # 例: "画面ど真ん中", "画面右寄り上部"
    zone_en: str               # 例: "dead-center on canvas", "upper-right canvas"
    has_pulse_call: bool
    has_event_burst: bool
    spam: bool

    def to_dict(self) -> dict:
        return {
            "active": self.active,
            "live_fresh": self.live_fresh,
            "source": self.source,
            "period_ms": self.period_ms,
            "last_pulse_ms": self.last_pulse_ms,
            "pulse_count": self.pulse_count,
            "pulse_x": round(self.pulse_x, 1),
            "pulse_y": round(self.pulse_y, 1),
            "pulse_power": round(self.pulse_power, 2),
            "zone_ja": self.zone_ja,
            "zone_en": self.zone_en,
            "has_pulse_call": self.has_pulse_call,
            "has_event_burst": self.has_event_burst,
            "spam": self.spam,
        }


_STATIC_MOD_PERIOD_RE = re.compile(
    r"(?:\bt\b|elapsed|sec|time)\s*%\s*([0-9]+(?:\.[0-9]+)?)\b"
    r"|Math\.floor\s*\(\s*(?:\bt\b|elapsed|sec|time)\s*/\s*([0-9]+(?:\.[0-9]+)?)\s*\)"
)
_STATIC_PULSE_CALL_RE = re.compile(
    r"STAGE\s*\.\s*pulse\s*\(\s*([^,)]+)?(?:,\s*([^,)]+))?(?:,\s*([^)]+))?\)"
)
_STATIC_EVENT_BURST_RE = re.compile(
    r"\b(?:STATE\.events|cameraShake|flash|burst|eruption|shockwave)\b", re.IGNORECASE
)


def _describe_canvas_zone(x: float, y: float) -> tuple[str, str]:
    """624x500 キャンバス上の STAGE.pulse 座標を観客が一目で分かる位置表現へ変換する。"""
    if x < 205.0:
        hz_ja, hz_en = "左寄り", "left side"
    elif x > 419.0:
        hz_ja, hz_en = "右寄り", "right side"
    else:
        hz_ja, hz_en = "中央", "center"
    if y < 165.0:
        vt_ja, vt_en = "上部", "upper"
    elif y > 340.0:
        vt_ja, vt_en = "足元", "lower"
    else:
        vt_ja, vt_en = "ど真ん中", "middle"
    if hz_ja == "中央" and vt_ja == "ど真ん中":
        return "画面ど真ん中", "dead-center on canvas"
    if vt_ja == "ど真ん中":
        return f"画面{hz_ja}", f"{hz_en} of the canvas"
    if hz_ja == "中央":
        return f"画面{vt_ja}", f"{vt_en} canvas"
    return f"画面{hz_ja}{vt_ja}", f"{vt_en}-{hz_en.split()[0]} canvas"


def analyze_visual_pulse_sync(
    work: Path | str | None = None,
    code: str = "",
    *,
    now_ms: int | None = None,
) -> VisualPulseSync:
    """ライブ `<work>/browser_src/pulse_sync.json` と JS 静的周期 (`t % P`, `STAGE.pulse`) を統合解析する。"""
    import json as _json
    import time as _time

    cur_ms = int(now_ms if now_ms is not None else (_time.time() * 1000))
    src_code = code or ""
    has_pulse_call = bool(_STATIC_PULSE_CALL_RE.search(src_code))
    has_event_burst = bool(_STATIC_EVENT_BURST_RE.search(src_code))

    static_periods_ms: list[int] = []
    for m in _STATIC_MOD_PERIOD_RE.finditer(src_code):
        raw = m.group(1) or m.group(2) or ""
        try:
            val_s = float(raw)
        except ValueError:
            continue
        if 1.8 <= val_s <= 10.0:
            static_periods_ms.append(int(round(val_s * 1000.0)))
    climax_candidates = [p for p in static_periods_ms if 3200 <= p <= 7200]
    static_period_ms = climax_candidates[0] if climax_candidates else (static_periods_ms[0] if static_periods_ms else 0)

    st_x, st_y, st_pw = 312.0, 250.0, 1.0
    pm = _STATIC_PULSE_CALL_RE.search(src_code)
    if pm:
        for idx_arg, default_v, lo_v, hi_v in (
            (1, 312.0, 0.0, 624.0),
            (2, 250.0, 0.0, 500.0),
            (3, 1.0, 0.05, 4.0),
        ):
            tok = (pm.group(idx_arg) or "").strip()
            try:
                parsed = float(tok)
                val_c = max(lo_v, min(hi_v, parsed))
            except ValueError:
                val_c = default_v
            if idx_arg == 1:
                st_x = val_c
            elif idx_arg == 2:
                st_y = val_c
            else:
                st_pw = val_c

    live_fresh = False
    live_count = 0
    live_last_ms = 0
    live_period_ms = 0
    live_x, live_y, live_pw = st_x, st_y, st_pw
    live_spam = False
    if work is not None:
        pfile = Path(work) / "browser_src" / "pulse_sync.json"
        try:
            if pfile.is_file():
                data = _json.loads(pfile.read_text(encoding="utf-8"))
                if isinstance(data, dict):
                    upd_ms = int(data.get("updated_ms") or (int(data.get("ts") or 0) * 1000))
                    last_ts = int(float(data.get("last_ts_ms") or 0))
                    cnt = int(float(data.get("count") or 0))
                    age_ms = cur_ms - max(upd_ms, last_ts)
                    if cnt > 0 and 0 <= age_ms <= 30_000:
                        live_fresh = True
                        live_count = cnt
                        live_last_ms = last_ts
                        live_period_ms = int(round(float(data.get("period_ms") or 0)))
                        live_x = max(0.0, min(624.0, float(data.get("x") if data.get("x") is not None else st_x)))
                        live_y = max(0.0, min(500.0, float(data.get("y") if data.get("y") is not None else st_y)))
                        live_pw = max(0.05, min(4.0, float(data.get("power") if data.get("power") is not None else st_pw)))
                        live_spam = bool(data.get("spam"))
        except (OSError, ValueError, TypeError):
            pass

    period_ms = 0
    if live_fresh and 1500 <= live_period_ms <= 10_000:
        period_ms = live_period_ms
    elif static_period_ms > 0:
        period_ms = static_period_ms
    elif live_fresh or has_pulse_call:
        period_ms = 5000

    px = live_x if live_fresh else st_x
    py = live_y if live_fresh else st_y
    ppw = live_pw if live_fresh else st_pw
    zone_ja, zone_en = _describe_canvas_zone(px, py)

    has_static = bool(has_pulse_call or (static_period_ms > 0 and has_event_burst))
    if live_fresh and has_static:
        source = "live+static"
    elif live_fresh:
        source = "live"
    elif has_static:
        source = "static"
    else:
        source = "none"
    active = bool(live_fresh or has_static)
    return VisualPulseSync(
        active=active,
        live_fresh=live_fresh,
        source=source,
        period_ms=period_ms,
        last_pulse_ms=live_last_ms if live_fresh else 0,
        pulse_count=live_count,
        pulse_x=px,
        pulse_y=py,
        pulse_power=ppw,
        zone_ja=zone_ja,
        zone_en=zone_en,
        has_pulse_call=has_pulse_call,
        has_event_burst=has_event_burst,
        spam=live_spam,
    )


def plan_beat(
    turn_idx: int,
    total_turns: int,
    role: str | None,
    *,
    speaker_key: str = "maru3",
    lines_ja: list[str] | None = None,
    prev_partner_en: str = "",
    prev_partner_ja: str = "",
    topic: str = "",
    code_anchors: list[str] | None = None,
    last_fumble: str = "",
    nori_already_used: bool = False,
    piece_title_ja: str = "",
    piece_goal_en: str = "",
    code_lines: int = 0,
    line_target: int = 0,
    piece_turn: int = 0,
    max_turns: int = 16,
    pulse_sync: VisualPulseSync | None = None,
) -> BeatPlan:
    """ラウンド内の位置と役から、漫才の6真髄（立ち話3度ズレ・0.1秒先代弁・呼吸の音楽・相方愛・見立て芸・一見さん3秒訴求）
    および成果コンテンツ 4〜6秒クライマックス (`STAGE.pulse`) との視覚×漫才シンクロ芸を決定する。"""
    tot = max(1, int(total_turns or 8))
    idx = max(0, min(int(turn_idx or 0), tot - 1))
    raw_role = (role or "boke").strip().lower()
    is_boke = raw_role in ("boke", "drawer", "ボケ")
    recent_list = list(lines_ja or [])
    hook = extract_hook_keyword(recent_list, topic)
    warp = extract_boke_warp(prev_partner_en, prev_partner_ja)
    anchors = [a for a in (code_anchors or []) if a][:3]
    mit_en, mit_ja = translate_anchor_to_mitate(anchors[0]) if anchors else ("", "")
    anchor_clause = (
        f" Visually roast `{anchors[0]}` on screen as {mit_en} (never recite raw code identifiers aloud like a programmer!)."
        if (anchors and mit_en) else ""
    )
    mitate_ja_clause = (
        f"画面の専門用語は棒読みせず「{mit_ja}」のような身近な見立てで語れ。"
        if mit_ja else "抽象論や専門用語の棒読みは避け、食べもんや商店街・銭湯の目に見える光景で語れ。"
    )
    hook_clause_en = f" Echo the earlier hook '{hook}' with a fresh twist." if hook else ""
    hook_ja_ref = f"「{hook}」" if hook else "序盤のボケ"
    warp_ja_ref = f"「{warp}」" if (warp and not re.search(r"[A-Za-z]", warp)) else "相方のズレた主張"
    warp_clause_en = (
        f" Voice the audience's exact unspoken reaction to '{warp}' 0.1s before they think it, "
        "snapping back to normal coordinates with one vivid everyday noun!"
        if warp else
        " Voice the audience's unspoken 'Wait, what?!' 0.1s ahead of them using one concrete everyday comparison!"
    )
    chem_clause = " " + build_chemistry_context(speaker_key, role, last_fumble=last_fumble)
    stakes_en, stakes_ja = build_live_appeal_stakes(
        piece_title_ja=piece_title_ja,
        piece_goal_en=piece_goal_en,
        code_lines=code_lines,
        line_target=line_target,
        piece_turn=piece_turn,
        max_turns=max_turns,
        last_fumble=last_fumble,
        topic=topic,
    )
    pillow = pick_standing_talk_pillow(speaker_key, recent_list)

    if tot <= 2:
        if idx == 0:
            return BeatPlan(
                stage="tsukami", turn_idx=idx, total_turns=tot,
                firepower_tier=1 if is_boke else 2, tendon_step=0,
                tendon_rate=1.00, gap_ms=-45 if is_boke else -65, nori_tsukkomi=False,
                aizuchi_cue=pick_aizuchi_cue(speaker_key, "tsukami", is_boke),
                en_director_note=(
                    "Stage Beat [TSUKAMI - STANDING-TALK ILLUSION]: Begin mid-conversation like a casual backstage chat "
                    "with a tiny 3-degree warp from common sense — zero scripted stiffness."
                    + stakes_en + anchor_clause + chem_clause
                ),
                ja_translator_note=(
                    f" Open naturally like casual standing-talk at a single center mic (e.g. starting softly with {pillow}). "
                    "ボケ役なので自分でツッコまず、少しズレた見栄や体験談を堂々と言い切れ。"
                ),
                autonomy_beat_note_ja=f"{stakes_ja}（開幕掴み：立ち話の延長で日常から3度ズレた見栄を堂々と張れ）",
            )
        return BeatPlan(
            stage="ochi_callback", turn_idx=idx, total_turns=tot,
            firepower_tier=3 if is_boke else 4, tendon_step=0,
            tendon_rate=1.06, gap_ms=-125, nori_tsukkomi=False,
            aizuchi_cue=pick_aizuchi_cue(speaker_key, "ochi_callback", is_boke),
            en_director_note="Stage Beat [OCHI]: Land one clean audience-proxy punchline and end crisp right on the punch." + hook_clause_en,
            ja_translator_note=(
                " For this closing line, cut off crisply right on the punchline (under 28 chars) with zero trailing commentary. "
                f"{hook_ja_ref}を日常名詞でズバッと斬ってスパッと止めろ。"
            ),
            autonomy_beat_note_ja=f"（最終オチ回収：{hook_ja_ref}を28字以内の大阪弁ツッコミでスパッと斬って締めろ）",
        )

    pos = idx / float(max(1, tot - 1))

    # Stage 1: TSUKAMI (Standing-talk illusion + 3-second cold-viewer stakes + gentle Tier 2 reception)
    if idx == 0 or (idx == 1 and tot >= 5):
        aiz = pick_aizuchi_cue(speaker_key, "tsukami", is_boke)
        if is_boke:
            return BeatPlan(
                stage="tsukami", turn_idx=idx, total_turns=tot,
                firepower_tier=1, tendon_step=0, tendon_rate=1.00, gap_ms=-45,
                nori_tsukkomi=False, aizuchi_cue=aiz,
                en_director_note=(
                    "Stage Beat [1/5 TSUKAMI - STANDING-TALK ILLUSION]: Start mid-chat as if continuing a casual backstage "
                    "remark from 10 seconds ago, introducing just a 3-degree tilt from normal logic."
                    + stakes_en + anchor_clause + chem_clause
                ),
                ja_translator_note=(
                    f" Sound like a spontaneous standing-talk remark at the center mic (you may lead naturally with {pillow}), never a rehearsed speech. "
                    f"ボケ役なので自分で「なんでやねん」とツッコまず、大真面目な確信口調で3度ズレた見栄や主張を言い切れ。{mitate_ja_clause}"
                ),
                autonomy_beat_note_ja=f"{stakes_ja}（開幕掴みボケ：立ち話の入りで堂々と3度ズレた大風呂敷を広げろ）",
            )
        return BeatPlan(
            stage="tsukami", turn_idx=idx, total_turns=tot,
            firepower_tier=2, tendon_step=0, tendon_rate=1.00, gap_ms=220,
            nori_tsukkomi=False, aizuchi_cue=aiz,
            en_director_note=(
                "Stage Beat [1/5 TSUKAMI - Firepower 2/5 AUDIENCE PROXY]: Pause a quarter-beat as if blinking at what you just heard, "
                "then point out that 3-degree oddity lightly ('Hold on, what?') so the room smiles with you."
                + stakes_en + warp_clause_en
            ),
            ja_translator_note=(
                f" 【開幕の受けツッコミ（火力2/5）】優等生な相槌や説明で流さず、{warp_ja_ref}に対して"
                "『えっちょっと待て、それ〇〇ちゃうんか！』と客席の最初の違和感を親しみある日常語で軽く突け。"
            ),
            autonomy_beat_note_ja=f"{stakes_ja}（開幕受けツッコミ：{warp_ja_ref}の違和感を客席の代わりに軽く具体的に突け）",
        )

    # Stage 5: OCHI_CALLBACK (Foreshadow callback + affectionate duo snap-cut)
    if idx >= tot - 1 or (tot >= 6 and idx == tot - 2 and is_boke):
        aiz = pick_aizuchi_cue(speaker_key, "ochi_callback", is_boke)
        if is_boke and idx < tot - 1:
            return BeatPlan(
                stage="ochi_callback", turn_idx=idx, total_turns=tot,
                firepower_tier=2, tendon_step=0, tendon_rate=1.04, gap_ms=-55,
                nori_tsukkomi=False, aizuchi_cue=aiz,
                en_director_note=(
                    "Stage Beat [5/5 PRE-OCHI CALLBACK]: Bring back the opening premise one last endearingly hopeless time "
                    "to tee up your partner's closing cut."
                    + hook_clause_en + chem_clause
                ),
                ja_translator_note=(
                    f" 【オチ直前の最終ボケパス】自分でオチをつけず、{hook_ja_ref}を懲りずにもう一度だけ大真面目に蒸し返して"
                    "相方が一刀両断しやすい絶好のボケ球を投げろ。"
                ),
                autonomy_beat_note_ja=f"（オチ前最終ボケ：{hook_ja_ref}を懲りずにもう一度蒸し返して相方の最終ツッコミへパスしろ）",
            )
        return BeatPlan(
            stage="ochi_callback", turn_idx=idx, total_turns=tot,
            firepower_tier=4, tendon_step=0, tendon_rate=1.08, gap_ms=-135,
            nori_tsukkomi=False, aizuchi_cue=aiz,
            en_director_note=(
                "Stage Beat [5/5 OCHI PAYOFF]: Call back the opening hook in one razor-sharp, affectionate closing retort "
                "that voices the audience's final laugh — end crisp right on the punch!"
                + hook_clause_en
            ),
            ja_translator_note=(
                " For this final closing punchline, keep it extra crisp (under 28 chars, e.g. 〜ちゃうわ、もうええわ！ / しゃあないやっちゃな！) "
                f"and end crisp right on the punch. {hook_ja_ref}を回収して余韻ゼロでスパッと切れ。"
            ),
            autonomy_beat_note_ja=f"（最終オチ回収：{hook_ja_ref}を回収し28字以内のキレ味鋭い大阪弁ツッコミと「もうええわ！」でスパッと締めろ）",
        )

    ps_clean = pulse_sync if (pulse_sync is not None and pulse_sync.active and not pulse_sync.spam) else None
    ps_spam = pulse_sync if (pulse_sync is not None and pulse_sync.active and pulse_sync.spam) else None
    ps_period_s = round((pulse_sync.period_ms / 1000.0), 1) if (pulse_sync is not None and pulse_sync.period_ms > 0) else 5.0
    ps_zone_ja = pulse_sync.zone_ja if pulse_sync is not None else "画面ど真ん中"
    ps_zone_en = pulse_sync.zone_en if pulse_sync is not None else "dead-center on canvas"

    # Stage 4: YAMABA_MA (Audience-imagination blank pause +460ms -> -145ms Tier 5 explosive coordinate reset + Visual Pulse Sync)
    is_yamaba = (tot >= 6 and idx in (tot - 4, tot - 3)) or (tot < 6 and idx == tot - 2)
    if is_yamaba:
        aiz = pick_aizuchi_cue(speaker_key, "yamaba_ma", is_boke)
        if is_boke:
            boke_gap = 520 if (ps_clean is not None and ps_clean.period_ms >= 4000) else 460
            vis_boke_en = (
                f" [VISUAL-MANZAI CLIMAX SYNC]: The live canvas fires a {ps_period_s:.1f}s shockwave flash at {ps_zone_en} — "
                "claim with deadpan pride that this periodic visual burst is the screen itself applauding your crooked masterpiece right on cue!"
                if ps_clean is not None else ""
            )
            vis_boke_ja = (
                f" さらに約{ps_period_s:.1f}秒おきに{ps_zone_ja}がドカンと光る衝撃波を指差し、"
                "『ほら見ぃ、画面までワシの職人芸に拍手しとる証拠や。』と自分の手柄にこじつけて真顔で言い切れ。"
                if ps_clean is not None else ""
            )
            vis_boke_auto = (
                f"（山場の真顔大ボケ・視覚×漫才シンクロ：約{ps_period_s:.1f}秒周期で{ps_zone_ja}が光る衝撃波を『画面がワシの芸に拍手しとる証拠や』と真顔で言い切れ）"
                if ps_clean is not None else "（山場の真顔大ボケ：一拍溜めてから一番ぶっ飛んだ極論を大真面目な確信顔で言い切れ）"
            )
            return BeatPlan(
                stage="yamaba_ma", turn_idx=idx, total_turns=tot,
                firepower_tier=2, tendon_step=0, tendon_rate=0.96, gap_ms=boke_gap,
                nori_tsukkomi=False, aizuchi_cue=aiz,
                en_director_note=(
                    "Stage Beat [4/5 CLIMAX DEADPAN SNOWBALL]: Leave a calm deadpan pause, then push your crooked 3-degree logic "
                    "all the way to its most gloriously absurd extreme with a completely straight face."
                    + vis_boke_en + anchor_clause + chem_clause
                ),
                ja_translator_note=(
                    " 【山場の真顔大ボケ（溜めの間）】絶対に自分でツッコんだり疑問形にせず、一番ぶっ飛んだ極論を"
                    f"『……せやから〇〇が世界の常識やで。』と真顔の確信トーンで言い切って客席に空白の間を作れ。{mitate_ja_clause}{vis_boke_ja}"
                ),
                autonomy_beat_note_ja=vis_boke_auto,
            )
        tsk_gap = -175 if ps_clean is not None else -145
        vis_tsk_en = (
            f" [SHOCKWAVE COUNTER-SLAP SYNC]: Ride the exact {ps_period_s:.1f}s visual burst at {ps_zone_en} as your punchline impact — "
            "roast that flash not as applause, but as their rickety street-stall contraption blowing its bottom out!"
            if ps_clean is not None else (
                f" [PULSE-SPASM ROAST]: The canvas is twitching with hyper-rapid pulses at {ps_zone_en} — "
                "roast it like a hiccuping goldfish and demand one clean 5-second climax punch!"
                if ps_spam is not None else ""
            )
        )
        vis_tsk_ja = (
            f" ちょうど{ps_zone_ja}で弾ける約{ps_period_s:.1f}秒周期の衝撃波にハリセンをピタリと重ね、"
            "『拍手ちゃうわ、カラクリ屋台の底が抜けて火花散っとるだけやないかい！』と視覚爆発ごと一刀両断しろ。"
            if ps_clean is not None else (
                f" {ps_zone_ja}がしゃっくりみたいに小刻みにビクビク痙攣しとるのを『金魚のしゃっくりか！』と豪快にツッコめ。"
                if ps_spam is not None else ""
            )
        )
        vis_tsk_auto = (
            f"（山場ツッコミ最大火力5/5・視覚×漫才シンクロ：{ps_zone_ja}の約{ps_period_s:.1f}秒衝撃波とハリセンを完全同期させ『拍手ちゃうわ、屋台の底が抜けとるだけや！』と{warp_ja_ref}を一刀両断しろ）"
            if ps_clean is not None else (
                f"（山場ツッコミ最大火力5/5：{ps_zone_ja}のパルス連打痙攣を『しゃっくり出た金魚か！』と{warp_ja_ref}ごと一刀両断しろ）"
                if ps_spam is not None else f"（山場ツッコミ最大火力5/5：客席が噴き出す0.1秒先に{warp_ja_ref}を強烈な日常名詞例えで一刀両断しろ）"
            )
        )
        return BeatPlan(
            stage="yamaba_ma", turn_idx=idx, total_turns=tot,
            firepower_tier=5, tendon_step=3, tendon_rate=1.20, gap_ms=tsk_gap,
            nori_tsukkomi=False, aizuchi_cue=aiz,
            en_director_note=(
                "Stage Beat [4/5 CLIMAX TSUKKOMI - Firepower 5/5 MAX AUDIENCE PROXY]: Cut in 0.1s before the audience bursts! "
                "Name the exact absurd picture and slam reality back into place with affectionate exasperation!"
                + warp_clause_en + vis_tsk_en
            ),
            ja_translator_note=(
                " For this climax tsukkomi, unleash full Osaka stage energy naming the exact absurdity "
                f"(e.g. どこの〇〇やねん！ / お前が一番〇〇やないかい！). {warp_ja_ref}を日常名詞一発で豪快に叩き斬れ。{vis_tsk_ja}"
            ),
            autonomy_beat_note_ja=vis_tsk_auto,
        )

    # Stage 3: TENDON_ACCEL (Jazz interplay acceleration + Mid-round Stakes Re-hook + Nori-Tsukkomi pivot)
    if pos >= 0.42:
        rel = max(0, idx - max(2, int(tot * 0.40)))
        step = min(3, 1 + rel // 2)
        t_rate = (1.05, 1.12, 1.18)[step - 1]
        t_gap = (-95, -120, -135)[step - 1]
        aiz = pick_aizuchi_cue(speaker_key, "tendon_accel", is_boke)
        mid_stakes_en = stakes_en if step == 1 else ""
        mid_stakes_ja = stakes_ja if step == 1 else ""
        spam_roast_en = (
            f" [PULSE-SPASM ROAST]: On screen at {ps_zone_en}, pulses are firing way too fast like a shivering chihuahua — "
            "roast that twitchy rhythm so the coder spaces it out to a proper 5-second climax!"
            if (not is_boke and ps_spam is not None and step == 1) else ""
        )
        spam_roast_ja = (
            f" {ps_zone_ja}が小刻みにビクビク光りすぎとるのを『しゃっくり出た金魚みたいに痙攣しとるやないか！』とツッコめ。"
            if (not is_boke and ps_spam is not None and step == 1) else ""
        )
        if is_boke:
            return BeatPlan(
                stage="tendon_accel", turn_idx=idx, total_turns=tot,
                firepower_tier=2, tendon_step=step, tendon_rate=t_rate, gap_ms=max(-85, t_gap + 25),
                nori_tsukkomi=False, aizuchi_cue=aiz,
                en_director_note=(
                    f"Stage Beat [3/5 TENDON SNOWBALL x{step}]: Compound the running gag one notch further like a jazz solo "
                    "picking up speed, using a vivid everyday Osaka comparison."
                    + mid_stakes_en + hook_clause_en + anchor_clause
                ),
                ja_translator_note=(
                    f" 【中盤・天丼かぶせボケ x{step}】{hook_ja_ref}にもう一段だけ輪をかけた無茶な見立てをかぶせろ。"
                    f"ボケ役なので自分でツッコまず得意げに言い切れ。{mitate_ja_clause}"
                ),
                autonomy_beat_note_ja=f"{mid_stakes_ja}（中盤天丼かぶせボケ：{hook_ja_ref}をさらに一段エスカレートさせて得意げにかぶせろ）",
            )
        use_nori = (not nori_already_used) and (step >= 2 or pos >= 0.50)
        if use_nori:
            return BeatPlan(
                stage="tendon_accel", turn_idx=idx, total_turns=tot,
                firepower_tier=4, tendon_step=step, tendon_rate=max(1.12, t_rate), gap_ms=-90,
                nori_tsukkomi=True, aizuchi_cue=aiz,
                en_director_note=(
                    "Stage Beat [3/5 NORI-TSUKKOMI JAZZ PIVOT]: Get swept into your partner's rhythm and agree warmly for half a beat "
                    "('Right, right, that sounds great—'), freeze in sudden realization, then snap ('—wait, NO IT DOESN'T!')."
                    + warp_clause_en + spam_roast_en
                ),
                ja_translator_note=(
                    " Express this as classic Osaka Nori-Tsukkomi in ONE sentence: warmly play along before a comma, "
                    f"then pivot sharply with 「って、」 into a specific retort (e.g. そうそう、〜って、どこの〇〇やねん！).{spam_roast_ja}"
                ),
                autonomy_beat_note_ja=f"（中盤ノリツッコミ：1文の前半で{warp_ja_ref}に楽しそうにノッてから「って、〇〇ちゃうわ！」と急反転しろ）",
            )
        return BeatPlan(
            stage="tendon_accel", turn_idx=idx, total_turns=tot,
            firepower_tier=3 + (1 if step >= 2 else 0), tendon_step=step,
            tendon_rate=t_rate, gap_ms=t_gap, nori_tsukkomi=False, aizuchi_cue=aiz,
            en_director_note=(
                f"Stage Beat [3/5 TENDON TSUKKOMI x{step} - Firepower 4/5]: Ride the backbeat and cut in briskly before your partner "
                "settles, naming the recurring absurdity with crisp Osaka rhythm!"
                + mid_stakes_en + warp_clause_en + spam_roast_en
            ),
            ja_translator_note=(
                f" 【中盤テンポ加速ツッコミ（火力4/5）】食い気味のリズムで{warp_ja_ref}を具体的な日常名詞（例：商店街の〇〇か！）に例えてテンポよく斬れ。{spam_roast_ja}"
            ),
            autonomy_beat_note_ja=f"{mid_stakes_ja}（中盤加速ツッコミ：食い気味のリズムで{warp_ja_ref}を身近な日常名詞に例えて斬れ）",
        )

    # Stage 2: RIKUTSU_BOSO (3-degree warp snowball + CLoT everyday Osaka mitate metaphor)
    aiz = pick_aizuchi_cue(speaker_key, "rikutsu_boso", is_boke)
    if is_boke:
        return BeatPlan(
            stage="rikutsu_boso", turn_idx=idx, total_turns=tot,
            firepower_tier=1, tendon_step=0, tendon_rate=1.02, gap_ms=-45,
            nori_tsukkomi=False, aizuchi_cue=aiz,
            en_director_note=(
                "Stage Beat [2/5 3-DEGREE LOGIC SNOWBALL + METAPHOR LEAP]: Defend your slightly warped premise with earnest "
                "crooked logic, comparing it to an everyday Osaka scene (bathhouse, sushi belt, train gate, or shopping arcade)."
                + anchor_clause + chem_clause
            ),
            ja_translator_note=(
                " 【展開・屁理屈ボケ膨らまし】もっともらしい顔で自分勝手な職人理論を展開しろ。"
                f"自分でツッコまず堂々と言い切り、{mitate_ja_clause}"
            ),
            autonomy_beat_note_ja="（展開・屁理屈ボケ：銭湯や回転寿司など大阪の日常風景に見立てて自分勝手な職人理論を堂々と広げろ）",
        )
    return BeatPlan(
        stage="rikutsu_boso", turn_idx=idx, total_turns=tot,
        firepower_tier=3, tendon_step=0, tendon_rate=1.04, gap_ms=-95,
        nori_tsukkomi=False, aizuchi_cue=aiz,
        en_director_note=(
            "Stage Beat [2/5 AUDIENCE-PROXY TSUKKOMI - Firepower 3/5]: Translate the audience's exact 'Hold on, that metaphor is backwards!' "
            "into one crisp mid-strength Osaka retort naming the everyday object."
            + warp_clause_en
        ),
        ja_translator_note=(
            f" 【展開・座標復元ツッコミ（火力3/5）】理屈を説明せず、{warp_ja_ref}のズレを身近な日常名詞ひとつ（例：〇〇屋の発想ちゃうねん！）で気持ちよく引き戻せ。"
        ),
        autonomy_beat_note_ja=f"（展開ツッコミ：{warp_ja_ref}の屁理屈を説明せず身近な日常名詞ひとつで常識へ引き戻せ）",
    )


# ---------------------------------------------------------------------------
# SemEval-2026 Anti-Suberi Gate + Bare Generic Tsukkomi Filter
# ---------------------------------------------------------------------------

_META_LAUGH_TAIL_RE = re.compile(
    r"(?:\s*[（(]\s*(?:笑|爆笑|苦笑|冗談|ウソ|嘘|ボケ|ツッコミ)\s*[)）]"
    r"|\s*(?:なんちゃって|冗談やけどな?|冗談ですけど|ボケやで|ジョークやで|ウソやけどな?)[。！？!?]*"
    r"|(?<=[。！？!?])\s*[wｗ]{1,6})\s*$"
)

_SELF_EXPLAIN_TAIL_RE = re.compile(
    r"^(.{4,}?[！？!?。])\s*"
    r"(?:つまり|要するに|というのは|なぜなら|なぜかというと|言い換えると|解説すると|どういうことかというと|"
    r"というのは冗談で|冗談やけど|冗談ですけど|ウソやけど|ボケてみた|ツッコんでみた|笑うとこやで|"
    r"意味わかる\s*[？?]|今のボケやで).*$"
)

_EN_SELF_EXPLAIN_TAIL_RE = re.compile(
    r"^(.{6,}?[.!?])\s*"
    r"(?:That(?:'s| is) funny because|Get it\??|Just kidding|I(?:'m| am) joking|"
    r"In other words,|What I mean is|Because,?\s+you see,).*$",
    re.I,
)
_EN_LAUGH_TAG_RE = re.compile(r"\s*\((?:laughs?|chuckles?|jk|just kidding|joke)\)\.?\s*$", re.I)


def trim_self_explanation(ja: str) -> str:
    """SemEval-2026 Automatic Failure #1 対策: オチの後に付いた自己解説・（笑）・種明かしを外科切除する。"""
    s = (ja or "").strip()
    if not s:
        return ""
    for _ in range(2):
        s2 = _META_LAUGH_TAIL_RE.sub("", s).strip()
        m = _SELF_EXPLAIN_TAIL_RE.match(s2)
        if m:
            s2 = m.group(1).strip()
        if s2 == s:
            break
        s = s2
    return s


def trim_en_self_explanation(en: str) -> str:
    """英語生成段階でもオチ後の "Get it?" / "That's funny because..." / "(laughs)" を外科切除する。"""
    s = (en or "").strip()
    if not s:
        return ""
    s = _EN_LAUGH_TAG_RE.sub("", s).strip()
    m = _EN_SELF_EXPLAIN_TAIL_RE.match(s)
    if m:
        s = m.group(1).strip()
    return s


_BARE_GENERIC_TSUKKOMI = {
    "なんでやねん",
    "いやなんでやねん",
    "おいなんでやねん",
    "おかしいやろ",
    "いやおかしいやろ",
    "どういうことやねん",
    "どういうことや",
    "ちょっと待て",
    "ちょっとまて",
    "アホか",
    "あほか",
    "嘘つけ",
    "うそつけ",
    "もうええわ",
}


def generic_tsukkomi_reason(ja: str, prev_other_ja: str | None, role: str | None) -> str | None:
    """真髄②: 相方が具体的なボケを投げたのに、具体名詞ゼロの空疎な『なんでやねん！』単発で逃げた場合を検知する。"""
    raw_role = (role or "").strip().lower()
    if raw_role not in ("tsukkomi", "watcher", "ツッコミ"):
        return None
    prev_clean = ((prev_other_ja or "").split("｜", 1)[0]).strip()
    if len(prev_clean) < 10:
        return None
    base = (ja or "").split("｜", 1)[0].strip()
    norm = re.sub(r"[\s、。！？!?…ー〜~「」『』（）()]+", "", base)
    changed = True
    while changed:
        changed = False
        for spk in ("おい", "いや", "ちょっと", "ほな", "これ", "それ", "PC", "Mac", "お前", "あんた", "ワシ", "ボク"):
            if norm.startswith(spk):
                norm = norm[len(spk):]
                changed = True
    if norm in _BARE_GENERIC_TSUKKOMI:
        return "generic_tsukkomi"
    return None


_CLICHE_ENDINGS = (
    "なんでやねん",
    "やないかい",
    "やないか",
    "おかしいやろ",
    "どういうことやねん",
    "どういうことや",
    "もうええわ",
    "知らんけど",
    "ちゃうやろ",
    "アホちゃうか",
    "怒るでしかし",
    "なるかい",
)


_HEAVY_2X_CLICHE_ENDINGS = frozenset((
    "なんでやねん",
    "おかしいやろ",
    "どういうことやねん",
    "どういうことや",
    "怒るでしかし",
    "知らんけど",
))

_BOKE_FORBIDDEN_TSUKKOMI_TAILS = (
    "なんでやねん",
    "どういうことやねん",
    "どういうことや",
    "おかしいやろ",
)

_LUKEWARM_POLITE_TSUKKOMI = frozenset((
    "すごいですね",
    "すごいやん",
    "いいですね",
    "ええですね",
    "なるほどですね",
    "なるほど",
    "さすがですね",
    "素晴らしいですね",
    "よくわかります",
    "頑張りましょう",
    "がんばりましょう",
))


def ending_signature(ja: str) -> str:
    """漫才の決め文末シグネチャを抽出する（該当しなければ空文字）。"""
    base = (ja or "").split("｜", 1)[0].strip()
    base = re.sub(r"[。！？!?…ー〜~\s「」『』（）()]+$", "", base)
    for sig in _CLICHE_ENDINGS:
        if base.endswith(sig):
            return sig
    return ""


def boke_role_blur_reason(ja: str, role: str | None) -> str | None:
    """真髄・輪郭保護: ボケ担当 (`boke`/`drawer`) が自分で『なんでやねん！』『どういうことやねん！』と
    ツッコミ語尾を奪ってコンビの役割輪郭を溶かす現象を検知する（1文内『って、』セルフノリツッコミは許容）。"""
    raw_role = (role or "").strip().lower()
    if raw_role not in ("boke", "drawer", "ボケ"):
        return None
    base = (ja or "").split("｜", 1)[0].strip()
    if "って、" in base:
        return None
    trimmed = re.sub(r"[。！？!?…ー〜~\s「」『』（）()]+$", "", base)
    for tail in _BOKE_FORBIDDEN_TSUKKOMI_TAILS:
        if trimmed.endswith(tail):
            return "boke_role_blur"
    return None


def lukewarm_tsukkomi_reason(ja: str, prev_other_ja: str | None, role: str | None) -> str | None:
    """真髄・底抜け防止: 相方のボケに対して優等生AIの感想（『すごいですね』『なるほどですね』等）で逃げるぬるい返答を弾く。"""
    raw_role = (role or "").strip().lower()
    if raw_role not in ("tsukkomi", "watcher", "ツッコミ"):
        return None
    prev_clean = ((prev_other_ja or "").split("｜", 1)[0]).strip()
    if len(prev_clean) < 8:
        return None
    base = (ja or "").split("｜", 1)[0].strip()
    norm = re.sub(r"[\s、。！？!?…ー〜~「」『』（）()]+", "", base)
    for spk in ("いや", "ほんま", "さすが", "やっぱり", "PC", "Mac", "あんた", "ボク", "ワシ"):
        if norm.startswith(spk):
            norm = norm[len(spk):]
    if norm in _LUKEWARM_POLITE_TSUKKOMI:
        return "lukewarm_tsukkomi"
    return None


def ending_cliche_reason(ja: str, same_speaker_recent: list[str], *, stage: str = "") -> str | None:
    """同一話者が強い決め文末（なんでやねん等）を2連続、または一般決め文末を3連続で繰り返したとき 'cliche_ending' を返す。"""
    sig = ending_signature(ja)
    if not sig or not same_speaker_recent:
        return None
    if sig == "もうええわ" and stage == "ochi_callback":
        return None
    prev1 = ending_signature(same_speaker_recent[-1])
    if sig in _HEAVY_2X_CLICHE_ENDINGS and prev1 == sig:
        return "cliche_ending"
    if len(same_speaker_recent) >= 2:
        prev2 = ending_signature(same_speaker_recent[-2])
        if prev1 == sig and prev2 == sig:
            return "cliche_ending"
    return None


_KNOWN_EMPTY_LATIN_KANJI: tuple[tuple[str, str], ...] = (
    ("溶鉄", "ようてつ"),
    ("溶鋼", "ようこう"),
    ("溶銑", "ようせん"),
    ("溶銅", "ようどう"),
    ("鍛鉄", "たんてつ"),
)

_RUST_PRENORM_KANJI: tuple[tuple[str, str], ...] = (
    *_KNOWN_EMPTY_LATIN_KANJI,
    ("落とし前", "おとしまえ"),
    ("おとし前", "おとしまえ"),
    ("殴り込み", "かちこみ"),
    ("文心局", "ぶんしんきょく"),
    ("画面運動率", "がめんうんどうりつ"),
    ("運動率", "うんどうりつ"),
    ("使用率", "しようりつ"),
    ("使用量", "しようりょう"),
    ("空き容量", "あきようりょう"),
    ("稼働時間", "かどうじかん"),
    ("同時視聴", "どうじしちょう"),
    ("登録者数", "とうろくしゃすう"),
    ("総再生数", "そうさいせいすう"),
    ("累計発話数", "るいけいはつわすう"),
    ("発話数", "はつわすう"),
    ("負荷", "ふか"),
    ("ヶ月", "かげつ"),
    ("ヵ月", "かげつ"),
    ("ヶ所", "かしょ"),
    ("ヵ所", "かしょ"),
    ("ヶ国", "かこく"),
    ("ヵ国", "かこく"),
    ("ヶ条", "かじょう"),
    ("ヵ条", "かじょう"),
    ("筋を通", "すじをとお"),
    ("スジを通", "すじをとお"),
    ("すじを通", "すじをとお"),
    ("を通そ", "をとおそ"),
    ("を通す", "をとおす"),
    ("を通し", "をとおし"),
    ("を通せ", "をとおせ"),
    ("を通さ", "をとおさ"),
    ("「筋」", "「すじ」"),
    ("『筋』", "『すじ』"),
    ("筋を", "すじを"),
)

_KANJI_CHAR_RE = re.compile(r"[\u3400-\u4dbf\u4e00-\u9fff\uf900-\ufaff々〆]")
_CF_READER_CACHE: dict[str, object] = {}


def pre_normalize_empty_latin_kanji(reading: str) -> str:
    """macOS `CFStringTokenizer` が非 NULL 空文字 `\"\"` を返して読み落ちさせる熟語（`溶鉄` 等）を
    スプール書き込み前に確定ひらがな読みへ展開する（表示側字幕はそのまま温存）。"""
    out = reading or ""
    for src, dst in _KNOWN_EMPTY_LATIN_KANJI:
        if src in out:
            out = out.replace(src, dst)
    return out


def _get_macos_cf_reader():
    if "fn" in _CF_READER_CACHE:
        return _CF_READER_CACHE["fn"]
    import sys
    if sys.platform != "darwin":
        _CF_READER_CACHE["fn"] = None
        return None
    try:
        import ctypes
        import ctypes.util

        cf_path = ctypes.util.find_library("CoreFoundation")
        if not cf_path:
            _CF_READER_CACHE["fn"] = None
            return None
        cf = ctypes.CDLL(cf_path)
        CFIndex = ctypes.c_long

        class _CFRange(ctypes.Structure):
            _fields_ = [("location", CFIndex), ("length", CFIndex)]

        cf.CFStringCreateWithCString.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_uint32]
        cf.CFStringCreateWithCString.restype = ctypes.c_void_p
        cf.CFStringGetLength.argtypes = [ctypes.c_void_p]
        cf.CFStringGetLength.restype = CFIndex
        cf.CFStringGetCString.argtypes = [ctypes.c_void_p, ctypes.c_char_p, CFIndex, ctypes.c_uint32]
        cf.CFStringGetCString.restype = ctypes.c_bool
        cf.CFStringCreateWithSubstring.argtypes = [ctypes.c_void_p, ctypes.c_void_p, _CFRange]
        cf.CFStringCreateWithSubstring.restype = ctypes.c_void_p
        cf.CFStringTokenizerCreate.argtypes = [ctypes.c_void_p, ctypes.c_void_p, _CFRange, ctypes.c_ulong, ctypes.c_void_p]
        cf.CFStringTokenizerCreate.restype = ctypes.c_void_p
        cf.CFStringTokenizerAdvanceToNextToken.argtypes = [ctypes.c_void_p]
        cf.CFStringTokenizerAdvanceToNextToken.restype = ctypes.c_ulong
        cf.CFStringTokenizerGetCurrentTokenRange.argtypes = [ctypes.c_void_p]
        cf.CFStringTokenizerGetCurrentTokenRange.restype = _CFRange
        cf.CFStringTokenizerCopyCurrentTokenAttribute.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
        cf.CFStringTokenizerCopyCurrentTokenAttribute.restype = ctypes.c_void_p
        cf.CFRelease.argtypes = [ctypes.c_void_p]
        cf.CFRelease.restype = None

        enc_utf8 = 0x08000100
        attr_latin = 1 << 16

        def _has_empty_latin_kanji(s: str) -> bool:
            if not s or not _KANJI_CHAR_RE.search(s):
                return False
            s_ref = cf.CFStringCreateWithCString(None, s.encode("utf-8"), enc_utf8)
            if not s_ref:
                return False
            try:
                n16 = cf.CFStringGetLength(s_ref)
                if n16 <= 0:
                    return False
                tok = cf.CFStringTokenizerCreate(None, s_ref, _CFRange(0, n16), 0, None)
                if not tok:
                    return False
                try:
                    buf = ctypes.create_string_buffer(1024)
                    while cf.CFStringTokenizerAdvanceToNextToken(tok) != 0:
                        rg = cf.CFStringTokenizerGetCurrentTokenRange(tok)
                        if rg.location < 0 or rg.length <= 0:
                            continue
                        sub_ref = cf.CFStringCreateWithSubstring(None, s_ref, rg)
                        if not sub_ref:
                            continue
                        try:
                            sub_txt = ""
                            if cf.CFStringGetCString(sub_ref, buf, 1024, enc_utf8):
                                sub_txt = buf.value.decode("utf-8", errors="ignore")
                        finally:
                            cf.CFRelease(sub_ref)
                        if not _KANJI_CHAR_RE.search(sub_txt):
                            continue
                        lat_ref = cf.CFStringTokenizerCopyCurrentTokenAttribute(tok, attr_latin)
                        if not lat_ref:
                            return True
                        try:
                            lat_txt = ""
                            if cf.CFStringGetCString(lat_ref, buf, 1024, enc_utf8):
                                lat_txt = buf.value.decode("utf-8", errors="ignore")
                        finally:
                            cf.CFRelease(lat_ref)
                        if not lat_txt.strip():
                            return True
                    return False
                finally:
                    cf.CFRelease(tok)
            finally:
                cf.CFRelease(s_ref)

        _CF_READER_CACHE["fn"] = _has_empty_latin_kanji
        return _has_empty_latin_kanji
    except Exception:
        _CF_READER_CACHE["fn"] = None
        return None


def _has_non_jis_kanji(s: str) -> bool:
    for ch in s:
        if ch in ("找", "个"):
            return True
        if _KANJI_CHAR_RE.match(ch):
            try:
                ch.encode("iso2022_jp")
            except UnicodeEncodeError:
                return True
    return False


def kanji_reading_drop_reason(ja: str, *, allow_mix: bool = False) -> str | None:
    """`kanji_kana.rs` の事前置換を通した後の読み側に、macOS `CFStringTokenizer` が空文字 `\"\"` または
    NULL を返す未解決JIS漢字トークン（孤立『溶』等）が残っていれば `'kanji_reading_drop'` を返して合成前に再生成させる。
    `allow_mix=True`（銅鑼とパンダ有効時）の簡体字・非JIS漢字混入行は銅鑼演出へそのまま通す。"""
    raw = (ja or "").strip()
    if not raw:
        return None
    if allow_mix and _has_non_jis_kanji(raw):
        return None
    reading_side = raw.split("｜", 1)[1].strip() if "｜" in raw else raw
    norm = reading_side.replace("ヵ", "か").replace("ヶ", "が")
    for src, dst in _RUST_PRENORM_KANJI:
        if src in norm:
            norm = norm.replace(src, dst)
    if not _KANJI_CHAR_RE.search(norm):
        return None
    checker = _get_macos_cf_reader()
    if checker is not None and checker(norm):
        return "kanji_reading_drop"
    return None


def gei_quality_reason(
    ja: str,
    prev_other_ja: str | None,
    role: str | None,
    same_speaker_recent: list[str],
    *,
    stage: str = "",
    allow_mix: bool = False,
) -> str | None:
    """上方の『芸』統合検問: 漢字読み落ち事前阻止 → 空疎ツッコミ → 優等生ぬる相槌 → ボケ役割崩壊 → 決め語尾連打 の順で検査する。"""
    return (
        kanji_reading_drop_reason(ja, allow_mix=allow_mix)
        or generic_tsukkomi_reason(ja, prev_other_ja, role)
        or lukewarm_tsukkomi_reason(ja, prev_other_ja, role)
        or boke_role_blur_reason(ja, role)
        or ending_cliche_reason(ja, same_speaker_recent, stage=stage)
    )


_BLAND_EN_FILLER = frozenset((
    "basically", "overall", "functionality", "implementation", "interesting",
    "furthermore", "systematically", "effectively", "appropriately", "significant",
))
_VIVID_COMEDY_IMAGERY = frozenset((
    "ramen", "sushi", "bathhouse", "oden", "takoyaki", "pudding", "stove", "kettle",
    "laundry", "washing", "train", "stall", "neon", "tofu", "konnyaku", "pigeon",
    "freezer", "fridge", "umbrella", "arcade", "fan", "soup", "noodle", "octopus",
))


def score_comedy_candidate_en(en: str, partner_line: str = "", *, role: str = "", stage: str = "") -> float:
    """複数ボケ/ツッコミ英語候補から『一番絵が浮かんで笑いの落差が強い1本』を選ぶ芸スコアラー。"""
    txt = (en or "").strip()
    if not txt:
        return -99.0
    words = re.findall(r"[a-z0-9']+", txt.lower())
    if not words:
        return -99.0
    p_words = set(re.findall(r"[a-z0-9']+", (partner_line or "").lower()))
    c_set = set(words)
    novel = len(c_set - p_words) / max(1, len(c_set))
    wc = len(words)
    rhythm_bonus = 1.0 if 6 <= wc <= 16 else (0.55 if 4 <= wc <= 20 else 0.15)
    imagery_hits = min(2, len(c_set & _VIVID_COMEDY_IMAGERY))
    bland_hits = len(c_set & _BLAND_EN_FILLER)
    low_txt = txt.lower()
    twist_bonus = 0.25 if any(p in low_txt for p in ("like a ", "instead of", "not a ", "even though", "?!", "!")) else 0.0
    if stage == "ochi_callback" and wc <= 12:
        rhythm_bonus += 0.2
    raw_role = (role or "").strip().lower()
    if raw_role in ("tsukkomi", "watcher", "ツッコミ") and len(p_words) >= 13 and 4 <= wc <= 12:
        asymmetry_bonus = 0.22
    elif raw_role in ("boke", "drawer", "ボケ") and 10 <= wc <= 18:
        asymmetry_bonus = 0.12
    else:
        asymmetry_bonus = 0.0
    return novel + 0.35 * rhythm_bonus + 0.30 * imagery_hits + twist_bonus + asymmetry_bonus - 0.45 * bland_hits


_KUIGIMI_TSUKKOMI_HEAD = re.compile(
    r"^(?:なんで|なにいう|何言う|おい|ちょっと待|待て|アホか|あほか|ちゃう|違|どこが|誰が|やかまし|ええ加減|お前が一番)"
)
_DEADPAN_HEAD = re.compile(r"^(?:……|…|\.\.\.|・・・|ーー)")
_DOUBLE_TAKE_HEAD = re.compile(r"^(?:えっ?[、？?]|ん[？?]|いや待て、|ちょっと待て、|はあ[？?])")


def refine_ja_timing_gap(speaker: str, ja_text: str, planned_gap_ms: int, prev_partner_ja: str = "") -> int:
    """計画されたビート間を、実際の関西弁の呼吸（食い気味裏拍 vs 客に想像させる空白の間）へ微調整する。"""
    clean = (ja_text or "").split("｜", 1)[0].strip()
    if not clean:
        return max(-220, min(1200, int(planned_gap_ms)))
    if _DEADPAN_HEAD.match(clean):
        return max(int(planned_gap_ms), 480)
    # 客の脳内にツッコミを湧かせる「二度見の空白の間」: 相方が真顔（句点）でボケ、こちらが「えっ、」と呆気に取られた瞬間
    prev_clean = (prev_partner_ja or "").split("｜", 1)[0].strip()
    if _DOUBLE_TAKE_HEAD.match(clean) and not clean.endswith(("！", "!")) and not prev_clean.endswith(("！", "!")):
        return max(int(planned_gap_ms), 240)
    if ("って、" in clean or "って、" in clean.replace(" ", "")) and clean.endswith(("！", "!", "かい", "ねん")):
        return min(int(planned_gap_ms), -80)
    if clean.endswith(("！？", "?!", "！！", "!!")) and len(clean) <= 30:
        return min(int(planned_gap_ms), -165)
    if re.match(r"^(?:なんで|何で|どこが|どこの|誰が|だれが|なにいう|何言う)", clean) and clean.endswith(("？", "?")):
        return min(int(planned_gap_ms), -125)
    if len(prev_clean) >= 28 and len(clean) <= 18 and clean.endswith(("！", "!", "ねん", "やろ", "かい", "がな")):
        return min(int(planned_gap_ms), -145)
    if _KUIGIMI_TSUKKOMI_HEAD.match(clean) or (speaker == "Mac" and clean.endswith(("！", "!")) and len(clean) <= 26):
        return min(int(planned_gap_ms), -125)
    return max(-220, min(1200, int(planned_gap_ms)))


def estimate_utterance_air_ms(ja_text: str, tendon_rate: float = 1.0) -> int:
    """関西弁セリフの実効オンエア発話長 (ms) を長さ-話速圧縮曲線・句読点ポーズ・話速倍率から軽量推定する。"""
    clean = (ja_text or "").split("｜", 1)[0].strip()
    if not clean:
        return 900
    pause_chars = sum(1 for c in clean if c in "、。！？!?…・")
    spoken_chars = max(1, len(clean) - pause_chars)
    rate = max(0.80, min(1.35, float(tendon_rate or 1.0)))
    c1 = min(spoken_chars, 10)
    c2 = min(max(0, spoken_chars - 10), 14)
    c3 = max(0, spoken_chars - 24)
    raw_ms = (c1 * 136.0 + c2 * 114.0 + c3 * 94.0 + pause_chars * 125.0 + 150.0) / rate
    return int(max(550, min(6800, round(raw_ms))))


def align_gap_to_visual_pulse(
    *,
    speaker: str,
    role: str | None,
    stage: str,
    ja_text: str,
    refined_gap_ms: int,
    tendon_rate: float = 1.0,
    pulse_sync: "VisualPulseSync | None" = None,
    prev_air_end_ms: int = 0,
) -> int:
    """成果コンテンツの `STAGE.pulse` 周期 `P` と直近発火時刻 `t0` に対し、
    1) `yamaba_ma` ボケ (`[+420, +1150] ms`): セリフ言い切り終端を次の視覚パルス直前 (-90ms) へ位相ロック、
    2) `yamaba_ma` ツッコミ (`[-215, -145] ms`): 食い気味入り+ハリセン打点 (+120ms) を視覚パルス衝撃波へ位相ロック、
    3) 二度見の空白間 (`[+240, +960] ms`): 視覚パルスが弾けた直後 (+140ms) に「えっ、」と呆気に取られる間へ調整する。"""
    base = max(-220, min(1200, int(refined_gap_ms)))
    if pulse_sync is None or not pulse_sync.active or pulse_sync.spam:
        return base
    period = int(pulse_sync.period_ms or 0)
    if not (1500 <= period <= 9500):
        return base
    raw_role = (role or "").strip().lower()
    is_boke = raw_role in ("boke", "drawer", "ボケ")
    clean = (ja_text or "").split("｜", 1)[0].strip()

    # 実測エポックアンカーが無い静的同期時は、山場の溜めと食い気味のコントラストを鮮明化する
    if not pulse_sync.live_fresh or pulse_sync.last_pulse_ms <= 0 or prev_air_end_ms <= 0:
        if stage == "yamaba_ma":
            if is_boke:
                return max(base, 520) if period >= 4000 else max(base, 460)
            return max(-215, min(base, -170))
        return base

    t0 = int(pulse_sync.last_pulse_ms)
    anchor_end = int(prev_air_end_ms)

    if stage == "yamaba_ma" and is_boke:
        dur_ms = estimate_utterance_air_ms(clean, tendon_rate=tendon_rate)
        lead_ms = 90
        nominal_pulse = anchor_end + base + dur_ms + lead_ms
        k = max(1, int(round((nominal_pulse - t0) / float(period))))
        cand_gap = (t0 + k * period - lead_ms) - dur_ms - anchor_end
        if 420 <= cand_gap <= 1150:
            return int(cand_gap)
        for dk in (-1, 1):
            alt_k = k + dk
            if alt_k >= 1:
                alt_gap = (t0 + alt_k * period - lead_ms) - dur_ms - anchor_end
                if 420 <= alt_gap <= 1150:
                    return int(alt_gap)
        return max(420, min(1150, base))

    if stage == "yamaba_ma" and not is_boke:
        slap_offset_ms = 120
        nominal_slap = anchor_end + base + slap_offset_ms
        k = max(0, int(round((nominal_slap - t0) / float(period))))
        cand_gap = (t0 + k * period) - slap_offset_ms - anchor_end
        if -215 <= cand_gap <= -145:
            return int(cand_gap)
        return max(-215, min(-145, min(base, -170)))

    if _DOUBLE_TAKE_HEAD.match(clean) and not clean.endswith(("！", "!")):
        react_after_pulse_ms = 140
        nominal_start = anchor_end + base
        k = max(0, int(round(((nominal_start - react_after_pulse_ms) - t0) / float(period))))
        cand_gap = (t0 + k * period + react_after_pulse_ms) - anchor_end
        if 240 <= cand_gap <= 960:
            return int(cand_gap)

    return base


def align_unveil_ovation_gap(
    *,
    is_fanfare_step: bool,
    ja_text: str,
    refined_gap_ms: int,
    tendon_rate: float = 1.0,
    pulse_sync: "VisualPulseSync | None" = None,
    prev_air_end_ms: int = 0,
) -> int:
    """成果コンテンツ完成直後の二段お披露目シンクロ間計算:
    1) 第1手ファンファーレ (`is_fanfare_step=True`, `[+180, +980] ms`):
       『ジャジャーン！ついに完成！』の言い切り終端を次の `STAGE.pulse` 発火 60ms 手前へ位相ロックし、口上完了と同時に作品を炸裂させる。
    2) 第2手クライマックス大歓声＆照明フィナーレ (`is_fanfare_step=False`, `[-160, +640] ms`):
       発話開始（= `sfx_cue="laugh"` 客席大歓声＋深紅スポット転換）を `STAGE.pulse` 衝撃波ピーク直後 (+80ms) へ位相ロックし、
       視覚爆発・照明フィナーレ・客席歓声の三位一体シンクロを実現する。"""
    base = max(-220, min(1200, int(refined_gap_ms)))
    if pulse_sync is None or not pulse_sync.active or pulse_sync.spam:
        return max(base, 320) if is_fanfare_step else min(base, -95)
    period = int(pulse_sync.period_ms or 0)
    if not (1500 <= period <= 9500):
        return max(base, 320) if is_fanfare_step else min(base, -95)
    if not pulse_sync.live_fresh or pulse_sync.last_pulse_ms <= 0 or prev_air_end_ms <= 0:
        return max(base, 320) if is_fanfare_step else min(base, -95)

    t0 = int(pulse_sync.last_pulse_ms)
    anchor_end = int(prev_air_end_ms)
    clean = (ja_text or "").split("｜", 1)[0].strip()

    if is_fanfare_step:
        dur_ms = estimate_utterance_air_ms(clean, tendon_rate=tendon_rate)
        lead_ms = 60
        nominal_pulse = anchor_end + base + dur_ms + lead_ms
        k = max(1, int(round((nominal_pulse - t0) / float(period))))
        for dk in (0, -1, 1):
            alt_k = k + dk
            if alt_k >= 1:
                cand_gap = (t0 + alt_k * period - lead_ms) - dur_ms - anchor_end
                if 180 <= cand_gap <= 980:
                    return int(cand_gap)
        return max(180, min(980, max(base, 320)))

    ovation_after_pulse_ms = 80
    nominal_start = anchor_end + base
    k = max(0, int(round(((nominal_start - ovation_after_pulse_ms) - t0) / float(period))))
    for dk in (0, -1, 1):
        alt_k = k + dk
        if alt_k >= 0:
            cand_gap = (t0 + alt_k * period + ovation_after_pulse_ms) - anchor_end
            if -160 <= cand_gap <= 640:
                return int(cand_gap)
    return max(-160, min(640, min(base, -95)))


def align_arena_climax_gap(
    *,
    is_roar_step: bool,
    is_ko: bool = True,
    ja_text: str = "",
    refined_gap_ms: int = -120,
    pulse_sync: "VisualPulseSync | None" = None,
    prev_air_end_ms: int = 0,
) -> int:
    """自作格闘アリーナ (arena) の KO 決着・逆転ヒット時の二段実況×漫才シンクロ間計算:
    1) 第1手リングサイド決着咆哮 (`is_roar_step=True`, `[-180, +520] ms`):
       発話開始（= `sfx_cue="laugh"` 客席大歓声＋勝者コーナー色照明切替）を `STAGE.pulse` 衝撃波直後 (+60ms) へ位相ロック！
    2) 第2手敗者言い訳ハリセン一閃 (`is_roar_step=False`, `[-215, +360] ms`):
       食い気味入り＋ハリセン打点 (+110ms) を次の衝撃波パルスへロックするか、決着の熱量そのまま -175ms で叩き込む。"""
    base = max(-220, min(1200, int(refined_gap_ms)))
    default_roar = min(base, -145 if is_ko else -120)
    default_cnt = max(-215, min(base, -175 if is_ko else -140))
    if pulse_sync is None or not pulse_sync.active or pulse_sync.spam:
        return default_roar if is_roar_step else default_cnt
    if not pulse_sync.live_fresh or pulse_sync.last_pulse_ms <= 0 or prev_air_end_ms <= 0:
        return default_roar if is_roar_step else default_cnt

    t0 = int(pulse_sync.last_pulse_ms)
    anchor_end = int(prev_air_end_ms)
    period = int(pulse_sync.period_ms or 0)

    if is_roar_step:
        direct_gap = (t0 + 60) - anchor_end
        if -180 <= direct_gap <= 520:
            return int(direct_gap)
        if 1500 <= period <= 9500:
            k = max(0, int(round(((anchor_end + base - 60) - t0) / float(period))))
            cand_gap = (t0 + k * period + 60) - anchor_end
            if -180 <= cand_gap <= 520:
                return int(cand_gap)
        return max(-180, default_roar)

    slap_offset_ms = 110
    direct_cnt = (t0 - slap_offset_ms) - anchor_end
    if -215 <= direct_cnt <= 360:
        return int(direct_cnt)
    if 1500 <= period <= 9500:
        k = max(0, int(round(((anchor_end + base + slap_offset_ms) - t0) / float(period))))
        cand_cnt = (t0 + k * period - slap_offset_ms) - anchor_end
        if -215 <= cand_cnt <= 360:
            return int(cand_cnt)
    return default_cnt


def align_comment_intrusion_gap(
    *,
    is_chime_step: bool,
    ja_text: str = "",
    refined_gap_ms: int = 0,
    pulse_sync: "VisualPulseSync | None" = None,
    prev_air_end_ms: int = 0,
) -> int:
    """視聴者コメント (`manzai_inject`) 到着時の『客席コメント乱入シンクロ芸』二段位相ロック間計算:
    1) 第1手チャイム乱入＆客席ブルー点灯 (`is_chime_step=True`, `[+140, +880] ms`):
       発話開始（= `sfx_cue="chime"` チャイム音＋`breeze` 客席照明点灯）を `STAGE.pulse` 衝撃波発火の直後 (+50ms) へ位相ロックし、
       画面のクライマックス発光と同時に客席からコメントが飛び込んできた驚きを演出する（静的フォールバック +260ms）。
    2) 第2手客席いじり返し＆大歓声 (`is_chime_step=False`, `[-185, +540] ms`):
       発話開始（= `sfx_cue="laugh"` 客席大歓声＋`kotatsu` 琥珀寄席照明＆ドアップ）を次の `STAGE.pulse` 直後 (+75ms) へロックするか、
       テンポよく -135ms 食い気味で客席へツッコみ返す。"""
    base = max(-220, min(1200, int(refined_gap_ms)))
    default_chime = max(140, min(880, max(base, 260)))
    default_laugh = max(-185, min(540, min(base, -135)))
    if pulse_sync is None or not pulse_sync.active or pulse_sync.spam:
        return default_chime if is_chime_step else default_laugh
    if not pulse_sync.live_fresh or pulse_sync.last_pulse_ms <= 0 or prev_air_end_ms <= 0:
        return default_chime if is_chime_step else default_laugh

    t0 = int(pulse_sync.last_pulse_ms)
    anchor_end = int(prev_air_end_ms)
    period = int(pulse_sync.period_ms or 0)

    if is_chime_step:
        chime_after_pulse_ms = 50
        direct_gap = (t0 + chime_after_pulse_ms) - anchor_end
        if 140 <= direct_gap <= 880:
            return int(direct_gap)
        if 1500 <= period <= 9500:
            k = max(0, int(round(((anchor_end + base - chime_after_pulse_ms) - t0) / float(period))))
            for dk in (0, 1, -1):
                alt_k = k + dk
                if alt_k >= 0:
                    cand_gap = (t0 + alt_k * period + chime_after_pulse_ms) - anchor_end
                    if 140 <= cand_gap <= 880:
                        return int(cand_gap)
        return default_chime

    laugh_after_pulse_ms = 75
    direct_l = (t0 + laugh_after_pulse_ms) - anchor_end
    if -185 <= direct_l <= 540:
        return int(direct_l)
    if 1500 <= period <= 9500:
        k = max(0, int(round(((anchor_end + base - laugh_after_pulse_ms) - t0) / float(period))))
        cand_l = (t0 + k * period + laugh_after_pulse_ms) - anchor_end
        if -185 <= cand_l <= 540:
            return int(cand_l)
    return default_laugh


def align_fumble_rescue_gap(
    *,
    is_freeze_step: bool,
    ja_text: str = "",
    refined_gap_ms: int = 0,
    pulse_sync: "VisualPulseSync | None" = None,
    prev_air_end_ms: int = 0,
) -> int:
    """3Dや描画の崩れ救済 (`fumble_pulse_sync`) 発生時の『事故救済シンクロ芸』二段位相ロック間計算:
    1) 第1幕・緊急青照明フリーズ＆漏電強弁 (`is_freeze_step=True`, `[+160, +920] ms`):
       発話開始（= `sfx_cue="cricket"` 事故の間＋`cyber` 緊急青照明＆`watt` 電力ブレーカー）を
       `STAGE.pulse` 衝撃波の直前 (-70ms) へ位相ロックし、演者が言い訳を口にした瞬間に画面がバチッと光って
       本当に舞台セットが漏電爆発したかのような上方ハプニング芸の間を作る（静的フォールバック +320ms）。
    2) 第2幕・安全装置ツッコミ＆ハリセン一閃 (`is_freeze_step=False`, `[-215, +480] ms`):
       セリフのツッコミ打点 (`tsukkomi_accent_offset_ms`) と `sfx_cue="slap"` を次の `STAGE.pulse` 直後 (+90ms) へロックしつつ
       照明を `ninkyo`（深紅スポット）＋`oden`（煮詰まったおでん鍋）＋`close` へ切り替え、強弁を一刀両断する（静的フォールバック -155ms）。"""
    base = max(-220, min(1200, int(refined_gap_ms)))
    default_freeze = max(160, min(920, max(base, 320)))
    default_slap = max(-215, min(480, min(base, -155)))
    if pulse_sync is None or not pulse_sync.active or pulse_sync.spam:
        return default_freeze if is_freeze_step else default_slap
    if not pulse_sync.live_fresh or pulse_sync.last_pulse_ms <= 0 or prev_air_end_ms <= 0:
        return default_freeze if is_freeze_step else default_slap

    t0 = int(pulse_sync.last_pulse_ms)
    anchor_end = int(prev_air_end_ms)
    period = int(pulse_sync.period_ms or 0)

    if is_freeze_step:
        lead_before_pulse_ms = 70
        direct_gap = (t0 - lead_before_pulse_ms) - anchor_end
        if 160 <= direct_gap <= 920:
            return int(direct_gap)
        if 1500 <= period <= 9500:
            k = max(0, int(round(((anchor_end + base + lead_before_pulse_ms) - t0) / float(period))))
            for dk in (0, 1, -1):
                alt_k = k + dk
                if alt_k >= 0:
                    cand_gap = (t0 + alt_k * period - lead_before_pulse_ms) - anchor_end
                    if 160 <= cand_gap <= 920:
                        return int(cand_gap)
        return default_freeze

    slap_offset_ms = 115
    direct_slap = (t0 - slap_offset_ms) - anchor_end
    if -215 <= direct_slap <= 480:
        return int(direct_slap)
    if 1500 <= period <= 9500:
        k = max(0, int(round(((anchor_end + base + slap_offset_ms) - t0) / float(period))))
        for dk in (0, 1, -1):
            alt_k = k + dk
            if alt_k >= 0:
                cand_slap = (t0 + alt_k * period - slap_offset_ms) - anchor_end
                if -215 <= cand_slap <= 480:
                    return int(cand_slap)
    return default_slap


# ---------------------------------------------------------------------------
# Good Old Days American Late-Night Show Live House Band (バンマス × KUDA TTSFX)
# ---------------------------------------------------------------------------

HOUSE_BAND_SPEAKER = "バンマス"
HOUSE_BAND_BRAIN = "House Band / KUDA Brass"
VALID_BAND_CUES = frozenset({
    "rimshot",
    "sad_trombone",
    "fanfare",
    "ko_brass",
    "walk_on",
    "drumroll",
    "outro",
    "opener",
    "kanedarai",
    "yose",
    "jackpot",
    "cancan",
    "best_ten",
    "kusudama",
    "harisen",
    "bon_mawari",
    "eyecatch",
    "rescue_swing",
    "curtain_call",
})

_BAND_STING_SFX: dict[str, str] = {
    "opener": "applause",
    "fanfare": "applause",
    "ko_brass": "applause",
    "outro": "applause",
    "rimshot": "laugh",
    "walk_on": "chime",
    "drumroll": "drumroll",
    "sad_trombone": "",
    "kanedarai": "tub_bonk",
    "yose": "hyoshigi",
    "jackpot": "jackpot_bell",
    "cancan": "applause",
    "best_ten": "patapata",
    "kusudama": "kusudama_pop",
    "harisen": "harisen_smack",
    "bon_mawari": "whistle_rush",
    "eyecatch": "eyecatch_chime",
    "rescue_swing": "swing_rescue",
    "curtain_call": "curtain_ovation",
}

_BAND_STING_VARIANTS: dict[str, tuple[tuple[str, str, int, str], ...]] = {
    "rimshot": (
        ("♪ バダム、ツッ！｜ばだむ、つっ！", "[House Band] Ba-dum, tss!", -45, "happy"),
        ("♪ ダダンッ、チーン！｜だだんっ、ちーん！", "[House Band] Ba-dum, CHING!", -40, "happy"),
    ),
    "sad_trombone": (
        ("♪ ワ、ワ、ワ、ワァァン…｜わ、わ、わ、わぁーん", "[House Band] Wah, wah, wah, waaaah...", 85, "sleepy"),
        ("♪ プワ、プワ、プワァァ…｜ぷわ、ぷわ、ぷわぁー", "[House Band] Bwah, bwah, bwaaaah...", 85, "sleepy"),
    ),
    "fanfare": (
        ("♪ パッパカ、パァァン！｜ぱっぱか、ぱぁーん！", "[House Band] Pa-pa-pa, PAAAN!", -35, "happy"),
        ("♪ タララッ、パァァン！｜たららっ、ぱぁーん！", "[House Band] Ta-da-da, PAAAN!", -35, "happy"),
    ),
    "ko_brass": (
        ("♪ ブワッ、ババ、ジャァァン！｜ぶわっ、ばば、じゃぁーん！", "[House Band] Bwa-baba, JAAAN!", -40, "shocked"),
        ("♪ ダダダッ、ジャァァン！｜だだだっ、じゃぁーん！", "[House Band] Da-da-da, JAAAN!", -40, "shocked"),
    ),
    "walk_on": (
        ("♪ シュビドゥバッ、イェーイ！｜しゅびどぅばっ、いぇーい！", "[House Band] Shubi-dubap, Yeah!", -30, "happy"),
        ("♪ ズンチャッ、パァァン！｜ずんちゃっ、ぱぁーん！", "[House Band] Ba-da-bap, PAAAN!", -30, "happy"),
    ),
    "drumroll": (
        ("♪ ドゥルルルル、ジャンッ！｜どぅるるるる、じゃんっ！", "[House Band] Drrrrr, JAN!", -25, "shocked"),
    ),
    "outro": (
        ("♪ パッパラッパ、シュビドゥバー！｜ぱっぱらっぱ、しゅびどぅばー！", "[House Band] Pa-pa-rappa, shubi-dubaa!", -30, "happy"),
        ("♪ ダバダバッ、ジャァァン！｜だばだばっ、じゃぁーん！", "[House Band] Da-ba-dabap, JAAAN!", -30, "happy"),
    ),
    "opener": (
        ("♪ タララッ、パッパラー、ショータイム！｜たららっ、ぱっぱらー、しょーたいむ！", "[House Band] Ta-da-da, pa-pa-raa, SHOWTIME!", 0, "happy"),
        ("♪ パッパラー、ズンチャッ、ショータイム！｜ぱっぱらー、ずんちゃっ、しょーたいむ！", "[House Band] Pa-pa-raa, ba-da-bap, SHOWTIME!", 0, "happy"),
    ),
    "kanedarai": (
        ("♪ カーンッ、ズコーッ！｜かーんっ、ずこーっ！", "[House Band] KAAN! Zukooh! (Falling Washtub!)", -20, "shocked"),
        ("♪ ガシャーン、ズコーッ！｜がしゃーん、ずこーっ！", "[House Band] GASHAAN! Zukooh!", -20, "shocked"),
    ),
    "yose": (
        ("♪ テケレッツノ、パッ、ヨイショー！｜てけれっつの、ぱっ、よいしょー！", "[House Band] Tekeretsu-no-pa, YOISHO!", -15, "happy"),
        ("♪ トテチテター、ヨイショー！｜とてちてたー、よいしょー！", "[House Band] Tote-chite-taa, YOISHO!", -15, "happy"),
    ),
    "jackpot": (
        ("♪ ピンポンピンポーン、ジャックポットォ！｜ぴんぽんぴんぽーん、じゃっくぽっとぉ！", "[House Band] Ding-ding-ding-ding, JACKPOT!", -30, "happy"),
        ("♪ ピンポンピンポーン、大当たりィ！｜ぴんぽんぴんぽーん、おおあたりぃ！", "[House Band] Ding-ding-ding-ding, GRAND PRIZE!", -30, "happy"),
    ),
    "cancan": (
        ("♪ タリラリラーン、カンカーン！｜たりらりらーん、かんかーん！", "[House Band] Ta-ri-ra-ri-raan, CAN-CAN!", -30, "happy"),
    ),
    "best_ten": (
        ("♪ パタパタパタッ、今週の第1位ィ！｜ぱたぱたぱたっ、こんしゅうのだいいちいぃ！", "[House Band] Clack-clack-clack, Number One on The Best Ten!", -25, "happy"),
        ("♪ パタパタパタッ、ランキング発表ォ！｜ぱたぱたぱたっ、らんきんぐはっぴょうぉ！", "[House Band] Clack-clack-clack, Split-Flap Ranking Reveal!", -25, "happy"),
    ),
    "kusudama": (
        ("♪ パカッ、祝・くす玉オープン！｜ぱかっ、しゅく、くすだまおーぷん！", "[House Band] POP! Golden Kusudama Grand Opening!", -30, "happy"),
        ("♪ パカッ、満点くす玉大当たりィ！｜ぱかっ、まんてんくすだまおおあたりぃ！", "[House Band] POP! Full-Score Golden Kusudama!", -30, "happy"),
    ),
    "harisen": (
        ("♪ スパーンッ、ハリセン一閃！｜すぱーんっ、はりせんいっせん！", "[House Band] SPAAN! Giant Harisen Paper-Fan Smack!", -40, "shocked"),
        ("♪ バシィッ、巨大ハリセン直撃ィ！｜ばしぃっ、きょだいはりせんちょくげきぃ！", "[House Band] BASHII! Giant Harisen Direct Hit!", -40, "shocked"),
    ),
    "bon_mawari": (
        ("♪ ピピッ、盆回り撤収、次いってみよう！｜ぴぴっ、ぼんまわりてっしゅう、つぎいってみよう！", "[House Band] PEEP-PEEP! Stage Turntable Rush — Next Act!", -25, "happy"),
    ),
    "eyecatch": (
        ("♪ パッパラ・ポンッ、チャンネルはそのままで！｜ぱっぱら、ぽんっ、ちゃんねるはそのままーで！", "[House Band] Pa-pa-ra-PON! Don't touch that dial — right back after this!", 0, "happy"),
        ("♪ シュビドゥバ・ポンッ、後半戦もお楽しみに！｜しゅびどぅば、ぽんっ、こうはんせんもおたのしみに！", "[House Band] Shubi-duba-PON! Stay tuned for the next featured corner!", 0, "happy"),
    ),
    "rescue_swing": (
        ("♪ ズンチャッ、ドンマイ、空気変えていこー！｜ずんちゃっ、どんまい、くうきかえていこー！", "[House Band] Ba-da-bap, don't sweat the flop — swing right back!", -20, "happy"),
        ("♪ シュビドゥバッ、助け舟フォロー演奏ー！｜しゅびどぅばっ、たすけぶねふぉろーえんそうー！", "[House Band] Shubi-dubap! Bandmaster lifebuoy rescue groove!", -20, "happy"),
    ),
    "curtain_call": (
        ("♪ パッパラー、一座お辞儀で、次のコーナーへ！｜ぱっぱらー、いちざおじぎで、つぎのこーなーへ！", "[House Band] Pa-pa-raa! Company bow & baton pass to the next corner!", 0, "happy"),
        ("♪ タララッ、カーテンコールでバトンタッチィ！｜たららっ、かーてんこーるでばとんたっちぃ！", "[House Band] Ta-da-da! Grand Curtain Call & corner baton pass!", 0, "happy"),
    ),
}

WORLD_SHOW_FLAVORS_EN: tuple[tuple[str, str], ...] = (
    (
        "american_late_night",
        "World Showbiz Flavor (American Late-Night Desk Show): Channel classic Tonight-Show / late-night comedy desk swagger — razor-sharp playful roasts, crisp punchlines, and infectious crowd work!",
    ),
    (
        "japanese_yose_oogiri",
        "World Showbiz Flavor (Japanese Yose & Oogiri Zabuton Show): Channel classic Showa Yose & Oogiri wit — stack clever mitate wordplay and twisty punchlines like you're aiming for ten golden Zabuton cushions!",
    ),
    (
        "showa_dorifu_slapstick",
        "World Showbiz Flavor (Showa Dorifu & Shinkigeki Slapstick Variety): Channel big physical & visual slapstick comedy — build outrageous escalations worthy of a falling metal Kanedarai tub and a full-studio Zukkoke!",
    ),
    (
        "vegas_quiz_jackpot",
        "World Showbiz Flavor (70s Prime-Time Quiz & Vegas Jackpot Game Show): Channel high-stakes game-show showmanship — hype live numbers, parameters, and reveals like million-dollar jackpot bells!",
    ),
    (
        "euro_vaudeville_cancan",
        "World Showbiz Flavor (European Music-Hall & Absurdist Cabaret): Channel Monty-Python / Moulin-Rouge vaudeville madness — deadpan premises accelerating into gloriously absurd high-tempo comedy!",
    ),
    (
        "showa_best_ten_splitflap",
        "World Showbiz Flavor (Showa 'The Best Ten' & Split-Flap Quiz Scoreboard): Channel classic Showa split-flap countdown showmanship — hype live tok/s speeds, scores, and rankings like a clacking Solari No.1 reveal!",
    ),
)


def world_show_flavor_en(round_no: int) -> str:
    idx = max(0, int(round_no or 1) - 1) % len(WORLD_SHOW_FLAVORS_EN)
    return WORLD_SHOW_FLAVORS_EN[idx][1]


@dataclass(frozen=True)
class HouseBandSting:
    cue: str
    text: str
    en: str
    gap_ms: int
    emotion: str
    sfx_cue: str = ""


def make_house_band_sting(cue: str, variant_seed: int = 0) -> HouseBandSting:
    key = cue if cue in _BAND_STING_VARIANTS else "rimshot"
    variants = _BAND_STING_VARIANTS[key]
    text, en, gap_ms, emotion = variants[abs(int(variant_seed)) % len(variants)]
    sfx_cue = _BAND_STING_SFX.get(key, "")
    return HouseBandSting(
        cue=key,
        text=text,
        en=en,
        gap_ms=gap_ms,
        emotion=emotion,
        sfx_cue=sfx_cue,
    )




# ---------------------------------------------------------------------------
# Overnight 22:00–06:00 JST Bedside Sleep Broadcast ("おやすみ深夜便")
# ---------------------------------------------------------------------------

NIGHT_SLEEP_DIRECTOR_EN = (
    "Overnight Bedside Sleep Broadcast (22:00–06:00 JST): Listeners are sleeping! "
    "Do NOT hype, shout, rush, escalate, or use exclamation marks. "
    "Both of you are genuinely drowsy and half-asleep — murmur slow, cozy, meandering late-night "
    "pillow-talk banter with soft yawns ('ふわぁ…', 'ねむた…') and gentle half-hearted sleepy replies."
)

NIGHT_SLEEP_JA_TRANSLATOR_NOTE = (
    "【おやすみ深夜便（22:00〜06:00 JST）】視聴者は就寝中。絶対に盛り上げず、大声・早口・激しいツッコミ・『！』を封印せよ。"
    "二人とも今にも寝落ちしそうな眠たい小声の関西弁（『ふわぁ…ねむたいなぁ…』『もうツッコむ元気もないわ…』等）で、まったりボソボソ訳すこと。"
)

NIGHT_SLEEP_AUTONOMY_NOTE_JA = (
    "（※深夜22:00〜06:00おやすみモード：視聴者は就寝中。絶対に盛り上げず『！』も使わず、今にも寝落ちしそうな眠たい小声でまったりボソボソ話すこと）"
)


def is_night_sleep_hour_jst(hour: int) -> bool:
    """Returns True during 22:00:00..05:59:59 JST (hours 22, 23, 0, 1, 2, 3, 4, 5)."""
    h = int(hour) % 24
    return h >= 22 or h < 6


def soften_night_sleep_ja_text(text: str) -> str:
    """Replaces sharp exclamation bursts ('！' / '!') with soft sleepy trailing ellipses ('…')
    across both display and kana sides of a '｜'-delimited line so TTS never barks at night."""
    if not text:
        return text
    parts = text.split("｜", 1)
    out_parts = []
    for seg in parts:
        s = re.sub(r"[?？]+[!！]+|[!！]+[?？]+", "…？", seg)
        s = re.sub(r"[!！]+", "…", s)
        s = re.sub(r"…{2,}", "…", s)
        out_parts.append(s)
    return "｜".join(out_parts)


def soften_night_sleep_en_text(text: str) -> str:
    """Softens exclamation spikes ('!' -> '...') in spoken English lines during 22:00-06:00 JST."""
    if not text:
        return text
    s = re.sub(r"\?+!+|!+\?+", "...?", text)
    s = re.sub(r"!+", "...", s)
    s = re.sub(r"\.{4,}", "...", s)
    return s.strip()


def night_mc_fallback_en(ja_text: str) -> str:
    """Deterministic drowsy ASCII English fallback for MC template announcements when LLMs are offline."""
    t = (ja_text or "").strip()
    if "反応の速さ" in t:
        return "Yawn... I quietly measured how softly and slowly both machines are responding tonight..."
    if "最初の一言まで" in t and "PC" in t:
        return "PC is murmuring along at a calm, unhurried late-night pace..."
    if "最初の一言まで" in t and "Mac" in t:
        return "Mac is drifting along quietly through the midnight studio air too..."
    if "コンビ名" in t and ("決めて" in t or "決まりました" in t):
        return "Our sleepy midnight duo is settled in... let us drift along gently tonight..."
    if "視聴者さん" in t and "お題" in t:
        return "A quiet midnight viewer left us a cozy drawing theme for the next canvas..."
    if "コメント" in t:
        return "A soft late-night message arrived from a listener resting in the dark..."
    if "お題" in t or "描" in t:
        return "Let us watch the next quiet midnight sketch come together slowly..."
    return "Good evening from our quiet late-night studio... please rest your eyes and drift off to sleep..." 


@dataclass(frozen=True)
class ShowCornerSpec:
    corner_id: str
    title_ja: str
    banner_en: str
    opener_cue: str
    director_note_en: str


SHOW_RUNDOWN_CORNERS: tuple[ShowCornerSpec, ...] = (
    ShowCornerSpec(
        corner_id="manzai",
        title_ja="本編・しゃべくり漫才",
        banner_en="MAIN ACT: STAND-UP MANZAI",
        opener_cue="opener",
        director_note_en=(
            "Show Rundown [MAIN ACT — STAND-UP MANZAI]: Classic center-mic showcase! "
            "Build crisp, escalating boke-and-tsukkomi observations with theatrical live-audience timing."
        ),
    ),
    ShowCornerSpec(
        corner_id="best_ten",
        title_ja="名物コーナー・今週のザ・ベストテン",
        banner_en="FEATURED CORNER: THE BEST TEN COUNTDOWN",
        opener_cue="best_ten",
        director_note_en=(
            "Show Rundown [FEATURED CORNER — THE BEST TEN COUNTDOWN]: The Solari split-flap ranking board is live! "
            "Frame your banter like a dramatic prime-time countdown show — playfully rank ridiculous highlights, "
            "quirks, or partner habits on the spot toward a grand Number-One reveal!"
        ),
    ),
    ShowCornerSpec(
        corner_id="oogiri",
        title_ja="名物コーナー・深夜の大喜利座布団勝負",
        banner_en="FEATURED CORNER: LATE-NIGHT OOGIRI ZABUTON MATCH",
        opener_cue="yose",
        director_note_en=(
            "Show Rundown [FEATURED CORNER — LATE-NIGHT OOGIRI ZABUTON MATCH]: Yose Oogiri corner! "
            "Toss punchy riddle prompts ('Konna [topic] wa iya da!' / clever mitate twists) and compete "
            "for 6 royal-purple Zabuton cushions (or threaten to have Yamada-kun confiscate them all)!"
        ),
    ),
    ShowCornerSpec(
        corner_id="revue",
        title_ja="名物コーナー・公開バラエティレビュー",
        banner_en="FEATURED CORNER: GRAND VARIETY REVUE",
        opener_cue="cancan",
        director_note_en=(
            "Show Rundown [FEATURED CORNER — GRAND VARIETY REVUE]: Late-night theatrical talk & variety desk! "
            "Trade breezy behind-the-curtain showbiz confessions, mock viewer letters, and grand finale energy."
        ),
    ),
)


def plan_show_corner(round_no: int) -> ShowCornerSpec:
    """Maps 2-round broadcast blocks onto the 4-corner TV Show Rundown (`manzai` -> `best_ten` -> `oogiri` -> `revue`)."""
    r = max(1, int(round_no or 1))
    slot = ((r - 1) // 2) % len(SHOW_RUNDOWN_CORNERS)
    return SHOW_RUNDOWN_CORNERS[slot]


def plan_eyecatch_bumper_sting(
    *,
    round_no: int,
    is_livecoding: bool = True,
    variant_seed: int = 0,
) -> HouseBandSting | None:
    """Alternates classy Station-ID Eyecatches (`round_no == 2, 6, 10...` -> `eyecatch`) with
    Grand Company Curtain-Call Bows & Next-Corner Baton Passes (`round_no == 4, 8, 12...` -> `curtain_call`)."""
    if not is_livecoding or int(round_no or 0) < 2:
        return None
    r = int(round_no)
    if r % 4 == 0:
        return make_house_band_sting("curtain_call", variant_seed)
    if r % 2 == 0:
        return make_house_band_sting("eyecatch", variant_seed)
    return None


def plan_curtain_call_baton_note_en(round_no: int, turn_idx: int, total_turns: int) -> str:
    """On the final turn of a 2-round corner block (`round_no == 2, 4, 6, 8...`), prompts a warm
    company bow / baton-pass sign-off naming the exact upcoming Featured Corner."""
    r = int(round_no or 0)
    tot = max(1, int(total_turns or 8))
    if r < 2 or (r % 2) != 0 or tot < 2 or int(turn_idx) < (tot - 1):
        return ""
    nxt = plan_show_corner(r + 1)
    if r % 4 == 0:
        return (
            f"Company Curtain-Call & Baton Pass: This final line closes out your current featured block! "
            f"Take a warm, witty theatrical bow together with the bandmaster (一座お辞儀) and smoothly "
            f"pass the baton to the upcoming [{nxt.banner_en}] ({nxt.title_ja})!"
        )
    return (
        f"Show Bumper Handoff: This line wraps the block before the station Eyecatch break — "
        f"tease or toss the baton briskly toward the upcoming [{nxt.banner_en}] ({nxt.title_ja})!"
    )


def plan_opening_bumper_sting(
    *,
    round_no: int,
    is_livecoding: bool = True,
    piece_title: str = "",
    prev_piece_title: str = "",
    variant_seed: int = 0,
) -> HouseBandSting | None:
    """Fires an East-and-West Curtain-Up Opener (`opener` Broadway brass, `yose` Edo/Showa
    debayashi + hyoshigi, or `cancan` Euro Music-Hall sprint) on show opening (`round_no == 1`),
    brand-new livecoding creation switches, or odd act-break returns."""
    if not is_livecoding or round_no <= 0:
        return None
    cur_title = (piece_title or "").strip()
    old_title = (prev_piece_title or "").strip()
    piece_switched = bool(cur_title and old_title and cur_title != old_title)
    if round_no == 1:
        return make_house_band_sting("opener", variant_seed)
    if piece_switched or (round_no % 2 == 1):
        cycle = ("opener", "best_ten", "yose", "cancan")
        cue = cycle[((round_no // 2) + (1 if piece_switched else 0)) % len(cycle)]
        return make_house_band_sting(cue, variant_seed)
    return None


_FUMBLE_FREEZE_DIGS = frozenset({
    "entertainer_fumble_freeze",
    "entertainer_fumble_pulse_freeze",
})
_SAD_TROMBONE_DIGS = frozenset({
    "entertainer_fumble_slap",
    "entertainer_fumble_pulse_slap",
    "entertainer_fumble_curtain_ochi",
    "entertainer_fumble_tada",
})
_FANFARE_DIGS = frozenset({
    "entertainer_unveil_finale",
    "entertainer_completion_ovation",
    "entertainer_completion_fanfare",
    "entertainer_completion_curtain_ochi",
})
_KO_BRASS_DIGS = frozenset({
    "entertainer_arena_climax_roar",
    "entertainer_arena_belt_ochi",
})
_WALK_ON_DIGS = frozenset({
    "entertainer_comment_pulse_laugh",
    "entertainer_comment_curtain_ochi",
    "entertainer_debayashi_walkon",
    "entertainer_crowd_showtime",
    "entertainer_encore_ochi",
})
_DRUMROLL_DIGS = frozenset({
    "entertainer_drumroll_unveil",
})
_BAND_DRUMROLL_SETUP_HEAD = re.compile(
    r"^(?:えっ?[、？?…\s]*(?:ちょっと)?|ん[？?…]|いや(?:ちょっと)?待(?:て|って)|ちょっと待(?:て|って)|はあ[？?]|まさか[、…\s])"
)
_SHOWA_SLAPSTICK_TSUKKOMI_RE = re.compile(
    r"(?:なんでやねん|アホか|あほか|やかまし|誰が|どないなっとん|ボケェ|ズコー)"
)
_HARISEN_TSUKKOMI_RE = re.compile(
    r"(?:ハリセン|いい加減にせ|ええ加減にせ|しばくぞ|どつくぞ|目ぇ覚ませ|ツッコむぞ)"
)
_KUSUDAMA_CELEBRATE_RE = re.compile(
    r"(?:くす玉|祝|座布団満杯|座布団10枚|座布団6枚|９０００点|9000点|満点|お披露目|完成や)"
)
_JACKPOT_PAYOFF_RE = re.compile(
    r"(?:100%|１００％|完璧|大当たり|新記録|ジャックポット|優勝|大成功)"
)
_BEST_TEN_RANKING_RE = re.compile(
    r"(?:第1位|１位|1位|一位|ベストテン|ランキング|スコア|得点|最速|首位|パタパタ)"
)
_AWKWARD_SLIP_RE = re.compile(
    r"(?:スベっ|スベり|すべっ|シーンと|寒い空気|凍りつ|お通夜|空気が重|助け舟|フォローして|事故った)"
)
_CURTAIN_CALL_RE = re.compile(
    r"(?:お辞儀|カーテンコール|次のコーナー|バトンタッチ|一座揃って)"
)


def plan_house_band_sting(
    *,
    turn_idx: int,
    role: str | None,
    beat_stage: str = "",
    dig_kind: str = "",
    last_ja_text: str = "",
    stings_used_in_round: int = 0,
    last_sting_turn: int = -99,
    prev_band_cue: str = "",
    variant_seed: int = 0,
) -> HouseBandSting | None:
    """All-time East & West showbiz house band director.

    Fires at most 2 stings per round (never on consecutive turns) across both `topic`
    (`boke`/`tsukkomi`) and `livecoding` (`drawer`/`watcher`) broadcasts, spanning American
    Late-Night, Showa Dorifu Kanedarai, Edo/Showa Yose Debayashi, 70s Quiz Jackpot, and Euro Can-Can.
    """
    if stings_used_in_round >= 2 or (turn_idx - last_sting_turn) <= 1:
        return None
    clean = (last_ja_text or "").split("｜")[0].strip()
    if not clean or "■" in clean:
        return None

    # 1. Special live stage sync events take top showbiz priority
    if dig_kind in _FUMBLE_FREEZE_DIGS:
        return None
    if dig_kind in _SAD_TROMBONE_DIGS:
        # Alternate classic American Sad Trombone vs Showa Dorifu falling Kanedarai tub!
        cue = "kanedarai" if (abs(int(variant_seed)) % 3 == 2) else "sad_trombone"
        return make_house_band_sting(cue, variant_seed)
    if dig_kind in _FANFARE_DIGS:
        pick = abs(int(variant_seed)) % 4
        cue = (
            "kusudama" if pick == 1 else ("jackpot" if pick == 2 else ("best_ten" if pick == 3 else "fanfare"))
        )
        return make_house_band_sting(cue, variant_seed)
    if dig_kind in _KO_BRASS_DIGS:
        return make_house_band_sting("ko_brass", variant_seed)
    if dig_kind == "entertainer_encore_ochi":
        return make_house_band_sting("cancan", variant_seed)
    if dig_kind == "entertainer_debayashi_walkon" and (abs(int(variant_seed)) % 2 == 1):
        return make_house_band_sting("yose", variant_seed)
    if dig_kind in _WALK_ON_DIGS:
        return make_house_band_sting("walk_on", variant_seed)
    if dig_kind in _DRUMROLL_DIGS:
        return make_house_band_sting("drumroll", variant_seed)

    raw_role = (role or "").strip().lower()
    is_tsukkomi_turn = raw_role in ("tsukkomi", "ツッコミ") or (
        raw_role == "watcher" and (turn_idx % 2 == 1)
    )

    # 1b. Stage Breathing Form III — Bandmaster Ensemble Rescue Swing!
    # Swoops in to bail out the duo 2+ turns after a sad_trombone/kanedarai flop, or when someone admits bombing.
    if prev_band_cue in ("sad_trombone", "kanedarai") and stings_used_in_round == 1:
        return make_house_band_sting("rescue_swing", variant_seed)
    if beat_stage not in ("tsukami", "ochi", "ochi_callback") and _AWKWARD_SLIP_RE.search(clean):
        return make_house_band_sting("rescue_swing", variant_seed)

    # 2. Mid-round double-take suspense drumroll setup ("えっちょっと待って…" etc.)
    if (
        stings_used_in_round == 0
        and beat_stage in ("rikutsu_boso", "tendon_accel")
        and (_DOUBLE_TAKE_HEAD.match(clean) or _BAND_DRUMROLL_SETUP_HEAD.match(clean))
        and not clean.endswith(("！", "!"))
    ):
        return make_house_band_sting("drumroll", variant_seed)

    # 2b. High-speed tendon_accel sprint, Kusudama celebration, Best-Ten ranking, Harisen smack, or Jackpot
    if is_tsukkomi_turn and stings_used_in_round == 0 and beat_stage in ("tendon_accel", "yamaba_ma"):
        if _KUSUDAMA_CELEBRATE_RE.search(clean):
            return make_house_band_sting("kusudama", variant_seed)
        if _HARISEN_TSUKKOMI_RE.search(clean):
            return make_house_band_sting("harisen", variant_seed)
        if _BEST_TEN_RANKING_RE.search(clean):
            return make_house_band_sting("best_ten", variant_seed)
        if _JACKPOT_PAYOFF_RE.search(clean):
            return make_house_band_sting("jackpot", variant_seed)
        if beat_stage == "tendon_accel" and _SHOWA_SLAPSTICK_TSUKKOMI_RE.search(clean):
            return make_house_band_sting("kanedarai", variant_seed)

    # 3. Climax punchline rimshot (or Showa Harisen / Kanedarai spice) right after yamaba_ma Tsukkomi
    if is_tsukkomi_turn and beat_stage == "yamaba_ma" and stings_used_in_round == 0:
        if _SHOWA_SLAPSTICK_TSUKKOMI_RE.search(clean):
            pick = abs(int(variant_seed)) % 4
            if pick == 2:
                return make_house_band_sting("kanedarai", variant_seed)
            if pick == 3:
                return make_house_band_sting("harisen", variant_seed)
        return make_house_band_sting("rimshot", variant_seed)

    # 4. Round-closing Tonight-Show / Dorifu Bon-Mawari / Yose sign-off ("もうええわ" / ochi_callback)
    if beat_stage in ("ochi_callback", "ochi") and (
        is_tsukkomi_turn or "もうええわ" in clean or "ありがとうございました" in clean or _CURTAIN_CALL_RE.search(clean)
    ):
        if _CURTAIN_CALL_RE.search(clean):
            return make_house_band_sting("curtain_call", variant_seed)
        if "次いってみよう" in clean or "撤収" in clean:
            return make_house_band_sting("bon_mawari", variant_seed)
        if "おあとがよろしい" in clean or "座布団" in clean:
            return make_house_band_sting("yose", variant_seed)
        if "もうええわ" in clean or "ありがとうございました" in clean or stings_used_in_round >= 1:
            if abs(int(variant_seed)) % 3 == 2:
                return make_house_band_sting("bon_mawari", variant_seed)
            return make_house_band_sting("outro", variant_seed)
        return make_house_band_sting("rimshot", variant_seed)

    return None


def _self_test() -> None:
    beats = []
    nori_used = False
    sample_lines = ["いやさっきな、ワシの炊飯器がオペラ歌いだしよったんや", "ちょっと待て、炊飯器は米炊くもんやろ"]
    for idx in range(10):
        role = "boke" if idx % 2 == 0 else "tsukkomi"
        spk = "maru3" if idx % 2 == 0 else "robo"
        bp = plan_beat(
            idx, 10, role,
            speaker_key=spk,
            lines_ja=sample_lines,
            prev_partner_en="My rice cooker sang 3000 arias in the bathhouse.",
            prev_partner_ja=sample_lines[0] if idx % 2 == 1 else sample_lines[1],
            topic="炊飯器",
            code_anchors=["TorusKnotGeometry", "0xff3366"],
            last_fumble="unbalanced@42" if idx == 2 else "",
            nori_already_used=nori_used,
        )
        if bp.nori_tsukkomi:
            nori_used = True
        assert bp.aizuchi_cue in SAFE_AIZUCHI_WHITELIST, bp.aizuchi_cue
        beats.append(bp)

    stages = [b.stage for b in beats]
    assert stages[0] == "tsukami" and stages[1] == "tsukami", stages
    assert "STANDING-TALK ILLUSION" in beats[0].en_director_note
    assert "0.1s" in beats[3].en_director_note
    assert "Flaw-to-Charm Chemistry" in beats[2].en_director_note
    assert sum(1 for b in beats if b.nori_tsukkomi) == 1, beats
    yamaba_boke = next(b for b in beats if b.stage == "yamaba_ma" and b.turn_idx % 2 == 0)
    yamaba_tsk = next(b for b in beats if b.stage == "yamaba_ma" and b.turn_idx % 2 == 1)
    assert yamaba_boke.gap_ms >= 400 and yamaba_tsk.gap_ms <= -135 and yamaba_tsk.firepower_tier == 5

    # 全11ビートで翻訳ノートと自律ディレクティブが空でなく、見立て芸・3秒訴求が機能していること
    assert all(bool(b.ja_translator_note.strip()) and bool(b.autonomy_beat_note_ja.strip()) for b in beats)
    assert translate_anchor_to_mitate("TorusKnotGeometry")[1] == "おでんのねじりこんにゃく"

    # 真髄②＆上方の芸検問: 空疎ツッコミ・優等生ぬる相槌・ボケ役割崩壊・2連続なんでやねんを弾く
    assert generic_tsukkomi_reason("なんでやねん！", "ワシの冷蔵庫は毎朝オペラを歌うんや", "tsukkomi") == "generic_tsukkomi"
    assert generic_tsukkomi_reason("冷蔵庫はオペラ歌手ちゃうねん！", "ワシの冷蔵庫は毎朝オペラを歌うんや", "tsukkomi") is None
    assert generic_tsukkomi_reason("ボクがツッコミで決まりですね", "ワシは時差ボケ団でええと思うで", "tsukkomi") is None
    assert lukewarm_tsukkomi_reason("ボク、すごいですね！", "ワシの冷蔵庫は毎朝オペラを歌うんや", "tsukkomi") == "lukewarm_tsukkomi"
    assert boke_role_blur_reason("ワシの冷蔵庫が歌うて、なんでやねん！", "boke") == "boke_role_blur"
    assert ending_cliche_reason("どこの冷蔵庫や、なんでやねん！", ["オペラ歌手か、なんでやねん！"]) == "cliche_ending"
    assert score_comedy_candidate_en("Your shader looks like a sizzling takoyaki stall on fire!", "I tuned the mesh.") > score_comedy_candidate_en("Basically the overall implementation functionality is interesting.", "I tuned the mesh.")

    # 真髄③: 二度見の空白の間 (+240ms) vs 食い気味裏拍 (-125ms)
    assert refine_ja_timing_gap("PC", "えっ、いま毎秒六千枚って言いました？", -60, "次の更新で皿を毎秒六千枚描きます。") >= 240
    assert refine_ja_timing_gap("Mac", "なんで銭湯やねん！", -60, "フォグを足しました。") <= -125

    assert trim_self_explanation("なんで冷蔵庫が歌うねん！つまり家電が壊れてるってことやろ。") == "なんで冷蔵庫が歌うねん！"
    nori_line = "そうそう、それもええやん！って、なるかい！"
    assert trim_self_explanation(nori_line) == nori_line
    st_rim = plan_house_band_sting(
        turn_idx=7, role="tsukkomi", beat_stage="yamaba_ma", last_ja_text="なんで冷蔵庫が歌うねん！"
    )
    assert st_rim is not None and st_rim.cue == "rimshot" and st_rim.gap_ms < 0
    st_sad = plan_house_band_sting(
        turn_idx=3, role="tsukkomi", dig_kind="entertainer_fumble_slap", last_ja_text="セットが崩れたがな！"
    )
    assert st_sad is not None and st_sad.cue == "sad_trombone" and st_sad.gap_ms > 0
    assert [plan_show_corner(r).corner_id for r in (1, 3, 5, 7)] == ["manzai", "best_ten", "oogiri", "revue"]
    assert plan_eyecatch_bumper_sting(round_no=1, is_livecoding=True) is None
    ec = plan_eyecatch_bumper_sting(round_no=2, is_livecoding=True)
    assert ec is not None and ec.cue == "eyecatch" and ec.sfx_cue == "eyecatch_chime"
    cc4 = plan_eyecatch_bumper_sting(round_no=4, is_livecoding=True)
    assert cc4 is not None and cc4.cue == "curtain_call" and cc4.sfx_cue == "curtain_ovation"
    assert not is_night_sleep_hour_jst(21) and is_night_sleep_hour_jst(22)
    assert is_night_sleep_hour_jst(0) and is_night_sleep_hour_jst(5) and not is_night_sleep_hour_jst(6)
    assert soften_night_sleep_ja_text("なんでやねん！！｜なんでやねん！！") == "なんでやねん…｜なんでやねん…"
    assert soften_night_sleep_en_text("Good night everyone!! Really?!") == "Good night everyone... Really...?"
    assert "sleep" in night_mc_fallback_en("こんばんは").lower()
    print("manzai_mastery shinzui v5 self-test: OK")


if __name__ == "__main__":
    _self_test()
