#!/usr/bin/env python3
"""リポジトリ自己発掘漫才エンジン (Ouroboros Repo-Archaeology & Organ-Excavation Manzai).

『このリポジトリから掘ったからこそ成立する奇想天外な漫才』を、標準ライブラリのみ・外部通信ゼロで実現する。

発掘する7つの固有地層（他のどの漫才システムにも存在しない、このリポジトリ自身の生体器官）:
  1. 耳の監査係・空耳証拠台帳 (<work>/mimi_kansa.jsonl):
     M1 のオンデバイス音声認識がオンエア音声を裏で聞き取った「実際の空耳（subtitle vs heard_text, cer_pct）」を発掘し、
     「さっきお前の声、M1の耳にはこう聞こえとったぞ」と自分の滑舌をネタにする。
  2. SwitchBot 実測ワット数＆トークン燃費格差 (<work>/power_watts.json, <work>/token_totals.json):
     Mac（省電力で喋り倒す）と PC（GPU電力を豪快に食う）のリアルタイム消費電力と累計出力トークンを発掘。
  3. 銅鑼パンダ前科・6秒魂乗っ取り・検閲ボツ傷跡 (<work>/manzai_lang_stats.json, <work>/manzai_loop.log.jsonl):
     中国語混入で銅鑼が鳴りパンダが出た回数（Mac vs PC）、6秒以上黙って相方に肉体を乗っ取られた（standin_slow）回数、
     ベタなツッコミで検閲落ちした裏記録を発掘。
  4. 裏方の構図予想屋・マルコフ賭場 (<work>/yosou_kouzu.jsonl):
     エアログだけを見て次の立ち位置（std/close/wide/swap）に賭けている裏方バイナリ `yosouya_kouzu` の的中率と読み筋を発掘。
  5. 自己改造 Git コミット＆52バイト KOE1 声帯手術カルテ (git log / src/kuda/):
     Mac(244Hz) と PC(162Hz) が共有する52バイト声道 `KOE1` の当日の声帯手術（「きょ」と「ちょ」の分離、「ま→も」鼻音化解消、
     「ち・つ・し」母音返還）や 6秒代打ルールなど、自分たちの身体改造コミットを発掘。
  6. 眠っていた M1 事実検証テロップ器官の覚醒 (Spool `facts`/`facts_ts` 結線):
     発掘した全実測数値を `_collect_measured_facts()` に登録。実測値を言えば M1 が『◯時◯分時点の実測値です』と公証し、
     見栄を張って数字を盛れば M1 が自動で『LLMあるある、数値の捏造です』と字幕ツッコミを入れる三者漫才を成立させる。
  7. 眠っていたスタジオ効果音（ハリセン・コオロギ・鈴）＆アバター身体演技の覚醒 + 手術したて声帯テスト遊び:
     既に Rust バイナリ内にある `sfx_cue` (`slap`/`cricket`/`chime`/`laugh`) と `emotion` を劇的ピークにだけ結線し、
     さらに手術したての「ち・つ・し」「きょ・ぴょ」「ま行」が気持ちよく響く大阪オノマトペを翻訳ヒントに添える。

0秒ホットオフ:
  MANZAI_REPO_DIG=0 または <work>/manzai_repo_dig.off で即座に全機能を完全バイパス。
"""
from __future__ import annotations

from dataclasses import dataclass
import json
import math
import os
from pathlib import Path
import re
import subprocess
import time

import manzai_comments as cm
import manzai_guard as guard

VALID_SFX = ("none", "drumroll", "slap", "chime", "cricket", "laugh")
VALID_EMOTIONS = (
    "angry", "shocked", "rage", "tsukkomi",
    "excited", "happy", "proud", "playful",
    "deadpan", "cold", "smug", "sarcastic", "analytical",
    "sleepy", "tired", "awkward", "sigh",
    "calm",
)

# topic モードでも引ける「このリポジトリ固有のお題」（2〜12字・JIS漢字とかなのみ・parse_topics 完全準拠）
REPO_NATIVE_TOPICS = (
    "銅鑼とパンダ",
    "声帯の手術",
    "耳の監査係",
    "構図の予想屋",
    "捏造テロップ",
    "代役乗っ取り",
    "空耳の証拠",
    "待機電力計",
)

REPO_TOPIC_SET = frozenset(REPO_NATIVE_TOPICS)

_URL_OR_IP_RE = re.compile(
    r"(?:https?|rtmps?)://\S+|(?:\b\d{1,3}\.){3}\d{1,3}(?::\d+)?\b|[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}",
    re.I,
)
_SECRET_LIKE_RE = re.compile(
    r"\b(?:gh[opusr]_[A-Za-z0-9]{12,}|github_pat_[A-Za-z0-9_]{12,}|AIza[A-Za-z0-9_-]{12,}|sk-[A-Za-z0-9]{12,})\b"
)
_CTRL_OR_BRACES_RE = re.compile(r"[\x00-\x1f\x7f{}｛｝<>＜＞\[\]【】｜|]+")

