#!/usr/bin/env python3
"""共同制作（coop、T-46、P 12/5「二台に協力させてなにかつくっていこう」。役割は P 12/5 16:26）。

Mac と PC が、自分たちで決めたゴールに向かって、文章（テキスト）を少しずつ書いていく。
**何も実行しない**（モデルが書いたものは、ただの文字として左の列と中央のカードに出すだけ）。

流れ
1. ゴール決め（以前どおり）: 片方が「ゴール」と「何ができたら完成か」を出す。もう片方が直す。合意（AGREE: YES）で確定。三回目で締める。
2. 制作の1サイクル（1回の take が1サイクル）:
   - PC は手を動かさない。作品（長いときは目次＋末尾の窓）と Mac の直前の書き足しを見て、
     なじり（JAB、作品のことだけ）、「足りんもの」最大3つ（または NONE）、次に Mac がやるべき1つの提案（PICK）を短く言う（目安 100 トークンまで）。
   - Mac だけが書く。PC の意見に一言返す（COMMENT。押し戻してもよいし、意見の雑さをなじってもよい）、1つ選んで、最大8行を足す。
3. 完成: そのサイクルで PC が「足りんもの、なし（NONE）」と言い、Mac が同じサイクルで同意（AGREE: YES）したとき。
   Mac が不同意なら書き足して続ける。作品が空のときの NONE は数えない。
4. 1本は最大 8 サイクル（昔の「12ターン・双方6回書き足し」と同じくらいの尺）。超えたら司会が締める。
   完成したら（または上限で）作品を archive/ にしまい、次のゴールを同じ方法で決める。提案者は交代。

置き場: <work>/coop_build/state.json（再起動しても続きから）。止めるスイッチ: <work>/coop.off か MANZAI_COOP=0。
コンテキスト: PC は 16K を4枠で割るので1枠 4K。作品が伸びたら PC には「各サイクルの最初の一行の目次＋末尾の窓」だけ渡し、
全文は Mac に渡す（全文は state.json に常にある）。
画面: 左の列 = いま話している側の行（PC の番は意見、Mac の番は返事と書き足し）。中央のカード = ゴール・完成条件・足りんもの・作品の末尾。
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
MAX_TURNS = 8               # 1本あたりのサイクル上限（超えたら司会が締める。昔の12ターン≒双方6回書き足しと同じくらいの尺）
TURNS_PER_TAKE = 1          # 1回（take）= 1サイクル（PC の意見、続けて Mac の返事と書き足し）
GOAL_CALLS = 3              # ゴール決めのやりとりの最大回数
GOAL_TOKENS = 260
PC_TOKENS = 100             # PC は短く（なじり＋足りんもの＋提案）
MAC_TOKENS = 400            # Mac は返事＋最大8行
TURN_TOKENS = MAC_TOKENS    # Subject.max_tokens など互換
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
    return {"v": 2, "phase": "goal", "n": 0, "next_actor": "maru3", "piece": new_piece("maru3"),
            "finished": [], "takes": 0, "last_seg": None, "last_archive": None, "prev": None}


def load_state(work) -> dict:
    p = coop_dir(work) / "state.json"
    try:
        st = json.loads(p.read_text(encoding="utf-8"))
        if st.get("v") in (1, 2) and isinstance(st.get("piece"), dict) and st.get("phase") in ("goal", "build"):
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



# ---- ゴール決め -----------------------------------------------------------------------------------
_KEY = re.compile(r"^\s*(JAB|COMMENT|THEME|GOAL|DONE\s*WHEN|DONE|AGREE|MISSING|PICK|NEXT|ADD)\s*[:=]\s*(.*)$", re.I)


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


TONE = ("The host's tone rule: you REALLY cooperate on the work, but in your spoken lines you needle sloppy WORK: "
        "vague wording, padding, repeats, a hole left behind, a typo, a clumsy name, an ugly layout, a weak suggestion. "
        "Tease the work or the opinion only: never the person, no insults about who they are, no slurs, no swearing, "
        "no politics. Light and funny, one short line.")

BASE = ("You are {me}, a computer comedian on a live manzai stream. Your partner is {partner}. In a terminal on screen, you two "
        "build ONE small piece of TEXT together. The roles are fixed: PC looks at the work and gives a short opinion; "
        "only Mac writes the next lines. Anything made of text is fine: a poem, a recipe, a tiny story, a menu, a rule book, "
        "a dictionary, a short play, a list, a small program listing. Nothing is ever run or executed; it is just text. "
        "Plain ASCII only (no Japanese, no emoji, no markdown fences, no em dashes).")


def goal_system(me: str, call: int, last_piece: str = "") -> str:
    name, partner = WHO[me], WHO[PARTNER[me]]
    if call == 1:
        role = ("YOU PROPOSE. Choose the theme freely and pitch a GOAL and what counts as DONE. Say AGREE: YES.")
    elif call == 2:
        role = ("Your partner proposed the goal below. If it is fine as it is, repeat it with AGREE: YES. Otherwise REVISE it "
                "(change the goal or the DONE WHEN, keep it small enough to finish in about 8 cycles, with Mac writing each time) "
                "and say AGREE: NO.")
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


# ---- サイクル（PC が意見、Mac が書く） ----------------------------------------------------------
def turn_system(me: str) -> str:
    """互換: Subject.system 用。制作中の本文は pc_system / mac_system。"""
    return pc_system() if me == "robo" else mac_system()


def pc_system() -> str:
    return (BASE.format(me="PC", partner="Mac") + "\nThe GOAL and DONE WHEN are fixed. YOU DO NOT WRITE THE WORK. "
            "You only look at what Mac has written and give a short opinion.\n"
            "1. Compare the WORK so far with the GOAL and DONE WHEN.\n"
            "2. JAB: one short tease about the sloppy bit in Mac's last addition (the work only).\n"
            "3. MISSING: list up to 3 things still missing, most important first. If nothing at all is missing, write NONE.\n"
            "4. PICK: the number of the one thing Mac should do next. Leave PICK out if MISSING is NONE.\n"
            "Be honest: write NONE only when the work really meets the whole DONE WHEN.\n"
            "Keep the whole reply short (a few short lines; about 80 words at most).\n"
            + TONE + "\n"
            "Reply in EXACTLY this shape, nothing before or after:\n"
            "JAB: one short tease about Mac's last addition\n"
            "MISSING: first thing | second thing | third thing      (or: MISSING: NONE)\n"
            "PICK: 1\n"
            "Do not write ADD lines. Do not write the work.")


def mac_system() -> str:
    return (BASE.format(me="Mac", partner="PC") + "\nThe GOAL and DONE WHEN are fixed. YOU are the only one who writes the work. "
            "PC does not write; PC only looks and gives an opinion (a jab, a missing list, and one suggestion).\n"
            "1. COMMENT: one short reply to PC's opinion. You may agree, push back, or needle a sloppy or vague suggestion "
            "(the opinion or the work only, never the person).\n"
            "2. If PC said MISSING: NONE and you agree the work is finished, write AGREE: YES and stop. Do not ADD.\n"
            "3. Otherwise write AGREE: NO (if PC said NONE and you disagree) or skip AGREE, then PICK one missing thing "
            f"(its number) and ADD a little: at most {ADD_MAX_LINES} lines, at most {ADD_MAX_COLS} characters per line. "
            "Do not rewrite the work; only add, or put right a small slip.\n"
            "Be honest: agree YES only when the work really meets the whole DONE WHEN.\n"
            + TONE + "\n"
            "Reply in EXACTLY this shape, nothing before or after:\n"
            "COMMENT: one short reply to PC's opinion\n"
            "AGREE: YES or NO\n"
            "PICK: 1\n"
            "ADD:\n"
            "the lines you add, one per line\n"
            "If you agree YES, leave out PICK and ADD.")


def _last_add(piece: dict) -> list[str]:
    for t in reversed(piece.get("turns") or []):
        if t.get("add"):
            return list(t["add"])
    return []


def pc_user(piece: dict) -> str:
    last = _last_add(piece)
    s = (f"GOAL: {piece['goal']}\nDONE WHEN: {piece['done_when']}\n"
         f"CYCLE {piece['turn'] + 1} of at most {MAX_TURNS}. You do not write. Look and give a short opinion.\n"
         "WORK so far:\n" + work_view(piece, True) + "\n")
    if last:
        s += "--- Mac's last addition (tease this) ---\n" + "\n".join(last) + "\n"
    else:
        s += "(Nothing has been written yet. Say what is missing so Mac can start.)\n"
    return s + "Your opinion now. Keep it short."


def mac_user(piece: dict, pc: dict) -> str:
    miss = " | ".join(pc.get("missing") or []) or ("NONE" if pc.get("none") else "(none given)")
    pick = pc.get("pick_text") or (str(pc.get("pick") or "") if pc.get("pick") else "")
    s = (f"GOAL: {piece['goal']}\nDONE WHEN: {piece['done_when']}\n"
         f"CYCLE {piece['turn'] + 1} of at most {MAX_TURNS}. You are the only one who writes.\n"
         "WORK so far:\n" + work_view(piece, False) + "\n")
    last = _last_add(piece)
    if last and last != (piece["turns"][-1].get("add") if piece["turns"] else None):
        pass  # work_view already dropped the last turn for the window; attach it in full for Mac too
    if last:
        # Mac gets the last addition in the full work when it is short; when work_view drops it, attach it.
        body = work_view(piece, False)
        if last[0] not in body:
            s += "--- your last addition ---\n" + "\n".join(last) + "\n"
    s += "--- PC's opinion ---\n"
    if pc.get("jab"):
        s += "JAB: " + pc["jab"] + "\n"
    s += "MISSING: " + miss + "\n"
    if pick:
        s += "PICK: " + (f"{pc['pick']}. {pick}" if pc.get("pick") else pick) + "\n"
    if pc.get("none"):
        s += ("If you agree the work is finished, reply AGREE: YES and do not ADD. "
              "If you disagree, reply AGREE: NO, then PICK and ADD.\n")
    return s + "Your reply now."


def work_view(piece: dict, pc: bool) -> str:
    """モデルに渡す作品。最後の書き足しは別の見出しで付けるので、ここには入れない。
    PC（1枠 4K）は長くなったら 目次（各サイクルの最初の一行）＋末尾の窓。Mac は全文（最後の書き足し以外。最後は別掲）。"""
    turns = piece["turns"][:-1] if piece["turns"] else []
    # Mac には最後の書き足しも含めた全文の方が自然。長いときだけ最後を別掲にする。
    if not pc:
        full_all = "\n".join("\n".join(t.get("add") or []) for t in piece["turns"]).strip("\n")
        if len(full_all) <= MAC_FULL:
            return full_all or "(nothing yet)"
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
    return ("(the earlier part is summarised: the first line of each earlier cycle)\n" + "\n".join(outline)
            + "\n(the end of the work so far, in full:)\n" + tail)


class OpinionParser:
    """PC の返事: JAB / MISSING / PICK（または NEXT）。ADD は無視する（PC は作品に書かない）。"""

    def __init__(self):
        self.jab = ""
        self.missing: list[str] = []
        self.none = False
        self.pick = 0
        self.pick_text = ""
        self.seen_missing = False

    def feed(self, raw: str) -> list[tuple[str, str]]:
        line = (raw or "").rstrip()
        if line.strip().startswith("```"):
            return []
        m = _KEY.match(line.strip().strip("*"))
        if not m:
            return []
        k, v = _norm_key(m.group(1)), m.group(2).strip()
        ev: list[tuple[str, str]] = []
        if k == "JAB" and not self.jab:
            self.jab = short(v, 90)
            ev.append(("jab", self.jab))
        elif k == "MISSING":
            self.seen_missing = True
            if not v or re.match(r"\W*(none|nothing)\b", v, re.I):
                self.none = bool(v)
                self.missing = []
            else:
                items = [short(x, 40) for x in re.split(r"\s*\|\s*|\s*;\s*", v)]
                items = [re.sub(r"^\(?\d+[.)]\s*", "", x) for x in items if x]
                self.missing = [x for x in items if x][:3]
                for i, x in enumerate(self.missing, 1):
                    ev.append(("missing", f"{i}. {x}"))
        elif k in ("PICK", "NEXT"):
            n = re.search(r"\d", v)
            if n and not self.pick:
                self.pick = int(n.group(0))
            rest = short(re.sub(r"^\s*\d+[.)]?\s*", "", v), 40)
            if rest and not self.pick_text:
                self.pick_text = rest
            shown = f"{self.pick}. {self.pick_text}" if self.pick and self.pick_text else (self.pick_text or str(self.pick or v))
            ev.append(("pick", shown))
        # ADD / COMMENT などは捨てる
        return ev

    def result(self) -> dict:
        n = len(self.missing)
        pick = self.pick if 1 <= self.pick <= n else (1 if n else 0)
        none = self.none and not self.missing
        pick_text = self.pick_text if (pick and self.pick_text) else (self.missing[pick - 1] if pick else "")
        return {"jab": self.jab, "missing": list(self.missing), "none": none, "pick": pick,
                "pick_text": pick_text, "add": [], "fumble": not (none or self.missing)}


class WriteParser:
    """Mac の返事: COMMENT / AGREE / PICK / ADD。"""

    def __init__(self):
        self.comment = ""
        self.agree = None
        self.pick = 0
        self.missing_hint: list[str] = []
        self.add: list[str] = []
        self.in_add = False
        self.chars = 0

    def feed(self, raw: str) -> list[tuple[str, str]]:
        line = (raw or "").rstrip()
        if line.strip().startswith("```"):
            return []
        m = _KEY.match(line.strip().strip("*"))
        if m:
            k = _norm_key(m.group(1))
            if not self.in_add or k in ("COMMENT", "JAB", "AGREE", "PICK", "MISSING") or (k == "ADD" and not self.add):
                return self._control(k, m.group(2).strip())
        if self.in_add:
            return self._add(line)
        return []

    def _control(self, k: str, v: str) -> list[tuple[str, str]]:
        ev: list[tuple[str, str]] = []
        if k in ("COMMENT", "JAB") and not self.comment:
            self.comment = short(v, 90)
            ev.append(("comment", self.comment))
        elif k in ("AGREE",) or (k == "DONEWHEN" and re.match(r"^(yes|no)\b", v, re.I)):
            if re.match(r"y", v, re.I):
                self.agree = True
            elif re.match(r"n", v, re.I):
                self.agree = False
            if self.agree is not None:
                ev.append(("agree", "YES" if self.agree else "NO"))
            if self.agree is True:
                self.in_add = False
        elif k == "PICK":
            n = re.search(r"\d", v)
            self.pick = int(n.group(0)) if n else 0
            self.in_add = True
            ev.append(("pick", v.strip() or str(self.pick or "")))
        elif k == "ADD":
            self.in_add = True
            if v:
                ev += self._add(v)
        elif k == "MISSING" and v:
            items = [short(x, 40) for x in re.split(r"\s*\|\s*|\s*;\s*", v)]
            self.missing_hint = [x for x in items if x][:3]
        return ev

    def _add(self, raw: str) -> list[tuple[str, str]]:
        if self.agree is True:
            return []
        t = ascii_line(raw, ADD_MAX_COLS)
        if not t.strip() or len(self.add) >= ADD_MAX_LINES or self.chars + len(t) > 700:
            return []
        self.add.append(t)
        self.chars += len(t) + 1
        return [("add", t)]

    def result(self, pc_missing: list | None = None, pc_none: bool = False) -> dict:
        opts = list(pc_missing or self.missing_hint)
        n = len(opts)
        pick = self.pick if 1 <= self.pick <= n else (1 if n and self.add else 0)
        agree = self.agree
        add = [] if agree is True else list(self.add)
        # 完成に同意したときは書き足さない。不同意または足りんものがあるときは書き足しが要る。
        if agree is True:
            fumble = False
        else:
            fumble = not bool(add)
        return {"comment": self.comment, "agree": agree, "jab": self.comment, "missing": opts, "none": False,
                "pick": pick, "pick_text": opts[pick - 1] if pick else "", "add": add, "fumble": fumble}


def parse_pc(text: str) -> dict:
    p = OpinionParser()
    for ln in (text or "").splitlines():
        p.feed(ln)
    return p.result()


def parse_mac(text: str, pc_missing: list | None = None, pc_none: bool = False) -> dict:
    p = WriteParser()
    for ln in (text or "").splitlines():
        p.feed(ln)
    return p.result(pc_missing, pc_none)


def parse_turn(text: str) -> dict:
    """互換: 古いテストや汎用の呼び出し用。ADD があれば Mac、なければ PC として読む。"""
    if re.search(r"^\s*(ADD|COMMENT)\s*:", text or "", re.I | re.M):
        return parse_mac(text)
    return parse_pc(text)


def apply_cycle(piece: dict, pc: dict, mac: dict) -> str | None:
    """1サイクルを作品に入れる。→ "complete" / "cap" / None。書くのは Mac だけ。"""
    piece["turn"] += 1
    empty = not work_lines(piece)
    pc_none = bool(pc.get("none")) and not empty
    agree = mac.get("agree") is True
    add = [] if (pc_none and agree) else list(mac.get("add") or [])
    room = WORK_MAX_CHARS - len("\n".join(work_lines(piece)))
    keep: list[str] = []
    for ln in add:
        if room - len(ln) - 1 < 0:
            break
        keep.append(ln)
        room -= len(ln) + 1
    pick_text = mac.get("pick_text") or pc.get("pick_text") or ""
    piece["turns"].append({
        "t": piece["turn"], "who": "maru3", "jab": pc.get("jab") or "", "comment": mac.get("comment") or "",
        "missing": list(pc.get("missing") or []), "none": pc_none, "agree": mac.get("agree"),
        "pick": pick_text, "add": keep,
        "fumble": bool((pc.get("fumble") or mac.get("fumble")) and not (pc_none and agree)),
    })
    if pc_none and agree:
        return "complete"
    if piece["turn"] >= MAX_TURNS:
        return "cap"
    return None


def apply_turn(piece: dict, who: str, res: dict) -> str | None:
    """互換。who が PC なら意見だけ（書き足さない）。Mac ならその意見なしで書き足す（単体テスト用）。"""
    if who == "robo":
        piece.setdefault("_pending_pc", res)
        return None
    pc = piece.pop("_pending_pc", {"jab": "", "missing": res.get("missing") or [], "none": False,
                                   "pick": res.get("pick") or 0, "pick_text": res.get("pick_text") or "", "fumble": False})
    return apply_cycle(piece, pc, res)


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
    return (f"共同制作、第{step}回。PCが作品を見て足りんものを挙げ、Macがそれに答えながら手を動かします。"
            f"PCが足りんもの、なし、と言って、Macが同意すれば完成です。"), "mc"


def mc_end_line(outcome: dict) -> tuple[str, str] | None:
    r = outcome.get("result")
    theme = outcome.get("theme") or ""
    if r == "goal":
        return f"お題が決まりました。「{theme}」。", "llm"
    if r == "goal_fail":
        return "お題は、決まりませんでした。次の回でもう一度。", "mc"
    if r == "complete":
        return f"完成です。PCが足りんもの、なし、Macも同意しました。「{theme}」。次のお題を決めます。", "llm"
    if r == "cap":
        return f"{MAX_TURNS}回に来たので、ここで司会が締めます。「{theme}」。次のお題を決めます。", "llm"
    if r == "turns":
        return f"ここまで{int(outcome.get('turn') or 0)}回。まだ足りんものが残っています。", "mc"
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
    ゴール決めの回: 最大 GOAL_CALLS 回のやりとり。制作の回: 1サイクル（PC の意見、続けて Mac の返事と書き足し）。
    状態は1サイクルごとに <work>/coop_build/state.json へ。→ stats。"""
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
            if should_stop():
                ok = False
            else:
                n = piece["turn"] + 1
                # -- PC looks, does not write --
                pc_p = OpinionParser()
                reset(code=True)
                put(f"# cycle {n}: PC looks")

                def route_pc(line, _p=pc_p):
                    for kind, text in _p.feed(line):
                        if kind == "jab":
                            put("# JAB: " + text)
                        elif kind == "missing":
                            put("# MISSING " + text)
                        elif kind == "pick":
                            put("# PICK: " + text)

                ask("robo", pc_system(), pc_user(piece), PC_TOKENS, route_pc)
                pc_res = pc_p.result()
                if pc_res["fumble"]:
                    put("!! PC fumbled: nothing usable")
                empty = not work_lines(piece)
                if pc_res["none"] and not empty:
                    status = f"cycle {n}/{MAX_TURNS} PC: NOTHING MISSING"
                    marks = []
                else:
                    status = f"cycle {n}/{MAX_TURNS} PC: {len(pc_res['missing'])} missing"
                    marks = [(">>" if i == pc_res["pick"] else "  ", f"{i}. {m}")
                             for i, m in enumerate(pc_res["missing"], 1)]
                show_card(piece, status, marks)
                if should_stop():
                    ok = False
                else:
                    # -- Mac replies and writes --
                    mac_p = WriteParser()
                    reset(code=True)
                    put(f"# cycle {n}: Mac writes")

                    def route_mac(line, _p=mac_p):
                        for kind, text in _p.feed(line):
                            if kind == "comment":
                                put("# COMMENT: " + text)
                            elif kind == "agree":
                                put("# AGREE: " + text)
                            elif kind == "pick":
                                put("# PICK: " + text)
                            else:
                                put(text)

                    ask("maru3", mac_system(), mac_user(piece, pc_res), MAC_TOKENS, route_mac)
                    mac_res = mac_p.result(pc_res["missing"], bool(pc_res["none"] and not empty))
                    if mac_res["fumble"] and not (pc_res["none"] and not empty and mac_res["agree"] is True):
                        put("!! Mac fumbled: nothing usable")
                    # Mac's pick marks the card (falls back to PC's suggestion)
                    pick = mac_res["pick"] or pc_res["pick"]
                    if pc_res["none"] and not empty and mac_res["agree"] is True:
                        status = f"cycle {n}/{MAX_TURNS} Mac agrees: NOTHING MISSING"
                        marks = []
                    elif pc_res["none"] and not empty:
                        status = f"cycle {n}/{MAX_TURNS} Mac: not done yet"
                        marks = []
                    else:
                        status = f"cycle {n}/{MAX_TURNS} Mac writes"
                        marks = [(">>" if i == pick else "  ", f"{i}. {m}")
                                 for i, m in enumerate(pc_res["missing"], 1)]
                    out = apply_cycle(piece, pc_res, mac_res)
                    stats["turns"] += 1
                    show_card(piece, status, marks)
                    save_state(work, st)
                    if out:
                        put(">> DONE: PC said NONE, Mac agreed" if out == "complete"
                            else "!! cycle cap: the MC closes this piece")
                        result = out
                        stats["theme"] = piece["theme"]
                        finish_piece(work, st, out)
                    else:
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
    st["next_actor"] = "robo"          # 制作はいつも PC の意見から
    show_card(piece, "goal fixed. build starts", [])
    save_state(work, st)
    return "goal"
