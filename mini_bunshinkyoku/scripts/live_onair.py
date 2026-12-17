#!/usr/bin/env python3
"""ぬくみLLM_live_onair: LIVE ブランチの current が作った声を、実際の配信に流す橋渡し（M1）。

研究版に research_show.mjs があれば、進行は通常の話者、検体だけ WAV。
旧版では全発話 WAV の live_onair_render.mjs を使う。
実再生の時刻は送出機の aired からだけ取得。終了時に一時 WAV を消す。
ペース: 本番の版が新しくなったときだけ 1 回（約 30 秒）。止める: touch ~/nukumi_autofix/live_onair.off
"""
import fcntl, hashlib, json, os, shutil, subprocess, sys, time
from datetime import datetime, timezone, timedelta
from pathlib import Path

HOME = Path.home()
AUTOFIX = HOME / "nukumi_autofix"
OFF = AUTOFIX / "live_onair.off"
LOCK = AUTOFIX / "live_onair.lock"
STATE = AUTOFIX / "live_onair_state.json"
LOG = AUTOFIX / "live_onair.jsonl"
DEPLOY = HOME / "ttslabo_live_deploy"
CUR = DEPLOY / "current"
LEDGER = DEPLOY / "onair" / "aired_ledger.jsonl"
STATUS_WT = DEPLOY / "status_wt"
DEPLOY_LOCK = AUTOFIX / "live_autodeploy.lock"
WORK = Path(os.environ.get("MINI_LIVE_WORK_DIR", str(HOME / "nukumi_mac_sozai/mini_live_work")))
WAVDIR = WORK / "live_onair"
SPOOL = WORK / "manzai_spool"
ACK = WORK / "manzai_ack.jsonl"
RENDER = Path(__file__).resolve().parent / "live_onair_render.mjs"
NODE = "/usr/local/bin/node"
GIT = "/usr/bin/git"
SEGMENT_TIMEOUT_S = 15 * 60
JST = timezone(timedelta(hours=9))
# LIVE の役 -> 舞台の話者。LLM の台詞ではない（LIVE の決定的な台本と実測値）ので kind=mc（数値の捏造チェック対象外）。
STAGE = {"ぬくみ": ("司会", "mc"), "Mac": ("Mac", "maru3"), "PC": ("PC", "robo")}


def now_jst():
    return datetime.now(JST).strftime("%Y-%m-%d %H:%M:%S JST")


def log(**kw):
    kw = dict(time_jst=now_jst(), **kw)
    with LOG.open("a", encoding="utf-8") as f:
        f.write(json.dumps(kw, ensure_ascii=False) + "\n")


def load_state():
    try:
        return json.loads(STATE.read_text(encoding="utf-8"))
    except Exception:
        return {"aired_release": None, "segment": None}


def save_state(st):
    tmp = STATE.with_suffix(".tmp")
    tmp.write_text(json.dumps(st, ensure_ascii=False, indent=1), encoding="utf-8")
    os.replace(tmp, STATE)


def read_acks(seqs):
    """seq -> {"queued_reason":..., "terminal": ack} (manzai_ack.jsonl は送出機が末尾だけ残して詰めることがある)"""
    out = {s: {"queued_reason": None, "terminal": None} for s in seqs}
    if not ACK.exists():
        return out
    for ln in ACK.read_text(encoding="utf-8", errors="replace").splitlines():
        try:
            a = json.loads(ln)
        except ValueError:
            continue
        s = int(a.get("seq", 0))
        if s not in out:
            continue
        st = a.get("status")
        if st == "queued":
            out[s]["queued_reason"] = a.get("reason") or ""
        elif st in ("aired", "dropped", "skipped"):
            out[s]["terminal"] = a
    return out


def iso(ms):
    return datetime.fromtimestamp(ms / 1000, timezone.utc).isoformat().replace("+00:00", "Z")