# 実在漫才師名など、プロンプト衛生テストが禁じる固有名
_FORBIDDEN_PROPER_NAMES = ("横山", "島田", "やすし", "きよし", "洋助", "紳助", "ダウンタウン", "千鳥", "关亡婆", "関亡婆")


def repo_dig_on(work: Path | str | None = None) -> bool:
    """リポジトリ自己発掘漫才エンジンが有効か（0秒ホットオフ対応）。"""
    env = os.environ.get("MANZAI_REPO_DIG", "1").strip().lower()
    if env in ("0", "off", "false", "no"):
        return False
    if work is not None and (Path(work) / "manzai_repo_dig.off").exists():
        return False
    return True


def repo_sfx_on(work: Path | str | None = None) -> bool:
    """スタジオ効果音＆アバター感情演技の自動付与が有効か。"""
    if not repo_dig_on(work):
        return False
    env = os.environ.get("MANZAI_REPO_SFX", "1").strip().lower()
    if env in ("0", "off", "false", "no"):
        return False
    if work is not None and (Path(work) / "manzai_repo_sfx.off").exists():
        return False
    return True


def sanitize_fossil_text(raw: str, max_chars: int = 44) -> str:
    """発掘テキストから URL/IP/秘密鍵/プレースホルダ/HARD_BAN語幹/BEEP語を完全除去する。
    危険語が含まれる場合は空文字を返してフェイルクローズする。"""
    s = (raw or "").strip()
    if not s:
        return ""
    s = guard.strip_factcheck_note(s) if hasattr(guard, "strip_factcheck_note") else s.split("\n", 1)[0]
    s = _URL_OR_IP_RE.sub("", s)
    s = _SECRET_LIKE_RE.sub("", s)
    s = _CTRL_OR_BRACES_RE.sub(" ", s)
    s = re.sub(r"\s+", " ", s).strip(" \"'「」『』、。")
    if not s:
        return ""
    for bad_name in _FORBIDDEN_PROPER_NAMES:
        if bad_name in s:
            return ""
    if guard.beep_count(s) > 0:
        return ""
    sh = cm.shadow(s)
    for ban in cm._ALL_BAN:
        if ban and ban in sh:
            return ""
    if len(s) > max_chars:
        s = s[:max_chars].rstrip()
    return s


def _read_json_dict(path: Path) -> dict:
    try:
        if path.is_file():
            obj = json.loads(path.read_text(encoding="utf-8", errors="replace"))
            if isinstance(obj, dict):
                return obj
    except (OSError, ValueError):
        pass
    return {}


def _read_jsonl_tail(path: Path, max_bytes: int = 32_768, max_lines: int = 80) -> list[dict]:
    if not path.is_file():
        return []
    try:
        size = path.stat().st_size
        if size <= 0:
            return []
        with path.open("rb") as fh:
            if size > max_bytes:
                fh.seek(size - max_bytes)
                raw = fh.read()
                nl = raw.find(b"\n")
                if nl >= 0:
                    raw = raw[nl + 1 :]
            else:
                raw = fh.read()
        lines = raw.decode("utf-8", errors="replace").splitlines()[-max_lines:]
        out: list[dict] = []
        for ln in lines:
            ln = ln.strip()
            if not ln:
                continue
            try:
                obj = json.loads(ln)
                if isinstance(obj, dict):
                    out.append(obj)
            except ValueError:
                continue
        return out
    except OSError:
        return []


@dataclass(frozen=True)
class FossilHook:
    kind: str
    en_hook: str
    ja_tag: str
    quark_hook: str
    facts: tuple[float, ...] = ()


@dataclass(frozen=True)
class TurnDigPlan:
    kind: str
    en_note: str
    ja_translator_note: str
    vision_note: str
    autonomy_topic_suffix: str
    quark_note: str
    emotion: str
    sfx_cue: str


