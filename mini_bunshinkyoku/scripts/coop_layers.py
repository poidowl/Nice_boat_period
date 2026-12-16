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
import shutil
import subprocess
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

_LINE_NO_PREFIX_RE = re.compile(r"^\s*\d{1,4}\s*[|:]\s?")
_HOST_TOP_NAMES = ("st", "ctx", "W", "H", "STATE")
_GLSL_VAR_DECL_RE = re.compile(
    r"^\s*(?:const\s+)?(?:highp\s+|mediump\s+|lowp\s+)?(?:float|int|bool|vec[234]|ivec[234]|mat[234])\s+([A-Za-z_][A-Za-z0-9_]*)\s*(?:=|;)"
)


def _slug_layer(name: str, fallback: str) -> str:
    s = re.sub(r"[^a-z0-9_]+", "_", (name or "").strip().lower()).strip("_")
    if not s or s[0].isdigit():
        s = fallback
    return s[:24]


def sanitize_layer_edit_lines(lines: list[str]) -> list[str]:
    """Strip accidental `123| ` or `123: ` line-number prefixes copied from prompt listings."""
    out: list[str] = []
    for ln in lines or []:
        s = (ln or "").lstrip()
        if s.startswith("@@"):
            out.append(ln)
        elif _LINE_NO_PREFIX_RE.match(ln):
            out.append(_LINE_NO_PREFIX_RE.sub("", ln, count=1))
        else:
            out.append(ln)
    return out


def normalize_shader_layer(src: str) -> str:
    """If the LLM emitted raw GLSL lines without `STAGE.shader(...)`, wrap them cleanly."""
    s = (src or "").strip()
    if not s or "STAGE.shader" in s:
        return s
    if "gl_FragColor" not in s or not re.search(r"\bvoid\s+main\s*\(", s):
        return s
    clean = cc.strip_comments(s)
    wrapped_lines: list[str] = []
    for raw in clean.splitlines():
        ln = raw.strip()
        if not ln:
            continue
        # Ensure `<` before identifier/digit has a space so coop_code._TAG_IN_STR never mistakes GLSL `<` for HTML tags
        ln = re.sub(r"<(?=[A-Za-z_])", "< ", ln)
        ln = ln.replace("\\", "").replace("'", "")
        wrapped_lines.append(f"  '{ln}'")
    if not wrapped_lines:
        return s
    return "STAGE.shader(\n" + ",\n".join(wrapped_lines) + "\n);"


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


