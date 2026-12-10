#!/usr/bin/env python3
"""coop_split.py: 特別企画向け「logic.js（物理・AI・状態遷移）＋ visual.js（描画・アート・演出）」完全分離ビルド。

1ファイル肥大化による行番号ズレや二重宣言を防ぎ、Mac が偶数ターンは logic.js、奇数ターンは visual.js に
専念して、合計 800〜950 行級の込み入ったデモ（例：無限大相撲）を壊さずに磨き続けるためのモジュール。
"""
from __future__ import annotations

import re
import struct
from pathlib import Path

import coop_code as cc

LOGIC_MAX_LINES = 800
VISUAL_MAX_LINES = 1100
SHADER_MAX_LINES = 220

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
    "add articulated two-segment arms with bending elbow joints, forearms, and open-palm tsuppari/grappling hands for both wrestlers",
    "upgrade wrestler anatomy: shoulders, muscular back/chest shading, facial expression, detailed mawashi sagari fringes, and topknots",
    "enrich the traditional sumo arena: detailed hanging yakata roof with 4 colored tassels, carved wood beams, and shimenawa rope",
    "upgrade the dohyo ring: clay grain, woven straw tawara bales, white shikiri starting lines, and crisp contact shadows",
    "add cheering spectator silhouettes, paper win-count banners along the rafters, salt toss arcs, and brief impact dust",
)

MARTIAL_STARTER_LOGIC = """function stepLogic(STATE, t, dt) {
  STATE.timer += dt;
  STATE.cameraShake = Math.max(0, STATE.cameraShake - dt * 3.5);
  STATE.flash = Math.max(0, STATE.flash - dt * 2.8);
  const w1 = STATE.w1;
  const w2 = STATE.w2;
  const cx = STATE.cx;
  const cy = STATE.cy;
  if (STATE.phase === 'shikiri') {
    w1.x += (cx - 64 - w1.x) * Math.min(1, dt * 6);
    w2.x += (cx + 64 - w2.x) * Math.min(1, dt * 6);
    w1.lean = 0.08 * Math.sin(t * 5);
    w2.lean = -0.08 * Math.sin(t * 5 + 1);
    w1.arm = 0.35 + 0.15 * Math.sin(t * 6);
    w2.arm = 0.35 + 0.15 * Math.cos(t * 6);
    w1.stance = Math.sin(t * 4) * 0.4;
    w2.stance = Math.cos(t * 4) * 0.4;
    if (STATE.timer > 1.5) { STATE.phase = 'tachi'; STATE.timer = 0; }
  } else if (STATE.phase === 'tachi') {
    w1.x += 95 * dt; w2.x -= 95 * dt;
    w1.lean = 0.25; w2.lean = -0.25;
    w1.arm = 0.9; w2.arm = 0.9;
    if (w2.x - w1.x <= 56) {
      STATE.phase = 'tsuppari'; STATE.timer = 0;
      STATE.cameraShake = 0.85;
      STATE.events.push({ type: 'impact', x: (w1.x + w2.x) * 0.5, y: cy - 42, power: 1.0 });
    }
  } else if (STATE.phase === 'tsuppari') {
    const sway = Math.sin(t * 4.2 + STATE.bout) * 48;
    w1.x = Math.max(cx - 105, Math.min(cx + 45, w1.x + sway * dt));
    w2.x = Math.max(cx - 45, Math.min(cx + 105, w1.x + 56 + Math.sin(t * 7) * 14));
    w1.arm = 0.5 + 0.5 * Math.sin(t * 11);
    w2.arm = 0.5 + 0.5 * Math.cos(t * 11);
    w1.stance = Math.sin(t * 8) * 0.8;
    w2.stance = Math.cos(t * 8) * 0.8;
    w1.lean = 0.18 * Math.sin(t * 5);
    w2.lean = -0.18 * Math.cos(t * 5);
    if (Math.random() < dt * 3.5) {
      STATE.events.push({ type: 'slap', x: (w1.x + w2.x) * 0.5, y: cy - 46, power: 0.7 });
    }
    if (STATE.timer > 5.2) {
      STATE.winner = (STATE.bout % 2 === 1) ? 1 : 2;
      if (STATE.winner === 1) { w1.wins += 1; } else { w2.wins += 1; }
      STATE.phase = 'finish'; STATE.timer = 0;
      STATE.cameraShake = 1.0; STATE.flash = 0.6;
      STATE.events.push({ type: 'win', x: cx, y: cy - 44, power: 1.2 });
    }
  } else {
    w1.lean = STATE.winner === 2 ? -0.45 : 0.05;
    w2.lean = STATE.winner === 1 ? 0.45 : -0.05;
    if (STATE.timer > 2.0) {
      STATE.phase = 'shikiri'; STATE.timer = 0; STATE.bout += 1; STATE.winner = 0;
    }
  }
}"""

