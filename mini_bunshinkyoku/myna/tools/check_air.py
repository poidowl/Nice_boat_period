#!/usr/bin/env python3
"""Check the wire protocol, learner, pixel mask and AAC stream using only synthetic inputs."""
from collections import Counter, defaultdict, deque
import argparse
import json
from pathlib import Path
from random import Random
import shutil
import subprocess as sp
from tempfile import TemporaryDirectory

PROBE = b'MYNA/1 1280x720@30 rgb24 s16le/24000/1\n'
W, H = 1280, 720
RGB = bytes(range(256)) * (W * H * 3 // 256)


def header(ops=(), mode=1, flags=0):
    assert len(ops) <= 40
    return (b'MYN\1' + bytes((mode, len(ops), flags, 0)) + bytes(ops)).ljust(48, b'\0')


def protocol(exe):
    assert sp.check_output([exe, '--probe'], timeout=2) == PROBE
    bad = [b'bad', bytes(48), header((0,)), header((24,)), header((13,)), header((67,)), header((69,)), header((128,)), header((145,)),
           header(flags=8), header(mode=3), header()[:-1] + b'!',
           header()[:5] + b'\x29' + bytes(42)]
    for frame in bad:
        assert sp.run([exe, '--audit'], input=frame, timeout=2).returncode == 65
    assert sp.run([exe, '--raw'], input=header() + RGB[:-1], timeout=2).returncode == 65
    with TemporaryDirectory() as directory:
        path = Path(directory)
        sink = path / 'bad.mp4'
        # No FFmpeg process should even be opened on malformed or missing first input.
        cmd = [exe, '--myna-v1', 'ffmpeg', path/'missing.pcm', 'cpu', 'file', sink]
        for data in (b'', header() + RGB[:-1], bytes(48) + RGB):
            assert sp.run(cmd, input=data, timeout=2).returncode == 65
        assert not sink.exists()
        assert sp.run(cmd[:2] + ['/usr/bin/false'] + cmd[3:], input=header() + RGB,
                      stderr=sp.DEVNULL, timeout=4).returncode != 0
        assert sp.run(cmd[:-2] + ['relay', '0', 'rtmp://test', 'rtmp://example.test/app/key'],
                      input=b'', stderr=sp.DEVNULL, timeout=2).returncode == 64
    print('OK  ABI, rejected invalid envelopes, remote sink and encoder failure')


def check_pixels(exe):
    # Buffer bursts include a new editor, prelude, hidden subtitle frames, result and cut.
    seed = [18, 1, 2, 3, 1, 2, 3, 1, 2]
    frames = [(header([18, 22], flags=4), 478), (header(seed, flags=1), 688),
              (header(mode=2, flags=1), 0), (header([3], mode=2), 0),
              (header([1, 2], flags=0), 478)]
    frames.extend([(header(), 478)] * 36)
    frames += [(header([3]), 478), (header([17], flags=1), 688),
               (header(mode=0), 0), (header([1, 2, 3]), 0),
               (header([19, 1, 2, 3]), 478), (header([23]), 0)]
    with sp.Popen([exe, '--raw'], stdin=sp.PIPE, stdout=sp.PIPE) as proc:
        for head, end in frames:
            proc.stdin.write(head + RGB)
            proc.stdin.flush()
            dst = proc.stdout.read(len(RGB))
            assert len(dst) == len(RGB)
            if not end:
                assert dst == RGB
                continue
            assert dst != RGB
            stride = W * 3
            assert dst[:54 * stride] == RGB[:54 * stride]
            assert dst[end * stride:] == RGB[end * stride:]
            for y in range(54, end):
                r = y * stride
                assert dst[r:r+18] == RGB[r:r+18]
                assert dst[r+431*3:r+stride] == RGB[r+431*3:r+stride]
        proc.stdin.close()
        assert not proc.stdout.read()
        assert proc.wait(timeout=4) == 0
    print(f'OK  {len(frames)} frames, no changes outside the permitted desk or on protected frames')


def flash_windows(exe):
    # One real sequence, a forecast held for 3 seconds, and its refutation.
    def read(packets):
        data = sp.check_output([exe, '--audit'], input=b''.join(packets), timeout=5)
        return [json.loads(line) for line in data.splitlines()]
    frames = [header([18, 22], flags=4)] + [header()] * 719
    intro = read(frames)
    assert sum(bool(r['ja_flash']) for r in intro) == 228
    assert not intro[0]['ja_flash'] and not intro[-1]['ja_flash']
    seq = [header([18, 1, 4, 3, 1, 4, 3, 1])] + [header()] * 100
    rows = read(seq + [header([2])] + [header()] * 65 + [header(mode=2), header(mode=0)])
    forecast = [r for r in rows[:len(seq)] if r['ja_flash']]
    assert len(forecast) == 24 and all(r['bet']==4 and r['ja_flash']==354 for r in forecast)
    assert not rows[len(seq)-1]['ja_flash']
    verdict = [r for r in rows[len(seq):] if r['ja_flash']]
    assert len(verdict) == 32 and all(r['answer']==2 and r['ja_flash']==392 for r in verdict)
    assert not any(r['ja_flash'] for r in rows[-30:])
    print('OK  English alone between short Japanese cues, hidden and cut frames clear')


def best(row):
    top = row.most_common(2)
    if not top or top[0][1] < 2 or (len(top) == 2 and top[0][1] == top[1][1]):
        return 0
    return top[0][0]


def counters(exe):
    # Independent oracle. Calculate the candidate immediately *before* each insertion.
    rng = Random(921)
    tape = []
    expect = []
    bins = defaultdict(Counter)
    context = deque(maxlen=2)
    actor = None
    counts = dict.fromkeys(('observed','tested','matched','paired','ordered_hits',
                            'frequency_hits','disagreed','order_only','frequency_only'), 0)
    for _ in range(240):
        actor = rng.choice([18, 19])
        context.clear()
        for j in range(rng.randrange(1, 8)):
            mode = rng.choice([1,1,2])
            ops = [rng.choice([1,2,2,3,3,4,4,4,rng.randrange(1,13)]) for _ in range(rng.randrange(1,40))]
            tape.append(header(([actor] if j == 0 else []) + ops, mode=mode))
            for op in ops:
                keys = [(actor, *tuple(context)[len(context)-k:]) for k in range(len(context)+1)]
                counts['observed'] += 1
                if context:
                    guess = best(bins[keys[-1]]) or best(bins[keys[1]])
                    other = best(bins[keys[0]])
                    if guess:
                        counts['tested'] += 1
                        counts['matched'] += int(op == guess)
                        if other:
                            counts['paired'] += 1
                            counts['ordered_hits'] += int(op == guess)
                            counts['frequency_hits'] += int(op == other)
                            if other != guess:
                                counts['disagreed'] += 1
                                counts['order_only'] += int(op == guess)
                                counts['frequency_only'] += int(op == other)
                    for key in keys:
                        bins[key][op] += 1
                context.append(op)
            expect.append(counts.copy())
    lines = sp.check_output([exe, '--audit'], input=b''.join(tape), timeout=15).splitlines()
    assert len(lines) == len(tape)
    for i, (line, ref) in enumerate(zip(lines, expect)):
        got = json.loads(line)
        actual = {key: got[key] for key in ref}
        assert actual == ref, (i, actual, ref)
        assert got['on_air'] == 0
    print(f"OK  {len(tape)} packets, {counts['observed']} operations, all prefix counts match Python oracle")


def memory_counters(exe):
    # A separate counter starts empty on every edit. Compare it with the
    # combined history, including ties, turn switches and failed drafts.
    rng = Random(317)
    cumulative = defaultdict(Counter)
    counts = dict.fromkeys(('memory_shared','memory_split','memory_both','memory_help',
        'memory_harm','memory_extra','memory_extra_hits','memory_silent','memory_silent_hits'),0)
    tape, expected = [], []
    def push(ids, state=1):
        tape.append(header(ids,mode=state))
        expected.append(counts.copy())
    for _ in range(125):
        local = defaultdict(Counter)
        saved = {k:v.copy() for k,v in cumulative.items()}
        actor = rng.choice((18,19))
        push([actor,22])
        for _ in range(rng.randrange(1,6)):
            history = deque(maxlen=2)
            actor = rng.choice((18,19))
            run=[actor]
            for _ in range(rng.randrange(5,39)):
                keys=[(actor,*tuple(history)[len(history)-i:]) for i in range(1,len(history)+1)]
                def forecast(book):
                    for k in reversed(keys):
                        guess = best(book[k])
                        if guess:
                            return guess
                    return 0
                warm, fresh = forecast(cumulative),forecast(local)
                op=rng.choice((1,1,1,2,2,3,4,4,5,rng.randrange(1,13)))
                if warm and fresh:
                    counts['memory_shared']+=1
                    counts['memory_both']+=int(warm==fresh==op)
                    counts['memory_split']+=int(warm!=fresh)
                    counts['memory_help']+=int(warm!=fresh and warm==op)
                    counts['memory_harm']+=int(warm!=fresh and fresh==op)
                elif warm or fresh:
                    stem='memory_extra' if warm else 'memory_silent'
                    counts[stem]+=1
                    counts[stem+'_hits']+=int((warm or fresh)==op)
                run.append(op)
                for k in keys:
                    local[k][op]+=1
                    cumulative[k][op]+=1
                history.append(op)
            push(run,rng.choice((1,1,2)))
        if rng.randrange(5)==0:
            cumulative=defaultdict(Counter,saved)
            push([25,17])
        else:
            push([17])
    lines=sp.check_output([exe,'--audit'],input=b''.join(tape),timeout=12).splitlines()
    assert len(lines)==len(expected)
    for i,(line,ref) in enumerate(zip(lines,expected)):
        got=json.loads(line)
        assert {k:got[k] for k in ref}==ref,(i,ref,got)
        assert not got['on_air']
    assert all(counts.values())
    print('OK  125 edits, memory effect matched fresh counter in',len(lines),'packets',counts)


def av(exe):
    ff = shutil.which('ffmpeg')
    probe = shutil.which('ffprobe')
    assert ff and probe, 'ffmpeg and ffprobe required'
    with TemporaryDirectory() as directory:
        path = Path(directory)
        target = path / 'out.mp4'
        sound = path / 'input.pcm'
        original = path / 'direct.m4a'
        # 3 seconds of non-musical, non-speech pseudorandom noise.
        sound.write_bytes(b''.join(n.to_bytes(2,'little',signed=True)
                                   for n in Random(461).choices(range(-4000,4001), k=72000)))
        sp.run([ff, '-v', 'error', '-f','s16le','-ar','24000','-ac','1','-i',sound,
                '-c:a','aac','-b:a','128k','-ar','48000','-ac','2',original],
               check=True, timeout=20)
        cmd = [exe, '--myna-v1', ff, sound, 'cpu', 'file', target]
        base = b'\x18\x20\x30' * (W * H)
        with sp.Popen(cmd, stdin=sp.PIPE) as proc:
            for i in range(90):
                packet = header({0:[18,1,2,3,1,2,3,1,2], 45:[4], 79:[17]}.get(i, []),flags=1)
                proc.stdin.write(packet + base)
            proc.stdin.close()
            assert proc.wait(timeout=30) == 0
        streams = json.loads(sp.check_output([probe,'-v','error','-show_streams',
                                              '-of','json',target]))['streams']
        video, audio = streams
        assert (video['width'],video['height'],video['nb_frames'],video['avg_frame_rate']) == (W,H,'90','30/1')
        assert (audio['sample_rate'],audio['channels'],audio['codec_name']) == ('48000',2,'aac')
        def decoded(file):
            return sp.check_output([ff,'-v','error','-i',file,'-vn','-f','s16le','pipe:1'],timeout=10)
        ref = decoded(original)
        assert len(ref) >= 3*48000*4 and ref == decoded(target)
        print(f'OK  90 encoded frames, 48 kHz stereo AAC, {len(ref)} decoded bytes identical to direct encoding')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('sender', type=Path)
    sender = parser.parse_args().sender.resolve()
    for check in (protocol, check_pixels, flash_windows, counters, memory_counters, av):
        check(sender)