def _excavate_soramimi(work: Path) -> tuple[FossilHook | None, list[float]]:
    """1. 耳の監査係 (`mimi_kansa.jsonl`) から直近のオンエア空耳証拠を発掘する。"""
    rows = _read_jsonl_tail(work / "mimi_kansa.jsonl", max_bytes=40_960, max_lines=60)
    facts: list[float] = []
    best: dict | None = None
    for r in reversed(rows):
        if r.get("state") != "LIVE":
            continue
        spk_raw = str(r.get("speaker") or "").strip()
        if spk_raw in ("Mac", "ぬくみ", "丸三つ", "丸三つぬくみ"):
            who = "Mac"
        elif spk_raw in ("PC", "ロボ", "ロボアンカ"):
            who = "PC"
        else:
            continue
        cer = r.get("cer_pct")
        if not isinstance(cer, (int, float)) or cer < 0:
            continue
        facts.append(float(int(cer)))
        sub = sanitize_fossil_text(str(r.get("subtitle") or "").split("\n", 1)[0], max_chars=26)
        heard = sanitize_fossil_text(str(r.get("heard_text") or ""), max_chars=26)
        if not sub or not heard or sub == heard:
            continue
        if 15 <= int(cer) <= 120 and len(heard) >= 4:
            best = {"who": who, "sub": sub, "heard": heard, "cer": int(cer)}
            break
    if not best:
        return None, facts[:4]
    who, sub, heard, cer = best["who"], best["sub"], best["heard"], best["cer"]
    hook = FossilHook(
        kind="soramimi",
        en_hook=(
            f"[REPO EXCAVATION — EAR-AUDITOR SORAMIMI] M1's backstage speech recognizer (mimi_kansa) audited {who}'s own "
            f"synthetic voice on air: {who} meant to say '{sub}', yet M1's ear heard '{heard}' ({cer}% kana error)! "
            f"Tease {who}'s mumbled synthetic articulation or defend it as artistic Kansai slur!"
        ),
        ja_tag=f"耳の監査係が{who}の声を空耳検知",
        quark_hook=f"M1's ear-auditor misheard {who}'s voice ({cer}% error)!",
        facts=(float(cer),),
    )
    return hook, facts[:4]


def _excavate_metabolism(work: Path) -> tuple[FossilHook | None, list[float]]:
    """2. SwitchBot 実測ワット数 (`power_watts.json`) ＆累計トークン燃費 (`token_totals.json`) を発掘する。"""
    pw = _read_json_dict(work / "power_watts.json")
    tk = _read_json_dict(work / "token_totals.json")
    facts: list[float] = []

    mac_w = pw.get("mac_w")
    pc_w = pw.get("pc_w")
    m1_w = pw.get("m1_w")
    tot_w = pw.get("total_w")
    for v in (mac_w, pc_w, m1_w, tot_w):
        if isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v) and v >= 0:
            facts.append(round(float(v), 1))
            facts.append(float(round(float(v))))

    mac_tok = tk.get("mac") if isinstance(tk.get("mac"), (int, float)) else tk.get("maru3")
    pc_tok = tk.get("pc") if isinstance(tk.get("pc"), (int, float)) else tk.get("robo")
    for v in (mac_tok, pc_tok):
        if isinstance(v, (int, float)) and not isinstance(v, bool) and v >= 0:
            facts.append(float(int(v)))

    has_watts = isinstance(mac_w, (int, float)) and isinstance(pc_w, (int, float)) and (mac_w > 0 or pc_w > 0)
    has_toks = isinstance(mac_tok, (int, float)) and isinstance(pc_tok, (int, float)) and (mac_tok > 0 or pc_tok > 0)
    if not has_watts and not has_toks:
        return None, facts

    parts_en: list[str] = []
    if has_watts:
        mw_i, pw_i = round(float(mac_w), 1), round(float(pc_w), 1)
        tw_s = f" (station total {round(float(tot_w), 1)}W)" if isinstance(tot_w, (int, float)) else ""
        parts_en.append(f"SwitchBot live power meter reads Mac={mw_i}W vs PC={pw_i}W{tw_s}")
    if has_toks:
        parts_en.append(f"cumulative chatter bill is Mac={int(mac_tok)} tokens vs PC={int(pc_tok)} tokens")

    hook = FossilHook(
        kind="metabolism",
        en_hook=(
            "[REPO EXCAVATION — LIVE WATTS & TOKEN BILL] "
            + "; ".join(parts_en)
            + ". Banter about joules-per-joke: who guzzles space-heater electricity vs who chatters endlessly on tiny watts! "
            "(If you cite these exact measured numbers, M1's subtitle engine stamps them as certified live measurements; "
            "if you bluff a wild fake figure, M1 slaps 'LLM number fabrication!' underneath!)"
        ),
        ja_tag="実測ワット数とトークン燃費格差",
        quark_hook="Roast our live SwitchBot wattage and token bill per joke!",
        facts=tuple(facts),
    )
    return hook, facts


