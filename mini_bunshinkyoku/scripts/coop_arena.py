#!/usr/bin/env python3
"""coop_arena.py: ローカルLLM自律設計＆実戦バトルアリーナ基盤（Hype Overhaul版）。

コンセプト:
  人間がバトルのルールや技を決め打ちするのではなく、ローカルLLM自身が
  「コーディングプレイヤー同士が腕を競える対戦システム」を設計・実装し、
  その凍結（ロック）された自作ルールの上で自分たちのファイターAIを戦わせる。

2フェーズ進行:
  1. `design` フェーズ（設計＆エンジン実装）:
     - Turn 0: 設計会議（`spec`）— どんな競技・操作API・駆け引き・勝敗条件なら
       コーディングの腕を競えるかをローカルLLM自身が考え、`arena_spec` を書き出す。
       （Season 2+ では前シーズンの `prev_arena_spec` と実戦結果を踏まえてルール改定会議を開く）
     - Turn 1..design_turns-1: `engine.js` / `visual.js` / `shader.js` をローテーション実装。
       最小の仮スパーリング骨格を出発点として、`arena_spec` の独自格闘システムへ魔改造する。
     - 凍結前監査（Engine Lock Audit）: `design_turns` 到達時に `engine.js` がダメージ・勝敗解決を
       持たない壊れた状態なら、最大2ターンだけ緊急修正ターンを延長してからロックする。
  2. `battle` フェーズ（エンジン凍結＆実戦AIバトル）:
     - `engine.js` を完全凍結（改ざん不可）。
     - `fighter1.js` (`thinkP1`: 赤コーナー＝Mac) と `fighter2.js` (`thinkP2`: 青コーナー＝PC) を
       交互にチューニングし、実戦テレメトリ（勝敗・命中・ガード・空振り）を受けて逆転を狙う。
     - 両AIは `STATE` / `STAGE` / `ctx` / 相手AI関数に直接アクセスできない（反則バリデータで拒否）。
"""
from __future__ import annotations

import json
import re
import shutil
import subprocess
import time
from pathlib import Path

import coop_code as cc
import coop_split as cs

DEFAULT_DESIGN_TURNS = 10
MAX_EMERGENCY_ENGINE_TURNS = 2
SPEC_MAX_LINES = 80
ENGINE_MAX_LINES = 520
FIGHTER_MAX_LINES = 240
VISUAL_MAX_LINES = 1000
SHADER_MAX_LINES = 220

# ---- 開幕0秒から殴り合い・火花・KOが回る最小スパーリング骨格（Phase 1で独自システムへ魔改造させる） ----

STARTER_ENGINE = """function stepArena(STATE, STAGE, t, dt, thinkP1, thinkP2) {
  const w = STAGE.W, h = STAGE.H;
  if (!STATE.arena) {
    STATE.arena = {
      bout: 1,
      roundTime: 0,
      maxRoundTime: 22,
      winner: 0,
      pause: 0,
      lastCallout: 'ROUND 1 - FIGHT!',
      calloutTimer: 1.4,
      p1: { x: w * 0.30, y: h * 0.68, vx: 0, vy: 0, hp: 100, maxHp: 100, energy: 100, facing: 1, action: 'idle', timer: 0, cooldown: 0, hitstun: 0, wins: 0, hits: 0, blocks: 0, whiffs: 0 },
      p2: { x: w * 0.70, y: h * 0.68, vx: 0, vy: 0, hp: 100, maxHp: 100, energy: 100, facing: -1, action: 'idle', timer: 0, cooldown: 0, hitstun: 0, wins: 0, hits: 0, blocks: 0, whiffs: 0 },
      events: []
    };
  }
  const a = STATE.arena;
  const p1 = a.p1, p2 = a.p2;
  a.calloutTimer = Math.max(0, (a.calloutTimer || 0) - dt);
  if (a.pause > 0) {
    a.pause = a.pause - dt;
    if (a.pause <= 0) {
      a.bout = a.bout + 1;
      a.roundTime = 0;
      a.winner = 0;
      a.pause = 0;
      a.lastCallout = 'BOUT ' + a.bout + ' - FIGHT!';
      a.calloutTimer = 1.2;
      p1.x = w * 0.30; p1.hp = p1.maxHp; p1.energy = 100; p1.action = 'idle'; p1.timer = 0; p1.cooldown = 0; p1.hitstun = 0;
      p2.x = w * 0.70; p2.hp = p2.maxHp; p2.energy = 100; p2.action = 'idle'; p2.timer = 0; p2.cooldown = 0; p2.hitstun = 0;
    }
    return;
  }
  a.roundTime = a.roundTime + dt;
  const dist = Math.abs(p2.x - p1.x);
  const world = { w: w, h: h, minX: w * 0.12, maxX: w * 0.88, roundTime: a.roundTime, maxRoundTime: a.maxRoundTime, bout: a.bout, dist: dist };
  const s1 = { x: p1.x, y: p1.y, hp: p1.hp, maxHp: p1.maxHp, energy: p1.energy, facing: p1.facing, action: p1.action, timer: p1.timer, cooldown: p1.cooldown, hitstun: p1.hitstun, wins: p1.wins };
  const s2 = { x: p2.x, y: p2.y, hp: p2.hp, maxHp: p2.maxHp, energy: p2.energy, facing: p2.facing, action: p2.action, timer: p2.timer, cooldown: p2.cooldown, hitstun: p2.hitstun, wins: p2.wins };
  const c1 = thinkP1(s1, s2, world);
  const c2 = thinkP2(s2, s1, world);
  p1.facing = p2.x >= p1.x ? 1 : -1;
  p2.facing = p1.x >= p2.x ? 1 : -1;
  const fighters = [p1, p2];
  const cmds = [c1, c2];
  const foes = [p2, p1];
  for (let i = 0; i < 2; i = i + 1) {
    const f = fighters[i];
    const cmd = cmds[i];
    f.cooldown = Math.max(0, f.cooldown - dt);
    f.hitstun = Math.max(0, f.hitstun - dt);
    f.energy = Math.min(100, f.energy + 22 * dt);
    if (f.hitstun > 0) {
      f.action = 'hurt';
    } else if (f.timer > 0) {
      f.timer = Math.max(0, f.timer - dt);
      if (f.timer <= 0) { f.action = 'idle'; }
    } else {
      const want = (cmd && typeof cmd.action === 'string') ? cmd.action : 'idle';
      const mv = (cmd && typeof cmd.move === 'number') ? Math.max(-1, Math.min(1, cmd.move)) : 0;
      if (want === 'strike' && f.cooldown <= 0 && f.energy >= 18) {
        f.action = 'strike';
        f.timer = 0.24;
        f.cooldown = 0.42;
        f.energy = f.energy - 18;
        f._resolved = false;
      } else if (want === 'guard') {
        f.action = 'guard';
        f.x = Math.max(world.minX, Math.min(world.maxX, f.x + mv * 70 * dt));
      } else {
        f.action = 'idle';
        f.x = Math.max(world.minX, Math.min(world.maxX, f.x + mv * 165 * dt));
      }
    }
  }
  const pendingHits = [0, 0];
  for (let i = 0; i < 2; i = i + 1) {
    const atk = fighters[i];
    const def = foes[i];
    if (atk.action === 'strike' && !atk._resolved && atk.timer <= 0.14) {
      atk._resolved = true;
      const gap = Math.abs(def.x - atk.x);
      if (gap <= 74) {
        pendingHits[i] = def.action === 'guard' ? 1 : 2;
      } else {
        atk.whiffs = (atk.whiffs || 0) + 1;
      }
    }
  }
  for (let i = 0; i < 2; i = i + 1) {
    if (pendingHits[i] > 0) {
      const atk = fighters[i];
      const def = foes[i];
      const mx = (atk.x + def.x) * 0.5;
      if (pendingHits[i] === 1) {
        def.hp = Math.max(0, def.hp - 4);
        def.x = Math.max(world.minX, Math.min(world.maxX, def.x + atk.facing * 12));
        def.blocks = (def.blocks || 0) + 1;
        a.events.push({ type: 'block', x: mx, y: def.y - 46, side: i + 1 });
      } else {
        def.hp = Math.max(0, def.hp - 16);
        def.hitstun = 0.18;
        def.timer = 0;
        def.x = Math.max(world.minX, Math.min(world.maxX, def.x + atk.facing * 20));
        atk.hits = (atk.hits || 0) + 1;
        a.events.push({ type: 'hit', x: mx, y: def.y - 48, side: i + 1 });
      }
    }
  }
  if (p1.hp <= 0 || p2.hp <= 0 || a.roundTime >= a.maxRoundTime) {
    if (p1.hp === p2.hp) {
      a.winner = (a.bout % 2 === 1) ? 1 : 2;
    } else {
      a.winner = p1.hp > p2.hp ? 1 : 2;
    }
    if (a.winner === 1) { p1.wins = p1.wins + 1; a.lastCallout = 'RED (MAC) KO WIN!'; }
    else { p2.wins = p2.wins + 1; a.lastCallout = 'BLUE (PC) KO WIN!'; }
    a.calloutTimer = 1.5;
    a.pause = 1.5;
    a.events.push({ type: 'ko', x: (p1.x + p2.x) * 0.5, y: p1.y - 52, side: a.winner });
  }
}"""

STARTER_FIGHTER1 = """function thinkP1(me, opp, world) {
  const dir = opp.x >= me.x ? 1 : -1;
  if (world.dist > 70) {
    return { move: dir, action: 'idle' };
  }
  if (opp.action === 'strike' && Math.sin(world.roundTime * 5.3) > 0.15) {
    return { move: -dir, action: 'guard' };
  }
  if (me.energy >= 20 && me.cooldown <= 0) {
    return { move: dir, action: 'strike' };
  }
  return { move: -dir, action: 'guard' };
}"""

