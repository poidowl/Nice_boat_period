#!/usr/bin/env python3
"""共同制作の three.js コード（T-46 / P 12/5 17:37「モデルの出力 → NG のコマンドを弾いて転写 → 文心局が映す」）。

モデルが書くのは **関数の中身（本体）**。ホスト（assets/browser_src/index.html）がそれを
`build(THREE, scene, camera, Math)` として Chrome の中だけで動かす。動きが欲しければ本体の最後で
`return function update(t, dt) { ... };` を返す。Python / Rust / シェルでは一切動かさない（ここは字句を読むだけ）。

転写の検査（check）— 字句に分けてから見る（素朴な部分一致だけにはしない）:
- コメントは検査の前に取り除く（表示にも出さない）。
- 使える名前は許可リスト方式:
  * 外の名前は THREE / scene / camera / Math だけ。それ以外の自由な名前は全部、ラッパーの先頭で `let` 宣言して
    閉じ込める（ブラウザの window.* には絶対に届かない）。
  * `.` の後ろ（と オブジェクトの key）は許可リストの名前だけ。`THREE.` の後ろは許可した three.js の部品だけ。
  * `new` の後ろは `THREE.<許可した部品>` だけ。
- NG（どこに出ても弾く）: 文字を描くもの（fillText / TextGeometry / FontLoader / CSS2D/3D / document / innerHTML /
  Sprite / テクスチャ / 画像 / Loader 全部 / new Image / SVG / data:）、ネット・脱出・動的コード
  （fetch / XMLHttpRequest / WebSocket / import / window / globalThis / eval / Function / constructor / __proto__ /
  prototype / タイマー / requestAnimationFrame / storage / cookie / fromCharCode / atob ...）。
- 文字列リテラルは '#rrggbb'（色）だけ。テンプレートリテラル（`）、バックスラッシュ、正規表現、`a[b]` / `a['x']`
  （数字以外の [] アクセス）、`...`、`?.`、this / class / while / do / try / with / delete / async / await / yield は弾く。
- 括弧の対応、大きさ（MAX_BYTES）、行数も見る。
弾いたら共同制作では失敗（何も変えない、前の場面のまま）。

ページ側（index.html）はさらに: 凍結した THREE / Math の写しを渡す、try/catch、build 200ms・update 8ms×連続 30 フレームで
打ち切って最後に動いた版へ戻す。無限ループで固まったら、ヘルパーが絵の途切れを見つけて Chrome ごと作り直し、
最後に動いた版から始める（その版は二度と入れない）。
"""
from __future__ import annotations

import os
import re
from pathlib import Path

MAX_BYTES = 6000
MAX_LINES = 220
MAX_TOKENS = 5000
MODULE_REL = ("browser_src", "coop_module.js")
STATUS_REL = ("browser_src", "module_status.json")
HOST_PARAMS = ("THREE", "scene", "camera", "Math")

# ---- 許可リスト --------------------------------------------------------------------------------------
GEOMETRIES = ("BoxGeometry", "SphereGeometry", "PlaneGeometry", "CylinderGeometry", "ConeGeometry", "TorusGeometry",
              "TorusKnotGeometry", "CircleGeometry", "RingGeometry", "CapsuleGeometry", "IcosahedronGeometry",
              "DodecahedronGeometry", "OctahedronGeometry", "TetrahedronGeometry", "LatheGeometry", "TubeGeometry",
              "ExtrudeGeometry", "ShapeGeometry", "EdgesGeometry")
MATERIALS = ("MeshStandardMaterial", "MeshBasicMaterial", "MeshPhongMaterial", "MeshLambertMaterial",
             "MeshNormalMaterial", "MeshToonMaterial", "MeshPhysicalMaterial", "LineBasicMaterial")
