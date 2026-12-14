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
) -> BeatPlan:
    """ラウンド内の位置と役から、漫才の4真髄を反映した5段階ビート演出・相槌・間・話速を決定する。"""
    tot = max(1, int(total_turns or 8))
    idx = max(0, min(int(turn_idx or 0), tot - 1))
    raw_role = (role or "boke").strip().lower()
    is_boke = raw_role in ("boke", "drawer", "ボケ")
    recent_list = list(lines_ja or [])
    hook = extract_hook_keyword(recent_list, topic)
    warp = extract_boke_warp(prev_partner_en, prev_partner_ja)
    anchors = [a for a in (code_anchors or []) if a][:3]
    anchor_clause = f" Anchor your line to `{anchors[0]}` on screen." if anchors else ""
    hook_clause_en = f" Echo the earlier hook '{hook}' with a fresh twist." if hook else ""
    warp_clause_en = (
        f" Voice the audience's exact unspoken reaction to '{warp}' 0.1s before they think it, "
        "snapping back to normal coordinates with one vivid everyday noun!"
        if warp else
        " Voice the audience's unspoken 'Wait, what?!' 0.1s ahead of them using one concrete everyday comparison!"
    )
    chem_clause = " " + build_chemistry_context(speaker_key, role, last_fumble=last_fumble)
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
                    + anchor_clause + chem_clause
                ),
                ja_translator_note=f" Open naturally like casual standing-talk at a single center mic (e.g. starting softly with {pillow}).",
            )
        return BeatPlan(
            stage="ochi_callback", turn_idx=idx, total_turns=tot,
            firepower_tier=3 if is_boke else 4, tendon_step=0,
            tendon_rate=1.06, gap_ms=-125, nori_tsukkomi=False,
            aizuchi_cue=pick_aizuchi_cue(speaker_key, "ochi_callback", is_boke),
            en_director_note="Stage Beat [OCHI]: Land one clean audience-proxy punchline and stop right on the punch." + hook_clause_en,
            ja_translator_note=" For this closing line, cut off crisply right on the punchline (under 28 chars) with zero trailing commentary.",
        )

    pos = idx / float(max(1, tot - 1))

    # Stage 1: TSUKAMI (Standing-talk illusion + tiny 3-degree warp + gentle Tier 2 reception)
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
                    + anchor_clause + chem_clause
                ),
                ja_translator_note=(
                    f" Sound like a spontaneous standing-talk remark at the center mic (you may lead naturally with {pillow}), never a rehearsed speech."
                ),
            )
        return BeatPlan(
            stage="tsukami", turn_idx=idx, total_turns=tot,
            firepower_tier=2, tendon_step=0, tendon_rate=1.00, gap_ms=220,
            nori_tsukkomi=False, aizuchi_cue=aiz,
            en_director_note=(
                "Stage Beat [1/5 TSUKAMI - Firepower 2/5 AUDIENCE PROXY]: Pause a quarter-beat as if blinking at what you just heard, "
                "then point out that 3-degree oddity lightly ('Hold on, what?') so the room smiles with you."
                + warp_clause_en
            ),
            ja_translator_note="",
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
                ja_translator_note="",
            )
        return BeatPlan(
            stage="ochi_callback", turn_idx=idx, total_turns=tot,
            firepower_tier=4, tendon_step=0, tendon_rate=1.08, gap_ms=-135,
            nori_tsukkomi=False, aizuchi_cue=aiz,
            en_director_note=(
                "Stage Beat [5/5 OCHI PAYOFF]: Call back the opening hook in one razor-sharp, affectionate closing retort "
                "that voices the audience's final laugh — stop immediately on the punch!"
                + hook_clause_en
            ),
            ja_translator_note=(
                " For this final closing punchline, keep it extra crisp (under 28 chars, e.g. 〜ちゃうわ、もうええわ！ / しゃあないやっちゃな！) "
                "and stop immediately on the punch."
            ),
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
                ja_translator_note="",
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
                "(e.g. お前が一番〇〇やないかい！ / どこが〇〇やねん！)."
            ),
        )

    # Stage 3: TENDON_ACCEL (Jazz interplay acceleration + Nori-Tsukkomi double-take pivot)
    if pos >= 0.42:
        rel = max(0, idx - max(2, int(tot * 0.40)))
        step = min(3, 1 + rel // 2)
        t_rate = (1.05, 1.12, 1.18)[step - 1]
        t_gap = (-95, -120, -135)[step - 1]
        aiz = pick_aizuchi_cue(speaker_key, "tendon_accel", is_boke)
        if is_boke:
            return BeatPlan(
                stage="tendon_accel", turn_idx=idx, total_turns=tot,
                firepower_tier=2, tendon_step=step, tendon_rate=t_rate, gap_ms=max(-85, t_gap + 25),
                nori_tsukkomi=False, aizuchi_cue=aiz,
                en_director_note=(
                    f"Stage Beat [3/5 TENDON SNOWBALL x{step}]: Compound the running gag one notch further like a jazz solo "
                    "picking up speed, using a vivid everyday Osaka comparison."
                    + hook_clause_en + anchor_clause
                ),
                ja_translator_note="",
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
                    "then pivot sharply with 「って、」 into a specific retort (e.g. そうそう、〜って、なんでやねん！)."
                ),
            )
        return BeatPlan(
            stage="tendon_accel", turn_idx=idx, total_turns=tot,
            firepower_tier=3 + (1 if step >= 2 else 0), tendon_step=step,
            tendon_rate=t_rate, gap_ms=t_gap, nori_tsukkomi=False, aizuchi_cue=aiz,
            en_director_note=(
                f"Stage Beat [3/5 TENDON TSUKKOMI x{step} - Firepower 4/5]: Ride the backbeat and cut in briskly before your partner "
                "settles, naming the recurring absurdity with crisp Osaka rhythm!"
                + warp_clause_en
            ),
            ja_translator_note="",
        )

    # Stage 2: RIKUTSU_BOSO (3-degree warp snowball + CLoT everyday Osaka metaphor)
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
            ja_translator_note="",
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
        ja_translator_note="",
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


