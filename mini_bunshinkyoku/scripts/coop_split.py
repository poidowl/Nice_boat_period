#!/usr/bin/env python3
"""coop_split.py: 特別企画向け「logic.js（物理・AI・状態遷移）＋ visual.js（描画・アート・演出）」完全分離ビルド。

1ファイル肥大化による行番号ズレや二重宣言を防ぎ、Mac が偶数ターンは logic.js、奇数ターンは visual.js に
専念して、合計 800〜950 行級の込み入ったデモ（例：無限大相撲）を壊さずに磨き続けるためのモジュール。
"""
from __future__ import annotations

import coop_code as cc

LOGIC_MAX_LINES = 420
VISUAL_MAX_LINES = 480

STATE_CONTRACT = (
    "SHARED STATE CONTRACT (read/write by logic.js; read-only by visual.js except consuming events):\n"
    "STATE = {\n"
    "  phase: 'shikiri' | 'tachi' | 'tsuppari' | 'yotsu' | 'throw' | 'finish',\n"
    "  timer: 0, bout: 1, winner: 0, ringR: 122, cx: 195, cy: 212,\n"
    "  w1: { x, y, vx, vy, facing: 1, lean, arm, stamina, stance, wins },\n"
    "  w2: { x, y, vx, vy, facing: -1, lean, arm, stamina, stance, wins },\n"
    "  gyoji: { x, y, fanAngle, dir },\n"
    "  cameraShake: 0, flash: 0,\n"
    "  events: [] // push { type: 'salt'|'dust'|'impact'|'slap'|'win', x, y, power }\n"
    "};\n"
)

STARTER_LOGIC = """function stepLogic(STATE, t, dt) {
  STATE.timer += dt;
  STATE.cameraShake = Math.max(0, STATE.cameraShake - dt * 3.5);
  STATE.flash = Math.max(0, STATE.flash - dt * 2.5);
  const w1 = STATE.w1;
  const w2 = STATE.w2;
  const cx = STATE.cx;
  const cy = STATE.cy;
  if (STATE.phase === 'shikiri') {
    w1.x += (cx - 48 - w1.x) * Math.min(1, dt * 6);
    w2.x += (cx + 48 - w2.x) * Math.min(1, dt * 6);
    w1.lean = 0.22; w2.lean = -0.22;
    w1.arm = 0.2 * Math.sin(t * 5); w2.arm = 0.2 * Math.sin(t * 5 + 1);
    STATE.gyoji.fanAngle = Math.sin(t * 3) * 0.2;
    if (STATE.timer > 0.7 && STATE.timer - dt <= 0.7) {
      STATE.events.push({ type: 'salt', x: w1.x + 12, y: cy - 45, power: 1.0 });
      STATE.events.push({ type: 'salt', x: w2.x - 12, y: cy - 45, power: 1.0 });
    }
    if (STATE.timer > 1.8) {
      STATE.phase = 'tachi';
      STATE.timer = 0;
    }
  } else if (STATE.phase === 'tachi') {
    w1.vx = 115; w2.vx = -115;
    w1.x += w1.vx * dt; w2.x += w2.vx * dt;
    w1.lean = 0.45; w2.lean = -0.45;
    if (w2.x - w1.x <= 42) {
      STATE.phase = 'yotsu';
      STATE.timer = 0;
      STATE.cameraShake = 1.0;
      STATE.events.push({ type: 'impact', x: (w1.x + w2.x) * 0.5, y: cy - 35, power: 1.2 });
      STATE.events.push({ type: 'dust', x: (w1.x + w2.x) * 0.5, y: cy, power: 1.0 });
    }
  } else if (STATE.phase === 'yotsu') {
    const push = Math.sin(t * 3.1 + STATE.bout) * 42 + Math.cos(t * 5.7) * 26;
    w1.x += push * dt;
    w2.x = w1.x + 42 + Math.sin(t * 8) * 3;
    w1.lean = 0.3 + Math.sin(t * 6) * 0.08;
    w2.lean = -0.3 - Math.sin(t * 6) * 0.08;
    w1.arm = 0.6 + Math.sin(t * 9) * 0.35;
    w2.arm = 0.6 + Math.cos(t * 9) * 0.35;
    STATE.gyoji.x += ((w1.x + w2.x) * 0.5 - STATE.gyoji.x) * Math.min(1, dt * 4);
    STATE.gyoji.fanAngle = Math.sin(t * 7) * 0.45;
    if (Math.random() < dt * 4) {
      STATE.events.push({ type: 'dust', x: (w1.x + w2.x) * 0.5, y: cy + 4, power: 0.6 });
    }
    if (w1.x < cx - STATE.ringR + 18 || w2.x > cx + STATE.ringR - 18 || STATE.timer > 6.5) {
      STATE.winner = w1.x < cx - STATE.ringR + 18 ? 2 : (w2.x > cx + STATE.ringR - 18 ? 1 : (push >= 0 ? 1 : 2));
      if (STATE.winner === 1) { w1.wins += 1; } else { w2.wins += 1; }
      STATE.phase = 'finish';
      STATE.timer = 0;
      STATE.cameraShake = 0.9;
      STATE.flash = 0.8;
      STATE.events.push({ type: 'win', x: cx, y: cy - 30, power: 1.3 });
    }
  } else {
    STATE.gyoji.fanAngle = STATE.winner === 1 ? -0.9 : 0.9;
    w1.lean = 0; w2.lean = 0;
    if (STATE.timer > 2.2) {
      STATE.phase = 'shikiri';
      STATE.timer = 0;
      STATE.bout += 1;
      STATE.winner = 0;
    }
  }
}"""

