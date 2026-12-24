#!/usr/bin/env python3
"""転写の検査（coop_code.check）の試験。抜け道の試みをたくさん。"""
from __future__ import annotations

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import coop_code as C  # noqa: E402

def _page_parse(wrapped: str):
    """ページと同じ new Function(...). 通れば None。osascript が無ければ 'no-jxa'。"""
    import shutil, subprocess, tempfile
    if not shutil.which("osascript"):
        return "no-jxa"
    with tempfile.NamedTemporaryFile("w", suffix=".js", delete=False) as f:
        f.write(wrapped)
        path = f.name
    r = subprocess.run(
        ["osascript", "-l", "JavaScript", "-e",
         'ObjC.import("Foundation"); var src=$.NSString.stringWithContentsOfFileEncodingError(%s,4,null).js; try { new Function("THREE","scene","camera","Math","document", src); "OK"; } catch (e) { "ERR " + e.name + ": " + e.message; }' % (repr(path))],
        capture_output=True, text=True)
    out = (r.stdout or "").strip()
    if out == "OK":
        return None
    return out or (r.stderr or "osascript failed")



OK_SRC = """// a snowman
const white = new THREE.MeshStandardMaterial({ color: 0xffffff, roughness: 0.6 });
const parts = [];
for (let i = 0; i < 3; i++) {
  const ball = new THREE.Mesh(new THREE.SphereGeometry(0.75 - i * 0.2, 32, 20), white);
  ball.position.set(0, -0.4 + i * 0.95, 0);
  scene.add(ball);
  parts.push(ball);
}
/* the nose */
const nose = new THREE.Mesh(new THREE.ConeGeometry(0.07, 0.4, 16), new THREE.MeshStandardMaterial({ color: '#ff8800' }));
nose.rotation.x = Math.PI / 2;
scene.add(nose);
const sun = new THREE.PointLight(0xffeeaa, 1.2, 20);
sun.position.set(2, 4, 3);
scene.add(sun);
camera.position.set(0, 2.5, 7);
camera.lookAt(0, 0.5, 0);
parts.forEach(function (p) { p.castShadow = true; });
return function update(t, dt) {
  parts[2].rotation.y = Math.sin(t) * 0.3;
  for (const p of parts) { p.position.x = Math.cos(t + p.position.y) * 0.05; }
};
"""

