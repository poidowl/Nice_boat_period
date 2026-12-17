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
_BUILTIN_GLSL_DECLS: tuple[tuple[str, str], ...] = (
    ("vUv", "varying vec2 vUv;"),
    ("uTime", "uniform float uTime;"),
    ("uDt", "uniform float uDt;"),
    ("uRes", "uniform vec2 uRes;"),
    ("uTex", "uniform sampler2D uTex;"),
    ("uPulse", "uniform vec4 uPulse;"),
    ("uData", "uniform vec4 uData;"),
)
_GLSL_TYPES = {
    "void", "bool", "int", "uint", "float",
    "vec2", "vec3", "vec4", "bvec2", "bvec3", "bvec4",
    "ivec2", "ivec3", "ivec4", "uvec2", "uvec3", "uvec4",
    "mat2", "mat3", "mat4", "mat2x2", "mat2x3", "mat2x4",
    "mat3x2", "mat3x3", "mat3x4", "mat4x2", "mat4x3", "mat4x4",
    "sampler2D", "samplerCube",
}
_GLSL_QUALIFIERS = {
    "const", "attribute", "uniform", "varying", "in", "out", "inout",
    "highp", "mediump", "lowp", "precision", "invariant", "flat", "smooth", "centroid",
}
_GLSL_KEYWORDS_AND_BUILTINS = (
    _GLSL_TYPES
    | _GLSL_QUALIFIERS
    | {
        "if", "else", "for", "while", "do", "break", "continue", "return", "discard",
        "struct", "true", "false",
        "gl_FragColor", "gl_FragCoord", "gl_FrontFacing", "gl_PointCoord", "gl_FragData",
        "radians", "degrees", "sin", "cos", "tan", "asin", "acos", "atan",
        "sinh", "cosh", "tanh", "asinh", "acosh", "atanh",
        "pow", "exp", "log", "exp2", "log2", "sqrt", "inversesqrt",
        "abs", "sign", "floor", "trunc", "round", "roundEven", "ceil", "fract",
        "mod", "modf", "min", "max", "clamp", "mix", "step", "smoothstep",
        "isnan", "isinf", "length", "distance", "dot", "cross", "normalize",
        "faceforward", "reflect", "refract", "matrixCompMult", "outerProduct",
        "transpose", "determinant", "inverse",
        "lessThan", "lessThanEqual", "greaterThan", "greaterThanEqual",
        "equal", "notEqual", "any", "all", "not",
        "texture2D", "texture2DProj", "texture2DLod", "texture2DProjLod",
        "textureCube", "textureCubeLod", "texture", "texelFetch",
        "dFdx", "dFdy", "fwidth",
    }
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


def _strip_glsl_comments(glsl: str) -> str:
    s = re.sub(r"/\*[\s\S]*?\*/", " ", glsl or "")
    s = re.sub(r"//[^\n]*", "", s)
    return s


def _inject_missing_builtin_glsl_decls(glsl_lines: list[str]) -> tuple[list[str], bool]:
    """Auto-prepend missing host WebGL uniforms/varying (`uRes`, `uDt`, `uTime`, `vUv`, `uTex`, `uPulse`, `uData`)."""
    joined = _strip_glsl_comments("\n".join(glsl_lines))
    missing: list[str] = []
    for ident, decl_stmt in _BUILTIN_GLSL_DECLS:
        if not re.search(rf"\b{ident}\b", joined):
            continue
        if re.search(rf"\b(?:uniform|varying)\b[^;]*\b{ident}\b", joined):
            continue
        missing.append(decl_stmt)
    if not missing:
        return glsl_lines, False
    # Insert right after any leading `#...` preprocessor or `precision ...;` lines
    ins_at = 0
    for idx, ln in enumerate(glsl_lines):
        st = ln.strip()
        if not st or st.startswith("#") or st.startswith("precision "):
            ins_at = idx + 1
        else:
            break
    return glsl_lines[:ins_at] + missing + glsl_lines[ins_at:], True


def normalize_shader_layer(src: str) -> str:
    """Wrap raw GLSL into `STAGE.shader(...)` AND auto-inject missing built-in uniform/varying declarations."""
    s = (src or "").strip()
    if not s:
        return s
    if "STAGE.shader" not in s:
        if "gl_FragColor" not in s or not re.search(r"\bvoid\s+main\s*\(", s):
            return s
        clean = cc.strip_comments(s)
        raw_glsl_lines: list[str] = []
        for raw in clean.splitlines():
            ln = raw.strip()
            if not ln:
                continue
            ln = re.sub(r"<(?=[A-Za-z_])", "< ", ln)
            ln = ln.replace("\\", "").replace("'", "")
            raw_glsl_lines.append(ln)
        if not raw_glsl_lines:
            return s
        healed_lines, _ = _inject_missing_builtin_glsl_decls(raw_glsl_lines)
        return "STAGE.shader(\n" + ",\n".join(f"  '{ln}'" for ln in healed_lines) + "\n);"

    # Already has STAGE.shader(...): inspect GLSL string literals and auto-heal missing built-in declarations
    try:
        clean = cc.strip_comments(s)
        toks = cc.tokenize(clean)
        decls, has_ret = _top_level_decls(clean)
    except cc.Reject:
        return s
    if decls or has_ret or "STAGE.canvas2d" in clean:
        return s
    str_lines = [t for k, t, _, _ in toks if k == "str"]
    if not str_lines:
        return s
    healed, changed = _inject_missing_builtin_glsl_decls(str_lines)
    if not changed:
        return s
    safe_lines: list[str] = []
    for ln in healed:
        ln_clean = re.sub(r"<(?=[A-Za-z_])", "< ", ln).replace("\\", "").replace("'", "")
        safe_lines.append(f"  '{ln_clean}'")
    return "STAGE.shader(\n" + ",\n".join(safe_lines) + "\n);"


def design_system(coder_name: str, rev_name: str) -> str:
    return (
        f"You are {coder_name} designing a real-time 390x338 Canvas2D (+ optional WebGL shader) art piece with {rev_name}.\n"
        f"Theme prompt: {AUTO_LAYERS_PROMPT_JA}\n"
        "Respond with ONLY a single JSON object (no prose outside JSON) describing:\n"
        '{\n'
        '  "subject": "one concrete, visually magnetic close-up hero subject with lively physical motion (NOT in the AVOID list)",\n'
        '  "layers": [\n'
        '    {"name": "logic", "role": "what physical cycle, climax event and motion state this layer computes", "owner": "Mac", "kind": "js"},\n'
        '    {"name": "visual", "role": "oversized 35-60% hero silhouette, multi-plane stage, materials and specular light", "owner": "Mac", "kind": "js"},\n'
        '    {"name": "shader", "role": "GPU post-process light/material", "owner": "PC", "kind": "shader"}\n'
        '  ]\n'
        '}\n'
        "Rules:\n"
        "- Choose 2 to 4 layers (at least one kind='js' layer, at most one kind='shader' layer).\n"
        "- Layer names must be short lowercase ASCII identifiers (letters/digits/underscore).\n"
        "- 3-SECOND COLD-VIEWER HOOK: Pick a close-up, unmistakable hero mechanism, creature, craft, or physical phenomenon that fills 35-60% of the frame and has a clear 4-6s periodic action climax (e.g. escapement snap, espresso extraction burst, glassblowing gather, steam locomotive piston stroke, bioluminescent jellyfish pulse) — NEVER distant tiny specks in dark space!\n"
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
            "- 3-SECOND COLD-VIEWER COMPOSITION & PULSE SYNC: Frame an unmistakable, oversized HERO focal subject filling 35-60% of the 390x338 canvas with 3 clear depth planes (grounded stage/backdrop, rich hero structure/materials, dynamic foreground motion) and a visible 4-6s periodic action/climax cycle — edge-trigger `STAGE.pulse(x, y, power)` ONCE per 4-6s climax impact (never every frame!) so the live manzai duo's Tsukkomi slap locks onto your shockwave!\n"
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


_LOGIC_ONLY_LAYER_NAMES = frozenset({"logic", "physics", "sim", "simulation", "state", "data", "math"})
_PREVIEW_PALETTES: tuple[tuple[str, str, str, str], ...] = (
    ("0x162238", "0x243654", "0xff7a45", "0x48f0c8"),
    ("0x1b2832", "0x2b3f4e", "0xf4b942", "0x67d5f8"),
    ("0x231b2e", "0x372a47", "0xff6b8b", "0xffd166"),
    ("0x162925", "0x23403a", "0xf29e4c", "0x8ce99a"),
    ("0x241d18", "0x3a2e25", "0xe8a85a", "0x7cc6fe"),
    ("0x1a2230", "0x2c394f", "0x56cfe1", "0xff9f1c"),
)


def _subject_preview_palette(subject: str) -> tuple[str, str, str, str]:
    h = 2166136261
    for b in (subject or "stage").encode("utf-8", "ignore"):
        h = ((h ^ b) * 16777619) & 0xFFFFFFFF
    return _PREVIEW_PALETTES[h % len(_PREVIEW_PALETTES)]


def starter_code_for_layer(
    layer: dict[str, str],
    subject: str,
    *,
    draw_preview: bool | None = None,
) -> str:
    name = layer["name"]
    role = layer.get("role") or name
    if layer.get("kind") == "shader":
        return cs.STARTER_SHADER
    clean_subj = re.sub(r"[^\x20-\x7e]+", " ", (subject or "scene")).replace("*/", " ").strip()[:64]
    show_underpaint = (name not in _LOGIC_ONLY_LAYER_NAMES) if draw_preview is None else bool(draw_preview)
    if not show_underpaint:
        return (
            f"// Layer: {name} ({role}) | Subject: {clean_subj}\n"
            f"function layer_{name}(ctx, STATE, t, dt, STAGE) {{\n"
            f"  const W = STAGE.W, H = STAGE.H;\n"
            f"  if (!STATE.{name}) STATE.{name} = {{ phase: 0, pulse: 0 }};\n"
            f"  STATE.{name}.phase += dt;\n"
            f"  STATE.{name}.pulse = 0.5 + 0.5 * Math.sin(t * 1.6);\n"
            f"}}\n"
        )
    sky_c, flr_c, hero_c, acc_c = _subject_preview_palette(subject)
    return (
        f"// Layer: {name} ({role}) | Subject: {clean_subj}\n"
        f"function layer_{name}(ctx, STATE, t, dt, STAGE) {{\n"
        f"  const W = STAGE.W, H = STAGE.H, cyc = (t % 4.5) / 4.5;\n"
        f"  if (!STATE.{name}) STATE.{name} = {{ phase: 0, lastPop: -1 }};\n"
        f"  STATE.{name}.phase += dt;\n"
        f"  const hop = cyc > 0.68 ? Math.sin(((cyc - 0.68) / 0.32) * Math.PI) : 0;\n"
        f"  const cx = W * 0.5 + Math.sin(t * 1.4) * 28, hy = 236 - hop * 54, sq = 1 + (0.2 - hop * 0.3) * Math.sin(t * 3.2);\n"
        f"  const popIdx = Math.floor(t / 4.5);\n"
        f"  if (cyc > 0.68 && STATE.{name}.lastPop !== popIdx) {{ STATE.{name}.lastPop = popIdx; if (STAGE.pulse) STAGE.pulse(cx, 242, 1.08); }}\n"
        f"  ctx.fillStyle = STAGE.hex({sky_c}); ctx.fillRect(0, 0, W, 242);\n"
        f"  ctx.fillStyle = STAGE.hex({flr_c}); ctx.fillRect(0, 242, W, H - 242);\n"
        f"  ctx.fillStyle = STAGE.rgba(0x050811, 0.42); ctx.beginPath(); ctx.ellipse(cx, 248, 72 * sq, 14, 0, 0, Math.PI * 2); ctx.fill();\n"
        f"  ctx.fillStyle = STAGE.hex({hero_c}); ctx.beginPath(); ctx.ellipse(cx, hy - 56 / sq, 68 * sq, 58 / sq, 0, 0, Math.PI * 2); ctx.fill();\n"
        f"  ctx.strokeStyle = STAGE.hex({acc_c}); ctx.lineWidth = 3; ctx.beginPath(); ctx.arc(cx, hy - 56 / sq, 82 + hop * 26, 0.2 + t * 0.9, 2.3 + t * 0.9); ctx.stroke();\n"
        f"  ctx.beginPath(); ctx.arc(cx, hy - 56 / sq, 82 + hop * 26, 3.3 + t * 0.9, 5.4 + t * 0.9); ctx.stroke();\n"
        f"}}\n"
    )


def init_layer_codes(plan: list[dict[str, str]], subject: str) -> dict[str, str]:
    js_layers = [lyr for lyr in plan if lyr.get("kind") != "shader"]
    preview_nm = ""
    if js_layers:
        vis_cand = next((lyr["name"] for lyr in js_layers if lyr["name"] not in _LOGIC_ONLY_LAYER_NAMES), "")
        preview_nm = vis_cand or js_layers[-1]["name"]
    return {
        layer["name"]: starter_code_for_layer(
            layer,
            subject,
            draw_preview=(layer["name"] == preview_nm) if layer.get("kind") != "shader" else False,
        )
        for layer in plan
    }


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
    ok_ids, rsn_ids = _check_undeclared_glsl_identifiers(glsl)
    if not ok_ids:
        return False, rsn_ids
    return True, ""


def _split_top_level_commas(s: str) -> list[str]:
    parts: list[str] = []
    cur: list[str] = []
    depth = 0
    for ch in s:
        if ch in "([":
            depth += 1
            cur.append(ch)
        elif ch in ")]":
            depth = max(0, depth - 1)
            cur.append(ch)
        elif ch == "," and depth == 0:
            parts.append("".join(cur))
            cur = []
        else:
            cur.append(ch)
    if cur:
        parts.append("".join(cur))
    return parts


def _check_undeclared_glsl_identifiers(glsl: str) -> tuple[bool, str]:
    """Static GLSL undeclared-identifier detector (blocks e.g. `'uRes' / 'lum' : undeclared identifier` before Chrome)."""
    no_comments = _strip_glsl_comments(glsl)
    declared: set[str] = set()
    user_types: set[str] = set()
    body_lines: list[str] = []

    for raw_ln in no_comments.splitlines():
        st = raw_ln.strip()
        if not st:
            continue
        if st.startswith("#"):
            m_def = re.match(r"^#\s*define\s+([A-Za-z_][A-Za-z0-9_]*)", st)
            if m_def:
                declared.add(m_def.group(1))
            continue
        body_lines.append(raw_ln)

    code = "\n".join(body_lines)
    # 1. Register struct type names: `struct Foo { ... }`
    for m_st in re.finditer(r"\bstruct\s+([A-Za-z_][A-Za-z0-9_]*)\s*\{", code):
        user_types.add(m_st.group(1))
        declared.add(m_st.group(1))

    all_types = _GLSL_TYPES | user_types
    type_alt = "|".join(sorted((re.escape(t) for t in all_types), key=len, reverse=True))
    qual_pat = r"(?:(?:const|attribute|uniform|varying|in|out|inout|highp|mediump|lowp|flat|smooth|centroid)\s+)*"

    # 2. Register function names and parameter names: `<type> fnName(<params>) {`
    fn_re = re.compile(rf"\b{qual_pat}(?:{type_alt})\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(([^)]*)\)\s*\{{")
    for m_fn in fn_re.finditer(code):
        declared.add(m_fn.group(1))
        params = m_fn.group(2).strip()
        if params and params != "void":
            for p_item in _split_top_level_commas(params):
                p_clean = re.sub(r"\[[^\]]*\]", "", p_item).strip()
                m_p = re.search(r"([A-Za-z_][A-Za-z0-9_]*)\s*$", p_clean)
                if m_p and m_p.group(1) not in all_types and m_p.group(1) not in _GLSL_QUALIFIERS:
                    declared.add(m_p.group(1))

    # 3. Register variable / uniform / varying / for-init declarations (including comma-separated lists)
    decl_re = re.compile(rf"(?:^|[;{{(])\s*{qual_pat}({type_alt})\s+([^;{{}}]+)")
    for m_dc in decl_re.finditer(code):
        rest = m_dc.group(2).strip()
        # Skip function headers like `void main()`
        if re.match(r"^[A-Za-z_][A-Za-z0-9_]*\s*\([^)]*\)\s*$", rest):
            continue
        for item in _split_top_level_commas(rest):
            lhs = item.split("=", 1)[0].strip()
            lhs = re.sub(r"\[[^\]]*\]", "", lhs).strip()
            m_id = re.match(r"^([A-Za-z_][A-Za-z0-9_]*)$", lhs)
            if m_id:
                declared.add(m_id.group(1))

    # 4. Scrub numeric literals (including scientific notation `1e-4`, hex `0x1f`, float `1.0f`) before identifier scan
    scrubbed = re.sub(r"\b0[xX][0-9a-fA-F]+\b", " 0 ", code)
    scrubbed = re.sub(r"(?:\b\d+\.?\d*|(?<!\w)\.\d+)(?:[eE][+-]?\d+)?[fF]?", " 0 ", scrubbed)

    allowed = _GLSL_KEYWORDS_AND_BUILTINS | declared
    for m_tok in re.finditer(r"(?<![A-Za-z0-9_])([A-Za-z_][A-Za-z0-9_]*)", scrubbed):
        ident = m_tok.group(1)
        if ident in allowed:
            continue
        # Ignore struct member / vector swizzle access (`col.rgb`, `hit.dist`) even with whitespace after `.`
        prefix = scrubbed[: m_tok.start()].rstrip()
        if prefix.endswith("."):
            continue
        return False, f"shader_undeclared_glsl_id:{ident}"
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
        "let meterOn = false, drawOps = 0, gradOps = 0, shadowOps = 0, imgDataOps = 0;\n"
        "const DRAW_CALLS = new Set(['fill','stroke','fillRect','strokeRect','drawImage','fillText','strokeText']);\n"
        "function makeCtx(isMain) {\n"
        "  const base = { canvas: { width: 390, height: 338 }, shadowBlur: 0, measureText(){ return { width: 12 }; },\n"
        "    createLinearGradient(){ if (isMain && meterOn) gradOps++; return grad; },\n"
        "    createRadialGradient(){ if (isMain && meterOn) gradOps++; return grad; },\n"
        "    createPattern(){ if (isMain && meterOn) gradOps++; return grad; },\n"
        "    getImageData(x, y, w, h){\n"
        "      if (isMain && meterOn) imgDataOps++;\n"
        "      const n = Math.max(4, Math.min(390 * 338 * 4, ((w|0) * (h|0) * 4) || 16));\n"
        "      return { data: new Uint8ClampedArray(n), width: w || 2, height: h || 2 };\n"
        "    }, putImageData(){ if (isMain && meterOn) imgDataOps++; } };\n"
        "  return new Proxy(base, {\n"
        "    get(t, k){\n"
        "      if (k in t) return t[k];\n"
        "      return function(){\n"
        "        if (isMain && meterOn && DRAW_CALLS.has(String(k))) {\n"
        "          drawOps++;\n"
        "          if ((+t.shadowBlur || 0) > 0) shadowOps++;\n"
        "        }\n"
        "        return grad;\n"
        "      };\n"
        "    },\n"
        "    set(t, k, v){ t[k] = v; return true; }\n"
        "  });\n"
        "}\n"
        "const mainCtx = makeCtx(true);\n"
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
        "  for (let i = 0; i < 24; i++) { meterOn = (i >= 2); upd(i / 12, 1 / 12); }\n"
        "  const avgMs = (performance.now() - t0) / 24;\n"
        "  if (avgMs > 6.5) { console.error('update_too_slow:' + avgMs.toFixed(1) + 'ms_cache_static_canvas_on_STATE'); process.exit(5); }\n"
        "  if (drawOps / 22 > 1100 || gradOps / 22 > 60 || shadowOps / 22 > 45 || imgDataOps / 22 > 12) {\n"
        "    console.error('canvas2d_heavy_per_frame_cache_static_bg_on_STATE'); process.exit(6);\n"
        "  }\n"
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