LIGHTS = ("AmbientLight", "DirectionalLight", "PointLight", "SpotLight", "HemisphereLight")
THREE_MEMBERS = frozenset(GEOMETRIES + MATERIALS + LIGHTS + (
    "Mesh", "Group", "Object3D", "InstancedMesh", "Line", "Color", "Vector2", "Vector3", "Euler", "Quaternion",
    "Matrix4", "Shape", "Path", "CatmullRomCurve3", "QuadraticBezierCurve3", "CubicBezierCurve3", "LineCurve3",
    "Fog", "MathUtils", "DoubleSide", "FrontSide", "BackSide", "LineSegments", "Points", "PointsMaterial",
    "Spherical", "Box3"))
MATH_MEMBERS = frozenset(("sin", "cos", "tan", "asin", "acos", "atan", "atan2", "PI", "abs", "floor", "ceil", "round",
                          "min", "max", "sqrt", "pow", "random", "hypot", "sign", "exp", "log", "trunc", "E"))
PROPS = frozenset((
    # Object3D
    "position", "rotation", "scale", "quaternion", "x", "y", "z", "w", "set", "add", "remove", "clear", "copy", "clone",
    "lookAt", "children", "visible", "rotateX", "rotateY", "rotateZ", "translateX", "translateY", "translateZ",
    "traverse", "castShadow", "receiveShadow", "material", "geometry", "count", "setMatrixAt", "instanceMatrix",
    "needsUpdate", "updateMatrix", "matrix", "renderOrder", "frustumCulled",
    # math
    "setScalar", "setX", "setY", "setZ", "multiplyScalar", "addScalar", "addScaledVector", "normalize", "length",
    "lerp", "lerpVectors", "applyAxisAngle", "applyEuler", "setFromEuler", "setFromAxisAngle", "makeTranslation",
    "makeRotationY", "compose", "distanceTo", "sub", "multiply", "negate", "dot", "cross", "setLength", "angleTo",
    "degToRad", "radToDeg", "clamp", "randFloat", "randFloatSpread", "randInt", "mapLinear", "smoothstep",
    "damp", "pingpong", "euclideanModulo",
    # colour / material / light
    "color", "setHex", "setHSL", "setRGB", "offsetHSL", "lerpColors", "r", "g", "b", "emissive",
    "emissiveIntensity", "metalness", "roughness", "opacity", "transparent", "side", "wireframe", "flatShading",
    "shininess", "specular", "clearcoat", "intensity", "distance", "decay", "angle", "penumbra", "target",
    "groundColor", "depthWrite", "vertexColors", "linewidth",
    # camera (the host camera)
    "fov", "near", "far", "zoom", "updateProjectionMatrix",
    # shape / curve
    "moveTo", "lineTo", "quadraticCurveTo", "bezierCurveTo", "absarc", "getPoints", "getPoint", "holes", "depth",
    "bevelEnabled", "bevelThickness", "bevelSize", "bevelSegments", "steps", "curveSegments",
    # arrays / misc
    "push", "pop", "forEach", "dispose", "radius", "height", "width", "widthSegments", "heightSegments",
    "radialSegments", "tubularSegments", "segments", "detail", "thetaStart", "thetaLength", "phiStart", "phiLength",
    "radiusTop", "radiusBottom", "openEnded", "innerRadius", "outerRadius", "tube", "arc", "p", "q",
    # common three.js scene idioms
    "userData", "name", "up", "order", "matrixAutoUpdate", "getWorldPosition", "toneMapped", "fog",
    "attach", "removeFromParent", "getObjectByName", "applyQuaternion", "setFromAxisAngle", "slerp", "premultiply",
    "addVectors", "subVectors", "multiplyVectors", "divideScalar", "equals", "floor", "round", "ceil", "abs",
    "setColorAt", "instanceColor", "shadow", "mapSize", "isMesh", "isGroup",
    "map", "filter", "reduce", "some", "every", "indexOf", "includes", "slice", "splice", "fill", "reverse",
    "shift", "unshift", "find", "findIndex", "flat", "keys", "values", "entries",
))

