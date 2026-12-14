#!/usr/bin/env python3
"""coop_layers.py: Self-designed layer architecture mode (`layers: "auto"`).

On turn 1, asks the coder LLM to design a concrete real-world subject and a
layer split (name, role, owner, kind: js|shader) as JSON, stored in
`piece["layer_plan"]`. Subsequent turns edit one layer at a time and bundle
all layers into a single live Canvas2D (+ optional WebGL shader) module.
"""
from __future__ import annotations

import json
import re
from typing import Any

import coop_code as cc
import coop_split as cs

AUTO_LAYERS_PROMPT_JA = (
    "なんでもいいからリアルなもんを作れ。ロジック／シェーダ／ヴィジュアルなど、"
    "どうレイヤー分けするかも自分で設計して、層ごとに作り込め"
)

LAYER_MAX_LINES = 500
SHADER_MAX_LINES = 220

DEFAULT_PLAN: list[dict[str, str]] = [
    {"name": "logic", "role": "simulation, physics, motion and shared state", "owner": "Mac", "kind": "js"},
    {"name": "visual", "role": "composition, layered geometry, lighting and texture", "owner": "Mac", "kind": "js"},
    {"name": "shader", "role": "GPU fragment shader for atmosphere, glow and lens", "owner": "PC", "kind": "shader"},
]


def _slug_layer(name: str, fallback: str) -> str:
    s = re.sub(r"[^a-z0-9_]+", "_", (name or "").strip().lower()).strip("_")
    if not s or s[0].isdigit():
        s = fallback
    return s[:24]


def design_system(coder_name: str, rev_name: str) -> str:
    return (
        f"You are {coder_name} designing a real-time 390x338 Canvas2D (+ optional WebGL shader) art piece with {rev_name}.\n"
        f"Theme prompt: {AUTO_LAYERS_PROMPT_JA}\n"
        "Respond with ONLY a single JSON object (no prose outside JSON) describing:\n"
        '{\n'
        '  "subject": "one concrete, surprising real-world subject (NOT in the AVOID list)",\n'
        '  "layers": [\n'
        '    {"name": "logic", "role": "what this layer computes", "owner": "Mac", "kind": "js"},\n'
        '    {"name": "visual", "role": "what this layer draws", "owner": "Mac", "kind": "js"},\n'
        '    {"name": "shader", "role": "GPU post-process light/material", "owner": "PC", "kind": "shader"}\n'
        '  ]\n'
        '}\n'
        "Rules:\n"
        "- Choose 2 to 4 layers (at least one kind='js' layer, at most one kind='shader' layer).\n"
        "- Layer names must be short lowercase ASCII identifiers (letters/digits/underscore).\n"
        "- NEVER reuse subjects, silhouettes, or categories from the AVOID list (avoid repeating wheat fields, candles, rainy streets, turbines, sunsets).\n"
        "- Jump across completely different real-world categories each piece (e.g. mechanical watchworks, marine biology, architecture, glassware, kitchen craft, astronomy, musical instruments, trains, botanicals, laboratory physics, textiles, weather).\n"
        "- NO fighters, NO arena, NO sumo.\n"
    )


def design_user(piece: dict, mem_note: str = "") -> str:
    parts = [
        f"Theme: {piece.get('theme') or 'Anything Real - Self-Designed Layers'}",
        f"Prompt: {AUTO_LAYERS_PROMPT_JA}",
        f"Goal: {piece.get('goal') or AUTO_LAYERS_PROMPT_JA}",
    ]
    if mem_note:
        parts.append(mem_note)
    parts.append("Output ONLY the JSON object now.")
    return "\n\n".join(parts)