STARTER_VISUAL = """const _visParts = [];
function _spawnPart(x, y, vx, vy, col, r, life) {
  if (_visParts.length < 180) {
    _visParts.push({ x: x, y: y, vx: vx, vy: vy, col: col, r: r, life: life, ml: life });
  }
}
function _drawSumo(ctx, STAGE, w, mawashiCol, t) {
  ctx.save();
  ctx.translate(w.x, w.y);
  ctx.rotate(w.lean);
  ctx.fillStyle = STAGE.rgba(0x000000, 0.35);
  ctx.beginPath(); ctx.ellipse(0, 6, 26, 9, 0, 0, Math.PI * 2); ctx.fill();
  ctx.fillStyle = STAGE.hex(0xf2c29b);
  ctx.beginPath(); ctx.ellipse(0, -34, 24, 30, 0, 0, Math.PI * 2); ctx.fill();
  ctx.beginPath(); ctx.arc(0, -70, 12, 0, Math.PI * 2); ctx.fill();
  ctx.fillStyle = STAGE.hex(0x1b161a);
  ctx.beginPath(); ctx.arc(0, -78, 8, Math.PI, Math.PI * 2); ctx.fill();
  ctx.beginPath(); ctx.ellipse(0, -83, 6, 3, 0, 0, Math.PI * 2); ctx.fill();
  ctx.fillStyle = STAGE.hex(0xf2c29b);
  ctx.beginPath(); ctx.ellipse(w.facing * (18 + w.arm * 10), -46, 13, 7, w.facing * 0.25, 0, Math.PI * 2); ctx.fill();
  ctx.fillStyle = STAGE.hex(mawashiCol);
  ctx.fillRect(-23, -24, 46, 13);
  ctx.fillStyle = STAGE.hex(0xf2c29b);
  ctx.beginPath(); ctx.ellipse(-11, -3, 8, 6, 0, 0, Math.PI * 2); ctx.fill();
  ctx.beginPath(); ctx.ellipse(11, -3, 8, 6, 0, 0, Math.PI * 2); ctx.fill();
  ctx.restore();
}
function renderVisual(STATE, ctx, STAGE, t, dt) {
  STAGE.clear(0x110907);
  const shx = STATE.cameraShake > 0 ? (Math.random() - 0.5) * 8 * STATE.cameraShake : 0;
  const shy = STATE.cameraShake > 0 ? (Math.random() - 0.5) * 6 * STATE.cameraShake : 0;
  ctx.save();
  ctx.translate(shx, shy);
  ctx.fillStyle = STAGE.hex(0x3a2012);
  ctx.fillRect(55, 8, 280, 26);
  const cx = STATE.cx;
  const cy = STATE.cy;
  const r = STATE.ringR;
  ctx.fillStyle = STAGE.hex(0xc99a6b);
  ctx.beginPath(); ctx.ellipse(cx, cy + 4, r, r * 0.44, 0, 0, Math.PI * 2); ctx.fill();
  ctx.strokeStyle = STAGE.hex(0xe8c47a);
  ctx.lineWidth = 4;
  ctx.beginPath(); ctx.ellipse(cx, cy + 4, r - 2, r * 0.44 - 2, 0, 0, Math.PI * 2); ctx.stroke();
  ctx.save();
  ctx.translate(STATE.gyoji.x, STATE.gyoji.y);
  ctx.fillStyle = STAGE.hex(0x6b3fa0);
  ctx.beginPath(); ctx.ellipse(0, -18, 12, 18, 0, 0, Math.PI * 2); ctx.fill();
  ctx.fillStyle = STAGE.hex(0xf2c29b);
  ctx.beginPath(); ctx.arc(0, -40, 7, 0, Math.PI * 2); ctx.fill();
  ctx.rotate(STATE.gyoji.fanAngle);
  ctx.fillStyle = STAGE.hex(0xffc940);
  ctx.beginPath(); ctx.ellipse(14, -22, 9, 6, 0, 0, Math.PI * 2); ctx.fill();
  ctx.restore();
  _drawSumo(ctx, STAGE, STATE.w1, 0xc8372d, t);
  _drawSumo(ctx, STAGE, STATE.w2, 0x2463a8, t);
  for (let i = 0; i < STATE.events.length; i++) {
    const ev = STATE.events[i];
    const col = ev.type === 'salt' ? 0xffffff : (ev.type === 'impact' || ev.type === 'win' ? 0xffd24c : 0xd8b48a);
    const cnt = ev.type === 'win' ? 18 : 8;
    for (let k = 0; k < cnt; k++) {
      const a = Math.random() * Math.PI * 2;
      const spd = 25 + Math.random() * 65;
      _spawnPart(ev.x, ev.y, Math.cos(a) * spd, Math.sin(a) * spd - 35, col, 2.5, 0.7);
    }
  }
  for (let i = _visParts.length - 1; i >= 0; i--) {
    const p = _visParts[i];
    p.x += p.vx * dt; p.y += p.vy * dt; p.vy += 120 * dt; p.life -= dt;
    if (p.life <= 0) { _visParts.splice(i, 1); continue; }
    ctx.fillStyle = STAGE.rgba(p.col, Math.max(0, p.life / p.ml));
    ctx.beginPath(); ctx.arc(p.x, p.y, p.r, 0, Math.PI * 2); ctx.fill();
  }
  ctx.restore();
}"""