ALLOWED_KEYWORDS = frozenset(("const", "let", "var", "function", "return", "if", "else", "for", "while", "of", "break",
                              "continue", "new", "true", "false", "null", "switch", "case", "default", "typeof"))
LITERAL_NAMES = frozenset(("undefined", "NaN", "Infinity"))
REJECT_KEYWORDS = frozenset(("this", "class", "extends", "super", "import", "export", "with", "delete", "yield",
                             "async", "await", "try", "catch", "finally", "throw", "do", "in",
                             "instanceof", "void", "debugger", "enum", "implements", "interface", "package",
                             "private", "protected", "public", "static", "arguments", "eval", "let_", "of_"))

# NG の名前（どこに出ても。理由を分かりやすく出すため、許可リストより先に見る）
NG_TEXT = frozenset(("fillText", "strokeText", "measureText", "getContext", "TextGeometry", "FontLoader", "Font",
                     "TTFLoader", "CSS2DRenderer", "CSS3DRenderer", "CSS2DObject", "CSS3DObject", "CSS3DSprite",
                     "document", "createElement", "createElementNS", "innerHTML", "outerHTML", "textContent",
                     "innerText", "outerText", "insertAdjacentHTML", "insertAdjacentText", "insertAdjacentElement",
                     "Sprite", "SpriteMaterial", "CanvasTexture", "Texture", "DataTexture", "VideoTexture",
                     "CompressedTexture", "CubeTexture", "DepthTexture", "FramebufferTexture", "TextureLoader",
                     "ImageLoader", "ImageBitmapLoader", "FileLoader", "ObjectLoader", "CubeTextureLoader",
                     "DataTextureLoader", "Loader", "LoadingManager", "Image", "ImageBitmap", "SVGLoader",
                     "OffscreenCanvas", "HTMLCanvasElement", "canvas", "alphaMap", "envMap", "normalMap", "bumpMap", "ShaderMaterial",
                     "RawShaderMaterial", "onBeforeCompile", "fragmentShader", "vertexShader"))
NG_ESCAPE = frozenset(("fetch", "XMLHttpRequest", "WebSocket", "EventSource", "import", "importScripts",
                       "navigator", "location", "window", "globalThis", "self", "top", "parent", "frames",
                       "postMessage", "Worker", "SharedWorker", "ServiceWorker", "eval", "Function", "constructor",
                       "__proto__", "prototype", "setTimeout", "setInterval", "setImmediate", "requestAnimationFrame",
                       "cancelAnimationFrame", "requestIdleCallback", "queueMicrotask", "localStorage",
                       "sessionStorage", "indexedDB", "cookie", "fromCharCode", "fromCodePoint", "atob", "btoa",
                       "unescape", "escape", "decodeURI", "decodeURIComponent", "encodeURI", "encodeURIComponent",
                       "String", "Object", "Reflect", "Proxy", "JSON", "Symbol", "Promise", "Array", "Date",
                       "performance", "console", "alert", "open", "opener", "close", "print", "call", "apply",
                       "bind", "toString", "valueOf", "defineProperty", "getPrototypeOf", "setPrototypeOf",
                       "__defineGetter__", "__defineSetter__", "__lookupGetter__", "addEventListener",
                       "dispatchEvent", "WebGLRenderer", "renderer", "Cache", "DefaultLoadingManager",
                       "WebAssembly", "Blob", "URL", "crypto", "caches", "chrome", "frameElement", "opener",
                       "parent", "ownerDocument", "defaultView", "domElement", "contentWindow", "contentDocument",
                       "srcdoc", "getRootNode", "parentNode", "parentElement",
                       "documentElement", "caller", "callee",
                       "__ix", "Number", "Error", "TypeError", "globalThis"))