MARTIAL_STARTER_VISUAL = """const _visParts = [];
function _spawnPart(x, y, vx, vy, col, r, life) {
  if (_visParts.length < 180) {
    _visParts.push({ x: x, y: y, vx: vx, vy: vy, col: col, r: r, life: life, ml: life });
  }
}
function _drawArm(ctx, STAGE, sx, sy, f, reach, lift, col, shade) {
  const ex = sx + f * (14 + reach * 8);
  const ey = sy + 8 - lift * 10;
  const hx = ex + f * (13 + reach * 9);
  const hy = ey - 4 - lift * 12;
  ctx.lineCap = 'round';
  ctx.strokeStyle = STAGE.hex(shade); ctx.lineWidth = 6;
  ctx.beginPath(); ctx.moveTo(sx, sy); ctx.lineTo(ex, ey); ctx.lineTo(hx, hy); ctx.stroke();
  ctx.strokeStyle = STAGE.hex(col); ctx.lineWidth = 4;
  ctx.beginPath(); ctx.moveTo(sx, sy); ctx.lineTo(ex, ey); ctx.lineTo(hx, hy); ctx.stroke();
  ctx.fillStyle = STAGE.hex(col);
  ctx.beginPath(); ctx.arc(hx, hy, 4, 0, Math.PI * 2); ctx.fill();
}
function _drawFighter(ctx, STAGE, w, outfitCol, accentCol) {
  const f = w.facing;
  ctx.save();
  ctx.translate(w.x, w.y);
  ctx.rotate(w.lean);
  ctx.fillStyle = STAGE.rgba(0x000000, 0.35);
  ctx.beginPath(); ctx.ellipse(0, 4, 24, 7, 0, 0, Math.PI * 2); ctx.fill();
  // Far arm (behind torso)
  _drawArm(ctx, STAGE, f * 6, -54, f, w.arm * 0.7, 0.4 + w.arm * 0.4, 0xe8b993, 0xb88662);
  // Legs with knee bend
  const k1 = w.stance * 10;
  ctx.strokeStyle = STAGE.hex(outfitCol); ctx.lineWidth = 7; ctx.lineCap = 'round';
  ctx.beginPath(); ctx.moveTo(-6, -24); ctx.lineTo(-10 - k1 * 0.4, -12); ctx.lineTo(-12 - k1 * 0.6, 0); ctx.stroke();
  ctx.beginPath(); ctx.moveTo(6, -24); ctx.lineTo(10 + k1 * 0.5, -12); ctx.lineTo(14 + k1 * 0.8, 0); ctx.stroke();
  // Torso & head
  ctx.fillStyle = STAGE.hex(outfitCol);
  ctx.beginPath(); ctx.ellipse(0, -44, 15, 22, 0, 0, Math.PI * 2); ctx.fill();
  ctx.fillStyle = STAGE.hex(accentCol);
  ctx.fillRect(-15, -30, 30, 6);
  ctx.fillStyle = STAGE.hex(0xf2c29b);
  ctx.beginPath(); ctx.arc(0, -74, 11, 0, Math.PI * 2); ctx.fill();
  // Near arm (in front of torso)
  _drawArm(ctx, STAGE, -f * 6, -52, f, 0.2 + w.arm * 0.9, 0.2 + w.arm * 0.7, 0xf2c29b, 0xc9966f);
  ctx.restore();
}
function renderVisual(STATE, ctx, STAGE, t, dt) {
  STAGE.clear(0x101320);
  const shx = STATE.cameraShake > 0 ? (Math.random() - 0.5) * 7 * STATE.cameraShake : 0;
  const shy = STATE.cameraShake > 0 ? (Math.random() - 0.5) * 5 * STATE.cameraShake : 0;
  ctx.save();
  ctx.translate(shx, shy);
  const cx = STATE.cx;
  const cy = STATE.cy;
  ctx.fillStyle = STAGE.hex(0x2a2438);
  ctx.beginPath(); ctx.ellipse(cx, cy + 8, STATE.ringR + 12, 46, 0, 0, Math.PI * 2); ctx.fill();
  ctx.strokeStyle = STAGE.hex(0xffc940); ctx.lineWidth = 3;
  ctx.beginPath(); ctx.ellipse(cx, cy + 8, STATE.ringR + 8, 42, 0, 0, Math.PI * 2); ctx.stroke();
  _drawFighter(ctx, STAGE, STATE.w1, 0xe84a3c, 0xffd24c);
  _drawFighter(ctx, STAGE, STATE.w2, 0x2b7de9, 0x40f5b8);
  for (let i = 0; i < STATE.events.length; i++) {
    const ev = STATE.events[i];
    const col = ev.type === 'win' ? 0xffd24c : 0x70f5ff;
    const cnt = ev.type === 'win' ? 18 : 9;
    for (let k = 0; k < cnt; k++) {
      const a = Math.random() * Math.PI * 2;
      const spd = 30 + Math.random() * 75;
      _spawnPart(ev.x, ev.y, Math.cos(a) * spd, Math.sin(a) * spd - 30, col, 2.6, 0.65);
    }
  }
  for (let i = _visParts.length - 1; i >= 0; i--) {
    const p = _visParts[i];
    p.x += p.vx * dt; p.y += p.vy * dt; p.vy += 110 * dt; p.life -= dt;
    if (p.life <= 0) { _visParts.splice(i, 1); continue; }
    ctx.fillStyle = STAGE.rgba(p.col, Math.max(0, p.life / p.ml));
    ctx.beginPath(); ctx.arc(p.x, p.y, p.r, 0, Math.PI * 2); ctx.fill();
  }
  ctx.restore();
}"""