def layer_coder_system(me: str, partner: str, layer: dict[str, str]) -> str:
    """Dedicated system prompt for `layers: "auto"` module editing (no standalone `const st` / `return update` conflict)."""
    nm = layer["name"]
    kind = layer.get("kind") or "js"
    role = layer.get("role") or nm
    if kind == "shader":
        contract = (
            f"TARGET LAYER: `{nm}` (`kind=shader`, role: {role}).\n"
            "- Output ONLY a single `STAGE.shader('line1', 'line2', ...);` call with separate comma-separated single-quoted GLSL lines.\n"
            "- Built-in uniforms/varying: `varying vec2 vUv; uniform float uTime, uDt; uniform vec2 uRes; uniform sampler2D uTex; uniform vec4 uPulse;`.\n"
            "- MUST sample `texture2D(uTex, ...)` and assign `gl_FragColor = vec4(..., 1.0);`.\n"
            "- NEVER use backticks, NEVER use `\\n`, put a space after `<` in comparisons (e.g. `i < 8`), and NEVER redeclare the same GLSL variable name twice.\n"
            "- STRICT NO-CENTER-GLOW RULE: NEVER add a constant center spotlight or permanent additive bloom (`col += ...` without `uPulse` is rejected).\n"
        )
    else:
        contract = (
            f"TARGET LAYER: `{nm}` (`kind=js`, role: {role}).\n"
            f"- Output ONLY the JavaScript module for layer `{nm}` keeping `function layer_{nm}(ctx, STATE, t, dt, STAGE) {{ ... }}`.\n"
            "- DO NOT call `STAGE.canvas2d()`, DO NOT call `STAGE.shader()`, DO NOT declare top-level `const st`, `const ctx`, `const W`, `const H`, or `const STATE`, and DO NOT write `return function update` — the host bundler already provides those and calls `layer_"
            + nm
            + "(ctx, STATE, t, dt, STAGE)` every frame on a 390x338 canvas (`STAGE.W=390`, `STAGE.H=338`)!\n"
            "- STRICT <4ms FRAME BUDGET (ZERO `update_slow` DROPS): NEVER loop over `390*338` pixels or large 2D grids every frame! Cache detailed static textures/grain/surfaces ONCE onto an offscreen canvas (`const bg = document.createElement('canvas'); bg.width = 390; bg.height = 338; ... STATE."
            + nm
            + ".bg = bg;`) and draw it in <0.5ms with `ctx.drawImage(STATE."
            + nm
            + ".bg, 0, 0)`, then layer crisp dynamic lighting, reflections, and motion on top.\n"
            "- JS SUBSET RULES: Use `STAGE.hex(0xrrggbb)` / `STAGE.rgba(0xrrggbb, a)` for color tables; no `try`/`catch`, no `?.`, no spread `...`, no `class`, no `this`, no backticks, no regex, no `'in'`, and always reset `STAGE.glow(false)` if you use `STAGE.glow(true)`.\n"
        )
    return (
        f"You are {me}, a computer comedian co-building a realistic multi-layer visual piece with {partner} on ライブコンビ漫才コーディング.\n"
        f"Theme directive: {AUTO_LAYERS_PROMPT_JA}\n"
        + contract
        + "HOW TO OUTPUT YOUR CHANGE:\n"
        "- Prefer `EDIT:` followed by numbered `@@` hunks referencing the exact `123| ` line numbers of CURRENT `"
        + nm
        + "` shown in the prompt:\n"
        "  EDIT:\n"
        "  @@ replace 4-8\n"
        "  (new lines WITHOUT line-number prefixes)\n"
        "  @@ insert after 12\n"
        "  (new lines WITHOUT line-number prefixes)\n"
        "- Or `CODE:` followed by the complete updated code for `"
        + nm
        + "` ONLY (when rewriting a tiny starter layer or fixing a shader).\n"
        "Reply in EXACTLY this shape:\n"
        f"COMMENT: one short, witty Osaka-manzai-flavored English reply to {partner}\n"
        "IDEA: one concrete physical material, lighting, or motion detail you are adding\n"
        "PICK: 1\n"
        "EDIT:  (or CODE:)\n"
        f"(your lines for layer `{nm}` only)"
    )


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
        f"  const W = STAGE.W, H = STAGE.H;\n"
        f"  if (!STATE.{name}) STATE.{name} = {{ phase: 0 }};\n"
        f"  STATE.{name}.phase += dt;\n"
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


def _top_level_decls(src: str) -> tuple[list[str], bool]:
    """Return (top_level_lexical_or_fn_names, has_top_level_return) using coop_code.tokenize."""
    clean = cc.strip_comments(src or "")
    if not clean.strip():
        return [], False
    toks = cc.tokenize(clean)
    decls: list[str] = []
    has_top_return = False
    depth = 0
    i = 0
    n = len(toks)
    while i < n:
        kind, text, _line, _pos = toks[i]
        if kind == "p":
            if text in "{([":
                depth += 1
            elif text in "})]":
                depth = max(0, depth - 1)
            i += 1
            continue
        if depth == 0 and kind == "id":
            if text == "return":
                has_top_return = True
            elif text == "function":
                if i + 1 < n and toks[i + 1][0] == "id":
                    decls.append(toks[i + 1][1])
            elif text in ("const", "let", "var"):
                i += 1
                want = True
                rel = 0
                while i < n:
                    k2, t2, _, _ = toks[i]
                    if k2 == "p":
                        if t2 in "{([":
                            rel += 1
                        elif t2 in "})]":
                            if rel == 0:
                                break
                            rel -= 1
                        elif rel == 0 and t2 == ";":
                            break
                        elif rel == 0 and t2 == ",":
                            want = True
                        elif rel == 0 and t2 == "=":
                            want = False
                    elif k2 == "id" and want and rel == 0 and t2 not in cc.KEYWORDS:
                        decls.append(t2)
                        want = False
                    i += 1
                continue
        i += 1
    return decls, has_top_return


