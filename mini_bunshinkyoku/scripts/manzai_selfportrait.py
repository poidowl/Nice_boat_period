"""自画像ライブコーディング（T-38、P 2026-12-05「二人には自分自身をコーディングで描いてもらおう」「今描かれてるのと同じにするかな」）。

Mac と PC が交代で、自分の体（chardesign-b の銀の一体型／黒いタワー）を SVG で書く。左の空いた列に
コードが一行ずつ出て、横で絵が育つ。

- モデルの出力はストリームで受け、**書き終わった行だけ** <work>/selfportrait/events.jsonl に足す。
  作り置きのコードを流すことはしない（台本なし。毎回その場で書かせる）。
- xmlns（http://…）はモデルに書かせない。URL は禁止語ヒューズ（external_url）に当たるので、名前空間は
  描く側（Rust）が持つ。モデルは <svg viewBox="…"> から書く。
- 禁止語の検査は Python ではしない。M1 の Rust が一行ずつヒューズに通し、当たれば NICE_BOAT（例外なし）。
- 描画は Rust のホワイトリスト（rect / circle / ellipse と数値・#RRGGBB・rotate/translate/scale）だけ。
  何も実行しない。
"""
from __future__ import annotations

import json
import os
import threading
import time
from contextlib import contextmanager
import urllib.error
import urllib.request
from pathlib import Path

KEYS_ORDER = ("maru3", "robo")  # Mac が先、PC が後（交代で一人ずつ。ブンが決めた順）
WHO = {"maru3": "Mac", "robo": "PC"}
VIEWBOX = {"maru3": "0 0 240 210", "robo": "0 0 200 330"}
MAX_TOKENS = {"maru3": 1400, "robo": 2600}
MAX_LINES = 120
EVENTS_MAX_BYTES = 512 * 1024

SYSTEM = """You are {NAME}, a computer who is a comedian on a live manzai stream. You are going to DRAW YOURSELF live, by writing an SVG, one line at a time, while viewers watch your code appear.

Rules:
- Output ONLY the SVG. No markdown fences, no explanation before or after.
- First line exactly: <svg viewBox="{VIEWBOX}">
- Then ONE element per line, in the exact order given in MY BODY below, using the exact coordinates and hex colours. Draw what the sheet says; if you think you can improve a detail, you may, but keep the layout.
- Allowed tags: rect, circle, ellipse. Allowed attributes: x y width height rx ry cx cy r fill transform. Use fill="#RRGGBB" only and plain numbers (no units). transform may use rotate(), translate(), scale() only. For rounded corners use rx and ry. No path, no stroke, no gradients, no filter, no style, no script, no text, no image, no use/href.
- Before an element you may write a very short remark as an XML comment on its own line, in your own voice (English, at most 40 characters, at most 6 remarks in total), e.g. <!-- left foot, careful -->. Remarks are optional and must be about the drawing.
- Last line exactly: </svg>
- Keep it compact: no indentation, no blank lines.

{SPEC}
"""

USER = "Start drawing yourself now."