MARTIAL_LOGIC_HINTS = (
    "deepen authentic combat rhythm, footwork, feints, dodges, and signature strikes/kicks for this martial art in stepLogic",
    "add realistic exchanges: parries, counters, stamina/balance shifts, and dramatic signature finishes in stepLogic",
    "enrich multi-phase choreography: opening stance/ritual, dynamic combos, knockbacks, and bout celebration in stepLogic",
    "add responsive spacing, combo timing, camera shake triggers, and rich STATE.events impact bursts in stepLogic",
)

MARTIAL_VISUAL_HINTS = (
    "upgrade both fighters' authentic attire, silhouettes, articulated two-segment arms/elbows/legs, and expressive poses (both near and far limbs clearly visible)",
    "transform the arena into an iconic cultural venue for this martial art: architecture, floor/mat/ring details, lighting, and props",
    "add rich atmosphere: musicians/referee/spectator silhouettes, motion trails on strikes/kicks, dust/sparks, and cultural color palette",
    "polish foreground/background depth, shadows, dramatic rim lighting, and celebratory score/round indicators",
)

STARTER_SHADER = """STAGE.shader(
  'varying vec2 vUv;',
  'uniform float uTime;',
  'uniform sampler2D uTex;',
  'uniform vec4 uPulse;',
  'void main() {',
  '  vec2 uv = vUv;',
  '  vec2 d = uv - vec2(0.5, 0.58);',
  '  float dist = length(d);',
  '  float hit = uPulse.w * exp(-uPulse.z * 3.5);',
  '  float rip = hit * sin(dist * 28.0 - uPulse.z * 14.0) * 0.008;',
  '  vec2 suv = clamp(uv + normalize(d + 0.0001) * rip, 0.002, 0.998);',
  '  vec3 col = texture2D(uTex, suv).rgb;',
  '  float vig = 1.0 - smoothstep(0.52, 0.98, dist);',
  '  col *= mix(0.80, 1.02, vig);',
  '  gl_FragColor = vec4(col, 1.0);',
  '}'
);"""

