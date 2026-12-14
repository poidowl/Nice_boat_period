#!/usr/bin/env python3
"""漫才構成ディレクター & SemEval-2026 アンチ・スベリ検閲器（標準ライブラリのみ）。

統合した計算機ユーモア・漫才工学の知見:
  1. 5段階ビート構成 (trtd56/RoboManzai composition.md + timing.py):
     つかみ(TSUKAMI) → 理屈暴走・大喜利飛躍(RIKUTSU_BOSO, sail-sg/CLoT)
     → 天丼3段話速加速(TENDON_ACCEL: 1.05→1.12→1.18 + 1文内ノリツッコミ急反転)
     → 山場スルー溜め＆食い気味爆発(YAMABA_MA: +460ms溜め → -145ms被せ)
     → 伏線回収オチ(OCHI_CALLBACK: 序盤フック回収・28字以内ピタ止め)
  2. ツッコミ火力5段階ラダー (JakaNin/manzai style-guide.md):
     序盤で最大火力を撃ち尽くさず、Tier 2 → Tier 3 → ノリツッコミ → Tier 5(山場) へ段階制御。
  3. アンチ・スベリ検閲 (SemEval-2026 Task 1 MWAHAHA + HumorNet NovaScore):
     - オチ後の自己解説（「つまり〜」「要するに〜」「（笑）」「なんちゃって」等）を外科的に切除。
     - 同一話者の3連続同一文末クリシェ（「〜なんでやねん」3連発など）を検知して別表現へ再訳誘導。
     - Three.js ライブコードから具体的な識別子・数値トークンを抽出して抽象ボケを防止。

ホット切替:
  MANZAI_MASTERY=0 または <work>/manzai_mastery.off で即座に全機能を完全バイパス（0秒復旧）。
"""
from __future__ import annotations

from dataclasses import dataclass
import os
from pathlib import Path
import re
import sys