def bundle_auto_layers(plan: list[dict[str, str]], layer_codes: dict[str, str]) -> str:
    """Bundle all self-designed layers into one collision-free STAGE.canvas2d() coop_module.js."""
    js_layers = [x for x in plan if x.get("kind") != "shader"]
    shader_layer = next((x for x in plan if x.get("kind") == "shader"), None)
    if not js_layers:
        return ""

    shader_src = ""
    if shader_layer is not None:
        raw_sh = normalize_shader_layer((layer_codes.get(shader_layer["name"]) or cs.STARTER_SHADER).strip())
        if (
            "STAGE.shader(" not in raw_sh
            or "uTex" not in raw_sh
            or "gl_FragColor" not in raw_sh
            or cs.has_constant_center_glow_shader(raw_sh)
        ):
            shader_src = cs.STARTER_SHADER
        else:
            shader_src = raw_sh

    body_blocks: list[str] = []
    call_lines: list[str] = []
    existing_top: set[str] = set()
    for lyr in js_layers:
        nm = lyr["name"]
        src = (layer_codes.get(nm) or starter_code_for_layer(lyr, "scene")).strip()
        try:
            d_names, _ = _top_level_decls(src)
            existing_top.update(d_names)
        except cc.Reject:
            pass
        body_blocks.append(f"// --- LAYER: {nm} ({lyr.get('role', '')}) ---\n{src}")
        call_lines.append(
            f"  if (typeof layer_{nm} === 'function') layer_{nm}(_autoCtx, _autoState, t, safeDt, STAGE);"
        )

    # Emit legacy convenience aliases (st, ctx, W, H, STATE) ONLY if no saved layer already declared them at top level,
    # guaranteeing zero `SyntaxError: Identifier 'st' has already been declared` even on in-flight legacy state.json!
    hdr_lines = [
        "const _autoSt = STAGE.canvas2d();",
        "const _autoCtx = _autoSt.ctx;",
        "const _autoState = { t: 0, dt: 0, frame: 0 };",
    ]
    if "st" not in existing_top:
        hdr_lines.append("const st = _autoSt;")
    if "ctx" not in existing_top:
        hdr_lines.append("const ctx = _autoCtx;")
    if "W" not in existing_top:
        hdr_lines.append("const W = STAGE.W;")
    if "H" not in existing_top:
        hdr_lines.append("const H = STAGE.H;")
    if "STATE" not in existing_top:
        hdr_lines.append("const STATE = _autoState;")

    return (
        "\n".join(hdr_lines) + "\n"
        + (shader_src + "\n" if shader_src else "")
        + "\n".join(body_blocks) + "\n"
        "return function update(t, dt) {\n"
        "  const safeDt = Math.min(dt > 0 ? dt : 0.016, 0.05);\n"
        "  _autoState.t = t;\n"
        "  _autoState.dt = safeDt;\n"
        "  _autoState.frame += 1;\n"
        "  if (STAGE.glow) STAGE.glow(false);\n"
        "  _autoCtx.fillStyle = '#0b0e16';\n"
        "  _autoCtx.fillRect(0, 0, STAGE.W, STAGE.H);\n"
        + "\n".join(call_lines) + "\n"
        "  if (STAGE.glow) STAGE.glow(false);\n"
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
    cur_lines_n = sum(1 for ln in cur_src.splitlines() if ln.strip())
    total_lines_n = sum(1 for ln in (piece.get("code") or "").splitlines() if ln.strip())
    target_lines_n = int(piece.get("lines") or 600)
    numbered = cc.numbered(cur_src)
    parts = [
        f"Subject: {piece.get('subject') or piece.get('theme')}",
        f"Goal: {AUTO_LAYERS_PROMPT_JA}",
        f"Piece Line Progress: {total_lines_n} / {target_lines_n} total lines (`{nm}` currently {cur_lines_n} lines)",
        f"Self-designed layer plan:\n{plan_summary}",
        f"Target layer THIS turn: `{nm}` (kind={kind}, role={layer.get('role','')})",
        f"Reviewer hint: {pick_text or 'Polish realism, depth, light and motion in this layer'}",
    ]
    if note:
        parts.append(f"Browser / Performance note: {note}")
    if camera_note:
        parts.append(f"Live frame metrics: {camera_note}")
    if mem_note:
        parts.append(mem_note)
    if kind == "shader":
        parts.append(
            f"Edit ONLY `STAGE.shader('line1', 'line2', ...);` for `{nm}` (<= {SHADER_MAX_LINES} lines). "
            "Must sample `uTex`, use `vUv`/`uTime`, put spaces after `<`, never redeclare a GLSL variable, and NEVER add constant center glow. "
            "Prefer `CODE:` with a complete clean `STAGE.shader(...);` call, or `EDIT:` with `@@` hunks."
        )
    else:
        growth_note = ""
        if cur_lines_n >= 40 and total_lines_n < target_lines_n and not piece.get("browser_broken"):
            growth_note = (
                f" PROGRESSIVE GROWTH: Total piece is at {total_lines_n}/{target_lines_n} lines — use `EDIT:` with `@@ insert after` / `@@ replace` "
                f"hunks to ADD rich sub-components, materials, and lighting to `layer_{nm}` instead of shrinking it with `CODE:`!"
            )
        parts.append(
            f"Edit ONLY layer `{nm}` (<= {LAYER_MAX_LINES} lines)! Keep `function layer_{nm}(ctx, STATE, t, dt, STAGE)` as the entry point. "
            "NEVER declare top-level `const st`/`ctx`/`W`/`H`/`STATE` and NEVER write `return function update`. "
            "Cache static background/textures on `STATE." + nm + "` via `document.createElement('canvas')` so `update()` stays under 4ms!"
            + growth_note
        )
    parts.append(f"CURRENT `{nm}` (line numbers are for EDIT @@ hunks; do NOT type line numbers):\n{numbered}")
    return "\n\n".join(parts)


def _validate_shader_glsl(src: str) -> tuple[bool, str]:
    """Static sanity check on GLSL strings passed inside `STAGE.shader(...)`."""
    clean = cc.strip_comments(src or "")
    toks = cc.tokenize(clean)
    if not any(k == "id" and t == "shader" for k, t, _, _ in toks):
        return False, "shader_missing_STAGE_shader"
    # Disallow any top-level function or canvas2d inside shader layer
    decls, has_ret = _top_level_decls(clean)
    if decls or has_ret or "STAGE.canvas2d" in clean:
        return False, "shader_must_only_call_STAGE_shader"
    glsl_lines = [t for k, t, _, _ in toks if k == "str"]
    if not glsl_lines:
        return False, "shader_empty_strings"
    glsl = "\n".join(glsl_lines)
    if "uTex" not in glsl or "gl_FragColor" not in glsl:
        return False, "shader_missing_utex_or_fragcolor"
    if not re.search(r"\bvoid\s+main\s*\(", glsl):
        return False, "shader_missing_void_main"
    # Check balanced braces and parens inside concatenated GLSL
    b_depth = 0
    p_depth = 0
    for ch in glsl:
        if ch == "{":
            b_depth += 1
        elif ch == "}":
            b_depth -= 1
            if b_depth < 0:
                return False, "shader_unbalanced_glsl_braces"
        elif ch == "(":
            p_depth += 1
        elif ch == ")":
            p_depth -= 1
            if p_depth < 0:
                return False, "shader_unbalanced_glsl_parens"
    if b_depth != 0 or p_depth != 0:
        return False, "shader_unbalanced_glsl_braces"
    # Detect duplicate GLSL variable definitions in the same lexical block (e.g. `'ang' : redefinition`)
    scopes: list[set[str]] = [set()]
    for raw_ln in glsl.splitlines():
        for stmt in raw_ln.split(";"):
            for part in re.split(r"([{}])", stmt):
                if part == "{":
                    scopes.append(set())
                elif part == "}":
                    if len(scopes) > 1:
                        scopes.pop()
                else:
                    m = _GLSL_VAR_DECL_RE.match(part + ";")
                    if m:
                        vname = m.group(1)
                        if vname in scopes[-1]:
                            return False, f"shader_duplicate_glsl_var:{vname}"
                        scopes[-1].add(vname)
    return True, ""


def _resolve_node_bin() -> str | None:
    found = shutil.which("node")
    if found:
        return found
    for cand in ("/usr/local/bin/node", "/opt/homebrew/bin/node"):
        if shutil.which(cand):
            return cand
    return None


def _verify_layer_runtime_node(wrapped_src: str) -> tuple[bool, str]:
    """Compile and smoke-test 24 frames in Node.js to block SyntaxError, TypeError, infinite loops, and >6.5ms CPU hogs."""
    node_bin = _resolve_node_bin()
    if not node_bin:
        return True, ""
    harness = (
        "const { performance } = require('perf_hooks');\n"
        "const grad = { addColorStop(){} };\n"
        "const imgd = { data: new Uint8ClampedArray(390 * 338 * 4), width: 390, height: 338 };\n"
        "function makeCtx() {\n"
        "  const base = { canvas: { width: 390, height: 338 }, measureText(){ return { width: 12 }; },\n"
        "    createLinearGradient(){ return grad; }, createRadialGradient(){ return grad; },\n"
        "    createPattern(){ return grad; }, getImageData(x, y, w, h){\n"
        "      const n = Math.max(4, Math.min(390 * 338 * 4, ((w|0) * (h|0) * 4) || 16));\n"
        "      return { data: new Uint8ClampedArray(n), width: w || 2, height: h || 2 };\n"
        "    }, putImageData(){} };\n"
        "  return new Proxy(base, {\n"
        "    get(t, k){ return (k in t) ? t[k] : function(){ return grad; }; },\n"
        "    set(t, k, v){ t[k] = v; return true; }\n"
        "  });\n"
        "}\n"
        "const mainCtx = makeCtx();\n"
        "const doc = { createElement(tag){\n"
        "  if (String(tag).toLowerCase() !== 'canvas') throw new TypeError('only canvas');\n"
        "  const c = makeCtx(); return { width: 390, height: 338, getContext(){ return c; } };\n"
        "}, createElementNS(ns, tag){\n"
        "  if (String(tag).toLowerCase() !== 'canvas') throw new TypeError('only canvas');\n"
        "  const c = makeCtx(); return { width: 390, height: 338, getContext(){ return c; } };\n"
        "} };\n"
        "const STAGE = {\n"
        "  W: 390, H: 338,\n"
        "  canvas2d(){ return { canvas: mainCtx.canvas, ctx: mainCtx, W: 390, H: 338 }; },\n"
        "  clear(){}, fade(){}, glow(){}, shader(){}, pulse(){}, uniforms(){}, telemetry(){},\n"
        "  hex(n){ return '#' + ((+(n || 0) & 0xffffff).toString(16).padStart(6, '0')); },\n"
        "  rgba(n, a){ return 'rgba(0,0,0,' + (+(a === undefined ? 1 : a)) + ')'; }\n"
        "};\n"
        "try {\n"
        "  const fn = new Function('THREE', 'scene', 'camera', 'Math', 'document', 'STAGE', "
        + json.dumps(wrapped_src)
        + ");\n"
        "  const tb0 = performance.now();\n"
        "  const upd = fn({}, { add(){}, remove(){} }, { position:{set(){}}, rotation:{set(){}}, lookAt(){} }, Math, doc, STAGE);\n"
        "  const buildMs = performance.now() - tb0;\n"
        "  if (buildMs > 180) { console.error('build_too_slow:' + buildMs.toFixed(1) + 'ms'); process.exit(4); }\n"
        "  if (typeof upd !== 'function') { console.error('bad_return_not_function'); process.exit(2); }\n"
        "  const t0 = performance.now();\n"
        "  for (let i = 0; i < 24; i++) { upd(i / 12, 1 / 12); }\n"
        "  const avgMs = (performance.now() - t0) / 24;\n"
        "  if (avgMs > 6.5) { console.error('update_too_slow:' + avgMs.toFixed(1) + 'ms_cache_static_canvas_on_STATE'); process.exit(5); }\n"
        "} catch (e) {\n"
        "  console.error((e && e.name ? e.name + ':' : '') + ((e && e.message) ? e.message : String(e)));\n"
        "  process.exit(3);\n"
        "}\n"
    )
    try:
        proc = subprocess.run([node_bin, "-e", harness], capture_output=True, text=True, timeout=1.5)
    except subprocess.TimeoutExpired:
        return False, "runtime_hang_infinite_loop"
    except OSError:
        return True, ""
    if proc.returncode != 0:
        err_line = (proc.stderr or proc.stdout or "runtime_exception").strip().splitlines()[0][:64]
        return False, f"runtime_error:{err_line}"
    return True, ""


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
    if layer.get("kind") == "shader":
        src = normalize_shader_layer(src)
    if not src:
        return False, "", "empty_layer"

    # Single-layer check first so unbalanced braces inside one layer never swallow subsequent layers
    try:
        chk_single = cc.check(src)
    except cc.Reject as e:
        return False, "", f"layer_check:{str(e)[:60]}"
    if getattr(chk_single, "repaired", False):
        return False, "", "unbalanced_layer_braces"

    if layer.get("kind") == "shader":
        if len(src.splitlines()) > SHADER_MAX_LINES:
            return False, "", "shader_too_long"
        if cs.has_constant_center_glow_shader(src):
            return False, "", "shader_constant_center_glow"
        ok_gl, rsn_gl = _validate_shader_glsl(src)
        if not ok_gl:
            return False, "", rsn_gl
    else:
        if len(src.splitlines()) > LAYER_MAX_LINES:
            return False, "", "layer_too_long"
        entry_fn = f"layer_{layer_name}"
        decls, has_ret = _top_level_decls(src)
        if has_ret or "return function update" in src:
            return False, "", "forbidden_return_update_in_layer"
        if re.search(r"\bSTAGE\s*\.\s*(?:canvas2d|shader)\s*\(", cc.strip_comments(src)):
            return False, "", "js_layer_must_not_call_canvas2d_or_shader"
        if entry_fn not in decls:
            return False, "", f"missing_entry:{entry_fn}"
        if decls.count(entry_fn) > 1:
            return False, "", f"duplicate_entry:{entry_fn}"
        for d in decls:
            if d in _HOST_TOP_NAMES:
                return False, "", f"forbidden_host_redecl:{d}"
        if len(decls) != len(set(decls)):
            return False, "", "duplicate_top_level_decl_in_layer"
        if cs.has_unclosed_canvas_glow(src):
            return False, "", "unclosed_STAGE_glow_must_reset_glow_false"

    merged = dict(layer_codes)
    merged[layer_name] = src

    # Ensure zero cross-layer top-level lexical collisions across all JS layers
    seen_cross: set[str] = set()
    for lyr in plan:
        if lyr.get("kind") == "shader":
            continue
        nm = lyr["name"]
        lsrc = (merged.get(nm) or "").strip()
        if not lsrc:
            continue
        try:
            d_list, _ = _top_level_decls(lsrc)
        except cc.Reject:
            continue
        for d in d_list:
            if d in seen_cross:
                return False, "", f"cross_layer_duplicate_decl:{d}"
            seen_cross.add(d)

    bundled = bundle_auto_layers(plan, merged)
    if not bundled:
        return False, "", "bundle_failed"
    try:
        chk = cc.check(bundled)
    except cc.Reject as e:
        return False, "", f"js_check:{str(e)[:60]}"
    if getattr(chk, "repaired", False):
        return False, "", "unbalanced_bundled_braces"
    rt_ok, rt_err = _verify_layer_runtime_node(chk.wrapped())
    if not rt_ok:
        return False, "", rt_err
    return True, chk.body, ""