STARTER_FIGHTER2 = """function thinkP2(me, opp, world) {
  const dir = opp.x >= me.x ? 1 : -1;
  if (world.dist > 70) {
    return { move: dir, action: 'idle' };
  }
  if (opp.action === 'strike' && Math.cos(world.roundTime * 4.7) > 0.2) {
    return { move: -dir, action: 'guard' };
  }
  if (me.energy >= 20 && me.cooldown <= 0) {
    return { move: dir, action: 'strike' };
  }
  return { move: -dir, action: 'idle' };
}"""

STARTER_VISUAL = """const _arenaSparks = [];
function _drawFighterBody(ctx, STAGE, f, mainCol, beltCol, t) {
  const dir = f.facing >= 0 ? 1 : -1;
  const act = f.action || 'idle';
  const bob = act === 'idle' ? Math.sin(t * 7 + (dir > 0 ? 0 : 1.7)) * 2.5 : 0;
  const strikeP = act === 'strike' ? Math.sin(Math.min(1, (0.25 - (f.timer || 0)) * 5.2) * Math.PI) : 0;
  const lean = act === 'hurt' ? -dir * 0.28 : (act === 'strike' ? dir * 0.18 : 0);
  ctx.save();
  ctx.translate(f.x, f.y + bob);
  ctx.rotate(lean);
  ctx.fillStyle = STAGE.rgba(0x000000, 0.42);
  ctx.beginPath(); ctx.ellipse(0, 5, 22, 6, 0, 0, Math.PI * 2); ctx.fill();
  ctx.strokeStyle = STAGE.hex(mainCol);
  ctx.lineWidth = 6;
  ctx.lineCap = 'round';
  ctx.beginPath(); ctx.moveTo(-dir * 5, -24); ctx.lineTo(-dir * 13, 0); ctx.stroke();
  ctx.beginPath(); ctx.moveTo(dir * 5, -24); ctx.lineTo(dir * (12 + strikeP * 10), 0); ctx.stroke();
  ctx.fillStyle = STAGE.hex(act === 'hurt' ? 0xffb4a2 : mainCol);
  ctx.beginPath(); ctx.ellipse(0, -42, 13, 20, 0, 0, Math.PI * 2); ctx.fill();
  ctx.fillStyle = STAGE.hex(beltCol);
  ctx.fillRect(-13, -30, 26, 5);
  ctx.fillStyle = STAGE.hex(0xf4c7a1);
  ctx.beginPath(); ctx.arc(0, -69, 10, 0, Math.PI * 2); ctx.fill();
  ctx.fillStyle = STAGE.hex(beltCol);
  ctx.fillRect(-10, -75, 20, 4);
  const reach = 16 + strikeP * 32;
  ctx.strokeStyle = STAGE.hex(0xf4c7a1);
  ctx.lineWidth = 5;
  ctx.beginPath(); ctx.moveTo(dir * 4, -50); ctx.lineTo(dir * reach, -48 - strikeP * 4); ctx.stroke();
  ctx.fillStyle = STAGE.hex(beltCol);
  ctx.beginPath(); ctx.arc(dir * reach, -48 - strikeP * 4, act === 'strike' ? 6.5 : 4.5, 0, Math.PI * 2); ctx.fill();
  if (act === 'guard') {
    ctx.strokeStyle = STAGE.rgba(0x72efdd, 0.8);
    ctx.lineWidth = 3;
    ctx.beginPath(); ctx.arc(dir * 12, -45, 19, -1.2, 1.2, dir < 0); ctx.stroke();
  }
  ctx.restore();
}
function renderVisual(STATE, ctx, STAGE, t, dt) {
  const w = STAGE.W, h = STAGE.H;
  const a = STATE.arena;
  if (!a || !a.p1 || !a.p2) return;
  ctx.fillStyle = STAGE.hex(0x0c111d);
  ctx.fillRect(0, 0, w, h);
  ctx.fillStyle = STAGE.hex(0x151d30);
  ctx.fillRect(0, h * 0.68, w, h * 0.32);
  ctx.strokeStyle = STAGE.rgba(0x4a628a, 0.75);
  ctx.lineWidth = 2;
  ctx.beginPath(); ctx.moveTo(w * 0.08, h * 0.68); ctx.lineTo(w * 0.92, h * 0.68); ctx.stroke();
  const evs = a.events || [];
  for (let i = 0; i < evs.length; i = i + 1) {
    const ev = evs[i];
    const cnt = ev.type === 'ko' ? 16 : 7;
    const col = ev.type === 'block' ? 0x72efdd : 0xffd166;
    for (let k = 0; k < cnt; k = k + 1) {
      if (_arenaSparks.length < 140) {
        const ang = (Math.PI * 2 * k) / cnt + t;
        const spd = ev.type === 'ko' ? 170 : 110;
        _arenaSparks.push({ x: ev.x, y: ev.y, vx: Math.cos(ang) * spd, vy: Math.sin(ang) * spd - 35, col: col, life: 0.32 });
      }
    }
  }
  a.events = [];
  _drawFighterBody(ctx, STAGE, a.p1, 0xe63946, 0xffbe0b, t);
  _drawFighterBody(ctx, STAGE, a.p2, 0x3a86ff, 0x72efdd, t);
  for (let i = _arenaSparks.length - 1; i >= 0; i = i - 1) {
    const sp = _arenaSparks[i];
    sp.x = sp.x + sp.vx * dt;
    sp.y = sp.y + sp.vy * dt;
    sp.life = sp.life - dt;
    if (sp.life <= 0) {
      _arenaSparks.splice(i, 1);
    } else {
      ctx.fillStyle = STAGE.rgba(sp.col, Math.min(1, sp.life * 3));
      ctx.beginPath(); ctx.arc(sp.x, sp.y, 3.2, 0, Math.PI * 2); ctx.fill();
    }
  }
  const p1 = a.p1, p2 = a.p2;
  const bw = w * 0.35;
  ctx.fillStyle = STAGE.rgba(0x060911, 0.85);
  ctx.fillRect(w * 0.06, 18, bw, 13);
  ctx.fillRect(w * 0.59, 18, bw, 13);
  ctx.fillStyle = STAGE.hex(0xe63946);
  ctx.fillRect(w * 0.06, 18, bw * Math.max(0, p1.hp / Math.max(1, p1.maxHp || 100)), 13);
  const p2w = bw * Math.max(0, p2.hp / Math.max(1, p2.maxHp || 100));
  ctx.fillStyle = STAGE.hex(0x3a86ff);
  ctx.fillRect(w * 0.59 + (bw - p2w), 18, p2w, 13);
  ctx.fillStyle = STAGE.hex(0xffbe0b);
  ctx.fillRect(w * 0.06, 34, bw * Math.max(0, Math.min(1, (p1.energy || 0) / 100)), 4);
  ctx.fillStyle = STAGE.hex(0x72efdd);
  ctx.fillRect(w * 0.59, 34, bw * Math.max(0, Math.min(1, (p2.energy || 0) / 100)), 4);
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
    "transform stepArena() beyond the basic 1-strike sparring seed into YOUR full spec: implement your custom moveset (e.g. light/heavy/guard-break/dodge/parry/special), distinct startup/recovery frames, and counter-hit multipliers!",
    "add high-stakes ring drama in stepArena(): corner pressure / ring-out danger, combo scaling or momentum meter, anti-stall penalty, and crisp STATE.arena.lastCallout strings on big counters & KOs!",
    "deepen tactical trade-offs in stepArena(): rock-paper-scissors move interactions, whiff recovery punishment windows, and rich snapshot fields in (me, opp, world) so smart fighter AIs can out-think dumb ones!",
    "harden fairness & bout telemetry in stepArena(): resolve P1/P2 symmetrically without player-1 update bias, track hits/blocks/whiffs/wins/streak, and reset bouts cleanly after KO!",
]

DESIGN_VISUAL_HINTS = [
    "upgrade renderVisual() to showcase EVERY custom move in engine.js: distinct martial poses, kicking/grappling/special weapon or aura arcs, hitstop shake, and dynamic impact particles!",
    "make the broadcast hype & readable in renderVisual(): bold corner score pips, combo/counter callout banners, stamina/super-meter bars, and dramatic KO slow-mo flash!",
    "build a striking martial-arts stage in renderVisual() (ropes/ring/dojo pillars, floor perspective, cheering crowd silhouettes) while keeping the center dark & crisp with zero constant center glow!",
]

DESIGN_SHADER_HINTS = [
    "upgrade shader.js with punchy uPulse impact distortion / chromatic shockwave on heavy hits while keeping idle center clean and dark (never add a constant center spotlight or orange washout)",
    "add subtle corner-tinted arena rim atmosphere and crisp contrast grading in shader.js without washing out fighter silhouettes",
]

BATTLE_FIGHTER1_HINTS = [
    "inspect the LOCKED engine.js frame/range/cost numbers and upgrade thinkP1() with genuine fighting-game IQ: whiff-punish opponent recovery, manage energy/meter, and mix up attacks to break guards!",
    "make Red Corner thinkP1() adaptive: read opp.action, opp.timer, opp.hp, and arena corner distance to escape corner traps, bait predictable swings, and land high-damage counters!",
    "turn thinkP1() into a clutch finisher: switch gears between patient spacing when ahead on HP and aggressive guard-break/special pressure when trailing on wins!",
]

BATTLE_FIGHTER2_HINTS = [
    "inspect the LOCKED engine.js frame/range/cost numbers and upgrade thinkP2() with a sharp counter-style: bait Red's favorite attack, slip/guard the active frames, and punish recovery!",
    "make Blue Corner thinkP2() control the ring: push Red toward minX/maxX corners, conserve energy for burst combos, and punish whiffs ruthlessly!",
    "turn thinkP2() into a clutch tactician: track roundTime, HP lead, and opp.cooldown/hitstun to chain follow-ups and steal close rounds!",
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
    "_normFighter",
    "_normWorld",
    "_healArenaState",
    "_drawArenaOverlay",
)

_LINE_NO_PREFIX_RE = re.compile(r"^\s*\d{1,4}\s*\|\s?")


def sanitize_edit_lines(lines: list[str]) -> list[str]:
    return strip_accidental_line_numbers(lines)


def strip_accidental_line_numbers(lines: list[str]) -> list[str]:
    """LLM が `  12| const x = 1;` のように行番号プレフィックスごと出力してしまった場合に剥がす。"""
    out: list[str] = []
    for ln in lines or []:
        s = ln.lstrip()
        if s.startswith("@@"):
            out.append(ln)
        elif _LINE_NO_PREFIX_RE.match(ln):
            out.append(_LINE_NO_PREFIX_RE.sub("", ln, count=1))
        else:
            out.append(ln)
    return out


def design_turns_for_piece(piece: dict) -> int:
    """設計フェーズの基本ターン数を返す（デフォルト 10）。"""
    raw = piece.get("design_turns")
    try:
        n = int(raw)
        if n >= 2:
            return n
    except (TypeError, ValueError):
        pass
    return DEFAULT_DESIGN_TURNS


def engine_is_battle_ready(engine_code: str, live_stats: dict | None = None) -> bool:
    """凍結前監査: engine.js がダメージ解決と勝敗カウントを備え、0-0完全硬直に陥っていないか判定する。"""
    src = cc.strip_comments(engine_code or "")
    if not src.strip():
        return False
    has_hp_change = bool(re.search(r"\.hp\s*(?:=|-=|\+=)", src))
    has_win_count = bool(re.search(r"\.wins\s*(?:=|\+=|\+\+)", src) or "winner" in src)
    if not (has_hp_change and has_win_count):
        return False
    if isinstance(live_stats, dict) and live_stats:
        w1 = int(live_stats.get("p1Wins") or 0)
        w2 = int(live_stats.get("p2Wins") or 0)
        rt = float(live_stats.get("roundTime") or 0.0)
        hp1 = float(live_stats.get("p1Hp") or 100.0)
        hp2 = float(live_stats.get("p2Hp") or 100.0)
        # 25秒以上経過して勝敗0-0かつ両者HP無傷(100/100)なら当たり判定が壊れている
        if (w1 + w2) == 0 and rt >= 25.0 and hp1 >= 99.5 and hp2 >= 99.5:
            return False
    return True


def arena_phase_for_turn(piece: dict, turn_idx: int | None = None, live_stats: dict | None = None) -> str:
    """現在のターン番号（および凍結前監査）から 'design' / 'battle' を判定する。"""
    t = int(piece.get("turn") or 0) if turn_idx is None else int(turn_idx)
    dt = design_turns_for_piece(piece)
    if t < dt:
        return "design"
    # 既に battle 突入済みなら後戻りしない（凍結保証）
    if piece.get("arena_phase") == "battle":
        return "battle"
    # design_turns 到達時点でもエンジンが壊れて決着不能なら最大2ターンだけ緊急延長
    if t < dt + MAX_EMERGENCY_ENGINE_TURNS:
        eng = piece.get("engine_code") or STARTER_ENGINE
        if not engine_is_battle_ready(eng, live_stats=live_stats):
            return "design"
    return "battle"


def target_module_for_turn(
    piece: dict,
    turn_idx: int | None = None,
    live_stats: dict | None = None,
) -> tuple[str, str]:
    """現在の (phase, target) を返す。

    design フェーズ:
      - arena_spec が空なら必ず ('design', 'spec')（まず自分たちでルール設計！）
      - 基本期間内は engine -> visual -> engine -> shader のサイクル
      - 凍結前監査で延長された緊急ターンは必ず ('design', 'engine')
    battle フェーズ（engine.js は完全凍結！）:
      - fighter1 -> fighter2 -> fighter1 -> fighter2 -> visual の5ターン周期
    """
    t = int(piece.get("turn") or 0) if turn_idx is None else int(turn_idx)
    dt = design_turns_for_piece(piece)
    phase = arena_phase_for_turn(piece, t, live_stats=live_stats)
    if phase == "design":
        if not (piece.get("arena_spec") or "").strip():
            return "design", "spec"
        if t >= dt:
            return "design", "engine"
        cycle = ("engine", "visual", "engine", "shader")
        idx = max(0, t - 1) % len(cycle)
        return "design", cycle[idx]
    lock_t = int(piece.get("engine_locked_turn") if piece.get("engine_locked_turn") is not None else dt)
    b_idx = max(0, t - lock_t) % 5
    battle_cycle = ("fighter1", "fighter2", "fighter1", "fighter2", "visual")
    return "battle", battle_cycle[b_idx]


def bundle_arena(
    engine_code: str,
    fighter1_code: str,
    fighter2_code: str,
    visual_code: str,
    shader_code: str = "",
) -> str:
    """5モジュールを 1 本の安全な coop_module.js にバンドルする（自動衝撃波 pulse ＋ 放送用スコアティッカー付き）。"""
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
        "let _prevHp1 = 100;\n"
        "let _prevHp2 = 100;\n"
        "let _maxDef1 = 0;\n"
        "let _maxDef2 = 0;\n"
        "let _prevBout = 1;\n"
        "let _prevWinner = 0;\n"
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
        + "\n\n// === ARENA RUNNER & BROADCAST OVERLAY ===\n"
        + "function _fin(v, fb) {\n"
        + "  return (typeof v === 'number' && isFinite(v)) ? v : fb;\n"
        + "}\n"
        + "function _normFighter(f, defX, defY, defFace) {\n"
        + "  const m = (f && typeof f === 'object') ? f : {};\n"
        + "  m.x = _fin(m.x, defX);\n"
        + "  m.y = _fin(m.y, defY);\n"
        + "  m.maxHp = Math.max(1, _fin(m.maxHp, 100));\n"
        + "  m.hp = Math.max(0, _fin(m.hp, m.maxHp));\n"
        + "  const en = Math.max(0, _fin(m.energy, _fin(m.stamina, _fin(m.meter, 100))));\n"
        + "  m.energy = en;\n"
        + "  m.stamina = _fin(m.stamina, en);\n"
        + "  m.meter = _fin(m.meter, en);\n"
        + "  const tm = Math.max(0, _fin(m.timer, _fin(m.actionTimer, 0)));\n"
        + "  m.timer = tm;\n"
        + "  m.actionTimer = _fin(m.actionTimer, tm);\n"
        + "  m.cooldown = Math.max(0, _fin(m.cooldown, 0));\n"
        + "  m.hitstun = Math.max(0, _fin(m.hitstun, 0));\n"
        + "  m.facing = _fin(m.facing, defFace) >= 0 ? 1 : -1;\n"
        + "  m.wins = Math.max(0, _fin(m.wins, 0));\n"
        + "  m.action = (typeof m.action === 'string' && m.action) ? m.action : 'idle';\n"
        + "  return m;\n"
        + "}\n"
        + "function _normWorld(world, m, o) {\n"
        + "  const wd = (world && typeof world === 'object') ? world : {};\n"
        + "  wd.w = _fin(wd.w, W);\n"
        + "  wd.h = _fin(wd.h, H);\n"
        + "  wd.minX = _fin(wd.minX, W * 0.10);\n"
        + "  wd.maxX = _fin(wd.maxX, W * 0.90);\n"
        + "  wd.cx = _fin(wd.cx, W * 0.50);\n"
        + "  wd.cy = _fin(wd.cy, H * 0.68);\n"
        + "  wd.dx = o.x - m.x;\n"
        + "  wd.dist = _fin(wd.dist, Math.abs(wd.dx));\n"
        + "  wd.roundTime = Math.max(0, _fin(wd.roundTime, 0));\n"
        + "  wd.maxRoundTime = Math.max(5, _fin(wd.maxRoundTime, 22));\n"
        + "  wd.bout = Math.max(1, _fin(wd.bout, 1));\n"
        + "  return wd;\n"
        + "}\n"
        + "function _healArenaState(a) {\n"
        + "  if (!a || typeof a !== 'object') return;\n"
        + "  a.roundTime = Math.max(0, _fin(a.roundTime, 0));\n"
        + "  a.bout = Math.max(1, _fin(a.bout, 1));\n"
        + "  if (a.p1) { _normFighter(a.p1, W * 0.30, H * 0.68, 1); a.p1.x = Math.max(16, Math.min(W - 16, a.p1.x)); }\n"
        + "  if (a.p2) { _normFighter(a.p2, W * 0.70, H * 0.68, -1); a.p2.x = Math.max(16, Math.min(W - 16, a.p2.x)); }\n"
        + "}\n"
        + "function _safeP1(me, opp, world) {\n"
        + "  const m = _normFighter(me, W * 0.30, H * 0.68, 1);\n"
        + "  const o = _normFighter(opp, W * 0.70, H * 0.68, -1);\n"
        + "  const r = thinkP1(m, o, _normWorld(world, m, o));\n"
        + "  return r && typeof r === 'object' ? r : { move: 0, action: 'idle' };\n"
        + "}\n"
        + "function _safeP2(me, opp, world) {\n"
        + "  const m = _normFighter(me, W * 0.70, H * 0.68, -1);\n"
        + "  const o = _normFighter(opp, W * 0.30, H * 0.68, 1);\n"
        + "  const r = thinkP2(m, o, _normWorld(world, m, o));\n"
        + "  return r && typeof r === 'object' ? r : { move: 0, action: 'idle' };\n"
        + "}\n"
        + "function _drawArenaOverlay(a, ctx, STAGE) {\n"
        + "  if (!a || !a.p1 || !a.p2 || a.hideOverlay) return;\n"
        + "  const w = STAGE.W, h = STAGE.H;\n"
        + "  const w1 = Math.min(8, +(a.p1.wins || 0)), w2 = Math.min(8, +(a.p2.wins || 0));\n"
        + "  const maxT = Math.max(1, +(a.maxRoundTime || 22));\n"
        + "  const remRatio = Math.max(0, Math.min(1, 1 - (+(a.roundTime || 0) / maxT)));\n"
        + "  ctx.save();\n"
        + "  ctx.globalCompositeOperation = 'source-over';\n"
        + "  ctx.fillStyle = STAGE.rgba(0x070a14, 0.85);\n"
        + "  ctx.fillRect(w * 0.44, 14, w * 0.12, 22);\n"
        + "  ctx.strokeStyle = STAGE.rgba(0x90a8d4, 0.6);\n"
        + "  ctx.lineWidth = 1.5;\n"
        + "  ctx.strokeRect(w * 0.44, 14, w * 0.12, 22);\n"
        + "  ctx.fillStyle = STAGE.hex(remRatio < 0.25 ? 0xff6b6b : 0xfbbf24);\n"
        + "  ctx.fillRect(w * 0.44 + 3, 21, (w * 0.12 - 6) * remRatio, 8);\n"
        + "  for (let i = 0; i < w1; i = i + 1) {\n"
        + "    ctx.fillStyle = STAGE.hex(0xffbe0b);\n"
        + "    ctx.beginPath(); ctx.arc(w * 0.06 + 7 + i * 14, 46, 4.5, 0, Math.PI * 2); ctx.fill();\n"
        + "  }\n"
        + "  for (let i = 0; i < w2; i = i + 1) {\n"
        + "    ctx.fillStyle = STAGE.hex(0x72efdd);\n"
        + "    ctx.beginPath(); ctx.arc(w * 0.94 - 7 - i * 14, 46, 4.5, 0, Math.PI * 2); ctx.fill();\n"
        + "  }\n"
        + "  if (+(a.winner || 0) > 0) {\n"
        + "    const winCol = +(a.winner) === 1 ? 0xe63946 : 0x3a86ff;\n"
        + "    ctx.strokeStyle = STAGE.rgba(winCol, 0.85);\n"
        + "    ctx.lineWidth = 5;\n"
        + "    ctx.strokeRect(4, 4, w - 8, h - 8);\n"
        + "  }\n"
        + "  ctx.restore();\n"
        + "}\n"
        + "return function update(t, dt) {\n"
        + "  const stepDt = Math.min(0.05, Math.max(0.001, dt > 0 ? dt : 0.016));\n"
        + "  stepArena(STATE, STAGE, t, stepDt, _safeP1, _safeP2);\n"
        + "  _healArenaState(STATE.arena);\n"
        + "  if (STAGE.glow) { STAGE.glow(false); }\n"
        + "  renderVisual(STATE, ctx, STAGE, t, stepDt);\n"
        + "  if (STAGE.glow) { STAGE.glow(false); }\n"
        + "  const a = STATE.arena;\n"
        + "  if (a && a.p1 && a.p2) {\n"
        + "    const p1 = a.p1, p2 = a.p2;\n"
        + "    const curBout = +(a.bout || 1);\n"
        + "    const curWin = +(a.winner || 0);\n"
        + "    if (curBout !== _prevBout) {\n"
        + "      _prevBout = curBout;\n"
        + "      _prevHp1 = +(p1.hp || 100);\n"
        + "      _prevHp2 = +(p2.hp || 100);\n"
        + "      _maxDef1 = 0;\n"
        + "      _maxDef2 = 0;\n"
        + "    }\n"
        + "    const hp1Now = +(p1.hp || 0), hp2Now = +(p2.hp || 0);\n"
        + "    if (hp2Now - hp1Now > _maxDef1) _maxDef1 = hp2Now - hp1Now;\n"
        + "    if (hp1Now - hp2Now > _maxDef2) _maxDef2 = hp1Now - hp2Now;\n"
        + "    const d1 = _prevHp1 - hp1Now;\n"
        + "    const d2 = _prevHp2 - hp2Now;\n"
        + "    const cb1 = (_maxDef1 >= 20 && (d2 >= 12 || (_prevHp1 < _prevHp2 && hp1Now >= hp2Now)));\n"
        + "    const cb2 = (_maxDef2 >= 20 && (d1 >= 12 || (_prevHp2 < _prevHp1 && hp2Now >= hp1Now)));\n"
        + "    if (STAGE.pulse && (curWin > 0 && curWin !== _prevWinner)) {\n"
        + "      STAGE.pulse((+(p1.x || W * 0.5) + +(p2.x || W * 0.5)) * 0.5, +(p1.y || H * 0.6) - 40, 1.55);\n"
        + "    } else if (STAGE.pulse && (cb1 || cb2)) {\n"
        + "      const cx = cb1 ? +(p2.x || W * 0.6) : +(p1.x || W * 0.4);\n"
        + "      STAGE.pulse(cx, +(p1.y || H * 0.6) - 42, 1.35);\n"
        + "    } else if (STAGE.pulse && (d1 >= 8 || d2 >= 8)) {\n"
        + "      const hx = d1 >= d2 ? +(p1.x || W * 0.4) : +(p2.x || W * 0.6);\n"
        + "      STAGE.pulse(hx, +(p1.y || H * 0.6) - 42, Math.min(1.08, (Math.max(d1, d2)) / 18));\n"
        + "    }\n"
        + "    _prevHp1 = hp1Now;\n"
        + "    _prevHp2 = hp2Now;\n"
        + "    const winChanged = curWin !== _prevWinner;\n"
        + "    _prevWinner = curWin;\n"
        + "    _drawArenaOverlay(a, ctx, STAGE);\n"
        + "    if (STAGE.telemetry && (winChanged || t - _lastTelemT >= 0.5 || _lastTelemT < 0)) {\n"
        + "      _lastTelemT = t;\n"
        + "      STAGE.telemetry({\n"
        + "        bout: curBout,\n"
        + "        roundTime: +(a.roundTime || 0),\n"
        + "        winner: curWin,\n"
        + "        p1Wins: +(p1.wins || 0),\n"
        + "        p2Wins: +(p2.wins || 0),\n"
        + "        p1Hp: +(p1.hp || 0),\n"
        + "        p2Hp: +(p2.hp || 0),\n"
        + "        p1Energy: +(p1.energy || 0),\n"
        + "        p2Energy: +(p2.energy || 0),\n"
        + "        p1Hits: +(p1.hits || 0),\n"
        + "        p2Hits: +(p2.hits || 0),\n"
        + "        p1Blocks: +(p1.blocks || 0),\n"
        + "        p2Blocks: +(p2.blocks || 0),\n"
        + "        p1Whiffs: +(p1.whiffs || 0),\n"
        + "        p2Whiffs: +(p2.whiffs || 0),\n"
        + "        p1Action: '' + (p1.action || 'idle'),\n"
        + "        p2Action: '' + (p2.action || 'idle')\n"
        + "      });\n"
        + "    }\n"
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


def summarize_spec_one_line(spec_text: str, max_chars: int = 125) -> str:
    """漫才・司会向けに arena_spec の要点を1行に圧縮する。"""
    s = (spec_text or "").strip()
    if not s:
        return ""
    picked: list[str] = []
    for ln in s.splitlines():
        clean = re.sub(r"^[#*\-\d.)\s]+", "", ln.strip())
        if not clean:
            continue
        if re.match(r"^(GAME CONCEPT|PLAYER API|FAIRNESS|WIN CONDITION)\b", clean, re.I):
            after = clean.split(":", 1)[1].strip() if ":" in clean else ""
            if after:
                picked.append(after)
            continue
        picked.append(clean)
        if len(" / ".join(picked)) >= max_chars:
            break
    joined = " / ".join(picked).strip()
    if len(joined) > max_chars:
        return joined[: max_chars - 3].rstrip() + "..."
    return joined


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
        if "STAGE.onFrame" in src or "STAGE.shader" in src or "return function update" in src:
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
        if "STAGE.onFrame" in src or "STAGE.shader" in src or "return function update" in src:
            return False, "", "visual_must_not_call_onFrame_or_shader"
        if re.search(r"\bfunction\s+(stepArena|thinkP1|thinkP2)\b", src):
            return False, "", "visual_must_not_define_engine_or_fighters"
        if cs.has_unclosed_canvas_glow(src):
            return False, "", "unclosed_STAGE_glow_must_reset_glow_false"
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
        if cs.has_constant_center_glow_shader(src):
            return False, "", "constant_center_glow_forbidden_gate_with_uPulse"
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
    if target in ("engine", "fighter1", "fighter2", "visual"):
        rt_ok, rt_err = _verify_arena_runtime_node(chk.wrapped())
        if not rt_ok:
            return False, "", rt_err
    return True, chk.body, ""


def _verify_arena_runtime_node(wrapped_src: str) -> tuple[bool, str]:
    """Node.js が使える環境では Chrome へ送る前に 60フレーム模擬実行し、TypeError / ReferenceError / 無限ループを即座に弾く。"""
    node_bin = shutil.which("node")
    if not node_bin:
        return True, ""
    harness = (
        "const grad = { addColorStop(){} };\n"
        "const imgd = { data: new Uint8ClampedArray(16), width: 2, height: 2 };\n"
        "const ctxBase = { canvas: { width: 640, height: 360 }, measureText(){ return { width: 12 }; }, "
        "createLinearGradient(){ return grad; }, createRadialGradient(){ return grad; }, getImageData(){ return imgd; } };\n"
        "const ctx = new Proxy(ctxBase, {\n"
        "  get(t, k){ return (k in t) ? t[k] : function(){ return grad; }; },\n"
        "  set(t, k, v){ t[k] = v; return true; }\n"
        "});\n"
        "const doc = { createElement(){ return { width: 640, height: 360, getContext(){ return ctx; } }; } };\n"
        "const STAGE = {\n"
        "  W: 640, H: 360,\n"
        "  canvas2d(){ return { canvas: ctxBase.canvas, ctx: ctx, W: 640, H: 360 }; },\n"
        "  clear(){}, fade(){}, glow(){}, shader(){}, pulse(){}, uniforms(){}, telemetry(){},\n"
        "  hex(n){ return '#' + ((+(n || 0) & 0xffffff).toString(16).padStart(6, '0')); },\n"
        "  rgba(n, a){ return 'rgba(0,0,0,' + (+(a === undefined ? 1 : a)) + ')'; }\n"
        "};\n"
        "try {\n"
        "  const fn = new Function('THREE', 'scene', 'camera', 'Math', 'document', 'STAGE', "
        + json.dumps(wrapped_src)
        + ");\n"
        "  const upd = fn({}, {}, {}, Math, doc, STAGE);\n"
        "  if (typeof upd !== 'function') { console.error('bad_return_not_function'); process.exit(2); }\n"
        "  for (let i = 0; i < 60; i++) { upd(i / 60, 1 / 60); }\n"
        "} catch (e) {\n"
        "  console.error((e && e.name ? e.name + ':' : '') + ((e && e.message) ? e.message : String(e)));\n"
        "  process.exit(3);\n"
        "}\n"
    )
    try:
        proc = subprocess.run([node_bin, "-e", harness], capture_output=True, text=True, timeout=1.6)
    except subprocess.TimeoutExpired:
        return False, "runtime_hang_infinite_loop"
    except OSError:
        return True, ""
    if proc.returncode != 0:
        err_line = (proc.stderr or proc.stdout or "runtime_exception").strip().splitlines()[0][:64]
        return False, f"runtime_error:{err_line}"
    return True, ""


# ---- プロンプト生成（行番号付き・アリーナの熱量＆駆け引き特化） ---------------------------------

def spec_design_system(coder_name: str, rev_name: str) -> str:
    """Phase 1 Turn 0（設計会議）用の system プロンプト。"""
    return (
        f"You are {coder_name}, co-designing a hype live-streamed AI Martial-Arts Coding Battle Arena with {rev_name}.\n"
        "You two are inventing the combat sport FROM SCRATCH, building the referee engine `stepArena`, LOCKING the rules, "
        "and then battling each other Red Corner (Mac `thinkP1`) vs Blue Corner (PC `thinkP2`) live in front of viewers!\n"
        "Output ONLY a concrete, hype Markdown design specification (20-45 lines) with these 4 sections:\n"
        "1. GAME CONCEPT & HYPE HOOK: What makes this martial-arts duel thrilling to watch AND a true test of AI coding skill? "
        "(e.g. rock-paper-scissors strikes/throws/parries, spacing sweet-spots, overdrive meter, corner ring-out danger, counter-hit stun!)\n"
        "2. PLAYER API CONTRACT:\n"
        "   - Exact read-only inputs passed to `thinkP1(me, opp, world)` and `thinkP2(me, opp, world)`\n"
        "   - Exact legal command object `{ move, action }` and table of 4-6 legal actions (startup/active/recovery, range, damage, energy cost, special property)\n"
        "3. FAIRNESS & ANTI-STALL RULES: How `stepArena` prevents infinite kiting/turtling and guarantees decisive KOs\n"
        "4. VISUAL TELEMETRY: What `STATE.arena` & `STATE.arena.events` expose (`lastCallout`, `calloutTimer`, hits/blocks/whiffs/wins) so `renderVisual` looks like an arcade fighting game.\n"
        "No greetings, no code fences, no meta chatter."
    )


def spec_design_user(piece: dict, mem_note: str = "", stats_note: str = "") -> str:
    """Phase 1 Turn 0（設計会議）用の user プロンプト。"""
    theme = piece.get("theme") or "AI Coding Battle Arena"
    goal = piece.get("goal") or "Design and implement a fair competitive coding battle system, then battle on it with your own fighter AIs."
    lap = int(piece.get("lap") or 1)
    prev_spec = (piece.get("prev_arena_spec") or piece.get("arena_spec") or "").strip()
    parts = [
        f"THEME: {theme} (Season {lap})",
        f"GOAL: {goal}",
        "DESIGN CHALLENGE:",
        "- Invent a competitive 2D martial-arts battle system where a smarter fighter algorithm genuinely crushes a button-masher!",
        "- Make sure spectators immediately feel the hype: fast pokes vs guard-breaking heavies vs counter-parries/dodges, clutch comebacks, and decisive KOs!",
        "- Remember: after Phase 1 builds `engine.js`, `engine.js` will be LOCKED and Mac(Red) vs PC(Blue) will fight on your own rules!",
    ]
    if prev_spec:
        parts.append(
            f"PREVIOUS SEASON SPEC (Season {max(1, lap - 1)} — evolve the sport, fix any stale meta or balance exploits!):\n"
            + prev_spec
        )
    if stats_note:
        parts.append("PREVIOUS MATCH TELEMETRY:\n" + stats_note)
    if mem_note:
        parts.append(mem_note)
    return "\n\n".join(parts)


def arena_coder_system(me: str, partner: str, phase: str, target: str) -> str:
    """アリーナ各モジュール編集専用の coder system プロンプト（行番号 EDIT / 全文 CODE 対応）。"""
    role_hdr = (
        f"You are {me}, competing & co-building a live AI Martial-Arts Coding Arena with {partner} on stream.\n"
        f"Current Phase: {phase.upper()} | Target Module: `{target}.js` ONLY.\n"
    )
    if target in ("fighter1", "fighter2"):
        corner = "RED CORNER (thinkP1)" if target == "fighter1" else "BLUE CORNER (thinkP2)"
        role_hdr += (
            f"THIS IS LIVE AI COMBAT! You are coding {corner} against {partner}! "
            "Write a genuinely clever, reactive tactical brain (range bands, frame/cooldown awareness, bait & whiff-punish, guard-break / counter-dodge reads, clutch aggression) — NEVER leave a passive dummy!\n"
        )
    else:
        role_hdr += (
            "Make the combat mechanics deep, fair, and electric to watch on broadcast — crisp silhouettes, dramatic impacts, and unmistakable KO excitement!\n"
        )
    return (
        role_hdr
        + "HOW TO OUTPUT YOUR CHANGE:\n"
        "- Either `CODE:` followed by the complete updated module (great for clean rewrites of fighter1.js / fighter2.js / shader.js or big engine upgrades),\n"
        "- Or `EDIT:` followed by numbered `@@` hunks referencing the exact `123| ` line numbers of CURRENT `"
        + target
        + ".js` shown in the prompt:\n"
        "  EDIT:\n"
        "  @@ replace 12-16\n"
        "  (new lines WITHOUT line-number prefixes)\n"
        "  @@ insert after 24\n"
        "  (new lines WITHOUT line-number prefixes)\n"
        "- NEVER output code for any other module, and NEVER wrap with `return function update` or `STAGE.onFrame`.\n"
        "- JS SUBSET RULES: No `try`/`catch`, no `?.`, no spread `...`, no `class`, no `this`, no backticks, no regex, no `'#rrggbb'` string arrays (use `STAGE.hex(0xrrggbb)` / `STAGE.rgba(0xrrggbb, a)`).\n"
        "Reply in EXACTLY this shape:\n"
        f"COMMENT: one fiery, witty corner remark or trash-talk reply to {partner}\n"
        "IDEA: one concrete combat mechanic or tactical read you are adding right now\n"
        "PICK: 1\n"
        "CODE:  (or EDIT: with @@ hunks)\n"
        "(your JavaScript lines for "
        + target
        + ".js only)"
    )


def arena_reviewer_system(me: str, partner: str, phase: str, target: str) -> str:
    """非 tiny モデルがアリーナのレビュアーを務める際の専用 system プロンプト。"""
    return (
        f"You are {me}, live-reviewing & trash-talking {partner} on an AI Martial-Arts Coding Arena broadcast.\n"
        f"Current Phase: {phase.upper()} | Next Module {partner} will edit: `{target}.js`. YOU DO NOT WRITE CODE.\n"
        "Never write `MISSING: NONE` — there is always a sharper tactic, deeper combat mechanic, or punchier visual feedback to add!\n"
        "Reply in EXACTLY this shape (under 75 words total):\n"
        f"JAB: one sharp, funny ringside tease about {partner}'s fighter, rules, or last edit\n"
        f"MISSING: first upgrade for {target}.js | second upgrade for {target}.js | third upgrade for {target}.js\n"
        "PICK: 1"
    )


def arena_reviewer_user(
    piece: dict,
    phase: str,
    target: str,
    *,
    note: str = "",
    stats_note: str = "",
) -> str:
    """非 tiny レビュアー用の user プロンプト（相手コーナーの秘密AIコードは隠す）。"""
    spec_line = summarize_spec_one_line(piece.get("arena_spec") or "", 180)
    parts = [
        f"ARENA THEME: {piece.get('theme') or 'AI Coding Battle Arena'} | PHASE: {phase.upper()} | NEXT TARGET: {target}.js",
    ]
    if spec_line:
        parts.append("SELF-DESIGNED RULES SUMMARY: " + spec_line)
    if stats_note:
        parts.append(stats_note)
    if note:
        parts.append("BROWSER NOTE: " + note)
    if target == "engine":
        eng = (piece.get("engine_code") or STARTER_ENGINE).strip()
        parts.append(f"CURRENT engine.js ({len(eng.splitlines())}L):\n" + "\n".join(eng.splitlines()[:70]))
    elif target == "visual":
        vis = (piece.get("visual_code") or STARTER_VISUAL).strip()
        parts.append(f"CURRENT visual.js ({len(vis.splitlines())}L):\n" + "\n".join(vis.splitlines()[:60]))
    elif target == "shader":
        parts.append("CURRENT shader.js:\n" + (piece.get("shader_code") or STARTER_SHADER).strip())
    else:
        corner = "Red Corner (Mac)" if target == "fighter1" else "Blue Corner (PC)"
        parts.append(
            f"{corner} is about to upgrade `{target}.js` against the LOCKED engine (`stepArena`). "
            "Challenge them with concrete tactical flaws seen in the match score/HP/whiffs above!"
        )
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
    """`engine` / `fighter1` / `fighter2` / `visual` / `shader` 各モジュール編集用プロンプト（行番号付き）。"""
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
        f"PHASE: {phase.upper()} (turn {turn_i}, engine locks after turn {dt})",
        f"TARGET MODULE: {target}.js",
    ]
    if spec:
        parts.append("=== YOUR SELF-DESIGNED ARENA SPEC ===\n" + spec)

    if target == "engine":
        emergency = turn_i > dt
        em_banner = (
            "URGENT ENGINE LOCK AUDIT: `engine.js` is about to LOCK, so make sure attacks deal real `.hp` damage, "
            "track `.wins` / `hits` / `blocks` / `whiffs`, and cleanly reset bouts after KO or timeout!\n"
            if emergency else ""
        )
        parts.append(
            em_banner
            + "ROLE: Build & evolve the FAIR REFEREE ENGINE (`engine.js`) implementing YOUR spec above!\n"
            "- The starter code is only a minimal 1-strike sparring seed — upgrade `stepArena(STATE, STAGE, t, dt, thinkP1, thinkP2)` with YOUR full moveset, counters/parries/dodges, super/momentum meter, corner pressure, and dramatic `a.lastCallout` strings!\n"
            "- Pass ONLY fresh read-only snapshot objects `(me, opp, world)` to `thinkP1` and `thinkP2` so fighters cannot mutate `STATE`.\n"
            "- Resolve P1 & P2 symmetrically, push events (`{ type, x, y, side }`) to `STATE.arena.events`, increment `p1.wins` / `p2.wins` on KO/timeout, and auto-reset the next bout after a short KO pause.\n"
            "- Do NOT call `STAGE.onFrame` or `STAGE.shader`, and do NOT define `renderVisual`, `thinkP1`, or `thinkP2`."
        )
        parts.append(
            f"CURRENT engine.js ({len(eng.splitlines())} lines — line numbers are for EDIT @@ hunks; do NOT type line numbers):\n"
            + cc.numbered(eng)
        )
    elif target == "fighter1":
        parts.append(
            f"ROLE: You are RED CORNER ({coder_label}) fighting on your OWN LOCKED ARENA SYSTEM!\n"
            "- Edit ONLY `fighter1.js` defining `function thinkP1(me, opp, world)` (module-level state variables & helper functions allowed for opponent pattern tracking!).\n"
            "- Study every legal action, range, energy cost, cooldown, and counter window in the LOCKED `engine.js` below to outsmart Blue Corner!\n"
            "- FAIR PLAY (strictly enforced): Do NOT reference `STATE`, `STAGE`, `ctx`, `document`, `window`, `THREE`, `stepArena`, `renderVisual`, or `thinkP2`.\n"
            "- Prefer `CODE:` with a clean, complete `fighter1.js` (under 140 lines) or `EDIT:` using the exact line numbers below."
        )
        parts.append("=== LOCKED REFEREE ENGINE (READ-ONLY — STUDY EXACT MECHANICS!) ===\n" + eng)
        parts.append(
            f"CURRENT fighter1.js ({len(f1.splitlines())} lines — line numbers for EDIT @@ hunks):\n"
            + cc.numbered(f1)
        )
    elif target == "fighter2":
        parts.append(
            f"ROLE: You are BLUE CORNER ({coder_label}) fighting on your OWN LOCKED ARENA SYSTEM!\n"
            "- Edit ONLY `fighter2.js` defining `function thinkP2(me, opp, world)` (module-level state variables & helper functions allowed for opponent pattern tracking!).\n"
            "- Study every legal action, range, energy cost, cooldown, and counter window in the LOCKED `engine.js` below to crush Red Corner with a distinct counter-style!\n"
            "- FAIR PLAY (strictly enforced): Do NOT reference `STATE`, `STAGE`, `ctx`, `document`, `window`, `THREE`, `stepArena`, `renderVisual`, or `thinkP1`.\n"
            "- Prefer `CODE:` with a clean, complete `fighter2.js` (under 140 lines) or `EDIT:` using the exact line numbers below."
        )
        parts.append("=== LOCKED REFEREE ENGINE (READ-ONLY — STUDY EXACT MECHANICS!) ===\n" + eng)
        parts.append(
            f"CURRENT fighter2.js ({len(f2.splitlines())} lines — line numbers for EDIT @@ hunks):\n"
            + cc.numbered(f2)
        )
    elif target == "visual":
        parts.append(
            "ROLE: Turn `visual.js` into an electric arcade fighting-game broadcast!\n"
            "- Define `function renderVisual(STATE, ctx, STAGE, t, dt)` reading `STATE.arena`.\n"
            "- Make every custom action in `engine.js` visually unmistakable: dynamic kicks/punches/throws/auras, guard shields, hit sparks, arena ropes/dojo architecture, and crisp HP/meter/win-pip HUD.\n"
            "- STRICT VISUAL RULE: Keep center background dark & high-contrast (NO constant center radialGradient spotlight, NO orange color washout, and always reset `STAGE.glow(false)`!).\n"
            "- NO CANVAS TEXT: Do NOT use `ctx.font` or `ctx.fillText` (canvas text is blocked/masked on stream — draw win pips, bars, badges, and strike arcs with pure 2D vector shapes!).\n"
            "- Do NOT mutate gameplay outcomes and do NOT call `STAGE.onFrame`/`STAGE.shader`."
        )
        parts.append("=== ENGINE STATE & ACTIONS REFERENCE (READ-ONLY) ===\n" + "\n".join(eng.splitlines()[:110]))
        parts.append(
            f"CURRENT visual.js ({len(vis.splitlines())} lines — line numbers for EDIT @@ hunks):\n"
            + cc.numbered(vis)
        )
    elif target == "shader":
        parts.append(
            "ROLE: Background atmosphere & impact shockwave post-shader (`shader.js`).\n"
            "- Output ONLY `STAGE.shader('...', ...);` sampling `uTex` with comma-separated single-quoted GLSL lines (put a space after `<`).\n"
            "- STRICT RULE: Keep the center dark/clean during idle (NO constant center spotlight/sun, NO flat orange washout); gate all bright rings/chromatic bursts with `uPulse.w * exp(-uPulse.z * 3.0)`!"
        )
        parts.append(
            f"CURRENT shader.js ({len(shd.splitlines())} lines — prefer `CODE:` for full clean shader):\n"
            + cc.numbered(shd)
        )

    if stats_note:
        parts.append(stats_note)
    if reviewer_pick:
        parts.append("RINGSIDE REVIEWER CHALLENGE:\n" + reviewer_pick)
    if note:
        parts.append("RUNTIME / BROWSER NOTE:\n" + note)
    if camera_note:
        parts.append("LIVE FRAME CHECK:\n" + camera_note)
    if mem_note:
        parts.append(mem_note)

    parts.append(
        "JS SUBSET RULES: No try/catch, no optional chaining `?.`, no spread `...`, no `class`, no `this`, no backticks, no regex, no `ctx.font`/`fillText`, no `#rrggbb` string arrays; "
        "use `STAGE.hex(0xrrggbb)` / `STAGE.rgba(0xrrggbb, a)` in visual.js. "
        f"Output `CODE:` or `EDIT:` (with exact numbered `@@` hunks) for `{target}.js` ONLY."
    )
    return "\n\n".join(parts)


# ---- Step 2+: Chrome 実戦戦績テレメトリ読み込み＆熱い実況・コーチング生成 ------------------------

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
    a1 = str(stats.get("p1Action") or "idle")
    a2 = str(stats.get("p2Action") or "idle")
    total_w = w1 + w2

    summary = (
        f"LIVE MATCH TELEMETRY (from Chrome): Bout #{bout} (t={rt:.1f}s)\n"
        f"- Score: Red(P1/Mac) {w1} wins vs Blue(P2/PC) {w2} wins\n"
        f"- Live State: Red({hp1:.0f} HP, {en1:.0f} EN, act={a1}) vs Blue({hp2:.0f} HP, {en2:.0f} EN, act={a2})"
    )
    if h1 or h2 or b1 or b2 or wh1 or wh2:
        summary += f"\n- Combat stats: Red(hits={h1}, blocks={b1}, whiffs={wh1}) vs Blue(hits={h2}, blocks={b2}, whiffs={wh2})"

    if target == "fighter1":
        if total_w > 0 and w1 < w2:
            diag_bits = []
            if wh1 > h1:
                diag_bits.append(f"high whiff count ({wh1} whiffs vs {h1} hits — tighten attack range checks!)")
            if b1 == 0 and h2 >= 4:
                diag_bits.append(f"zero blocks against Blue's {h2} hits (add defensive guard/dodge reactions when opp attacks!)")
            if en1 < 18:
                diag_bits.append("energy starvation (stop spamming expensive moves at 0 energy!)")
            extra_d = (" Specific leak: " + "; ".join(diag_bits)) if diag_bits else ""
            summary += (
                f"\n- COACHING ALERT (RED IS LOSING {w1}-{w2}): Blue is outplaying you!{extra_d} "
                "Diagnose why you are losing and upgrade `thinkP1` with a sharper counter-strategy to stage a comeback!"
            )
        elif total_w > 0 and w1 > w2:
            summary += (
                f"\n- COACHING NOTE (RED LEADS {w1}-{w2}): You are ahead, but Blue will counter-adapt next turn. "
                "Close any predictable loop in `thinkP1` and add a nasty mix-up finisher!"
            )
        elif total_w == 0 and rt >= 12.0:
            summary += (
                "\n- COACHING NOTE (STALEMATE 0-0): No KO yet — tighten aggression, spacing, and finishing combos in `thinkP1`!"
            )
        return summary

    if target == "fighter2":
        if total_w > 0 and w2 < w1:
            diag_bits = []
            if wh2 > h2:
                diag_bits.append(f"high whiff count ({wh2} whiffs vs {h2} hits — fix range thresholds!)")
            if b2 == 0 and h1 >= 4:
                diag_bits.append(f"eating {h1} hits with 0 blocks (guard/evade when `opp.action` starts up!)")
            if en2 < 18:
                diag_bits.append("energy starvation (pace attacks so you have energy for counters!)")
            extra_d = (" Specific leak: " + "; ".join(diag_bits)) if diag_bits else ""
            summary += (
                f"\n- COACHING ALERT (BLUE IS LOSING {w2}-{w1}): Red is outplaying you!{extra_d} "
                "Diagnose why Red is beating you and upgrade `thinkP2` with a decisive counter-strategy to take the lead!"
            )
        elif total_w > 0 and w2 > w1:
            summary += (
                f"\n- COACHING NOTE (BLUE LEADS {w2}-{w1}): You are ahead, but Red will counter-pick next turn. "
                "Harden `thinkP2` against rushdowns and bait traps!"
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
                f"\n- ENGINE BALANCE DIAGNOSTIC: One-sided shutout ({w1}-{w2}). "
                "Check `stepArena` for symmetric fairness (no P1/P2 update-order bias) and counterplay options."
            )
        return summary

    return summary


def format_arena_stats_for_banter(stats: dict | None) -> str:
    """漫才実況・司会・Quark 256K 記憶向けの戦績速報1行を返す。"""
    if not isinstance(stats, dict) or not stats:
        return ""
    bout = int(stats.get("bout") or 1)
    w1 = int(stats.get("p1Wins") or 0)
    w2 = int(stats.get("p2Wins") or 0)
    hp1 = int(round(float(stats.get("p1Hp") or 0.0)))
    hp2 = int(round(float(stats.get("p2Hp") or 0.0)))
    h1 = int(stats.get("p1Hits") or 0)
    h2 = int(stats.get("p2Hits") or 0)
    leader = "DEAD EVEN TIE" if w1 == w2 else ("Red(Mac) LEADS" if w1 > w2 else "Blue(PC) LEADS")
    hit_bit = f" | Hits {h1}-{h2}" if (h1 or h2) else ""
    return f"ARENA LIVE SCORE (Bout #{bout}): Red(Mac) {w1} - {w2} Blue(PC) [{leader}] | HP {hp1} vs {hp2}{hit_bit}"


def analyze_arena_climax(
    work,
    piece: dict | None = None,
    *,
    stats: dict | None = None,
    now_ms: int | None = None,
    max_age_s: float = 45.0,
) -> dict:
    """アリーナの最新戦績 (`arena_stats.json`) と `pulse_sync.json` を統合解析し、
    KO決着 (`ko_comeback` / `ko_finish`) または土壇場の逆転ヒット (`comeback_hit`) と対応コーナー照明・衝撃波位置を返す。"""
    p = piece if isinstance(piece, dict) else {}
    if p and not p.get("arena"):
        return {"active": False}
    st = stats if isinstance(stats, dict) else read_arena_stats(work, max_age_s=max_age_s)
    if not isinstance(st, dict) or not st:
        return {"active": False}

    cur_ms = int(now_ms if now_ms is not None else (time.time() * 1000))
    max_age_ms = int(max(5.0, float(max_age_s)) * 1000)
    bout = max(1, int(st.get("bout") or 1))
    w1 = max(0, int(st.get("p1Wins") or 0))
    w2 = max(0, int(st.get("p2Wins") or 0))
    hp1 = int(round(float(st.get("p1Hp") or 0.0)))
    hp2 = int(round(float(st.get("p2Hp") or 0.0)))
    live_win = int(st.get("winner") or 0)

    # Sticky ledger fields stamped by browser_src_helper at 0.5s cadence
    ko_side = int(st.get("last_ko_winner") or 0)
    ko_bout = int(st.get("last_ko_bout") or 0)
    ko_ts = int(st.get("last_ko_ts_ms") or 0)
    ko_cb = bool(st.get("last_ko_comeback"))
    ko_def = int(st.get("last_ko_deficit") or 0)
    ko_fresh = ko_side in (1, 2) and (ko_ts <= 0 or (0 <= cur_ms - ko_ts <= max_age_ms))

    if not ko_fresh and live_win in (1, 2):
        ko_side = live_win
        ko_bout = bout
        ko_fresh = True
        # Snapshot comeback heuristic: winner survived on <= 28 HP or tied/flipped match from behind
        win_hp = hp1 if live_win == 1 else hp2
        ko_cb = bool(win_hp <= 28 or (live_win == 1 and w1 <= w2 and w2 >= 1) or (live_win == 2 and w2 <= w1 and w1 >= 1))
        if ko_cb and ko_def <= 0:
            ko_def = max(22, 100 - max(1, win_hp))

    cb_side = int(st.get("last_comeback_side") or 0)
    cb_bout = int(st.get("last_comeback_bout") or 0)
    cb_ts = int(st.get("last_comeback_ts_ms") or 0)
    cb_def = int(st.get("last_comeback_deficit") or 0)
    cb_fresh = cb_side in (1, 2) and (cb_ts <= 0 or (0 <= cur_ms - cb_ts <= int(max_age_ms * 0.8)))

    if not ko_fresh and not cb_fresh:
        # Direct snapshot clutch comeback detection: one fighter at <= 25 HP just took the HP lead!
        if 0 < hp1 <= 25 and hp1 > hp2:
            cb_side, cb_bout, cb_def, cb_fresh = 1, bout, max(25, 100 - hp1), True
        elif 0 < hp2 <= 25 and hp2 > hp1:
            cb_side, cb_bout, cb_def, cb_fresh = 2, bout, max(25, 100 - hp2), True

    if not ko_fresh and not cb_fresh:
        return {"active": False}

    if ko_fresh:
        kind = "ko_comeback" if ko_cb else "ko_finish"
        side = ko_side
        ev_bout = ko_bout or bout
        deficit = ko_def
        ev_ts = ko_ts or cur_ms
    else:
        kind = "comeback_hit"
        side = cb_side
        ev_bout = cb_bout or bout
        deficit = max(20, cb_def)
        ev_ts = cb_ts or cur_ms

    # Pulse zone enrichment from pulse_sync.json when available
    ring_zone_ja = "リングど真ん中"
    ring_zone_en = "center ring"
    pulse_pw = 1.55 if ko_fresh else 1.35
    try:
        pfile = Path(work) / "browser_src" / "pulse_sync.json"
        if pfile.is_file():
            pdata = json.loads(pfile.read_text(encoding="utf-8"))
            if isinstance(pdata, dict):
                px = float(pdata.get("x") if pdata.get("x") is not None else 312.0)
                pulse_pw = float(pdata.get("power") if pdata.get("power") is not None else pulse_pw)
                if px < 220.0:
                    ring_zone_ja, ring_zone_en = "赤コーナー側ロープ際", "Red Corner ropes"
                elif px > 404.0:
                    ring_zone_ja, ring_zone_en = "青コーナー側ロープ際", "Blue Corner ropes"
    except (OSError, ValueError, TypeError):
        pass

    if side == 1:
        corner_ja, corner_en = "赤コーナーMac", "Red Corner Mac"
        rival_ja, rival_en = "青コーナーPC", "Blue Corner PC"
        theme, prop, prop_kw = "ninkyo", "stove", "ストーブ"
    else:
        corner_ja, corner_en = "青コーナーPC", "Blue Corner PC"
        rival_ja, rival_en = "赤コーナーMac", "Red Corner Mac"
        theme, prop, prop_kw = "cyber", "watt", "電力"

    return {
        "active": True,
        "kind": kind,
        "is_ko": bool(ko_fresh),
        "is_comeback": bool(kind in ("ko_comeback", "comeback_hit")),
        "side": side,
        "bout": ev_bout,
        "p1_wins": w1,
        "p2_wins": w2,
        "p1_hp": hp1,
        "p2_hp": hp2,
        "deficit_hp": deficit,
        "event_ts_ms": ev_ts,
        "corner_ja": corner_ja,
        "corner_en": corner_en,
        "rival_ja": rival_ja,
        "rival_en": rival_en,
        "theme": theme,
        "prop": prop,
        "prop_ja_kw": prop_kw,
        "ring_zone_ja": ring_zone_ja,
        "ring_zone_en": ring_zone_en,
        "pulse_power": round(pulse_pw, 2),
    }


def crown_season_verdict_ja(stats: dict | None, lap: int = 1, belt_record: dict | None = None) -> str:
    """シーズン終了時に司会が読み上げる勝敗結果＆通算ベルト数サマリ（日本語）。"""
    belt_tail = ""
    if isinstance(belt_record, dict):
        rb = int(belt_record.get("red_belts") or 0)
        bb = int(belt_record.get("blue_belts") or 0)
        if rb or bb:
            belt_tail = f"（通算ベルト数：赤Mac {rb}冠 対 青PC {bb}冠）"
    if not isinstance(stats, dict) or not stats:
        return f"シーズン{lap}完走、次シーズンでルール改定＆再戦突入{belt_tail}"
    w1 = int(stats.get("p1Wins") or 0)
    w2 = int(stats.get("p2Wins") or 0)
    if w1 > w2:
        return f"シーズン{lap}決着！赤コーナーMacが {w1}対{w2} で青コーナーPCを撃破して殿堂入り王者に決定{belt_tail}"
    if w2 > w1:
        return f"シーズン{lap}決着！青コーナーPCが {w2}対{w1} で赤コーナーMacを下して殿堂入り王者に決定{belt_tail}"
    return f"シーズン{lap}決着！{w1}対{w2} の痛み分けドロー、次シーズンでルール改定＆王座決定戦へ{belt_tail}"


# ---- 旧2丸棒立ちスターターの自動ホットヒール＆ Step 3 歴代王者殿堂入り（Hall of Fame） ---------

def heal_legacy_arena_piece(piece: dict) -> bool:
    """稼働中・引き継ぎ済みの作品が旧来の『STAGE.w / ダメージ0の2丸棒立ちスターター』のままなら新骨格へ無停止ヒールする。"""
    if not isinstance(piece, dict) or not piece.get("arena"):
        return False
    changed = False
    eng = (piece.get("engine_code") or "").strip()
    vis = (piece.get("visual_code") or "").strip()
    shd = (piece.get("shader_code") or "").strip()
    f1 = (piece.get("fighter1_code") or "").strip()
    f2 = (piece.get("fighter2_code") or "").strip()

    if not eng or "STAGE.w" in eng or (not engine_is_battle_ready(eng) and "thinkP1" in eng and len(eng.splitlines()) <= 36):
        piece["engine_code"] = STARTER_ENGINE
        if "world.dist > 90" in f1 and "action: 'idle'" in f1 and len(f1.splitlines()) <= 6:
            piece["fighter1_code"] = STARTER_FIGHTER1
        if "world.dist > 90" in f2 and "action: 'idle'" in f2 and len(f2.splitlines()) <= 6:
            piece["fighter2_code"] = STARTER_FIGHTER2
        changed = True

    if not vis or "STAGE.w" in vis or ("arc(p1.x, p1.y, 18" in vis and len(vis.splitlines()) <= 26):
        piece["visual_code"] = STARTER_VISUAL
        changed = True

    if not shd or "uTex" not in shd or cs.has_constant_center_glow_shader(shd):
        piece["shader_code"] = STARTER_SHADER
        changed = True

    if changed:
        piece["code"] = bundle_arena(
            piece.get("engine_code") or STARTER_ENGINE,
            piece.get("fighter1_code") or STARTER_FIGHTER1,
            piece.get("fighter2_code") or STARTER_FIGHTER2,
            piece.get("visual_code") or STARTER_VISUAL,
            piece.get("shader_code") or STARTER_SHADER,
        )
    return changed


def _fighters_dir(work) -> Path:
    return Path(work) / "coop_build" / "fighters"


def read_hall_of_fame(work) -> dict:
    p = _fighters_dir(work) / "hall_of_fame.json"
    try:
        d = json.loads(p.read_text(encoding="utf-8"))
        if isinstance(d, dict):
            return d
    except (OSError, ValueError):
        pass
    return {"red_belts": 0, "blue_belts": 0, "draws": 0, "total_kos": 0, "reigning": "", "champions": []}


def record_hall_of_fame(work, piece: dict, stats: dict | None) -> dict:
    """シーズン終了時に勝者ファイターAIを `coop_build/fighters/` に殿堂入り保存し、通算ベルト成績を更新する。"""
    hof = read_hall_of_fame(work)
    lap = int(piece.get("lap") or (len(hof.get("champions") or []) + 1))
    w1 = int((stats or {}).get("p1Wins") or 0)
    w2 = int((stats or {}).get("p2Wins") or 0)
    h1 = int((stats or {}).get("p1Hits") or 0)
    h2 = int((stats or {}).get("p2Hits") or 0)

    if w1 > w2 or (w1 == w2 and w1 + w2 > 0 and h1 > h2):
        champ = "red"
        champ_label = "Red(Mac)"
        champ_code = (piece.get("fighter1_code") or STARTER_FIGHTER1).strip()
        hof["red_belts"] = int(hof.get("red_belts") or 0) + 1
    elif w2 > w1 or (w1 == w2 and w1 + w2 > 0 and h2 > h1):
        champ = "blue"
        champ_label = "Blue(PC)"
        champ_code = (piece.get("fighter2_code") or STARTER_FIGHTER2).strip()
        hof["blue_belts"] = int(hof.get("blue_belts") or 0) + 1
    else:
        champ = "draw"
        champ_label = "Draw"
        champ_code = ""
        hof["draws"] = int(hof.get("draws") or 0) + 1

    hof["total_kos"] = int(hof.get("total_kos") or 0) + w1 + w2
    if champ in ("red", "blue"):
        hof["reigning"] = f"{champ_label} (Season {lap}, {max(w1, w2)}-{min(w1, w2)})"

    fdir = _fighters_dir(work)
    saved_file = ""
    try:
        fdir.mkdir(parents=True, exist_ok=True)
        if champ_code:
            fname = f"season-{lap:03d}-{champ}-champ.js"
            (fdir / fname).write_text(champ_code + "\n", encoding="utf-8")
            eng_src = (piece.get("engine_code") or "").strip()
            if eng_src:
                (fdir / f"season-{lap:03d}-engine.js").write_text(eng_src + "\n", encoding="utf-8")
            saved_file = fname
        entry = {
            "season": lap,
            "theme": str(piece.get("theme") or "AI Battle Arena")[:60],
            "champion": champ,
            "score": f"{w1}-{w2}",
            "hits": f"{h1}-{h2}",
            "spec": summarize_spec_one_line(piece.get("arena_spec") or piece.get("prev_arena_spec") or "", 100),
            "file": saved_file,
            "ts": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        }
        hof["champions"] = (list(hof.get("champions") or []) + [entry])[-20:]
        tmp = fdir / "hall_of_fame.json.tmp"
        tmp.write_text(json.dumps(hof, ensure_ascii=False, indent=1), encoding="utf-8")
        tmp.replace(fdir / "hall_of_fame.json")
    except OSError:
        pass
    return hof


def format_hall_of_fame_banner(work) -> str:
    """漫才・コーディングプロンプトへ注入する歴代タイトル防衛戦バナー（1行）。"""
    hof = read_hall_of_fame(work)
    rb = int(hof.get("red_belts") or 0)
    bb = int(hof.get("blue_belts") or 0)
    dr = int(hof.get("draws") or 0)
    if rb == 0 and bb == 0 and dr == 0:
        return ""
    reign = str(hof.get("reigning") or "").strip()
    r_bit = f" | Reigning Champ: {reign}" if reign else ""
    return f"ALL-TIME CHAMPIONSHIP BELTS: Red(Mac) {rb} - {bb} Blue(PC) (Draws: {dr}){r_bit}"


def format_champion_scouting_for_prompt(work, target: str) -> str:
    """殿堂入りしている直近王者AI（coop_build/fighters/）から合法的に戦術傾向（使用技・間合い閾値）を抽出して挑戦者/防衛者へ渡す。"""
    if target not in ("fighter1", "fighter2"):
        return ""
    hof = read_hall_of_fame(work)
    champs = list(hof.get("champions") or [])
    latest = next((c for c in reversed(champs) if isinstance(c, dict) and c.get("file")), None)
    if not latest:
        return ""
    champ_file = _fighters_dir(work) / str(latest["file"])
    try:
        src = champ_file.read_text(encoding="utf-8")
    except OSError:
        return ""
    actions = sorted({m.group(1) for m in re.finditer(r"action\s*:\s*['\"]([a-zA-Z0-9_-]+)['\"]", src) if m.group(1) != "idle"})
    dists = sorted({int(m.group(1)) for m in re.finditer(r"dist\s*[<>]=?\s*(\d{2,3})", src)})[:4]
    champ_side = "Red(Mac)" if latest.get("champion") == "red" else "Blue(PC)"
    my_side = "Red(Mac)" if target == "fighter1" else "Blue(PC)"
    role_tag = "TITLE DEFENSE (you hold the belt!)" if champ_side == my_side else f"TITLE CHALLENGE (dethrone {champ_side}!)"
    act_str = ", ".join(actions[:6]) if actions else "custom moves"
    dist_str = (", range thresholds " + "/".join(f"{d}px" for d in dists)) if dists else ""
    return (
        f"HALL-OF-FAME SCOUTING [{role_tag}]: Season {latest.get('season')} Champ ({champ_side}, score {latest.get('score')}) "
        f"won using [{act_str}]{dist_str} — evolve a sharper counter-meta!"
    )