NG_NAMES = NG_TEXT | NG_ESCAPE
_NG_PATTERNS = (re.compile(r"Loader$"), re.compile(r"Texture"), re.compile(r"^CSS\d?D?"), re.compile(r"^on[A-Z]"),
                re.compile(r"^__"), re.compile(r"Shader"), re.compile(r"(?i)^html"), re.compile(r"(?i)svg"))

PUNCT = ("===", "!==", ">>>=", "**=", "<<=", ">>=", ">>>", "...", "?.", "=>", "==", "!=", "<=", ">=", "&&", "||",
         "??", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "**", "<<", ">>",
         "{", "}", "(", ")", "[", "]", ";", ",", "<", ">", "+", "-", "*", "/", "%", "&", "|", "^", "!", "~", "?",
         ":", "=", ".")
REJECT_PUNCT = {"...": "spread", "?.": "optional_chaining", ">>>=": "op", "??": "nullish"}
ASSIGN_OPS = frozenset(("=", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "**=", "<<=", ">>=", "++", "--"))
_NUM_RE = re.compile(r"(?:0[xX][0-9A-Fa-f]+|(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)")
_IDENT_RE = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
_COLOR_RE = re.compile(r"#[0-9A-Fa-f]{3}(?:[0-9A-Fa-f]{3})?")


class Reject(Exception):
    """検査で弾いた。メッセージは短い ASCII（ログ・モデルへの返事に使う。画面に出すときもヒューズを通る）。"""


# ---- 字句 ---------------------------------------------------------------------------------------------
def strip_comments(src: str) -> str:
    """// と /* */ を取り除く（改行は残すので行番号は変わらない）。文字列の中は触らない。"""
    out, i, n = [], 0, len(src)
    quote = None
    while i < n:
        c = src[i]
        if quote:
            out.append(c)
            if c == "\\" and i + 1 < n:
                out.append(src[i + 1])
                i += 2
                continue
            if c == quote or c == "\n":
                quote = None
            i += 1
            continue
        if c in "'\"`":
            quote = c
            out.append(c)
            i += 1
            continue
        if src.startswith("//", i):
            j = src.find("\n", i)
            i = n if j < 0 else j
            continue
        if src.startswith("/*", i):
            j = src.find("*/", i + 2)
            seg = src[i:(n if j < 0 else j + 2)]
            out.append("\n" * seg.count("\n"))
            i = n if j < 0 else j + 2
            continue
        out.append(c)
        i += 1
    lines = ["".join(ln).rstrip() for ln in "".join(out).split("\n")]
    while lines and not lines[-1].strip():
        lines.pop()
    while lines and not lines[0].strip():
        lines.pop(0)
    return "\n".join(lines)


def tokenize(code: str) -> list[tuple[str, str, int, int]]:
    """→ [(kind, text, line, pos)]。kind = id / num / str / p。おかしな文字があれば Reject。"""
    toks: list[tuple[str, str, int, int]] = []
    i, n, line = 0, len(code), 1
    while i < n:
        c = code[i]
        if c == "\n":
            line += 1
            i += 1
            continue
        if c in " \t\r":
            i += 1
            continue
        if not (c.isascii() and c.isprintable()):
            raise Reject(f"bad_char@{line}")
        if c == "`":
            raise Reject(f"template_literal@{line}")
        if c == "\\":
            raise Reject(f"backslash@{line}")
        if c in "'\"":
            j = code.find(c, i + 1)
            nl = code.find("\n", i + 1)
            if j < 0 or (0 <= nl < j):
                raise Reject(f"unclosed_string@{line}")
            body = code[i + 1:j]
            if not _COLOR_RE.fullmatch(body):
                raise Reject(f"string_literal@{line}")
            toks.append(("str", body, line, i))
            i = j + 1
            continue
        if c.isdigit() or (c == "." and i + 1 < n and code[i + 1].isdigit()):
            m = _NUM_RE.match(code, i)
            if not m:
                raise Reject(f"bad_number@{line}")
            j = m.end()
            if j < n and (code[j].isalnum() or code[j] in "_$."):
                raise Reject(f"bad_number@{line}")
            toks.append(("num", m.group(0), line, i))
            i = j
            continue
        if c.isalpha() or c == "_":
            m = _IDENT_RE.match(code, i)
            j = m.end()
            if j < n and code[j] == "$":
                raise Reject(f"bad_name@{line}")
            toks.append(("id", m.group(0), line, i))
            i = j
            continue
        for p in PUNCT:
            if code.startswith(p, i):
                if p in REJECT_PUNCT:
                    raise Reject(f"{REJECT_PUNCT[p]}@{line}")
                toks.append(("p", p, line, i))
                i += len(p)
                break
        else:
            raise Reject(f"bad_char:{c}@{line}" if c.isalnum() is False and c not in "$@#" else f"bad_char@{line}")
        if len(toks) > MAX_TOKENS:
            raise Reject("too_many_tokens")
    return toks


