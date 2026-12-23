"""Offline DM02 cutover test using original public fixture, not a live HOME."""
import argparse
import os
import tempfile
import subprocess
from pathlib import Path
import check_kokoro as c
import sync_genesis as sync
import genesis_clock_gate

parser=argparse.ArgumentParser(description=__doc__)
parser.add_argument("checkout",type=Path)
parser.add_argument("--revision",default="7ba0c7a950269f2a27540dac448454857f5d308b")
args=parser.parse_args()
repo=args.checkout.resolve()
revision=args.revision
bin=c.build()
with tempfile.TemporaryDirectory() as d:
    home=Path(d)
    root=home/".local/share/nukumi-genesis"
    eng=root/"engines"
    work=home/"work"
    private=home/"private"
    for p in (eng,work,private):
        p.mkdir(parents=True)
    (work/"kokoro.fixture").touch()
    (work/"mc_ears.off").touch()
    os.environ.update(HOME=str(home),KOKORO_FORMAT="dm02")
    rules,unit=c.artificial_inputs(repo,home)
    c.pin(private,rules,unit)
    change=sync.stage(eng,repo,revision,"Genesis",sync.GENESIS)
    assert change["changed"]
    active=sync.read(eng/"Genesis.json")["active"]
    assert active["kokoro_format"]=="dm02"
    assert active["commit"]==revision
    assert not active["model"]
    for name in ("maxi.off","neon_b.off"):
        (work/name).touch()
        env=dict(os.environ,NUKUMI_KOKORO="1",KOKORO_TEST_CASE="selected",KOKORO_TEST_SCOPE="alternate")
        proc=subprocess.run([bin,"--ignored","--exact","kokoro_station_test::station_fixture"],cwd=c.CRATE,env=env,capture_output=True,text=True)
        assert proc.returncode==0,proc.stdout
        (work/name).unlink()
    env=dict(os.environ,NUKUMI_KOKORO="1",KOKORO_TEST_CASE="selected",KOKORO_TEST_SCOPE="mc")
    assert subprocess.run([bin,"--ignored","--exact","kokoro_station_test::station_fixture"],cwd=c.CRATE,env=env).returncode==0
    env["KOKORO_TEST_CASE"]="kokoro_config";env.pop("KOKORO_DIR")
    (work/"maxi.off").touch()
    assert subprocess.run([bin,"--ignored","--exact","kokoro_station_test::station_fixture"],cwd=c.CRATE,env=env).returncode==0
    print("DM02 actual station explicit, legacy override ignored, bad config rejects")