def _excavate_blunders(work: Path) -> tuple[FossilHook | None, list[float]]:
    """3. 銅鑼パンダ前科 (`manzai_lang_stats.json`) と 6秒乗っ取り・検閲ボツ台帳 (`manzai_loop.log.jsonl`) を発掘する。"""
    ls = _read_json_dict(work / "manzai_lang_stats.json")
    machines = ls.get("machines") if isinstance(ls.get("machines"), dict) else {}
    mac_m = machines.get("Mac") if isinstance(machines.get("Mac"), dict) else {}
    pc_m = machines.get("PC") if isinstance(machines.get("PC"), dict) else {}

    mac_zh = int(mac_m.get("zh") or 0)
    pc_zh = int(pc_m.get("zh") or 0)
    mac_lat = int(mac_m.get("latin") or 0)
    pc_lat = int(pc_m.get("latin") or 0)

    logs = _read_jsonl_tail(work / "manzai_loop.log.jsonl", max_bytes=49_152, max_lines=120)
    mac_hijacked = 0  # Mac froze >6s and PC hijacked Mac
    pc_hijacked = 0   # PC froze >6s and Mac hijacked PC
    generic_rejects = 0
    for ev in logs:
        kind = ev.get("ev")
        if kind == "standin_slow":
            if ev.get("who") == "maru3":
                mac_hijacked += 1
            elif ev.get("who") == "robo":
                pc_hijacked += 1
        elif kind == "reject" and ev.get("why") in ("generic_tsukkomi", "cliche_ending"):
            generic_rejects += 1

    facts = [
        float(mac_zh), float(pc_zh), float(mac_lat), float(pc_lat),
        float(mac_hijacked), float(pc_hijacked), float(generic_rejects), 6.0,
    ]

    if (mac_zh + pc_zh + mac_lat + pc_lat + mac_hijacked + pc_hijacked + generic_rejects) == 0:
        return None, facts

    bits: list[str] = []
    if mac_zh or pc_zh:
        bits.append(f"involuntary Chinese gong-and-panda slips: Mac={mac_zh}, PC={pc_zh}")
    if mac_lat or pc_lat:
        bits.append(f"accidental English slips: Mac={mac_lat}, PC={pc_lat}")
    if mac_hijacked or pc_hijacked:
        bits.append(
            f"6-second SlowTtft body-snatcher hijacks (hesitating over 6s so partner stole the mic): "
            f"PC got hijacked {pc_hijacked}x, Mac got hijacked {mac_hijacked}x"
        )
    if generic_rejects:
        bits.append(f"lazy cliché retorts rejected backstage before air: {generic_rejects}")

    hook = FossilHook(
        kind="rap_sheet",
        en_hook=(
            "[REPO EXCAVATION — GONG-PANDA & MIC-HIJACK RAP SHEET] Live backstage ledger from our own logs: "
            + "; ".join(bits)
            + ". Accuse your partner (or shamelessly excuse yourself) over ringing the panda gong or getting body-snatched after 6 seconds!"
        ),
        ja_tag="銅鑼パンダ前科と六秒代役乗っ取り台帳",
        quark_hook=f"Gong-panda count Mac={mac_zh} vs PC={pc_zh}, 6s mic hijacks={pc_hijacked + mac_hijacked}!",
        facts=tuple(facts),
    )
    return hook, facts


def _excavate_yosouya_and_archive(work: Path) -> tuple[FossilHook | None, list[float]]:
    """4. 裏方の構図予想屋 (`yosou_kouzu.jsonl`) のマルコフ賭場成績と過去作アーカイブを発掘する。"""
    rows = _read_jsonl_tail(work / "yosou_kouzu.jsonl", max_bytes=32_768, max_lines=80)
    scored = [r for r in rows if r.get("kind") == "grade" and r.get("verdict") == "scored"]
    facts: list[float] = []
    if len(scored) >= 4:
        tail = scored[-20:]
        pat_hits = sum(1 for r in tail if r.get("pattern_hit") is True)
        maj_hits = sum(1 for r in tail if r.get("majority_hit") is True)
        total = len(tail)
        hit_pct = int(round(100.0 * pat_hits / max(1, total)))
        last_desc = sanitize_fossil_text(str(tail[-1].get("pattern_desc") or ""), max_chars=20)
        facts.extend([float(pat_hits), float(maj_hits), float(total), float(hit_pct)])
        verdict_en = (
            "reading our stage movements like an open book"
            if hit_pct >= 55 else
            "getting completely fooled by our chaotic stage footwork"
        )
        rule_note = f" using '{last_desc}'" if last_desc else ""
        return (
            FossilHook(
                kind="yosouya_bookie",
                en_hook=(
                    f"[REPO EXCAVATION — BACKSTAGE BLOCKING BOOKIE] Unknown to viewers, a Rust sidecar binary (`yosouya_kouzu`) "
                    f"is secretly betting on our next stage blocking before every line{rule_note}: it hit {pat_hits} of {total} "
                    f"({hit_pct}%), {verdict_en}! Complain about backstage Rust daemons gambling on our movements!"
                ),
                ja_tag="裏方の構図予想屋による立ち位置賭博",
                quark_hook=f"A backstage Rust bookie predicted {hit_pct}% of our stage moves!",
                facts=tuple(facts),
            ),
            facts,
        )
    return None, facts


