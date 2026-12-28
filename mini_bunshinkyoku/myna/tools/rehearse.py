#!/usr/bin/env python3
"""Run the actual studio and Blood sender to a local file. Never load a live work tree."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import time

CRATE = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(CRATE / 'scripts'))
import coop_code as cc
from manzai_coop import line_shape

# Give the audience time to read both the bet and the result. These are
# pauses after line numbers. The sample is unchanged. No labels or outcomes.
HOLDS = {7: 0.7, 9: 1.2, 12: 1.2, 14: 1.3, 15: 2.65, 16: 0.7, 19: 2.1,
         20: 2.6, 21: 0.9, 25: 2.1, 26: 2.6, 27: 2.1, 30: 2.7,
         31: 0.25, 32: 3.9, 33: 2.65, 40: 0.6, 42: 0.6}


def stage(root, args):
    bin_dir = root / 'target/release'
    bin_dir.mkdir(parents=True)
    # Do not match the local supervisor's process-name selector on a studio Mac.
    studio = bin_dir / 'myna_studio_trial'
    shutil.copy2(args.studio, studio)
    (root / 'Cargo.toml').touch()
    (root / 'assets').symlink_to(CRATE/'assets', target_is_directory=True)
    if args.tape:
        (root / 'scripts').mkdir()
        # Use a disposable checkout-shaped directory. The real helper, scripts
        # and station config stay untouched, even if this process is interrupted.
        (root / 'scripts/browser_src_helper.py').write_text(
            'import os,sys\n'
            f'bin={sys.executable!r}\n'
            'if os.path.realpath(sys.executable)!=os.path.realpath(bin):\n'
            '    os.execv(bin,[bin,*sys.argv])\n'
            f'sys.path.insert(0,{str(Path(__file__).resolve().parent)!r})\n'
            'from pathlib import Path\nfrom stage_fixture import play\n'
            f'play(Path({str(args.tape.resolve())!r}),Path(sys.argv[sys.argv.index("--work")+1]))\n',
            encoding='utf-8')
    else:
        (root / 'scripts').symlink_to(CRATE/'scripts', target_is_directory=True)
    return studio


def rehearse(args, root):
    if args.out.is_symlink() or args.out.exists() or args.out.suffix.lower() != '.mp4':
        raise ValueError('choose a new .mp4 output')
    studio = stage(root, args)
    work = root / 'work'
    events = work / 'selfportrait/events.jsonl'
    events.parent.mkdir(parents=True)
    events.touch()
    code = (CRATE / 'scripts/robot_parade_sample.js').read_text(encoding='utf8')
    assert cc.write_module(work, code)
    env = {k: os.environ[k] for k in ('PATH','LANG','TZ','LC_ALL','TMPDIR','MINI_FFMPEG',
                                     'BROWSER_SRC_CHROME','BROWSER_SRC_DISABLE_GPU') if k in os.environ}
    env.update(HOME=str(root), BROWSER_SRC='1', CHRISTMAS_DECOR='0',
               MANZAI_BAND='0', MINI_MYNA_REHEARSAL='1', MINI_MYNA_FLAGS=str(int(args.flags)),
               PYTHONDONTWRITEBYTECODE='1')
    if args.sender:
        env["MINI_BLOOD_AIR"] = str(args.sender.resolve())
    elif not subprocess.run([studio, "--probe"], env=env, cwd=root, capture_output=True, timeout=5).stdout.startswith(b"MYNA/1 "):
        raise ValueError('need the integrated binary or --sender')
    if args.audit:
        if args.audit.is_symlink() or args.audit.exists() or args.audit.resolve() == args.out.resolve():
            raise ValueError('choose a new .myn file')
        env['MINI_MYNA_AUDIT'] = str(args.audit.resolve())
    lines = code.splitlines()
    if args.interval is not None and not 0.02 <= args.interval <= 3:
        raise ValueError('use 0.02 to 3 seconds per row')
    pace = [args.interval or HOLDS.get(i, 0.102) for i in range(1, len(lines)+1)]
    intro = 24 if args.flags else 0
    limit = int(sum(pace) + intro + 19)
    command = [studio, '--sw-encode', '--duration-sec', str(limit), '--scripts', CRATE/'scripts',
               '--work', work, '--out', args.out.resolve()]
    start = time.monotonic()
    proc = subprocess.Popen(command, env=env, cwd=root)

    def emit(t, **kw):
        if proc.poll() is not None:
            raise RuntimeError('studio exited before the performance finished')
        with events.open('a', encoding='utf8') as f:
            print(json.dumps(dict(t=t, who='Mac', seg='robot-rehearsal', **kw),ensure_ascii=False), file=f)

    try:
        # The receiver deliberately starts at EOF. Do not race a slow browser or a
        # slow startup on a studio laptop. Only inspect the disposable work tree.
        if args.audit:
            until = time.monotonic()+12
            while not args.audit.exists() or args.audit.stat().st_size < 48*8:
                if proc.poll() is not None or time.monotonic() > until:
                    raise RuntimeError('no frames from the rehearsal studio')
                time.sleep(.05)
            time.sleep(1.25)
        else:
            time.sleep(4)
        emit('start', fmt='coop', coder='maru3', subject='Toy robot parade',
             label_ja='ロボットの行進', label_en='Toy robot parade', topic_en='Toy robot parade')
        if intro:
            time.sleep(intro)
        emit('reset', code=True)
        emit('line', text='# cycle 1: Mac edits')
        emit('desk', meta='0:0', shape='', mark='')
        for line, hold in zip(lines, pace):
            indent, length = line_shape(line)
            emit('code', text=cc.display_line(line), m=f'{indent}:{length}:0:1')
            time.sleep(hold)
        emit('end', ok=True)
        if proc.wait(timeout=24):
            raise RuntimeError('local recording failed')
        if not (work/'browser_src/frame.bin').is_file():
            raise RuntimeError('no centre artwork, use a supported browser or a fixture tape')
        if args.audit and not args.audit.is_file():
            raise RuntimeError('no operation log. Rebuild the studio with MYNA/1 support')
        print('Local recording finished after %.1fs' % (time.monotonic()-start))
    finally:
        if proc.poll() is None:
            proc.terminate()
            try:
                proc.wait(timeout=8)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()


if __name__ == '__main__':
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--studio', type=Path, default=CRATE/'target/myna/mini_bunshinkyoku')
    p.add_argument('--sender', type=Path, help='external Blood sender for a separate Rust studio only')
    p.add_argument('--out', type=Path, required=True)
    p.add_argument('--tape', type=Path, help='optional robot RGB tape generated with stage_fixture.py')
    p.add_argument('--audit', type=Path, help='optional new operation-only .myn log')
    p.add_argument('--interval', type=float, help='constant seconds per row instead of teaching pauses')
    p.add_argument('--flags', action='store_true', help='include the 24-second counterexample before the code')
    with TemporaryDirectory(prefix='myna-') as tmp:
        rehearse(p.parse_args(), Path(tmp).resolve())