def parse_layer_plan(raw_text: str) -> tuple[str, list[dict[str, str]]]:
    """Parse AI-designed JSON into (subject, normalized layer_plan). Falls back safely."""
    text = (raw_text or "").strip()
    m = re.search(r"\{[\s\S]*\}", text)
    subject = ""
    layers_out: list[dict[str, str]] = []
    if m:
        try:
            obj = json.loads(m.group(0))
            if isinstance(obj, dict):
                subject = str(obj.get("subject") or "").strip()[:120]
                raw_layers = obj.get("layers")
                if isinstance(raw_layers, list):
                    seen: set[str] = set()
                    has_shader = False
                    for idx, item in enumerate(raw_layers[:5]):
                        if not isinstance(item, dict):
                            continue
                        kind = str(item.get("kind") or "js").strip().lower()
                        if kind not in ("js", "shader"):
                            kind = "shader" if "shader" in str(item.get("name") or "").lower() else "js"
                        if kind == "shader" and has_shader:
                            kind = "js"
                        if kind == "shader":
                            has_shader = True
                        base_name = _slug_layer(str(item.get("name") or ""), f"layer_{idx + 1}")
                        name = base_name
                        n = 2
                        while name in seen:
                            name = f"{base_name}_{n}"
                            n += 1
                        seen.add(name)
                        role = str(item.get("role") or f"{name} layer").strip()[:140]
                        owner = str(item.get("owner") or ("PC" if kind == "shader" else "Mac")).strip()[:24]
                        layers_out.append({"name": name, "role": role, "owner": owner, "kind": kind})
        except (ValueError, TypeError):
            pass

    if not any(x["kind"] == "js" for x in layers_out) or len(layers_out) < 2:
        layers_out = [dict(x) for x in DEFAULT_PLAN]
    if not subject:
        subject = "Realistic atmospheric scene"
    return subject, layers_out


def starter_code_for_layer(layer: dict[str, str], subject: str) -> str:
    name = layer["name"]
    role = layer.get("role") or name
    if layer.get("kind") == "shader":
        return cs.STARTER_SHADER
    return (
        f"// Layer: {name} ({role}) | Subject: {subject}\n"
        f"function layer_{name}(ctx, STATE, t, dt, STAGE) {{\n"
        f"  const W = 390, H = 338;\n"
        f"  if (!STATE.{name}) STATE.{name} = {{ phase: 0 }};\n"
        f"  STATE.{name}.phase += dt;\n"
        f"  // Draw or update {name} here\n"
        f"}}\n"
    )


def init_layer_codes(plan: list[dict[str, str]], subject: str) -> dict[str, str]:
    return {layer["name"]: starter_code_for_layer(layer, subject) for layer in plan}


def target_layer_for_turn(plan: list[dict[str, str]], turn: int) -> dict[str, str]:
    if not plan:
        return dict(DEFAULT_PLAN[0])
    # Turn 1 designed the plan; turn >= 2 cycles through layers cleanly.
    idx = max(0, int(turn) - 1) % len(plan)
    return plan[idx]


def bundle_auto_layers(plan: list[dict[str, str]], layer_codes: dict[str, str]) -> str:
    """Bundle all self-designed layers into one runnable STAGE.canvas2d() coop_module.js."""
    js_layers = [x for x in plan if x.get("kind") != "shader"]
    shader_layer = next((x for x in plan if x.get("kind") == "shader"), None)
    if not js_layers:
        return ""

    shader_src = ""
    if shader_layer is not None:
        shader_src = (layer_codes.get(shader_layer["name"]) or cs.STARTER_SHADER).strip()
        if "uTex" not in shader_src or cs.has_constant_center_glow_shader(shader_src):
            shader_src = cs.STARTER_SHADER

    body_blocks: list[str] = []
    call_lines: list[str] = []
    for lyr in js_layers:
        nm = lyr["name"]
        src = (layer_codes.get(nm) or starter_code_for_layer(lyr, "scene")).strip()
        body_blocks.append(f"// --- LAYER: {nm} ({lyr.get('role', '')}) ---\n{src}")
        call_lines.append(f"  if (typeof layer_{nm} === 'function') layer_{nm}(ctx, STATE, t, safeDt, STAGE);")

    return (
        "const st = STAGE.canvas2d();\n"
        "const ctx = st.ctx;\n"
        "const W = STAGE.W;\n"
        "const H = STAGE.H;\n"
        "const STATE = { t: 0, dt: 0, frame: 0 };\n"
        + (shader_src + "\n" if shader_src else "")
        + "\n".join(body_blocks) + "\n"
        "return function update(t, dt) {\n"
        "  const safeDt = Math.min(dt > 0 ? dt : 0.016, 0.05);\n"
        "  STATE.t = t;\n"
        "  STATE.dt = safeDt;\n"
        "  STATE.frame += 1;\n"
        "  ctx.fillStyle = '#0b0e16';\n"
        "  ctx.fillRect(0, 0, W, H);\n"
        + "\n".join(call_lines) + "\n"
        "};\n"
    )