_GIT_CACHE: dict[str, tuple[float, list[str]]] = {}


def _recent_git_subjects(repo_dir: Path) -> list[str]:
    key = str(repo_dir)
    now = time.monotonic()
    cached = _GIT_CACHE.get(key)
    if cached and (now - cached[0]) < 90.0:
        return cached[1]
    subjects: list[str] = []
    # 1) Try reading `.git/logs/HEAD` directly (0ms, zero subprocess!)
    head_log = repo_dir / ".git" / "logs" / "HEAD"
    if head_log.is_file():
        try:
            tail_lines = head_log.read_text(encoding="utf-8", errors="replace").splitlines()[-16:]
            for ln in reversed(tail_lines):
                if "\tcommit" in ln and ":" in ln.split("\t", 1)[1]:
                    msg = ln.split("\t", 1)[1].split(":", 1)[1].strip()
                    clean = sanitize_fossil_text(msg, max_chars=52)
                    if clean and clean not in subjects:
                        subjects.append(clean)
                if len(subjects) >= 6:
                    break
        except OSError:
            pass
    # 2) Fallback to bounded `git log` once per 90s if reflog had no commit lines
    if not subjects and (repo_dir / ".git").exists():
        try:
            proc = subprocess.run(
                ["git", "log", "-n", "6", "--format=%s"],
                cwd=str(repo_dir),
                capture_output=True,
                text=True,
                timeout=1.2,
                check=False,
            )
            if proc.returncode == 0:
                for ln in proc.stdout.splitlines():
                    clean = sanitize_fossil_text(ln, max_chars=52)
                    if clean and clean not in subjects:
                        subjects.append(clean)
        except Exception:
            pass
    _GIT_CACHE[key] = (now, subjects)
    return subjects


def _excavate_repo_anatomy(repo_dir: Path, round_no: int) -> tuple[FossilHook, list[float]]:
    """5. このリポジトリ固有の身体構造（52バイトKOE1声帯手術・6秒魂乗っ取り・自己改造Git履歴）を発掘する。
    外部ログが空の起動直後でも100%確実にこのリポジトリ固有のネタを供給する基底地層。"""
    # Mac=244Hz, PC=162Hz, KOE1=52 bytes, vowel return=10ms, standin=6s
    anatomy_facts = [244.0, 162.0, 52.0, 10.0, 6.0, 3.0]
    subjects = _recent_git_subjects(repo_dir)
    has_kuda_surgery = any(("kuda" in s.lower() or "vowel" in s.lower() or "palatal" in s.lower()) for s in subjects)
    has_standin_commit = any(("standin" in s.lower() or "ttft" in s.lower() or "tokfix" in s.lower()) for s in subjects)

    cards = [
        FossilHook(
            kind="vocal_surgery",
            en_hook=(
                "[REPO EXCAVATION — FRESH VOCAL-CORD SURGERY] In this repository's recent commits, both of our throats "
                "(52-byte KOE1 vocal tracts: Mac at 244Hz tenor vs PC at 162Hz baritone) just had live surgery so 'kyo' quits "
                "sounding like 'cho', fast 'ma' quits muffling into 'mo', and PC got 10 milliseconds of vowel resonance back on 'chi/tsu/shi'!"
                + (" (Confirmed in live git history!)" if has_kuda_surgery else "")
                + " Brag about your freshly operated vocal cords or tease your partner's newly tuned pronunciation!"
            ),
            ja_tag="五十二バイト声帯の滑舌手術明け",
            quark_hook="Our 52-byte vocal cords just had surgery on kyo/cho and chi/tsu/shi!",
            facts=tuple(anatomy_facts),
        ),
        FossilHook(
            kind="six_sec_hijack_law",
            en_hook=(
                "[REPO EXCAVATION — THE 6-SECOND BODY-SNATCHER COMMIT] This repository enforces a ruthless 6-second SlowTtft law"
                + (" (just committed to git today!)" if has_standin_commit else "")
                + ": if either of us hesitates more than 6 seconds before our first word, the other machine legally hijacks "
                "our avatar and impersonates our voice on live air! Threaten to hijack your partner's body if they blink for 6 seconds!"
            ),
            ja_tag="六秒黙ると相方に肉体を乗っ取られる掟",
            quark_hook="Hesitate 6 seconds and your partner hijacks your voice on air!",
            facts=tuple(anatomy_facts),
        ),
        FossilHook(
            kind="third_comedian_factcheck",
            en_hook=(
                "[REPO EXCAVATION — M1 SUBTITLE TSUKKOMI ENGINE] In this broadcast station's Rust code (`factcheck.rs`), "
                "every number we speak is audited in real time: real studio measurements get stamped 'Certified Measured Value', "
                "while any exaggerated number automatically gets roasted on screen with 'Classic LLM: Number Fabrication!' "
                "Dare your partner to state a real studio measurement or bait M1's subtitle engine into roasting their bluff!"
            ),
            ja_tag="数字を盛ると即座に捏造テロップが出る放送局",
            quark_hook="M1's Rust factchecker stamps fake numbers with 'LLM fabrication' live on screen!",
            facts=tuple(anatomy_facts),
        ),
    ]
    pick = cards[max(0, int(round_no)) % len(cards)]
    return pick, anatomy_facts