def append_ledger(rec):
    LEDGER.parent.mkdir(parents=True, exist_ok=True)
    with LEDGER.open("a", encoding="utf-8") as f:
        f.write(json.dumps(rec, ensure_ascii=False) + "\n")


def finish_segment(st):
    seg = st["segment"]
    acks = read_acks([u["seq"] for u in seg["utts"]])
    age = time.time() - seg["enqueued_at"]
    done = all(acks[u["seq"]]["terminal"] for u in seg["utts"])
    if not done and age < SEGMENT_TIMEOUT_S:
        return False
    results = []
    for u in seg["utts"]:
        a = acks[u["seq"]]
        term = a["terminal"]
        fb = a["queued_reason"] or ""
        if term is None:  # 届かなかった: spool に残っていれば引っ込める
            for p in (SPOOL / ("%016d.json" % u["seq"]),):
                try:
                    p.unlink()
                except FileNotFoundError:
                    pass
            results.append({"utt": u["utterance_id"], "status": "lost"})
        elif term.get("status") == "aired" and int(term.get("aired_ts_ms") or 0) > 0:
            start = int(term["aired_ts_ms"])
            dur = int(term.get("dur_ms") or 0)
            fallback = fb.startswith("wav_fallback")
            route = "fallback" if fallback else ("LIVE_WAV" if u.get("wav") else "SENDER_TTS")
            what = dict(u["what"])
            if fallback:
                what.update(actual_route="fallback_stable_sender_voice", fallback_reason=fb)
            when = {
                "program_id": "bunshin-live-onair",
                "session_id": "bunshin-live-onair-" + seg["release"][:7],
                "utterance_id": u["utterance_id"],
                "utc_start": iso(start), "utc_end": iso(start + dur),
                "jst_start": datetime.fromtimestamp(start / 1000, JST).strftime("%Y-%m-%d %H:%M:%S.%f")[:-3] + " JST",
                "sample_rate": 24000, "played_samples_24k": dur * 24,
                "source": "manzai_ack.jsonl aired (mini_bunshinkyoku の実再生)", "ack_seq": u["seq"],
            }
            how = dict(u["how"], deployed_release=seg["release"])
            art = dict(u["artifacts"], wav24k_sha256=u["wav_sha256"], wav24k_retained=False)
            for phase in ("AIR_START", "AIR_END"):
                append_ledger({"phase": phase, "when": when, "what": what, "how": how, "artifacts": art,
                               "air_route": route})
            results.append({"utt": u["utterance_id"], "status": "aired", "jst": when["jst_start"],
                            "dur_ms": dur, "route": route, "reason": fb or None,
                            "text": u["what"]["display_text"]})
        else:
            results.append({"utt": u["utterance_id"], "status": term.get("status"), "reason": term.get("reason")})
        if not u.get("wav"):
            continue
        try:
            (WAVDIR / u["wav"]).unlink()
        except FileNotFoundError:
            pass
    log(event="segment_done", release=seg["release"], results=results)
    st["last_segment"] = {"release": seg["release"], "results": results, "finished": now_jst()}
    st["aired_release"] = seg["release"]
    # A follow-up is earned by playback, never by a successful build.
    st.pop("follow", None)
    nxt = seg.get("follow")
    if (nxt in ("stable", "flip") and seg.get("step") == "first"
            and all(r["status"] == "aired" and r["route"] != "fallback" for r in results)):
        st["follow"] = {"release": seg["release"], "step": nxt, "due": time.time()+180}
    st["last_segment"]["step"] = seg.get("step")
    st["last_segment"]["follow"] = st.get("follow")
    st["segment"] = None
    save_state(st)
    publish(st)
    return True