LOGIC_HINTS = (
    "deepen tachi-ai collision, pushing/tsuppari momentum, and counter-push stamina physics in stepLogic",
    "add realistic sumo moves (yorikiri, uwatenage, tsuppari flurry, utchari ring-edge comeback) to stepLogic",
    "add breathing/footwork stance rhythm, leg lift (shiko), and grip balance shifts in stepLogic",
    "add dynamic gyoji referee positioning, gunbai signals, and dramatic bout-win slow-motion pacing in stepLogic",
)

VISUAL_HINTS = (
    "upgrade wrestler anatomy: shoulders, muscular back/chest shading, facial expression, detailed mawashi sagari fringes, and topknots",
    "enrich the traditional sumo arena: detailed hanging yakata roof with 4 colored tassels, warm volumetric spotlights, and wood beams",
    "upgrade the dohyo ring: clay grain, woven straw tawara bales, white shikiri starting lines, and perspective shadows",
    "add cheering spectator silhouettes, glowing win-count lanterns, salt toss sparkle arcs, and dramatic shockwave rings",
)


def bundle_split(logic_code: str, visual_code: str) -> str:
    """logic.js と visual.js を共有 STATE 経由で 1 本の coop_module.js に安全結合する。"""
    l_src = (logic_code or "").strip()
    v_src = (visual_code or "").strip()
    return (
        "const st = STAGE.canvas2d();\n"
        "const ctx = st.ctx;\n"
        "const W = STAGE.W;\n"
        "const H = STAGE.H;\n"
        "const STATE = {\n"
        "  phase: 'shikiri', timer: 0, bout: 1, winner: 0,\n"
        "  ringR: 122, cx: 195, cy: 212,\n"
        "  w1: { x: 145, y: 212, vx: 0, vy: 0, facing: 1, lean: 0, arm: 0, stamina: 1, stance: 0, wins: 0 },\n"
        "  w2: { x: 245, y: 212, vx: 0, vy: 0, facing: -1, lean: 0, arm: 0, stamina: 1, stance: 0, wins: 0 },\n"
        "  gyoji: { x: 195, y: 148, fanAngle: 0, dir: 0 },\n"
        "  cameraShake: 0, flash: 0, events: []\n"
        "};\n"
        + l_src + "\n"
        + v_src + "\n"
        "return function update(t, dt) {\n"
        "  const safeDt = Math.min(dt > 0 ? dt : 0.016, 0.05);\n"
        "  stepLogic(STATE, t, safeDt);\n"
        "  renderVisual(STATE, ctx, STAGE, t, safeDt);\n"
        "  STATE.events.length = 0;\n"
        "};\n"
    )


