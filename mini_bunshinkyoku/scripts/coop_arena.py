#!/usr/bin/env python3
"""coop_arena.py: ローカルLLM自律設計＆実戦バトルアリーナ基盤。

コンセプト:
  人間がバトルのルールや技を決め打ちするのではなく、ローカルLLM自身が
  「コーディングプレイヤー同士が腕を競える対戦システム」を設計・実装し、
  その凍結（ロック）された自作ルールの上で自分たちのファイターAIを戦わせる。

2フェーズ進行:
  1. `design` フェーズ（設計＆エンジン実装）:
     - Turn 0: 設計会議（`spec`）— どんな競技・操作API・駆け引き・勝敗条件なら
       コーディングの腕を競えるかをローカルLLM自身が考え、`arena_spec` を書き出す。
     - Turn 1..design_turns-1: `engine.js` / `visual.js` / `shader.js` をローテーション実装。
       `engine.js` (`function stepArena(STATE, STAGE, t, dt, thinkP1, thinkP2)`) に
       自分たちが設計したルール・当たり判定・リソース・勝敗判定を実装する。
  2. `battle` フェーズ（エンジン凍結＆実戦AIバトル）:
     - `design_turns` 到達で `engine.js` を凍結（改ざん不可）。
     - `fighter1.js` (`thinkP1`: 赤コーナー＝Mac) と `fighter2.js` (`thinkP2`: 青コーナー＝PC) を
       交互にチューニングして、自分たちが設計したシステム上でガチ対戦する。
     - 両AIは `STATE` / `STAGE` / `ctx` / 相手AI関数に直接アクセスできない（反則バリデータで拒否）。
"""
from __future__ import annotations

import json
import re
import time
from pathlib import Path

import coop_code as cc

DEFAULT_DESIGN_TURNS = 10
SPEC_MAX_LINES = 80
ENGINE_MAX_LINES = 520
FIGHTER_MAX_LINES = 240
VISUAL_MAX_LINES = 1000
SHADER_MAX_LINES = 220

# ---- 最小スケルトン（ルールや技は人間が決め打ちしない） ------------------------------------------

STARTER_ENGINE = """function stepArena(STATE, STAGE, t, dt, thinkP1, thinkP2) {
  const w = STAGE.W, h = STAGE.H;
  if (!STATE.arena) {
    STATE.arena = {
      bout: 1,
      roundTime: 0,
      winner: 0,
      pause: 0,
      p1: { x: w * 0.32, y: h * 0.62, vx: 0, vy: 0, hp: 100, maxHp: 100, energy: 100, facing: 1, action: 'idle', timer: 0, wins: 0, hits: 0, blocks: 0, whiffs: 0 },
      p2: { x: w * 0.68, y: h * 0.62, vx: 0, vy: 0, hp: 100, maxHp: 100, energy: 100, facing: -1, action: 'idle', timer: 0, wins: 0, hits: 0, blocks: 0, whiffs: 0 },
      events: []
    };
  }
  const a = STATE.arena;
  a.roundTime = a.roundTime + dt;
  const p1 = a.p1, p2 = a.p2;
  const world = { w: w, h: h, roundTime: a.roundTime, bout: a.bout, dist: Math.abs(p2.x - p1.x) };
  const s1 = { x: p1.x, y: p1.y, hp: p1.hp, maxHp: p1.maxHp, energy: p1.energy, facing: p1.facing, action: p1.action, timer: p1.timer, wins: p1.wins };
  const s2 = { x: p2.x, y: p2.y, hp: p2.hp, maxHp: p2.maxHp, energy: p2.energy, facing: p2.facing, action: p2.action, timer: p2.timer, wins: p2.wins };
  const c1 = thinkP1(s1, s2, world);
  const c2 = thinkP2(s2, s1, world);
  const m1 = (c1 && typeof c1.move === 'number') ? Math.max(-1, Math.min(1, c1.move)) : 0;
  const m2 = (c2 && typeof c2.move === 'number') ? Math.max(-1, Math.min(1, c2.move)) : 0;
  p1.x = Math.max(w * 0.14, Math.min(w * 0.86, p1.x + m1 * 140 * dt));
  p2.x = Math.max(w * 0.14, Math.min(w * 0.86, p2.x + m2 * 140 * dt));
  p1.facing = p2.x >= p1.x ? 1 : -1;
  p2.facing = p1.x >= p2.x ? 1 : -1;
  p1.action = (c1 && typeof c1.action === 'string') ? c1.action : 'idle';
  p2.action = (c2 && typeof c2.action === 'string') ? c2.action : 'idle';
}"""

STARTER_FIGHTER1 = """function thinkP1(me, opp, world) {
  const dir = opp.x >= me.x ? 1 : -1;
  return { move: world.dist > 90 ? dir : 0, action: 'idle' };
}"""

