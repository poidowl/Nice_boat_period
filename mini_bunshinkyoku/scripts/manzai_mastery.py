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
) -> BeatPlan:
    """ラウンド内の位置と役から、漫才の6真髄（立ち話3度ズレ・0.1秒先代弁・呼吸の音楽・相方愛・見立て芸・一見さん3秒訴求）
    を反映した5段階ビート演出・全経路翻訳ノート・自律ディレクティブ・相槌・間・話速を決定する。"""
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

    # Stage 4: YAMABA_MA (Audience-imagination blank pause +460ms -> -145ms Tier 5 explosive coordinate reset)
    is_yamaba = (tot >= 6 and idx in (tot - 4, tot - 3)) or (tot < 6 and idx == tot - 2)
    if is_yamaba:
        aiz = pick_aizuchi_cue(speaker_key, "yamaba_ma", is_boke)
        if is_boke:
            return BeatPlan(
                stage="yamaba_ma", turn_idx=idx, total_turns=tot,
                firepower_tier=2, tendon_step=0, tendon_rate=0.96, gap_ms=460,
                nori_tsukkomi=False, aizuchi_cue=aiz,
                en_director_note=(
                    "Stage Beat [4/5 CLIMAX DEADPAN SNOWBALL]: Leave a calm deadpan pause, then push your crooked 3-degree logic "
                    "all the way to its most gloriously absurd extreme with a completely straight face."
                    + anchor_clause + chem_clause
                ),
                ja_translator_note=(
                    " 【山場の真顔大ボケ（溜めの間）】絶対に自分でツッコんだり疑問形にせず、一番ぶっ飛んだ極論を"
                    f"『……せやから〇〇が世界の常識やで。』と真顔の確信トーンで言い切って客席に空白の間を作れ。{mitate_ja_clause}"
                ),
                autonomy_beat_note_ja="（山場の真顔大ボケ：一拍溜めてから一番ぶっ飛んだ極論を大真面目な確信顔で言い切れ）",
            )
        return BeatPlan(
            stage="yamaba_ma", turn_idx=idx, total_turns=tot,
            firepower_tier=5, tendon_step=3, tendon_rate=1.20, gap_ms=-145,
            nori_tsukkomi=False, aizuchi_cue=aiz,
            en_director_note=(
                "Stage Beat [4/5 CLIMAX TSUKKOMI - Firepower 5/5 MAX AUDIENCE PROXY]: Cut in 0.1s before the audience bursts! "
                "Name the exact absurd picture and slam reality back into place with affectionate exasperation!"
                + warp_clause_en
            ),
            ja_translator_note=(
                " For this climax tsukkomi, unleash full Osaka stage energy naming the exact absurdity "
                f"(e.g. どこの〇〇やねん！ / お前が一番〇〇やないかい！). {warp_ja_ref}を日常名詞一発で豪快に叩き斬れ。"
            ),
            autonomy_beat_note_ja=f"（山場ツッコミ最大火力5/5：客席が噴き出す0.1秒先に{warp_ja_ref}を強烈な日常名詞例えで一刀両断しろ）",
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
                    + warp_clause_en
                ),
                ja_translator_note=(
                    " Express this as classic Osaka Nori-Tsukkomi in ONE sentence: warmly play along before a comma, "
                    "then pivot sharply with 「って、」 into a specific retort (e.g. そうそう、〜って、どこの〇〇やねん！)."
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
                + mid_stakes_en + warp_clause_en
            ),
            ja_translator_note=(
                f" 【中盤テンポ加速ツッコミ（火力4/5）】食い気味のリズムで{warp_ja_ref}を具体的な日常名詞（例：商店街の〇〇か！）に例えてテンポよく斬れ。"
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


def gei_quality_reason(
    ja: str,
    prev_other_ja: str | None,
    role: str | None,
    same_speaker_recent: list[str],
    *,
    stage: str = "",
) -> str | None:
    """上方の『芸』統合検問: 空疎ツッコミ → 優等生ぬる相槌 → ボケ役割崩壊 → 決め語尾連打 の順で検査する。"""
    return (
        generic_tsukkomi_reason(ja, prev_other_ja, role)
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
    _ = role
    return novel + 0.35 * rhythm_bonus + 0.30 * imagery_hits + twist_bonus - 0.45 * bland_hits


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
    if _KUIGIMI_TSUKKOMI_HEAD.match(clean) or (speaker == "Mac" and clean.endswith(("！", "!")) and len(clean) <= 26):
        return min(int(planned_gap_ms), -125)
    return max(-220, min(1200, int(planned_gap_ms)))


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
    print("manzai_mastery shinzui v5 self-test: OK")


if __name__ == "__main__":
    _self_test()
