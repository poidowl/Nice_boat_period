#!/usr/bin/env python3
"""共同制作の three.js コード（T-46 / P 12/5 17:37「モデルの出力 → NG のコマンドを弾いて転写 → 文心局が映す」）。

モデルが書くのは **関数の中身（本体）**。ホスト（assets/browser_src/index.html）がそれを
`build(THREE, scene, camera, Math)` として Chrome の中だけで動かす。動きが欲しければ本体の最後で
`return function update(t, dt) { ... };` を返す。Python / Rust / シェルでは一切動かさない（ここは字句を読むだけ）。

転写の検査（check）— **NG リスト方式**（P 12/5 19:13「転写のスクリプトのNG条件を入れて。ホワイトリスト式をやめてほしい」）。
字句に分けてから見る（素朴な部分一致だけにはしない）。NG に当たらないものは通す（許可リストは持たない）:
- コメントは検査の前に取り除く（表示にも出さない）。
- 外の名前は THREE / scene / camera / Math だけ。それ以外の自由な名前は全部、ラッパーの先頭で `let` 宣言して
  閉じ込める（ブラウザの window.* には絶対に届かない）。`.` の後ろ・オブジェクトの key・`THREE.` / `Math.` の後ろは、
  NG の名前でなければ何でも通す（`new` の後ろも名前なら通す。NG の名前はどこに出ても弾く）。
- NG は危ないものだけ（P 12/5 19:25「危険でないものをNGにせんでくれ」）。NG_TEXT / NG_ESCAPE / NG_PATTERNS:
  * 絵の 3D/HTML 文字とフォント読み込み: TextGeometry / Font* / generateShapes / FontFace /
    CSS2D・3D / HTMLMesh（HTML を絵に乗せる）。2D canvas の fillText / strokeText / measureText は通す。
    実行時に全文字を X に置き換える（ページと wrap() のフック。P 12/5 20:48）。コードの中で作る画像・テクスチャ・
    canvas 2D（drawImage / CanvasTexture / DataTexture / Sprite など）は通す。外のファイルは置かせず通信も止めるので、外の画像は元々届かない。
  * ネット・外から読み込み: fetch / XMLHttpRequest / WebSocket / EventSource / sendBeacon / import / importScripts /
    Worker / WebRTC / *Loader（TextureLoader など URL を取りに行くもの）/ ImageUtils。
  * 動的コード: eval / Function / タイマー（setTimeout / setInterval ...）/ requestAnimationFrame / fromCharCode / atob
    （文字列を組み立てて URL やコードにする抜け道）/ WebAssembly。
  * DOM・グローバルへの脱出: window / document / globalThis / self / top / location / navigator / storage / cookie /
    constructor / __proto__ / prototype / call / apply / bind / Object / Reflect / Proxy / WebGLRenderer
    （`.domElement.ownerDocument` でページへ届く）。`parent` はシーンの親を指す名前なので弾かない（裸の parent は let で
    閉じ込める）。音（Audio / AudioContext）は通す。ヘルパーは Chrome を `--mute-audio` で起動し、ffmpeg は JPEG だけを
    取るので、音は配信に乗らない。
- 言語の形での NG: ふつうの文字列リテラル（色 '#ff8800'、名前、'linear'、シェーダなど）は通す。文字列の中に URL
  （http: / https: / data: / blob:、ホストに見える //）や '<' で始まるタグ、NG の名前があるものだけ弾く。
  テンプレートリテラル（`）とバックスラッシュは弾く。`arr[i]` / `positions[i*3]` は通す（実行時は整数だけ）。
  文字列キーは NG の名前や文字連結で名前を組み立てるものだけ弾く。`...`、`?.`、this / class / do / try / with /
  delete / async / await / yield は弾く。
- `new` は THREE.* に加え、害のない組み込み（Float32Array などの typed array、Array、Map、Set、Date など）も通す
  （ラッパーで let して影を作らない）。`top` はローカル変数・プロパティとして通す（bare のグローバル top / window.top は、
  window 側を NG にし、bare の top は let で閉じ込めて届かないようにする）。
- 括弧の対応、大きさ（MAX_BYTES）、行数も見る。Reject は行・桁・字句を持つ（次の手へのフィードバック用）。
弾いたら共同制作では失敗（何も変えない、前の場面のまま）。

ページ側（index.html）も同じ NG リストで、凍結した THREE / Math の写しを作る（NG の名前は写しに入らない）。さらに try/catch、
build 200ms・update 8ms×連続 30 フレームで打ち切って最後に動いた版へ戻す。無限ループで固まったら、ヘルパーが絵の途切れを
見つけて Chrome ごと作り直し、最後に動いた版から始める（その版は二度と入れない）。
"""
from __future__ import annotations

import os
import re
from pathlib import Path

MAX_BYTES = 90000     # 42000 -> 90000（特別企画の 3層分離 2000行級大作対応）
MAX_LINES = 2200      # 1000 -> 2200
MAX_TOKENS = 75000    # 36000 -> 75000（MAX_BYTES に合わせて）
MODULE_REL = ("browser_src", "coop_module.js")
STATUS_REL = ("browser_src", "module_status.json")
HOST_PARAMS = ("THREE", "scene", "camera", "Math", "document", "STAGE")   # document は作り物、STAGE は表現ヘルパー

# ---- 絵の数え上げ用（summary_ja / summary_en。転写の許可リストではない） ----------------------------------
GEOMETRIES = ("BoxGeometry", "SphereGeometry", "PlaneGeometry", "CylinderGeometry", "ConeGeometry", "TorusGeometry",
              "TorusKnotGeometry", "CircleGeometry", "RingGeometry", "CapsuleGeometry", "IcosahedronGeometry",
              "DodecahedronGeometry", "OctahedronGeometry", "TetrahedronGeometry", "LatheGeometry", "TubeGeometry",
              "ExtrudeGeometry", "ShapeGeometry", "EdgesGeometry")
MATERIALS = ("MeshStandardMaterial", "MeshBasicMaterial", "MeshPhongMaterial", "MeshLambertMaterial",
             "MeshNormalMaterial", "MeshToonMaterial", "MeshPhysicalMaterial", "LineBasicMaterial")