def _ng(name: str) -> str | None:
    if name in NG_TEXT:
        return f"ng_text:{name}"
    if name in NG_ESCAPE:
        return f"ng:{name}"
    for pat in _NG_PATTERNS:
        if pat.search(name):
            return f"ng:{name}"
    return None


# ---- 検査 ---------------------------------------------------------------------------------------------
class Checked:
    def __init__(self, body: str, names: list[str], toks: list, guards: list[tuple[int, int]] | None = None):
        self.body = body          # コメントを除いた本体（ファイルに書くのも、表示に使うのもこれ）
        self.names = names        # ラッパーで let 宣言して閉じ込める自由な名前
        self.toks = toks
        self.guards = guards or []  # a[式] の [ と ] の位置（ページでは a[__ix(式)] にして整数だけ通す）

    def wrapped(self) -> str:
        return wrap(guard_index(self.body, self.guards), self.names)


IX_GUARD = ('const __ix = function (k) { if (typeof k === "number" && Number.isInteger(k)) { return k; } '
            'throw new TypeError("index must be an integer"); };\n')


def guard_index(body: str, guards: list[tuple[int, int]]) -> str:
    """a[式] → a[__ix(式)]。式の値が整数でなければページで例外（→ そのモジュールは捨てて前の版へ）。
    文字列で名前を組み立てて [] で引く抜け道（'fe'+'tch'、typeof の文字を拾う等）は、ここで必ず止まる。"""
    ins: list[tuple[int, str]] = []
    for a, b in guards:
        ins.append((a + 1, "__ix("))
        ins.append((b, ")"))
    out = body
    for pos, txt in sorted(ins, key=lambda x: x[0], reverse=True):
        out = out[:pos] + txt + out[pos:]
    return out


def wrap(body: str, names: list[str]) -> str:
    decl = ("let " + ", ".join(names) + ";\n") if names else ""
    return '"use strict";\n' + IX_GUARD + decl + "{\n" + body + "\n}\n"