def layer_user_prompt(
    piece: dict[str, Any],
    layer: dict[str, str],
    pick_text: str,
    *,
    note: str = "",
    mem_note: str = "",
    camera_note: str = "",
) -> str:
    nm = layer["name"]
    kind = layer.get("kind") or "js"
    plan = piece.get("layer_plan") or []
    plan_summary = "\n".join(
        f"- {x['name']} ({x.get('kind','js')}, owner={x.get('owner','Mac')}): {x.get('role','')}"
        for x in plan
    )
    cur_src = (piece.get("layer_codes") or {}).get(nm) or starter_code_for_layer(layer, piece.get("subject") or "")
    numbered = "\n".join(f"{i:4d}: {ln}" for i, ln in enumerate(cur_src.splitlines(), 1))
    parts = [
        f"Subject: {piece.get('subject') or piece.get('theme')}",
        f"Goal: {AUTO_LAYERS_PROMPT_JA}",
        f"Self-designed layer plan:\n{plan_summary}",
        f"Target layer THIS turn: `{nm}` (kind={kind}, role={layer.get('role','')})",
        f"Reviewer hint: {pick_text or 'Polish realism, depth, light and motion in this layer'}",
    ]
    if note:
        parts.append(f"Visual note: {note}")
    if camera_note:
        parts.append(f"Live frame metrics: {camera_note}")
    if mem_note:
        parts.append(mem_note)
    if kind == "shader":
        parts.append(
            "Edit ONLY this GLSL fragment shader (must sample `uTex`, use `vUv`/`uTime`, no constant center glow). "
            "Use standard EDIT / REPLACE / WRITE format."
        )
    else:
        parts.append(
            f"Edit ONLY layer `{nm}`! Keep `function layer_{nm}(ctx, STATE, t, dt, STAGE)` as the entry point. "
            "Canvas is 390x338. Make it look unmistakably real with rich light, materials, depth and subtle motion. "
            "Use standard EDIT / REPLACE / WRITE format."
        )
    parts.append(f"Current `{nm}` code:\n{numbered}")
    return "\n\n".join(parts)


def validate_layer_edit(
    plan: list[dict[str, str]],
    layer_name: str,
    new_src: str,
    layer_codes: dict[str, str],
) -> tuple[bool, str, str]:
    layer = next((x for x in plan if x["name"] == layer_name), None)
    if layer is None:
        return False, "", f"unknown_layer:{layer_name}"
    src = (new_src or "").strip()
    if not src:
        return False, "", "empty_layer"
    if layer.get("kind") == "shader":
        if len(src.splitlines()) > SHADER_MAX_LINES:
            return False, "", "shader_too_long"
        if "uTex" not in src or "gl_FragColor" not in src:
            return False, "", "shader_missing_utex_or_fragcolor"
        if cs.has_constant_center_glow_shader(src):
            return False, "", "shader_constant_center_glow"
    else:
        if len(src.splitlines()) > LAYER_MAX_LINES:
            return False, "", "layer_too_long"
        if f"function layer_{layer_name}" not in src:
            return False, "", f"missing_entry:layer_{layer_name}"
    merged = dict(layer_codes)
    merged[layer_name] = src
    bundled = bundle_auto_layers(plan, merged)
    if not bundled:
        return False, "", "bundle_failed"
    try:
        chk = cc.check(bundled)
    except cc.Reject as e:
        return False, "", f"js_check:{str(e)[:60]}"
    if getattr(chk, "repaired", False):
        return False, "", "unbalanced_bundled_braces"
    return True, bundled, ""