SHADER_HINTS = (
    "add crisp filmic color grading (rich shadows, natural midtone contrast) keeping the center 100% clear of any constant glow in STAGE.shader",
    "upgrade transient uPulse shockwave distortion with brief edge chromatic split ONLY during impacts (zero effect at rest) in STAGE.shader",
    "add subtle paper/wood texture grain and rich warm-shadow color grading without adding any center spotlight in STAGE.shader",
    "polish crisp peripheral depth vignette and subtle transient uPulse ring ripple (NEVER a constant center light) in STAGE.shader",
)

_ADDITIVE_COLOR_RE = re.compile(
    r"\b(?:col|color|rgb|c|frag|outCol|finalCol|gl_FragColor(?:\.rgb)?)\s*\+=([^;]+)",
    re.I,
)
_RADIAL_GLOW_TOKEN_RE = re.compile(
    r"\b(?:spot|spotlight|bloom|glow|halo|aura|beam|godray|ray|center|centre|flare|rad)\b|exp\s*\(|smoothstep\s*\(|pow\s*\(|1\.0\s*-\s*dist",
    re.I,
)


def has_constant_center_glow_shader(shader_src: str) -> bool:
    """shader.js が画面中央などを常時加算発光（uPulse 非連動のスポットライト/ブルーム）させていれば True。"""
    clean = cc.strip_comments(shader_src or "")
    for m in _ADDITIVE_COLOR_RE.finditer(clean):
        rhs = m.group(1)
        if "uPulse" in rhs:
            continue
        # 間接変数に uPulse が入っているケースも1段階だけ確認
        if _RADIAL_GLOW_TOKEN_RE.search(rhs):
            # もし rhs の識別子がすべて uPulse 由来の減衰変数なら許可
            ids = [tok for tok in re.findall(r"\b[A-Za-z_][A-Za-z0-9_]*\b", rhs)
                   if tok not in ("vec2", "vec3", "vec4", "float", "exp", "pow", "sin", "cos", "max", "min", "clamp", "smoothstep", "mix", "length")]
            if ids and all(
                re.search(rf"\b{re.escape(v)}\b\s*=\s*[^;]*\buPulse\b", clean)
                for v in ids
                if re.search(rf"\b{re.escape(v)}\b\s*=", clean)
            ) and any(re.search(rf"\b{re.escape(v)}\b\s*=\s*[^;]*\buPulse\b", clean) for v in ids):
                continue
            return True
    return False


def has_unclosed_canvas_glow(visual_src: str) -> bool:
    """visual.js で STAGE.glow(true) や 'lighter' をONにしたまま OFF に戻していない場合 True。"""
    clean = cc.strip_comments(visual_src or "")
    turns_on = bool(re.search(r"\bSTAGE\s*\.\s*glow\s*\(\s*(?:true|1)\s*\)|globalCompositeOperation\s*=\s*['\"]lighter['\"]", clean))
    if not turns_on:
        return False
    turns_off = bool(re.search(r"\bSTAGE\s*\.\s*glow\s*\(\s*(?:false|0)\s*\)|globalCompositeOperation\s*=\s*['\"]source-over['\"]", clean))
    return not turns_off


