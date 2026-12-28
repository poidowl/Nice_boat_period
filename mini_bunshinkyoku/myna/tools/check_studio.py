#!/usr/bin/env python3
"""Local producer -> actual studio -> Blood -> FFmpeg. No model, live files or network."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

import rehearse
import test_coop as coop


def takes():
    # Real producer. Only its model service is replaced by the existing script.
    studio = coop.Env()
    studio.setUp()
    try:
        script = coop.Script(coop.GOAL + coop.flat(coop.CYCLES[:3]) +
                             list(coop.CYCLES[2]) + [coop.CYCLES[3][1]])
        turns = []
        for i in range(5):
            if i in (2,3):
                state = coop.C.load_state(studio.work)
                state['piece']['coder'] = 'robo' if i == 2 else 'maru3'
                coop.C.save_state(studio.work, state)
            result = coop.C.play_coop(
                studio.work, coop.sp.Subject.coop("maru3",coop.C.snapshot(studio.work)),
                coop.BRAINS, streamer=script, self_review=(i == 4))
            rows = [ev for ev in coop.events(studio.work) if ev['seg'] == result['seg']]
            assert rows[0]['t']=='start' and rows[-1]['t']=='end' and rows[-1]['ok']
            if i:
                turns.append(rows)
        assert not script.replies
        return turns
    finally:
        studio.tearDown()


def read_tape(tape, exe):
    raw = tape.read_bytes()
    assert raw and len(raw) % 48 == 0
    packets = [raw[i:i+48] for i in range(0,len(raw),48)]
    events = [n for h in packets for n in h[8:8+h[5]]]
    audit = [json.loads(row) for row in subprocess.check_output(
        [exe, '--audit'], input=raw, timeout=10).splitlines()]
    assert len(packets) == len(audit)
    return packets, events, audit


def integration(args, root):
    rows = takes()
    exe = rehearse.stage(root, args)
    out = root / 'snow.mp4'
    tape = root / 'snow.myn'
    work = root / 'work'
    path = work / "selfportrait/events.jsonl"
    off = work / 'myna.off'
    path.parent.mkdir(parents=True)
    # An old abandoned take must not be replayed at startup.
    def send(events):
        with path.open('a', encoding='utf8') as f:
            for event in events:
                print(json.dumps(event,ensure_ascii=True),file=f)
    send(rows[0])
    env = {k:v for k,v in os.environ.items() if k in ('LANG','LC_ALL','TMPDIR','PATH','TZ','MINI_FFMPEG')}
    env.update(HOME=str(root), MINI_MYNA_AUDIT=str(tape), MINI_MYNA_FLAGS='0',
               MINI_MYNA_OFF_FILE=str(off), MINI_MYNA_REHEARSAL='1', BROWSER_SRC='0',
               MANZAI_BAND='0', PYTHONDONTWRITEBYTECODE='1',
               MINI_BLOOD_AIR='/deliberately/missing/sender')
    # The integrated build must prefer itself, regardless of split-mode variables.
    p = subprocess.Popen([exe,'--work',work,'--out',out,'--duration-sec','12',
                          '--sw-encode'], cwd=root, env=env)
    try:
        deadline = time.monotonic()+9
        while not tape.exists() or tape.stat().st_size < 48*4:
            assert time.monotonic()<deadline and p.poll() is None, 'no video'
            time.sleep(.04)
        for i,block in enumerate(rows):
            send(block)
            time.sleep(1.1 if i != 2 else 1.85)
        off.touch()
        time.sleep(.5)
        send(rows[0])
        time.sleep(.8)
        off.unlink()
        time.sleep(.5)
        send(rows[1])
        assert p.wait(timeout=20)==0
    finally:
        if p.poll() is None:
            p.terminate()
            try:
                p.wait(timeout=3)
            except subprocess.TimeoutExpired:
                p.kill()
                p.wait()
    packets, events, audit = read_tape(tape, exe)
    print('Operators',events,flush=True)
    last = audit[-1]
    print('Totals', {k:last[k] for k in ('observed','retained','rolled_back','lost','provisional')},flush=True)
    ops = [n for n in events if 1<=n%64<=12]
    # Body, head, two failed signs, accepted nose, head. The old-code zoom and
    # the extra "+ ..." copy in terminal lines must not add any operations.
    assert ops == [2,1,132,131, 1,132,131, 1,3, 1,3, 1,132,133,131, 1,132,131], ops
    assert events.count(25)==events.count(26)==1
    assert [n for i,n in enumerate(events) if n in (18,19) and i+1<len(events) and events[i+1]==22] == [18,19,18,18,19]
    assert any(a['reason']==25 and a['visible'] and a['discarded']==2 for a in audit)
    assert any(a['actor']==2 and a['part_count']==2 and a['replay']>0 for a in audit)
    assert any(h[4]==0 for h in packets)
    assert not any(a['visible'] or h[5] for a,h in zip(audit,packets) if h[4]==0)
    assert last['observed']==18 and last['retained']==14 and last['rolled_back']==4
    assert last['provisional']==last['lost']==0
    assert tape.stat().st_mode & 0o077 == 0
    probe = subprocess.check_output([shutil.which('ffprobe'),'-v','error','-select_streams','v:0',
                                    '-show_entries','stream=nb_frames','-of','csv=p=0',out])
    assert int(probe) == len(audit)
    assert subprocess.run([exe,'--work',work,'--out',root/'no.mp4','--duration-sec','1','--sw-encode'],
                          cwd=root,env=env,capture_output=True,timeout=10).returncode!=0
    assert len(tape.read_bytes()) == 48*len(audit)
    print('OK  actual play_coop fixture, alternating editors, rejection, revision, restart, cut, private tape, frame count')


def failed_encoder(root):
    # An encoder can fail after frame one. Never report a clean trailer.
    env = {k:v for k,v in os.environ.items() if k in ('LANG','LC_ALL','TMPDIR','PATH','TZ')}
    env.update(HOME=str(root), MINI_FFMPEG=shutil.which('false') or '/usr/bin/false',
               BROWSER_SRC='0', MANZAI_BAND='0', PYTHONDONTWRITEBYTECODE='1')
    proc = subprocess.run([root/'target/release/myna_studio_trial','--duration-sec','2',
                           '--work',root/'failure','--out',root/'failed.mp4','--sw-encode'],
                          env=env, cwd=root, capture_output=True, timeout=15)
    assert proc.returncode == 1, (proc.returncode, proc.stderr[-500:])
    assert b'Blood sender did not finish cleanly' in proc.stderr, proc.stderr[-500:]
    print('OK  early encoder exit reaches the supervisor')


if __name__ == '__main__':
    ap=argparse.ArgumentParser(description=__doc__)
    ap.add_argument('studio', type=Path)
    options=ap.parse_args()
    options.tape=None
    with tempfile.TemporaryDirectory(prefix='myna-coop-') as tmp:
        integration(options, Path(tmp).resolve())
        failed_encoder(Path(tmp).resolve())