LIGHTS = ("AmbientLight", "DirectionalLight", "PointLight", "SpotLight", "HemisphereLight")

KEYWORDS = frozenset(("const", "let", "var", "function", "return", "if", "else", "for", "while", "of", "break",
                              "continue", "new", "true", "false", "null", "switch", "case", "default", "typeof"))
LITERAL_NAMES = frozenset(("undefined", "NaN", "Infinity"))
REJECT_KEYWORDS = frozenset(("this", "class", "extends", "super", "import", "export", "with", "delete", "yield",
                             "async", "await", "try", "catch", "finally", "throw", "do", "in",
                             "instanceof", "void", "debugger", "enum", "implements", "interface", "package",
                             "private", "protected", "public", "static", "arguments", "eval", "let_", "of_"))

# NG の名前（どこに出ても。理由を分かりやすく出すため、リストより先に見る）
# 危ないものだけ（P 12/5 19:25）。分類は (a) ネット・外から読み込み (b) 動的コード (c) ページ脱出 (d) 絵に文字。
NG_TEXT = frozenset((
    # (d) 絵に文字を描く
    "TextGeometry", "TextBufferGeometry", "Text", "TextMesh",
    "TextSprite", "SpriteText", "FontLoader", "Font", "FontFace", "fonts", "TTFLoader", "generateShapes",
    "CSS2DRenderer", "CSS3DRenderer", "CSS2DObject", "CSS3DObject", "CSS3DSprite",
    "HTMLMesh",  # HTML（文字を含む）を絵に乗せる
    # document / createElement / textContent などは外した（P 12/6）。document はページが渡す作り物で、
    # createElement("canvas") 以外は何もできない。本物の document・body・要素へは届かない。
    # (a) URL を取りに行くローダー（ファイルは置けず文字列も色だけだが、ローダー自体が外への口）
    "TextureLoader", "ImageLoader", "ImageBitmapLoader", "FileLoader", "ObjectLoader",
    "CubeTextureLoader", "DataTextureLoader", "SVGLoader", "Loader", "LoadingManager",
    "DefaultLoadingManager", "ImageUtils",
    # (d)+(c) DOM / 文字を出せるレンダラー
    "SVGRenderer", "SVGObject",
))
NG_ESCAPE = frozenset((
    # (a) ネット・外への口
    "fetch", "fetchLater", "XMLHttpRequest", "WebSocket", "WebSocketStream", "EventSource",
    "sendBeacon", "import", "importScripts", "Worker", "SharedWorker", "ServiceWorker",
    "ServiceWorkerRegistration", "BroadcastChannel", "RTCPeerConnection", "RTCDataChannel",
    "WebTransport", "caches", "Cache",
    # (b) 動的コード・タイマー（update の 8ms 制限の外で動く / モジュール破棄後も残る）
    "eval", "Function", "AsyncFunction", "GeneratorFunction", "AsyncGeneratorFunction", "execScript",
    "setTimeout", "setInterval", "setImmediate", "requestAnimationFrame", "cancelAnimationFrame",
    "requestIdleCallback", "queueMicrotask", "WebAssembly",
    # 文字列を組み立てて URL やコードにする抜け道（Image.src や評価へ渡せる）
    "fromCharCode", "fromCodePoint", "atob", "btoa", "unescape", "escape",
    "decodeURI", "decodeURIComponent", "encodeURI", "encodeURIComponent",
    # (c) ページ・ブラウザへの脱出
    "window", "Window", "Document", "globalThis", "self", "opener", "frames",
    "frameElement", "location", "history", "navigator", "postMessage",
    "localStorage", "sessionStorage", "indexedDB", "cookie",
    "constructor", "__proto__", "prototype", "__defineGetter__", "__defineSetter__",
    "__lookupGetter__", "__noSuchMethod__", "call", "apply", "bind", "toString", "valueOf",
    "defineProperty", "getPrototypeOf", "setPrototypeOf",
    "getOwnPropertyNames", "getOwnPropertyDescriptor", "getOwnPropertyDescriptors", "getOwnPropertySymbols",
    "Object", "Reflect", "Proxy",
    "WebGLRenderer",  # renderer.domElement.ownerDocument でページへ届く
    "ownerDocument", "defaultView", "domElement", "contentWindow", "contentDocument",
    "srcdoc", "getRootNode", "parentNode", "parentElement", "documentElement",
    "caller", "callee", "__ix", "chrome",
    "Number", "TypeError",  # wrap() の __ix が使う。let で閉じ込めると整数ガードが壊れる
))
NG_NAMES = NG_TEXT | NG_ESCAPE
# 正規表現の NG（ページの index.html にも同じ文字列を持つ。test_page_deny_list_matches_checker が揃っているか見る）
# Texture / Shader / Audio / WebGL / HTML / on[A-Z] の幅広いパターンは外した（質に効く無害な名前まで拾っていた）
NG_PATTERN_SRC = ("Loader$", "^CSS\\d?D?", "^__", "^Text[A-Z]", "[Ff]ont", "^RTC",
                  "^(Async|Generator|AsyncGenerator)?Function$", "^SVG")
NG_PATTERN_SRC_I = ()
_NG_PATTERNS = tuple(re.compile(x) for x in NG_PATTERN_SRC) + tuple(re.compile(x, re.I) for x in NG_PATTERN_SRC_I)

PUNCT = ("===", "!==", ">>>=", "**=", "<<=", ">>=", ">>>", "...", "?.", "=>", "==", "!=", "<=", ">=", "&&", "||",
         "??", "++", "--", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "**", "<<", ">>",
         "{", "}", "(", ")", "[", "]", ";", ",", "<", ">", "+", "-", "*", "/", "%", "&", "|", "^", "!", "~", "?",
         ":", "=", ".")