def analyze_live_frame(work) -> str:
    """<work>/browser_src/frame.bin の実ピクセルから明暗・中央白飛び・彩度・動きを軽量計測して英語1行で返す。"""
    p = Path(work) / "browser_src" / "frame.bin"
    try:
        raw = p.read_bytes()
        if len(raw) < 32:
            return ""
        magic, _ver, gen, w, h, _ts = struct.unpack("<4sIQIIQ", raw[:32])
        fb = w * h * 3
        if magic != b"BSRC" or w <= 0 or h <= 0 or len(raw) < 32 + 2 * fb:
            return ""
        s0 = raw[32:32 + fb]
        s1 = raw[32 + fb:32 + 2 * fb]
        cur = s1 if (gen % 2 == 1) else s0
        # 8px ストライドで超軽量サンプリング (~2,000 px, <3ms)
        band_sum = [0.0, 0.0, 0.0]
        band_n = [0, 0, 0]
        center_sum, center_n = 0.0, 0
        outer_sum, outer_n = 0.0, 0
        cx0, cx1 = int(w * 0.32), int(w * 0.68)
        cy0, cy1 = int(h * 0.30), int(h * 0.70)
        sat_sum = 0.0
        diff_sum = 0.0
        tot = 0
        for y in range(4, h, 8):
            bi = 0 if y < h // 3 else (1 if y < (2 * h) // 3 else 2)
            in_cy = cy0 <= y <= cy1
            row = y * w * 3
            for x in range(4, w, 8):
                o = row + x * 3
                r, g, b = cur[o], cur[o + 1], cur[o + 2]
                lum = 0.299 * r + 0.587 * g + 0.114 * b
                band_sum[bi] += lum
                band_n[bi] += 1
                if in_cy and (cx0 <= x <= cx1):
                    center_sum += lum
                    center_n += 1
                else:
                    outer_sum += lum
                    outer_n += 1
                sat_sum += max(r, g, b) - min(r, g, b)
                diff_sum += abs(s0[o] - s1[o]) + abs(s0[o + 1] - s1[o + 1]) + abs(s0[o + 2] - s1[o + 2])
                tot += 1
        if tot == 0:
            return ""
        top_l = band_sum[0] / max(1, band_n[0])
        mid_l = band_sum[1] / max(1, band_n[1])
        bot_l = band_sum[2] / max(1, band_n[2])
        center_l = center_sum / max(1, center_n)
        outer_l = outer_sum / max(1, outer_n)
        sat = sat_sum / tot
        mot = diff_sum / (tot * 3.0)
        notes = []
        if center_l > 160 or (center_l > 118 and (center_l - outer_l) > 42):
            notes.append("CENTER HOTSPOT GLARE DETECTED (remove any constant center radialGradient, spotlight, or additive glow so fighters stay crisp!)")
        if top_l < 22:
            notes.append("top background architecture is very dark (add crisp roof/sky/rafter details)")
        if bot_l < 18:
            notes.append("bottom foreground is empty/dark (add crowd/tawara/floor depth)")
        if mid_l < 28 and center_l < 40:
            notes.append("overall mid-ground is dark (brighten venue walls and outfit colors evenly without adding a center glow)")
        if sat < 24:
            notes.append("palette looks muted (boost rich vermilion/indigo/gold surface colors)")
        if mot < 0.8:
            notes.append("motion looks low (add livelier footwork/sway/action)")
        diag = "; ".join(notes) if notes else "balanced crisp lighting and active motion"
        perf = ""
        try:
            mp = Path(work) / "browser_src" / "metrics.jsonl"
            if mp.is_file():
                tail = mp.read_bytes()[-1024:].decode("utf-8", "replace").strip().splitlines()
                if tail:
                    import json as _json
                    m = _json.loads(tail[-1])
                    favg = float(m.get("frame_avg_ms") or 0.0)
                    if favg > 0:
                        perf = f", render_cost={favg:.1f}ms/8ms"
        except (OSError, ValueError, TypeError):
            pass
        return (
            f"LIVE CAMERA METRICS (actual 390x338 pixels): "
            f"brightness top={top_l:.0f} mid={mid_l:.0f} bot={bot_l:.0f} center_core={center_l:.0f} (0-255), "
            f"color_richness={sat:.0f}, motion={mot:.1f}{perf}. Suggestion: {diag}."
        )
    except (OSError, struct.error, ValueError):
        return ""


