#!/usr/bin/env python3
"""共同制作（coop、T-46、P 12/5「二台に協力させてなにかつくっていこう」）。

Mac と PC が、自分たちで決めたゴールに向かって、文章（テキスト）を交代で少しずつ書き足していく。
**何も実行しない**（モデルが書いたものは、ただの文字として左の列と中央のカードに出すだけ）。

流れ（P 12/5 16:00 に決めた）
1. ゴール決め: 片方が「ゴール」と「何ができたら完成か」を出す。もう片方が直す。合意（AGREE: YES）で確定。三回目で締める。
2. 毎ターン（PC と Mac が交代）: ゴールと今の作品を見比べて「足りんもの」を3つまで挙げ、1個だけ選んで少し書き足す。
   セリフ（JAB 行）では、相方の直前の書き足しの不出来をなじる（作品のことだけ。人のことは言わない。ヒューズは常に有効）。
3. 相方がそれを見て「足りんもの」を挙げ直す。二人続けて「足りんもの、なし（NONE）」で完成。
4. 完成したら（またはターン上限で司会が締めたら）作品を archive/ にしまい、次のゴールを同じ方法で決める。

置き場: <work>/coop_build/state.json（再起動しても続きから）。止めるスイッチ: <work>/coop.off か MANZAI_COOP=0。
コンテキスト: PC は 16K を4枠で割るので1枠 4K。作品が伸びたら PC には「各ターンの最初の一行の目次＋末尾の窓」だけ渡し、
全文は Mac に渡す（全文は state.json に常にある）。
画面: 左の列 = そのターンに書いている行（jab・足りんもの・書き足し）。中央のカード = ゴール・完成条件・足りんもの・作品の末尾。
ヒューズ: 画面に出る行はすべて M1 の Rust がヒューズに通す（当たれば NICE_BOAT、例外なし）。当たったら
selfportrait/blocked.jsonl に seg が残り、次の回の頭でその回の状態を巻き戻す。
"""
from __future__ import annotations

import copy
import json
import os
import re
import time
import urllib.error
from pathlib import Path

WHO = {"maru3": "Mac", "robo": "PC"}
PARTNER = {"maru3": "robo", "robo": "maru3"}

COOP_EVERY = 4              # 通常のお題がこの回数進むごとに1回（回転の枠は消費しない）
MAX_TURNS = 12              # 1本あたりのターン上限（超えたら司会が締める）
TURNS_PER_TAKE = 2          # 1回（take）で進めるターン数（PC → Mac など）
GOAL_CALLS = 3              # ゴール決めのやりとりの最大回数
GOAL_TOKENS = 260
TURN_TOKENS = 400
ADD_MAX_LINES = 8
ADD_MAX_COLS = 70
WORK_MAX_CHARS = 6000       # 1本の作品の最大文字数
MAC_FULL = 9000             # Mac には全文（64K ÷ 2 枠 = 1枠 32K。実際は 6000 字までしか伸びない）
PC_FULL = 2300              # PC（1枠 4K トークン）に全文を渡す上限。超えたら目次＋末尾の窓
PC_TAIL = 1500
PC_OUTLINE = 560
CARD_COLS = 40
CARD_ROWS = 14
LABEL_JA = "ふたりのものづくり"   # アトラスに 共/同/作 が無いのでかな
LABEL_EN = "Mac & PC: build"
TITLE_EN = "Coop Build"
TITLE_JA = "共同制作"
KEEP_FINISHED = 6


# ---- スイッチ -------------------------------------------------------------------------------------
def coop_on(work) -> bool:
    return not (Path(work) / "coop.off").exists() and os.environ.get(
        "MANZAI_COOP", "1").strip().lower() not in ("0", "off", "false", "no")


def coop_every() -> int:
    raw = os.environ.get("MANZAI_COOP_EVERY", "").strip()
    return max(1, int(raw)) if raw.isdigit() else COOP_EVERY