REJECT_PUNCT = {"...": "spread", "?.": "optional_chaining", ">>>=": "op", "??": "nullish"}
ASSIGN_OPS = frozenset(("=", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "**=", "<<=", ">>=", "++", "--"))
_NUM_RE = re.compile(r"(?:0[xX][0-9A-Fa-f]+|(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)")
_IDENT_RE = re.compile(r"[A-Za-z_][A-Za-z0-9_]*")
_COLOR_RE = re.compile(r"#[0-9A-Fa-f]{3}(?:[0-9A-Fa-f]{3})?")
# 文字列の中の URL / プロトコル相対（//example.com）。シェーダの // コメントや a < b は拾わない。
_URL_IN_STR = re.compile(
    "(?i)(?:https?|data|blob):|(?:^|[\\s='\x22(])//(?:localhost|\\d{1,3}(?:\\.\\d{1,3}){3}|[A-Za-z0-9.-]*\\.[A-Za-z])"
)
_TAG_IN_STR = re.compile(r"</?[A-Za-z]")

# new の相手、およびラッパーで let しない害のない組み込み（P 12/5 20:25）
SAFE_BUILTINS = frozenset((
    "Float32Array", "Float64Array", "Int8Array", "Int16Array", "Int32Array",
    "Uint8Array", "Uint8ClampedArray", "Uint16Array", "Uint32Array",
    "BigInt64Array", "BigUint64Array", "ArrayBuffer", "SharedArrayBuffer", "DataView",
    "Array", "Map", "Set", "WeakMap", "WeakSet", "Date",
    "Image", "ImageData", "OffscreenCanvas", "Path2D", "AudioContext", "Audio",
    "Blob", "URL", "JSON", "console", "parseInt", "parseFloat", "isNaN", "isFinite",
    "createImageBitmap", "undefined", "NaN", "Infinity",
))


class Reject(Exception):
    """検査で弾いた。str() は短い ASCII（string_literal@53）。行・桁・字句も持つ（次の手へのフィードバック用）。"""

    def __init__(self, code: str, line: int | None = None, col: int | None = None,
                 token: str | None = None, detail: str | None = None):
        self.line = line
        self.col = col
        self.token = token
        self.detail = detail
        self.code = code
        if line is None and "@" in code:
            head, _, tail = code.rpartition("@")
            if head and (tail.isdigit() or tail == "end"):
                self.code = head
                self.line = int(tail) if tail.isdigit() else None
                if tail == "end":
                    self.detail = detail or "end"
        if self.detail == "end" and self.line is None:
            msg = f"{self.code}@end"
        elif self.line is not None:
            msg = f"{self.code}@{self.line}"
        else:
            msg = self.code
        super().__init__(msg)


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


def _col(src: str, pos: int) -> int:
    """1 始まりの桁（その行の先頭から）。"""
    return pos - (src.rfind("\n", 0, pos) + 1) + 1


def _ng(name: str) -> str | None:
    if name in NG_TEXT:
        return f"ng_text:{name}"
    if name in NG_ESCAPE:
        return f"ng:{name}"
    for pat in _NG_PATTERNS:
        if pat.search(name):
            return f"ng:{name}"
    return None


def _string_reject(body: str, line: int, col: int) -> None:
    """ふつうの文字列は通す。URL / '<' タグ / NG の名前 / バックスラッシュ / 非 ASCII だけ弾く。"""
    if "\\" in body:
        raise Reject("backslash", line=line, col=col, token=body)
    if not all(ch.isascii() and (ch.isprintable() or ch in "\t") for ch in body):
        raise Reject("bad_char", line=line, col=col, token=body)
    if _URL_IN_STR.search(body):
        raise Reject("string_url", line=line, col=col, token=body, detail=body)
    if _TAG_IN_STR.search(body):
        raise Reject("string_tag", line=line, col=col, token=body, detail=body)
    for m in _IDENT_RE.finditer(body):
        ng = _ng(m.group(0))
        if ng:
            raise Reject("string_ng:" + m.group(0), line=line, col=col, token=body, detail=m.group(0))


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
            raise Reject("bad_char", line=line, col=_col(code, i), token=c)
        if c == "`":
            raise Reject("template_literal", line=line, col=_col(code, i), token="`")
        if c == "\\":
            raise Reject("backslash", line=line, col=_col(code, i), token="\\")
        if c in "'\"":
            j = code.find(c, i + 1)
            nl = code.find("\n", i + 1)
            if j < 0 or (0 <= nl < j):
                raise Reject("unclosed_string", line=line, col=_col(code, i))
            body = code[i + 1:j]
            _string_reject(body, line, _col(code, i))
            toks.append(("str", body, line, i))
            i = j + 1
            continue
        if c.isdigit() or (c == "." and i + 1 < n and code[i + 1].isdigit()):
            m = _NUM_RE.match(code, i)
            if not m:
                raise Reject("bad_number", line=line, col=_col(code, i), token=c)
            j = m.end()
            if j < n and (code[j].isalnum() or code[j] in "_$."):
                raise Reject("bad_number", line=line, col=_col(code, i), token=c)
            toks.append(("num", m.group(0), line, i))
            i = j
            continue
        if c.isalpha() or c == "_":
            m = _IDENT_RE.match(code, i)
            j = m.end()
            if j < n and code[j] == "$":
                raise Reject("bad_name", line=line, col=_col(code, i))
            toks.append(("id", m.group(0), line, i))
            i = j
            continue
        for p in PUNCT:
            if code.startswith(p, i):
                if p in REJECT_PUNCT:
                    raise Reject(REJECT_PUNCT[p], line=line, col=_col(code, i), token=p)
                toks.append(("p", p, line, i))
                i += len(p)
                break
        else:
            raise Reject(("bad_char:" + c) if c.isalnum() is False and c not in "$@#" else "bad_char", line=line, col=_col(code, i), token=c)
        if len(toks) > MAX_TOKENS:
            raise Reject("too_many_tokens")
    return toks

# ---- 括弧の自動修復（P 12/6: 閉じ忘れで弾かず、閉じて通す） -----------------------------------------------
_CLOSE = {"(": ")", "[": "]", "{": "}"}
_OPEN_OF = {")": "(", "]": "[", "}": "{"}


_DANGLING_TAIL = re.compile(r"(?:[=+\-*/%,.?:&|^!<>\(\[]|\b(?:const|let|var|return|new|typeof))\s*$")