def check(src: str) -> Checked:
    """モデルが書いた本体を検査。通れば Checked、だめなら Reject。"""
    if not isinstance(src, str):
        raise Reject("not_text")
    body = strip_comments(src.replace("\r\n", "\n").replace("\r", "\n"))
    if not body.strip():
        raise Reject("empty")
    if len(body.encode("utf-8", "replace")) > MAX_BYTES:
        raise Reject("too_big")
    if body.count("\n") + 1 > MAX_LINES:
        raise Reject("too_many_lines")
    toks = tokenize(body)
    names: list[str] = []
    seen: set[str] = set()
    stack: list[tuple[str, int, bool]] = []     # (開き括弧, 位置, 整数ガードが要る [ か)
    guards: list[tuple[int, int]] = []
    pairs = {")": "(", "]": "[", "}": "{"}
    # 1 回目: モデルが自分で付けた名前（変数・オブジェクトの key）。`.名前` で引いてよいものに足す（NG は除く）
    own: set[str] = set()
    for k, t in enumerate(toks):
        if t[0] != "id" or (k and toks[k - 1][1] == "."):
            continue
        if t[1] not in ALLOWED_KEYWORDS and t[1] not in HOST_PARAMS and t[1] not in LITERAL_NAMES and not _ng(t[1]):
            own.add(t[1])
    for k, (kind, text, line, pos) in enumerate(toks):
        prev = toks[k - 1] if k else ("", "", 0, 0)
        nxt = toks[k + 1] if k + 1 < len(toks) else ("", "", 0, 0)
        if kind == "p":
            if text in "([{":
                # [ の直前が値（名前・) ・ ]）なら [] アクセス。数字の [n] はそのまま、それ以外は整数ガード
                computed = text == "[" and (prev[0] in ("id", "num", "str") and prev[1] not in ALLOWED_KEYWORDS
                                            or prev[1] in (")", "]"))
                after = toks[k + 2] if k + 2 < len(toks) else ("", "", 0, 0)
                need = computed and not (nxt[0] == "num" and after[1] == "]")
                if computed and nxt[1] == "]":
                    raise Reject(f"computed_access@{line}")
                stack.append((text, pos, need))
            elif text in ")]}":
                if not stack or stack[-1][0] != pairs[text]:
                    raise Reject(f"unbalanced@{line}")
                _, start, need = stack.pop()
                if need:
                    guards.append((start, pos))
            continue
        if kind != "id":
            continue
        ng = _ng(text)
        if ng:
            raise Reject(f"{ng}@{line}")
        if text in REJECT_KEYWORDS:
            raise Reject(f"keyword:{text}@{line}")
        if prev[1] == ".":
            base = toks[k - 2][1] if k >= 2 else ""
            base2 = toks[k - 4][1] if k >= 4 and toks[k - 3][1] == "." else ""
            if base == "THREE" and toks[k - 2][0] == "id":
                if text not in THREE_MEMBERS:
                    raise Reject(f"not_allowed:THREE.{text}@{line}")
            elif base == "Math":
                if text not in MATH_MEMBERS:
                    raise Reject(f"not_allowed:Math.{text}@{line}")
            elif base == "MathUtils" and base2 == "THREE":
                if text not in PROPS:
                    raise Reject(f"not_allowed:MathUtils.{text}@{line}")
            elif text not in PROPS and text not in own and base != "userData":
                raise Reject(f"not_allowed:.{text}@{line}")
            if base in ("THREE", "Math") and nxt[1] in ASSIGN_OPS:
                raise Reject(f"assign_host@{line}")
            continue
        if nxt[1] == ":" and prev[1] in ("{", ","):      # オブジェクトの key（{ color: 0xff0000 }、{ speed: 1 }）
            if text not in seen:                          # 三項演算子の中でも外へ届かないよう、念のため閉じ込める
                seen.add(text)
                names.append(text)
            continue
        if text in ALLOWED_KEYWORDS:
            if text == "new":
                if not (nxt[1] == "THREE" and k + 3 < len(toks) and toks[k + 2][1] == "."
                        and toks[k + 3][1] in THREE_MEMBERS):
                    target = toks[k + 3][1] if k + 3 < len(toks) and nxt[1] == "THREE" else nxt[1]
                    raise Reject(f"{_ng(target) or 'new_not_three'}@{line}")
            continue
        if text in HOST_PARAMS or text in LITERAL_NAMES:
            if text in ("THREE", "Math", "scene", "camera") and nxt[1] in ASSIGN_OPS:
                raise Reject(f"assign_host@{line}")
            continue
        if len(text) > 32:
            raise Reject(f"long_name@{line}")
        if text not in seen:
            seen.add(text)
            names.append(text)
    if stack:
        raise Reject("unbalanced@end")
    return Checked(body, names, toks, guards)


