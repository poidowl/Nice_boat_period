# Genesis Drama 01 — who picks up the cue?

In live coding, compare the last two acknowledged comic lines with the latest
added code. Require both comics and a recognized edit. The three tags are
COLOR, MOTION and SHAPE. The hand-written detectors see words and source
patterns, not pixels or intention. If several tags fit, prefer a shared
speech/edit tag, then table order.

* ECHO — both comics mentioned it. Build on the joke, request a 0 ms gap.
* PICK UP — one did. Ask for more, request 130 ms.
* TURN — neither did. Change perspective, request 280 ms.

The MC and first reply get a direction on alternating trials. CONTROL keeps
the usual prompts and pacing. Without an MC endpoint, short bilingual lines
and a neutral control run on the MC cadence. Existing voice engines, reading
and the station gates still decide what airs. The request can precede playback
because of lookahead. Only acknowledged MC and comic lines count. Skipped
or dropped pairs, a timeout, or restarting mid-scene can lose a trial.

The left panel shows the current mouth pose and facial cue on the playback
clock. Below, MC SAID shows detected topics in the submitted MC text. MATCH
means that the next comic's text mentions the target edit category. These
are lexical proxies. Alternation is descriptive, with possible carryover,
not evidence of a causal effect, emotion or audience response.

Local work files: genesis_drama.json for completed counts and last scene,
genesis_drama.jsonl for per-trial tags and spool IDs, genesis_drama.panel
for the fixed English display. No source snippets or dialogue in these files.
Create genesis_drama.off in the work directory to stop new trials.
The dedicated MYNA rehearsal still uses its original overlay.