def bundle_split(logic_code: str, visual_code: str, shader_code: str = "") -> str:
    """logic.js + visual.js (+ 任意の shader.js) を共有 STATE 経由で 1 本の coop_module.js に安全結合する。"""
    l_src = (logic_code or "").strip()
    v_src = (visual_code or "").strip()
    s_src = (shader_code or "").strip()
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
        + (s_src + "\n" if s_src else "")
        + l_src + "\n"
        + v_src + "\n"
        "return function update(t, dt) {\n"
        "  const safeDt = Math.min(dt > 0 ? dt : 0.016, 0.05);\n"
        "  stepLogic(STATE, t, safeDt);\n"
        "  if (STATE.cameraShake > 0.75) { STAGE.pulse(STATE.cx, STATE.cy, Math.min(1.2, STATE.cameraShake)); }\n"
        "  renderVisual(STATE, ctx, STAGE, t, safeDt);\n"
        "  STATE.events.length = 0;\n"
        "};\n"
    )


def target_module_for_turn(turn: int, has_shader: bool = True) -> str:
    """3層ローテーション: 0→logic, 1→visual, 2→shader（has_shader=Falseなら logic/visual 2層交互）。"""
    t = int(turn or 0)
    if has_shader:
        return ("logic", "visual", "shader")[t % 3]
    return "logic" if (t % 2 == 0) else "visual"


