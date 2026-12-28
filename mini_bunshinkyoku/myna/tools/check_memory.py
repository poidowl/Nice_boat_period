"""Compare the same next moves with/without one earlier sample. Never execute the input code."""
from pathlib import Path
import argparse
import json
import subprocess
import sys
from tempfile import TemporaryDirectory

CRATE = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(CRATE / 'scripts'))
from coop_code import display_line

SAMPLES = ('robot_parade_sample.js', 'robot_parade_sample2.js', 'testdata/caldera_coop_module.js')
# Compile the actual station tap without the rest of the studio. Emit one
# envelope per visible row. No line contents cross the temporary adapter.
DRIVER = r'''
#![allow(dead_code)]
use std::io::{self, Write, BufRead};
mod air {pub fn embedded() -> bool {true} pub fn blood_enabled() -> bool {true}}
mod selfportrait {pub fn myna_notebook() -> bool {false}}
mod myna;
fn main() {
    let mut out=io::stdout().lock();
    let mut tap=myna::Tap::new();
    let mut gate=myna::Gate::new();
    for input in io::stdin().lock().lines() {
        let s=input.unwrap();
        match s.as_str() {
            "%start"=>tap.start(true,"maru3"),
            "%end"=>tap.end(true),
            _=>tap.code(&s)
        }
        myna::publish(&mut tap,false);
        let mut h=gate.frame(true,true,false);
        h[6]=2; // recording
        out.write_all(&h).unwrap();
    }
}
'''


def samples():
    with TemporaryDirectory() as directory:
        tmp = Path(directory)
        (tmp/'myna.rs').symlink_to(CRATE/'src/myna.rs')
        (tmp/'observe.rs').write_text(DRIVER, encoding='utf8')
        exe=tmp/'observe'
        subprocess.run(['rustc','--edition','2021',tmp/'observe.rs','-o',exe], check=True)
        outputs=[]
        for path in SAMPLES:
            visible=[display_line(s) for s in (CRATE/'scripts'/path).read_text(encoding='utf8').splitlines()]
            assert not {'%start','%end'}.intersection(visible)
            script='\n'.join(['%start', *visible, '%end', '']).encode('ascii')
            data=subprocess.check_output([exe],input=script,timeout=10)
            assert len(data)==(len(visible)+2)*48
            outputs.append(data)
        return outputs


def audit(exe,tape):
    data=subprocess.check_output([exe.resolve(),'--audit'],input=tape,timeout=10)
    rows=list(map(json.loads,data.splitlines()))
    assert len(rows)*48==len(tape)
    assert not any(rows[-1][k] for k in ('on_air','lost','rolled_back','provisional'))
    return rows


def compare(exe,before,current):
    # Replay the entire sample twice. These totals are computed only on the
    # new sample and independently of the running comparison counters.
    empty=audit(exe,current)
    rows=audit(exe,before+current)
    base=rows[-len(empty)-1]
    both=rows[-len(empty):]
    delta=lambda key: both[-1][key] - base[key]
    counts=[0]*9
    flipped=[]
    for i in range(1,len(empty)):
        if empty[i]['observed']==empty[i-1]['observed']:
            continue
        assert empty[i]['observed']==both[i]['observed']-base['observed']
        got=empty[i]['op']
        assert got==both[i]['op']
        x,y=empty[i-1]['forecast'],both[i-1]['forecast']
        assert x==both[i-1]['fresh']
        if x and y:
            counts[0]+=1
            counts[1]+=int(x!=y)
            counts[2]+=int(x==y==got)
            counts[3]+=int(x!=y and y==got)
            counts[4]+=int(x!=y and x==got)
            if x!=y and x==got:
                flipped.append(i)
        elif y:
            counts[5]+=1
            counts[6]+=int(y==got)
        elif x:
            counts[7]+=1
            counts[8]+=int(x==got)
    keys='shared split both help harm extra extra_hits silent silent_hits'.split()
    assert counts==[delta('memory_'+k) for k in keys]
    result=dict(zip(keys,counts))
    result.update(operations=delta('observed'),harm_lines=flipped)
    return result


if __name__=='__main__':
    cli=argparse.ArgumentParser(description=__doc__)
    cli.add_argument('studio', type=Path)
    args=cli.parse_args()
    sources=samples()
    for i,prior in enumerate(sources):
        for j,trial in enumerate(sources):
            if i!=j:
                print(json.dumps(dict(prior=SAMPLES[i],target=SAMPLES[j],
                                      **compare(args.studio,prior,trial))))
