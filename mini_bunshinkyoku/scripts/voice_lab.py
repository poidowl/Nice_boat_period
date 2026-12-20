"""Local background experiments. Never block station rendering or publish audio."""
import argparse
import array
from concurrent.futures import ThreadPoolExecutor
import fcntl
import hashlib
import json
import math
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time
import wave

from sync_genesis import publish, read, run

DEFAULT = {"bright": [3300, 6500, 1], "soft": [3300, 6500, -1]}


def digest(data):
    return hashlib.sha256(data).hexdigest()


def config(lab):
    cfg = read(lab/"plan.json")
    recipes = cfg.get("recipes", DEFAULT)
    jobs, minutes = cfg.get("jobs", 2), cfg.get("minutes", 10)
    if type(jobs) is not int or not 1 <= jobs <= 4 or type(minutes) is not int or not 1 <= minutes <= 1440:
        raise ValueError("jobs 1..4 and minutes 1..1440 required")
    if not isinstance(recipes, dict) or not 1 <= len(recipes) <= 8:
        raise ValueError("need 1..8 recipes")
    for name, band in recipes.items():
        if (not re.fullmatch("[a-z][a-z0-9_-]{0,31}", name) or name in ("base", "rotate")
                or not isinstance(band, list) or len(band) != 3 or any(type(x) is not int for x in band)
                or not 100 <= band[0] < band[1] <= 16000 or abs(band[2]) != 1):
            raise ValueError("invalid band recipe: "+name)
    return cfg, {"base": None, **recipes}, jobs, minutes*60


def render(folder, code, model, recipe):
    if recipe:
        code = run("node", "band.cjs", json.dumps(recipe), data=code, cwd=folder, timeout=3)
    raw = run("node", "render.cjs", *(["model.json"] if model else []),
              data=code, cwd=folder, timeout=1.5)
    if len(raw) != int.from_bytes(code[8:12],"little")*4:
        raise ValueError("PCM length mismatch")
    x = array.array("f", raw)
    if sys.byteorder != "little":
        x.byteswap()
    if not x or not all(map(math.isfinite,x)) or max(x)-min(x)<=1e-6 or max(map(abs,x))>=100:
        raise ValueError("bad PCM")
    rms = math.sqrt(sum(v*v for v in x)/len(x))
    return code, x, rms