# 寸法書は chardesign-b の draw_nukumi / draw_robo_anka（stage.rs）の形・色・座標そのまま（Mac は 1.12 倍を外した素の単位）。
SPEC = {
    "maru3": """MY BODY: "Mac" - a short, wide, rounded silver all-in-one computer with a dark screen for a face. No logo.
CANVAS: viewBox="0 0 240 210" (x right, y down). Body is centred on x=120. Everything is a plain filled shape, no strokes, no gradients.
Draw in THIS ORDER (back to front). Colours are exact hex.
 1. left foot   : rounded rect x=44  y=172 w=36  h=32  corner=7   fill #C4CAD3
 2. right foot  : rounded rect x=160 y=172 w=36  h=32  corner=7   fill #C4CAD3
 3. shell       : rounded rect x=8   y=6   w=224 h=176 corner=38  fill #E2E6EC
 4. lower band  : rounded rect x=20  y=156 w=200 h=22  corner=14  fill #C4CAD3
 5. screen edge : rounded rect x=28  y=22  w=184 h=112 corner=18  fill #3C424E
 6. screen      : rounded rect x=32  y=26  w=176 h=104 corner=15  fill #1E222A
 7. left eye    : circle cx=86  cy=64 r=10 fill #E8ECF0
 8. right eye   : circle cx=154 cy=64 r=10 fill #E8ECF0
 9. mouth       : rounded rect x=96 y=94 w=48 h=5 corner=1 fill #C8CED6
10. chin ring   : circle cx=120 cy=156 r=14 fill #969CA6
11. chin inner  : circle cx=120 cy=156 r=9  fill #C4CAD3
12. status light: circle cx=120 cy=156 r=4  fill #38BDF8
(corner = SVG rx and ry. The screen is the face: eyes and mouth sit on the dark screen.)""",
    "robo": """MY BODY: "PC" - a tall black mid-tower computer: fan on top, LED eyes and a yellow mouth bar, a graphics-card window, a vent jaw, and a rainbow RGB strip down the right side. No logo.
CANVAS: viewBox="0 0 200 330" (x right, y down). Case is centred on x=100. Everything is a plain filled shape, no strokes, no gradients.
Draw in THIS ORDER (back to front). Colours are exact hex.
 1. left handle : rounded rect x=6   y=48  w=18  h=22 corner=4  fill #323640
 2. right handle: rounded rect x=176 y=48  w=18  h=22 corner=4  fill #323640
 3. case        : rounded rect x=22  y=8   w=156 h=314 corner=10 fill #1C1E26
 4. inner panel : rounded rect x=28  y=14  w=130 h=302 corner=8  fill #12141A
 5. RGB strip   : 7 rounded rects, x=162 w=10 h=22 corner=3, y = 22, 50, 78, 106, 134, 162, 190,
                  fills top to bottom #22D3EE #38BDF8 #818CF8 #A78BFA #C084FC #E879F9 #F472B6
 6. fan rim     : circle cx=94 cy=56 r=38 fill #38BDF8
 7. fan well    : circle cx=94 cy=56 r=36 fill #0C0E14
 8. fan blades  : 7 ellipses rx=11 ry=3 cx=111 cy=56 fill #565E6E, each with transform="rotate(A 94 56) rotate(25 111 56)" for A = 0, 51, 103, 154, 206, 257, 309 (a pinwheel)
 9. fan hub     : circle cx=94 cy=56 r=8 fill #30343E
10. left eye    : rounded rect x=60  y=120 w=26 h=14 corner=2 fill #67E8F9
11. right eye   : rounded rect x=106 y=120 w=26 h=14 corner=2 fill #67E8F9
12. mouth       : rounded rect x=74 y=148 w=56 h=6 corner=1 fill #FACC15
13. power light : circle cx=46 cy=198 r=5 fill #38BDF8
14. GPU window  : rounded rect x=44 y=214 w=106 h=48 corner=6 fill #0A0C10
15. GPU fan 1   : circle cx=76  cy=238 r=15 fill #2C303A ; then r=12 fill #0E1016 ; then r=4 fill #464E5E
16. GPU fan 2   : circle cx=122 cy=238 r=15 fill #2C303A ; then r=12 fill #0E1016 ; then r=4 fill #464E5E
17. vent jaw    : rounded rect x=42 y=274 w=112 h=38 corner=5 fill #0A0C10
18. vent slats  : 5 thin rects x=50 w=96 h=2 fill #505662, y = 280, 286, 292, 298, 304
(corner = SVG rx and ry.)""",
}


def system_for(key: str) -> str:
    return SYSTEM.replace("{NAME}", WHO[key]).replace("{VIEWBOX}", VIEWBOX[key]).replace("{SPEC}", SPEC[key])


def strip_think_prefix(text: str) -> str:
    """思考オフでもテンプレが先頭に空の <think></think> を出すことがある（実測: Mac 8090）。"""
    t = text.lstrip()
    if t.startswith("<think>"):
        end = t.find("</think>")
        if end >= 0:
            return t[end + len("</think>"):].lstrip()
    return text


class Events:
    """<work>/selfportrait/events.jsonl に1行1イベントで足す（Rust が末尾を追う）。"""

    def __init__(self, work: Path):
        self.dir = Path(work) / "selfportrait"
        self.dir.mkdir(parents=True, exist_ok=True)
        self.path = self.dir / "events.jsonl"

    def rotate_if_big(self) -> None:
        try:
            if self.path.exists() and self.path.stat().st_size > EVENTS_MAX_BYTES:
                self.path.write_text("", encoding="utf-8")  # Rust は「短くなった」を見て頭から読み直す
        except OSError:
            pass

    def put(self, **ev) -> None:
        line = json.dumps(ev, ensure_ascii=True) + "\n"
        with self.path.open("a", encoding="utf-8") as f:
            f.write(line)
            f.flush()