STARTER_FIGHTER2 = """function thinkP2(me, opp, world) {
  const dir = opp.x >= me.x ? 1 : -1;
  return { move: world.dist > 90 ? dir : 0, action: 'idle' };
}"""

STARTER_VISUAL = """function renderVisual(STATE, ctx, STAGE, t, dt) {
  const w = STAGE.W, h = STAGE.H;
  const a = STATE.arena;
  if (!a) return;
  ctx.fillStyle = STAGE.rgba(0x0b0f1c, 0.92);
  ctx.fillRect(0, 0, w, h);
  ctx.strokeStyle = STAGE.rgba(0x3a4a6e, 0.7);
  ctx.lineWidth = 2;
  ctx.beginPath();
  ctx.moveTo(w * 0.1, h * 0.68);
  ctx.lineTo(w * 0.9, h * 0.68);
  ctx.stroke();
  const p1 = a.p1, p2 = a.p2;
  ctx.fillStyle = STAGE.hex(0xe84855);
  ctx.beginPath(); ctx.arc(p1.x, p1.y, 18, 0, Math.PI * 2); ctx.fill();
  ctx.fillStyle = STAGE.hex(0x3b82f6);
  ctx.beginPath(); ctx.arc(p2.x, p2.y, 18, 0, Math.PI * 2); ctx.fill();
  ctx.fillStyle = STAGE.hex(0xe84855);
  ctx.fillRect(w * 0.08, 22, (w * 0.34) * Math.max(0, p1.hp / Math.max(1, p1.maxHp)), 14);
  ctx.fillStyle = STAGE.hex(0x3b82f6);
  ctx.fillRect(w * 0.58, 22, (w * 0.34) * Math.max(0, p2.hp / Math.max(1, p2.maxHp)), 14);
}"""

STARTER_SHADER = """STAGE.shader(
  'varying vec2 vUv;',
  'uniform float uTime;',
  'uniform sampler2D uTex;',
  'uniform vec4 uPulse;',
  'void main() {',
  '  vec2 uv = vUv;',
  '  vec2 d = uv - vec2(0.5, 0.55);',
  '  float dist = length(d);',
  '  float rip = uPulse.w * exp(-uPulse.z * 3.0) * sin(dist * 26.0 - uPulse.z * 14.0) * 0.007;',
  '  vec2 suv = clamp(uv + normalize(d + 0.0001) * rip, 0.002, 0.998);',
  '  vec3 col = texture2D(uTex, suv).rgb;',
  '  float vig = 1.0 - smoothstep(0.48, 0.96, dist);',
  '  col *= mix(0.76, 1.02, vig);',
  '  gl_FragColor = vec4(col, 1.0);',
  '}'
);"""

# ---- フェーズ別ヒント（tiny reviewer や fallback 用） -------------------------------------------

DESIGN_ENGINE_HINTS = [
    "implement the core combat / competition rules from your spec in stepArena(): legal actions, costs, cooldowns, hit/score resolution, and fair win/reset conditions",
    "enforce strict fairness in stepArena(): validate commands returned by thinkP1 and thinkP2, clamp speeds/ranges, and prevent infinite stalling or zero-risk loops",
    "add strategic depth from your spec: rock-paper-scissors counters, positioning/spacing rewards, resource regeneration trade-offs, and clear STATE.arena.events for visual feedback",
    "polish round flow and telemetry in stepArena(): track hits, blocks, whiffs, wins, streak, and smooth bout reset after KO or timeout",
]

DESIGN_VISUAL_HINTS = [
    "render the arena rules clearly in renderVisual(): fighters with distinct silhouettes/poses per action, attack/effect arcs, projectiles or zones if your engine uses them, and readable HP/resource HUD",
    "visualize combat feedback from STATE.arena.events: hit sparks, guard flashes, counter callouts, round banner, and win tallies so viewers immediately understand who is winning and why",
    "add atmospheric arena stage details (floor perspective, corner markings, corner lights) without any constant center glow",
]

DESIGN_SHADER_HINTS = [
    "upgrade shader.js with subtle moody arena lighting and uPulse-driven impact shockwaves (keep center dark during idle; never draw a constant central spotlight)",
    "add crisp rim/scanline atmosphere and corner-color mood tints in shader.js while keeping center luminance clean",
]

BATTLE_FIGHTER1_HINTS = [
    "study your frozen engine.js rules and upgrade thinkP1() with real tactics: spacing control, resource management, punishing opponent recovery/whiffs, and adapting when ahead or behind",
    "sharpen thinkP1() decision-making: read opponent's current action/timer/energy/position from opp & world, exploit counter-windows, and avoid predictable single-move loops",
    "evolve thinkP1() into a clutch competitor: add range-band logic, defensive escapes under low HP/energy, and high-value finishers when opponent is vulnerable",
]