def target_module_for_turn(turn: int) -> str:
    """偶数ターン (0, 2, 4...) は logic、奇数ターン (1, 3, 5...) は visual を担当。"""
    return "logic" if (int(turn or 0) % 2 == 0) else "visual"


def validate_module_edit(target: str, new_mod: str, other_mod: str) -> tuple[bool, str, str]:
    """編集した片方モジュール単体の括弧整合を厳密検査し、相方モジュールと結合して coop_code.check に通す。
    → (ok, bundled_body, reason)"""
    if "return function update" in new_mod:
        return False, "", "forbidden_return_update_in_module"
    try:
        chk_mod = cc.check(new_mod)
    except cc.Reject as e:
        return False, "", str(e)[:60]
    if getattr(chk_mod, "repaired", False):
        return False, "", "unbalanced_module_braces"
    clean_mod = chk_mod.body
    if target == "logic":
        if "function stepLogic" not in clean_mod:
            return False, "", "missing_stepLogic"
        if len(clean_mod.splitlines()) > LOGIC_MAX_LINES:
            return False, "", f"logic_too_long:{len(clean_mod.splitlines())}>{LOGIC_MAX_LINES}"
        bundled = bundle_split(clean_mod, other_mod)
    else:
        if "function renderVisual" not in clean_mod:
            return False, "", "missing_renderVisual"
        if len(clean_mod.splitlines()) > VISUAL_MAX_LINES:
            return False, "", f"visual_too_long:{len(clean_mod.splitlines())}>{VISUAL_MAX_LINES}"
        bundled = bundle_split(other_mod, clean_mod)
    try:
        chk = cc.check(bundled)
    except cc.Reject as e:
        return False, "", str(e)[:60]
    if getattr(chk, "repaired", False):
        return False, "", "unbalanced_bundled_braces"
    return True, chk.body, ""


def split_user_prompt(piece: dict, target: str, hint: str, note: str = "", mem_note: str = "") -> str:
    """Mac へ渡す logic.js または visual.js 専用のコンパクトな編集プロンプト。"""
    mod_code = piece.get("logic_code" if target == "logic" else "visual_code") or ""
    lines = mod_code.splitlines()
    numbered = "\n".join(f"{i:3d} | {ln}" for i, ln in enumerate(lines, 1))
    cap = LOGIC_MAX_LINES if target == "logic" else VISUAL_MAX_LINES
    if target == "logic":
        role_note = (
            "TARGET MODULE: logic.js (PURE SUMO PHYSICS, AI & BOUT STATE MACHINE).\n"
            "- Edit ONLY `logic.js`. Must keep `function stepLogic(STATE, t, dt) { ... }`.\n"
            "- NEVER draw on ctx or call STAGE.canvas2d()/STAGE.shader() here — emit visual cues via STATE & STATE.events.\n"
            f"- Keep logic.js under {cap} lines (currently {len(lines)} lines). Use @@ replace / @@ insert after hunks.\n"
        )
    else:
        role_note = (
            "TARGET MODULE: visual.js (PURE ARTISTIC RENDERING, ANATOMY, ARENA & PARTICLES).\n"
            "- Edit ONLY `visual.js`. Must keep `function renderVisual(STATE, ctx, STAGE, t, dt) { ... }`.\n"
            "- Read STATE (w1, w2, gyoji, phase, cameraShake, flash, events); NEVER mutate bout physics.\n"
            "- Unleash your ARTISTIC SENSE: anatomy, shading, mawashi, yakata roof, lighting, crowd, salt/dust/sparks!\n"
            f"- Keep visual.js under {cap} lines (currently {len(lines)} lines). Use @@ replace / @@ insert after hunks.\n"
        )
    s = (
        f"SPECIAL SPLIT-ARCHITECTURE MODE — CYCLE {int(piece.get('turn') or 0) + 1} (ENDLESS)\n"
        f"GOAL: {piece.get('goal', '')}\n"
        + STATE_CONTRACT
        + role_note
        + f"FOCUS THIS TURN: {hint}\n"
    )
    if note:
        s += f"CHROME FEEDBACK: {note}\n"
    if mem_note:
        s += mem_note + "\n"
    s += f"CURRENT {target}.js (line numbers are for EDIT hunks; do not type them):\n{numbered}\n"
    return s
