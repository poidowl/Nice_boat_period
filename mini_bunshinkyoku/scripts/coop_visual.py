#!/usr/bin/env python3
"""coop_visual: 共同制作の「絵面（ビジュアル）健全性・実行可能性・テンポ制御」モジュール。

manzai_coop.py からブラウザ実描画状態の追跡・静的実行可能性チェック・停滞/完成判定を分離し、
絵面が壊れたまま何十分も止まるのを防ぐ。
"""
from __future__ import annotations

import re
import time

import coop_code as cc

VISUAL_POLISH_TURNS = 4      # 行数目標達成＋Chrome実描画OKなら、このターン数で綺麗に締めて次のお題へ
BROKEN_REWRITE_TURNS = 3     # 実描画エラーがこのターン数続いたら、パッチをやめて CODE: で最初から書き直す


def _valid_ts(t) -> bool:
    return isinstance(t, (int, float)) and t > 0


def analyze_runnable(code: str) -> dict:
    """three.js シーン本体の実行可能性を字句レベルで検査する。

    - has_return: トップレベル（括弧の深さ0）に return があるか
    - dead_after_return: トップレベル return 文の終了後にある到達不能な実行行数
    - scene_adds: `.add(` 呼び出し回数（何かをシーンに追加しているか）
    """
    src = code or ""
    uses_shader = bool(re.search(r"\bSTAGE\s*\.\s*shader\s*\(", src))
    uses_canvas2d = bool(re.search(r"\bSTAGE\s*\.\s*(?:canvas2d|fade|glow|clear)\s*\(", src))
    if not src.strip():
        return {"has_return": False, "dead_after_return": 0, "scene_adds": 0,
                "uses_shader": False, "uses_canvas2d": False}
    scene_adds = len(re.findall(r"\.\s*add\s*\(", src))
    try:
        toks = cc.tokenize(src)
    except cc.Reject:
        return {"has_return": False, "dead_after_return": 0, "scene_adds": scene_adds,
                "uses_shader": uses_shader, "uses_canvas2d": uses_canvas2d}

    depth = 0
    in_top_return = False
    return_end_line: int | None = None
    has_return = False
    dead_lines: set[int] = set()

    for kind, val, line, _col in toks:
        if return_end_line is not None:
            if line > return_end_line and val != ";":
                dead_lines.add(line)
            continue

        if depth == 0 and kind == "id" and val == "return" and not in_top_return:
            has_return = True
            in_top_return = True
            continue

        if kind != "str":
            if val in "({[":
                depth += 1
            elif val in ")}]":
                depth = max(0, depth - 1)
                if in_top_return and depth == 0 and val == "}":
                    return_end_line = line
            elif in_top_return and depth == 0 and val == ";":
                return_end_line = line

    return {
        "has_return": has_return,
        "dead_after_return": len(dead_lines),
        "scene_adds": scene_adds,
        "uses_shader": uses_shader,
        "uses_canvas2d": uses_canvas2d,
    }


def browser_ok(work, code: str) -> bool | None:
    """Chrome 側で code が実際に描画できたか（ok=True / 失敗=False / 未判定=None）。"""
    if not code:
        return None
    stt = cc.read_status(work)
    if stt.get("sig") != cc.sig_of(code.rstrip("\n") + "\n"):
        return None
    state = stt.get("state")
    if state == "ok":
        return True
    if state in ("dropped", "rejected", "hang"):
        return False
    return None


def browser_note(work, code: str) -> str:
    """ブラウザでそのコードが動かなかったとき、モデルに伝える一行（module_status.json から）。"""
    if not code:
        return ""
    stt = cc.read_status(work)
    if stt.get("sig") != cc.sig_of(code.rstrip("\n") + "\n"):
        return ""
    reason = re.sub(r"[^a-z_]", "", str(stt.get("reason") or ""))[:24]
    if stt.get("state") in ("dropped", "rejected", "hang"):
        why = {
            "update_slow": "update() was too slow (over 8 ms a frame)",
            "update_error": "update() threw an error",
            "build_error": "the code threw an error while building",
            "build_slow": "building took over 200 ms",
            "shader_compile": "the GLSL fragment shader failed to compile",
            "page_froze": "it never finished (an endless loop?)",
            "known_bad": "it froze the page before",
            "syntax": "it is not valid JavaScript",
            "bad_return": "it returned something that is not a function",
        }
        msg = str(stt.get("error") or "").strip()
        out = "NOTE: in the browser this code did NOT run: " + why.get(reason, reason or stt["state"])
        if msg:
            out += ". " + msg
        return out + ". The screen still shows the last version that ran. Fix that first."
    return ""