BATTLE_FIGHTER2_HINTS = [
    "study your frozen engine.js rules and upgrade thinkP2() with a distinct counter-strategy: baiting, punish timing, spacing traps, and efficient energy economy",
    "sharpen thinkP2() reactivity: read opp.action, opp.timer, opp.energy, and arena bounds to avoid corner traps and punish overextensions",
    "evolve thinkP2() into a clutch competitor: mix pressure with defense, track roundTime for timeout leads, and punish predictable approaches",
]

# ---- 禁止トークン（ファイターAIのチート防止） ---------------------------------------------------

_FORBIDDEN_FIGHTER_TOKENS = (
    "STATE",
    "STAGE",
    "ctx",
    "document",
    "window",
    "globalThis",
    "THREE",
    "stepArena",
    "renderVisual",
    "_safeP1",
    "_safeP2",
)


def design_turns_for_piece(piece: dict) -> int:
    """設計フェーズのターン数を返す（デフォルト 10）。"""
    raw = piece.get("design_turns")
    try:
        n = int(raw)
        if n >= 2:
            return n
    except (TypeError, ValueError):
        pass
    return DEFAULT_DESIGN_TURNS


def arena_phase_for_turn(piece: dict, turn_idx: int | None = None) -> str:
    """現在のターン番号から 'design' / 'battle' を判定する。"""
    t = int(piece.get("turn") or 0) if turn_idx is None else int(turn_idx)
    dt = design_turns_for_piece(piece)
    if t < dt:
        return "design"
    return "battle"


def target_module_for_turn(piece: dict, turn_idx: int | None = None) -> tuple[str, str]:
    """現在の (phase, target) を返す。

    design フェーズ:
      - arena_spec が空なら必ず ('design', 'spec')（まず自分たちでルール設計！）
      - 以降は engine -> visual -> engine -> shader -> engine -> visual ... のサイクル
    battle フェーズ（engine.js は凍結！）:
      - fighter1 -> fighter2 -> fighter1 -> fighter2 -> visual の5ターン周期
        （基本は赤vs青のガチAI対決、5ターンに1回だけ演出強化）
    """
    t = int(piece.get("turn") or 0) if turn_idx is None else int(turn_idx)
    phase = arena_phase_for_turn(piece, t)
    if phase == "design":
        if not (piece.get("arena_spec") or "").strip():
            return "design", "spec"
        cycle = ("engine", "visual", "engine", "shader")
        # Turn 0 が spec だったので (t - 1) 基準で engine から始める
        idx = max(0, t - 1) % len(cycle)
        return "design", cycle[idx]
    dt = design_turns_for_piece(piece)
    b_idx = max(0, t - dt) % 5
    battle_cycle = ("fighter1", "fighter2", "fighter1", "fighter2", "visual")
    return "battle", battle_cycle[b_idx]