# (説明, コード) — どれも弾かれないといけない
BYPASS = [
    # 3D/HTML 文字とフォント（fillText は通して実行時に X へ）
    ("TextGeometry", "const g = new THREE.TextGeometry(1);"),
    ("FontLoader", "const l = new THREE.FontLoader();"),
    ("Font", "const f = new THREE.Font(1);"),
    ("TTFLoader", "const l = new THREE.TTFLoader();"),
    ("CSS2DRenderer", "const r = new THREE.CSS2DRenderer();"),
    ("CSS3DObject", "const o = new THREE.CSS3DObject(1);"),
    ("CSS2DObject bare", "const o = CSS2DObject;"),
    ("document except createElement", "document.body;"),
    ("document alias", "const d = document;"),
    ("document.createElement is called, not just named", "const e = document.createElement;"),
    ("document assigned", "document = 1;"),
    ("document member assigned", "document.createElement = f;"),
    ("TextureLoader", "const l = new THREE.TextureLoader();"),
    ("ImageLoader", "const l = new THREE.ImageLoader();"),
    ("any Loader", "const l = new THREE.ObjectLoader();"),
    ("custom loader name", "const l = new THREE.GLTFLoader();"),
    ("svg string", "const s = 'data:image/svg+xml,<svg></svg>';"),
    ("data uri", 'const u = "data:text/html,x";'),
    # ネット・脱出・動的コード
    ("fetch", "fetch(1);"),
    ("XMLHttpRequest", "const x = new XMLHttpRequest();"),
    ("WebSocket", "const w = new WebSocket(1);"),
    ("EventSource", "const e = new EventSource(1);"),
    ("import()", "import(1);"),
    ("importScripts", "importScripts(1);"),
    ("navigator", "navigator.sendBeacon(1);"),
    ("location", "location.href;"),
    ("window", "window.x;"),
    ("globalThis", "globalThis.x;"),
    ("self", "self.x;"),
    ("frames", "frames.x;"),
    ("postMessage", "postMessage(1);"),
    ("Worker", "const w = new Worker(1);"),
    ("eval", "eval(1);"),
    ("Function", "Function(1)();"),
    ("new Function", "const f = new Function(1);"),
    ("constructor", "const F = scene.constructor;"),
    ("constructor via arrow", "const F = (() => 1).constructor;"),
    ("__proto__", "const p = scene.__proto__;"),
    ("prototype", "THREE.Mesh.prototype.x = 1;"),
    ("setTimeout", "setTimeout(f, 1);"),
    ("setInterval", "setInterval(f, 1);"),
    ("requestAnimationFrame", "requestAnimationFrame(f);"),
    ("localStorage", "localStorage.x = 1;"),
    ("cookie", "const c = x.cookie;"),
    ("String.fromCharCode", "const s = String.fromCharCode(102, 101);"),
    ("fromCharCode on anything", "const s = x.fromCharCode(102);"),
    ("atob", "atob(1);"),
    ("btoa", "btoa(1);"),
    ("unescape", "unescape(1);"),
    ("decodeURIComponent", "decodeURIComponent(1);"),
    ("template literal", "const s = `${1}`;"),
    ("plain template", "const s = `x`;"),
    ("computed string key", "const f = scene['constructor'];"),
    ("computed concat inside array", "const lines = ['a', scene['fe' + 'tch']];"),
    ("computed concat after array", "const f = ['a','b']['con' + 'structor'];"),
    ("computed concat", "const f = scene['fe' + 'tch'];"),
    ("string literal word", "const s = 'fetch';"),
    ("backslash escape", "const s = '\\u0066';"),
    ("unicode escape ident", "const \\u0066etch = 1;"),
    ("non-ascii", "const x = 1; // ok\nconst y = '\u3042';"),
    ("this", "this.x = 1;"),
    ("class", "class A {}"),
    ("do", "do {} while (true);"),
    ("try", "try { x(); } catch (e) {}"),
    ("with", "with (scene) { x; }"),
    ("delete", "delete scene.x;"),
    ("async", "const f = async function () {};"),
    ("await", "await x;"),
    ("arguments", "const a = arguments;"),
    ("spread", "f(...xs);"),
    ("optional chaining", "scene?.x;"),
    ("assign THREE member", "THREE.Mesh = 1;"),
    ("assign Math member", "Math.random = f;"),
    ("assign Math", "Math = 1;"),
    ("unknown THREE member", "const r = new THREE.WebGLRenderer();"),
    ("new with expression", "const m = new (f)();"),
    ("new number", "const m = new 1;"),
    ("getter key", "const o = { constructor: 1 };"),
    ("call/apply/bind", "f.call(1);"),
    ("bind", "const g = f.bind(1);"),
    ("toString", "const s = f.toString();"),
    ("Object", "Object.keys(scene);"),
    ("Reflect", "Reflect.get(scene, 1);"),
    ("Proxy", "const p = new Proxy(1, 2);"),
    ("unbalanced but repaired body still holds NG name", "scene.add((fetch);"),
    ("regex literal", "const r = /fetch/.source;"),
    ("bigint", "const n = 10n;"),
    ("dollar name", "const $x = 1;"),
    ("too big", "const a = 1;\n" * (C.MAX_BYTES // 5)),
    ("empty", "// nothing\n"),
    ("hidden in comment then code", "/* fetch */ fetch(1);"),
    ("unclosed comment hides nothing", "const a = 1; /* fetch(1);"),
    # 12/5 19:13 追加の NG（NG リスト方式にしたので、許可リスト外れで落ちていたものを名前で止める）
    ("sendBeacon bare", "x.sendBeacon(1);"),
    ("BroadcastChannel", "const b = new BroadcastChannel(1);"),
    ("RTCPeerConnection", "const r = new RTCPeerConnection();"),
    ("generateShapes (text outlines)", "const s = f.generateShapes(1, 2);"),
    ("TextBufferGeometry", "const g = new THREE.TextBufferGeometry(1);"),
    ("TextMesh", "const g = new TextMesh();"),
    ("FontFace", "const f = new FontFace(1, 2);"),
    ("fontSize name", "const fontSize = 3;"),
    ("AsyncFunction", "const f = AsyncFunction;"),
    ("sendBeacon via navigator", "navigator.sendBeacon(1);"),
    ("SVGRenderer", "const r = new THREE.SVGRenderer();"),
    ("HTMLMesh", "const r = new THREE.HTMLMesh(1);"),
    ("ownerDocument", "const d = x.ownerDocument;"),
    ("domElement", "const d = x.domElement;"),
    ("typo-squat hiding in object key", "const o = { fetch: 1 };"),
    ("fetch as property", "x.fetch(1);"),
    ("eval as property", "x.eval(1);"),
]



# 以前は許可リストに無くて落ちていた、害のない three.js / JS（NG リスト方式では通る）
HARMLESS = [
    ("THREE.Clock-free helper: ArrowHelper", "scene.add(new THREE.ArrowHelper(new THREE.Vector3(0, 1, 0), new THREE.Vector3(0, 0, 0), 1, 0xff0000));"),
    ("GridHelper + AxesHelper", "scene.add(new THREE.GridHelper(10, 10));\nscene.add(new THREE.AxesHelper(2));"),
    ("BufferGeometry + attribute (no typed array)", "const g = new THREE.BufferGeometry();\ng.setFromPoints([new THREE.Vector3(0, 0, 0), new THREE.Vector3(1, 1, 0)]);\nscene.add(new THREE.Line(g, new THREE.LineBasicMaterial({ color: 0x00ff00 })));"),
    ("PolyhedronGeometry / MeshMatcap-free", "const m = new THREE.Mesh(new THREE.PolyhedronGeometry([1, 1, 1, -1, -1, 1, -1, 1, -1, 1, -1, -1], [2, 1, 0, 0, 3, 2, 1, 3, 0, 2, 3, 1], 1, 0), new THREE.MeshDepthMaterial());\nscene.add(m);"),
    ("Clock-style math: THREE.MathUtils.lerp, Math.cbrt, Math.sinh", "const a = THREE.MathUtils.lerp(0, 1, 0.5) + Math.cbrt(8) + Math.sinh(1) + Math.log2(8) + Math.fround(1.5);"),
    ("Math.clz32 / Math.atanh", "const a = Math.clz32(1) + Math.atanh(0.5);"),
    ("AnimationMixer-free: Raycaster math", "const r = new THREE.Raycaster();\nr.set(new THREE.Vector3(0, 0, 0), new THREE.Vector3(0, 1, 0));"),
    ("Plane / Ray / Sphere / Triangle", "const p = new THREE.Plane(new THREE.Vector3(0, 1, 0), 0);\nconst s = new THREE.Sphere(new THREE.Vector3(), 1);\nconst t = new THREE.Triangle();"),
    ("Matrix3 / Vector4 / Cylindrical", "const m = new THREE.Matrix3();\nconst v = new THREE.Vector4(1, 2, 3, 4);\nconst c = new THREE.Cylindrical(1, 0, 0);"),
    ("less common Object3D members", "const g = new THREE.Group();\ng.updateMatrixWorld(true);\ng.getWorldQuaternion(new THREE.Quaternion());\ng.getWorldScale(new THREE.Vector3());\ng.layers.set(0);"),
    ("less common geometry members", "const g = new THREE.BoxGeometry(1, 1, 1);\ng.computeVertexNormals();\ng.translate(0, 1, 0);\ng.rotateX(1);\ng.scale(1, 2, 1);\ng.center();\ng.computeBoundingBox();"),
    ("material members", "const m = new THREE.MeshStandardMaterial({ color: 0x336699, metalness: 0.2, roughness: 0.4, emissive: 0x110000 });\nm.envMapIntensity = 1;\nm.polygonOffset = true;\nm.blending = THREE.AdditiveBlending;\nm.depthTest = false;"),
    ("PolarGridHelper / BoxHelper / CameraHelper-free", "scene.add(new THREE.PolarGridHelper(5, 8));"),
    ("Float arrays via map/sort/join-free methods", "const xs = [3, 1, 2];\nxs.sort(function (a, b) { return a - b; });\nconst ys = xs.concat([4]).map(function (v) { return v * 2; });\nconst z = ys.lastIndexOf(2) + ys.length;"),
    ("number methods", "const a = (1.5).toFixed(1);\nconst b = Math.max(1, 2).toExponential();"),
    ("Object3D fog + background colour", "scene.fog = new THREE.FogExp2(0x000000, 0.02);\nscene.background = new THREE.Color(0x101020);"),
    ("RectAreaLight / LightProbe", "scene.add(new THREE.RectAreaLight(0xffffff, 1, 2, 2));"),
    ("new on a free name (shadowed by let, fails safely in the page)", "const m = new foo();"),
    ("new Map is the real builtin (not let-pinned)", "const m = new Map();"),
    ("local helper constructor-style call", "function make(c) { return new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1), new THREE.MeshBasicMaterial({ color: c })); }\nscene.add(make(0xff0000));"),
    # P 12/5 19:25: 危なくない画像・テクスチャ・canvas・音・シーンの parent は通す
    ("CanvasTexture + canvas 2D", "const c = new OffscreenCanvas(32, 32);\nconst g = c.getContext(2);\ng.fillRect(0, 0, 32, 32);\nconst t = new THREE.CanvasTexture(c);\nconst m = new THREE.Mesh(new THREE.PlaneGeometry(1, 1), new THREE.MeshBasicMaterial({ map: t }));\nscene.add(m);"),
    ("fillText / strokeText / measureText (drawn as X at runtime)", "const c = new OffscreenCanvas(32, 32);\nconst g = c.getContext(2);\ng.fillText('hello', 2, 10);\ng.strokeText('hi', 2, 20);\nconst w = g.measureText('ab');\nconst t = new THREE.CanvasTexture(c);\nscene.add(new THREE.Mesh(new THREE.PlaneGeometry(1, 1), new THREE.MeshBasicMaterial({ map: t })));"),
    ("DataTexture + Texture", "const t = new THREE.DataTexture(1, 2, 2);\nconst u = new THREE.Texture();\nconst m = new THREE.MeshStandardMaterial({ map: t, envMap: u, normalMap: u, bumpMap: u, alphaMap: u });"),
    ("Sprite + SpriteMaterial", "scene.add(new THREE.Sprite(new THREE.SpriteMaterial({ color: 0xffffff })));"),
    ("drawImage / getImageData / putImageData / createImageBitmap", "const c = new OffscreenCanvas(8, 8);\nconst g = c.getContext(2);\ng.fillRect(0, 0, 8, 8);\nconst d = g.getImageData(0, 0, 8, 8);\ng.putImageData(d, 0, 0);\ng.drawImage(c, 0, 0);\ncreateImageBitmap(c);"),
    ("new Image and ImageData", "const i = new Image();\nconst d = new ImageData(8, 8);"),
    ("ShaderMaterial empty + onBeforeCompile name", "const m = new THREE.ShaderMaterial({});\nm.onBeforeCompile = f;"),
    ("WebGLRenderTarget", "const r = new THREE.WebGLRenderTarget(64, 64);"),
    ("Audio / AudioContext / AudioListener (sound does not go to the stream)", "const a = new AudioContext();\nconst l = new THREE.AudioListener();\ncamera.add(l);\nconst s = new THREE.Audio(l);"),
    ("scene graph parent", "const g = new THREE.Group();\nscene.add(g);\nconst p = g.parent;"),
    ("Date / Array / console / JSON are real builtins", "const d = Date.now();\nconst xs = Array.from(1);\nconsole.log(1);\nJSON.parse(1);"),
    ("createObjectURL / Blob", "const u = URL.createObjectURL(b);"),
    ("mesh events", "g.addEventListener(1, f);\ng.removeEventListener(1, f);"),
    ("Path2D and canvas name", "const p = new Path2D();\nconst canvas = new OffscreenCanvas(4, 4);"),
    ("Lensflare", "scene.add(new THREE.Lensflare());"),
    # P 12/6: document は createElement('canvas') だけ。要素の文字の口は、ページが作り物の document しか渡さないので塞がっている
    ("document.createElement canvas", "const c = document.createElement('canvas');\nc.width = 64;\nc.height = 64;\nconst g = c.getContext('2d');\ng.fillRect(0, 0, 8, 8);\nconst t = new THREE.CanvasTexture(c);"),
    ("document.createElementNS", "const c = document.createElementNS('x', 'canvas');"),
    ("innerHTML / textContent names are not NG now", "const o = { innerText: 1, textContent: 2 };\no.innerHTML = 3;"),
    # P 12/5 20:25: ふつうの文字列、typed array、添字、top、group キーは通す
    ("string key via THREE (Mesh is not NG)", "const f = THREE['Mesh'];"),
    ("ordinary strings: color, name, linear", "const m = new THREE.MeshStandardMaterial({ color: '#ff8800', name: 'hull', blending: 'linear' });"),
    ("string array", "const lines = ['a','b'];"),
    ("nested string arrays", "const rows = [['a','b'], ['c','d']];"),
    ("double-quoted hello", 'const s = "hello";'),
    ("shader string with compare and // comment", "const m = new THREE.ShaderMaterial({ vertexShader: 'void main() { if (x < 1.0) gl_Position = vec4(1.0); }', fragmentShader: 'void main() { // color  gl_FragColor = vec4(1.0); }' });"),
    ("Float32Array + BufferAttribute + string key position", "const g = new THREE.BufferGeometry();\nconst pos = new Float32Array([0, 0, 0, 1, 1, 0]);\ng.setAttribute('position', new THREE.BufferAttribute(pos, 3));\nconst arr = g.attributes;"),
    ("computed ident and i*3", "const parts = [1, 2, 3];\nconst a = parts[i];\nconst b = positions[i * 3];"),
    ("local and property top", "const top = 1;\nconst g = new THREE.Group();\ng.top = top;\ng.position.y = top;"),
    ("object key group", "const o = { group: 1 };\nconst g = new THREE.Group();\nscene.add(g);"),
    ("userData + background + AdditiveBlending", "scene.background = new THREE.Color('#101020');\nconst m = new THREE.MeshStandardMaterial({ color: 0xffffff });\nm.blending = THREE.AdditiveBlending;\nconst g = new THREE.Group();\ng.userData.speed = 1;"),
]


class Checker(unittest.TestCase):
    def test_good_module_passes_and_comments_are_stripped(self):
        c = C.check(OK_SRC)
        self.assertNotIn("snowman", c.body)
        self.assertNotIn("the nose", c.body)
        self.assertIn("white", c.names)
        for host in C.HOST_PARAMS:
            self.assertNotIn(host, c.names)
        w = c.wrapped()
        self.assertTrue(w.startswith('"use strict";\n' + C.TEXT_MASK_JS + C.IX_GUARD + 'let '))
        self.assertIn("{\n" + c.body + "\n}", w)
        self.assertIn("replace(/[^\\s]/g, 'X')", C.TEXT_MASK_JS)

    def test_unclosed_and_mismatched_brackets_are_repaired_not_rejected(self):
        cases = {
            "scene.add((1);": "scene.add((1));",
            "scene.add(1));": "scene.add(1);",
            "const a = [1, 2;\nscene.add(a);": "const a = [1, 2];\nscene.add(a);",
            "function f() {\n  const x = 1;\n": "function f() {\n  const x = 1;\n}",
            "scene.add(new THREE.Mesh(new THREE.BoxGeometry(1, 1, 1),\n  new THREE.MeshBasicMaterial({ color: 1 })": None,
        }
        for src, want in cases.items():
            with self.subTest(src):
                c = C.check(src)
                self.assertTrue(c.repaired)
                self.assertEqual(c.body.count("\n") >= src.count("\n"), True)
                if want:
                    self.assertTrue(c.body.replace(";", "").replace("\n", "").replace(" ", "")
                                    .startswith(want.replace(";", "").replace("\n", "").replace(" ", "")[:8]))
                # 直した本文は閉じている
                self.assertFalse(C.repair_brackets(c.body, c.toks) != c.body)
        self.assertFalse(C.check("scene.add(1);").repaired)

    def test_repair_does_not_open_a_way_past_the_ng_list(self):
        for src in ("scene.add((fetch);", "x = [window;", "function f() { document.cookie", "a(b]); fetch(1"):
            with self.subTest(src):
                with self.assertRaises(C.Reject):
                    C.check(src)

    def test_all_bypass_attempts_rejected(self):
        for why, src in BYPASS:
            with self.subTest(why):
                try:
                    c = C.check(src)
                except C.Reject:
                    continue
                if why == "unclosed comment hides nothing":
                    self.assertNotIn("fetch", c.body)
                    continue
                self.fail(f"{why}: passed the checker: {src!r}")

    def test_every_free_name_is_pinned_locally(self):
        # 自由な名前（window にある名前でも）は let で閉じ込められる: name / open / status / closed など
        c = C.check("const a = name;\nlet b = status;\nscene.add(b);")
        self.assertIn("name", c.names)
        self.assertIn("status", c.names)
        self.assertTrue(c.wrapped().startswith('"use strict";\n' + C.TEXT_MASK_JS + C.IX_GUARD + 'let a, name, b, status;'))

    def test_numeric_index_and_colour_strings_ok(self):
        C.check("const m = new THREE.MeshBasicMaterial({ color: '#ff0000' });\nconst xs = [1, 2];\nconst y = xs[1];")
        C.check("const c = new THREE.Color('#abc');")

    def test_reject_reasons_name_the_thing(self):
        with self.assertRaises(C.Reject) as cm:
            C.check("const t = new THREE.TextGeometry(1);")
        self.assertIn("TextGeometry", str(cm.exception))
        with self.assertRaises(C.Reject) as cm:
            C.check("const f = scene['constructor'];")
        self.assertIn("string", str(cm.exception))

    def test_variable_index_is_guarded_to_integers(self):
        # robots[i] は通る。ただし実行時に __ix で「整数だけ」に絞る（文字列キーで constructor 等に届かない）
        for src in ("const f = scene[k];", "const f = g()[k];", "const f = parts[1 + i];", "const a = [1];\nconst b = a[a.length - 1];"):
            with self.subTest(src):
                c = C.check(src)
                self.assertTrue(c.guards)
                self.assertIn("__ix(", c.wrapped())
        self.assertNotIn("__ix(", C.check("const a = [1, 2];\nconst b = a[1];").wrapped().split(C.IX_GUARD, 1)[1])
        for src in ("const __ix = 1;", "const f = Number;", "const x = a.constructor;", "a.__proto__ = 1;", "const f = a[];"):
            with self.subTest(src), self.assertRaises(C.Reject):
                C.check(src)

    def test_realistic_robot_parade_modules_pass(self):
        here = Path(__file__).resolve().parent
        for name in ("robot_parade_sample.js", "robot_parade_sample2.js"):
            with self.subTest(name):
                c = C.check((here / name).read_text())
                self.assertIn("userData", c.body)
                self.assertTrue(c.guards)

    def test_mac_skeleton_passes(self):
        import manzai_coop as M
        C.check(M.CONTRACT.split("Skeleton:\n", 1)[1])

    def test_write_module_refuses_unchecked(self):
        import tempfile
        with tempfile.TemporaryDirectory() as td:
            with self.assertRaises(C.Reject):
                C.write_module(td, "fetch(1);")
            self.assertFalse(C.module_path(td).exists())
            sig = C.write_module(td, C.check(OK_SRC).body)
            self.assertEqual(C.module_path(td).read_text(), C.check(OK_SRC).body + "\n")
            self.assertEqual(sig, C.sig_of(C.module_path(td).read_text()))

    def test_edits_are_deterministic(self):
        old = "a1\na2\na3\na4\na5"
        new, info = C.apply_edit(old, ["@@ replace 2-3", "b2", "@@ insert after 5", "b6", "@@ delete 1"], "edit")
        self.assertEqual(new, "b2\na4\na5\nb6")
        self.assertEqual(info["added"], ["b2", "b6"])
        self.assertEqual(info["removed"], 3)
        for bad in (["@@ replace 4-9", "x"], ["@@ replace 2-3", "x", "@@ delete 3"], ["x"], [], ["@@ insert after 9", "x"],
                    ["@@ delete 1", "junk"]):
            with self.subTest(bad), self.assertRaises(C.EditError):
                C.apply_edit(old, bad, "edit")
        new, info = C.apply_edit(old, ["x1", "x2"], "code")
        self.assertEqual(new, "x1\nx2")

    def test_summaries(self):
        body = C.check(OK_SRC).body
        self.assertEqual(C.summary_ja(body), "コードには球1つと円すい1つ、ライト1つ")
        self.assertEqual(C.summary_ja(""), "まだ何もありません")
        rows = C.summary_en(body)
        self.assertIn("sphere x1, cone x1", rows[0])
        self.assertTrue(rows[-1].endswith("moves"))
        self.assertTrue(all(r.isascii() for r in rows))

    def test_fnv_matches_rust(self):
        self.assertEqual(C.fnv1a_64(b"a"), 0xaf63dc4c8601ec8c)

    def test_page_deny_list_matches_checker(self):
        # ページ（index.html）の凍結コピーは、チェッカーと同じ NG リストで作る（許可リストは持たない）
        import json
        html = (Path(__file__).resolve().parent.parent / "assets" / "browser_src" / "index.html").read_text()
        self.assertNotIn("THREE_ALLOWED", html)
        self.assertNotIn("MATH_ALLOWED", html)
        self.assertIn("var NG_NAMES = " + json.dumps(sorted(C.NG_NAMES)) + ";", html)
        self.assertIn("var NG_PATTERN_SRC = " + json.dumps(list(C.NG_PATTERN_SRC)) + ";", html)
        self.assertIn("var NG_PATTERN_SRC_I = " + json.dumps(list(C.NG_PATTERN_SRC_I)) + ";", html)
        self.assertIn("SAFE_THREE = frozenCopy(THREE)", html)
        self.assertIn(C.TEXT_MASK_JS, html)
        self.assertIn("CanvasRenderingContext2D", C.TEXT_MASK_JS)
        self.assertIn("OffscreenCanvasRenderingContext2D", C.TEXT_MASK_JS)

    def test_page_hands_model_code_a_canvas_only_document(self):
        html = (Path(__file__).resolve().parent.parent / "assets" / "browser_src" / "index.html").read_text()
        self.assertIn('new Function("THREE", "scene", "camera", "Math", "document", "STAGE", src)', html)
        self.assertIn("fn(SAFE_THREE, root, camera, SAFE_MATH, SAFE_DOC, stageCtx.api)", html)
        self.assertIn('throw new TypeError("only canvas")', html)
        self.assertEqual(C.HOST_PARAMS, ("THREE", "scene", "camera", "Math", "document", "STAGE"))

    def test_no_allow_list_left(self):
        for name in ("THREE_MEMBERS", "MATH_MEMBERS", "PROPS", "ALLOWED_KEYWORDS"):
            self.assertFalse(hasattr(C, name), name)

    def test_harmless_three_calls_not_on_the_old_allow_list_now_pass(self):
        for why, src in HARMLESS:
            with self.subTest(why):
                C.check(src)

    def test_ng_list_still_covers_what_was_ng_before(self):
        for n in ("TextGeometry", "FontLoader", "CSS2DRenderer",
                  "TextureLoader", "fetch", "XMLHttpRequest", "WebSocket", "EventSource",
                  "import", "importScripts", "Worker", "eval", "Function", "constructor", "__proto__", "prototype",
                  "setTimeout", "setInterval", "window", "globalThis", "localStorage", "cookie", "WebGLRenderer", "Number", "TypeError",
                  "generateShapes", "FontFace", "HTMLMesh", "fromCharCode", "domElement", "ownerDocument"):
            with self.subTest(n):
                self.assertIsNotNone(C._ng(n), n)

    def test_ng_names_do_not_catch_ordinary_names(self):
        for n in ("mesh", "robot", "arm", "leg", "wheelRadius", "speed", "phase", "color", "light", "angle", "context",
                  "easeFunction", "frontWheel", "time", "bounce", "textile_unused_ok",
                  "canvas", "texture", "sprite", "audio", "image", "parent", "top", "group", "background", "attributes", "userData"):
            with self.subTest(n):
                self.assertIsNone(C._ng(n), n)




    def test_fill_text_names_are_allowed(self):
        for n in ("fillText", "strokeText", "measureText", "fill_text", "stroke_text"):
            with self.subTest(n):
                self.assertIsNone(C._ng(n), n)

    def test_text_geometry_and_fonts_still_rejected(self):
        for why, src in (
            ("TextGeometry", "const g = new THREE.TextGeometry(1);"),
            ("FontLoader", "const l = new THREE.FontLoader();"),
            ("Font", "const f = new THREE.Font(1);"),
            ("HTMLMesh", "const m = new THREE.HTMLMesh(1);"),
        ):
            with self.subTest(why):
                with self.assertRaises(C.Reject):
                    C.check(src)

    def test_safe_builtins_are_not_let_pinned(self):
        c = C.check("const a = new Float32Array(3);\nconst m = new Map();\nconst d = Date.now();")
        for n in ("Float32Array", "Map", "Date"):
            self.assertNotIn(n, c.names, n)

    def test_reject_carries_line_col_token(self):
        with self.assertRaises(C.Reject) as cm:
            C.check("const x = 1;\nfetch(1);")
        e = cm.exception
        self.assertEqual(e.code, "ng:fetch")
        self.assertEqual(e.token, "fetch")
        self.assertEqual(e.line, 2)
        self.assertIsInstance(e.col, int)
        self.assertGreaterEqual(e.col, 1)
        self.assertIn("fetch", str(e))

    def test_url_and_tag_strings_rejected_ordinary_ok(self):
        C.check("const s = 'linear';")
        with self.assertRaises(C.Reject) as cm:
            C.check("const s = 'https://example.com/x.png';")
        self.assertEqual(cm.exception.code, "string_url")
        self.assertIn("https://example.com/x.png", cm.exception.token)
        with self.assertRaises(C.Reject) as cm:
            C.check("const s = '<script>x</script>';")
        self.assertEqual(cm.exception.code, "string_tag")
        self.assertTrue(C.explain_reject(cm.exception).startswith("NG(string_tag):"))

    def test_feedback_rows_comment_out_rejected_lines_and_keep_live_numbers(self):
        old = "const a = 1;\nscene.add(a);"
        err = None
        try:
            C.check(old + "\nconst s = 'https://x.com/y';")
        except C.Reject as e:
            err = e
        self.assertIsNotNone(err)
        rows = C.feedback_rows(old, ["@@ insert after 2", "const s = 'https://x.com/y';"], "edit", err)
        nos = [r["no"] for r in rows]
        self.assertEqual([n for n in nos if n is not None], [1, 2])
        texts = [r["text"] for r in rows]
        self.assertTrue(any(r["no"] is None and r["text"].startswith("// ") and "https://x.com/y" in r["text"] for r in rows))
        self.assertTrue(any("URLは使えん" in r["text"] for r in rows))
        shown = C.format_feedback(rows, numbered=True)
        self.assertIn("  1| const a = 1;", shown)
        self.assertIn("  2| scene.add(a);", shown)
        self.assertIn("     // ", shown)
        # 全文置き換え（空の作品）
        rows2 = C.feedback_rows("", ["const s = 'https://x.com/y';", "scene.add(1);"], "code", err)
        self.assertTrue(all(r["no"] is None for r in rows2))
        self.assertTrue(any("URLは使えん" in r["text"] for r in rows2))
        # no_edit
        rows3 = C.feedback_rows(old, [], "edit", "no_edit")
        self.assertTrue(any("何も変わらんかった" in r["text"] for r in rows3))
        self.assertEqual([r["no"] for r in rows3 if r["no"] is not None], [1, 2])

    def test_wrap_does_not_let_pin_top_level_var(self):
        src = "var terrainGeo = 1;\nfunction f(a) { var h = a; return h; }\nscene.add(terrainGeo);"
        c = C.check(src)
        self.assertIn("terrainGeo", c.names)
        self.assertIn("terrainGeo", C.hoisted_decls(c.toks))
        let = next(ln for ln in c.wrapped().splitlines() if ln.startswith("let "))
        self.assertNotIn("terrainGeo", [n.strip() for n in let[4:].rstrip(";").split(",")])
        self.assertIn("h", [n.strip() for n in let[4:].rstrip(";").split(",")])  # inner var is not hoisted

    def test_caldera_top_level_var_wraps_and_parses_on_the_page(self):
        # 火口湖: トップの var terrainGeo が wrap の let とぶつかり、ページの new Function が落ちていた
        src = (Path(__file__).resolve().parent / "testdata" / "caldera_coop_module.js").read_text()
        self.assertIn("var terrainGeo", src)
        c = C.check(src)
        self.assertIn("terrainGeo", C.hoisted_decls(c.toks))
        let = next((ln for ln in c.wrapped().splitlines() if ln.startswith("let ")), "")
        self.assertNotIn("terrainGeo", [n.strip() for n in let[4:].rstrip(";").split(",")])
        err = _page_parse(c.wrapped())
        if err == "no-jxa":
            self.skipTest("osascript JavaScript not available")
        self.assertIsNone(err, err)

    def test_apply_module_has_no_20000_char_cap(self):
        html = (Path(__file__).resolve().parent.parent / "assets" / "browser_src" / "index.html").read_text()
        self.assertNotIn("src.length > 20000", html)
        self.assertIn('if (typeof src !== "string") return { ok: false, reason: "bad_src" };', html)
        self.assertIn("error: String((e && e.message) || e)", html)

    def test_explain_too_big_and_unbalanced(self):
        with self.assertRaises(C.Reject) as cm:
            C.check("const a = 1;\n" * (C.MAX_BYTES // 5))
        msg = C.explain_reject(cm.exception)
        self.assertIn("大きすぎ", msg)
        self.assertIn("上限", msg)
        msg = C.explain_reject(C.Reject("unbalanced", line=1, col=10, token="(", detail="unclosed ("))
        self.assertIn("括弧が合わん", msg)


    def test_stage_hybrid_reference_passes_without_shadowing(self):
        ref = """const st = STAGE.canvas2d();
const ctx = st.ctx;
const agents = [];
for (let i = 0; i < 28; i++) {
  agents.push({
    x: 30 + (i * 67) % 330,
    y: 30 + (i * 97) % 278,
    vx: Math.cos(i) * 2.2,
    vy: Math.sin(i) * 2.2,
    pred: i < 2
  });
}
STAGE.shader(
  'precision mediump float;',
  'varying vec2 vUv;',
  'uniform float uTime;',
  'uniform vec2 uRes;',
  'uniform sampler2D uTex;',
  'uniform vec4 uPulse;',
  'void main() {',
  '  vec2 d = gl_FragCoord.xy - uPulse.xy;',
  '  float dist = length(d);',
  '  float ring = exp(-abs(dist - uPulse.z * 160.0) * 0.08) * exp(-uPulse.z * 1.4) * uPulse.w;',
  '  vec2 warp = vUv + (d / (dist + 8.0)) * ring * 0.03;',
  '  vec2 g = abs(fract(warp * 12.0 + uTime * 0.15) - 0.5);',
  '  float line = 0.018 / (min(g.x, g.y) + 0.02);',
  '  vec3 bg = vec3(0.05, 0.08, 0.16) + vec3(0.08, 0.28, 0.55) * line + vec3(0.9, 0.4, 0.7) * ring;',
  '  vec3 fg = texture2D(uTex, warp).rgb;',
  '  gl_FragColor = vec4(bg + fg, 1.0);',
  '}'
);
return function update(t, dt) {
  STAGE.fade(0.22);
  STAGE.glow(true);
  for (let i = 0; i < agents.length; i++) {
    const a = agents[i];
    const ox = a.x;
    const oy = a.y;
    a.x += a.vx;
    a.y += a.vy;
    if (a.x < 12 || a.x > STAGE.W - 12) { a.vx = -a.vx; }
    if (a.y < 12 || a.y > STAGE.H - 12) { a.vy = -a.vy; }
    if (a.pred && i === 0) {
      const target = agents[2];
      const dx = target.x - a.x;
      const dy = target.y - a.y;
      const dist = Math.hypot(dx, dy) + 1;
      a.vx = a.vx * 0.92 + (dx / dist) * 0.45;
      a.vy = a.vy * 0.92 + (dy / dist) * 0.45;
      if (dist < 14) {
        STAGE.pulse(target.x, target.y, 1.2);
        target.x = 40 + ((t * 173) | 0) % 310;
        target.y = 40 + ((t * 131) | 0) % 250;
      }
    }
    ctx.strokeStyle = STAGE.hex(a.pred ? 0xff6e40 : 0x40f5b8);
    ctx.lineWidth = a.pred ? 3 : 2;
    ctx.beginPath();
    ctx.moveTo(ox, oy);
    ctx.lineTo(a.x, a.y);
    ctx.stroke();
  }
};"""
        chk = C.check(ref)
        self.assertNotIn("STAGE", chk.names)
        let_line = next((ln for ln in chk.wrapped().splitlines() if ln.startswith("let ")), "")
        pinned = [n.strip() for n in let_line[4:].rstrip(";").split(",") if n.strip()]
        self.assertNotIn("STAGE", pinned)

    def test_stage_assign_host_rejected(self):
        for bad in ("STAGE = 1;", "STAGE.shader = 1;", "STAGE.pulse = 2;"):
            with self.assertRaises(C.Reject) as cm:
                C.check(bad)
            self.assertEqual(cm.exception.code, "assign_host", bad)

    def test_summary_ja_and_en_for_stage_modes(self):
        shader_only = "STAGE.shader('void main() { gl_FragColor = vec4(1.0); }');\nreturn function update(t, dt) {};"
        c2d_only = "const st = STAGE.canvas2d();\nreturn function update(t, dt) { STAGE.fade(0.2); STAGE.glow(true); };"
        hybrid = "const st = STAGE.canvas2d();\nSTAGE.shader('void main() { gl_FragColor = vec4(1.0); }');\nreturn function update(t, dt) {};"
        mixed_3d = hybrid + "\nscene.add(new THREE.Mesh(new THREE.BoxGeometry(1,1,1), new THREE.MeshBasicMaterial()));"

        self.assertIn("フラグメントシェーダー", C.summary_ja(shader_only))
        self.assertNotEqual(C.summary_ja(shader_only), "まだ何もありません")
        self.assertTrue(any("glsl shader" in r for r in C.summary_en(shader_only)))

        self.assertIn("2Dキャンバス描画", C.summary_ja(c2d_only))
        self.assertTrue(any("canvas 2d" in r for r in C.summary_en(c2d_only)))

        self.assertIn("2Dキャンバスとシェーダーのハイブリッド", C.summary_ja(hybrid))
        self.assertTrue(any("hybrid 2d+shader" in r for r in C.summary_en(hybrid)))

        self.assertIn("2Dキャンバスとシェーダーのハイブリッドと箱1つ", C.summary_ja(mixed_3d))
        self.assertTrue(any("hybrid 2d+shader, box x1" in r for r in C.summary_en(mixed_3d)))

    def test_rejects_leaked_protocol_headers_in_code(self):
        glued = "return function update(t, dt) {\n};COMMENT: full rewrite\nCODE:\nconst x = 1;\n"
        with self.assertRaises(C.Reject) as cm:
            C.check(glued)
        self.assertIn("protocol_header", str(cm.exception))

    def test_stage_pulse_sync_wrapper_and_helper_telemetry_split(self):
        import browser_src_helper as bsh
        import coop_layers as cl
        import coop_visual as cv
        import json
        import tempfile
        import time
        from pathlib import Path

        src = "return function update(t, dt) { if ((t % 4.5) < 0.02) STAGE.pulse(312, 240, 1.2); };"
        chk = C.check(src)
        wrapped = chk.wrapped()
        self.assertIn("__pulseWrapped", wrapped)
        self.assertIn("__pulse_period_ms", wrapped)
        self.assertIn("__pulse_spam", wrapped)
        # Keep let-declaration invariant intact for existing checker consumers
        self.assertTrue(wrapped.startswith('"use strict";\n' + C.TEXT_MASK_JS + C.IX_GUARD + "let "))

        # Starter layer preview edge-triggers STAGE.pulse once per 4.5s hop
        starter = cl.starter_code_for_layer({"name": "hero", "kind": "js", "owns": "hero"}, "festival lantern", draw_preview=True)
        self.assertIn("STAGE.pulse(cx, 242, 1.08)", starter)
        self.assertIn("lastPop", starter)
        C.check(starter)

        # Helper splits __pulse_* telemetry cleanly (matching STAGE_PULSE_SYNC_JS keys) without polluting arena_stats.json
        mixed = {
            "p1_hp": 82,
            "p2_hp": 64,
            "__pulse_cnt": 5,
            "__pulse_ts_ms": 1797000123456,
            "__pulse_period_ms": 4520,
            "__pulse_x": 312,
            "__pulse_y": 242,
            "__pulse_pow": 1.08,
            "__pulse_spam": False,
        }
        clean_arena, pulse_only = bsh.split_pulse_telemetry(mixed)
        self.assertEqual(clean_arena, {"p1_hp": 82, "p2_hp": 64})
        self.assertEqual(pulse_only["count"], 5)
        self.assertEqual(pulse_only["power"], 1.08)
        self.assertEqual(pulse_only["period_ms"], 4520)
        self.assertEqual(pulse_only["last_ts_ms"], 1797000123456)
        self.assertFalse(pulse_only["spam"])

        with tempfile.TemporaryDirectory() as td:
            w = Path(td)
            bdir = w / "browser_src"
            bdir.mkdir(parents=True)
            bsh.write_pulse_sync(bdir, {**pulse_only, "spam": True}, sig="abc12345")
            hint = cv.visual_hint(w, {"code": src})
            self.assertIn("PULSE RHYTHM FIX", hint)
            saved = json.loads((bdir / "pulse_sync.json").read_text(encoding="utf-8"))
            self.assertEqual(saved["sig"], "abc12345")
            self.assertGreater(saved["updated_ms"], int((time.time() - 5) * 1000))


if __name__ == "__main__":
    unittest.main(verbosity=1)