def save_pair(folder, name, band, gain, base, candidate, active):
    dest = folder/"0"
    dest.mkdir(parents=True)
    info = dict(id=0, text=name, gain=gain, joins=[], unverified=0, trace=None,
                settings=dict(mode="band", hz=band[:2], db=band[2]/2) if band else dict(mode="control"))
    for stem, key, (data,x,_) in (("base","before",base),("candidate","after",candidate)):
        if max(map(abs,x))*gain > 1:
            raise ValueError("shared gain clips")
        samples = array.array("h",(round(v*gain*32767) for v in x))
        if sys.byteorder != "little":
            samples.byteswap()
        (dest/(stem+".koe")).write_bytes(data)
        wav = dest/(stem+".wav")
        with wave.open(str(wav),"wb") as f:
            f.setparams((1,2,48000,len(x),"NONE","NONE"))
            f.writeframes(samples.tobytes())
        info[stem+"_wav_sha256"] = digest(wav.read_bytes())
        info[key+"_sha256"] = digest(data)
    offsets = [i for i,(a,b) in enumerate(zip(base[0],candidate[0])) if a!=b]
    info.update(bytes=len(offsets),frames=sorted({(i-16)//132 for i in offsets}))
    db = 20*math.log10(candidate[2]/base[2])
    feature = dict(id=0,changed_bytes=len(offsets),rms_delta_db=db)
    publish(folder/"result.json", dict(renderer=active,features=[feature],clips=[info],summary=info["settings"]))
    return dict(changed_bytes=len(offsets),rms_delta_db=db,
                audible_change_possible=info["base_wav_sha256"]!=info["candidate_wav_sha256"])


def experiment(root, lab, active, recipes, jobs, code):
    folder = root/"Genesis"/active["id"]
    if not 16 < len(code) <= 16+1200*132 or code[:4]!=b"FS01":
        raise ValueError("invalid local score")
    records, outcomes = [], {}
    dest = Path(tempfile.mkdtemp(prefix="take-",dir=lab))
    (dest/".lab-run").touch()
    with ThreadPoolExecutor(max_workers=jobs) as pool:
        futures = {k:pool.submit(render,folder,code,active["model"],r) for k,r in recipes.items()}
        base = futures["base"].result()
        gain = min(.70/max(map(abs,base[1])),.06/base[2])
        for i,(name,job) in enumerate(futures.items(),1):
            key = "r1-"+str(i)
            record = dict(id=key,spec=dict(method="small_steps",question=name))
            try:
                outcome = save_pair(dest/key,name,recipes[name],gain,base,job.result(),active)
                outcome["recipe"] = recipes[name]
                record["summary"] = outcome
            except Exception as exc:
                if name=="base":
                    raise
                outcome = dict(error=str(exc)[:160])
                record.update(outcome)
            outcomes[name] = outcome
            records.append(record)
    publish(dest/"registry.json",dict(records=records,notes=[]))
    return dict(run=dest.name,release=active["id"],time=int(time.time()),
                outcomes=outcomes,jobs=jobs,score_sha256=digest(code))


def choose(lab, latest, recipes, mode, seconds, now):
    passed = ["base"]
    for name,item in latest["outcomes"].items():
        if (name in recipes and item.get("recipe")==recipes[name] and item.get("audible_change_possible")
                and abs(item["rms_delta_db"])<=1):
            passed.append(name)
    if mode=="rotate":
        old = read(lab/"air.json")
        if old.get("run")==latest["run"] and old.get("mode")==mode and old.get("name") in passed:
            mode_name = old["name"]
        else:
            mode_name = passed[(passed.index(old["name"])+1)%len(passed)] if old.get("name") in passed else passed[0]
    else:
        mode_name = mode if mode in passed else "base"
    entry = dict(release=latest["release"],run=latest["run"],name=mode_name,
                 recipe=recipes[mode_name],mode=mode,passed=passed,
                 until=(latest["time"]+2*seconds+120)*1000)
    if entry["until"]<=now*1000:
        entry.update(name="base",recipe=None)
    previous = read(lab/"air.json")
    if previous != entry:
        events = read(lab/"history.json").get("events", [])
        events.append(dict(entry, time=now))
        publish(lab/"history.json",dict(events=events[-64:]))
    publish(lab/"air.json",entry)
    return entry


def institute(lab, cfg, jobs):
    # Optional heavier work uses an explicitly configured trusted checkout,
    # never the station's live samples as an ASR or training corpus.
    spec = cfg.get("institute")
    if not spec:
        return
    state = lab/"institute.json"
    now = int(time.time())
    if now < read(state).get("next",0):
        return
    minutes = spec.get("minutes",360)
    if type(minutes) is not int or not 15<=minutes<=10080:
        raise ValueError("institute.minutes 15..10080 required")
    checkout = Path(spec["checkout"]).expanduser().resolve()
    script = checkout/"concepts/genesis/institute.py"
    corpus = Path(spec["corpus"]).expanduser().resolve()
    if not (corpus/"corpus.json").is_file() or not script.is_file():
        raise ValueError("missing local Genesis checkout or corpus")
    private = Path(spec.get("private_dir",lab.parent.parent)).expanduser().resolve()
    if not private.is_dir() or (private == checkout or checkout in private.parents):
        raise ValueError("Choose a private directory outside the checkout")
    env = dict(os.environ,NUKUMI_PRIVATE_VOICE_DIR=str(private),
               OPENBLAS_NUM_THREADS="1",OMP_NUM_THREADS="1",MKL_NUM_THREADS="1")
    cmd = [sys.executable,"-B",str(script),"--corpus",str(corpus),"--jobs",str(jobs)]
    for key in ("ctc","studies"):
        if key in spec:
            cmd.extend(["--"+key,str(Path(spec[key]).expanduser().resolve())])
    report = dict(started=now,next=now+60*minutes,state="running")
    publish(state,report)
    try:
        result = subprocess.run(cmd,cwd=checkout,env=env,timeout=3600,
                                stdout=subprocess.PIPE,stderr=subprocess.STDOUT,text=True)
        report.update(state="complete" if result.returncode==0 else "partial-or-failed",
                      exit=result.returncode,log=result.stdout[-2000:])
        for line in result.stdout.splitlines():
            if line.startswith(str(private)+"/institute-") and line.endswith("/index.html"):
                report["index"]=line
                break
    except Exception as exc:
        report.update(state="failed",error=str(exc)[:160])
    report["finished"]=int(time.time())
    publish(state,report)


def tick(root, mode=None):
    lab = root/"lab"
    lab.mkdir(mode=0o700,parents=True,exist_ok=True)
    with (lab/"tick.lock").open("a") as lock:
        try:
            fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
        except BlockingIOError:
            return "busy"
        now = int(time.time())
        try:
            if mode=="base":
                publish(lab/"selection.json",dict(mode="base"))
                (lab/"air.json").unlink(missing_ok=True)
                publish(lab/"status.json",dict(state="base",time=now,selected="base"))
                return "base"
            if any(p.exists() for p in (lab/"off",root/"off",root/"hold")):
                for name in ("request","sample.koe","air.json"):
                    (lab/name).unlink(missing_ok=True)
                publish(lab/"status.json",dict(state="paused",time=now))
                return "paused"
            cfg,recipes,jobs,seconds = config(lab)
            if mode:
                if mode!="rotate" and mode not in recipes:
                    raise ValueError("unknown recipe")
                publish(lab/"selection.json",dict(mode=mode))
            mode = read(lab/"selection.json").get("mode","base")
            active = read(root/"Genesis.json").get("active",{})
            if not re.fullmatch("[0-9a-f]{64}",active.get("id","")) or not (
                    root/"Genesis"/active["id"]/"band.cjs").is_file():
                publish(lab/"status.json",dict(state="waiting-release",time=now))
                return "waiting-release"
            latest = read(lab/"latest.json")
            sample = lab/"sample.koe"
            signature = digest(json.dumps(recipes).encode())
            fresh = latest.get("release")==active["id"] and latest.get("plan")==signature
            due = not fresh or now>=latest["time"]+seconds
            new = False
            if due and sample.exists():
                code = sample.read_bytes()
                sample.unlink()
                latest = experiment(root,lab,active,recipes,jobs,code)
                latest["plan"]=signature
                publish(lab/"latest.json",latest)
                fresh = new = True
                now = int(time.time())
            elif due:
                (lab/"request").touch(exist_ok=True)
            if fresh:
                entry = choose(lab,latest,recipes,mode,seconds,now)
            else:
                (lab/"air.json").unlink(missing_ok=True)
                entry = {"name":"base"}
            status = dict(state="waiting-score" if due and not new else "ready",time=now,
                          requested=mode,selected=entry["name"],run=latest.get("run"))
            publish(lab/"status.json",status)
            if new and cfg.get("yata"):
                directory=lab/latest["run"]
                try:
                    script=Path(cfg["yata"]).expanduser().resolve()/"bench/genesis.mjs"
                    run("node",str(script),str(directory),str(directory/"mirror"),cwd=lab,timeout=180)
                    status["mirror"]=str(directory/"mirror/index.html")
                except Exception as exc:
                    status["mirror_error"]=str(exc)[:160]
                publish(directory/"status.json",status)
            return status["state"]
        except Exception as exc:
            (lab/"air.json").unlink(missing_ok=True)
            publish(lab/"status.json",dict(state="error",error=str(exc)[:200],time=now))
            raise
        finally:
            # Only prune our own marked temporary directories. Keep current and two previous.
            runs = sorted((p for p in lab.glob("take-*") if not p.is_symlink() and
                           (p/".lab-run").is_file()),key=lambda p:p.stat().st_mtime,reverse=True)
            for path in runs[3:]:
                shutil.rmtree(path,ignore_errors=True)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--air",help="base, rotate, or a recipe name")
    parser.add_argument("--status",action="store_true")
    parser.add_argument("--institute",action="store_true")
    args=parser.parse_args()
    os.umask(0o077)
    root=Path.home()/".local/share/nukumi-genesis/engines"
    lab=root/"lab"
    if args.status:
        for path in [lab/"status.json", lab/"latest.json", lab/"air.json", root/"last-render.json", lab/"institute.json"]:
            print(path.name,json.dumps(read(path),ensure_ascii=False))
        return
    if args.institute:
        if not (lab/"plan.json").exists() or any(p.exists() for p in (root/"off",root/"hold",lab/"off")):
            return
        with (lab/"institute.lock").open("a") as lock:
            try:
                fcntl.flock(lock,fcntl.LOCK_EX|fcntl.LOCK_NB)
            except BlockingIOError:
                return
            cfg,_,jobs,_=config(lab)
            institute(lab,cfg,jobs)
        return
    state=tick(root,args.air)
    print(state)
    if args.air and state!="busy":
        print("Requested",args.air,"selected",read(lab/"air.json").get("name","base"))
    if state=="busy":
        raise SystemExit(1)


if __name__=="__main__":
    main()