def repair_brackets(body: str, toks: list) -> str:
    """括弧の閉じ忘れ・閉じ違いを直した本文を返す（直す所がなければ同じ文字列）。
    - 閉じ括弧が来たとき、手前に閉じていない別の開き括弧があれば、その分の閉じを先に足す。
    - 対応する開き括弧が1つもない余計な閉じ括弧は消す。
    - 最後まで閉じていない開き括弧は、最後に閉じを足す。
    - 末尾行が演算子等の途中で切れている場合は、括弧を閉じる前にその1行だけ落として SyntaxError を防ぐ。
    直したあとの検査は、通常どおり全部かける。"""
    def _balance(src: str, tks: list) -> tuple[str, list[str]]:
        stack: list[str] = []
        edits: list[tuple[int, int, str]] = []        # (位置, 消す長さ, 入れる文字)
        for kind, text, _line, pos in tks:
            if kind != "p":
                continue
            if text in _CLOSE:
                stack.append(text)
            elif text in _OPEN_OF:
                want = _OPEN_OF[text]
                if stack and stack[-1] == want:
                    stack.pop()
                elif want in stack:
                    ins = ""
                    while stack[-1] != want:
                        ins += _CLOSE[stack.pop()]
                    stack.pop()
                    edits.append((pos, 0, ins))
                else:
                    edits.append((pos, len(text), ""))
        out_s = src
        for pos, n, ins in sorted(edits, reverse=True):
            out_s = out_s[:pos] + ins + out_s[pos + n:]
        return out_s, stack

    out, stack = _balance(body, toks)
    tail = "".join(_CLOSE[o] for o in reversed(stack))
    if out == body and not tail:
        return body
    if tail:
        # 途中切れの末尾行（例: `x = (a - 0.5) *`）にそのまま `}}` を足すと SyntaxError になるため落とす
        lines = out.rstrip().split("\n")
        trimmed = False
        while len(lines) > 1 and _DANGLING_TAIL.search(lines[-1].strip()):
            lines.pop()
            trimmed = True
        if trimmed:
            cand = "\n".join(lines)
            try:
                toks2 = tokenize(cand)
                out, stack = _balance(cand, toks2)
                tail = "".join(_CLOSE[o] for o in reversed(stack))
            except Reject:
                pass
        if tail:
            out = out.rstrip() + "\n" + tail + ";"
    return out


# ---- 検査 ---------------------------------------------------------------------------------------------
class Checked:
    def __init__(self, body: str, names: list[str], toks: list, guards: list[tuple[int, int]] | None = None):
        self.body = body          # コメントを除いた本体（ファイルに書くのも、表示に使うのもこれ）
        self.names = names        # ラッパーで let 宣言して閉じ込める自由な名前
        self.toks = toks
        self.guards = guards or []  # a[式] の [ と ] の位置（ページでは a[__ix(式)] にして整数だけ通す）
        self.repaired = False       # 括弧の閉じ忘れ・閉じ違いを自動で直したか（P 12/6）

    def wrapped(self) -> str:
        return wrap(guard_index(self.body, self.guards), self.names, self.toks)


TEXT_MASK_JS = "(function () {\n  function maskTxt(t) { return String(t).replace(/[^\\s]/g, 'X'); }\n  function hookProto(proto) {\n    if (!proto) return;\n    var names = ['fillText', 'strokeText', 'measureText'];\n    var i, name, orig, wrapped;\n    for (i = 0; i < names.length; i++) {\n      name = names[i];\n      orig = proto[name];\n      if (typeof orig !== 'function') continue;\n      if (orig.__xMasked) continue;\n      wrapped = (function (fn) {\n        var w = function (t) {\n          var a = [];\n          var j;\n          for (j = 0; j < arguments.length; j++) a[j] = arguments[j];\n          a[0] = maskTxt(t);\n          return fn.apply(this, a);\n        };\n        try { w.__xMasked = 1; Object.freeze(w); } catch (e1) {}\n        return w;\n      })(orig);\n      try {\n        Object.defineProperty(proto, name, { value: wrapped, writable: false, configurable: false });\n      } catch (e2) {\n        try { proto[name] = wrapped; } catch (e3) {}\n      }\n    }\n  }\n  hookProto(typeof CanvasRenderingContext2D !== 'undefined' ? CanvasRenderingContext2D.prototype : null);\n  hookProto(typeof OffscreenCanvasRenderingContext2D !== 'undefined' ? OffscreenCanvasRenderingContext2D.prototype : null);\n})();\n"

IX_GUARD = ('const __ix = function (k) { if (typeof k === "number" && Number.isInteger(k)) { return k; } '
            'throw new TypeError("index must be an integer"); };\n')

STAGE_PULSE_SYNC_JS = (
    "if (typeof STAGE === 'object' && STAGE && typeof STAGE.pulse === 'function' && "
    "typeof STAGE.telemetry === 'function' && !STAGE.__pulseWrapped) {\n"
    "  STAGE = (function (__st) {\n"
    "    var __ut = {}, __pt = {}, __lastMs = 0, __emaMs = 0, __cnt = 0, __spam = 0;\n"
    "    function __flush() {\n"
    "      var m = {}, k;\n"
    "      for (k in __ut) { if (Object.prototype.hasOwnProperty.call(__ut, k)) m[k] = __ut[k]; }\n"
    "      for (k in __pt) { if (Object.prototype.hasOwnProperty.call(__pt, k)) m[k] = __pt[k]; }\n"
    "      __st.telemetry(m);\n"
    "    }\n"
    "    var __prx = { __pulseWrapped: true };\n"
    "    var __ks = ['W', 'H', 'canvas2d', 'clear', 'fade', 'glow', 'hex', 'rgba', 'shader', 'uniforms'];\n"
    "    for (var __i = 0; __i < __ks.length; __i++) {\n"
    "      (function (nm) {\n"
    "        var v = __st[nm];\n"
    "        __prx[nm] = (typeof v === 'function') ? function () { return v.apply(__st, arguments); } : v;\n"
    "      })(__ks[__i]);\n"
    "    }\n"
    "    __prx.telemetry = function (o) {\n"
    "      if (o && typeof o === 'object') {\n"
    "        __ut = {};\n"
    "        var n = 0, k;\n"
    "        for (k in o) {\n"
    "          if (!Object.prototype.hasOwnProperty.call(o, k) || k.indexOf('__pulse_') === 0) continue;\n"
    "          __ut[k] = o[k];\n"
    "          if (++n >= 17) break;\n"
    "        }\n"
    "      }\n"
    "      __flush();\n"
    "    };\n"
    "    __prx.pulse = function (x, y, pw) {\n"
    "      var now = Date.now();\n"
    "      if (__lastMs > 0) {\n"
    "        var dt = now - __lastMs;\n"
    "        if (dt < 400) { __spam += 1; }\n"
    "        else if (dt >= 1200 && dt <= 12000) {\n"
    "          __emaMs = __emaMs > 0 ? Math.round(__emaMs * 0.6 + dt * 0.4) : dt;\n"
    "          if (__spam > 0) __spam -= 1;\n"
    "        }\n"
    "      }\n"
    "      __lastMs = now;\n"
    "      __cnt += 1;\n"
    "      var px = (typeof x === 'number' && isFinite(x)) ? Math.round(x) : 195;\n"
    "      var py = (typeof y === 'number' && isFinite(y)) ? Math.round(y) : 169;\n"
    "      var pp = (typeof pw === 'number' && isFinite(pw)) ? Math.round(Math.max(0.05, Math.min(4.0, pw)) * 100) / 100 : 1.0;\n"
    "      __pt = {\n"
    "        __pulse_ts_ms: now,\n"
    "        __pulse_period_ms: __emaMs,\n"
    "        __pulse_cnt: __cnt,\n"
    "        __pulse_x: px,\n"
    "        __pulse_y: py,\n"
    "        __pulse_pow: pp,\n"
    "        __pulse_spam: __spam >= 6\n"
    "      };\n"
    "      __flush();\n"
    "      return __st.pulse(x, y, pw);\n"
    "    };\n"
    "    return __prx;\n"
    "  })(STAGE);\n"
    "}\n"
)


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