def validate_module_edit(target: str, new_mod: str, other_mod: str, shader_mod: str = "") -> tuple[bool, str, str]:
    """編集した片方モジュール単体の括弧整合を厳密検査し、全モジュールを結合して coop_code.check に通す。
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
        if clean_mod.count("function stepLogic") > 1:
            return False, "", "duplicate_stepLogic"
        if len(clean_mod.splitlines()) > LOGIC_MAX_LINES:
            return False, "", f"logic_too_long:{len(clean_mod.splitlines())}>{LOGIC_MAX_LINES}"
        bundled = bundle_split(clean_mod, other_mod, shader_mod)
    elif target == "visual":
        if "function renderVisual" not in clean_mod:
            return False, "", "missing_renderVisual"
        if clean_mod.count("function renderVisual") > 1:
            return False, "", "duplicate_renderVisual"
        if len(clean_mod.splitlines()) > VISUAL_MAX_LINES:
            return False, "", f"visual_too_long:{len(clean_mod.splitlines())}>{VISUAL_MAX_LINES}"
        if has_unclosed_canvas_glow(clean_mod):
            return False, "", "unclosed_STAGE_glow_must_reset_glow_false"
        bundled = bundle_split(other_mod, clean_mod, shader_mod)
    else:
        if "STAGE.shader(" not in clean_mod:
            return False, "", "missing_STAGE_shader"
        if "uTex" not in clean_mod:
            return False, "", "missing_uTex_in_shader"
        if len(clean_mod.splitlines()) > SHADER_MAX_LINES:
            return False, "", f"shader_too_long:{len(clean_mod.splitlines())}>{SHADER_MAX_LINES}"
        if has_constant_center_glow_shader(clean_mod):
            return False, "", "constant_center_glow_forbidden_gate_with_uPulse"
        bundled = bundle_split(other_mod, shader_mod, clean_mod)
    try:
        chk = cc.check(bundled)
    except cc.Reject as e:
        return False, "", str(e)[:60]
    if getattr(chk, "repaired", False):
        return False, "", "unbalanced_bundled_braces"
    return True, chk.body, ""


def split_user_prompt(piece: dict, target: str, hint: str, note: str = "", mem_note: str = "",
                      camera_note: str = "") -> str:
    """Mac へ渡す logic.js / visual.js / shader.js 専用のコンパクトな編集プロンプト。"""
    key = {"logic": "logic_code", "visual": "visual_code", "shader": "shader_code"}[target]
    mod_code = piece.get(key) or ""
    lines = mod_code.splitlines()
    numbered = "\n".join(f"{i:3d} | {ln}" for i, ln in enumerate(lines, 1))
    cap = {"logic": LOGIC_MAX_LINES, "visual": VISUAL_MAX_LINES, "shader": SHADER_MAX_LINES}[target]
    if target == "logic":
        role_note = (
            "TARGET MODULE: logic.js (PURE MARTIAL-ARTS PHYSICS, AI & COMBAT CHOREOGRAPHY).\n"
            "- Edit ONLY `logic.js`. Must keep `function stepLogic(STATE, t, dt) { ... }`.\n"
            "- NEVER draw on ctx or call STAGE.canvas2d()/STAGE.shader() here — emit visual cues via STATE & STATE.events.\n"
            f"- Keep logic.js under {cap} lines (currently {len(lines)} lines). Use @@ replace / @@ insert after hunks.\n"
        )
    elif target == "visual":
        role_note = (
            "TARGET MODULE: visual.js (PURE ARTISTIC RENDERING, AUTHENTIC ATTIRE, ANATOMY & ARENA).\n"
            "- Edit ONLY `visual.js`. Must keep `function renderVisual(STATE, ctx, STAGE, t, dt) { ... }`.\n"
            "- Read STATE (w1, w2, gyoji, phase, cameraShake, flash, events); NEVER mutate combat physics.\n"
            "- STRICT NO-CENTER-GLOW RULE: NEVER draw a constant center spotlight, large createRadialGradient halo over (cx, cy) / (W/2, H/2), or leave STAGE.glow(true) on — it washes out the fighters! Keep linework crisp and reset STAGE.glow(false) immediately after small hit sparks.\n"
            "- Unleash your ARTISTIC SENSE: authentic venue, costumes, articulated arms/elbows/legs with proper facing symmetry, crowd, and strike trails!\n"
            f"- Keep visual.js under {cap} lines (currently {len(lines)} lines). Use @@ replace / @@ insert after hunks.\n"
        )
    else:
        role_note = (
            "TARGET MODULE: shader.js (FULLSCREEN GLSL POST-PROCESSING LAYER OVER uTex).\n"
            "- Edit ONLY `shader.js`. Must keep a single `STAGE.shader('line1', 'line2', ...);` call sampling `uTex`.\n"
            "- Available uniforms: varying vec2 vUv; uniform float uTime, uDt; uniform vec2 uRes; uniform sampler2D uTex; uniform vec4 uPulse;\n"
            "- STRICT NO-CENTER-GLOW RULE: NEVER put a constant spotlight, radial bloom, or permanent additive glow in the middle of the screen (`col += ... * exp(...)` without `uPulse` is REJECTED)! Keep the center crystal-clear; any flash MUST be multiplied by `uPulse.w * exp(-uPulse.z * 3.5)` so it is 0.0 at rest.\n"
            "- Use separate comma-separated single-quoted GLSL lines (NO backticks, NO \\n, space after '<').\n"
            f"- Keep shader.js under {cap} lines (currently {len(lines)} lines). Use CODE: or @@ replace.\n"
        )
    s = (
        f"SPECIAL 3-LAYER SPLIT ARCHITECTURE — CYCLE {int(piece.get('turn') or 0) + 1} (ENDLESS)\n"
        f"GOAL: {piece.get('goal', '')}\n"
        + STATE_CONTRACT
        + role_note
        + f"FOCUS THIS TURN: {hint}\n"
    )
    if len(lines) >= int(cap * 0.85):
        s += (
            f"IMPORTANT: {target}.js is at {len(lines)}/{cap} lines. "
            f"Use @@ replace to upgrade & compact existing code IN-PLACE so it stays <= {cap} lines.\n"
        )
    if camera_note and target in ("visual", "shader"):
        s += camera_note + "\n"
    if note:
        s += f"CHROME FEEDBACK: {note}\n"
    if mem_note:
        s += mem_note + "\n"
    s += f"CURRENT {target}.js (line numbers are for EDIT hunks; do not type them):\n{numbered}\n"
    return s