# ---- 文字の整え -----------------------------------------------------------------------------------
def ascii_line(s: str, n: int = ADD_MAX_COLS) -> str:
    """画面用: 印字できる ASCII だけ。字下げは残す（タブは空白2つ）。長いものは n 桁で切る。"""
    t = (s or "").replace("\t", "  ")
    t = "".join(c for c in t if c.isascii() and (c.isprintable()))
    t = t.rstrip()
    return t[:n].rstrip()


def short(s: str, n: int) -> str:
    t = " ".join(ascii_line(s, 400).split())
    if len(t) > n:
        t = t[:n].rsplit(" ", 1)[0] or t[:n]
    return t


def wrap(s: str, n: int, rows: int) -> list[str]:
    words, out, cur = short(s, 400).split(), [], ""
    for w in words:
        if cur and len(cur) + 1 + len(w) > n:
            out.append(cur)
            cur = w
        else:
            cur = f"{cur} {w}".strip()
    if cur:
        out.append(cur)
    out = [x[:n] for x in out[:rows]]
    return out


def slug(s: str) -> str:
    t = re.sub(r"[^a-z0-9]+", "-", (s or "").lower()).strip("-")
    return (t or "piece")[:32]


# ---- 状態 -----------------------------------------------------------------------------------------
def coop_dir(work) -> Path:
    return Path(work) / "coop_build"


def new_piece(first: str) -> dict:
    return {"theme": "", "goal": "", "done_when": "", "first": first, "turn": 0, "nones": 0, "step": 0, "turns": [],
            "goal_log": []}


def new_state() -> dict:
    return {"v": 1, "phase": "goal", "n": 0, "next_actor": "maru3", "piece": new_piece("maru3"),
            "finished": [], "takes": 0, "last_seg": None, "last_archive": None, "prev": None}


def load_state(work) -> dict:
    p = coop_dir(work) / "state.json"
    try:
        st = json.loads(p.read_text(encoding="utf-8"))
        if st.get("v") == 1 and isinstance(st.get("piece"), dict) and st.get("phase") in ("goal", "build"):
            return st
    except (OSError, ValueError):
        pass
    return new_state()