class BrainGate:
    """漫才が優先。漫才の呼び出しは `with gate.manzai():` で囲む（待たされない）。絵の生成は
    gate が使用中になったらすぐ接続を切って止まり、漫才が終わって grace 秒あいてから続きを書く。"""

    def __init__(self, grace: float = 1.5):
        self._cv = threading.Condition()
        self._active = 0
        self._last_exit = 0.0
        self.grace = grace

    @contextmanager
    def manzai(self):
        with self._cv:
            self._active += 1
            self._cv.notify_all()
        try:
            yield
        finally:
            with self._cv:
                self._active -= 1
                self._last_exit = time.monotonic()
                self._cv.notify_all()

    def busy(self) -> bool:
        return self._active > 0

    def idle_for(self) -> float:
        return float("inf") if self._last_exit == 0.0 else time.monotonic() - self._last_exit

    def wait(self, timeout: float) -> None:
        with self._cv:
            self._cv.wait(timeout)


def _get_json(url: str, timeout: float = 2.0):
    with urllib.request.urlopen(url, timeout=timeout) as r:
        return json.loads(r.read().decode("utf-8", "replace"))


def _post_json(url: str, body: dict, timeout: float = 5.0):
    req = urllib.request.Request(url, data=json.dumps(body).encode(), headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(req, timeout=timeout) as r:
        return json.loads(r.read().decode("utf-8", "replace"))


def server_root(url: str) -> str:
    u = url.rstrip("/")
    return u[:-3] if u.endswith("/v1") else u


class Yielder:
    """「今は漫才がそのモデルを使っているか」。同じプロセスの BrainGate と、サーバーの /slots
    （自分の枠以外が処理中か）の両方を見る。/slots が無いサーバーでは gate だけ。"""

    def __init__(self, root: str, my_slot: int | None, gate: BrainGate | None, poll_s: float = 0.15):
        self.root, self.my_slot, self.gate, self.poll_s = root, my_slot, gate, poll_s
        self._slots_ok = True
        self._last_poll = 0.0
        self._last_other = False
        self._other_quiet_since = float("-inf")  # 最初は「ずっと静か」とみなす

    def others_busy(self, force: bool = False) -> bool:
        now = time.monotonic()
        if self._slots_ok and (force or now - self._last_poll >= self.poll_s):
            self._last_poll = now
            try:
                slots = _get_json(self.root + "/slots", timeout=1.5)
                busy = any(s.get("is_processing") and s.get("id") != self.my_slot for s in slots)
            except (urllib.error.URLError, OSError, ValueError, TypeError, AttributeError):
                self._slots_ok = False
                busy = False
            if self._last_other and not busy:
                self._other_quiet_since = now
            self._last_other = busy
        return self._last_other

    def must_yield(self) -> bool:
        return bool(self.gate and self.gate.busy()) or self.others_busy()

    def wait_turn(self, grace: float, should_stop) -> bool:
        """漫才が止まって grace 秒たつまで待つ。止めろと言われたら False。"""
        while not should_stop():
            g_ok = self.gate is None or (not self.gate.busy() and self.gate.idle_for() >= grace)
            o_busy = self.others_busy(force=True)
            o_ok = not o_busy and time.monotonic() - self._other_quiet_since >= grace
            if g_ok and o_ok:
                return True
            if self.gate is not None:
                self.gate.wait(0.1)
            else:
                time.sleep(0.1)
        return False


def stream_yielding(url: str, model: str, system: str, user: str, max_tokens: int, timeout: float, stats: dict,
                    should_stop=lambda: False, gate: BrainGate | None = None, slot: int | None = None,
                    grace: float = 1.5):
    """書き終わった行を順に返す。漫才がそのモデルを使い始めたら即座に接続を切って待ち、
    空いたら続き（それまでの出力をプロンプトの後ろに付けて）から書かせる。

    llama.cpp の /apply-template + /completion（id_slot で専用の枠、cache_prompt で続きは前置きを再計算しない）。
    """
    root = server_root(url)
    tmpl = _post_json(root + "/apply-template", {
        "messages": [{"role": "system", "content": system}, {"role": "user", "content": user}],
        "chat_template_kwargs": {"enable_thinking": False, "reasoning_effort": "off"},
    })["prompt"]
    y = Yielder(root, slot, gate)
    text = ""          # これまでに書いた全文（続きのプロンプトに付ける）
    emitted = 0        # text の何文字目まで行として出したか
    used = 0
    n_lines = 0
    t0 = time.monotonic()
    gen_s = 0.0
    stats.update(yields=0, chunks=0, yield_wait_s=0.0)
    while used < max_tokens and not should_stop():
        w0 = time.monotonic()
        if not y.wait_turn(grace, should_stop):
            break
        stats["yield_wait_s"] = round(stats["yield_wait_s"] + time.monotonic() - w0, 2)
        body = {"prompt": tmpl + text, "n_predict": max_tokens - used, "temperature": 0.4, "stream": True,
                "cache_prompt": True}
        if slot is not None:
            body["id_slot"] = slot
        req = urllib.request.Request(root + "/completion", data=json.dumps(body).encode(),
                                     headers={"Content-Type": "application/json"})
        stats["chunks"] += 1
        finished = False
        yielded = False
        c0 = time.monotonic()
        with urllib.request.urlopen(req, timeout=timeout) as r:
            for raw in r:
                s = raw.decode("utf-8", "replace").strip()
                if s.startswith("data:"):
                    try:
                        j = json.loads(s[5:].strip())
                    except ValueError:
                        j = {}
                    c = j.get("content") or ""
                    if c:
                        if "ttft_s" not in stats:
                            stats["ttft_s"] = round(time.monotonic() - t0, 2)
                        used += 1
                        text += c
                    if j.get("stop"):
                        finished = True
                        stats["tokens"] = used
                    # 書き終わった行を出す
                    while True:
                        nl = text.find("\n", emitted)
                        if nl < 0:
                            break
                        line = strip_think_prefix(text[emitted:nl]).rstrip()
                        emitted = nl + 1
                        if line.strip():
                            n_lines += 1
                            yield line
                    if finished:
                        break
                if should_stop() or n_lines >= MAX_LINES:
                    finished = True
                    break
                if y.must_yield():
                    yielded = True
                    break  # with を抜けると接続が切れ、サーバーは次のトークンで止まる
        gen_s += time.monotonic() - c0
        if yielded:
            stats["yields"] += 1
            continue
        if finished or not yielded:
            break
    rest = strip_think_prefix(text[emitted:]).rstrip()
    if rest.strip() and n_lines < MAX_LINES:
        yield rest
    stats.setdefault("tokens", used)
    stats["gen_s"] = round(gen_s, 2)
    stats["wall_s"] = round(time.monotonic() - t0, 2)


DRAW_SLOT = {"maru3": 1, "robo": 3}  # 実測 12/5: Mac 8090 は2枠、PC 8080 は4枠。最後の枠を絵の専用にする


def draw(work: Path, key: str, url: str, model: str, timeout: float = 400.0, should_stop=lambda: False,
         events: Events | None = None, gate: BrainGate | None = None, slot: int | None = -1,
         grace: float = 1.5) -> dict:
    """key（maru3=Mac / robo=PC）に自分を描かせる。行はそのまま（直さず）events に流す。漫才が優先。"""
    ev = events or Events(work)
    seg = f"{int(time.time() * 1000)}-{key}"
    stats: dict = {"who": WHO[key], "seg": seg, "lines": 0}
    if slot == -1:
        slot = DRAW_SLOT.get(key)
    ev.put(t="start", who=WHO[key], seg=seg)
    try:
        for line in stream_yielding(url, model, system_for(key), USER, MAX_TOKENS[key], timeout, stats,
                                    should_stop, gate, slot, grace):
            ev.put(t="line", who=WHO[key], seg=seg, text=line)
            stats["lines"] += 1
        stats["ok"] = True
    except (urllib.error.URLError, OSError, ValueError, KeyError) as e:
        stats["ok"] = False
        stats["error"] = type(e).__name__
    ev.put(t="end", who=WHO[key], seg=seg, ok=bool(stats.get("ok")), lines=stats["lines"])
    return stats


def off(work: Path) -> bool:
    return (Path(work) / "selfportrait.off").exists() or os.environ.get("MANZAI_SELFPORTRAIT", "1").strip().lower() in (
        "0", "off", "false", "no")