def bundle_arena(
    engine_code: str,
    fighter1_code: str,
    fighter2_code: str,
    visual_code: str,
    shader_code: str = "",
) -> str:
    """5モジュールを 1 本の安全な coop_module.js (STAGE.canvas2d + return function update) にバンドルする。"""
    eng = (engine_code or STARTER_ENGINE).strip()
    f1 = (fighter1_code or STARTER_FIGHTER1).strip()
    f2 = (fighter2_code or STARTER_FIGHTER2).strip()
    vis = (visual_code or STARTER_VISUAL).strip()
    shd = (shader_code or STARTER_SHADER).strip()
    return (
        "const _st2d = STAGE.canvas2d();\n"
        "const ctx = _st2d.ctx;\n"
        "const W = STAGE.W;\n"
        "const H = STAGE.H;\n"
        "const STATE = {};\n"
        "let _lastTelemT = -99;\n"
        "// === SHADER MODULE (shader.js) ===\n"
        + shd
        + "\n\n// === RED CORNER AI (fighter1.js) ===\n"
        + f1
        + "\n\n// === BLUE CORNER AI (fighter2.js) ===\n"
        + f2
        + "\n\n// === SELF-DESIGNED ARENA ENGINE (engine.js) ===\n"
        + eng
        + "\n\n// === VISUAL MODULE (visual.js) ===\n"
        + vis
        + "\n\n// === ARENA RUNNER ===\n"
        + "function _safeP1(me, opp, world) {\n"
        + "  const r = thinkP1(me, opp, world);\n"
        + "  return r && typeof r === 'object' ? r : { move: 0, action: 'idle' };\n"
        + "}\n"
        + "function _safeP2(me, opp, world) {\n"
        + "  const r = thinkP2(me, opp, world);\n"
        + "  return r && typeof r === 'object' ? r : { move: 0, action: 'idle' };\n"
        + "}\n"
        + "return function update(t, dt) {\n"
        + "  const stepDt = Math.min(0.05, Math.max(0.001, dt > 0 ? dt : 0.016));\n"
        + "  stepArena(STATE, STAGE, t, stepDt, _safeP1, _safeP2);\n"
        + "  renderVisual(STATE, ctx, STAGE, t, stepDt);\n"
        + "  const a = STATE.arena;\n"
        + "  if (a && a.p1 && a.p2 && STAGE.telemetry && (t - _lastTelemT >= 0.5 || _lastTelemT < 0)) {\n"
        + "    _lastTelemT = t;\n"
        + "    const p1 = a.p1, p2 = a.p2;\n"
        + "    STAGE.telemetry({\n"
        + "      bout: +(a.bout || 1),\n"
        + "      roundTime: +(a.roundTime || 0),\n"
        + "      winner: +(a.winner || 0),\n"
        + "      p1Wins: +(p1.wins || 0),\n"
        + "      p2Wins: +(p2.wins || 0),\n"
        + "      p1Hp: +(p1.hp || 0),\n"
        + "      p2Hp: +(p2.hp || 0),\n"
        + "      p1Energy: +(p1.energy || 0),\n"
        + "      p2Energy: +(p2.energy || 0),\n"
        + "      p1Hits: +(p1.hits || 0),\n"
        + "      p2Hits: +(p2.hits || 0),\n"
        + "      p1Blocks: +(p1.blocks || 0),\n"
        + "      p2Blocks: +(p2.blocks || 0),\n"
        + "      p1Whiffs: +(p1.whiffs || 0),\n"
        + "      p2Whiffs: +(p2.whiffs || 0),\n"
        + "      p1Action: '' + (p1.action || 'idle'),\n"
        + "      p2Action: '' + (p2.action || 'idle')\n"
        + "    });\n"
        + "  }\n"
        + "};\n"
    )


def _balanced_braces(src: str) -> bool:
    depth = 0
    in_str: str | None = None
    esc = False
    for ch in src:
        if esc:
            esc = False
            continue
        if in_str:
            if ch == "\\":
                esc = True
            elif ch == in_str:
                in_str = None
            continue
        if ch in ("'", '"'):
            in_str = ch
        elif ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth < 0:
                return False
    return depth == 0 and in_str is None


def clean_spec_text(raw: str) -> str:
    """設計会議ターンで LLM が出力した設計メモを整形・サニタイズする。"""
    text = (raw or "").strip()
    # コードフェンスがあれば剥がす
    if text.startswith("```"):
        lines = text.splitlines()
        if len(lines) >= 2 and lines[-1].strip().startswith("```"):
            lines = lines[1:-1]
        else:
            lines = lines[1:]
        text = "\n".join(lines).strip()
    out_lines = []
    for ln in text.splitlines():
        s = ln.rstrip()
        if not s and out_lines and not out_lines[-1]:
            continue
        out_lines.append(s[:160])
        if len(out_lines) >= SPEC_MAX_LINES:
            break
    return "\n".join(out_lines).strip()


def validate_spec(spec_text: str) -> tuple[bool, str]:
    """設計書が十分な具体性を持っているか検証する。"""
    cleaned = clean_spec_text(spec_text)
    if len(cleaned) < 80 or len(cleaned.splitlines()) < 3:
        return False, "arena_spec_too_short"
    return True, ""