def hoisted_decls(toks: list) -> set[str]:
    """本体のうち、ラップ先の関数スコープに繰り上がる var / function の名前。
    これらを let で先に宣言すると、ページの new Function が
    'Cannot declare a var variable that shadows a let/const/class variable' で落ちる。"""
    out: set[str] = set()
    i = 0
    n = len(toks)
    fn_at: list[int] = []          # 関数本体の { の深さ
    expect_fn = 0                  # function(...) または => のあと、次の { が本体
    brace = 0

    def in_fn() -> bool:
        return bool(fn_at)

    while i < n:
        kind, text, _line, _pos = toks[i]
        if kind == "id" and text == "function":
            nxt = toks[i + 1] if i + 1 < n else ("", "", 0, 0)
            if nxt[0] == "id":
                if not in_fn():
                    out.add(nxt[1])
                i += 1
            expect_fn += 1
        elif kind == "p" and text == "=>":
            nxt = toks[i + 1] if i + 1 < n else ("", "", 0, 0)
            if nxt[1] == "{":
                expect_fn += 1
        elif kind == "id" and text == "var" and not in_fn():
            i += 1
            want = True
            rel = 0
            while i < n:
                k, t, _, _ = toks[i]
                if k == "p":
                    if t in "([{":
                        rel += 1
                    elif t in ")]}":
                        if rel == 0:
                            break
                        rel -= 1
                    elif rel == 0 and t == ";":
                        break
                    elif rel == 0 and t == ",":
                        want = True
                    elif rel == 0 and t == "=":
                        want = False
                elif k == "id" and want and rel == 0 and t not in KEYWORDS:
                    out.add(t)
                    want = False
                i += 1
            continue
        elif kind == "p":
            if text == "{":
                brace += 1
                if expect_fn:
                    fn_at.append(brace)
                    expect_fn -= 1
            elif text == "}":
                if fn_at and fn_at[-1] == brace:
                    fn_at.pop()
                brace -= 1
        i += 1
    return out


def wrap(body: str, names: list[str], toks: list | None = None) -> str:
    """自由な名前を let で閉じ込める。ただし本体で var / function として繰り上がる名前は
    let しない（ページで構文エラーになるため。P 12/6 火口湖 terrainGeo）。"""
    skip = hoisted_decls(toks if toks is not None else tokenize(body))
    pinned = [n for n in names if n not in skip]
    decl = ("let " + ", ".join(pinned) + ";\n") if pinned else ""
    return '"use strict";\n' + TEXT_MASK_JS + IX_GUARD + decl + STAGE_PULSE_SYNC_JS + "{\n" + body + "\n}\n"


_LEAKED_PROTO = re.compile(
    r"(?:^|[;}])\s*(?:COMMENT|CODE|EDIT|AGREE|PICK|DONE\s*WHEN|TITLE_JA|DONE_JA)\s*:",
    re.M,
)