def note_browser_status(work, piece: dict, now=None) -> None:
    """Chrome の実描画結果（module_status.json）を piece に記録する。"""
    code = piece.get("code") or ""
    ok = browser_ok(work, code)
    if ok is True:
        sig = cc.sig_of(code.rstrip("\n") + "\n")
        if piece.get("last_ok_sig") != sig:
            piece["last_ok_sig"] = sig
            piece["last_ok_at"] = time.time() if now is None else now
        piece["browser_broken"] = False
    elif ok is False:
        piece["browser_broken"] = True


def _read_pulse_spam(work) -> bool:
    """<work>/browser_src/pulse_sync.json から STAGE.pulse 毎フレーム連打スパム状態を軽量検知する。"""
    if not work:
        return False
    import json
    from pathlib import Path
    try:
        p = Path(work) / "browser_src" / "pulse_sync.json"
        if not p.is_file():
            return False
        d = json.loads(p.read_text(encoding="utf-8"))
        if not isinstance(d, dict) or not d.get("spam"):
            return False
        upd_ms = int(d.get("updated_ts_ms") or d.get("last_pulse_ts_ms") or 0)
        if upd_ms > 0 and (int(time.time() * 1000) - upd_ms) > 45_000:
            return False
        return True
    except (OSError, ValueError, TypeError):
        return False


def visual_hint(work, piece: dict) -> str:
    """Mac へ渡すビジュアル健全性ヒント（ブラウザエラー＋静的チェック＋パルス連打抑制＋書き直し指示）。"""
    code = piece.get("code") or ""
    modular = bool(piece.get("split") or piece.get("arena") or piece.get("layers_mode") == "auto")
    hints: list[str] = []
    bnote = browser_note(work, code)
    if bnote:
        hints.append(bnote)
        if modular and "over 8 ms" in bnote:
            hints.append(
                "PERFORMANCE FIX: `update()` exceeded the 8ms frame budget! Cache static textures/noise/gradients "
                "once onto an offscreen canvas (`document.createElement('canvas')` stored on `STATE`) and draw it with "
                "`ctx.drawImage(...)`, keeping per-frame loops under ~120 shapes."
            )
    if _read_pulse_spam(work):
        hints.append(
            "PULSE RHYTHM FIX: `STAGE.pulse(...)` is firing almost every frame (<400ms), washing out the shockwave! "
            "Edge-trigger `STAGE.pulse(x, y, power)` ONCE per 4-6 second climax impact (e.g. `const popIdx = Math.floor(t / 4.5); if (cyc > 0.68 && popIdx !== lastPop) { lastPop = popIdx; STAGE.pulse(...); }`)."
        )
    if code.strip() and not modular:
        info = analyze_runnable(code)
        if not info["has_return"]:
            hints.append(
                "NOTE: the code has no top-level `return function update(t, dt) { ... };` yet. "
                "Add it at the end so the scene animates on screen."
            )
        elif info["dead_after_return"] > 0:
            hints.append(
                f"NOTE: {info['dead_after_return']} line(s) appear AFTER the top-level `return` "
                "(unreachable dead code that never runs). Move all geometry/scene setup BEFORE `return`."
            )
    if piece.get("browser_broken") and int(piece.get("turn") or 0) >= BROKEN_REWRITE_TURNS:
        if modular:
            hints.append(
                "NOTE: the live bundle is failing in Chrome. Clean up heavy per-frame loops or broken expressions in "
                "THIS target module/layer ONLY (do NOT add `STAGE.canvas2d()` or `return function update`)."
            )
        else:
            hints.append(
                "NOTE: this scene has failed to render for multiple turns. "
                "Rewrite cleanly from scratch using CODE: (60-100 complete runnable lines) instead of patching broken lines."
            )
    return "\n".join(hints)


def should_close_visual(piece: dict, lines_met_ok: bool, stall_t0, stall_secs: float, now=None) -> str | None:
    """絵面の状態から作品を締めるべきか判定する。
    - 実描画が壊れたまま STALL_SECS 経過 → "time"
    - 行数目標達成＋Chrome実描画OK＋VISUAL_POLISH_TURNS ターン以上 → "complete"
    """
    now = time.time() if now is None else now
    turn = int(piece.get("turn") or 0)
    if piece.get("browser_broken") and turn >= 2:
        vis_t0 = piece.get("last_ok_at") if _valid_ts(piece.get("last_ok_at")) else stall_t0
        if vis_t0 is not None and (now - vis_t0) >= stall_secs:
            return "time"
    code = piece.get("code") or ""
    if (lines_met_ok and turn >= VISUAL_POLISH_TURNS
            and piece.get("browser_broken") is False
            and code and piece.get("last_ok_sig") == cc.sig_of(code.rstrip("\n") + "\n")):
        return "complete"
    return None