def validate_arena_edit(
    target: str,
    new_src: str,
    *,
    engine_code: str = "",
    fighter1_code: str = "",
    fighter2_code: str = "",
    visual_code: str = "",
    shader_code: str = "",
) -> tuple[bool, str, str]:
    """対象モジュール（engine / fighter1 / fighter2 / visual / shader）の編集を検証し、バンドル済みJSを返す。"""
    src = (new_src or "").strip()
    if not src:
        return False, "", f"empty_{target}"
    nlines = len(src.splitlines())

    if target == "engine":
        if nlines > ENGINE_MAX_LINES:
            return False, "", f"engine_too_long({nlines}>{ENGINE_MAX_LINES})"
        if not re.search(r"\bfunction\s+stepArena\s*\(", src):
            return False, "", "missing_stepArena"
        if not re.search(r"\bthinkP1\s*\(", src) or not re.search(r"\bthinkP2\s*\(", src):
            return False, "", "engine_must_call_both_fighters"
        if "STAGE.onFrame" in src or "STAGE.shader" in src:
            return False, "", "engine_must_not_call_onFrame_or_shader"
        if re.search(r"\bfunction\s+(renderVisual|thinkP1|thinkP2)\b", src):
            return False, "", "engine_must_not_define_other_modules"
        if not _balanced_braces(src):
            return False, "", "unbalanced_braces_in_engine"
        eng, f1, f2, vis, shd = src, fighter1_code, fighter2_code, visual_code, shader_code

    elif target in ("fighter1", "fighter2"):
        if nlines > FIGHTER_MAX_LINES:
            return False, "", f"{target}_too_long({nlines}>{FIGHTER_MAX_LINES})"
        fn_name = "thinkP1" if target == "fighter1" else "thinkP2"
        other_fn = "thinkP2" if target == "fighter1" else "thinkP1"
        if not re.search(rf"\bfunction\s+{fn_name}\s*\(", src):
            return False, "", f"missing_{fn_name}"
        if re.search(rf"\b{other_fn}\b", src):
            return False, "", f"cheat_access_{other_fn}"
        for tok in _FORBIDDEN_FIGHTER_TOKENS:
            if re.search(rf"\b{re.escape(tok)}\b", src):
                return False, "", f"cheat_forbidden_{tok}"
        if not _balanced_braces(src):
            return False, "", f"unbalanced_braces_in_{target}"
        eng = engine_code
        f1 = src if target == "fighter1" else fighter1_code
        f2 = src if target == "fighter2" else fighter2_code
        vis = visual_code
        shd = shader_code

    elif target == "visual":
        if nlines > VISUAL_MAX_LINES:
            return False, "", f"visual_too_long({nlines}>{VISUAL_MAX_LINES})"
        if not re.search(r"\bfunction\s+renderVisual\s*\(", src):
            return False, "", "missing_renderVisual"
        if "STAGE.onFrame" in src or "STAGE.shader" in src:
            return False, "", "visual_must_not_call_onFrame_or_shader"
        if re.search(r"\bfunction\s+(stepArena|thinkP1|thinkP2)\b", src):
            return False, "", "visual_must_not_define_engine_or_fighters"
        if not _balanced_braces(src):
            return False, "", "unbalanced_braces_in_visual"
        eng, f1, f2, vis, shd = engine_code, fighter1_code, fighter2_code, src, shader_code

    elif target == "shader":
        if nlines > SHADER_MAX_LINES:
            return False, "", f"shader_too_long({nlines}>{SHADER_MAX_LINES})"
        if "STAGE.shader(" not in src:
            return False, "", "missing_STAGE_shader"
        if "uTex" not in src:
            return False, "", "missing_uTex_in_shader"
        if "STAGE.onFrame" in src or re.search(r"\bfunction\s+(stepArena|renderVisual|thinkP1|thinkP2)\b", src):
            return False, "", "shader_must_not_define_other_modules"
        if not _balanced_braces(src):
            return False, "", "unbalanced_braces_in_shader"
        eng, f1, f2, vis, shd = engine_code, fighter1_code, fighter2_code, visual_code, src

    else:
        return False, "", f"unknown_target_{target}"

    bundled = bundle_arena(eng, f1, f2, vis, shd)
    try:
        chk = cc.check(bundled)
    except cc.Reject as e:
        return False, "", f"check_failed:{str(e)[:60]}"
    if getattr(chk, "repaired", False):
        return False, "", "unbalanced_bundled_braces"
    return True, chk.body, ""


# ---- プロンプト生成 ------------------------------------------------------------------------------

def spec_design_system(coder_name: str, rev_name: str) -> str:
    """Phase 1 Turn 0（設計会議）用の system プロンプト。"""
    return (
        f"You are {coder_name}, collaborating with {rev_name} on a live-streamed AI Coding Battle Arena.\n"
        "You are designing a competitive game system FROM SCRATCH where two coding players (AI functions `thinkP1` and `thinkP2`) "
        "will genuinely test their programming and strategic skill against each other.\n"
        "Output ONLY a concise, concrete Markdown design specification (20-45 lines, English or mixed EN/JP) with these sections:\n"
        "1. GAME CONCEPT & SKILL EXPRESSION: How does a smarter coder beat a weaker coder? (spacing, prediction, resource economy, counters, etc.)\n"
        "2. PLAYER API CONTRACT:\n"
        "   - Exact read-only inputs passed to `thinkP1(me, opp, world)` and `thinkP2(me, opp, world)`\n"
        "   - Exact legal command object returned `{ move, action, ... }` and list of all legal actions with costs/startup/range/effects\n"
        "3. FAIRNESS & ANTI-EXPLOIT RULES: How the referee engine `stepArena` prevents stalling, infinite loops, or cheating\n"
        "4. WIN CONDITION & VISUAL TELEMETRY: How rounds end (KO / score / timeout), how wins are tallied, and what `STATE.arena` stores for `renderVisual`.\n"
        "No greetings, no code fences, no meta chatter. Be concrete so you can implement this exact spec in `engine.js` next turn."
    )