# ---- Mac の編集（行番号つきの差分、または全文） -----------------------------------------------------
_HUNK = re.compile(r"^@@\s*(replace|insert\s+after|delete)\s+(\d+)(?:\s*-\s*(\d+))?\s*$", re.I)


class EditError(Exception):
    pass


def apply_edit(old: str, lines: list[str], mode: str) -> tuple[str, dict]:
    """mode = "code"（全文を置き換え）か "edit"（@@ replace a-b / @@ insert after k / @@ delete a-b）。
    行番号は今のコード（コメント抜き）の番号。ハンクは重なってはいけない。→ (新しい本体, 要約)。"""
    if mode == "code":
        new = "\n".join(lines).strip("\n")
        if not new.strip():
            raise EditError("empty_code")
        return new, {"kind": "code", "added": [l for l in lines if l.strip()], "removed": len(old.splitlines()),
                     "hunks": ["new module"]}
    cur = old.split("\n") if old else []
    n = len(cur)
    hunks: list[list] = []
    for ln in lines:
        m = _HUNK.match(ln.strip())
        if m:
            op = re.sub(r"\s+", " ", m.group(1).lower())
            a = int(m.group(2))
            b = int(m.group(3) or a)
            hunks.append([op, a, b, []])
        elif hunks:
            hunks[-1][3].append(ln)
        elif ln.strip():
            raise EditError("text_before_hunk")
    if not hunks:
        raise EditError("no_hunks")
    spans = []
    for op, a, b, body in hunks:
        if op == "insert after":
            if not 0 <= a <= n or not body:
                raise EditError("bad_insert")
            spans.append((a + 0.5, a + 0.5))
        else:
            if not (1 <= a <= b <= n):
                raise EditError("bad_range")
            if op == "delete" and any(x.strip() for x in body):
                raise EditError("delete_with_lines")
            spans.append((a, b))
    order = sorted(range(len(hunks)), key=lambda i: spans[i])
    for x, y in zip(order, order[1:]):
        if spans[y][0] <= spans[x][1]:
            raise EditError("overlap")
    added, removed, summ = [], 0, []
    for i in sorted(range(len(hunks)), key=lambda i: spans[i], reverse=True):
        op, a, b, body = hunks[i]
        while body and not body[-1].strip():
            body.pop()
        if op == "insert after":
            cur[a:a] = body
            summ.append(f"insert after {a}")
        elif op == "replace":
            cur[a - 1:b] = body
            removed += b - a + 1
            summ.append(f"replace {a}-{b}" if b != a else f"replace {a}")
        else:
            del cur[a - 1:b]
            removed += b - a + 1
            summ.append(f"delete {a}-{b}" if b != a else f"delete {a}")
        added = [l for l in body if l.strip()] + added
    return "\n".join(cur).strip("\n"), {"kind": "edit", "added": added, "removed": removed,
                                         "hunks": list(reversed(summ))}


# ---- 表示・要約（機械的に作る） ---------------------------------------------------------------------------
JA_GEOM = {"BoxGeometry": "箱", "SphereGeometry": "球", "PlaneGeometry": "板", "CylinderGeometry": "円柱",
           "ConeGeometry": "円すい", "TorusGeometry": "ドーナツ", "TorusKnotGeometry": "結び目", "CircleGeometry": "円板",
           "RingGeometry": "輪", "CapsuleGeometry": "カプセル", "IcosahedronGeometry": "多面体",
           "DodecahedronGeometry": "多面体", "OctahedronGeometry": "多面体", "TetrahedronGeometry": "多面体",
           "LatheGeometry": "回転体", "TubeGeometry": "管", "ExtrudeGeometry": "押し出し", "ShapeGeometry": "形"}


def counts(body: str) -> dict:
    """コードに書かれている `new THREE.X` を数える（ループで増える分は数えない。あくまで「書かれている数」）。"""
    out: dict[str, int] = {}
    for m in re.finditer(r"\bnew\s+THREE\s*\.\s*([A-Za-z]+)", strip_comments(body or "")):
        out[m.group(1)] = out.get(m.group(1), 0) + 1
    return out