def check(src: str) -> Checked:
    """モデルが書いた本体を検査。通れば Checked、だめなら Reject。"""
    if not isinstance(src, str):
        raise Reject("not_text")
    body = strip_comments(src.replace("\r\n", "\n").replace("\r", "\n"))
    if not body.strip():
        raise Reject("empty")
    m_proto = _LEAKED_PROTO.search(body)
    if m_proto:
        ln = body.count("\n", 0, m_proto.start()) + 1
        raise Reject("protocol_header", line=ln, token=m_proto.group(0).strip(),
                     detail="leaked COMMENT:/CODE:/EDIT: header inside JS code")
    nbytes = len(body.encode("utf-8", "replace"))
    if nbytes > MAX_BYTES:
        raise Reject("too_big", detail=f"{nbytes} bytes (limit {MAX_BYTES}, {nbytes - MAX_BYTES} over)")
    nlines = body.count("\n") + 1
    if nlines > MAX_LINES:
        raise Reject("too_many_lines", detail=f"{nlines} lines (limit {MAX_LINES}, {nlines - MAX_LINES} over)")
    toks = tokenize(body)
    fixed = repair_brackets(body, toks)
    repaired = fixed != body
    if repaired:
        body = fixed
        toks = tokenize(body)
    names: list[str] = []
    seen: set[str] = set()
    # (開き括弧, 位置, 整数ガードが要る [ か, 行, トークン番号)
    stack: list[tuple[str, int, bool, int, int]] = []
    guards: list[tuple[int, int]] = []
    pairs = {")": "(", "]": "[", "}": "{"}
    host_like = HOST_PARAMS + tuple(SAFE_BUILTINS) + tuple(LITERAL_NAMES)
    for k, (kind, text, line, pos) in enumerate(toks):
        prev = toks[k - 1] if k else ("", "", 0, 0)
        nxt = toks[k + 1] if k + 1 < len(toks) else ("", "", 0, 0)
        col = _col(body, pos)
        if kind == "p":
            if text in "([{":
                # [ の直前が値（名前・) ・ ]）なら [] アクセス。数字の [n] はそのまま、それ以外は整数ガード
                computed = text == "[" and (prev[0] in ("id", "num", "str") and prev[1] not in KEYWORDS
                                            or prev[1] in (")", "]"))
                after = toks[k + 2] if k + 2 < len(toks) else ("", "", 0, 0)
                need = computed and not (nxt[0] == "num" and after[1] == "]")
                if computed and nxt[1] == "]":
                    raise Reject("computed_access", line=line, col=col, token="[]")
                stack.append((text, pos, need, line, k))
            elif text in ")]}":
                if not stack or stack[-1][0] != pairs[text]:
                    raise Reject("unbalanced", line=line, col=col, token=text,
                                 detail=f"extra {text}")
                op, start, need, start_line, start_k = stack.pop()
                if op == "[":
                    # 値を置く位置の配列はキー式ではない。内側の参照は既に検査済み。
                    before = toks[start_k - 1][1] if start_k else ""
                    if not need and (not start_k or before in ("=", "(", "[", ":", "?")
                                     or (before == "," and stack and stack[-1][0] in ("(", "["))
                                     or (before == "return" and (start_k < 2 or toks[start_k - 2][1] != "."))):
                        continue
                    inner = toks[start_k + 1:k]
                    strs = [t for t in inner if t[0] == "str"]
                    if strs:
                        if len(inner) == 1 and inner[0][0] == "str":
                            key = inner[0][1]
                            if _ng(key):
                                raise Reject("computed_access", line=line, col=col, token=key,
                                             detail=f"string key {key!r}")
                            # 静的で NG でない文字列キーは通す（整数ガードは付けない）
                        else:
                            raise Reject("computed_access", line=line, col=col,
                                         token="".join(t[1] for t in inner if t[0] == "str"),
                                         detail="string concat key")
                    elif need:
                        guards.append((start, pos))
                elif need:
                    guards.append((start, pos))
            continue
        if kind != "id":
            continue
        ng = _ng(text)
        if ng:
            raise Reject(ng, line=line, col=col, token=text)
        if text == "document" and prev[1] != ".":
            # document はページが渡す作り物。document.createElement("canvas") の形だけ通す（他は実行時に何も無い）
            t2 = toks[k + 2] if k + 2 < len(toks) else ("", "", 0, 0)
            t3 = toks[k + 3] if k + 3 < len(toks) else ("", "", 0, 0)
            if not (nxt[1] == "." and t2[1] in ("createElement", "createElementNS") and t3[1] == "("):
                raise Reject("ng:document", line=line, col=col, token=text,
                             detail="document is only for document.createElement('canvas')")
        if text in REJECT_KEYWORDS:
            raise Reject("keyword:" + text, line=line, col=col, token=text)
        if prev[1] == ".":
            # NG の名前は上で弾いた。ここまで来た `.名前` / `THREE.名前` / `Math.名前` / `STAGE.名前` は通す
            base = toks[k - 2][1] if k >= 2 else ""
            if base in ("THREE", "Math", "document", "STAGE") and nxt[1] in ASSIGN_OPS:
                raise Reject("assign_host", line=line, col=col, token=text)
            continue
        if nxt[1] == ":" and prev[1] in ("{", ","):      # オブジェクトの key
            if text not in host_like and text not in seen:
                seen.add(text)
                names.append(text)
            continue
        if text in KEYWORDS:
            if text == "new" and nxt[0] != "id":
                raise Reject("new_not_name", line=line, col=col, token=nxt[1] or "")
            continue
        if text in host_like:
            if text in ("THREE", "Math", "scene", "camera", "document", "STAGE") or text in SAFE_BUILTINS:
                if nxt[1] in ASSIGN_OPS:
                    raise Reject("assign_host", line=line, col=col, token=text)
            continue
        if len(text) > 32:
            raise Reject("long_name", line=line, col=col, token=text)
        if text not in seen:
            seen.add(text)
            names.append(text)
    if stack:
        op, start, need, start_line, start_k = stack[-1]
        raise Reject("unbalanced", line=start_line, col=_col(body, start), token=op,
                     detail=f"unclosed {op}")
    chk = Checked(body, names, toks, guards)
    chk.repaired = repaired
    return chk


# ---- 落ちた行だけ外して、通る部分を残す（P 12/6 7:02: 1行のNGで全部捨てるとゼロ行のまま止まる） --------------------
_DECL = re.compile(r"\b(?:const|let|var|function)\s+([A-Za-z_$][\w$]*)")
_CONT_END = ("=", ",", "+", "-", "*", "/", "&&", "||", "?", ":", "(", ".", "=>")


def salvage(src: str, max_rounds: int = 80):
    """check に落ちたコードから、落ちた行（行ごとに決まる理由）を外す／つり合いが崩れたら手前で切って、
    通る一番大きい形を探す。→ (Checked, [(元の行番号, 外した行)]) か None。コメントは先に取り除く。"""
    if not isinstance(src, str):
        return None
    body = strip_comments(src.replace("\r\n", "\n").replace("\r", "\n"))
    if not body.strip():
        return None
    rows = list(enumerate(body.split("\n"), 1))
    dropped: list[tuple[int, str]] = []
    for _ in range(max_rounds):
        while rows and not rows[-1][1].strip():
            rows.pop()
        while rows and not rows[0][1].strip():
            dropped_blank = rows.pop(0)
        if not rows:
            return None
        try:
            chk = check("\n".join(t for _, t in rows))
            return (chk, dropped) if dropped else None
        except Reject as e:
            if e.code in ("too_big", "too_many_lines"):
                cut = max(1, int(len(rows) * 0.9))
                if cut >= len(rows):
                    cut = len(rows) - 1
                dropped += [(n, t) for n, t in rows[cut:] if t.strip()]
                rows = rows[:cut]
            elif e.code == "unbalanced" or not e.line or not 1 <= e.line <= len(rows):
                at = (e.line - 1) if e.line and 1 <= e.line <= len(rows) else len(rows) - 1
                dropped += [(n, t) for n, t in rows[at:] if t.strip()]
                rows = rows[:at]
                while rows and (not rows[-1][1].strip() or rows[-1][1].rstrip().endswith(_CONT_END)):
                    n, t = rows.pop()
                    if t.strip():
                        dropped.append((n, t))
            else:
                at = e.line - 1
                n, t = rows.pop(at)
                dropped.append((n, t))
                # 外した行で作った名前を使う後ろの行も外す（無い名前を触って、シーンが実行時に落ちんように）
                gone = set(_DECL.findall(t))
                k = at
                while k < len(rows) and gone:
                    if any(re.search(r"(?<![\w$.])" + re.escape(g) + r"(?![\w$])", rows[k][1]) for g in gone):
                        n2, t2 = rows.pop(k)
                        dropped.append((n2, t2))
                        gone |= set(_DECL.findall(t2))
                    else:
                        k += 1
    return None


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