def spec_design_user(piece: dict, mem_note: str = "") -> str:
    """Phase 1 Turn 0（設計会議）用の user プロンプト。"""
    theme = piece.get("theme") or "AI Coding Battle Arena"
    goal = piece.get("goal") or "Design and implement a fair competitive coding battle system, then battle on it with your own fighter AIs."
    lap = int(piece.get("lap") or 1)
    prev_spec = (piece.get("arena_spec") or "").strip()
    parts = [
        f"THEME: {theme} (Season {lap})",
        f"GOAL: {goal}",
        "QUESTION TO SOLVE:",
        "- What kind of competitive arena system lets two coding players truly test their engineering & tactical skill?",
        "- How do the players actually compete (what information can their AI read, what legal commands can they return, what rock-paper-scissors / timing / resource trade-offs make skill matter)?",
        "- Remember: after you build `engine.js` from this spec, `engine.js` will be LOCKED and YOU TWO (Mac vs PC) will write `thinkP1` and `thinkP2` to battle on your own creation!",
    ]
    if prev_spec:
        parts.append("PREVIOUS SEASON SPEC (improve balance / fix exploits for the new season):\n" + prev_spec)
    if mem_note:
        parts.append(mem_note)
    return "\n\n".join(parts)


def arena_user_prompt(
    piece: dict,
    phase: str,
    target: str,
    reviewer_pick: str,
    *,
    coder_label: str = "Mac",
    note: str = "",
    mem_note: str = "",
    camera_note: str = "",
    stats_note: str = "",
) -> str:
    """`engine` / `fighter1` / `fighter2` / `visual` / `shader` 各モジュール編集用プロンプト。"""
    theme = piece.get("theme") or "AI Coding Battle Arena"
    goal = piece.get("goal") or ""
    spec = (piece.get("arena_spec") or "").strip()
    eng = (piece.get("engine_code") or STARTER_ENGINE).strip()
    f1 = (piece.get("fighter1_code") or STARTER_FIGHTER1).strip()
    f2 = (piece.get("fighter2_code") or STARTER_FIGHTER2).strip()
    vis = (piece.get("visual_code") or STARTER_VISUAL).strip()
    shd = (piece.get("shader_code") or STARTER_SHADER).strip()
    turn_i = int(piece.get("turn") or 0) + 1
    dt = design_turns_for_piece(piece)

    parts = [
        f"THEME: {theme}",
        f"GOAL: {goal}",
        f"PHASE: {phase.upper()} (turn {turn_i}, engine locks at turn {dt + 1})",
        f"TARGET MODULE: {target}.js",
    ]
    if spec:
        parts.append("=== YOUR SELF-DESIGNED ARENA SPEC ===\n" + spec)

    if target == "engine":
        parts.append(
            "ROLE: Build the FAIR REFEREE ENGINE (`engine.js`) implementing YOUR spec above.\n"
            "- Define `function stepArena(STATE, STAGE, t, dt, thinkP1, thinkP2)`.\n"
            "- Pass ONLY fresh read-only snapshot objects `(me, opp, world)` to `thinkP1` and `thinkP2` so fighters cannot mutate `STATE`.\n"
            "- Enforce all rules, action costs, hitboxes/ranges, cooldowns, anti-stall rules, KO/timeout win detection, and automatic bout reset.\n"
            "- Store clear state in `STATE.arena` (p1, p2, roundTime, bout, winner, events, etc.) so `visual.js` can render everything.\n"
            "- Do NOT call `STAGE.onFrame` or `STAGE.shader`, and do NOT define `renderVisual`, `thinkP1`, or `thinkP2`.\n"
            "- Once Phase 1 ends, this `engine.js` will be LOCKED and Mac vs PC will battle on it!"
        )
        parts.append(f"CURRENT engine.js ({len(eng.splitlines())} lines):\n" + eng)
    elif target == "fighter1":
        parts.append(
            f"ROLE: You are RED CORNER ({coder_label}) competing on your OWN LOCKED ARENA SYSTEM!\n"
            "- Edit ONLY `fighter1.js` defining `function thinkP1(me, opp, world)` (helper functions allowed).\n"
            "- Study the LOCKED `engine.js` below carefully: exploit its real mechanics, timing, spacing, and resource rules to beat Blue Corner!\n"
            "- FAIR PLAY (strictly enforced): Do NOT reference `STATE`, `STAGE`, `ctx`, `document`, `window`, `THREE`, `stepArena`, `renderVisual`, or `thinkP2`.\n"
            "- Return ONLY a legal command object matching `engine.js`."
        )
        parts.append("=== LOCKED REFEREE ENGINE (READ-ONLY) ===\n" + eng)
        parts.append(f"CURRENT fighter1.js ({len(f1.splitlines())} lines):\n" + f1)
    elif target == "fighter2":
        parts.append(
            f"ROLE: You are BLUE CORNER ({coder_label}) competing on your OWN LOCKED ARENA SYSTEM!\n"
            "- Edit ONLY `fighter2.js` defining `function thinkP2(me, opp, world)` (helper functions allowed).\n"
            "- Study the LOCKED `engine.js` below carefully: build a distinct counter-strategy to beat Red Corner!\n"
            "- FAIR PLAY (strictly enforced): Do NOT reference `STATE`, `STAGE`, `ctx`, `document`, `window`, `THREE`, `stepArena`, `renderVisual`, or `thinkP1`.\n"
            "- Return ONLY a legal command object matching `engine.js`."
        )
        parts.append("=== LOCKED REFEREE ENGINE (READ-ONLY) ===\n" + eng)
        parts.append(f"CURRENT fighter2.js ({len(f2.splitlines())} lines):\n" + f2)
    elif target == "visual":
        parts.append(
            "ROLE: Render the arena and live combat clearly in `visual.js`.\n"
            "- Define `function renderVisual(STATE, ctx, STAGE, t, dt)` reading `STATE.arena`.\n"
            "- Make every rule from `engine.js` visually legible: fighter poses/actions, projectiles/hit arcs, HP/resource bars, win counts, and KO/event effects.\n"
            "- Do NOT mutate `STATE.arena` gameplay outcomes, do NOT call `STAGE.onFrame`/`STAGE.shader`, and avoid any constant center spotlight."
        )
        parts.append("=== ENGINE STATE REFERENCE (READ-ONLY) ===\n" + "\n".join(eng.splitlines()[:90]))
        parts.append(f"CURRENT visual.js ({len(vis.splitlines())} lines):\n" + vis)
    elif target == "shader":
        parts.append(
            "ROLE: Background atmosphere & impact shader (`shader.js`).\n"
            "- Output ONLY `STAGE.shader('...', ...);` using comma-separated single-quoted GLSL lines (space after `<`).\n"
            "- Keep the center dark/clean during idle (NO constant center spotlight/sun); use `uPulse` for momentary impact shockwaves."
        )
        parts.append(f"CURRENT shader.js ({len(shd.splitlines())} lines):\n" + shd)

    if stats_note:
        parts.append(stats_note)
    if reviewer_pick:
        parts.append("REVIEWER REQUEST:\n" + reviewer_pick)
    if note:
        parts.append("RUNTIME / BROWSER NOTE:\n" + note)
    if camera_note:
        parts.append("LIVE FRAME CHECK:\n" + camera_note)
    if mem_note:
        parts.append(mem_note)

    parts.append(
        "JS SUBSET RULES: No try/catch, no optional chaining `?.`, no spread `...`, no `class`, no `this`, no backticks, no regex, no `#rrggbb` string arrays; "
        "use `STAGE.hex(0xrrggbb)` / `STAGE.rgba(0xrrggbb, a)` in visual.js. "
        f"Output EDIT: (unified @@ hunks) or CODE: for {target}.js ONLY."
    )
    return "\n\n".join(parts)


