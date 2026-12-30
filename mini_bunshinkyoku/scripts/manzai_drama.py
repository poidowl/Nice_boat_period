"""Genesis Drama. Only fixed categories go to the persistent stage monitor."""
import json
import os
import re
import time
from collections import deque
from pathlib import Path

# One shared vocabulary, separate observable evidence for speech and edits.
CUES = {
    "COLOR": (r"色|赤|青|緑|光|輝|color|glow|\bred\b|blue|green", r"fillStyle|strokeStyle|colou?r|rgba?\(|shadowBlur"),
    "MOTION": (r"回転|動[きくい]|揺|走|飛|回る|速|spin|mov(?:e|ing)|speed|fly|jump", r"rotate\(|translate\(|velocity|requestAnimationFrame|animate\("),
    "SHAPE": (r"丸|四角|形|円|線|circle|square|shape|triangle", r"\b(?:arc|ellipse|fillRect|strokeRect|lineTo|rect)\("),
}


def tags(text, index=0):
    return [name for name, pair in CUES.items() if re.search(pair[index], text, re.I)]


def observe(pair, added):
    if len(pair) != 2 or {x[0] for x in pair} != {"maru3", "robo"}:
        return
    edit = tags("\n".join(added), 1)
    if not edit:
        return
    left, right = [tags(t) for _, t in pair]
    target = next((v for v in edit if v in right or v in left), edit[0])
    move = ("ECHO" if target in left and target in right else
            "PICK UP" if target in left or target in right else "TURN")
    return dict(first=pair[0][0], a=left, b=right, edit=edit, target=target, move=move)


def instruction(scene):
    if not scene:
        return "", ""
    target = scene["target"]
    action = {"ECHO": ("Top their shared joke", "二人のネタをもう一段膨らませる"),
              "PICK UP": ("Pick up one comic's observation", "片方の気づきを拾う"),
              "TURN": ("Surprise both with a new angle", "二人に別の見方を振る")}[scene["move"]]
    return (f"{action[0]} using the {target.lower()} change. Invite a comeback.",
            action[1] + "。変更の" + {"COLOR":"色", "MOTION":"動き", "SHAPE":"形"}[target] + "で次の返しを誘う。")


class Lab:
    def __init__(self, work):
        self.work = Path(work)
        self.path = self.work / "genesis_drama.json"
        self.counts = [0] * 4  # direct hits, direct trials, control hits, control trials
        self.last = None
        try:
            saved = json.loads(self.path.read_text())
            counts = saved["counts"]
            if len(counts) == 4 and all(type(x) is int and x >= 0 for x in counts):
                self.counts = counts
                self.last = saved.get("last") if isinstance(saved.get("last"), dict) else None
        except (OSError, ValueError, TypeError, KeyError):
            pass
        self.pending = deque(maxlen=32)
        self.pair = deque(maxlen=2)
        self.open = None
        self.publish()

    def publish(self):
        s = self.open or self.last or {}
        try:
            tmp = self.path.with_suffix(".tmp")
            tmp.write_text(json.dumps(dict(counts=self.counts, last=self.last)))
            os.replace(tmp, self.path)
            rows = [" ".join(map(str, self.counts))]
            for k in ("first", "a", "b", "target", "move", "arm", "mc", "result"):
                v = s.get(k)
                rows.append((" ".join(v) if isinstance(v, list) else v) or "-")
            tmp.write_text("\n".join(rows).upper())
            os.replace(tmp, self.path.with_suffix(".panel"))
        except (OSError, TypeError, AttributeError):
            pass

    def plan(self, added):
        if self.open or any(x[3] for x in self.pending) or (self.work / "genesis_drama.off").exists():
            return
        s = observe(self.pair, added)
        if s:
            s["arm"] = "CUE" if (self.counts[1]+self.counts[3]) % 2 == 0 else "CONTROL"
        return s

    def cue(self):
        # Generation runs ahead of playback. Reserve just the first reply.
        scene = self.open
        for _, actor, _, plan, _ in self.pending:
            if plan:
                scene = plan
            elif actor in ("robo", "maru3"):
                scene = None
        return scene

    def queue(self, seq, actor, text, scene=None):
        if seq is not None:
            if scene:
                scene = dict(scene, seq=seq)
            self.pending.append((seq, actor, text, scene, time.monotonic()))

    def poll(self, acks):
        now = time.monotonic()
        if self.open and now > self.until:
            self.open = None
            self.publish()
        while self.pending:
            seq, actor, text, scene, at = self.pending[0]
            status = acks.get(seq, {}).get("status")
            if now-at < 90 and status not in ("aired", "skipped", "dropped"):
                break
            self.pending.popleft()
            if status != "aired":
                if self.open:
                    self.open = None
                    self.publish()
                continue
            if scene:
                self.open = dict(scene, result="WAITING", mc=tags(text), seq=seq)
                self.until = now + 60
                self.publish()
            elif actor in ("maru3", "robo"):
                self.pair.append((actor, text))
                if self.open:
                    s = self.open
                    hit = s["target"] in tags(text)
                    i = 0 if s["arm"] == "CUE" else 2
                    self.counts[i] += int(hit)
                    self.counts[i+1] += 1
                    self.last = dict(s, reply=tags(text), actor=actor, reply_seq=seq,
                                     result="MATCH" if hit else "OTHER")
                    self.open = None
                    try:
                        with (self.work/"genesis_drama.jsonl").open("a") as f:
                            print(json.dumps(self.last), file=f)
                    except OSError:
                        pass
                    self.publish()


def short_line(scene):
    if scene["arm"] == "CONTROL":
        return "さて、次はどうなるんやろ。", "What happens next?"
    lead, intro = {
        "ECHO": ("二人ともそこを見るんやね。", "Both of you noticed!"),
        "PICK UP": ("そこ、もうちょい聞かせて。", "Tell me more."),
        "TURN": ("ちょっと待って。", "Hang on."),
    }[scene["move"]]
    question, en = {
        "COLOR": ("その色、誰の趣味なん？", "Who picked that color?"),
        "MOTION": ("その動き、まねできる？", "Can you move like that?"),
        "SHAPE": ("その形、何に見える？", "What does that shape remind you of?"),
    }[scene["target"]]
    return lead + question, intro + " " + en