def save_state(work, st: dict) -> bool:
    d = coop_dir(work)
    try:
        d.mkdir(parents=True, exist_ok=True)
        tmp = d / "state.json.tmp"
        tmp.write_text(json.dumps(st, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
        os.replace(tmp, d / "state.json")
        return True
    except OSError:
        return False


def blocked_segs(work) -> set:
    """Rust がヒューズで落とした seg（selfportrait/blocked.jsonl）。"""
    p = Path(work) / "selfportrait" / "blocked.jsonl"
    out = set()
    try:
        for ln in p.read_text(encoding="utf-8", errors="replace").splitlines()[-300:]:
            try:
                out.add(json.loads(ln).get("seg"))
            except ValueError:
                continue
    except OSError:
        pass
    out.discard(None)
    return out


def rollback_if_blocked(work, st: dict) -> tuple[dict, bool]:
    """前の回がヒューズに当たっていたら、その回の前の状態に戻す（同じ文が毎回出続けないように）。"""
    seg = st.get("last_seg")
    if seg and st.get("prev") and seg in blocked_segs(work):
        arch = st.get("last_archive")
        if arch:
            try:
                Path(arch).unlink()
                Path(arch).with_suffix(".txt").unlink()
            except OSError:
                pass
        prev = st["prev"]
        prev["last_seg"] = None
        prev["prev"] = None
        prev["last_archive"] = None
        return prev, True
    return st, False


def snapshot(work) -> dict:
    """Subject / 司会用の短い写し（モデルは呼ばない）。"""
    st = load_state(work)
    p = st["piece"]
    return {"phase": st["phase"], "n": st["n"], "step": p["step"] + 1, "turn": p["turn"], "cap": MAX_TURNS,
            "theme": p["theme"], "goal": p["goal"], "first": p["first"], "next_actor": st["next_actor"]}


def work_lines(piece: dict) -> list[str]:
    out: list[str] = []
    for t in piece["turns"]:
        out += t.get("add") or []
    return out


def work_text(piece: dict) -> str:
    return "\n".join(work_lines(piece))


def work_view(piece: dict, pc: bool) -> str:
    """モデルに渡す作品。最後の書き足しは別の見出しで付けるので、ここには入れない。
    PC（1枠 4K）は長くなったら 目次（各ターンの最初の一行）＋末尾の窓。Mac は全文。"""
    turns = piece["turns"][:-1] if piece["turns"] else []
    full = "\n".join("\n".join(t.get("add") or []) for t in turns).strip("\n")
    limit = PC_FULL if pc else MAC_FULL
    if len(full) <= limit:
        return full or "(nothing yet)"
    tail = full[-PC_TAIL:]
    tail = tail[tail.find("\n") + 1:] if "\n" in tail else tail
    outline: list[str] = []
    size = 0
    for t in turns:
        add = t.get("add") or []
        if not add:
            continue
        ln = f"#{t['t']} {short(add[0], 50)}"
        if size + len(ln) > PC_OUTLINE:
            outline.append("...")
            break
        outline.append(ln)
        size += len(ln) + 1
    return ("(the earlier part is summarised: the first line of each earlier turn)\n" + "\n".join(outline)
            + "\n(the end of the work so far, in full:)\n" + tail)


# ---- ゴール決め -----------------------------------------------------------------------------------
_KEY = re.compile(r"^\s*(JAB|THEME|GOAL|DONE\s*WHEN|DONE|AGREE|MISSING|PICK|ADD)\s*[:=]\s*(.*)$", re.I)


def _norm_key(k: str) -> str:
    k = re.sub(r"\s+", "", k.upper())
    return "DONEWHEN" if k == "DONE" else k


def parse_goal(text: str) -> dict:
    out = {"jab": "", "theme": "", "goal": "", "done_when": "", "agree": None}
    for raw in (text or "").splitlines():
        m = _KEY.match(raw.strip().strip("`").strip("*"))
        if not m:
            continue
        k, v = _norm_key(m.group(1)), m.group(2).strip()
        if k == "JAB":
            out["jab"] = short(v, 90)
        elif k == "THEME":
            out["theme"] = short(v, 28)
        elif k == "GOAL":
            out["goal"] = short(v, 70)
        elif k == "DONEWHEN":
            out["done_when"] = short(v, 110)
        elif k == "AGREE":
            out["agree"] = True if re.match(r"y", v, re.I) else (False if re.match(r"n", v, re.I) else None)
    return out


def merge_goal(cur: dict, got: dict) -> dict:
    new = dict(cur)
    for k in ("theme", "goal", "done_when"):
        if got.get(k):
            new[k] = got[k]
    if not new.get("theme") and new.get("goal"):
        new["theme"] = short(new["goal"], 28)
    return new


TONE = ("The host's tone rule: you REALLY cooperate on the work, but in your JAB line you needle your partner about the "
        "sloppiness of their WORK: vague wording, padding, repeats, a hole they left, a typo, a clumsy name, an ugly layout, "
        "the slip they just made. Tease the work only: never the person, no insults about who they are, no slurs, no swearing, "
        "no politics. Light and funny, one short line.")

BASE = ("You are {me}, a computer comedian on a live manzai stream. Your partner is {partner}. In a terminal on screen, you two "
        "build ONE small piece of TEXT together, taking turns to add to it. Anything made of text is fine: a poem, a recipe, a "
        "tiny story, a menu, a rule book, a dictionary, a short play, a list, a small program listing. Nothing is ever run or "
        "executed; it is just text. Plain ASCII only (no Japanese, no emoji, no markdown fences, no em dashes).")


def goal_system(me: str, call: int, last_piece: str = "") -> str:
    name, partner = WHO[me], WHO[PARTNER[me]]
    if call == 1:
        role = ("YOU PROPOSE. Choose the theme freely and pitch a GOAL and what counts as DONE. Say AGREE: YES.")
    elif call == 2:
        role = ("Your partner proposed the goal below. If it is fine as it is, repeat it with AGREE: YES. Otherwise REVISE it "
                "(change the goal or the DONE WHEN, keep it small enough to finish in about 8 turns) and say AGREE: NO.")
    else:
        role = ("Your partner revised the goal below. If you can live with it, repeat it with AGREE: YES. If not, counter ONCE with "
                "AGREE: NO; the meeting closes after this, and the last version is the goal.")
    prior = f"\nThe last piece you two made was: {last_piece}. Choose something different." if last_piece else ""
    return (BASE.format(me=name, partner=partner) + "\nFirst you two fix the GOAL and what counts as DONE." + prior + "\n"
            + TONE + "\n" + role + "\n"
            "Reply with EXACTLY these 5 lines and nothing else:\n"
            "JAB: one short tease about your partner's sloppy wording (or about their last piece if there was none yet)\n"
            "THEME: two to four words\n"
            "GOAL: what you are making, at most 10 words\n"
            "DONE WHEN: what must be in it for it to count as finished, at most 16 words\n"
            "AGREE: YES or NO")


def goal_user(cur: dict, call: int) -> str:
    if call == 1:
        return "Propose the goal now."
    return (f"THEME: {cur['theme']}\nGOAL: {cur['goal']}\nDONE WHEN: {cur['done_when']}\nYour answer now.")


# ---- ターン ---------------------------------------------------------------------------------------
def turn_system(me: str) -> str:
    name, partner = WHO[me], WHO[PARTNER[me]]
    return (BASE.format(me=name, partner=partner) + "\nThe GOAL and DONE WHEN are fixed. Each turn you do this:\n"
            "1. Compare the WORK so far with the GOAL and DONE WHEN.\n"
            "2. List up to 3 things still MISSING (most important first). If nothing at all is missing, write NONE.\n"
            f"3. PICK exactly one of them (its number) and ADD a little to the work: at most {ADD_MAX_LINES} lines, at most "
            f"{ADD_MAX_COLS} characters per line. Do not rewrite the work; only add, or put right a small slip of your partner's.\n"
            "Be honest: write NONE only when the work really meets the whole DONE WHEN. Two NONEs in a row finish the piece.\n"
            + TONE + "\n"
            "Reply in EXACTLY this shape, nothing before or after:\n"
            "JAB: one short tease about the sloppy bit in your partner's last addition\n"
            "MISSING: first thing | second thing | third thing      (or: MISSING: NONE)\n"
            "PICK: 1\n"
            "ADD:\n"
            "the lines you add, one per line\n"
            "If MISSING is NONE, leave out PICK and ADD.")


def turn_user(piece: dict, me: str) -> str:
    pc = me == "robo"
    turns = piece["turns"]
    last = turns[-1] if turns else None
    s = (f"GOAL: {piece['goal']}\nDONE WHEN: {piece['done_when']}\n"
         f"TURN {piece['turn'] + 1} of at most {MAX_TURNS}.\n")
    if last:
        miss = " | ".join(last.get("missing") or []) or "NONE"
        s += f"{WHO[last['who']]}'s MISSING list last turn: {miss}\n"
    s += "WORK so far:\n" + work_view(piece, pc) + "\n"
    if last and last.get("add"):
        s += f"--- {WHO[last['who']]}'s last addition (tease this) ---\n" + "\n".join(last["add"]) + "\n"
    elif not turns:
        s += "(You go first: nothing has been added yet.)\n"
    return s + "Your turn now."


class TurnParser:
    """JAB / MISSING / PICK / ADD を一行ずつ受ける。ストリームの途中でも、同じものを後でまとめて読んでも同じ結果。"""

    def __init__(self):
        self.jab = ""
        self.missing: list[str] = []
        self.none = False
        self.pick = 0
        self.add: list[str] = []
        self.in_add = False
        self.seen_missing = False
        self.chars = 0

    def feed(self, raw: str) -> list[tuple[str, str]]:
        """→ [(kind, text)]。kind: jab / missing / pick / add"""
        line = (raw or "").rstrip()
        if line.strip().startswith("```"):
            return []
        m = _KEY.match(line.strip().strip("*"))
        if m:
            k = _norm_key(m.group(1))
            # ADD の中では、作品の行が "Goal: ..." などで始まっても本文として読む（制御語は JAB / MISSING / PICK だけ）
            if not self.in_add or k in ("JAB", "MISSING", "PICK") or (k == "ADD" and not self.add):
                return self._control(k, m.group(2).strip())
        if self.in_add:
            return self._add(line)
        return []

    def _control(self, k: str, v: str) -> list[tuple[str, str]]:
        ev: list[tuple[str, str]] = []
        if k == "JAB" and not self.jab:
            self.jab = short(v, 90)
            ev.append(("jab", self.jab))
        elif k == "MISSING":
            self.seen_missing = True
            self.in_add = False
            if not v or re.match(r"\W*(none|nothing)\b", v, re.I):
                self.none = bool(v)
                self.missing = []
            else:
                items = [short(x, 40) for x in re.split(r"\s*\|\s*|\s*;\s*", v)]
                items = [re.sub(r"^\(?\d+[.)]\s*", "", x) for x in items if x]
                self.missing = [x for x in items if x][:3]
                for i, x in enumerate(self.missing, 1):
                    ev.append(("missing", f"{i}. {x}"))
        elif k == "PICK":
            n = re.search(r"\d", v)
            self.pick = int(n.group(0)) if n else 0
            self.in_add = True          # PICK のあとの行は ADD: が無くても足す行として読む
        elif k == "ADD":
            self.in_add = True
            if v:
                ev += self._add(v)
        return ev

    def _add(self, raw: str) -> list[tuple[str, str]]:
        t = ascii_line(raw, ADD_MAX_COLS)
        if not t.strip() or len(self.add) >= ADD_MAX_LINES or self.chars + len(t) > 700:
            return []
        self.add.append(t)
        self.chars += len(t) + 1
        return [("add", t)]

    def result(self) -> dict:
        n = len(self.missing)
        pick = self.pick if 1 <= self.pick <= n else (1 if n else 0)
        none = self.none and not self.missing
        if none:
            self.add = []
        return {"jab": self.jab, "missing": list(self.missing), "none": none, "pick": pick,
                "pick_text": self.missing[pick - 1] if pick else "", "add": list(self.add),
                "fumble": not (none or (self.missing and self.add))}


def parse_turn(text: str) -> dict:
    p = TurnParser()
    for ln in (text or "").splitlines():
        p.feed(ln)
    return p.result()


def apply_turn(piece: dict, who: str, res: dict) -> str | None:
    """一ターンを作品に入れる。→ "complete" / "cap" / None。"""
    piece["turn"] += 1
    empty = not work_lines(piece)
    none = bool(res["none"]) and not empty        # 何も無いのに「なし」は数えない
    add = list(res["add"])
    room = WORK_MAX_CHARS - len("\n".join(work_lines(piece)))
    keep: list[str] = []
    for ln in add:
        if room - len(ln) - 1 < 0:
            break
        keep.append(ln)
        room -= len(ln) + 1
    piece["turns"].append({"t": piece["turn"], "who": who, "jab": res["jab"], "missing": res["missing"],
                           "none": none, "pick": res["pick_text"], "add": keep, "fumble": bool(res.get("fumble")) and not none})
    piece["nones"] = piece["nones"] + 1 if none else 0
    if piece["nones"] >= 2:
        return "complete"
    if piece["turn"] >= MAX_TURNS:
        return "cap"
    return None


# ---- 中央のカード ---------------------------------------------------------------------------------
def card_rows(piece: dict, status: str, missing: list[tuple[str, str]] = (), work_tail: int | None = None) -> list[str]:
    """中央のカード（ASCII、最大 CARD_ROWS 行、各行 CARD_COLS 桁以内）。
    ゴール・完成条件・状態・足りんもの（選んだものに >>）・作品の末尾。"""
    rows = ["# GOAL: " + short(piece.get("goal") or "(deciding)", CARD_COLS - 8)]
    done = wrap("DONE WHEN: " + (piece.get("done_when") or "(deciding)"), CARD_COLS - 2, 2)
    rows += ["# " + done[0]] + (["# " + done[1]] if len(done) > 1 else [])
    rows.append(short(status, CARD_COLS))
    for mark, text in list(missing)[:3]:
        rows.append(short(f"{mark} {text}", CARD_COLS))
    w = work_lines(piece)
    room = CARD_ROWS - len(rows) - 1
    if room >= 2 and w:
        rows.append("-- work --")
        for ln in w[-room:]:
            rows.append(("| " + ln.strip("\n"))[:CARD_COLS])
    elif room >= 1:
        rows.append("-- work: (empty) --")
    return rows[:CARD_ROWS]


# ---- 司会（日本語の決まった文。題が入るものだけ kind=llm でヒューズを通す） ---------------------------------
def mc_start_line(info: dict) -> tuple[str, str]:
    step = int(info.get("step") or 1)
    if info.get("phase") == "goal":
        first = "最初の" if int(info.get("n") or 0) == 0 else "次の"
        return (f"共同制作、第{step}回。MacとPCが、{first}お題と、何ができたら完成かを、二人で相談して決めます。"), "mc"
    return (f"共同制作、第{step}回。ゴールと見比べて、足りんものを探して、一つ選んで足します。"
            f"二人続けて、足りんもの、なし、と言えば完成です。"), "mc"


def mc_end_line(outcome: dict) -> tuple[str, str] | None:
    r = outcome.get("result")
    theme = outcome.get("theme") or ""
    if r == "goal":
        return f"お題が決まりました。「{theme}」。", "llm"
    if r == "goal_fail":
        return "お題は、決まりませんでした。次の回でもう一度。", "mc"
    if r == "complete":
        return f"完成です。二人とも、足りんもの、なし、でした。「{theme}」。次のお題を決めます。", "llm"
    if r == "cap":
        return f"{MAX_TURNS}ターンに来たので、ここで司会が締めます。「{theme}」。次のお題を決めます。", "llm"
    if r == "turns":
        return f"ここまで{int(outcome.get('turn') or 0)}ターン。まだ足りんものが残っています。", "mc"
    return "共同制作は、途中で止まってしまいました。", "mc"


# ---- 一回（take） ----------------------------------------------------------------------------------
def archive_piece(work, st: dict, result: str) -> str | None:
    p = st["piece"]
    d = coop_dir(work) / "archive"
    try:
        d.mkdir(parents=True, exist_ok=True)
        base = d / f"{st['n'] + 1:03d}-{slug(p['theme'] or p['goal'])}.json"
        rec = {"n": st["n"] + 1, "result": result, "theme": p["theme"], "goal": p["goal"], "done_when": p["done_when"],
               "turns": p["turns"], "goal_log": p["goal_log"], "ts": time.strftime("%Y-%m-%dT%H:%M:%S%z")}
        base.write_text(json.dumps(rec, ensure_ascii=False, indent=1), encoding="utf-8")
        base.with_suffix(".txt").write_text(work_text(p) + "\n", encoding="utf-8")
        return str(base)
    except OSError:
        return None


def finish_piece(work, st: dict, result: str) -> None:
    p = st["piece"]
    arch = archive_piece(work, st, result)
    st["last_archive"] = arch
    st["finished"] = (st.get("finished") or [])[-(KEEP_FINISHED - 1):] + [
        {"theme": p["theme"], "result": result, "turns": p["turn"]}]
    st["n"] += 1
    st["phase"] = "goal"
    st["piece"] = new_piece(PARTNER[p["first"]])
    st["next_actor"] = st["piece"]["first"]


def play_coop(work, subj, brains: dict, events=None, should_stop=lambda: False, on_line=None, timeout: float = 90.0,
              grace: float = 1.5, streamer=None) -> dict:
    """共同制作を一回。brains = {"maru3": (url, model, gate), "robo": (...)}。
    ゴール決めの回: 最大 GOAL_CALLS 回のやりとり。ターンの回: TURNS_PER_TAKE ターン（交代）。モデルは1ターン1回だけ呼ぶ。
    状態は一ターンごとに <work>/coop_build/state.json へ。→ stats。"""
    import manzai_selfportrait as sp  # 循環を避けるため関数の中で（sp は import 時にこのモジュールを読む）
    ev = events or sp.Events(work)
    streamer = streamer or sp.stream_yielding
    st = load_state(work)
    st, rolled = rollback_if_blocked(work, st)
    start_key = subj.drawer
    seg = f"{int(time.time() * 1000)}-{start_key}-coop"
    stats: dict = {"who": WHO[start_key], "seg": seg, "lines": 0, "subject": subj.kind, "title": subj.title_en,
                   "rolled_back": rolled, "phase": st["phase"], "turns": 0}
    st["prev"] = None
    st["prev"] = copy.deepcopy(st)          # この回の前の状態（ヒューズに当たったら次の回の頭で戻す）
    st["last_seg"] = seg
    st["takes"] += 1
    st["piece"]["step"] += 1

    def put(line: str, card: bool = False) -> None:
        if card:
            ev.put(t="line", who=WHO[start_key], seg=seg, text=line, card=True)
        else:
            ev.put(t="line", who=WHO[start_key], seg=seg, text=line)
        stats["lines"] += 1
        if on_line is not None:
            on_line(line)

    def reset(card: bool = False, code: bool = False) -> None:
        ev.put(t="reset", who=WHO[start_key], seg=seg, card=card, code=code)

    def show_card(piece: dict, status: str, missing=()) -> None:
        reset(card=True)
        for ln in card_rows(piece, status, missing):
            put(ln, card=True)

    def ask(key: str, system: str, user: str, tokens: int, route) -> None:
        url, model, gate = brains[key]
        stt: dict = {}
        for line in streamer(url, model, system, user, tokens, timeout, stt, should_stop, gate,
                             sp.DRAW_SLOT.get(key), grace):
            route(line)

    ev.put(t="start", who=WHO[start_key], seg=seg, vb=f"{subj.viewbox[0]} {subj.viewbox[1]}", subject=subj.header_en,
           label_ja=subj.label_ja(), label_en=subj.label_en(), fmt="coop")
    ok = True
    result = None
    piece = st["piece"]
    try:
        if st["phase"] == "goal":
            result = _goal_take(st, work, ask, put, reset, show_card, should_stop, stats)
            ok = result in ("goal", "goal_fail")
        else:
            for _ in range(TURNS_PER_TAKE):
                if should_stop():
                    ok = False
                    break
                who = st["next_actor"]
                tp = TurnParser()
                reset(code=True)
                put(f"# turn {piece['turn'] + 1}: {WHO[who]}")

                def route(line, _tp=tp):
                    for kind, text in _tp.feed(line):
                        if kind == "jab":
                            put("# JAB: " + text)
                        elif kind == "missing":
                            put("# MISSING " + text)
                        else:
                            put(text)

                ask(who, turn_system(who), turn_user(piece, who), TURN_TOKENS, route)
                res = tp.result()
                if res["fumble"]:
                    put("!! fumbled: nothing usable")
                out = apply_turn(piece, who, res)
                stats["turns"] += 1
                st["next_actor"] = PARTNER[who]
                if res["none"] and piece["turns"][-1]["none"]:
                    status = f"turn {piece['turn']}/{MAX_TURNS} {WHO[who]}: NOTHING MISSING ({piece['nones']} in a row)"
                    marks = []
                else:
                    status = f"turn {piece['turn']}/{MAX_TURNS} {WHO[who]}: {len(res['missing'])} missing"
                    marks = [(">>" if i == res["pick"] else "  ", f"{i}. {m}") for i, m in enumerate(res["missing"], 1)]
                show_card(piece, status, marks)
                save_state(work, st)
                if out:
                    put(">> DONE: two NONEs in a row" if out == "complete" else "!! turn cap: the MC closes this piece")
                    result = out
                    stats["theme"] = piece["theme"]
                    finish_piece(work, st, out)
                    break
            if result is None:
                result = "turns" if ok else None
    except (urllib.error.URLError, OSError, ValueError, KeyError):
        ok = False
    if result is None and not ok:
        result = "stopped"
    stats.update(ok=ok, result=result, theme=stats.get("theme") or piece.get("theme") or st["piece"].get("theme"),
                 turn=piece["turn"], phase_after=st["phase"], n=st["n"])
    subj.outcome = {"result": result, "theme": stats["theme"], "turn": stats["turn"]}
    save_state(work, st)
    ev.put(t="end", who=WHO[start_key], seg=seg, ok=ok, lines=stats["lines"])
    return stats


def _goal_take(st: dict, work, ask, put, reset, show_card, should_stop, stats) -> str:
    piece = st["piece"]
    cur = {"theme": "", "goal": "", "done_when": ""}
    who = piece["first"]
    last_piece = (st.get("finished") or [{}])[-1].get("theme", "") if st.get("finished") else ""
    agreed = False
    for call in range(1, GOAL_CALLS + 1):
        if should_stop():
            return "stopped"
        reset(code=True)
        put(f"# {WHO[who]} {'proposes' if call == 1 else 'answers'} the goal")
        buf: list[str] = []

        def route(line):
            buf.append(line)
            m = _KEY.match(line.strip().strip("`").strip("*"))
            if not m:
                return
            k = _norm_key(m.group(1))
            v = short(m.group(2), 90 if k != "AGREE" else 8)
            if k in ("JAB", "THEME", "GOAL", "DONEWHEN", "AGREE") and v:
                put(("# JAB: " if k == "JAB" else f"{k}: ") + v)

        ask(who, goal_system(who, call, last_piece), goal_user(cur, call), GOAL_TOKENS, route)
        got = parse_goal("\n".join(buf))
        cur = merge_goal(cur, got)
        piece["goal_log"].append({"who": WHO[who], "call": call, "jab": got["jab"], "agree": got["agree"],
                                  "goal": got["goal"], "done_when": got["done_when"]})
        piece.update(theme=cur["theme"], goal=cur["goal"], done_when=cur["done_when"])
        stats["turns"] += 1
        if call == 1:
            status = f"goal 1/{GOAL_CALLS}: {WHO[who]} proposes"
        else:
            status = f"goal {call}/{GOAL_CALLS}: {WHO[who]} says " + ("YES" if got["agree"] else "NO")
        show_card(piece, status)
        save_state(work, st)
        if call >= 2 and got["agree"] is True and cur["goal"] and cur["done_when"]:
            agreed = True
            break
        who = PARTNER[who]
    if not (cur["goal"] and cur["done_when"]):
        piece.update(theme="", goal="", done_when="")
        piece["goal_log"] = []
        save_state(work, st)
        return "goal_fail"
    last_speaker = who if agreed else PARTNER[who]
    put(">> GOAL FIXED: " + short(cur["goal"], 36))
    piece["theme"] = cur["theme"] or short(cur["goal"], 28)
    st["phase"] = "build"
    st["next_actor"] = PARTNER[last_speaker]
    show_card(piece, "goal fixed. build starts", [])
    save_state(work, st)
    return "goal"