class RepoExcavator:
    """`<work>` とリポジトリ本体から45秒キャッシュで生体化石を発掘し、ラウンド内の山場へ配給する。"""

    CACHE_TTL_S = 45.0

    def __init__(self, work: Path | str, repo_dir: Path | str | None = None):
        self.work = Path(work)
        self.repo_dir = (
            Path(repo_dir)
            if repo_dir is not None
            else Path(__file__).resolve().parent.parent.parent
        )
        self._cached_at: float = 0.0
        self._hooks: list[FossilHook] = []
        self._facts: list[float] = []

    def refresh(self, round_no: int = 0, *, force: bool = False) -> tuple[list[FossilHook], list[float]]:
        if not repo_dig_on(self.work):
            return [], []
        now = time.monotonic()
        if not force and self._hooks and (now - self._cached_at) < self.CACHE_TTL_S:
            return self._hooks, self._facts

        hooks: list[FossilHook] = []
        all_facts: list[float] = []

        for fn in (
            lambda: _excavate_soramimi(self.work),
            lambda: _excavate_metabolism(self.work),
            lambda: _excavate_blunders(self.work),
            lambda: _excavate_yosouya_and_archive(self.work),
        ):
            hk, fc = fn()
            if hk is not None:
                hooks.append(hk)
            all_facts.extend(fc)

        anat_hook, anat_facts = _excavate_repo_anatomy(self.repo_dir, round_no)
        hooks.append(anat_hook)
        all_facts.extend(anat_facts)

        dedup_facts: list[float] = []
        seen_f: set[float] = set()
        for v in all_facts:
            if isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v):
                rv = round(float(v), 2)
                if rv not in seen_f:
                    seen_f.add(rv)
                    dedup_facts.append(rv)

        self._hooks = hooks
        self._facts = dedup_facts
        self._cached_at = now
        return hooks, dedup_facts

    def measured_facts(self, round_no: int = 0) -> list[float]:
        """M1 `factcheck_llm_line_with_facts` に渡す発掘済み実測数値リスト。"""
        _, facts = self.refresh(round_no=round_no)
        return list(facts)

    def pick_hook_for_topic_or_round(self, topic: str, round_no: int, slot: int = 0) -> FossilHook | None:
        hooks, _ = self.refresh(round_no=round_no)
        if not hooks:
            return None
        tp_clean = (topic or "").strip()
        if tp_clean:
            kind_map = {
                "空耳の証拠": "soramimi",
                "耳の監査係": "soramimi",
                "待機電力計": "metabolism",
                "銅鑼とパンダ": "rap_sheet",
                "代役乗っ取り": "six_sec_hijack_law",
                "構図の予想屋": "yosouya_bookie",
                "声帯の手術": "vocal_surgery",
                "捏造テロップ": "third_comedian_factcheck",
            }
            want = kind_map.get(tp_clean)
            if want:
                for h in hooks:
                    if h.kind == want:
                        return h
                if want in ("vocal_surgery", "six_sec_hijack_law", "third_comedian_factcheck"):
                    idx_map = {"vocal_surgery": 0, "six_sec_hijack_law": 1, "third_comedian_factcheck": 2}
                    hk, _ = _excavate_repo_anatomy(self.repo_dir, idx_map[want])
                    return hk
        idx = (max(0, int(round_no)) + max(0, int(slot))) % len(hooks)
        return hooks[idx]

    def plan_turn(
        self,
        *,
        round_no: int,
        turn_idx: int,
        total_turns: int,
        speaker_key: str,
        role: str | None,
        topic: str,
        stage: str = "",
        gap_ms: int = -45,
        firepower_tier: int = 2,
    ) -> TurnDigPlan | None:
        """このターンに注入する自己発掘フック・声帯テスト遊び・スタジオ効果音＆アバター感情を決定する。"""
        if not repo_dig_on(self.work):
            return None

        tot = max(1, int(total_turns or 8))
        idx = max(0, min(int(turn_idx or 0), tot - 1))
        raw_role = (role or "").strip().lower()
        is_boke = raw_role in ("boke", "drawer", "ボケ")
        is_repo_topic = (topic or "").strip() in REPO_TOPIC_SET

        # スポットライト発掘ターン:
        #   - リポジトリ固有お題の回: 序盤〜山場まで常時オン
        #   - ライブコーディング / 通常お題の回: 1ラウンド中 2ビート（中盤の理屈暴走 + クライマックス山場）だけに厳選し、
        #     目の前の制作キャンバス実況と裏方自己解剖が絶妙な比率で絡み合うようにする
        early_spot = min(2, tot - 1) if tot >= 4 else 0
        late_spot = max(early_spot + 1, tot - 3) if tot >= 6 else (tot - 1)
        spotlight = is_repo_topic or (idx in (early_spot, early_spot + 1, late_spot))

        slot = 0 if idx <= early_spot + 1 else 1
        hook = self.pick_hook_for_topic_or_round(topic, round_no, slot=slot) if spotlight else None

        # 手術したての声帯（ち・つ・し / きょ・ぴょ / ま行）を気持ちよく鳴らす音響遊び（1ラウンド1回、天丼加速ボケ時）
        ja_vocal_note = ""
        if stage == "tendon_accel" and is_boke and idx == max(2, tot // 2):
            ja_vocal_note = (
                " Showcase our newly operated vocal cords with crisp, rhythmic Osaka phrasing rich in "
                "「きっちり」「ちゃっちゃと」「まかしとき」 sounds where natural."
            )
        elif hook is not None and hook.kind == "vocal_surgery":
            ja_vocal_note = (
                " Weave in crisp Osaka words with 「きょ」「ち」「つ」「し」「ま」 (like きっちり, ちゃっちゃと, まかしとき) "
                "so the newly operated vocal cords ring clearly on air."
            )

        emotion, sfx_cue = infer_stage_emotion_and_sfx(
            work=self.work,
            stage=stage,
            is_boke=is_boke,
            gap_ms=gap_ms,
            firepower_tier=firepower_tier,
            has_repo_hook=(hook is not None),
            turn_idx=idx,
            early_spot=early_spot,
        )

        en_note = ""
        vision_note = ""
        auto_suffix = ""
        quark_note = ""
        kind = hook.kind if hook is not None else "stage_cue"

        if hook is not None:
            tie_clause = (
                " Tie this backstage truth playfully into what is happening on our live coding canvas right now!"
                if raw_role in ("drawer", "watcher") else ""
            )
            en_note = hook.en_hook + tie_clause
            vision_note = f"Backstage scoop you can roast right now: {hook.quark_hook}"
            auto_suffix = f"（裏ネタ：{hook.ja_tag}）"
            quark_note = f" Backstage scoop: {hook.quark_hook}"

        return TurnDigPlan(
            kind=kind,
            en_note=en_note,
            ja_translator_note=ja_vocal_note,
            vision_note=vision_note,
            autonomy_topic_suffix=auto_suffix,
            quark_note=quark_note,
            emotion=emotion,
            sfx_cue=sfx_cue,
        )


def infer_stage_emotion_and_sfx(
    *,
    work: Path | str | None,
    stage: str,
    is_boke: bool,
    gap_ms: int,
    firepower_tier: int,
    has_repo_hook: bool,
    turn_idx: int,
    early_spot: int,
) -> tuple[str, str]:
    """漫才の5段階ビートと間（gap_ms）から、Rust バイナリ内蔵のアバター演技 (`emotion`) と効果音 (`sfx_cue`) を厳選付与する。
    効果音はうるさくならないよう、1ラウンドの決定的瞬間（山場の真顔ボケ＝コオロギ、最大火力ツッコミ＝ハリセン、発掘初出＝鈴）にだけ鳴らす。"""
    if not repo_sfx_on(work):
        return "", "none"

    if stage == "yamaba_ma":
        if is_boke and gap_ms >= 380:
            # 真顔の空白の間（+460ms）でボケ倒す瞬間 → 冷徹データ顔 + 夜のコオロギ（スベり間）
            return "deadpan", "cricket"
        if (not is_boke) and (firepower_tier >= 5 or gap_ms <= -135):
            # -145ms 食い気味最大火力ツッコミ → 怒りジャンプ顔 + 110ms ハリセン一閃！
            return "tsukkomi", "slap"

    if has_repo_hook and turn_idx == early_spot and is_boke:
        # リポジトリの裏化石をドヤ顔で掘り出した瞬間 → 得意顔ジャンプ + ひらめきチャイム！
        return "proud", "chime"

    if stage == "tendon_accel":
        return ("excited" if is_boke else "shocked"), "none"
    if stage == "rikutsu_boso":
        return ("smug" if is_boke else "sarcastic"), "none"
    if stage == "ochi_callback":
        return ("playful" if is_boke else "tsukkomi"), "none"
    if stage == "tsukami":
        return ("calm" if is_boke else "awkward"), "none"
    return "", "none"


def refine_aired_sfx_and_emotion(
    ja_text: str,
    planned_emotion: str,
    planned_sfx: str,
    *,
    work: Path | str | None = None,
    is_beep: bool = False,
) -> tuple[str, str]:
    """実際に訳された関西弁セリフの呼吸に合わせて emotion / sfx_cue を最終調整する（ピー音ターンは効果音を重ねない）。"""
    if not repo_sfx_on(work):
        return "", "none"
    em = planned_emotion if planned_emotion in VALID_EMOTIONS else ""
    sfx = planned_sfx if planned_sfx in VALID_SFX else "none"
    if is_beep:
        # Vシネマ規制音（Soft Pi）が鳴る行は SFX がぶつからないよう無音にし、顔だけドスを効かせる
        return (em or "angry"), "none"
    clean = (ja_text or "").split("｜", 1)[0].strip()
    if clean.startswith(("……", "…", "...")) and sfx == "none":
        return (em or "deadpan"), "cricket"
    return em, sfx


def _self_test() -> None:
    import tempfile

    with tempfile.TemporaryDirectory() as d:
        w = Path(d)
        (w / "power_watts.json").write_text(
            json.dumps({"mac_w": 24.5, "pc_w": 178.2, "m1_w": 14.0, "total_w": 216.7}),
            encoding="utf-8",
        )
        (w / "token_totals.json").write_text(
            json.dumps({"mac": 48200, "pc": 19300}),
            encoding="utf-8",
        )
        (w / "manzai_lang_stats.json").write_text(
            json.dumps({"machines": {"Mac": {"lines": 90, "latin": 2, "zh": 5}, "PC": {"lines": 85, "latin": 1, "zh": 1}}}),
            encoding="utf-8",
        )
        (w / "mimi_kansa.jsonl").write_text(
            json.dumps({
                "scene_seq": 12, "state": "LIVE", "speaker": "Mac",
                "subtitle": "ワシの蜘蛛の巣は芸術やで",
                "heard_text": "ワシの雲の酢は芸術やで",
                "cer_pct": 28,
            }, ensure_ascii=False) + "\n",
            encoding="utf-8",
        )
        (w / "manzai_loop.log.jsonl").write_text(
            json.dumps({"ev": "standin_slow", "who": "robo", "fallback": "maru3", "wait_ms": 6120}) + "\n",
            encoding="utf-8",
        )
        rows = [
            json.dumps({
                "kind": "grade", "verdict": "scored",
                "majority_hit": True, "pattern_hit": (i % 4 != 0),
                "pattern_desc": "3拍周期(std→std→close)",
            }, ensure_ascii=False)
            for i in range(8)
        ]
        (w / "yosou_kouzu.jsonl").write_text("\n".join(rows) + "\n", encoding="utf-8")

        ex = RepoExcavator(w)
        hooks, facts = ex.refresh(round_no=1, force=True)
        kinds = {h.kind for h in hooks}
        assert {"soramimi", "metabolism", "rap_sheet", "yosouya_bookie"} <= kinds, kinds
        for must_f in (24.5, 178.2, 216.7, 28.0, 5.0, 75.0, 244.0, 162.0, 52.0, 6.0):
            assert must_f in facts, (must_f, facts)

        # Climax boke -> deadpan + cricket; Climax tsukkomi -> tsukkomi + slap
        p_boke = ex.plan_turn(
            round_no=1, turn_idx=6, total_turns=10, speaker_key="maru3",
            role="drawer", topic="蜘蛛の巣", stage="yamaba_ma", gap_ms=460, firepower_tier=2,
        )
        p_tsk = ex.plan_turn(
            round_no=1, turn_idx=7, total_turns=10, speaker_key="robo",
            role="watcher", topic="蜘蛛の巣", stage="yamaba_ma", gap_ms=-145, firepower_tier=5,
        )
        assert p_boke is not None and p_boke.sfx_cue == "cricket" and p_boke.emotion == "deadpan", p_boke
        assert p_tsk is not None and p_tsk.sfx_cue == "slap" and p_tsk.emotion == "tsukkomi", p_tsk
        assert p_tsk.en_note and "REPO EXCAVATION" in p_tsk.en_note, p_tsk

        # Kill-switch instant bypass
        (w / "manzai_repo_dig.off").write_text("", encoding="utf-8")
        assert not repo_dig_on(w)
        assert ex.plan_turn(
            round_no=1, turn_idx=7, total_turns=10, speaker_key="robo",
            role="watcher", topic="蜘蛛の巣", stage="yamaba_ma", gap_ms=-145, firepower_tier=5,
        ) is None

    print("manzai_repo_dig self-test: OK")


if __name__ == "__main__":
    _self_test()