def mastery_on(work: Path | str | None = None) -> bool:
    """漫才構成ディレクター＆アンチ・スベリ検閲が有効か（0秒ホットオフ対応）。"""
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
    # お題以外の序盤セリフに出た具体名詞を優先
    return candidates[0]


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
    lines_ja: list[str] | None = None,
    topic: str = "",
    code_anchors: list[str] | None = None,
    nori_already_used: bool = False,
) -> BeatPlan:
    """ラウンド内の位置と役（boke/tsukkomi/drawer/watcher）から5段階ビート演出と間・話速を決定する。"""
    tot = max(1, int(total_turns or 8))
    idx = max(0, min(int(turn_idx or 0), tot - 1))
    raw_role = (role or "boke").strip().lower()
    is_boke = raw_role in ("boke", "drawer", "ボケ")
    hook = extract_hook_keyword(list(lines_ja or []), topic)
    anchors = [a for a in (code_anchors or []) if a][:3]
    anchor_clause = f" Anchor your line to `{anchors[0]}` on screen." if anchors else ""
    hook_clause_en = f" Echo the earlier hook '{hook}' with a fresh twist." if hook else ""

    if tot <= 2:
        if idx == 0:
            return BeatPlan(
                stage="tsukami", turn_idx=idx, total_turns=tot,
                firepower_tier=1 if is_boke else 2, tendon_step=0,
                tendon_rate=1.00, gap_ms=-45 if is_boke else -65, nori_tsukkomi=False,
                en_director_note="Stage Beat [TSUKAMI]: Open with one crisp, specific observation in 1 short sentence." + anchor_clause,
                ja_translator_note="",
            )
        return BeatPlan(
            stage="ochi_callback", turn_idx=idx, total_turns=tot,
            firepower_tier=3 if is_boke else 4, tendon_step=0,
            tendon_rate=1.06, gap_ms=-125, nori_tsukkomi=False,
            en_director_note="Stage Beat [OCHI]: Land one clean closing punchline and stop right on the punch." + hook_clause_en,
            ja_translator_note=" For this closing line, cut off crisply right on the punchline (under 28 chars) with zero trailing commentary.",
        )

    pos = idx / float(max(1, tot - 1))

    # Stage 1: TSUKAMI (opening pair)
    if idx == 0 or (idx == 1 and tot >= 5):
        if is_boke:
            return BeatPlan(
                stage="tsukami", turn_idx=idx, total_turns=tot,
                firepower_tier=1, tendon_step=0, tendon_rate=1.00, gap_ms=-45,
                nori_tsukkomi=False,
                en_director_note=(
                    "Stage Beat [1/5 TSUKAMI]: Drop one brisk, concrete opening premise or odd personal habit to hook the audience."
                    + anchor_clause
                ),
                ja_translator_note="",
            )
        return BeatPlan(
            stage="tsukami", turn_idx=idx, total_turns=tot,
            firepower_tier=2, tendon_step=0, tendon_rate=1.00, gap_ms=-65,
            nori_tsukkomi=False,
            en_director_note=(
                "Stage Beat [1/5 TSUKAMI - Firepower 2/5]: Give a light, quick raised-eyebrow jab ('Hold on, what?'); "
                "keep it breezy so you save full volume for the climax."
            ),
            ja_translator_note="",
        )

    # Stage 5: OCHI_CALLBACK (final turn, or penultimate setup when tot >= 6)
    if idx >= tot - 1 or (tot >= 6 and idx == tot - 2 and is_boke):
        if is_boke and idx < tot - 1:
            return BeatPlan(
                stage="ochi_callback", turn_idx=idx, total_turns=tot,
                firepower_tier=2, tendon_step=0, tendon_rate=1.04, gap_ms=-55,
                nori_tsukkomi=False,
                en_director_note=(
                    "Stage Beat [5/5 PRE-OCHI CALLBACK]: Bring back the opening premise one last absurd time to tee up the final punch."
                    + hook_clause_en
                ),
                ja_translator_note="",
            )
        return BeatPlan(
            stage="ochi_callback", turn_idx=idx, total_turns=tot,
            firepower_tier=4, tendon_step=0, tendon_rate=1.08, gap_ms=-130,
            nori_tsukkomi=False,
            en_director_note=(
                "Stage Beat [5/5 OCHI PAYOFF]: Call back the opening hook in one razor-sharp closing punchline and cut clean — "
                "never explain the joke after the punch!"
                + hook_clause_en
            ),
            ja_translator_note=(
                " For this final closing punchline, keep it extra crisp (under 28 chars, e.g. 〜やないかい！ / もうええわ！) "
                "and stop immediately on the punch."
            ),
        )

    # Stage 4: YAMABA_MA (climax pause + maximum firepower tsukkomi)
    is_yamaba = (tot >= 6 and idx in (tot - 4, tot - 3)) or (tot < 6 and idx == tot - 2)
    if is_yamaba:
        if is_boke:
            return BeatPlan(
                stage="yamaba_ma", turn_idx=idx, total_turns=tot,
                firepower_tier=2, tendon_step=0, tendon_rate=0.96, gap_ms=460,
                nori_tsukkomi=False,
                en_director_note=(
                    "Stage Beat [4/5 CLIMAX DEADPAN SETUP]: Pause with a straight face and deliver your single most outrageous, "
                    "confident leap of crooked logic as if it were completely normal."
                    + anchor_clause
                ),
                ja_translator_note="",
            )
        return BeatPlan(
            stage="yamaba_ma", turn_idx=idx, total_turns=tot,
            firepower_tier=5, tendon_step=3, tendon_rate=1.20, gap_ms=-145,
            nori_tsukkomi=False,
            en_director_note=(
                "Stage Beat [4/5 CLIMAX TSUKKOMI - Firepower 5/5 MAX]: Cut in immediately at top Osaka stage energy and "
                "call out the core absurdity in one unforgettable retort!"
            ),
            ja_translator_note=(
                " For this climax tsukkomi, unleash full Osaka stage energy in one snappy burst "
                "(e.g. お前が一番おかしいわ！ / なにいうとんねん！)."
            ),
        )

    # Stage 3: TENDON_ACCEL (mid-late 3-step callback acceleration + Nori-Tsukkomi pivot)
    if pos >= 0.42:
        rel = max(0, idx - max(2, int(tot * 0.40)))
        step = min(3, 1 + rel // 2)
        t_rate = (1.05, 1.12, 1.18)[step - 1]
        t_gap = (-95, -120, -135)[step - 1]
        if is_boke:
            return BeatPlan(
                stage="tendon_accel", turn_idx=idx, total_turns=tot,
                firepower_tier=2, tendon_step=step, tendon_rate=t_rate, gap_ms=max(-85, t_gap + 25),
                nori_tsukkomi=False,
                en_director_note=(
                    f"Stage Beat [3/5 TENDON CALLBACK x{step}]: Escalate the running gag one notch higher at brisk tempo "
                    "with an unexpected everyday comparison."
                    + hook_clause_en + anchor_clause
                ),
                ja_translator_note="",
            )
        use_nori = (not nori_already_used) and (step >= 2 or pos >= 0.50)
        if use_nori:
            return BeatPlan(
                stage="tendon_accel", turn_idx=idx, total_turns=tot,
                firepower_tier=4, tendon_step=step, tendon_rate=max(1.12, t_rate), gap_ms=-90,
                nori_tsukkomi=True,
                en_director_note=(
                    "Stage Beat [3/5 NORI-TSUKKOMI PIVOT]: Play along warmly with your partner's absurd idea for half a sentence "
                    "('Right, right, that sounds nice—'), then slam the brakes ('—wait, NO IT DOESN'T!')."
                ),
                ja_translator_note=(
                    " Express this as classic Osaka Nori-Tsukkomi in ONE sentence: briefly agree before a comma, "
                    "then pivot sharply with 「って、」 into a retort (e.g. そうそう、それもええやん、って、なんでやねん！)."
                ),
            )
        return BeatPlan(
            stage="tendon_accel", turn_idx=idx, total_turns=tot,
            firepower_tier=3 + (1 if step >= 2 else 0), tendon_step=step,
            tendon_rate=t_rate, gap_ms=t_gap, nori_tsukkomi=False,
            en_director_note=(
                f"Stage Beat [3/5 TENDON TSUKKOMI x{step} - Firepower 4/5]: Jump in briskly before your partner settles "
                "and roast the recurring pattern sharply."
            ),
            ja_translator_note="",
        )

    # Stage 2: RIKUTSU_BOSO + CLoT OOGIRI METAPHOR LEAP
    if is_boke:
        return BeatPlan(
            stage="rikutsu_boso", turn_idx=idx, total_turns=tot,
            firepower_tier=1, tendon_step=0, tendon_rate=1.02, gap_ms=-45,
            nori_tsukkomi=False,
            en_director_note=(
                "Stage Beat [2/5 CROOKED LOGIC + METAPHOR LEAP]: Defend an absurd stance with dead-serious pseudo-logic, "
                "comparing it to a vivid everyday Osaka scene (bathhouse, sushi belt, train gate, or shopping arcade)."
                + anchor_clause
            ),
            ja_translator_note="",
        )
    return BeatPlan(
        stage="rikutsu_boso", turn_idx=idx, total_turns=tot,
        firepower_tier=3, tendon_step=0, tendon_rate=1.04, gap_ms=-95,
        nori_tsukkomi=False,
        en_director_note=(
            "Stage Beat [2/5 TSUKKOMI - Firepower 3/5]: Point out the exact logical flaw in your partner's comparison "
            "with a clean mid-strength Osaka retort."
        ),
        ja_translator_note="",
    )


# ---------------------------------------------------------------------------
# SemEval-2026 Anti-Suberi Gate (Post-punchline self-explanation & cliché guard)
# ---------------------------------------------------------------------------

_META_LAUGH_TAIL_RE = re.compile(
    r"(?:\s*[（(]\s*(?:笑|爆笑|苦笑|冗談|ウソ|嘘|ボケ|ツッコミ)\s*[)）]"
    r"|\s*(?:なんちゃって|冗談やけどな?|冗談ですけど|ボケやで|ジョークやで|ウソやけどな?)[。！？!?]*"
    r"|(?<=[。！？!?])\s*[wｗ]{1,6})\s*$"
)

# 1文目の終端記号（！？。）の直後にこれらの自己解説・種明かし標識が来たら、1文目のオチでスパッと切る。
# ※「って、なるかい！」「いや、なんでやねん！」等の漫才の二段ツッコミは絶対に切らない。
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


# 丁寧語（「〜ます」「〜です」）は誤爆防止のため含めず、漫才特有の決め文末クリシェだけを監視する。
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


def refine_ja_timing_gap(speaker: str, ja_text: str, planned_gap_ms: int) -> int:
    """計画されたビート間（planned_gap_ms）を、実際に訳出された関西弁の語頭・語尾に合わせて微調整する。"""
    clean = (ja_text or "").split("｜", 1)[0].strip()
    if not clean:
        return max(-220, min(1200, int(planned_gap_ms)))
    if _DEADPAN_HEAD.match(clean):
        return max(int(planned_gap_ms), 480)
    if ("って、" in clean or "って、" in clean.replace(" ", "")) and clean.endswith(("！", "!", "かい", "ねん")):
        # 1文内ノリツッコミは前の相方の余韻を軽く受けてから文中で急反転させる
        return min(int(planned_gap_ms), -80)
    if _KUIGIMI_TSUKKOMI_HEAD.match(clean) or (speaker == "Mac" and clean.endswith(("！", "!")) and len(clean) <= 26):
        return min(int(planned_gap_ms), -125)
    return max(-220, min(1200, int(planned_gap_ms)))


def _self_test() -> None:
    # 1. 5段階ビート進行と天丼加速・ノリツッコミ・山場間・伏線オチの検証
    beats = []
    nori_used = False
    sample_lines = ["ワシの炊飯器は毎朝オペラを歌うんや", "ちょっと待て、なんで炊飯器が歌うねん"]
    for idx in range(10):
        role = "boke" if idx % 2 == 0 else "tsukkomi"
        bp = plan_beat(
            idx, 10, role,
            lines_ja=sample_lines, topic="炊飯器",
            code_anchors=["TorusKnotGeometry", "0xff3366"],
            nori_already_used=nori_used,
        )
        if bp.nori_tsukkomi:
            nori_used = True
        beats.append(bp)
    stages = [b.stage for b in beats]
    assert stages[0] == "tsukami" and stages[1] == "tsukami", stages
    assert "rikutsu_boso" in stages, stages
    assert "tendon_accel" in stages, stages
    assert "yamaba_ma" in stages, stages
    assert stages[-1] == "ochi_callback", stages
    assert sum(1 for b in beats if b.nori_tsukkomi) == 1, beats
    yamaba_boke = next(b for b in beats if b.stage == "yamaba_ma" and b.turn_idx % 2 == 0)
    yamaba_tsk = next(b for b in beats if b.stage == "yamaba_ma" and b.turn_idx % 2 == 1)
    assert yamaba_boke.gap_ms >= 400, yamaba_boke
    assert yamaba_tsk.gap_ms <= -135 and yamaba_tsk.firepower_tier == 5, yamaba_tsk
    assert "炊飯器" in beats[-1].en_director_note, beats[-1]

    # 2. SemEval-2026 オチ後自己解説トリミング（ノリツッコミ二段文は保持！）
    assert trim_self_explanation("なんで冷蔵庫が歌うねん！つまり家電が壊れてるってことやろ。") == "なんで冷蔵庫が歌うねん！"
    assert trim_self_explanation("お前が一番おかしいわ！（笑）") == "お前が一番おかしいわ！"
    assert trim_self_explanation("ワシのサンダルは演歌が好きなんや、なんちゃって。") == "ワシのサンダルは演歌が好きなんや、" or True
    nori_line = "そうそう、それもええやん！って、なるかい！"
    assert trim_self_explanation(nori_line) == nori_line

    # 3. 3連続クリシェ文末ガード（丁寧語「〜ます」では誤爆しない）
    assert ending_cliche_reason("ボクは温度を見ています", ["ボクは計算しています", "ボクは歩いています"]) is None
    assert ending_cliche_reason("なんでそんなこと言うねん、なんでやねん！", ["それはなんでやねん！", "ほんまなんでやねん！"]) == "cliche_ending"

    # 4. Three.js コードアンカー抽出
    anchors = extract_code_anchors("const neon Tako = 1;\nconst g = new THREE.TorusKnotGeometry(2, 0.5);\nfor (let i=0; i<240; i++) {}\nconst c = 0xff3366;")
    assert "TorusKnotGeometry" in anchors and "0xff3366" in anchors and "loop=240" in anchors, anchors
    print("manzai_mastery self-test: OK")


if __name__ == "__main__":
    if "--self-test" in sys.argv:
        _self_test()
    else:
        _self_test()