def publish(st):
    """本物の台帳と最新結果を LIVE_MACHINE に載せる（live_autodeploy と同じロックで、その作業ツリーを使う）。"""
    if not STATUS_WT.exists():
        return
    with open(DEPLOY_LOCK, "w") as lk:
        fcntl.flock(lk, fcntl.LOCK_EX)
        g = lambda *a: subprocess.run([GIT, *a], cwd=str(STATUS_WT), capture_output=True, text=True, timeout=120)
        g("fetch", "origin", "+refs/heads/LIVE_MACHINE:refs/remotes/origin/LIVE_MACHINE")
        g("reset", "--hard", "refs/remotes/origin/LIVE_MACHINE")
        if LEDGER.exists():
            shutil.copyfile(LEDGER, STATUS_WT / "onair_ledger.jsonl")
        (STATUS_WT / "onair_last.json").write_text(json.dumps(st.get("last_segment"), ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
        g("add", "onair_ledger.jsonl", "onair_last.json")
        if g("diff", "--cached", "--quiet").returncode == 0:
            return
        g("-c", "user.name=live-onair (M1 bot)", "-c", "user.email=live-onair@users.noreply.github.com",
          "commit", "-q", "-m", "[onair][automated] %s aired ledger" % (st.get("aired_release") or "")[:7])
        r = g("push", "origin", "HEAD:refs/heads/LIVE_MACHINE")
        log(event="publish", ok=r.returncode == 0, err=None if r.returncode == 0 else r.stderr[-300:])


def research_duo(out):
    """Blind split of the measurements. Keep the script if an endpoint is busy."""
    if out.get("duo_probe") is not True or (WORK / "live_duo.off").exists():
        return
    import manzai_loop as ml
    import re
    from urllib.parse import urlsplit
    args = ml.build_args(["--work", str(WORK)])
    turns = out["turns"]
    data = turns[-1]["artifacts"]
    results = data["results"]
    import ipaddress
    combo = ml.load_combo(WORK) or {}
    sources = {}
    for key in ("maru3", "robo"):
        sources[key] = "default"
        if os.environ.get("MANZAI_"+key.upper()+"_URL"):
            sources[key] = "env"
            continue
        candidate = (combo.get(key) or {}).get("url", "")
        parsed = urlsplit(candidate)
        default = urlsplit(getattr(args, key+"_url"))
        try:
            subnet = ipaddress.ip_network(default.hostname+"/24", strict=False)
            if (parsed.scheme == default.scheme and parsed.path.rstrip("/") == "/v1"
                    and parsed.port and not parsed.username and not parsed.password
                    and not parsed.query and not parsed.fragment and subnet.is_private
                    and ipaddress.ip_address(parsed.hostname) in subnet):
                setattr(args, key+"_url", candidate)
                sources[key] = "cast"
        except (TypeError, ValueError):
            pass
    if urlsplit(args.maru3_url).hostname == urlsplit(args.robo_url).hostname:
        data["duo"] = "same_host"
        return
    checks = data["duo"] = []
    lines = []
    partner = None
    seed_test = data.get("seedProbe") is not None
    for key, seat, row, job in [
        ("maru3", "Mac", results[0], "成分を残した条件。早とちりするボケ役。"),
        ("robo", "PC", results[1], "成分を減らした条件。早とちりを鋭く突っ込む役。"),
    ]:
        if seed_test:
            job = "同じ譜面の初回。早とちりするボケ役。" if seat == "Mac" else "同じ譜面で残差の乱数を変更。早とちりを鋭く突っ込む役。"
        hi, lo = row["highFlux"], row["lowFlux"]
        if hi == lo:
            return
        expected = "急" if hi > lo else "緩"
        model = getattr(args, key + "_model")
        url = getattr(args, key + "_url")
        active, _ = ml.detect_live_model_id(url, timeout=2)
        brain = ml.Brain(key, url, active or model, seat, timeout=12)
        brain.logprobs_ok = False
        record = {"seat":seat, "condition":row["name"], "expected":expected, "status":"unavailable","model_detected":bool(active)}
        record["endpoint_source"] = sources[key]
        record["performer"] = seat
        if not active and seat == "PC" and partner is not None:
            brain = partner
            record["performer"] = "Mac"
        checks.append(record)
        try:
            result = brain.chat(
                "関西弁の漫才師。原音と復元音の実効次元の差を比較する。"
                "大きい方の記号（急か緩）と縦棒、そのあとに音の変化に絡む面白い一言だけを出力。"
                "形式は 記号|台詞 。台詞は日本語で三十文字以内。数字、英語、説明、名前なし。",
                f"{job} 急（音の変化が激しい所）={hi:.6f} 緩（穏やかな所）={lo:.6f}",
                max_tokens=120, temperature=0.35, timeout=12, ttft_timeout=9)
            answer = result["text"].strip()
            match = re.fullmatch(r"([急緩])\s*[|｜]\s*([^|｜\r\n]{2,42})", answer)
            if not match:
                record["status"] = "format"
                continue
            tag, line = match.groups()
            record.update(choice=tag, ttft_ms=result.get("ttft_ms"))
            if tag != expected:
                record["status"] = "wrong"
                continue
            if (not re.fullmatch(r"[ぁ-んァ-ヶー一-龯々、。！？!?っ ]+", line)
                    or ml.guard.reject_reason(line, lines, lines[-1] if lines else None, who=key)
                    or ml.guard.beep_count(line)):
                record["status"] = "guard"
                continue
            if seat == "Mac":
                partner = brain
            lines.append(line)
            record["status"] = "verified_choice"
        except Exception as err:
            record["status"] = type(err).__name__
            record["http"] = getattr(err, "http_code", None)
            record["cause"] = type(err.__cause__).__name__ if err.__cause__ else (
                str(err) if str(err) in ("timeout","no content") else "unknown")
    if len(lines) != 2:
        return
    # No generated text is made public in the machine ledger.
    for check, line in zip(checks, lines):
        seat = check["seat"]
        note = "（Mac代役）" if check["performer"] != seat else ""
        turns.append({"utterance_id":turns[0]["utterance_id"]+"_"+seat,
            "what":{"role":seat,"turn_kind":"narration","display_text":"研究漫才 "+seat+note},
            "how":{"method":"local_llm","check":check}, "artifacts":{},
            "_line":line})


def start_segment(st, release_dir, sha, step="first"):
    WAVDIR.mkdir(parents=True, exist_ok=True)
    prefix = "L" + sha[:7] + ("" if step == "first" else "_"+step)
    t0 = time.time()
    show = release_dir / "concepts/live/research_show.mjs"
    renderer = show if show.is_file() else RENDER
    r = subprocess.run(["/usr/sbin/taskpolicy", "-b", "/usr/bin/nice", "-n", "19", NODE, str(renderer), str(release_dir), str(WAVDIR), prefix, step],
                       capture_output=True, text=True, timeout=900, env=dict(os.environ, NODE_OPTIONS=""))
    if r.returncode != 0:
        log(event="render_failed", release=sha, err=(r.stderr or r.stdout)[-600:])
        st["render_failed"] = {"release": sha, "at": now_jst()}
        st["aired_release"] = sha  # 同じ版で繰り返し失敗し続けない（次の版で再挑戦）
        save_state(st)
        return
    out = json.loads(r.stdout)
    try:
        research_duo(out)
    except (Exception, SystemExit) as e:
        log(event="duo_skipped", error=type(e).__name__)
        out["turns"][-1]["artifacts"]["duo_error"] = type(e).__name__
    for t in out["turns"]:
        name = t.get("wav")
        if name:
            if Path(name).name != name or not name.startswith(prefix + "_") or not name.endswith(".wav"):
                raise ValueError("invalid clip name")
            if hashlib.sha256((WAVDIR / name).read_bytes()).hexdigest() != t["wav_sha256"]:
                raise ValueError("clip digest mismatch")
        elif t["what"].get("turn_kind") != "narration":
            raise ValueError("missing clip")
    if OFF.exists() or (WORK / "manzai.off").exists() or (CUR.exists() and CUR.resolve()!=release_dir):
        for t in out["turns"]:
            if t.get("wav"):
                (WAVDIR / t["wav"]).unlink(missing_ok=True)
        return
    SPOOL.mkdir(parents=True, exist_ok=True)
    utts = []
    base = int(time.time() * 1000) * 10 + 7
    for i, t in enumerate(out["turns"]):
        what = t["what"]
        speaker, role = STAGE.get(what["role"], ("司会", "mc"))
        seq = base + i
        while (SPOOL / ("%016d.json" % seq)).exists():
            seq += 10
        text = what["display_text"]
        kana = what.get("kana_reading") or ""
        obj = {"seq": seq, "round": 0, "speaker": speaker, "role": role, "kind": "mc",
               "text": (text + "｜" + kana) if kana else text,
               "brain": "LIVE %s %s" % (sha[:7], "WAV" if t.get("wav") else "TTS"),
               "topic": "LIVE 実験 %s" % out.get("run", "")}
        if t.get("_line"):
            obj.update(kind="llm", text=t["_line"], brain="LIVE "+what["display_text"]+" LLM")
        if t.get("wav"):
            obj["wav"] = "live_onair/" + t["wav"]
        tmp = SPOOL / ("%016d.tmp" % seq)
        tmp.write_text(json.dumps(obj, ensure_ascii=False), encoding="utf-8")
        os.replace(tmp, SPOOL / ("%016d.json" % seq))
        utts.append({"seq": seq, "utterance_id": t["utterance_id"], "wav": t.get("wav"), "wav_sha256": t.get("wav_sha256"),
                     "what": what, "how": t["how"], "artifacts": t["artifacts"]})
    st["segment"] = {"release": sha, "step": step, "follow": out.get("follow"), "enqueued_at": time.time(), "utts": utts}
    save_state(st)
    log(event="enqueued", release=sha, render_sec=round(time.time() - t0, 1), seqs=[u["seq"] for u in utts],
        lines=[u["what"]["display_text"] for u in utts])


def experiment_id(root):
    # The current show imports only the metric and WAV encoder. Ignore docs-only releases.
    h = hashlib.sha256()
    for name in ("concepts/live/research_show.mjs", "concepts/live/fs01_d_metric.mjs", "src/wav.mjs"):
        try:
            h.update(hashlib.sha256((root / name).read_bytes()).digest())
        except OSError:
            return root.name  # legacy renderer, use exact release identity
    return h.hexdigest()


def main():
    AUTOFIX.mkdir(parents=True, exist_ok=True)
    with open(LOCK, "w") as lk:
        try:
            fcntl.flock(lk, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except OSError:
            return
        st = load_state()
        if st.get("segment"):
            finish_segment(st)  # 流し中の区間は off でも結果だけは記録して閉じる
            return
        if OFF.exists() or (WORK / "manzai.off").exists():
            return
        try:
            release_dir = CUR.resolve(strict=True)
        except FileNotFoundError:
            return
        sha = release_dir.name
        step = "first"
        key = experiment_id(release_dir)
        aired = st.get("aired_release")
        if sha == aired and "experiment_id" not in st:
            st["experiment_id"] = key
            save_state(st)
        if sha == aired or key == st.get("experiment_id"):
            nxt = st.get("follow")
            if not nxt or nxt["release"] != aired or time.time() < nxt["due"]:
                return
            if (WORK / "live_follow.off").exists() or sum(1 for _ in SPOOL.glob("*.json")) > 6:
                return
            step = nxt["step"]
            if step not in ("stable", "flip"):
                return
            # Consume before starting so a failed render cannot loop.
            st.pop("follow")
            save_state(st)
        st["experiment_id"] = key
        start_segment(st, release_dir, sha, step)


if __name__ == "__main__":
    try:
        main()
    except Exception as e:
        log(event="error", err=repr(e)[:500])
        sys.exit(1)