def ending_signature(ja: str) -> str:
    """漫才の決め文末シグネチャを抽出する（該当しなければ空文字）。"""
    base = (ja or "").split("｜", 1)[0].strip()
    base = re.sub(r"[。！？!?…ー〜~\s「」『』（）()]+$", "", base)
    for sig in _CLICHE_ENDINGS:
        if base.endswith(sig):
            return sig
    return ""


def ending_cliche_reason(ja: str, same_speaker_recent: list[str]) -> str | None:
    """同一話者が同じ決め文末クリシェを3連続（過去2回＋今回）で繰り返したときだけ 'cliche_ending' を返す。"""
    sig = ending_signature(ja)
    if not sig or len(same_speaker_recent) < 2:
        return None
    prev1 = ending_signature(same_speaker_recent[-1])
    prev2 = ending_signature(same_speaker_recent[-2])
    if prev1 == sig and prev2 == sig:
        return "cliche_ending"
    return None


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

    # 真髄②: 空疎な単発「なんでやねん！」を弾き、具体名詞入りツッコミを通す
    assert generic_tsukkomi_reason("なんでやねん！", "ワシの冷蔵庫は毎朝オペラを歌うんや", "tsukkomi") == "generic_tsukkomi"
    assert generic_tsukkomi_reason("冷蔵庫はオペラ歌手ちゃうねん！", "ワシの冷蔵庫は毎朝オペラを歌うんや", "tsukkomi") is None
    assert generic_tsukkomi_reason("ボクがツッコミで決まりですね", "ワシは時差ボケ団でええと思うで", "tsukkomi") is None

    # 真髄③: 二度見の空白の間 (+240ms) vs 食い気味裏拍 (-125ms)
    assert refine_ja_timing_gap("PC", "えっ、いま毎秒六千枚って言いました？", -60, "次の更新で皿を毎秒六千枚描きます。") >= 240
    assert refine_ja_timing_gap("Mac", "なんで銭湯やねん！", -60, "フォグを足しました。") <= -125

    assert trim_self_explanation("なんで冷蔵庫が歌うねん！つまり家電が壊れてるってことやろ。") == "なんで冷蔵庫が歌うねん！"
    nori_line = "そうそう、それもええやん！って、なるかい！"
    assert trim_self_explanation(nori_line) == nori_line
    print("manzai_mastery shinzui v4 self-test: OK")


if __name__ == "__main__":
    _self_test()