def as_comment(line: str) -> str:
    """落ちた行を // でコメントアウトする。"""
    return "// " + (line or "")


def explain_reject(err) -> str:
    """次の手に出す一行（// は付けない）。どこがアカンかを短く。"""
    line = token = detail = None
    if isinstance(err, Reject):
        code, line, token, detail = err.code, err.line, err.token, err.detail
    elif isinstance(err, EditError):
        code = str(err)
    else:
        code = str(err or "rejected")
        if "@" in code:
            head, _, tail = code.rpartition("@")
            if head and (tail.isdigit() or tail == "end"):
                code = head
                line = int(tail) if tail.isdigit() else None
    shown = token or ""
    if len(shown) > 60:
        shown = shown[:57] + "..."

    def q(s: str) -> str:
        if not s:
            return ""
        if "\n" in s:
            s = s.split("\n", 1)[0] + "..."
        return "'" + s.replace("'", "\\'") + "'"

    if code == "no_edit":
        return "何も変わらんかった（EDIT も CODE も無かった）"
    if code == "too_long":
        return "書き込みが長すぎて途中で切れた"
    if code == "too_big":
        m = re.search(r"(\d+) bytes \(limit (\d+), (\d+) over\)", detail or "")
        if m:
            return f"大きすぎ: {m.group(1)} バイト（上限 {m.group(2)}、{m.group(3)} バイトオーバー）"
        return f"大きすぎ（上限 {MAX_BYTES} バイト）"
    if code == "too_many_lines":
        m = re.search(r"(\d+) lines \(limit (\d+), (\d+) over\)", detail or "")
        if m:
            return f"行数が多すぎ: {m.group(1)} 行（上限 {m.group(2)}、{m.group(3)} 行オーバー）"
        return f"行数が多すぎ（上限 {MAX_LINES} 行）"
    if code == "unbalanced":
        if detail and "unclosed" in str(detail):
            where = f"{line}行目の " if line else ""
            return f"括弧が合わん（{where}{token or '{'} に対応する閉じが無い）"
        if detail and "extra" in str(detail):
            where = f"{line}行目の " if line else ""
            return f"括弧が合わん（{where}{token} が余っとる）"
        where = f"{line}行目、" if line else ""
        return f"括弧が合わん（{where}対応する開き・閉じを見て）"
    if code == "string_url":
        return f"NG(string_url): {q(shown)} ← URLは使えん"
    if code == "string_tag":
        return f"NG(string_tag): {q(shown)} ← HTMLタグは使えん"
    if code.startswith("string_ng:"):
        name = code.split(":", 1)[1]
        return f"NG({name}): {q(shown) or name} ← この名前は使えん"
    if code == "string_literal":
        return f"NG(string_literal): {q(shown)} ← この文字列は使えん"
    if code == "computed_access":
        if detail and "concat" in str(detail):
            return "NG(computed_access): 文字列をつないで名前を引くのは使えん"
        if token and token != "[]":
            return f"NG(computed_access): [{q(shown)}] ← この文字列キーは使えん"
        return "NG(computed_access): この添字の引き方は使えん"
    if code == "template_literal":
        return "NG(template_literal): テンプレートリテラルは使えん"
    if code == "backslash":
        return "NG(backslash): バックスラッシュは使えん"
    if code.startswith("ng_text:") or code.startswith("ng:"):
        name = code.split(":", 1)[1]
        return f"NG({name}): {name} ← この名前は使えん"
    if code.startswith("keyword:"):
        name = code.split(":", 1)[1]
        return f"NG({name}): {name} ← 使えへん"
    if code == "new_not_name":
        return "new のあとは名前やないかん"
    if code == "assign_host":
        return f"{token or 'THREE / Math / scene / camera / STAGE'} への代入はできん"
    if code == "empty_code":
        return "CODE が空や"
    if code == "no_hunks":
        return "EDIT の @@ ハンクが無かった"
    if code == "text_before_hunk":
        return "@@ の前に本文が来とる（ハンクが読めん）"
    if code == "bad_range":
        return "@@ の行番号が今のコードに合わん"
    if code == "bad_insert":
        return "@@ insert after の行番号が今のコードに合わん"
    if code == "overlap":
        return "@@ ハンクの範囲が重なっとる"
    if code == "delete_with_lines":
        return "@@ delete に本文は要らん"
    if code == "unclosed_string":
        return f"{line}行目の文字列が閉じとらん" if line else "文字列が閉じとらん"
    if code == "empty":
        return "コードが空や"
    loc = f"{line}行目、" if line else ""
    tokp = (q(shown) + " ") if shown else ""
    return f"NG({code}): {loc}{tokp}← これアカン"


def _parse_hunks_loose(lines: list[str]) -> list[tuple[str, int, int, list[str]]]:
    """apply_edit と同じ読み方。範囲の検査はしない（フィードバック用）。"""
    hunks: list[tuple[str, int, int, list[str]]] = []
    for ln in lines or []:
        m = _HUNK.match(ln.strip())
        if m:
            op = re.sub(r"\s+", " ", m.group(1).lower())
            a = int(m.group(2))
            b = int(m.group(3) or a)
            hunks.append((op, a, b, []))
        elif hunks:
            op, a, b, body = hunks[-1]
            body.append(ln)
    return hunks