def summary_ja(body: str | None) -> str:
    """「コードには箱3つと球1つ、ライト1つ」。モデルの文は入らない（名前の数だけ）。"""
    c = counts(body or "")
    geo: dict[str, int] = {}
    for g in GEOMETRIES:
        if c.get(g):
            geo[JA_GEOM[g]] = geo.get(JA_GEOM[g], 0) + c[g]
    lights = sum(c.get(x, 0) for x in LIGHTS)
    if not geo and not lights:
        return "まだ何もありません"
    s = "と".join(f"{k}{v}つ" for k, v in geo.items()) or "形はまだ無し"
    if lights:
        s += f"、ライト{lights}つ"
    return "コードには" + s


def summary_en(body: str | None) -> list[str]:
    """カードの文字版用（ASCII）。"""
    c = counts(body or "")
    geo = [f"{g[:-8].lower()} x{c[g]}" for g in GEOMETRIES if c.get(g)]
    lights = sum(c.get(x, 0) for x in LIGHTS)
    rows = []
    cur = ""
    for g in geo:
        if cur and len(cur) + 2 + len(g) > 36:
            rows.append(cur)
            cur = g
        else:
            cur = f"{cur}, {g}" if cur else g
    if cur:
        rows.append(cur)
    if lights:
        rows.append(f"lights x{lights}")
    b = body or ""
    rows.append(f"{len(b.splitlines())} lines, {len(b.encode())} bytes"
                + (", moves" if re.search(r"\breturn\s+function\b|\breturn\s*\(", b) else ""))
    return rows


def compact(body: str) -> str:
    """PC 用: 字下げと空行を落とした本体。"""
    return "\n".join(l.strip() for l in (body or "").splitlines() if l.strip())


def numbered(body: str) -> str:
    """Mac 用: 行番号つき（編集で行番号を指す）。"""
    return "\n".join(f"{i:3d}| {l}" for i, l in enumerate((body or "").split("\n"), 1)) if body else "(empty)"


def display_line(line: str, n: int = 54) -> str:
    """左の列に出す1行（コメントを除き、ASCII、n 桁で切る）。"""
    t = strip_comments(line or "").strip()
    t = "".join(ch for ch in t if ch.isascii() and ch.isprintable())
    return t[:n]


# ---- ファイル -------------------------------------------------------------------------------------------
def module_path(work) -> Path:
    return Path(work).joinpath(*MODULE_REL)


def status_path(work) -> Path:
    return Path(work).joinpath(*STATUS_REL)


def fnv1a_64(data: bytes) -> int:
    h = 0xcbf29ce484222325
    for b in data:
        h ^= b
        h = (h * 0x100000001b3) & 0xFFFFFFFFFFFFFFFF
    return h


def sig_of(body: str) -> str:
    return f"{fnv1a_64(body.encode('utf-8')):016x}"


def write_module(work, body: str) -> str | None:
    """検査に通った本体だけを <work>/browser_src/coop_module.js へアトミックに（同じなら書かない）。→ sig。"""
    check(body)                       # 書く直前にもう一度（通らないものは絶対に書かない）
    path = module_path(work)
    raw = (body.rstrip("\n") + "\n").encode("utf-8")
    try:
        if path.is_file() and path.read_bytes() == raw:
            return sig_of(body.rstrip("\n") + "\n")
        path.parent.mkdir(parents=True, exist_ok=True)
        tmp = path.with_name("coop_module.js.tmp")
        tmp.write_bytes(raw)
        os.replace(tmp, path)
        return sig_of(body.rstrip("\n") + "\n")
    except OSError:
        return None


def read_status(work) -> dict:
    import json
    try:
        d = json.loads(status_path(work).read_text(encoding="utf-8"))
        return d if isinstance(d, dict) else {}
    except (OSError, ValueError):
        return {}