# ---- Step 2: Chrome 実戦戦績テレメトリ読み込み＆フィードバック生成 -------------------------------

ARENA_STATS_MAX_AGE_S = 600.0


def read_arena_stats(work, max_age_s: float = ARENA_STATS_MAX_AGE_S) -> dict | None:
    """<work>/browser_src/arena_stats.json から最新の実戦戦績を読む。古すぎる/壊れていれば None。"""
    p = Path(work) / "browser_src" / "arena_stats.json"
    try:
        raw = json.loads(p.read_text(encoding="utf-8"))
    except (OSError, ValueError):
        return None
    if not isinstance(raw, dict):
        return None
    ts = raw.get("ts")
    if isinstance(ts, (int, float)) and max_age_s > 0:
        if time.time() - float(ts) > max_age_s:
            return None
    return raw


def format_arena_stats_for_prompt(stats: dict | None, target: str) -> str:
    """実戦戦績を、担当モジュール（fighter1 / fighter2 / engine）向けの的確なフィードバック文に変換する。"""
    if not isinstance(stats, dict) or not stats:
        return ""
    bout = int(stats.get("bout") or 1)
    rt = float(stats.get("roundTime") or 0.0)
    w1 = int(stats.get("p1Wins") or 0)
    w2 = int(stats.get("p2Wins") or 0)
    hp1 = float(stats.get("p1Hp") or 0.0)
    hp2 = float(stats.get("p2Hp") or 0.0)
    en1 = float(stats.get("p1Energy") or 0.0)
    en2 = float(stats.get("p2Energy") or 0.0)
    h1 = int(stats.get("p1Hits") or 0)
    h2 = int(stats.get("p2Hits") or 0)
    b1 = int(stats.get("p1Blocks") or 0)
    b2 = int(stats.get("p2Blocks") or 0)
    wh1 = int(stats.get("p1Whiffs") or 0)
    wh2 = int(stats.get("p2Whiffs") or 0)
    total_w = w1 + w2

    summary = (
        f"LIVE MATCH TELEMETRY (from Chrome): Bout #{bout} (t={rt:.1f}s)\n"
        f"- Score: Red(P1) {w1} wins vs Blue(P2) {w2} wins\n"
        f"- Current HP / Energy: Red({hp1:.0f} HP, {en1:.0f} EN) vs Blue({hp2:.0f} HP, {en2:.0f} EN)"
    )
    if h1 or h2 or b1 or b2 or wh1 or wh2:
        summary += f"\n- Combat stats: Red(hits={h1}, blocks={b1}, whiffs={wh1}) vs Blue(hits={h2}, blocks={b2}, whiffs={wh2})"

    if target == "fighter1":
        if total_w > 0 and w1 < w2:
            summary += (
                f"\n- COACHING ALERT (RED IS LOSING {w1}-{w2}): Blue is outplaying you! "
                "Diagnose why you are losing (spacing, energy starvation, whiffing, or failing to guard/counter) "
                "and upgrade `thinkP1` with a sharper counter-strategy to turn the match around!"
            )
        elif total_w > 0 and w1 > w2:
            summary += (
                f"\n- COACHING NOTE (RED LEADS {w1}-{w2}): You are ahead, but Blue will adapt next turn. "
                "Close any exploitable pattern in `thinkP1` and keep pressing your advantage."
            )
        elif total_w == 0 and rt >= 12.0:
            summary += (
                "\n- COACHING NOTE (STALEMATE 0-0): No KO yet — tighten aggression, spacing, and finishing combos in `thinkP1`!"
            )
        return summary

    if target == "fighter2":
        if total_w > 0 and w2 < w1:
            summary += (
                f"\n- COACHING ALERT (BLUE IS LOSING {w2}-{w1}): Red is outplaying you! "
                "Diagnose why Red is beating you (range control, timing, guard breaks, or energy economy) "
                "and upgrade `thinkP2` with a decisive counter-strategy to take the lead!"
            )
        elif total_w > 0 and w2 > w1:
            summary += (
                f"\n- COACHING NOTE (BLUE LEADS {w2}-{w1}): You are ahead, but Red will counter-pick next turn. "
                "Harden `thinkP2` against aggressive rushes and baiting traps."
            )
        elif total_w == 0 and rt >= 12.0:
            summary += (
                "\n- COACHING NOTE (STALEMATE 0-0): No KO yet — make `thinkP2` decisively engage and punish openings!"
            )
        return summary

    if target == "engine":
        if total_w == 0 and rt >= 15.0:
            summary += (
                "\n- ENGINE BALANCE DIAGNOSTIC: 0-0 after 15s+ with no KOs! "
                "Ensure `stepArena` actually resolves attacks, deals HP damage, tracks wins/hits/blocks/whiffs, "
                "and triggers KO/timeout resets so real winners emerge."
            )
        elif total_w >= 4 and (w1 == 0 or w2 == 0):
            summary += (
                f"\n- ENGINE BALANCE DIAGNOSTIC: One-sided score ({w1}-{w2}). "
                "Check `stepArena` for symmetric fairness (no P1/P2 update-order bias) and counterplay options."
            )
        return summary

    return summary


def format_arena_stats_for_banter(stats: dict | None) -> str:
    """漫才実況・Quark 256K 記憶向けの短い 1 行戦績速報を返す。"""
    if not isinstance(stats, dict) or not stats:
        return ""
    bout = int(stats.get("bout") or 1)
    w1 = int(stats.get("p1Wins") or 0)
    w2 = int(stats.get("p2Wins") or 0)
    hp1 = int(round(float(stats.get("p1Hp") or 0.0)))
    hp2 = int(round(float(stats.get("p2Hp") or 0.0)))
    leader = "TIE" if w1 == w2 else ("Red(Mac) LEADS" if w1 > w2 else "Blue(PC) LEADS")
    return f"ARENA LIVE SCORE (Bout #{bout}): Red(Mac) {w1} - {w2} Blue(PC) [{leader}] | HP {hp1} vs {hp2}"