def feedback_rows(old: str, edit_lines: list[str] | None, mode: str | None, err) -> list[dict]:
    """落ちた編集を、今のコードの入る位置に // で差し込んだ行のリスト。
    {no: 今のコードの行番号 or None（コメント行）, text: その行}。piece['code'] には入れない。"""
    old_lines = (old or "").split("\n") if (old or "").strip() else []
    notes: dict[int, list[str]] = {}

    def add(after: int, texts: list[str]) -> None:
        after = max(0, min(after, len(old_lines)))
        notes.setdefault(after, []).extend(texts)

    reason = as_comment(explain_reject(err))
    lines = list(edit_lines or [])
    mode = (mode or "edit").lower()
    err_line = err.line if isinstance(err, Reject) else None

    is_no_edit = (str(err) == "no_edit") or (isinstance(err, Reject) and err.code == "no_edit")
    if is_no_edit or not any(x.strip() for x in lines):
        add(len(old_lines), [reason])
        return _merge_feedback(old_lines, notes)

    is_code = mode == "code" or not any(_HUNK.match((l or "").strip()) for l in lines)
    if is_code:
        comments = [as_comment(l) for l in lines]
        placed = False
        out_c = []
        for i, c in enumerate(comments, 1):
            out_c.append(c)
            if err_line == i:
                out_c.append(reason)
                placed = True
        if not placed:
            out_c.append(reason)
        add(0, out_c)
        return _merge_feedback(old_lines, notes)

    hunks = _parse_hunks_loose(lines)
    if not hunks:
        add(len(old_lines), [as_comment(l) for l in lines if l.strip()] + [reason])
        return _merge_feedback(old_lines, notes)

    # どのハンクにエラー行が属するかを、apply できたときだけ new の行番号で見る
    mapped = None
    try:
        new, _info = apply_edit(old or "", lines, "edit")
        if err_line:
            # new の err_line が、どの hunk の body に当たるかは粗く：各 hunk の body を順に見る
            mapped = err_line
    except EditError:
        new = None

    placed = False
    for op, a, b, body in hunks:
        comments = [as_comment(l) for l in body]
        # replace / delete は対象範囲の直前、insert after はその行の直後
        after = a if op == "insert after" else max(0, a - 1)
        chunk = list(comments)
        # エラー行がこの body の中なら、その直後に理由を置く
        if err_line and new is not None and not placed and comments:
            # 分からんときは最初のハンクの末尾に理由を置く（後でまとめて）
            pass
        add(after, chunk)
    # 理由は最初の差し込みの末尾へ
    if notes:
        first = min(notes)
        notes[first].append(reason)
    else:
        add(len(old_lines), [reason])
    return _merge_feedback(old_lines, notes)


def _merge_feedback(old_lines: list[str], notes: dict[int, list[str]]) -> list[dict]:
    out: list[dict] = []
    n = len(old_lines)
    for i in range(0, n + 1):
        for t in notes.get(i, []):
            out.append({"no": None, "text": t})
        if i < n:
            out.append({"no": i + 1, "text": old_lines[i]})
    return out


def format_feedback(rows: list[dict], numbered: bool = True) -> str:
    """Mac 用は numbered（コメント行は行番号なし）。PC 用は字下げだけ落とす。"""
    if not rows:
        return ""
    out = []
    if numbered:
        for r in rows:
            text = r.get("text") or ""
            no = r.get("no")
            if no is None:
                out.append("     " + text)
            else:
                out.append(f"{int(no):3d}| {text}")
        return "\n".join(out)
    for r in rows:
        text = r.get("text") or ""
        out.append(text.strip() if r.get("no") is not None else text)
    return "\n".join(x for x in out if x != "")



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


def _stage_modes(body: str) -> tuple[bool, bool]:
    clean = strip_comments(body or "")
    has_shader = bool(re.search(r"\bSTAGE\s*\.\s*shader\s*\(", clean))
    has_c2d = bool(re.search(r"\bSTAGE\s*\.\s*(?:canvas2d|fade|glow|clear)\s*\(", clean))
    return has_shader, has_c2d


def summary_ja(body: str | None) -> str:
    """「コードには箱3つと球1つ、ライト1つ」「コードには2Dキャンバスとシェーダーのハイブリッド」。"""
    b = body or ""
    c = counts(b)
    has_shader, has_c2d = _stage_modes(b)
    parts: list[str] = []
    if has_shader and has_c2d:
        parts.append("2Dキャンバスとシェーダーのハイブリッド")
    elif has_shader:
        parts.append("フラグメントシェーダー")
    elif has_c2d:
        parts.append("2Dキャンバス描画")
    geo: dict[str, int] = {}
    for g in GEOMETRIES:
        if c.get(g):
            geo[JA_GEOM[g]] = geo.get(JA_GEOM[g], 0) + c[g]
    lights = sum(c.get(x, 0) for x in LIGHTS)
    if not parts and not geo and not lights:
        return "まだ何もありません"
    for k, v in geo.items():
        parts.append(f"{k}{v}つ")
    s = "と".join(parts) or "形はまだ無し"
    if lights:
        s += f"、ライト{lights}つ"
    return "コードには" + s


def summary_en(body: str | None) -> list[str]:
    """カードの文字版用（ASCII）。"""
    b = body or ""
    c = counts(b)
    has_shader, has_c2d = _stage_modes(b)
    items: list[str] = []
    if has_shader and has_c2d:
        items.append("hybrid 2d+shader")
    elif has_shader:
        items.append("glsl shader")
    elif has_c2d:
        items.append("canvas 2d")
    items.extend(f"{g[:-8].lower()} x{c[g]}" for g in GEOMETRIES if c.get(g))
    lights = sum(c.get(x, 0) for x in LIGHTS)
    rows = []
    cur = ""
    for g in items:
        if cur and len(cur) + 2 + len(g) > 36:
            rows.append(cur)
            cur = g
        else:
            cur = f"{cur}, {g}" if cur else g
    if cur:
        rows.append(cur)
    if lights:
        rows.append(f"lights x{lights}")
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
