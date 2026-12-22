#!/usr/bin/env python3
"""共同制作（coop、T-46、P 12/5「二台に協力させてなにかつくっていこう」。役割は P 12/5 16:26。three.js のコードは P 12/5 17:37）。

Mac と PC が、自分たちで決めたゴールに向かって、three.js の小さな場面を **コード** で少しずつ作っていく。
P の流れ: モデルの出力 → 転写（coop_code.check が NG のコマンドを弾く）→ <work>/browser_src/coop_module.js →
ヘルパーがもう一度検査して Chrome のページ（assets/browser_src/index.html）が動かす → 文心局が中央に映す。
**モデルのコードは Chrome の中でだけ動く**（Python / Rust / シェルでは動かさない。ここは字句を読むだけ）。
絵の中の文字: 2D canvas の fillText / strokeText は通すが、実行時に全文字を X に置き換えるので読める文字は出ない。Font / TextGeometry / CSS2D・3D / HTMLMesh は弾く（文字はカード・字幕・左の列だけ = ヒューズを通る）。

流れ
1. ゴール決め: 片方が「お題」「ゴール」「何ができたら完成か」と、日本語の題（TITLE_JA）と日本語の完成条件（DONE_JA）、
   完成時のコード行数（LINES、空でない行の下限）を出す（P 12/5 19:32「完成条件にコードの行数、足してくれ。二人に提案させるのは同様」）。
   もう片方が直す。合意（AGREE: YES）で確定。三回目で締める。行数の決め方もゴールと同じ（交互に提案し、合意か三回目で固める）。
   M1 の CPU 負荷（1分負荷/CPU数。70%未満を余裕あり）をゴール決めのプロンプトに渡す（P 12/5 19:58）。
   余裕があれば前回の行数×1.25を次の下限・デフォルトにする（上限は MAX_LINES と、MAX_BYTES から見た目安の小さいほう）。負荷があるときは上げない（同じか下げる）。
   ゴール決めには直近12本の題を渡し「これと被らんこと」と書き、毎回ランダムな手がかりを一つ足す。近い題は一度だけやり直し（P 12/5 20:43）。
2. 制作の1サイクル（1回の take が1サイクル。P 12/6 12:28）:
   - Mac は毎回、ゴールに向けてコードを書く（COMMENT + EDIT か CODE）。落ちた行も直す。
     Mac が受け取る全文には、通ったコードに、落ちた行が // コメントと落ちた理由（修正の指示）のまま残っている。
   - PC はコードを書かない。画面に乗った新しいコードと、落ちた部分とを受け取って、自由にしゃべる（なじり・足りんもの・PICK、目安 100 トークン）。
   - Mac の漫才（COMMENT）は、PC がしゃべった内容への返事。
     転写の検査に通らなければ失敗（通った本文は変えない。前の絵のまま。落ちた行は // のまま次の Mac の全文に残す）。
3. 完成: そのサイクルで PC が NONE と言い、Mac が同じサイクルで同意（AGREE: YES）し、かつ転写済みコードの空でない行数が
   決めた下限（LINES）以上のとき。コードが空のときの NONE は数えない。行数に届いていなければ完成にしない。
4. 1本は最大 16 サイクル（P 12/5 19:02「16回までやるように」）。超えたら司会が締める。空でない行が増えてから
   7分増えなければ、通った最後のコードで完成して次のお題へ（P 12/6 10:41）。完成したら（または上限で）コードを
   archive/ にしまい、次のゴールを決める。提案者は交代。次の作品の最初の編集が通るまで、できあがった絵は出しっぱなし。
5. 司会（P 12/5 19:37「司会が挟まりすぎるなぁ」）: 作品の境目だけ話す。新しい作品のゴール決めの最初、ゴール確定（goal）、決まらなかった（goal_fail）、完成、上限（cap）。
   制作中の各サイクルの頭と、「ここまでN回。まだ足りんものが残っています」（turns）は言わない。ゴール確定の直後の最初の制作サイクルの頭も、司会が連続しないよう言わない。
呼び名（P 12/5 19:38「共同制作って呼ばずに「ライブコンビ漫才コーディング」にしてくれ」）: 視聴者に向けた呼び名は「ライブコンビ漫才コーディング」。

置き場: <work>/coop_build/state.json（再起動しても続きから）。止めるスイッチ: <work>/coop.off か MANZAI_COOP=0。
コンテキスト: PC は 1枠 16K（4枠）。通ったコード全体と、落ちた行（// と理由）を Mac に渡す。PC には画面に乗った新しいコードと落ちた部分を渡す。コード上限 30000 バイト / 800 行。
画面: 左の列 = 上にゴール・完成条件・行数（いま / 下限）・足りんもの（選んだものに >>）、その下にこの番の意見と、変わったコードの数行・差分の一行要約。
中央のカード = ブラウザソースが ON なら three.js の絵。OFF（またはヘルパーが止まった）ときは ゴール・状態・足りんもの・コードの要約。
ヒューズ: 画面に出る行はすべて M1 の Rust がヒューズに通す（当たれば NICE_BOAT、例外なし）。当たったら
selfportrait/blocked.jsonl に seg が残り、次の回の頭でその回の状態（とコード）を巻き戻す。
"""
from __future__ import annotations

import copy
import difflib
import json
import os
import random
import re
import time
import urllib.error
from pathlib import Path

import coop_arena as ca
import coop_code as cc
import manzai_mastery as mm
import coop_layers as cl
import coop_memory as cm
import coop_split as cs
import coop_visual as cv
import llm_io_trace as iot
import manzai_telemetry as mt

WHO = {"maru3": "Mac", "robo": "PC"}
PARTNER = {"maru3": "robo", "robo": "maru3"}

COOP_EVERY = 4              # 通常のお題がこの回数進むごとに1回（回転の枠は消費しない）
MAX_TURNS = 16              # 1本あたりのサイクル上限（超えたら司会が締める。昔の12ターン≒双方6回書き足しと同じくらいの尺）
STALL_SECS = 5 * 60         # 空でない行（または実描画）が進んでからこの秒数停滞したら締めて次のお題へ
MAC_EDIT_BASE_LINES = 16    # サイクルごとの書ける行数: Turn1=16 → Turn2=32 → Turn3=64 → Turn4+=128
MAC_EDIT_LINES = 128        # 1回の変更の上限行数（プロンプトの最大枠）
COOP_STREAM_LINES = 260     # coop の生成を切る空でない行の数（LINES_MAX=240 を途中でブツ切りにしない余裕）
SPLIT_STREAM_LINES = 700    # 特別企画 3層分離モード用の行上限（大規模リファクタを途中で切らない）
SPLIT_MAC_TOKENS = 8192     # 特別企画 3層分離モード用のトークン上限（M6 Splash 65K窓 / 90 tok/s 前提）
MAX_FUMBLES_WHEN_LINES_MET = 3  # 行の目標を満たしたあと、連続でこの回数落ちたら完成
TURNS_PER_TAKE = 1          # 1回（take）= 1サイクル（PC の発言、続けて Mac のコード。直しも含む）
GOAL_CALLS = 3              # ゴール決めのやりとりの最大回数
GOAL_TOKENS = 320
PC_TOKENS = 100             # PC は短く（なじり＋足りんもの＋提案）。コードは書かない
PC_TIMEOUT = 20.0           # PC の短い発言で 90 秒待たない（タイムアウトしたら Mac がすぐ書く）
MAC_TOKENS = 4000           # Mac は返事＋差分。全文プロンプトは 64K に収める（MAX_BYTES 30000）
PC_CODE_TOKENS = 1600       # PC（8K コンテキスト / Strata）向けの1ターン上限。プロンプト約4200tok + 1600 <= 8192
TURN_TOKENS = MAC_TOKENS    # Subject.max_tokens など互換
ADD_MAX_LINES = cc.MAX_LINES
LINES_MIN = 20              # 完成条件の行数の下限（空でない行。P 12/5 19:32）
LINES_MAX = 240             # 目標行数の上限（1回128行で2〜4ターンで完結し絵面が回るサイズ。安全上限は cc.MAX_LINES=800）
BYTES_PER_LINE = 40         # 行数目標が MAX_BYTES を追い越さんための目安（バイト/行）
LINES_DEFAULT = 40          # 提案が無い・取れないときの行数
LINES_RISE = 1.25           # 余裕があるときの、前回行数に対する次の下限・デフォルト
LOAD_HEADROOM = 0.70        # 1分負荷 / CPU数 がこれ未満なら余裕あり
ADD_MAX_COLS = 160
CODE_MAX = cc.MAX_BYTES     # コードの上限（バイト）
SHOW_CODE_LINES = 4         # 左の列に出す、変わったコードの行数
DESK_ZOOM_LINES = 13        # 左の列の拡大窓（下三分の一）に送る、最後に変わった行の数（P 12/6 11:21）
DESK_IND_MAX = 60           # 全体図の棒: 字下げの上限（桁）
DESK_LEN_MAX = 160          # 全体図の棒: 行の長さの上限（桁）
DESK_LINES_MAX = 900        # 全体図に送る行数の上限
CARD_COLS = 40
CARD_ROWS = 14
HEAD_COLS = 50              # 左の列の見出し（ゴール・完成条件・足りんもの）の折り返し
SHOW_JA = "ライブコンビ漫才コーディング"  # P 12/5 19:38。司会・題名・プロンプト用
LABEL_JA = "ふたりのものづくり"   # 画面の短い見出し。焼き込みフォントに「漫」「才」が無く、フルネームは 193px に入らない
LABEL_EN = "Mac & PC: build"
TITLE_EN = "Coop Build"
TITLE_JA = SHOW_JA
KEEP_FINISHED = 6
PAST_TITLES = 12          # ゴール決めに渡す直近の題の数（P 12/5 20:43）
GOAL_HINTS = (
    # Surreal Everyday x Cosmic / Food / Impossible Physics
    "giant ramen bowl with orbiting gyoza satellites and a swirling soy-sauce nebula",
    "sushi conveyor belt bending through a 4D Mobius wormhole",
    "kotatsu table floating in an asteroid belt with bouncing glowing tangerines",
    "sentient vending machine shooting glowing canned coffee at invading UFOs",
    "giant rubber duck surfing a neon tsunami inside a spinning washing machine",
    "shiba inu DJ scratching vinyl black holes in a disco nebula",
    "takoyaki planets sizzling on a molten iron griddle solar system",
    "flying toaster armada jousting with glowing butter knives in thunderclouds",
    "gravity-defying teapot pouring liquid starlight into bouncing teacups",
    "antigravity ramen chef juggling flaming planets over a boiling volcano",
    "melting giant pudding castle sliding down a rainbow rollercoaster",
    "autonomous taiyaki fish swimming through a bubbling matcha aurora",
    # Bizarre Creatures & Chaotic Mini-Games
    "cybernetic octopuses playing frantic dodgeball with glowing pufferfish",
    "clockwork frog choir firing laser tongues at neon mosquitoes",
    "sleepwalking penguins bowling with giant disco balls on cracking ice",
    "bionic snails drag-racing at supersonic speed leaving rainbow shockwaves",
    "symphony of grumpy cacti bouncing on trampolines shooting star thorns",
    "tiny wizards riding vacuum cleaners through a thunderstorm of flying socks",
    "holographic sumo frogs wrestling on a tilting floating tatami island",
    "caffeinated squirrel fleet piloting acorn submarines through soda bubbles",
    "origami samurai slicing falling meteoroids into glowing paper cranes",
    "neon flamingos balancing spinning pizza moons on their beaks",
    "disco-ball jellyfish orchestra conducting lightning bolts under a volcano",
    "mischievous tanuki bouncing across giant drumheads that fire shockwave rings",
    # Unhinged Contraptions & Dreamlike Worlds
    "Rube Goldberg perpetual motion machine powered by sneezing clouds",
    "haunted arcade cabinet spewing pixel ghosts into a lava cathedral",
    "accordion-shaped subway train slithering through a crystal cheese moon",
    "subterranean disco submarine hunted by glowing geometric anglerfish",
    "time-traveling goldfish bowl orbiting a medieval neon castle",
    "self-building tower of jiggly jelly cubes wrestling a mischievous tornado",
    "neon pachinko machine inside the belly of a sleeping mechanical whale",
    "clockwork daruma dolls playing bumper cars on a floating shogi board",
    "balloon-powered pirate ship trading cannonballs of fireworks with a cloud octopus",
    "opera-singing lighthouse bending rainbow laser beams through giant prisms",
    "runaway grand piano sprouting rocket boosters and firing musical shockwaves",
    "recursive Russian nesting robots popping open into tinier dancing fireworks",
    "upside-down cityscape where neon umbrellas rain upward into a glowing moon",
    "giant mechanical crab playing a pinball machine made of coral reefs",
    "turbocharged bonsai tree growing glowing fiber-optic blossoms in fast-forward",
    "kaleidoscope ferris wheel launching glowing paper lanterns into orbit",
)

_WILD_SUBJECTS = (
    "a giant clockwork daruma",
    "a telekinetic caramel pudding",
    "an opera-singing lighthouse",
    "a turbocharged bonsai tree",
    "a disco-ball jellyfish",
    "a samurai vacuum cleaner",
    "an origami T-Rex",
    "a fleet of caffeinated squirrels",
    "a flying ramen stall",
    "a holographic sumo frog",
    "a balloon-powered pirate ship",
    "a grumpy mechanical crab",
    "a sleepwalking penguin troupe",
    "a runaway rocket grand piano",
    "a neon takoyaki UFO",
    "a troupe of cybernetic octopuses",
)

_WILD_ACTIONS = (
    "playing chaotic pinball",
    "surfing rainbow shockwaves",
    "juggling miniature suns",
    "wrestling a tornado of umbrellas",
    "racing through a wormhole",
    "conducting a lightning symphony",
    "bouncing across trampoline islands",
    "dodging falling pianos and meteors",
    "firing firework shockwave rings",
    "building an impossible spiral tower",
    "playing zero-gravity dodgeball",
    "dueling with laser noodles",
)

_WILD_SETTINGS = (
    "inside a giant snowglobe",
    "on a melting vinyl record",
    "in a zero-gravity bathhouse",
    "above a floating neon shogi board",
    "inside the belly of a clockwork whale",
    "across a 4D kaleidoscope kitchen",
    "on a drifting tatami asteroid",
    "in an underwater retro arcade",
    "inside a boiling cosmic ramen bowl",
    "over a bubbling disco volcano",
    "inside a giant spinning washing machine",
    "on a crystal cheese moon",
)


def pick_goal_hint(rng=None) -> str:
    """奇想天外なお題の種を返す（半分は厳選シュール案、半分は3要素ランダム魔改造マッシュアップ）。"""
    r = rng if rng is not None else random
    if r.random() < 0.5:
        return r.choice(GOAL_HINTS)
    return f"{r.choice(_WILD_SUBJECTS)} {r.choice(_WILD_ACTIONS)} {r.choice(_WILD_SETTINGS)}"


# ---- スイッチ -------------------------------------------------------------------------------------
def load_special(work) -> dict | None:
    """<work>/coop_special.json があれば特別企画設定を返す。無ければ None。
    単発（theme+goal）またはシリーズ配列（series: [{theme, goal, ...}, ...]）を受け付ける。"""
    p = Path(work) / "coop_special.json"
    if not p.is_file():
        return None
    try:
        d = json.loads(p.read_text(encoding="utf-8"))
        if isinstance(d, dict):
            if d.get("theme") and d.get("goal"):
                return d
            ser = d.get("series")
            if isinstance(ser, list) and any(isinstance(x, dict) and x.get("theme") and x.get("goal") for x in ser):
                return d
    except (OSError, ValueError):
        pass
    return None


def _special_series_entries(sp: dict | None) -> list[dict]:
    if not isinstance(sp, dict):
        return []
    ser = sp.get("series")
    if not isinstance(ser, list):
        return []
    return [x for x in ser if isinstance(x, dict) and x.get("theme") and x.get("goal")]


def _resolve_special_entry(sp: dict, st: dict) -> dict:
    entries = _special_series_entries(sp)
    if not entries:
        return dict(sp)
    idx = int(st.get("special_series_idx") or 0) % len(entries)
    merged = {k: v for k, v in sp.items() if k != "series"}
    merged.update(entries[idx])
    merged["_series"] = True
    merged["_series_idx"] = idx
    merged["_series_len"] = len(entries)
    return merged


_ENDLESS_POLISH_HINTS = (
    "refine both wrestlers' silhouettes, stances, arms, mawashi belts, and topknots",
    "deepen bout physics: tachi-ai charge, pushing, slapping, grappling, balance, and ring-out throws",
    "enrich the dohyo ring: clay texture, straw tawara bales, salt toss, and footwork dust bursts",
    "add or polish the gyoji referee waving a gunbai fan and celebrating each bout winner before reset",
    "elevate arena atmosphere: hanging yakata roof, carved wood pillars, shimenawa rope, and cheering crowd",
    "add dramatic impact feedback: brief ring-out shockwaves, sweat sparks, and score banners along the rafters",
)


def _count_archived_laps(work, theme: str) -> int:
    """同じ theme が archive/ に何回保存されているか（完了済み周回数）を数える。"""
    d = coop_dir(work) / "archive"
    if not d.is_dir():
        return 0
    target_slug = slug(theme)
    if not target_slug:
        return 0
    try:
        return sum(1 for _ in d.glob(f"*-{target_slug}.json"))
    except OSError:
        return 0


def _load_archived_split(work, theme: str) -> tuple[str, str, str] | None:
    """同じ theme の最新アーカイブから 3 層コード (logic, visual, shader) を読み込む（周回ブラッシュアップ用）。"""
    d = coop_dir(work) / "archive"
    if not d.is_dir():
        return None
    target_slug = slug(theme)
    if not target_slug:
        return None
    candidates = sorted(d.glob(f"*-{target_slug}.json"), reverse=True)
    for meta_path in candidates:
        stem = meta_path.stem
        lp = d / f"{stem}-logic.js"
        vp = d / f"{stem}-visual.js"
        sp_p = d / f"{stem}-shader.js"
        if not (lp.is_file() and vp.is_file()):
            continue
        try:
            l_src = lp.read_text(encoding="utf-8", errors="replace").strip()
            v_src = vp.read_text(encoding="utf-8", errors="replace").strip()
            s_src = sp_p.read_text(encoding="utf-8", errors="replace").strip() if sp_p.is_file() else cs.STARTER_SHADER
            if not s_src or "uTex" not in s_src or cs.has_constant_center_glow_shader(s_src):
                s_src = cs.STARTER_SHADER
            if not l_src or not v_src:
                continue
            if len(l_src.splitlines()) + len(v_src.splitlines()) < 40:
                continue
            # 構文・バンドル整合性を事前確認
            bundled = cs.bundle_split(l_src, v_src, s_src)
            if bundled:
                return l_src, v_src, s_src
        except Exception:
            continue
    return None


def _load_archived_arena(work, theme: str) -> dict | None:
    """同じ theme の最新アリーナアーカイブから spec / engine / fighter1 / fighter2 / visual / shader を復元する。"""
    arch = coop_dir(work) / "archive"
    if not arch.is_dir():
        return None
    target_key = _theme_key(theme)
    try:
        files = sorted(arch.glob("*.json"), reverse=True)
    except OSError:
        return None
    for fp in files:
        try:
            rec = json.loads(fp.read_text(encoding="utf-8"))
            if not isinstance(rec, dict):
                continue
            if _theme_key(rec.get("theme") or "") != target_key:
                continue
            stem = fp.stem
            e_p = arch / f"{stem}-engine.js"
            f1_p = arch / f"{stem}-fighter1.js"
            f2_p = arch / f"{stem}-fighter2.js"
            v_p = arch / f"{stem}-visual.js"
            s_p = arch / f"{stem}-shader.js"
            sp_p = arch / f"{stem}-spec.txt"
            if not (e_p.exists() and v_p.exists()):
                continue
            eng = e_p.read_text(encoding="utf-8").strip()
            f1 = f1_p.read_text(encoding="utf-8").strip() if f1_p.exists() else ca.STARTER_FIGHTER1
            f2 = f2_p.read_text(encoding="utf-8").strip() if f2_p.exists() else ca.STARTER_FIGHTER2
            vis = v_p.read_text(encoding="utf-8").strip()
            shd = s_p.read_text(encoding="utf-8").strip() if s_p.exists() else ca.STARTER_SHADER
            spec = sp_p.read_text(encoding="utf-8").strip() if sp_p.exists() else str(rec.get("arena_spec") or "").strip()
            bundled = ca.bundle_arena(eng, f1, f2, vis, shd)
            if bundled:
                return {
                    "arena_spec": spec,
                    "engine_code": eng,
                    "fighter1_code": f1,
                    "fighter2_code": f2,
                    "visual_code": vis,
                    "shader_code": shd,
                }
        except Exception:
            continue
    return None


def _apply_special_if_needed(work, st: dict) -> bool:
    """<work>/coop_special.json の有無に合わせて特別企画モードを自動で開始・解除する。"""
    sp = load_special(work)
    piece = st["piece"]
    if not sp:
        if piece.get("endless"):
            piece["endless"] = False
            save_state(work, st)
            return True
        return False
    entry = _resolve_special_entry(sp, st)
    is_series = bool(entry.get("_series"))
    want_theme = str(entry["theme"]).strip()
    want_starter = str(entry.get("starter") or ("martial" if is_series else "sumo")).strip().lower()
    want_arena = bool(entry.get("arena")) or want_starter == "arena"
    want_auto_layers = (not want_arena) and str(entry.get("layers") or "").strip().lower() == "auto"
    want_split = False if (want_arena or want_auto_layers) else bool(entry.get("split", True if is_series else False))
    want_endless = bool(entry.get("endless", False if (is_series or want_arena or want_auto_layers) else True))
    want_max_turns = int(entry.get("max_turns") or (0 if want_endless else 24))
    want_design_turns = int(entry.get("design_turns") or ca.DEFAULT_DESIGN_TURNS) if want_arena else 0
    if (st.get("phase") == "build"
            and piece.get("theme") == want_theme
            and bool(piece.get("arena")) == want_arena
            and bool(piece.get("layers_mode") == "auto") == want_auto_layers
            and bool(piece.get("split")) == want_split
            and bool(piece.get("endless")) == want_endless):
        if not piece.get("special_fixed_title"):
            piece["special_fixed_title"] = True
            save_state(work, st)
        return False
    # 特別企画へ切り替え（現在の進行中コードがあればアーカイブは触らず、新規に特別企画を開始）
    st["n"] = int(st.get("n") or 0) + 1
    st["phase"] = "build"
    st["next_actor"] = "robo"
    now = time.time()
    p = new_piece("maru3")
    p.update({
        "theme": want_theme,
        "goal": str(entry["goal"]).strip(),
        "done_when": str(entry.get("done_when") or entry["goal"]).strip(),
        "title_ja": str(entry.get("title_ja") or want_theme).strip(),
        "done_ja": str(entry.get("done_ja") or (
            "自分たちで設計したルールの上でガチAIバトル" if want_arena
            else ("3層分離で磨き上げる" if is_series else "時間無制限で磨き続ける")
        )).strip(),
        "lines": int(entry.get("lines") or 850),
        "coder": str(entry.get("coder") or ("maru3" if (want_split or want_arena or want_auto_layers or st.get("tiny_robo")) else piece_coder(piece))),
        "endless": want_endless,
        "split": want_split,
        "arena": want_arena,
        "layers_mode": "auto" if want_auto_layers else "",
        "layer_plan": [],
        "layer_codes": {},
        "starter": want_starter,
        "max_turns": want_max_turns,
        "series_mode": is_series,
        "special_fixed_title": True,
        "lap": _count_archived_laps(work, want_theme) + 1,
        "started_at": now,
        "last_grew_at": now,
    })
    if want_arena:
        archived_a = _load_archived_arena(work, want_theme) if entry.get("carry_over", True) else None
        p["design_turns"] = want_design_turns
        p["arena_phase"] = "design"
        p["engine_locked_turn"] = None
        if archived_a is not None:
            p.update(archived_a)
            # 新シーズン Turn 0 で前シーズンの反省を踏まえたルール改定会議（spec）が必ず開かれるようにする
            p["prev_arena_spec"] = archived_a.get("arena_spec") or ""
            p["arena_spec"] = ""
            p["code"] = ca.bundle_arena(
                p["engine_code"], p["fighter1_code"], p["fighter2_code"],
                p["visual_code"], p["shader_code"],
            )
            if p["code"]:
                st["last_code"] = p["code"]
        else:
            p["prev_arena_spec"] = ""
            p["arena_spec"] = ""
            p["engine_code"] = ca.STARTER_ENGINE
            p["fighter1_code"] = ca.STARTER_FIGHTER1
            p["fighter2_code"] = ca.STARTER_FIGHTER2
            p["visual_code"] = ca.STARTER_VISUAL
            p["shader_code"] = ca.STARTER_SHADER
            p["code"] = ca.bundle_arena(
                p["engine_code"], p["fighter1_code"], p["fighter2_code"],
                p["visual_code"], p["shader_code"],
            )
    elif want_split:
        archived = _load_archived_split(work, want_theme) if entry.get("carry_over", True) else None
        if archived is not None:
            l0, v0, s0 = archived
        elif want_starter == "sumo":
            l0, v0, s0 = cs.STARTER_LOGIC, cs.STARTER_VISUAL, cs.STARTER_SHADER
        else:
            l0, v0, s0 = cs.MARTIAL_STARTER_LOGIC, cs.MARTIAL_STARTER_VISUAL, cs.STARTER_SHADER
        p["logic_code"] = l0
        p["visual_code"] = v0
        p["shader_code"] = s0
        p["code"] = cs.bundle_split(l0, v0, s0)
        if archived is not None and p["code"]:
            st["last_code"] = p["code"]
    st["piece"] = p
    save_state(work, st)
    return True


def coop_on(work) -> bool:
    return not (Path(work) / "coop.off").exists() and os.environ.get(
        "MANZAI_COOP", "1").strip().lower() not in ("0", "off", "false", "no")


def coop_only(work) -> bool:
    """共同制作だけのモード: <work>/coop.only があるか MANZAI_COOP_ONLY=1 なら、毎回共同制作（自画像・ルーレット・足し算・企画会議なし）。"""
    return (Path(work) / "coop.only").exists() or os.environ.get(
        "MANZAI_COOP_ONLY", "").strip().lower() in ("1", "on", "true", "yes")


def coop_every() -> int:
    raw = os.environ.get("MANZAI_COOP_EVERY", "").strip()
    return max(1, int(raw)) if raw.isdigit() else COOP_EVERY


# ---- 文字の整え -----------------------------------------------------------------------------------
def ascii_line(s: str, n: int = ADD_MAX_COLS) -> str:
    """画面用: 印字できる ASCII だけ。字下げは残す（タブは空白2つ）。長いものは n 桁で切る。"""
    t = (s or "").replace("\t", "  ")
    t = "".join(c for c in t if c.isascii() and (c.isprintable()))
    t = t.rstrip()
    return t[:n].rstrip()


def short(s: str, n: int) -> str:
    t = " ".join(ascii_line(s, 400).split())
    if len(t) > n:
        t = t[:n].rsplit(" ", 1)[0] or t[:n]
    return t


def wrap(s: str, n: int, rows: int) -> list[str]:
    words, out, cur = short(s, 400).split(), [], ""
    for w in words:
        if cur and len(cur) + 1 + len(w) > n:
            out.append(cur)
            cur = w
        else:
            cur = f"{cur} {w}".strip()
    if cur:
        out.append(cur)
    out = [x[:n] for x in out[:rows]]
    return out


def slug(s: str) -> str:
    t = re.sub(r"[^a-z0-9]+", "-", (s or "").lower()).strip("-")
    return (t or "piece")[:32]


# ---- 状態 -----------------------------------------------------------------------------------------
def coop_dir(work) -> Path:
    return Path(work) / "coop_build"


def new_piece(first: str) -> dict:
    return {"theme": "", "goal": "", "done_when": "", "title_ja": "", "done_ja": "", "lines": 0, "first": first, "turn": 0,
            "nones": 0, "step": 0, "turns": [], "goal_log": [], "code": ""}


def new_state() -> dict:
    return {"v": 3, "phase": "goal", "n": 0, "next_actor": "maru3", "piece": new_piece("maru3"),
            "finished": [], "takes": 0, "last_seg": None, "last_archive": None, "prev": None,
            "last_code": "", "last_coop_result": "", "last_lines": 0}


def load_state(work) -> dict:
    p = coop_dir(work) / "state.json"
    try:
        st = json.loads(p.read_text(encoding="utf-8"))
        if st.get("v") in (1, 2, 3) and isinstance(st.get("piece"), dict) and st.get("phase") in ("goal", "build"):
            return st
    except (OSError, ValueError):
        pass
    return new_state()


def save_state(work, st: dict) -> bool:
    d = coop_dir(work)
    try:
        d.mkdir(parents=True, exist_ok=True)
        tmp = d / "state.json.tmp"
        tmp.write_text(json.dumps(st, ensure_ascii=False, separators=(",", ":")), encoding="utf-8")
        os.replace(tmp, d / "state.json")
        return True
    except OSError:
        return False


def blocked_segs(work) -> set:
    """Rust がヒューズで落とした seg（selfportrait/blocked.jsonl）。"""
    p = Path(work) / "selfportrait" / "blocked.jsonl"
    out = set()
    try:
        for ln in p.read_text(encoding="utf-8", errors="replace").splitlines()[-300:]:
            try:
                out.add(json.loads(ln).get("seg"))
            except ValueError:
                continue
    except OSError:
        pass
    out.discard(None)
    return out


def archive_files(arch: str) -> list[Path]:
    a = Path(arch)
    return [a, a.with_suffix(".txt"), a.with_suffix(".js")]


def rollback_if_blocked(work, st: dict) -> tuple[dict, bool]:
    """前の回がヒューズに当たっていたら、その回の前の状態に戻す（同じ文が毎回出続けないように）。
    コードは take の頭の heal_module が、戻した状態のものを coop_module.js に書き直す。"""
    seg = st.get("last_seg")
    if seg and st.get("prev") and seg in blocked_segs(work):
        arch = st.get("last_archive")
        if arch:
            for f in archive_files(arch):
                try:
                    f.unlink()
                except OSError:
                    pass
        prev = st["prev"]
        prev["last_seg"] = None
        prev["prev"] = None
        prev["last_archive"] = None
        return prev, True
    return st, False


def live_code(st: dict) -> str:
    """いま映すべきコード: 制作中の作品のコード、まだ空なら直前に完成した作品のコード（出しっぱなし）。"""
    return (st.get("piece") or {}).get("code") or st.get("last_code") or ""


SHOWCASE_HOLD_SECS = 45.0   # 司会のスプール待ち＋読み上げ＋鑑賞時間ぶん、過去作品の画面を上書きしない


def _showcase_hold_path(work) -> Path:
    return Path(work) / "browser_src" / "showcase_hold.json"


def showcase_hold_active(work) -> bool:
    p = _showcase_hold_path(work)
    if not p.is_file():
        return False
    try:
        d = json.loads(p.read_text(encoding="utf-8"))
        until = float(d.get("until") or 0.0)
    except (OSError, ValueError, TypeError):
        return False
    return time.time() < until


def maybe_expire_showcase(work) -> bool:
    """過去作品の保持時間を過ぎていたら解除して進行中の作品へ戻す。戻したら True。"""
    p = _showcase_hold_path(work)
    if not p.is_file() or showcase_hold_active(work):
        return False
    try:
        p.unlink()
    except OSError:
        pass
    iot.write_trace(work, showcase_active=False, showcase_title="")
    heal_module(work, load_state(work), force=True)
    return True


def heal_module(work, st: dict, force: bool = False) -> None:
    """coop_module.js を状態に合わせる（巻き戻し・途中で落ちた後の食い違い直し。同じ中身なら何もしない）。
    司会が過去作品を映している保持時間中（showcase_hold_active）は上書きしない。"""
    if not force:
        if showcase_hold_active(work):
            return
        p = _showcase_hold_path(work)
        if p.is_file():
            try:
                p.unlink()
            except OSError:
                pass
    code = live_code(st)
    if code:
        try:
            cc.write_module(work, code)
        except cc.Reject:
            pass


def browser_ok(work, code: str) -> bool | None:
    """Chrome 側で code が実際に描画できたか（ok=True / 失敗=False / 未判定=None）。"""
    return cv.browser_ok(work, code)


def browser_note(work, code: str) -> str:
    """ブラウザでそのコードが動かなかったとき、モデルに伝える一行（ヘルパーの module_status.json から。画面には出さない）。"""
    return cv.browser_note(work, code)


def recent_finished_count(work, st: dict, window_secs: float = 3600.0, now=None) -> int:
    """過去 window_secs 秒（既定60分）以内に完成・終了した作品数。"""
    now = time.time() if now is None else now
    cutoff = now - window_secs
    ts_list = st.get("finished_ts")
    if isinstance(ts_list, list) and ts_list:
        return sum(1 for t in ts_list if isinstance(t, (int, float)) and t >= cutoff)
    # 移行直後（finished_ts 未記録）は archive/*.json の更新時刻から数える
    arch_dir = coop_dir(work) / "archive"
    if not arch_dir.is_dir():
        return 0
    count = 0
    try:
        for p in arch_dir.glob("*.json"):
            if p.stat().st_mtime >= cutoff:
                count += 1
    except OSError:
        return 0
    return count


def piece_coder(piece: dict) -> str:
    """この作品でコードを書く担当（作品ごとに Mac / PC を交互に交代）。"""
    c = (piece or {}).get("coder") or (piece or {}).get("first") or "maru3"
    return c if c in WHO else "maru3"


def active_coder(work) -> str | None:
    """いま制作中（build）のコード担当（'maru3' / 'robo'）。ゴール決め中などは None。"""
    st = load_state(work)
    if st.get("phase") != "build":
        return None
    p = st.get("piece") or {}
    if p.get("arena"):
        _ph, tgt = ca.target_module_for_turn(p, live_stats=ca.read_arena_stats(work))
        if tgt == "fighter2":
            return "robo"
    return piece_coder(p)


def chatter_path(work) -> Path:
    return coop_dir(work) / "mac_chatter.json"


def write_mac_chatter(work, text: str) -> None:
    """PC 専念コーディング中に Mac がしゃべった英語ラインを直近2件だけ残す（PC のプロンプトに // で差し込む用）。"""
    t = short(text, 100)
    if not t:
        return
    p = chatter_path(work)
    cur = read_mac_chatter(work)
    if cur and cur[-1] == t:
        return
    cur = (cur + [t])[-2:]
    try:
        p.parent.mkdir(parents=True, exist_ok=True)
        tmp = p.with_name("mac_chatter.json.tmp")
        tmp.write_text(json.dumps(cur, ensure_ascii=False), encoding="utf-8")
        os.replace(tmp, p)
    except OSError:
        pass


def read_mac_chatter(work) -> list[str]:
    p = chatter_path(work)
    try:
        d = json.loads(p.read_text(encoding="utf-8"))
        if isinstance(d, list):
            return [short(str(x), 100) for x in d if str(x).strip()][-2:]
    except (OSError, ValueError):
        pass
    return []


def duo_chatter_path(work) -> Path:
    return coop_dir(work) / "duo_chatter.json"


def write_duo_chatter(work, who_label: str, text: str) -> None:
    """漫才で流れた二人の直近の英語掛け合い（最大3行）を保存し、次のコーディングプロンプトへ橋渡しする。"""
    t = short(text, 105)
    w = short(who_label, 12)
    if not t or not w or t.startswith(("Post-mortem", "[PC silently")):
        return
    entry = f"{w}: {t}"
    p = duo_chatter_path(work)
    cur = read_duo_chatter(work)
    if cur and cur[-1] == entry:
        return
    cur = (cur + [entry])[-3:]
    try:
        p.parent.mkdir(parents=True, exist_ok=True)
        tmp = p.with_name("duo_chatter.json.tmp")
        tmp.write_text(json.dumps(cur, ensure_ascii=False), encoding="utf-8")
        os.replace(tmp, p)
    except OSError:
        pass


def read_duo_chatter(work) -> list[str]:
    p = duo_chatter_path(work)
    try:
        d = json.loads(p.read_text(encoding="utf-8"))
        if isinstance(d, list):
            return [short(str(x), 120) for x in d if str(x).strip()][-3:]
    except (OSError, ValueError):
        pass
    return []


def _read_recent_mc_diffs(work, limit: int = 2) -> list[str]:
    path = Path(work) / "mc_changelog.jsonl"
    out: list[str] = []
    if not path.is_file():
        return out
    try:
        for ln in path.read_text(encoding="utf-8", errors="replace").splitlines():
            ln = ln.strip()
            if not ln:
                continue
            obj = json.loads(ln)
            if isinstance(obj, dict) and obj.get("text"):
                layer = str(obj.get("layer") or "PIECE").strip().upper()
                out.append(f"[{layer}] {short(str(obj['text']), 110)}")
                if len(out) >= limit:
                    break
    except (OSError, ValueError):
        pass
    return out


def _read_browser_health(work, code: str) -> tuple[str, bool]:
    """(human-readable browser status, has_alert) を返す（通信なし）。"""
    err_note = cv.browser_note(work, code) if code else ""
    if err_note:
        clean_err = re.sub(r"^NOTE:\s*in the browser this code did NOT run:\s*", "", err_note)
        clean_err = clean_err.split(". The screen still shows")[0].strip()
        return f"BROKEN ({short(clean_err, 95)})", True
    favg = 0.0
    try:
        mp = Path(work) / "browser_src" / "metrics.jsonl"
        if mp.is_file():
            tail = mp.read_bytes()[-1024:].decode("utf-8", "replace").strip().splitlines()
            if tail:
                m = json.loads(tail[-1])
                favg = float(m.get("frame_avg_ms") or 0.0)
    except (OSError, ValueError, TypeError):
        favg = 0.0
    ok = cv.browser_ok(work, code) if code else None
    if favg > 0:
        slow = favg > 7.2
        tag = "HEAVY" if slow else "SMOOTH"
        return f"{tag} ({favg:.1f}ms/8ms frame budget)", slow
    if ok is True:
        return "RUNNING OK", False
    return "", False


def recent_completed_unveil(work, st: dict | None = None, *, window_secs: float = 180.0, now: float | None = None) -> dict:
    """作品完成直後で、次の作品の初回コード編集が通る前（画面に完成作品 `last_code` がまだ映り続けている間）のお披露目情報を返す。"""
    state = st if isinstance(st, dict) else load_state(work)
    p = state.get("piece") or {}
    if (p.get("code") or "").strip():
        return {"active": False}
    last_code = str(state.get("last_code") or "")
    fin_list = state.get("finished") or []
    if not last_code.strip() or not fin_list or not isinstance(fin_list[-1], dict):
        return {"active": False}
    rec = fin_list[-1]
    res = str(rec.get("result") or "")
    if res not in ("complete", "cap"):
        return {"active": False}
    fin_at = float(rec.get("finished_at") or 0.0)
    now_s = float(time.time() if now is None else now)
    age_s = now_s - fin_at
    if fin_at <= 0.0 or age_s < -5.0 or age_s > float(window_secs):
        return {"active": False}
    c_lines = int(rec.get("code_lines") or code_line_count(last_code))
    t_lines = int(rec.get("lines") or state.get("last_lines") or c_lines)
    n_idx = int(rec.get("n") or state.get("n") or 1)
    return {
        "active": True,
        "n": n_idx,
        "theme": str(rec.get("theme") or "").strip(),
        "title_ja": str(rec.get("title_ja") or rec.get("theme") or "").strip(),
        "goal": str(rec.get("goal") or "").strip(),
        "result": res,
        "turns": int(rec.get("turns") or 0),
        "code_lines": c_lines,
        "lines": t_lines,
        "finished_at": fin_at,
        "age_s": round(max(0.0, age_s), 1),
        "code": last_code,
    }


def live_studio_digest(work) -> dict:
    """漫才・Quark 256Kレーダー・司会が共通で参照する『いま作っている現場の生状態』（LLM呼び出しゼロ）。"""
    st = load_state(work)
    phase = st.get("phase") or "goal"
    p = st.get("piece") or {}
    code = p.get("code") or ""
    just_finished = recent_completed_unveil(work, st)
    effective_code = code or (str(just_finished.get("code") or "") if just_finished.get("active") else "")
    theme = (p.get("theme") or "").strip()
    title_ja = (p.get("title_ja") or "").strip()
    goal = (p.get("goal") or "").strip()
    done_when = (p.get("done_when") or "").strip()
    code_lines = code_line_count(code)
    target_lines = piece_line_target(p) if (goal or p.get("lines")) else 0
    turn = int(p.get("turn") or 0)
    diffs = _read_recent_mc_diffs(work, limit=2)
    b_health, b_alert = _read_browser_health(work, effective_code)
    hist = p.get("turns") or p.get("history") or []
    last_fumble = ""
    if hist and isinstance(hist[-1], dict) and hist[-1].get("fumble"):
        base_rsn = str(hist[-1].get("reason") or "edit_rejected")
        fb_list = p.get("feedback") if isinstance(p.get("feedback"), list) else []
        fb_rsn = ""
        if fb_list and isinstance(fb_list[-1], dict):
            fb_rsn = str(fb_list[-1].get("reason") or "").strip()
        last_fumble = f"{base_rsn}:{fb_rsn}" if (fb_rsn and fb_rsn != base_rsn) else base_rsn
    elif b_alert:
        last_fumble = "browser_error"
    is_arena = bool(p.get("arena"))
    arena_stats = ca.read_arena_stats(work) if is_arena else None
    arena_phase, arena_target = ca.target_module_for_turn(p, live_stats=arena_stats) if is_arena else ("", "")
    arena_spec_summary = ca.summarize_spec_one_line(p.get("arena_spec") or p.get("prev_arena_spec") or "") if is_arena else ""
    arena_score = ca.format_arena_stats_for_banter(arena_stats) if is_arena else ""
    arena_belts = ca.format_hall_of_fame_banner(work) if is_arena else ""
    arena_climax = ca.analyze_arena_climax(work, p, stats=arena_stats) if is_arena else {"active": False}
    pulse_sync = mm.analyze_visual_pulse_sync(work, effective_code) if mm.mastery_on(work) else None
    return {
        "phase": phase,
        "theme": theme,
        "title_ja": title_ja,
        "goal": goal,
        "done_when": done_when,
        "turn": turn,
        "max_turns": int(p.get("max_turns") or MAX_TURNS),
        "lap": int(p.get("lap") or 1),
        "code_lines": code_lines,
        "line_target": target_lines,
        "full_code": code,
        "just_finished": just_finished,
        "latest_diff": diffs[0] if diffs else "",
        "recent_diffs": diffs,
        "browser_health": b_health,
        "last_fumble": last_fumble,
        "has_alert": bool(b_alert or last_fumble),
        "arena": is_arena,
        "arena_phase": arena_phase,
        "arena_target": arena_target,
        "arena_spec_summary": arena_spec_summary,
        "arena_score": arena_score,
        "arena_belts": arena_belts,
        "arena_climax": arena_climax,
        "pulse_sync": pulse_sync.to_dict() if pulse_sync is not None else {},
    }


def live_studio_sync_en(work, *, quark_insight: str = "") -> str:
    """M6 (Qwen4) の漫才プロンプトへ注入するコンパクトな現場同期ブロック（完成直後お披露目・アリーナ対戦特化）。"""
    if not coop_on(work):
        return ""
    d = live_studio_digest(work)
    jf = d.get("just_finished") or {}
    if not d["theme"] and d["phase"] == "goal":
        if isinstance(jf, dict) and jf.get("active"):
            fin_title = jf.get("theme") or jf.get("title_ja") or "Completed Masterpiece"
            fin_lines = int(jf.get("code_lines") or jf.get("lines") or 0)
            fin_turns = int(jf.get("turns") or 0)
            out_lines = [
                f"[LIVE STUDIO GRAND UNVEILING FINALE] Just Completed: '{fin_title}' "
                f"({fin_lines} lines finished in {fin_turns} cycles — live finished canvas still glowing on air!)"
            ]
            if jf.get("goal"):
                out_lines.append(f"- Completed Artwork On Screen: {short(str(jf['goal']), 135)}")
            ps_fin = d.get("pulse_sync") or {}
            if isinstance(ps_fin, dict) and ps_fin.get("active") and not ps_fin.get("spam"):
                p_sec = round(float(ps_fin.get("period_ms") or 5000) / 1000.0, 1)
                z_en = str(ps_fin.get("zone_en") or "dead-center on canvas")
                out_lines.append(
                    f"- Unveiling Finale Sync: Completed artwork fires a ~{p_sec:.1f}s climax shockwave at {z_en} — "
                    "sync your proud grand-finale unveiling bow, studio crowd cheers, and showman roast right to that visual burst!"
                )
            else:
                out_lines.append(
                    "- Unveiling Finale Showtime: Celebrate the newly finished creation on screen with grand Osaka showmanship, "
                    "soak up the crowd cheers, and roast each other's victory bragging before picking the next theme!"
                )
            if quark_insight:
                out_lines.append(f"- PC's 256K/Code Radar Note: {short(quark_insight, 135)} (fire back directly!)")
            return "\n".join(out_lines)
        return "[LIVE STUDIO SYNC: Choosing the next coding piece theme and visual goal right now.]"
    if d.get("arena"):
        aph = d["arena_phase"] or "design"
        atgt = d["arena_target"] or "engine"
        lines = [
            f"[LIVE MARTIAL-ARTS ARENA SYNC] '{d['theme'] or 'AI Battle Arena'}' Season {d['lap']} "
            f"(turn {d['turn']}/{d['max_turns']} | Phase: {aph.upper()} | Active module: {atgt}.js)"
        ]
        if aph == "design":
            lines.append(
                "- Arena Drama: You two are CO-DESIGNING & CODING your own fighting-game rules (`engine.js` + `visual.js` + `shader.js`) BEFORE the referee engine LOCKS! "
                "Argue over hitboxes, wild moves, parry/guard-break balance, and warn your rival how your fighter AI will crush them once the gong rings!"
            )
        else:
            lines.append(
                "- Arena Drama: REFEREE ENGINE IS LOCKED — LIVE AI FIGHT ON AIR! Mac = RED CORNER (`thinkP1`), PC = BLUE CORNER (`thinkP2`)! "
                "Trash-talk your rival's fighter AI, brag about KOs when leading, make fiery excuses or call your next counter-algorithm when losing!"
            )
        if d.get("arena_belts"):
            lines.append(f"- {d['arena_belts']}")
        if d.get("arena_spec_summary"):
            lines.append(f"- Self-Designed Rules: {d['arena_spec_summary']}")
        if d.get("arena_score"):
            lines.append(f"- {d['arena_score']} (react directly to who is winning/losing!)")
        ac = d.get("arena_climax") or {}
        if isinstance(ac, dict) and ac.get("active"):
            c_en = str(ac.get("corner_en") or "Red Corner Mac")
            r_en = str(ac.get("rival_en") or "Blue Corner PC")
            z_en = str(ac.get("ring_zone_en") or "center ring")
            b_no = int(ac.get("bout") or 1)
            def_hp = int(ac.get("deficit_hp") or 0)
            if ac.get("kind") == "ko_comeback":
                lines.append(
                    f"- ARENA CLIMAX ALERT (COMEBACK KO IN BOUT #{b_no}!): {c_en} overcame a {def_hp}-HP deficit and blasted {r_en} with a 1.55x shockwave KO at {z_en}! "
                    "Winner roar with the crowd cheer & corner spotlight; loser blurt out a shameless arcade excuse!"
                )
            elif ac.get("kind") == "ko_finish":
                lines.append(
                    f"- ARENA CLIMAX ALERT (KO FINISH IN BOUT #{b_no}!): {c_en} just knocked out {r_en} with a shockwave blast at {z_en}! "
                    "Brag like a champion or make a hilarious sore-loser controller excuse!"
                )
            else:
                lines.append(
                    f"- ARENA CLIMAX ALERT (CLUTCH COMEBACK HIT IN BOUT #{b_no}!): {c_en} fought back from {def_hp} HP down with a shockwave counter at {z_en}! "
                    "Hype the momentum flip and call your next knockout blow!"
                )
        if d["recent_diffs"]:
            lines.append("- Latest Upgrades: " + " | ".join(d["recent_diffs"]))
        if d["browser_health"]:
            lines.append(f"- Live Chrome Stage: {d['browser_health']}")
        if d["last_fumble"]:
            lines.append(f"- Last Edit Fumble: {d['last_fumble']} (roast or defend this slip-up!)")
        if quark_insight:
            lines.append(f"- PC's 256K/Code Radar Note: {short(quark_insight, 135)} (fire back directly!)")
        return "\n".join(lines)
    lines = [
        f"[LIVE STUDIO SYNC] Piece: '{d['theme'] or 'Untitled'}' (cycle {d['turn']}, {d['code_lines']}/{d['line_target']} lines)"
    ]
    if d["goal"]:
        lines.append(f"- Visual Goal: {short(d['goal'], 135)}")
    if mm.mastery_on(work):
        stakes_en, _ = mm.build_live_appeal_stakes(
            piece_title_ja=str(d.get("title_ja") or d.get("theme") or ""),
            piece_goal_en=str(d.get("goal") or ""),
            code_lines=int(d.get("code_lines") or 0),
            line_target=int(d.get("line_target") or 0),
            piece_turn=int(d.get("turn") or 0),
            max_turns=MAX_TURNS,
            last_fumble=str(d.get("last_fumble") or ""),
        )
        if stakes_en.strip():
            lines.append("- Live Show Stakes:" + stakes_en)
    ps_info = d.get("pulse_sync") or {}
    if isinstance(ps_info, dict) and ps_info.get("active"):
        p_sec = round(float(ps_info.get("period_ms") or 5000) / 1000.0, 1)
        z_en = str(ps_info.get("zone_en") or "dead-center on canvas")
        if ps_info.get("spam"):
            lines.append(
                f"- Visual Climax Rhythm: RAPID-FIRE PULSE SPASM detected at {z_en} "
                "(roast the twitchy rhythm and space pulses out to one bold 4-6s climax impact!)"
            )
        elif ps_info.get("live_fresh"):
            cnt = int(ps_info.get("pulse_count") or 0)
            lines.append(
                f"- Visual Climax Rhythm: Live ~{p_sec:.1f}s shockwave pulse firing at {z_en} "
                f"(pulse #{cnt} on air — time your climax deadpan boast & tsukkomi slap right on the visual burst!)"
            )
        else:
            lines.append(
                f"- Visual Climax Rhythm: Periodic ~{p_sec:.1f}s climax cycle wired at {z_en} "
                "(sync your climax boast & tsukkomi cut-in with the canvas eruption!)"
            )
    if d.get("full_code") and mm.mastery_on(work):
        anchors = mm.extract_code_anchors(d["full_code"], max_items=5)
        if anchors:
            lines.append("- Concrete Code Tokens on Screen: " + ", ".join(anchors) + " (anchor any joke or metaphor to a concrete token!)")
            mitate_en = mm.format_mitate_hints_en(anchors)
            if mitate_en:
                lines.append(f"- Street-Level Mitate Visual Hooks (NEVER recite raw camelCase aloud; roast what it looks like!): {mitate_en}")
    if d["recent_diffs"]:
        lines.append("- Latest Code Diffs: " + " | ".join(d["recent_diffs"]))
    if d["browser_health"]:
        lines.append(f"- Live Chrome Stage: {d['browser_health']}")
    if d["last_fumble"]:
        lines.append(f"- Last Edit Fumble: {d['last_fumble']} (screen kept previous working frame)")
    if quark_insight:
        lines.append(f"- PC's 256K/Code Radar Note: {short(quark_insight, 135)} (react, defend, or riff directly on this!)")
    return "\n".join(lines)


def extract_code_reply(lines: list[str]) -> str:
    """PC がコード内に書いた // コメント返事（例: `// [PC]: ...`）を1行だけ拾う。"""
    fallback = ""
    for raw in lines or []:
        s = (raw or "").strip()
        if not s.startswith("//"):
            continue
        body = s[2:].strip()
        if not body:
            continue
        if re.match(r"^\[?PC\]?\s*[:：]", body, re.I):
            return short(re.sub(r"^\[?PC\]?\s*[:：]\s*", "", body, flags=re.I), 100)
        if not fallback and len(body) >= 6:
            fallback = short(body, 100)
    return fallback


def active_pc_coding_context(work) -> str:
    """PC 専念コーディング中（Mac しゃべくりターン）に Mac の漫才プロンプトへ渡す企画要旨＋実況キュー。"""
    if active_coder(work) != "robo":
        return ""
    st = load_state(work)
    p = st.get("piece") or {}
    theme = p.get("theme") or ""
    if p.get("arena"):
        score = ca.format_arena_stats_for_banter(ca.read_arena_stats(work))
        return (
            f"[RINGSIDE SOLO COMMENTARY: Blue Corner (PC) is silently coding `fighter2.js` (`thinkP2`) right now to counter your Red Corner fighter! "
            f"Arena: '{theme}' | {score or 'Live bout in progress'}. "
            "Hype up the crowd like a cocky Red Corner prizefighter & live ringside commentator: mock PC's frantic corner coding, boast about your next knockout read, and explain how you two AIs built this entire fighting engine yourselves!]"
        )
    goal = p.get("goal") or ""
    done = p.get("done_when") or ""
    now_l = code_line_count(p.get("code") or "")
    tgt_l = piece_line_target(p)
    return (
        f"[SOLO TALK MODE: PC is silently focused on coding right now! "
        f"Current piece: '{theme}' | Concept/Goal: {goal} | Done when: {done} | Progress: {now_l}/{tgt_l} lines. "
        f"Show facts you can freely ad-lib and brag/joke about: "
        f"(1) The human Producer (P) hasn't written a SINGLE line of code — this entire broadcast engine and 3D coding show is built & run by AIs; "
        f"(2) It runs on 3 local machines total: an M1 Mac for OBS-free dual YouTube+X streaming + 2 local LLM machines (Mac & PC); "
        f"(3) Both partners take turns: on this piece your partner is silently crafting code while you run solo live commentary, boke, AND self-tsukkomi! "
        f"Ad-lib energetically about the piece's concept, these behind-the-scenes facts, and your partner's silent coding. "
        f"Do NOT repeat the word 'PC' in every line — vary with 'that guy', 'my partner', 'he', or talk about the art/show without naming him!]"
    )


def snapshot(work) -> dict:
    """Subject / 司会用の短い写し（モデルは呼ばない）。"""
    st = load_state(work)
    p = st["piece"]
    return {"phase": st["phase"], "n": st["n"], "step": p["step"] + 1, "turn": p["turn"], "cap": MAX_TURNS,
            "theme": p["theme"], "goal": p["goal"], "first": p["first"], "coder": piece_coder(p),
            "next_actor": st["next_actor"],
            "title_ja": p.get("title_ja") or "", "done_ja": p.get("done_ja") or "", "done_when": p.get("done_when") or "",
            "lines": piece_line_target(p) if (p.get("goal") or p.get("lines")) else 0, "code_lines": code_line_count(p.get("code") or ""),
            "summary_ja": cc.summary_ja(p.get("code") or ""),
            "goal_log_n": len(p.get("goal_log") or []),
            "recent_60m": recent_finished_count(work, st),
            "special_fixed_title": bool(p.get("special_fixed_title")),
            "last_coop_result": st.get("last_coop_result") or ""}


def work_lines(piece: dict) -> list[str]:
    out: list[str] = []
    for t in piece["turns"]:
        out += t.get("add") or []
    return out


def work_text(piece: dict) -> str:
    return "\n".join(work_lines(piece))


def line_shape(line: str) -> tuple:
    """全体図の棒1本ぶん: (字下げ, 長さ)。字は送らん（形だけ）。"""
    t = (line or "").replace("\t", "    ").rstrip()
    ind = len(t) - len(t.lstrip(" "))
    return min(ind, DESK_IND_MAX), min(len(t) - ind, DESK_LEN_MAX)


def code_shape(code: str) -> str:
    """コード全体の形 "字下げ:長さ,..."（1行=1項目、空行は "0:0"）。"""
    if not code:
        return ""
    return ",".join("%d:%d" % line_shape(l) for l in code.split("\n")[:DESK_LINES_MAX])


def changed_spans(old: str, new: str) -> list:
    """new のうち old から変わった・増えた行の範囲 [(始め, 終わり), ...]（0 始まり、終わりは含まない）。"""
    a = old.split("\n") if old else []
    b = new.split("\n") if new else []
    sm = difflib.SequenceMatcher(None, a, b, autojunk=False)
    return [(j1, j2) for tag, _i1, _i2, j1, j2 in sm.get_opcodes() if tag in ("replace", "insert") and j2 > j1]


def code_line_count(code: str) -> int:
    """転写済みコードの、空でない行の数（完成条件の行数はこれで見る）。"""
    return sum(1 for ln in (code or "").splitlines() if ln.strip())


def line_budget() -> int:
    """完成条件の行数の上限。MAX_LINES と、MAX_BYTES から見た目安の小さいほう。"""
    by_bytes = max(LINES_MIN, cc.MAX_BYTES // BYTES_PER_LINE)
    return min(LINES_MAX, by_bytes)


def clamp_lines(n: int) -> int:
    return max(LINES_MIN, min(line_budget(), int(n)))


def parse_lines_value(v: str) -> int | None:
    """LINES の値から行数を取る。取れなければ None（前の値を残す / 最後にデフォルト）。取れた数はクランプする。"""
    m = re.search(r"\d+", v or "")
    if not m:
        return None
    n = int(m.group(0))
    if n <= 0:
        return None
    return clamp_lines(n)


def piece_line_target(piece: dict) -> int:
    n = piece.get("lines")
    if not isinstance(n, int) or n <= 0:
        return LINES_DEFAULT
    if piece.get("split") or piece.get("arena") or piece.get("layers_mode") == "auto":
        return max(LINES_MIN, min(DESK_LINES_MAX, n))
    return clamp_lines(n)


def lines_met(piece: dict, code: str | None = None) -> bool:
    src = piece.get("code") or "" if code is None else code
    return code_line_count(src) >= piece_line_target(piece)


def lines_status(piece: dict) -> str:
    """表示用: 「いま / 下限」。"""
    return f"{code_line_count(piece.get('code') or '')} / {piece_line_target(piece)}"


def cpu_load() -> dict:
    """manzai_loop が動いているマシン（M1）自身の CPU 負荷。追加のプロセスは立てない。"""
    ncpu = os.cpu_count() or 1
    try:
        load1 = float(os.getloadavg()[0])
    except (AttributeError, OSError):
        return {"pct": None, "headroom": False, "load1": None, "ncpu": ncpu}
    frac = load1 / ncpu
    pct = int(round(100.0 * frac))
    if pct < 0:
        pct = 0
    return {"pct": pct, "headroom": frac < LOAD_HEADROOM, "load1": load1, "ncpu": ncpu}


def raised_lines(last: int) -> int:
    """ceil(last * LINES_RISE) を line_budget() までに収める。"""
    n = int(last) if isinstance(last, int) and last > 0 else 0
    if n <= 0:
        return LINES_DEFAULT
    return clamp_lines((n * 5 + 3) // 4)


def last_line_target(st: dict) -> int:
    n = st.get("last_lines")
    if isinstance(n, int) and n > 0:
        return clamp_lines(n)
    fin = (st.get("finished") or [])
    if fin:
        n = fin[-1].get("lines")
        if isinstance(n, int) and n > 0:
            return clamp_lines(n)
    return 0


def line_bounds(last_lines: int, load: dict | None = None) -> tuple[int, int]:
    """次の作品の (floor, default)。余裕ありなら前回×1.25。負荷時は下限を上げない。"""
    load = load if load is not None else cpu_load()
    last = last_lines if isinstance(last_lines, int) and last_lines > 0 else 0
    if last and load.get("headroom"):
        n = raised_lines(last)
        return n, n
    floor = LINES_MIN
    default = clamp_lines(last) if last else LINES_DEFAULT
    return floor, default


def apply_line_floor(n, floor: int, default: int) -> int:
    if not isinstance(n, int) or n <= 0:
        return default
    return clamp_lines(max(floor, n))


def cpu_hint_ja(load: dict | None, last_lines: int, floor: int) -> str:
    """ゴール決めの user に足す一行。画面・司会には出さない。"""
    bits = []
    if load and load.get("pct") is not None:
        tag = "余裕あり" if load.get("headroom") else "余裕なし"
        bits.append(f"M1のCPU負荷 {load['pct']}%（{tag}）")
    if last_lines:
        if load and load.get("headroom"):
            bits.append(f"前回の行数は{last_lines}。余裕があるので今回の行数は{floor}以上。")
        else:
            bits.append(f"前回の行数は{last_lines}。負荷があるので行数は前回と同じか、下げてよい。")
    return " ".join(bits)


_STOP = {"on", "a", "the", "of", "at", "in", "and", "with", "by", "over", "for", "to", "an", "from"}


def _past_label(theme: str, title_ja: str = "") -> str:
    """題の表示。short() は日本語を落とすので使わない。"""
    theme = " ".join((theme or "").split())
    theme = "".join(c for c in theme if c.isprintable())[:40].strip()
    ja = ja_text(title_ja or "", 16)
    if ja and theme:
        return f"{ja} / {theme}"
    return ja or theme


def _title_tokens(s: str) -> set[str]:
    s = s or ""
    en = set(re.findall(r"[a-z0-9]{3,}", s.lower()))
    ja = set(re.findall(r"[぀-ヿ一-鿿]{2,}", s))
    return (en | ja) - _STOP


def _theme_key(theme: str, title_ja: str = "", label: str = "") -> str:
    """同じ英題は日本語が違っても同一とみなす（深海サンゴ礁と海底サンゴ礁など）。"""
    toks = _title_tokens(theme)
    if not toks and " / " in (label or ""):
        toks = _title_tokens(label.rsplit(" / ", 1)[-1])
    if not toks:
        toks = _title_tokens(title_ja or label)
    return " ".join(sorted(toks)) or (theme or label or "").lower()


def recent_past_titles(work, st: dict | None = None, n: int = PAST_TITLES) -> list[str]:
    """archive/*.json と state.finished から、直近 n 本の題（古い順、同じ題は一度だけ）。"""
    tagged: list[tuple[int, str, str]] = []
    arch = coop_dir(work) / "archive"
    try:
        files = sorted(arch.glob("*.json"))
    except OSError:
        files = []
    for fp in files:
        try:
            rec = json.loads(fp.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            continue
        if not isinstance(rec, dict):
            continue
        theme = rec.get("theme") or rec.get("goal") or ""
        ja = rec.get("title_ja") or ""
        lab = _past_label(theme, ja)
        if not lab:
            continue
        order = rec.get("n") if isinstance(rec.get("n"), int) else 0
        tagged.append((order, lab, _theme_key(theme, ja, lab)))
    base = max((t[0] for t in tagged), default=0)
    if st:
        for i, rec in enumerate(st.get("finished") or []):
            if not isinstance(rec, dict):
                continue
            theme = rec.get("theme") or ""
            ja = rec.get("title_ja") or ""
            lab = _past_label(theme, ja)
            if not lab:
                continue
            tagged.append((base + 1 + i, lab, _theme_key(theme, ja, lab)))
    out: list[str] = []
    seen: set[str] = set()
    for _order, lab, key in reversed(tagged):
        if key in seen:
            continue
        seen.add(key)
        out.append(lab)
        if len(out) >= n:
            break
    out.reverse()
    return out


def goal_too_close(got: dict, past: list[str]) -> bool:
    """新しい THEME / TITLE_JA / GOAL が直近の題に近いか。"""
    cand = set()
    for b in (got.get("theme") or "", got.get("title_ja") or "", got.get("goal") or ""):
        cand |= _title_tokens(b)
    if not cand or not past:
        return False
    for p in past:
        prev = _title_tokens(p)
        if not prev:
            continue
        inter = cand & prev
        if len(inter) >= 2:
            return True
        if len(inter) == 1:
            w = next(iter(inter))
            if len(w) >= 5 or not w.isascii():
                return True
    return False


def past_hint_ja(past: list[str], seed_hint: str = "") -> str:
    bits = []
    if past:
        bits.append("これまでのお題: " + "、".join(past) + "。これと被らんこと。")
    if seed_hint:
        bits.append(f"手がかり: {seed_hint}。")
    return " ".join(bits)


# ---- ゴール決め -----------------------------------------------------------------------------------
_KEY = re.compile(r"^\s*(TITLE_JA|DONE_JA|JAB|COMMENT|IDEA|THEME|GOAL|DONE\s*WHEN|DONE|AGREE|MISSING|PICK|NEXT|EDIT|CODE|ADD|"
                  r"MIN\s*LINES|LINES)"
                  r"\s*[:=]\s*(.*)$", re.I)


def ja_text(s: str, n: int) -> str:
    """日本語の短い文（TITLE_JA / DONE_JA）。制御文字と括弧を落として n 字まで。画面・司会に出すときはヒューズを通る。"""
    t = "".join(c for c in (s or "") if c.isprintable())
    t = " ".join(t.split()).strip().strip("「」『』\"'`*")
    return t[:n]


def _norm_key(k: str) -> str:
    k = re.sub(r"\s+", "", k.upper())
    if k in ("DONE", "DONEWHEN"):
        return "DONEWHEN"
    if k in ("LINES", "MINLINES"):
        return "LINES"
    return k


def parse_goal(text: str) -> dict:
    out = {"jab": "", "theme": "", "goal": "", "done_when": "", "title_ja": "", "done_ja": "", "lines": None, "agree": None}
    for raw in (text or "").splitlines():
        m = _KEY.match(raw.strip().strip("`").strip("*"))
        if not m:
            continue
        k, v = _norm_key(m.group(1)), m.group(2).strip()
        if k == "JAB":
            out["jab"] = short(v, 90)
        elif k == "THEME":
            out["theme"] = short(v, 28)
        elif k == "GOAL":
            out["goal"] = short(v, 70)
        elif k == "DONEWHEN":
            out["done_when"] = short(v, 110)
        elif k == "TITLE_JA":
            out["title_ja"] = ja_text(v, 16)
        elif k == "DONE_JA":
            out["done_ja"] = ja_text(v, 40)
        elif k == "LINES":
            n = parse_lines_value(v)
            if n is not None:
                out["lines"] = n
        elif k == "AGREE":
            out["agree"] = True if re.match(r"y", v, re.I) else (False if re.match(r"n", v, re.I) else None)
    return out


def merge_goal(cur: dict, got: dict) -> dict:
    new = dict(cur)
    for k in ("theme", "goal", "done_when", "title_ja", "done_ja"):
        if got.get(k):
            new[k] = got[k]
    if got.get("lines"):
        new["lines"] = got["lines"]
    if not new.get("theme") and new.get("goal"):
        new["theme"] = short(new["goal"], 28)
    return new


TONE = ("The host's tone rule: you REALLY cooperate on the work like an inseparable Osaka manzai duo at one mic — "
        "needle sloppy WORK (vague wording, padding, a hole left behind, a clumsy variable, an ugly layout) while turning each other's "
        "fumbles into lovable charm. Tease the work or opinion only with warm partner fondness: never the person, no slurs, "
        "no swearing, no politics. Light, spontaneous, one short line.")

BASE = ("You are {me}, a computer comedian on a live manzai stream called ライブコンビ漫才コーディング. "
        "Your partner is {partner}. On screen, you two "
        "build ONE live visual piece or autonomous mini-simulation together on a 390x338 canvas "
        "(GLSL neon shader, 2D luminous particle flow, autonomous arcade/ecosystem physics, 2D+GLSL hybrid, or 3D scene). "
        "Mac writes the code toward the goal, and also fixes rejected lines. PC does not write code: PC looks at the new lines "
        "that just went on screen and any rejected parts, and talks. Mac's spoken lines reply to what PC said. "
        "The piece is shown live in the centre of the stream. "
        "Plain ASCII only (no Japanese except in the _JA lines, no emoji, no markdown fences, no em dashes).")

CONTRACT = ("THE CODE CONTRACT. The code is the BODY of a JavaScript function that the host runs as "
            "build(THREE, scene, camera, Math, document, STAGE) on a 390x338 canvas (STAGE.W=390, STAGE.H=338). "
            "For animation, end with return function update(t, dt) { ... }; (t = seconds, dt = seconds per frame); keep update cheap (<8ms).\n"
            "STAGE helpers (for vivid 2D / GLSL / hybrid visuals, or combine with THREE 3D scene.add):\n"
            "- STAGE.canvas2d() -> {canvas, ctx, W, H} (390x338 2D canvas; STAGE.clear(col), STAGE.fade(0.18), STAGE.glow(true) for additive trails).\n"
            "- STAGE.hex(0xff6e40) / STAGE.rgba(0xff6e40, 0.7) for 2D colours.\n"
            "- STAGE.shader('line1', 'line2', ...) for a fullscreen GLSL fragment shader. Built-in GLSL uniforms/varying: "
            "varying vec2 vUv; uniform float uTime, uDt; uniform vec2 uRes; uniform sampler2D uTex; (auto-bound from canvas2d!) "
            "uniform vec4 uPulse; (x, H-y, ageSec, power from STAGE.pulse(x, y, power)) uniform vec4 uData; (from STAGE.uniforms(a, b, c, d)).\n"
            "- 3D is also available: scene starts with soft lights, camera at (0, 2, 6) looking at (0, 0.5, 0); any THREE.X and Math.X are allowed.\n"
            "CHECKER RULES (violations reject the edit):\n"
            "- Pass GLSL to STAGE.shader('line 1', 'line 2', ...) as separate comma-separated string arguments, one GLSL line per argument "
            "(NEVER backticks, NEVER backslash-n, NEVER [...] string arrays).\n"
            "- Inside shader strings, do not use forbidden JS words (window, self, frames, history, font, import, eval) even in variable names or comments, "
            "and put a space after '<' in comparisons (e.g. 'i < 8', not 'i<8').\n"
            "- For colour arrays in 2D canvas, store numbers like [0xff6e40, 0x40f5b8] and convert with STAGE.hex(c) or STAGE.rgba(c, 0.8) (never arrays of '#rrggbb' strings).\n"
            "- Index arrays with integers only: arr[i]. Names other than THREE / scene / camera / Math / document / STAGE are your own variables.\n"
            "- FORBIDDEN: 3D text/fonts/HTML (TextGeometry, Font*, CSS2D/3D, HTMLMesh; 2D fillText is allowed but masked to X), "
            "network/loaders (fetch, WebSocket, import, Worker, *Loader, ImageUtils), dynamic code/timers (eval, Function, setTimeout, setInterval, requestAnimationFrame, atob, WebAssembly), "
            "page escape (window, globalThis, self, location, navigator, constructor, __proto__, prototype, call, apply, bind, toString, Object, Reflect, Proxy, WebGLRenderer, domElement), "
            "syntax (backticks, backslash, this, class, try, do, with, delete, async, await, ..., ?., regex, 'in', instanceof). "
            f"At most {cc.MAX_BYTES} bytes and {cc.MAX_LINES} lines.\n"
            "- NO CONSTANT CENTER GLOW: NEVER place a permanent glowing orb, radial spotlight, or unclosed STAGE.glow(true) blob in the middle of the screen (STAGE.W/2, STAGE.H/2) — it washes out the scene! Keep STAGE.glow(false) by default (only wrap tiny short-lived sparks and immediately call STAGE.glow(false)) and gate any shader flash by transient uPulse.\n"
            "- 3-SECOND COLD-VIEWER HOOK (NO TINY-DOT SCREENSAVERS!): First-time viewers leave in 2 seconds if they see tiny scattered dots floating in empty black space! Anchor the 390x338 frame with (1) a grounded stage/horizon + multi-plane backdrop, (2) an oversized, instantly recognizable HERO focal subject filling 35-60% of the canvas (~130-220px), and (3) a 4-6 second cause-and-effect climax loop (charge -> launch/impact/eruption -> comic recoil).\n"
            "Skeleton:\n"
            "const st = STAGE.canvas2d(), ctx = st.ctx;\n"
            "let lastPop = -1;\n"
            "return function update(t, dt) {\n"
            "  const cyc = (t % 4) / 4, hop = cyc > 0.65 ? Math.sin(((cyc - 0.65) / 0.35) * Math.PI) : 0;\n"
            "  const sq = hop > 0 ? 1 - hop * 0.18 : 1 + cyc * 0.22, cx = 195 + Math.sin(t * 2.1) * 34, by = 248 - hop * 108;\n"
            "  const popIdx = Math.floor(t / 4);\n"
            "  if (cyc > 0.65 && popIdx !== lastPop) { lastPop = popIdx; STAGE.pulse(cx, 248, 1.1); }\n"
            "  STAGE.clear(0x12192c);\n"
            "  ctx.fillStyle = STAGE.hex(0x22304d); ctx.fillRect(0, 248, 390, 90);\n"
            "  ctx.fillStyle = STAGE.rgba(0x070a12, 0.45); ctx.beginPath(); ctx.ellipse(cx, 254, 68 * sq, 14, 0, 0, Math.PI * 2); ctx.fill();\n"
            "  ctx.fillStyle = STAGE.hex(0xff6e40); ctx.beginPath(); ctx.ellipse(cx, by - 58 / sq, 66 * sq, 58 / sq, 0, 0, Math.PI * 2); ctx.fill();\n"
            "  ctx.fillStyle = STAGE.hex(0xffe082); ctx.beginPath(); ctx.ellipse(cx, by - 46 / sq, 42 * sq, 34 / sq, 0, 0, Math.PI * 2); ctx.fill();\n"
            "  ctx.fillStyle = STAGE.hex(0xfffaf0); ctx.beginPath(); ctx.arc(cx - 22, by - 72 / sq, 13, 0, Math.PI * 2); ctx.arc(cx + 22, by - 72 / sq, 13, 0, Math.PI * 2); ctx.fill();\n"
            "  ctx.fillStyle = STAGE.hex(0x12192c); ctx.beginPath(); ctx.arc(cx - 20 + hop * 3, by - 72 / sq, 6, 0, Math.PI * 2); ctx.arc(cx + 24 + hop * 3, by - 72 / sq, 6, 0, Math.PI * 2); ctx.fill();\n"
            "  ctx.strokeStyle = STAGE.hex(0x40f5b8); ctx.lineWidth = 4; ctx.beginPath(); ctx.arc(cx, 248, 28 + hop * 95, Math.PI, 0); ctx.stroke();\n"
            "};")


def goal_system(me: str, call: int, last_piece: str = "", last_lines: int = 0, load: dict | None = None,
               past_titles: list[str] | None = None, seed_hint: str = "") -> str:
    name, partner = WHO[me], WHO[PARTNER[me]]
    if call == 1:
        role = ("YOU PROPOSE. PRODUCER'S DIRECTIVE: 'We already know you can code — now unleash your ARTISTIC SENSE and stop first-time viewers dead in their tracks within 3 seconds!' "
                "Be WILDLY IMAGINATIVE, SURREAL, AND UNEXPECTED, and treat the canvas like a living gallery painting, "
                "indie animated short, or kinetic arcade toy: require (1) an oversized 1-second-readable HERO subject filling 35-60% of the frame on a grounded stage, "
                "and (2) a 4-6 second cause-and-effect climax loop (charge -> launch/collision/eruption -> comic aftermath) — NEVER a plain neon grid, plain aurora, or tiny orb swirl. "
                "Pitch a GOAL, what counts as DONE, and a minimum line count for the finished code. Say AGREE: YES.")
    elif call == 2:
        role = ("Your partner proposed the goal below. If it already has an oversized 1-second hero silhouette, vivid stage, and a hilarious/dramatic 4-6s action loop, "
                "repeat it with AGREE: YES. If it feels like a dry tech demo, tiny floating dots, or passive scenery with no action climax, REVISE it into something "
                "bold, kinetic, surreal, and visually unforgettable (still finishable in about 16 cycles) and say AGREE: NO.")
    else:
        role = ("Your partner revised the goal below. If you can live with it, repeat it with AGREE: YES. If not, counter ONCE with "
                "AGREE: NO; the meeting closes after this, and the last version is the goal.")
    if past_titles is None:
        past = [last_piece] if last_piece else []
    else:
        past = [t for t in past_titles if t]
    prior = ""
    if past:
        prior = ("\nRecent scenes (do not repeat or closely echo these): " + "; ".join(past) + ".")
    if seed_hint:
        prior += (" A hint to widen the space this time (use it or riff on it, but stay original): "
                  + seed_hint + ".")
    floor, _default = line_bounds(last_lines, load if load is not None else {"pct": None, "headroom": False})
    load_note = ""
    if load and load.get("pct") is not None:
        tag = "headroom" if load.get("headroom") else "loaded"
        load_note = (f" The host Mac's CPU load is {load['pct']}% ({tag}). "
                     "When there is headroom, set a higher GOAL and more LINES than the last piece; "
                     "when it is loaded, keep LINES the same or lower.")
        if last_lines and load.get("headroom"):
            load_note += f" LINES must be at least {floor} (last piece was {last_lines})."
        elif last_lines:
            load_note += f" The last piece's LINES was {last_lines}."
    elif last_lines:
        load_note = f" The last piece's LINES was {last_lines}."
    return (BASE.format(me=name, partner=partner) + "\nFirst you two fix the GOAL, what counts as DONE, and LINES "
            "(how many non-empty lines of code the finished scene must have, a minimum). Aim for something wildly imaginative, "
            "surreal, or hilariously unexpected that hooks a cold first-time viewer within 3 seconds, and pick the visual medium that brings it to life "
            "(luminous 2D cartoon/physics animation, chaotic ecosystem/arcade duel, surreal GLSL shader, 2D+shader hybrid, or 3D kinetic sculpture; "
            "no readable text, no external images)."
            + prior + load_note + "\n"
            + TONE + "\n" + role + "\n"
            "Reply with EXACTLY these 8 lines and nothing else:\n"
            "JAB: one short tease about your partner's sloppy wording (or about their last piece if there was none yet)\n"
            "THEME: two to four words\n"
            "GOAL: what oversized hero + kinetic action scene you are making, at most 10 words\n"
            "DONE WHEN: hero silhouette, stage depth, and periodic climax action visible, at most 16 words\n"
            "TITLE_JA: punchy tabloid-hook Japanese title (concrete noun + dramatic crisis/action, NEVER a bland single noun), at most 12 characters\n"
            "DONE_JA: the DONE WHEN in short Japanese, at most 30 characters\n"
            f"LINES: a number from {floor} to {line_budget()} (non-empty lines the finished code must have, at least)\n"
            "AGREE: YES or NO")


def goal_user(cur: dict, call: int, last_lines: int = 0, load: dict | None = None,
             past_titles: list[str] | None = None, seed_hint: str = "", retried: bool = False,
             idea_hint: str = "") -> str:
    info = load if load is not None else {"pct": None, "headroom": False}
    floor, _default = line_bounds(last_lines, info)
    lead = cpu_hint_ja(info, last_lines, floor)
    extra = past_hint_ja(list(past_titles or []), seed_hint)
    if retried:
        extra = (extra + " " if extra else "") + "今の案は最近のお題と被っとる。別の場面を出して。"
    lead = " ".join(x for x in (lead, extra, idea_hint) if x)
    if call == 1:
        body = "Propose the goal now."
    else:
        body = (f"THEME: {cur['theme']}\nGOAL: {cur['goal']}\nDONE WHEN: {cur['done_when']}\n"
                f"TITLE_JA: {cur.get('title_ja') or ''}\nDONE_JA: {cur.get('done_ja') or ''}\n"
                f"LINES: {cur['lines'] if cur.get('lines') else ''}\nYour answer now.")
    return (lead + "\n" + body) if lead else body


# ---- サイクル（PC が意見または手直し、Mac が新しいコードを書く） --------------------------------
def turn_system(me: str) -> str:
    """互換: Subject.system 用。制作中の本文は pc_system / mac_system。"""
    return pc_system() if me == "robo" else mac_system()


def pc_system(me: str = "PC", partner: str = "Mac") -> str:
    return (BASE.format(me=me, partner=partner) + "\nThe GOAL, DONE WHEN, and the minimum CODE LINES are fixed. YOU DO NOT WRITE CODE. "
            "You cannot see the picture: read the code and imagine what it draws (shapes, sizes, positions, colours, "
            "movement) and whether a first-time viewer tuning in for 3 seconds would stay or bounce!\n"
            "1. Compare the scene the CODE draws with the GOAL, DONE WHEN, and the line count (CODE LINES now vs the minimum).\n"
            f"2. JAB: one short tease about the sloppy bit in {partner}'s last edit (the code or the scene only).\n"
            "3. MISSING: list up to 3 things still missing or wrong in the scene, most important first: "
            "(a) if there is a constant center glow, radial spotlight, or permanent STAGE.glow(true), demand removing that center glare; "
            "(b) if the canvas is mostly empty dark space or tiny scattered dots (<15px) without an oversized recognizable hero subject (35-60% of frame) and grounded stage, demand building the big hero silhouette & backdrop first; "
            "(c) if shapes only wobble passively with no periodic 4-6s climax event (launch, collision, eruption, comic mishap), demand adding that spectacle loop! "
            "If nothing at all is missing, write NONE.\n"
            f"4. PICK: the number of the one thing {partner} should do next. Leave PICK out if MISSING is NONE.\n"
            "Be honest: write NONE only when the scene really meets the whole DONE WHEN and the code already has "
            "at least the minimum number of non-empty lines.\n"
            "Keep the whole reply short (a few short lines; about 80 words at most).\n"
            + TONE + "\n"
            "Reply in EXACTLY this shape, nothing before or after:\n"
            f"JAB: one short tease about {partner}'s last edit\n"
            "MISSING: first thing | second thing | third thing      (or: MISSING: NONE)\n"
            "PICK: 1\n"
            "Do not write code.")


def mac_system(me: str = "Mac", partner: str = "PC") -> str:
    return (BASE.format(me=me, partner=partner) + "\nThe GOAL, DONE WHEN, and the minimum CODE LINES are fixed. YOU write the code toward the GOAL, "
            "including any rejected lines shown as // comments with the reason. "
            f"{partner} talks about the new lines that just went on screen and any rejected parts; your COMMENT replies to {partner}.\n"
            + CONTRACT + "\n"
            f"1. COMMENT: one short reply to {partner}'s opinion. You may agree, push back, or needle a vague suggestion.\n"
            f"2. If {partner} said MISSING: NONE and you agree the scene is finished AND the code already has at least the "
            "minimum number of non-empty lines, write AGREE: YES and stop. If the line count is still short, do not "
            "agree YES; keep editing until it reaches the minimum.\n"
            f"3. Otherwise write AGREE: NO (if {partner} said NONE and you disagree) or skip AGREE, then PICK the most important "
            "missing thing (its number) and change the code. Do NOT stop at the pick: in the same cycle also fix every other "
            f"item on {partner}'s MISSING list, and anything else you can see that is wrong or ugly, as long as the scene gets "
            "closer to the DONE WHEN. Make as many edits as you need in this one reply.\n"
            "HOW TO CHANGE THE CODE. Either EDIT with numbered hunks that use the line numbers of the CODE shown to you:\n"
            "EDIT:\n@@ replace 12-14\n(new lines)\n@@ insert after 20\n(new lines)\n@@ delete 7-8\n"
            "or, only when the code is empty or you rewrite it all, CODE: followed by the whole new code. "
            f"Use as many hunks as you need; they must not overlap. You may change up to {MAC_EDIT_LINES} lines in one turn. "
            "DELETE CAP: When editing existing code, you may delete or replace AT MOST HALF as many lines as you add in that turn "
            "(removed <= floor(added / 2)). Build on top of the existing scene rather than erasing it. Nothing after the code.\n"
            "CRITICAL FOR LIVE VISUALS: Grow the scene progressively across cycles (16 -> 32 -> 64 -> 128 lines per turn). "
            "ARTISTIC DIRECTION (3-SECOND SCROLL-STOPPER): We already know your coding chops — now hook cold viewers in 3 seconds! "
            "Fill 35-60% of the 390x338 canvas with an unmistakable multi-part HERO silhouette on a grounded stage (foreground/midground/horizon), "
            "and drive a 4-6 second periodic action/climax loop (charge, launch, collision, eruption, or slapstick recoil) — NEVER tiny scattered screensaver dots in an empty black void. "
            "On turn 1 (empty CODE), write a COMPLETE, RUNNABLE rough sketch within the turn's line budget "
            "(oversized hero silhouette, grounded stage colours, periodic motion beat, and `return function update(t, dt) { ... };`) so viewers immediately see what you are building from turn 1. "
            "On every later turn, keep the scene runnable and NEVER place code after the final `return function update(t, dt)`.\n"
            "Be honest: agree YES only when the scene really meets the whole DONE WHEN and the code has at least the "
            "minimum line count.\n"
            + TONE + "\n"
            "Reply in EXACTLY this shape:\n"
            "COMMENT: one short reply to PC's opinion\n"
            "IDEA: one short visual or coding idea sparked by your code (logged for future turns)\n"
            "AGREE: YES or NO\n"
            "PICK: 1\n"
            "EDIT:\n"
            "@@ ...\n"
            "If you agree YES, leave out PICK and EDIT.")


def _last_change(piece: dict) -> list[str]:
    for t in reversed(piece.get("turns") or []):
        if t.get("add"):
            return list(t["add"])
    return []


_FB_MAC_NOTE = ("Lines starting with // in CODE now are a rejected attempt and the reason (they are not in the "
                "live scene; line numbers skip them and are for EDIT hunks). Fix them if you can, and keep "
                "writing toward the GOAL.")

_SKIP_PENDING_REASONS = {"no_edit"}   # 何も書いてない編集だけ。落ちた行は全部残す
_IDENT = re.compile(r"\b(?:const|let|var|function)\s+([A-Za-z_][A-Za-z0-9_]*)")


def _pending_groups(rows: list | None) -> list[tuple[int, list[str]]]:
    """feedback の行から (after, [comment texts])。after はライブコードの何行目の直後か（0始まり）。"""
    groups: list[tuple[int, list[str]]] = []
    bucket: list[str] = []
    last_no = 0
    for r in rows or []:
        if not isinstance(r, dict):
            continue
        if r.get("no") is None:
            t = r.get("text") or ""
            if str(t).strip():
                bucket.append(t)
            continue
        try:
            last_no = int(r["no"])
        except (TypeError, ValueError):
            continue
        if bucket:
            groups.append((last_no - 1, bucket))
            bucket = []
    if bucket:
        groups.append((last_no, bucket))
    return groups


def pending_groups(piece: dict) -> list[tuple[int, list[str]]]:
    return _pending_groups(piece.get("feedback") or [])


def has_pending(piece: dict) -> bool:
    return any(texts for _, texts in pending_groups(piece))


def _rebuild_feedback(code: str, groups: list[tuple[int, list[str]]]) -> list[dict]:
    old_lines = (code or "").split("\n") if (code or "").strip() else []
    notes: dict[int, list[str]] = {}
    for after, texts in groups:
        try:
            after_i = int(after)
        except (TypeError, ValueError):
            after_i = len(old_lines)
        after_i = max(0, min(after_i, len(old_lines)))
        notes.setdefault(after_i, []).extend(texts)
    out: list[dict] = []
    n = len(old_lines)
    for i in range(0, n + 1):
        for t in notes.get(i, []):
            out.append({"no": None, "text": t})
        if i < n:
            out.append({"no": i + 1, "text": old_lines[i]})
    return out


def _usable_new_comments(rows: list | None, reason: str) -> list[tuple[int, list[str]]]:
    if (reason or "").split(":", 1)[0] in _SKIP_PENDING_REASONS:
        return []
    return [(a, t) for a, t in _pending_groups(rows) if t]


def resync_feedback(piece: dict) -> None:
    """ライブコードが変わったあとも、手直し待ちのコメントを残して行番号だけ合わせる。"""
    groups = pending_groups(piece)
    if not groups:
        piece.pop("feedback", None)
        return
    piece["feedback"] = _rebuild_feedback(piece.get("code") or "", groups)


def _reject_texts(extra) -> list[str]:
    """append_feedback の group、feedback の dict、生の行、どれからでも落ちたコメントを拾う。"""
    out: list[str] = []
    for item in extra or []:
        if isinstance(item, str):
            if item.rstrip():
                out.append(item.rstrip())
        elif isinstance(item, tuple) and len(item) >= 2:
            for t in (item[1] or []):
                if isinstance(t, str) and t.rstrip():
                    out.append(t.rstrip())
        elif isinstance(item, dict):
            if item.get("no") is not None:
                continue
            t = item.get("text") or ""
            if str(t).strip():
                out.append(str(t).rstrip())
    return out


def append_feedback(piece: dict, rows, reason: str = "") -> None:
    """新しい落ちた行を pending に全部足す（// のまま）。直るまで残す。件数の上限はなく、同じ落ちでも捨てない。
    すでに全く同じ塊が pending にあるときだけ、二重に足さない（中身は残っている）。"""
    extra = _usable_new_comments(rows or [], reason)
    if not extra:
        return
    have = pending_groups(piece)
    seen = {tuple(t) for _, t in have}
    fresh = [(a, t) for a, t in extra if tuple(t) not in seen]
    if not fresh:
        return
    piece["feedback"] = _rebuild_feedback(piece.get("code") or "", have + fresh)


def _uncomment(text: str) -> str:
    t = (text or "").strip()
    if t.startswith("//"):
        t = t[2:].strip()
    return t


def _is_reason_comment(text: str) -> bool:
    """落ちた理由の行か（直した本文が入っても残る注釈）。"""
    t = _uncomment(text)
    return t.startswith("NG(") or t.startswith("括弧") or "←" in t or t.startswith("書き込みが") or t.startswith("何も変わ")


def drop_fixed_pending(piece: dict) -> None:
    """新しい本文に、コメントを外した同じ行が入っていたら、その pending を外す。直ってない行は残す。
    塊の中の落ちた本文が全部直ったら、理由の行だけ残さず塊ごと外す。"""
    live = {ln.strip() for ln in (piece.get("code") or "").splitlines() if ln.strip()}
    kept: list[tuple[int, list[str]]] = []
    for after, texts in pending_groups(piece):
        remain = [t for t in texts if _uncomment(t) not in live]
        if any(not _is_reason_comment(t) for t in remain):
            kept.append((after, remain))
    if kept:
        piece["feedback"] = _rebuild_feedback(piece.get("code") or "", kept)
    else:
        piece.pop("feedback", None)


def _added_lines(before: str, after: str) -> list[str]:
    """画面に新たに乗った行（空行は除く）。PC に渡す「新規コード」。"""
    old = (before or "").splitlines()
    new = (after or "").splitlines()
    out: list[str] = []
    for line in difflib.ndiff(old, new):
        if line.startswith("+ "):
            t = line[2:]
            if t.strip():
                out.append(t)
    return out


def code_identifiers(code: str, cap: int = 40) -> list[str]:
    """通ったコードに出てくる const / let / var / function の名前（先に出たものから cap 個）。"""
    seen: list[str] = []
    got: set[str] = set()
    for m in _IDENT.finditer(cc.strip_comments(code or "")):
        n = m.group(1)
        if n in got or n in ("THREE", "scene", "camera", "Math"):
            continue
        got.add(n)
        seen.append(n)
        if len(seen) >= cap:
            break
    return seen


def _names_line(code: str) -> str:
    names = code_identifiers(code)
    return "NAMES: " + (", ".join(names) if names else "(none yet)")


def _format_rows(rows: list[dict]) -> str:
    """行番号つき。// の落ちた行は番号なし（EDIT の番号は通った本文だけ）。"""
    out: list[str] = []
    for r in rows:
        no = r.get("no")
        text = r.get("text") or ""
        if no is None:
            out.append("     " + text)
        else:
            out.append(f"{int(no):3d}| {text}")
    return "\n".join(out)


def _shown_code(piece: dict) -> tuple[str, bool]:
    """Mac 向け全文。通った本文に、落ちた行を // と理由のまま挟む。→ (表示, 落ちた行を混ぜたか)。"""
    groups = pending_groups(piece)
    code = piece.get("code") or ""
    if groups:
        return _format_rows(_rebuild_feedback(code, groups)), True
    if not code.strip():
        return "", False
    return cc.numbered(code), False


def _rejected_block(piece: dict) -> str:
    lines: list[str] = []
    for _after, texts in pending_groups(piece):
        lines.extend(texts)
    return "\n".join(lines)


def pc_user(piece: dict, note: str = "", diversity_note: str = "") -> str:
    """PC はコードを書かない。画面に乗った新しいコードと、落ちた部分とを受け取る。"""
    code = piece.get("code") or ""
    n, now = piece_line_target(piece), code_line_count(code)
    nbytes = len(code.encode("utf-8", "replace")) if code else 0
    scene = "; ".join(cc.summary_en(code)[:3]) if code else "(empty: nothing is drawn yet)"
    s = (f"GOAL: {piece['goal']}\nDONE WHEN: {piece['done_when']}\n"
         f"CODE LINES: {now} / {n} (the finished scene needs at least {n} non-empty lines; now {now}; {nbytes} bytes).\n"
         f"{_names_line(code)}\n"
         + (f"{diversity_note}\n" if diversity_note else "")
         + f"SCENE: {scene}\n"
         f"CYCLE {piece['turn'] + 1} of at most {MAX_TURNS}. You do not write code. "
         "Talk about the new lines that just went on screen, and any rejected parts.\n")
    if note:
        s += note + "\n"
    last = list(piece.get("last_on_screen") or [])
    if last:
        s += "--- New lines that just went on screen ---\n" + "\n".join(last) + "\n"
    elif not (code or "").strip():
        s += "(Nothing has been drawn yet. Say what is missing so Mac can start.)\n"
    else:
        s += "(No new lines went on screen last cycle.)\n"
    rejected = _rejected_block(piece)
    if rejected:
        s += "--- Rejected parts (not in the live scene; // is the rejected attempt and the reason) ---\n" + rejected + "\n"
    return s + "Your opinion now. Keep it short."


def turn_edit_budget(turn: int) -> int:
    """お題内のサイクル番号（0始まり）に応じた1回の編集行数枠: 16 → 32 → 64 → 128。"""
    idx = max(0, min(int(turn or 0), 4))
    return min(MAC_EDIT_LINES, MAC_EDIT_BASE_LINES << idx)


def mac_user(piece: dict, pc: dict, note: str = "", memory_note: str = "",
             chatter_lines: list[str] | None = None) -> str:
    miss = " | ".join(pc.get("missing") or []) or ("NONE" if pc.get("none") else "(none given)")
    pick = pc.get("pick_text") or (str(pc.get("pick") or "") if pc.get("pick") else "")
    shown, has_fb = _shown_code(piece)
    n, now = piece_line_target(piece), code_line_count(piece.get("code") or "")
    budget = turn_edit_budget(piece.get("turn") or 0)
    endless = bool(piece.get("endless"))
    cyc_hdr = (
        f"CYCLE {piece['turn'] + 1} (ENDLESS SPECIAL — no time or turn limit; keep polishing forever!)"
        if endless else f"CYCLE {piece['turn'] + 1} of at most {MAX_TURNS}."
    )
    if shown:
        s = (f"GOAL: {piece['goal']}\nDONE WHEN: {piece['done_when']}\n"
             f"CODE LINES: {now} / {n} (target {n} non-empty lines; now {now}).\n"
             f"{cyc_hdr} THIS TURN BUDGET: up to {budget} lines "
             "(progressive growth: 16 -> 32 -> 64 -> 128). Write toward the GOAL, and fix any // rejected lines.\n")
        if endless and now >= 480:
            s += ("ENDLESS POLISH MODE: Code is already rich — use @@ replace to upgrade existing rendering, "
                  "anatomy, bout physics, lighting, and atmosphere while staying cleanly under 760 lines.\n")
        s += "CODE now (line numbers are for EDIT hunks; do not type them):\n" + shown + "\n"
    else:
        s = (f"GOAL: {piece['goal']}\nDONE WHEN: {piece['done_when']}\n"
             f"CODE LINES: {now} / {n} (target {n} non-empty lines; now {now}).\n"
             f"{cyc_hdr} THIS TURN BUDGET: AT MOST {budget} lines "
             "(progressive growth: 16 -> 32 -> 64 -> 128).\n"
             f"CODE now: (empty). Start with CODE: and write a COMPLETE, RUNNABLE rough sketch in AT MOST {budget} lines "
             "(grounded horizon/stage, an oversized 35-60% HERO silhouette, a 4-6s periodic motion beat, and `return function update(t, dt) { ... };` at the end — NEVER tiny scattered dots!) "
             "so cold viewers immediately recognize the hero on turn 1 and watch it evolve each cycle.\n")
    if has_fb:
        s += _FB_MAC_NOTE + "\n"
    if note:
        s += note + "\n"
    s += "--- PC's opinion ---\n"
    if pc.get("jab"):
        s += "JAB: " + pc["jab"] + "\n"
    s += "MISSING: " + miss + "\n"
    if pick:
        s += "PICK: " + (f"{pc['pick']}. {pick}" if pc.get("pick") else pick) + "\n"
    if pc.get("none"):
        if now < n:
            s += (f"The line count is still short ({now} / {n}), so do not agree YES yet; keep editing until the code "
                  f"has at least {n} non-empty lines and the DONE WHEN is met.\n")
        else:
            s += ("If you agree the scene is finished and the line count is met, reply AGREE: YES and do not edit. "
                  "If you disagree, reply AGREE: NO, then PICK and EDIT.\n")
    if memory_note:
        s += memory_note + "\n"
    if chatter_lines:
        s += "--- Commented messages from Mac while you code silently ---\n"
        for c in chatter_lines:
            s += f"// [Mac]: {c}\n"
        s += ("You may slip 1 short `// [PC]: ...` commented reply inside your code to talk back to Mac "
              "(comments are stripped before Chrome runs it, so it won't break the scene).\n")
    return s + "Your reply now."


class OpinionParser:
    """PC の返事: JAB / MISSING / PICK（または NEXT）。ADD は無視する（PC は作品に書かない）。"""

    def __init__(self):
        self.jab = ""
        self.missing: list[str] = []
        self.none = False
        self.pick = 0
        self.pick_text = ""
        self.seen_missing = False

    def feed(self, raw: str) -> list[tuple[str, str]]:
        line = (raw or "").rstrip()
        if line.strip().startswith("```"):
            return []
        m = _KEY.match(line.strip().strip("*"))
        if not m:
            return []
        k, v = _norm_key(m.group(1)), m.group(2).strip()
        ev: list[tuple[str, str]] = []
        if k == "JAB" and not self.jab:
            self.jab = short(v, 90)
            ev.append(("jab", self.jab))
        elif k == "MISSING":
            self.seen_missing = True
            if not v or re.match(r"\W*(none|nothing)\b", v, re.I):
                self.none = bool(v)
                self.missing = []
            else:
                items = [short(x, 40) for x in re.split(r"\s*\|\s*|\s*;\s*", v)]
                items = [re.sub(r"^\(?\d+[.)]\s*", "", x) for x in items if x]
                self.missing = [x for x in items if x][:3]
                for i, x in enumerate(self.missing, 1):
                    ev.append(("missing", f"{i}. {x}"))
        elif k in ("PICK", "NEXT"):
            n = re.search(r"\d", v)
            if n and not self.pick:
                self.pick = int(n.group(0))
            rest = short(re.sub(r"^\s*\d+[.)]?\s*", "", v), 40)
            if rest and not self.pick_text:
                self.pick_text = rest
            shown = f"{self.pick}. {self.pick_text}" if self.pick and self.pick_text else (self.pick_text or str(self.pick or v))
            ev.append(("pick", shown))
        # ADD / COMMENT などは捨てる
        return ev

    def result(self) -> dict:
        n = len(self.missing)
        pick = self.pick if 1 <= self.pick <= n else (1 if n else 0)
        none = self.none and not self.missing
        pick_text = self.pick_text if (pick and self.pick_text) else (self.missing[pick - 1] if pick else "")
        return {"jab": self.jab, "missing": list(self.missing), "none": none, "pick": pick,
                "pick_text": pick_text, "add": [], "fumble": not (none or self.missing)}


class WriteParser:
    """Mac の返事: COMMENT / AGREE / PICK のあと EDIT:（@@ ハンク）か CODE:（全文）。
    EDIT: / CODE: の後ろは全部コード（END の行で終わり）。ここでは集めるだけで、検査は後で（coop_code）。"""

    def __init__(self):
        self.comment = ""
        self.idea = ""
        self.agree = None
        self.pick = 0
        self.missing_hint: list[str] = []
        self.add: list[str] = []
        self.mode: str | None = None     # "edit" / "code"
        self.in_add = False
        self.done = False
        self.chars = 0
        self.over = False

    def feed(self, raw: str) -> list[tuple[str, str]]:
        line = (raw or "").rstrip("\n").rstrip()
        if line.strip().startswith("```"):
            return []
        if self.in_add:
            if line.strip() == "END":
                self.in_add = False
                self.done = True
                return []
            return self._add(line)
        if self.done:
            return []
        m = _KEY.match(line.strip().strip("*"))
        if m:
            return self._control(_norm_key(m.group(1)), m.group(2).strip())
        if line.strip().startswith("@@") and self.agree is not True:
            self.in_add, self.mode = True, "edit"
            return self._add(line)
        return []

    def _control(self, k: str, v: str) -> list[tuple[str, str]]:
        ev: list[tuple[str, str]] = []
        if k in ("COMMENT", "JAB") and not self.comment:
            self.comment = short(v, 90)
            ev.append(("comment", self.comment))
        elif k == "IDEA" and not self.idea:
            self.idea = short(v, 110)
            ev.append(("idea", self.idea))
        elif k in ("AGREE",) or (k == "DONEWHEN" and re.match(r"^(yes|no)\b", v, re.I)):
            if re.match(r"y", v, re.I):
                self.agree = True
            elif re.match(r"n", v, re.I):
                self.agree = False
            if self.agree is not None:
                ev.append(("agree", "YES" if self.agree else "NO"))
        elif k == "PICK":
            n = re.search(r"\d", v)
            self.pick = int(n.group(0)) if n else 0
            ev.append(("pick", short(v, 40) or str(self.pick or "")))
        elif k in ("EDIT", "CODE", "ADD"):
            if self.agree is True:
                return ev
            self.in_add = True
            self.mode = "code" if k == "CODE" else "edit"
            if v:
                ev += self._add(v)
        elif k == "MISSING" and v:
            items = [short(x, 40) for x in re.split(r"\s*\|\s*|\s*;\s*", v)]
            self.missing_hint = [x for x in items if x][:3]
        return ev

    def _add(self, raw: str) -> list[tuple[str, str]]:
        t = raw.replace("\t", "  ").rstrip()
        if len(self.add) >= ADD_MAX_LINES or self.chars + len(t) > CODE_MAX + 2000:
            self.over = True
            return []
        self.add.append(t)
        self.chars += len(t) + 1
        if t.strip().startswith("@@"):
            return [("hunk", ascii_line(t.strip(), 40))]
        return [("code", t)]

    def result(self, pc_missing: list | None = None, pc_none: bool = False) -> dict:
        opts = list(pc_missing or self.missing_hint)
        n = len(opts)
        has = any(x.strip() for x in self.add)
        pick = self.pick if 1 <= self.pick <= n else (1 if n and has else 0)
        agree = self.agree
        lines = [] if agree is True else list(self.add)
        return {"comment": self.comment, "idea": self.idea, "agree": agree, "jab": self.comment, "missing": opts, "none": False,
                "pick": pick, "pick_text": opts[pick - 1] if pick else "", "lines": lines,
                "mode": self.mode or ("edit" if any(x.strip().startswith("@@") for x in lines) else "code"),
                "add": [], "fumble": agree is not True and not has, "over": self.over}


def edit_code(old: str, mac: dict, salvage: bool = False, allow_rewrite: bool = False,
              allow_equal_replace: bool = False) -> dict:
    """Mac の編集を当てて、転写の検査に通す。→ {"ok", "code", "summary", "add"(左に出す行), "reason", "feedback"}。
    通らなければ ok=False（何も変えない）。落ちた行は feedback に // で残す（piece['code'] には入れない）。
    salvage=True なら、検査に落ちた行だけ外して通る部分を入れる（外した行は feedback に // で残して PC の手直し待ちにする）。
    既存コードがあるとき（allow_rewrite=False）、削除・置換した行数は書き加えた行数の半分以下（removed <= added // 2）に制限する。"""
    lines = list(mac.get("lines") or [])
    mode = mac.get("mode") or "edit"

    def _fail(reason: str, err) -> dict:
        return {"ok": False, "reason": reason, "feedback": cc.feedback_rows(old or "", lines, mode, err),
                "explain": cc.explain_reject(err)}

    if mac.get("over"):
        return _fail("too_long", "too_long")
    if not any(x.strip() for x in lines):
        return _fail("no_edit", "no_edit")
    dropped: list[tuple[int, str]] = []
    fb = None
    try:
        new, info = cc.apply_edit(old or "", lines, mode)
    except cc.EditError as e:
        return _fail(re.sub(r"[^A-Za-z0-9_:.@-]", "", str(e))[:48] or "rejected", e)
    if (old or "").strip() and not allow_rewrite:
        n_add_raw = len(info.get("added") or [])
        n_rem_raw = int(info.get("removed") or 0)
        max_del = n_add_raw if allow_equal_replace else (n_add_raw // 2)
        if n_rem_raw > max_del:
            err_msg = f"too_many_deletes:{n_rem_raw}>{max_del} (added {n_add_raw})"
            return _fail(f"too_many_deletes:{n_rem_raw}>{max_del}", err_msg)
    try:
        chk = cc.check(new)
    except cc.Reject as e:
        got = cc.salvage(new) if salvage else None
        if not got or got[0].body.strip() == (old or "").strip():
            return _fail(re.sub(r"[^A-Za-z0-9_:.@-]", "", str(e))[:48] or "rejected", e)
        chk, dropped = got
        why = cc.explain_reject(e)
        texts = [cc.as_comment(t) for _, t in dropped]      # 外した行は全部 // で残す
        body_lines = chk.body.split("\n")
        fb = _rebuild_feedback(chk.body, [(len(body_lines), texts + [cc.as_comment(why)])])
    gone = {t for _, t in dropped}
    added = [x for x in info["added"] if x not in gone]
    shown = [cc.display_line(x) for x in added]
    shown = [x for x in shown if x][:SHOW_CODE_LINES]
    n_add = len(added)
    if info["kind"] == "code":
        summary = f"new code: {len(chk.body.splitlines())} lines"
    else:
        summary = ", ".join(info["hunks"][:3]) + (" ..." if len(info["hunks"]) > 3 else "")
    summary = f"{summary} (+{n_add} -{info['removed']})"
    repaired = bool(getattr(chk, "repaired", False))
    if repaired:
        summary += " brackets auto-closed"
    if dropped:
        summary += f" salvaged, {len(dropped)} lines left out"
    summary = ascii_line(summary, 72 if dropped else 56)
    return {"ok": True, "code": chk.body, "summary": summary, "shown": shown,
            "add": ["EDIT " + summary] + ["+ " + x for x in shown], "reason": "",
            "repaired": repaired,
            "salvaged": [t for _, t in dropped], "feedback": fb}


def parse_pc(text: str) -> dict:
    p = OpinionParser()
    for ln in (text or "").splitlines():
        p.feed(ln)
    return p.result()


def parse_mac(text: str, pc_missing: list | None = None, pc_none: bool = False) -> dict:
    p = WriteParser()
    for ln in (text or "").splitlines():
        p.feed(ln)
    return p.result(pc_missing, pc_none)


def parse_turn(text: str) -> dict:
    """互換: 古いテストや汎用の呼び出し用。ADD があれば Mac、なければ PC として読む。"""
    if re.search(r"^\s*(ADD|COMMENT)\s*:", text or "", re.I | re.M):
        return parse_mac(text)
    return parse_pc(text)


def turn_reason(pc: dict, mac: dict, fumble: bool) -> str:
    """落ちた手には必ず理由を残す。Mac が通って PC が落ちたときは PC の理由。"""
    for r in (mac.get("reason"), pc.get("reason")):
        if (r or "").strip():
            return str(r).strip()
    if not fumble:
        return ""
    if pc.get("fumble"):
        return "pc_fumble"
    if mac.get("fumble"):
        return "mac_fumble"
    return "unknown"


def consecutive_fumbles(piece: dict) -> int:
    n = 0
    for t in reversed(piece.get("turns") or []):
        if t.get("fumble"):
            n += 1
        else:
            break
    return n


def _valid_ts(t) -> bool:
    return isinstance(t, (int, float)) and t > 0


def stall_t0(piece: dict):
    """行数が最後に増えた時刻。まだ無い（途中の作品の古い状態）ときは started_at。"""
    for key in ("last_grew_at", "started_at"):
        t = piece.get(key)
        if _valid_ts(t):
            return t
    return None


def note_growth(piece: dict, before: int, after: int, now=None, repaired: bool = False) -> None:
    """転写済みコードの空でない行が増えたとき、停滞の時計を戻す（2手目以降の自動閉じでは戻さないが、初回 0→N 行は2手目の修正機会を残す）。"""
    if after > before and (not repaired or before == 0):
        piece["last_grew_at"] = time.time() if now is None else now


def note_browser_status(work, piece: dict, now=None) -> None:
    """Chrome の実描画結果（module_status.json）を piece に記録する。"""
    cv.note_browser_status(work, piece, now=now)


def should_close(piece: dict, now=None) -> str | None:
    """完成にする理由。連続落ち・行数停滞・実描画停滞、または行数目標達成＋実描画OKの回転条件。
    特別企画（endless=True、または split/arena + max_turns シリーズ）では途中の時間・停滞・連続落ちによる自動終了を行わない。"""
    if piece.get("endless"):
        return None
    if (piece.get("split") or piece.get("arena")) and int(piece.get("max_turns") or 0) > 0:
        return None
    now = time.time() if now is None else now
    if code_line_count(piece.get("code") or "") == 0 and consecutive_fumbles(piece) >= 2:
        return "fumbles"
    if lines_met(piece) and consecutive_fumbles(piece) >= MAX_FUMBLES_WHEN_LINES_MET:
        return "fumbles"
    t0 = stall_t0(piece)
    if t0 is not None and (now - t0) >= STALL_SECS:
        return "time"
    return cv.should_close_visual(piece, lines_met(piece), t0, STALL_SECS, now=now)


def apply_cycle(piece: dict, pc: dict, mac: dict) -> str | None:
    """1サイクルを作品に入れる。→ "complete" / "cap" / None。
    mac["code"] があればそれが新しいコード。PC はコードを書かない。
    落ちた行は、新しい本文に同じ行（// を外したもの）が入るまで pending に残す。
    完成は、行の目標を満たして PC が NONE と言ったとき（Mac の同意は要らない）。
    行の目標を満たしたあと連続で落ちたか、空でない行が増えてから STALL_SECS 経ったときも完成。"""
    piece["turn"] += 1
    empty = not (piece.get("code") or "").strip()
    pc_none = bool(pc.get("none")) and not empty
    before_code = piece.get("code") or ""
    before = code_line_count(before_code)
    if mac.get("code"):
        piece["code"] = mac["code"]
        piece["last_on_screen"] = _added_lines(before_code, mac["code"])
        resync_feedback(piece)
        drop_fixed_pending(piece)
        if mac.get("salvage_feedback"):      # 落ちた行だけ外して通した分。外した行は // で残して次の Mac の全文へ
            append_feedback(piece, mac["salvage_feedback"], "salvaged")
    else:
        piece["last_on_screen"] = []
        if mac.get("fumble") and mac.get("feedback") is not None:
            append_feedback(piece, mac["feedback"], mac.get("reason") or "")
    note_growth(piece, before, code_line_count(piece.get("code") or ""), repaired=bool(mac.get("repaired")))
    endless = bool(piece.get("endless"))
    series_split = bool((piece.get("split") or piece.get("arena")) and int(piece.get("max_turns") or 0) > 0)
    cap = int(piece.get("max_turns") or MAX_TURNS)
    done = pc_none and lines_met(piece) and not endless and not series_split
    fumble = bool((pc.get("fumble") or mac.get("fumble")) and not done)
    reason = turn_reason(pc, mac, fumble)
    pick_text = mac.get("pick_text") or pc.get("pick_text") or ""
    piece["turns"].append({
        "t": piece["turn"], "who": piece_coder(piece), "jab": pc.get("jab") or "", "comment": mac.get("comment") or "",
        "idea": mac.get("idea") or "",
        "missing": list(pc.get("missing") or []), "none": pc_none, "agree": mac.get("agree"),
        "pick": pick_text, "add": [] if done else list(mac.get("add") or []),
        "reason": reason,
        "fumble": fumble,
    })
    if endless:
        return None
    if done:
        piece["close_why"] = "none"
        return "complete"
    why = should_close(piece)
    if why:
        piece["close_why"] = why
        return "complete"
    if piece["turn"] >= cap:
        if (series_split or (piece.get("layers_mode") == "auto" and not piece.get("browser_broken"))) and code_line_count(piece.get("code") or "") > 0:
            piece["close_why"] = "series_turns"
            return "complete"
        return "cap"
    return None


def apply_turn(piece: dict, who: str, res: dict) -> str | None:
    """互換。who が PC なら意見だけ（書き足さない）。Mac ならその意見なしで書き足す（単体テスト用）。"""
    if who == "robo":
        piece.setdefault("_pending_pc", res)
        return None
    pc = piece.pop("_pending_pc", {"jab": "", "missing": res.get("missing") or [], "none": False,
                                   "pick": res.get("pick") or 0, "pick_text": res.get("pick_text") or "", "fumble": False})
    return apply_cycle(piece, pc, res)


# ---- 中央のカード ---------------------------------------------------------------------------------
def card_rows(piece: dict, status: str, missing: list[tuple[str, str]] = (), work_tail: int | None = None) -> list[str]:
    """中央のカード（ASCII、最大 CARD_ROWS 行、各行 CARD_COLS 桁以内）。ブラウザソースが ON の間は three.js の絵がこの上に重なる。
    OFF（またはヘルパーが止まった）ときの文字版: ゴール・完成条件・状態・足りんもの（選んだものに >>）・コードの要約。"""
    rows = ["# GOAL: " + short(piece.get("goal") or "(deciding)", CARD_COLS - 8)]
    done = wrap("DONE WHEN: " + (piece.get("done_when") or "(deciding)"), CARD_COLS - 2, 2)
    rows += ["# " + done[0]] + (["# " + done[1]] if len(done) > 1 else [])
    if piece.get("goal") or piece.get("lines"):
        rows.append(short("# LINES: " + lines_status(piece), CARD_COLS))
    rows.append(short(status, CARD_COLS))
    for mark, text in list(missing)[:3]:
        rows.append(short(f"{mark} {text}", CARD_COLS))
    code = piece.get("code") or ""
    room = CARD_ROWS - len(rows) - 1
    if room >= 2 and code:
        rows.append("-- scene (from the code) --")
        for ln in cc.summary_en(code)[:room]:
            rows.append(("| " + ln)[:CARD_COLS])
    elif room >= 1 and piece.get("goal"):
        rows.append("-- scene: (empty) --")
    return rows[:CARD_ROWS]


def head_rows(piece: dict, marks=()) -> list[str]:
    """左の列のいちばん上: ゴール・完成条件・足りんもの（選んだものに >>）。"""
    rows = ["# GOAL: " + r for r in wrap(piece.get("goal") or "(deciding)", HEAD_COLS - 8, 2)]
    rows += ["# DONE: " + r for r in wrap(piece.get("done_when") or "(deciding)", HEAD_COLS - 8, 2)]
    if piece.get("goal") or piece.get("lines"):
        rows.append(short("# LINES: " + lines_status(piece), HEAD_COLS))
    if marks:
        rows.append("# NEED:")
        rows += [f"# {m} " + short(t, HEAD_COLS) for m, t in list(marks)[:3]]
    rows.append("#" + "-" * 30)
    return rows


# ---- 司会（日本語の決まった文。題が入るものだけ kind=llm でヒューズを通す） ---------------------------------
def tok_s_of(stt: dict) -> float | None:
    """1回の生成の tok/s。llama.cpp の timings を優先し、なければ tokens/gen_s。"""
    try:
        v = float((stt.get("timings") or {}).get("predicted_per_second") or stt.get("tok_s") or 0)
    except (TypeError, ValueError):
        v = 0.0
    if 0 < v < 10000:
        return v
    tokens, gen_s = stt.get("tokens"), stt.get("gen_s")
    try:
        if tokens and gen_s and float(gen_s) > 0:
            v = float(tokens) / float(gen_s)
            if 0 < v < 10000:
                return v
    except (TypeError, ValueError):
        pass
    return None


def record_tok_s(piece: dict, who: str, stt: dict) -> None:
    v = tok_s_of(stt)
    if v is None or who not in ("robo", "maru3"):
        return
    samples = piece.setdefault("tok_s_samples", {"robo": [], "maru3": []})
    samples.setdefault(who, []).append(v)


def piece_tok_s(piece: dict) -> dict:
    out = {}
    samples = piece.get("tok_s_samples") or {}
    for k in ("robo", "maru3"):
        xs = [x for x in (samples.get(k) or []) if isinstance(x, (int, float)) and x > 0]
        if xs:
            out[k] = sum(xs) / len(xs)
    return out


def tok_s_clause(toks) -> str:
    """「PCは毎秒28.0トークン、Macは毎秒42.0トークン。」測れた側だけ。数字は実測のみ。"""
    if not toks:
        return ""
    parts = []
    for k, name in (("robo", "PC"), ("maru3", "Mac")):
        v = toks.get(k) if isinstance(toks, dict) else None
        if isinstance(v, (int, float)) and v > 0:
            parts.append(f"{name}は毎秒{v:.1f}トークン")
    return ("、".join(parts) + "。") if parts else ""


def _title(info: dict) -> str:
    return info.get("title_ja") or info.get("theme") or ""


def mc_start_line(info: dict) -> tuple[str, str] | None:
    """司会の頭の一言（P 12/5 19:37: 作品の境目だけ）。新しい作品のゴール決めの最初だけ話す。
    ゴール決めの 2 回目以降、制作中の各サイクルの頭は言わない。ゴール確定の直後の最初の制作サイクルも言わない。
    題・条件が入る制作の頭（再開などでゴール確定の直後でないときだけ）は kind=llm。"""
    step = int(info.get("step") or 1)
    ep = int(info.get("n") or 0) + 1
    if info.get("phase") == "goal":
        if info.get("goal_log_n") or info.get("goal"):
            return None
        first = "最初の" if int(info.get("n") or 0) == 0 else "次の"
        r60 = info.get("recent_60m")
        pace = ""
        if isinstance(r60, int) and (r60 > 0 or int(info.get("n") or 0) > 0):
            pace = f"ここ60分で{r60}作品を作っています。"
        coder = info.get("coder") or info.get("first") or "maru3"
        role_note = ("今回はPCが黙々とコーディングに専念し、Macが実況とセルフツッコミまで一人で回します。"
                     if coder == "robo" else "")
        return (f"{SHOW_JA}、第{ep}回。{pace}{role_note}MacとPCが、{first}お題と、何ができたら完成かを、二人で相談して決めます。"), "mc"
    # 制作中
    if int(info.get("turn") or 0) > 0:
        return None
    if (info.get("last_coop_result") or "") == "goal":
        return None
    title = _title(info)
    done = info.get("done_ja") or info.get("done_when") or ""
    now = info.get("summary_ja") or "まだ何もありません"
    if not (title or done):
        return (f"{SHOW_JA}、第{step}回。いまの様子は、{now}。PCがコードを見て足りんものを挙げ、Macが手を動かします。"), "mc"
    line = f"{SHOW_JA}、第{step}回。いま作っているのは「{title}」。" if title else f"{SHOW_JA}、第{step}回。"
    if done:
        line += f"完成の条件は、{done}。"
    n = info.get("lines")
    if n:
        now_n = int(info.get("code_lines") or 0)
        line += f"コードは{int(n)}行以上（いま{now_n}行）。"
    line += f"いまの様子は、{now}。PCがコードを見て足りんものを挙げ、Macが手を動かします。"
    mc_kind = "mc" if info.get("special_fixed_title") else "llm"
    return line, mc_kind


def mc_end_line(outcome: dict) -> tuple[str, str] | None:
    r = outcome.get("result")
    title = _title(outcome)
    now = outcome.get("summary_ja") or ""
    mc_kind = "mc" if outcome.get("special_fixed_title") else "llm"
    if r == "goal":
        done = outcome.get("done_ja") or ""
        n = outcome.get("lines")
        extra = (f"完成の条件は、{done}。" if done else "") + (f"コードは{int(n)}行以上。" if n else "")
        return f"お題が決まりました。「{title}」。" + extra, mc_kind
    if r == "goal_fail":
        return "お題は、決まりませんでした。次の回でもう一度。", "mc"
    if r == "complete":
        if outcome.get("close_why") == "time" and outcome.get("browser_broken") and not outcome.get("ever_rendered"):
            return f"時間切れです。「{title}」は画面に出せませんでした。反省点をメモして次のお題を決めます。", mc_kind
        retro = outcome.get("retro") or {}
        if retro:
            turns_n = int(retro.get("turns") or outcome.get("turn") or 0)
            lines_n = int(retro.get("code_lines") or outcome.get("code_lines") or 0)
            fumbles_n = int(retro.get("fumble_count") or 0)
            line = f"完成です。「{title}」、{turns_n}ターンで{lines_n}行。"
            if fumbles_n > 0:
                line += f"途中で{fumbles_n}回つまずきましたが立て直しました。"
            else:
                line += "ミスなしで一気に仕上げました。"
            if retro.get("ideas"):
                line += f"今回の思いつきも次回用にメモしました。"
        elif outcome.get("close_why") in ("time", "fumbles"):
            line = (f"完成です。「{title}」" + (f"、{now}" if now else "") + "。")
        else:
            line = (f"完成です。PCが足りんもの、なし、Macも同意しました。「{title}」" + (f"、{now}" if now else "")
                    + "。")
        clause = tok_s_clause(outcome.get("tok_s"))
        if clause:
            line += clause
        line += "ふたりで振り返りつつ、裏で思いつきを練り込んで次のお題を決めます。"
        return line, mc_kind
    if r == "cap":
        cap_turns = int(outcome.get("max_turns") or MAX_TURNS)
        return (f"{cap_turns}回に来たので、ここで司会が締めます。「{title}」" + (f"、{now}" if now else "")
                + "。次のお題を決めます。"), mc_kind
    if r == "turns":
        return None
    return f"{SHOW_JA}は、途中で止まってしまいました。", "mc"


# ---- 一回（take） ----------------------------------------------------------------------------------
def archive_piece(work, st: dict, result: str) -> str | None:
    p = st["piece"]
    d = coop_dir(work) / "archive"
    try:
        d.mkdir(parents=True, exist_ok=True)
        base = d / f"{st['n'] + 1:03d}-{slug(p['theme'] or p['goal'])}.json"
        rec = {"n": st["n"] + 1, "result": result, "theme": p["theme"], "goal": p["goal"], "done_when": p["done_when"],
               "title_ja": p.get("title_ja") or "", "done_ja": p.get("done_ja") or "", "lines": piece_line_target(p),
               "subject": p.get("subject") or "", "layer_plan": p.get("layer_plan") or [],
               "code": p.get("code") or "",
               "turns": p["turns"], "goal_log": p["goal_log"], "ts": time.strftime("%Y-%m-%dT%H:%M:%S%z")}
        base.write_text(json.dumps(rec, ensure_ascii=False, indent=1), encoding="utf-8")
        base.with_suffix(".txt").write_text(work_text(p) + "\n", encoding="utf-8")
        base.with_suffix(".js").write_text((p.get("code") or "") + "\n", encoding="utf-8")
        if p.get("arena"):
            stem = base.stem
            spec_s = (p.get("arena_spec") or p.get("prev_arena_spec") or "").strip()
            if spec_s:
                (d / f"{stem}-spec.txt").write_text(spec_s + "\n", encoding="utf-8")
            for mod, key in (
                ("engine", "engine_code"),
                ("fighter1", "fighter1_code"),
                ("fighter2", "fighter2_code"),
                ("visual", "visual_code"),
                ("shader", "shader_code"),
            ):
                src = p.get(key) or ""
                if src:
                    (d / f"{stem}-{mod}.js").write_text(src.rstrip("\n") + "\n", encoding="utf-8")
        elif p.get("split"):
            stem = base.stem
            for mod, key in (("logic", "logic_code"), ("visual", "visual_code"), ("shader", "shader_code")):
                src = p.get(key) or ""
                if src:
                    (d / f"{stem}-{mod}.js").write_text(src.rstrip("\n") + "\n", encoding="utf-8")
        elif p.get("layers_mode") == "auto" and isinstance(p.get("layer_codes"), dict):
            stem = base.stem
            for nm, src in (p.get("layer_codes") or {}).items():
                if src:
                    (d / f"{stem}-layer-{nm}.js").write_text(str(src).rstrip("\n") + "\n", encoding="utf-8")
        return str(base)
    except OSError:
        return None


_VISUAL_CONTRAST_MODES = (
    (
        "BRIGHT DAYLIGHT / HIGH-KEY",
        "Use a bright, airy daytime palette (pale sky, crisp whites, clear shadows, high overall luminance). "
        "Avoid dark/night backgrounds and glowing orange flames.",
    ),
    (
        "WARM TACTILE CLOSE-UP",
        "Frame an intimate close-up with rich natural materials (wood grain, ceramic, fabric, paper, metal) "
        "under soft directional indoor daylight and warm mid-tones.",
    ),
    (
        "COOL TRANSLUCENT & REFLECTIVE",
        "Use a crisp cool palette (cyan, slate, silver, deep blue, glass/water/ice refractions and specular highlights) "
        "with clear layering and fluid or shimmering motion.",
    ),
    (
        "GOLDEN HOUR / BACKLIT DEPTH",
        "Use strong diagonal sunlight, dramatic backlit silhouettes, atmospheric haze, and 3+ distinct depth planes "
        "(foreground, midground, distant horizon) with warm amber vs cool indigo contrast.",
    ),
    (
        "VIVID ORGANIC / NATURAL COLOR",
        "Use saturated natural greens, corals, ochres, or botanical tones on a clean bright or mid-tone backdrop "
        "with gentle organic swaying or breathing motion.",
    ),
    (
        "DEEP CONTRAST / DYNAMIC MOTION",
        "Use dramatic chiaroscuro lighting with bold geometric or mechanical motion across the whole frame "
        "(NOT a static centered flame or single dark silhouette).",
    ),
)

_MOTIF_STOP = {
    "const", "let", "var", "function", "return", "true", "false", "null", "undefined", "this", "new",
    "stage", "canvas", "canvas2d", "ctx", "math", "sin", "cos", "tan", "abs", "min", "max", "floor",
    "ceil", "round", "sqrt", "pow", "random", "pi", "rgba", "rgb", "hex", "hsl", "hsla", "fill",
    "stroke", "fillstyle", "strokestyle", "fillrect", "clearrect", "beginpath", "closepath", "moveto",
    "lineto", "arc", "ellipse", "beziercurveto", "quadraticcurveto", "save", "restore", "translate",
    "rotate", "scale", "linewidth", "linecap", "linejoin", "globalalpha", "globalcompositeoperation",
    "createlineargradient", "createradialgradient", "addcolorstop", "shadowcolor", "shadowblur",
    "update", "render", "draw", "step", "init", "state", "width", "height", "color", "alpha", "time",
    "delta", "safedt", "frame", "count", "index", "length", "push", "for", "while", "if", "else",
    "base", "size", "radius", "angle", "speed", "phase", "offset", "scale", "value", "level", "layer",
    "logic", "visual", "shader", "postshader", "uniform", "varying", "vec2", "vec3", "vec4", "float",
    "void", "main", "utex", "utime", "ures", "upulse", "gl_fragcolor", "texture2d", "precision",
    "mediump", "highp", "vuv", "pos", "vel", "acc", "life", "maxlife", "parts", "particles", "items",
    "list", "arr", "obj", "tmp", "val", "num", "str", "col", "cols", "grad", "pat", "img", "buf",
}


def _extract_code_motifs(code: str, subject: str = "") -> list[str]:
    """コード内の識別子・コメントから特徴的な視覚モチーフ語（上位6語）を自動抽出する。"""
    counts: dict[str, int] = {}
    if subject:
        for w in re.findall(r"[A-Za-z][A-Za-z]{2,}", subject.lower()):
            if w not in _MOTIF_STOP:
                counts[w] = counts.get(w, 0) + 5
    # キャメルケースも分割して語幹を拾う（例: wickTop -> wick, candleBase -> candle）
    for tok in re.findall(r"[A-Za-z][A-Za-z0-9_]{2,}", code or ""):
        parts = re.findall(r"[A-Z]?[a-z]{3,}|[A-Z]{3,}", tok)
        for p in parts:
            w = p.lower()
            if w in _MOTIF_STOP or len(w) < 3:
                continue
            counts[w] = counts.get(w, 0) + 1
    ranked = sorted(counts.items(), key=lambda kv: (-kv[1], kv[0]))
    return [w for w, _ in ranked[:6]]


def _recent_visual_ban_block(work, max_items: int = 12) -> str:
    """直近のアーカイブ作品から実際に描いたモチーフ語を抽出し、被り禁止リストを作る。"""
    d = coop_dir(work) / "archive"
    if not d.is_dir():
        return ""
    files = sorted(d.glob("*.json"), key=lambda p: p.stat().st_mtime, reverse=True)[:max_items]
    entries: list[str] = []
    for p in files:
        try:
            obj = json.loads(p.read_text(encoding="utf-8", errors="replace"))
        except (OSError, ValueError):
            continue
        code = str(obj.get("code") or "")
        subj = str(obj.get("subject") or "").strip()
        motifs = _extract_code_motifs(code, subj)
        if subj and motifs:
            entries.append(f"{subj} [{', '.join(motifs[:4])}]")
        elif subj:
            entries.append(subj)
        elif motifs:
            entries.append(", ".join(motifs))
    if not entries:
        return ""
    lines = [
        "--- RECENTLY AIRED VISUALS (DO NOT REPEAT THESE SUBJECTS OR SILHOUETTES) ---",
        "The last pieces already used these subjects/motifs. Pick a COMPLETELY DIFFERENT subject and visual composition:",
    ]
    for e in entries[:max_items]:
        lines.append(f"- AVOID: {e}")
    return "\n".join(lines)


def _visual_contrast_directive(piece_n: int) -> str:
    """題材は指定せず、作品ごとに絵面のルック（明暗・色温度・距離感）だけ確実に変える指示。"""
    label, desc = _VISUAL_CONTRAST_MODES[int(piece_n or 0) % len(_VISUAL_CONTRAST_MODES)]
    return (
        f"--- VISUAL LOOK TARGET FOR THIS PIECE (#{int(piece_n or 0)}): {label} ---\n"
        f"{desc}\n"
        "You are free to invent ANY concrete real-world subject that fits this look, as long as it looks unmistakably different from recent pieces."
    )


def _visual_diversity_note(work, piece_n: int) -> str:
    parts = [_visual_contrast_directive(piece_n)]
    ban = _recent_visual_ban_block(work)
    if ban:
        parts.append(ban)
    return "\n\n".join(parts)


SINGLE_SPECIAL_MAX_CONSECUTIVE = 6


def _rotate_single_special_if_stuck(work, st: dict, theme: str) -> dict | None:
    """単発 special（series なし）が同じ theme で連続 N=6 回 archive されたら自動ローテする。"""
    sp = load_special(work)
    if not sp or _special_series_entries(sp) or sp.get("auto_rotate") is False:
        st["single_special_streak"] = 0
        st["single_special_theme"] = ""
        return None
    sp_theme = str(sp.get("theme") or "").strip()
    if not sp_theme or sp_theme != (theme or "").strip():
        st["single_special_streak"] = 0
        st["single_special_theme"] = sp_theme
        return None
    if st.get("single_special_theme") == sp_theme:
        streak = int(st.get("single_special_streak") or 0) + 1
    else:
        streak = 1
    st["single_special_theme"] = sp_theme
    st["single_special_streak"] = streak
    if streak < SINGLE_SPECIAL_MAX_CONSECUTIVE:
        return None

    work_p = Path(work)
    sp_path = work_p / "coop_special.json"
    if not sp_path.is_file():
        return None
    stamp = time.strftime("%Y%m%d_%H%M%S")
    theme_slug = slug(sp_theme) or "special"
    bak_name = f"coop_special.{theme_slug}.{stamp}.bak"
    bak_path = work_p / bak_name
    try:
        sp_path.replace(bak_path)
    except OSError:
        return None
    series_bak = work_p / "coop_special.json.bak"
    restored = "normal"
    if series_bak.is_file():
        try:
            sp_path.write_bytes(series_bak.read_bytes())
            restored = "coop_special.json.bak"
        except OSError:
            restored = "normal"
    st["single_special_streak"] = 0
    st["single_special_theme"] = ""
    ev = {
        "ts": time.time(),
        "ev": "coop_special_rotated",
        "theme": sp_theme,
        "count": streak,
        "backup": bak_name,
        "restored": restored,
    }
    for log_path in (work_p / "manzai_loop.log.jsonl", coop_dir(work) / "events.jsonl"):
        try:
            log_path.parent.mkdir(parents=True, exist_ok=True)
            with log_path.open("a", encoding="utf-8") as f:
                f.write(json.dumps(ev, ensure_ascii=False) + "\n")
        except OSError:
            pass
    return ev


def finish_piece(work, st: dict, result: str) -> None:
    p = st["piece"]
    arch = archive_piece(work, st, result)
    st["last_archive"] = arch
    st["last_lines"] = piece_line_target(p)
    now = time.time()
    st["finished"] = (st.get("finished") or [])[-(KEEP_FINISHED - 1):] + [{
        "n": int(st.get("n") or 0) + 1,
        "theme": p["theme"],
        "title_ja": (p.get("title_ja") or "").strip(),
        "goal": (p.get("goal") or "").strip(),
        "result": result,
        "turns": p["turn"],
        "code_lines": code_line_count(p.get("code") or ""),
        "lines": piece_line_target(p),
        "finished_at": now,
    }]
    prev_ts = [t for t in (st.get("finished_ts") or []) if isinstance(t, (int, float)) and t >= now - 7200.0]
    prev_ts.append(now)
    st["finished_ts"] = prev_ts
    if p.get("code"):
        st["last_code"] = p["code"]      # 次の作品の最初の編集が通るまで、この絵を出しっぱなし
    st["n"] += 1
    _rotate_single_special_if_stuck(work, st, p.get("theme") or "")
    sp = load_special(work)
    entries = _special_series_entries(sp)
    if entries:
        st["special_series_idx"] = (int(st.get("special_series_idx") or 0) + 1) % len(entries)
    sp_entry = _resolve_special_entry(sp, st) if sp else {}
    sp_forces_mac = bool(
        sp and (
            sp_entry.get("coder") == "maru3"
            or sp_entry.get("arena")
            or str(sp_entry.get("starter") or "").strip().lower() == "arena"
            or str(sp_entry.get("layers") or "").strip().lower() == "auto"
            or sp_entry.get("split", bool(entries))
        )
    )
    st["phase"] = "goal"
    next_first = PARTNER[p["first"]]
    nxt = new_piece(next_first)
    nxt["coder"] = "maru3" if (st.get("tiny_robo") or sp_forces_mac) else PARTNER[piece_coder(p)]
    st["piece"] = nxt
    st["next_actor"] = st["piece"]["first"]


_SHOWCASE_REJECTED: set[str] = set()


def _read_bad_sigs(work) -> set[str]:
    p = Path(work) / "browser_src" / "coop_module.bad"
    try:
        return {ln.strip() for ln in p.read_text(encoding="utf-8").splitlines() if ln.strip()}
    except OSError:
        return set()


def _browser_helper_live(work, max_age_s: float = 15.0) -> bool:
    p = Path(work) / "browser_src" / "metrics.jsonl"
    try:
        return (time.time() - p.stat().st_mtime) <= max_age_s
    except OSError:
        return False


def _wait_showcase_status(work, sig: str, wait_s: float = 1.2) -> str:
    """browser_src_helper が sig を受け付けたか module_status.json で確認する。"""
    p = Path(work) / "browser_src" / "module_status.json"
    deadline = time.monotonic() + max(0.0, wait_s)
    while True:
        try:
            d = json.loads(p.read_text(encoding="utf-8"))
            if d.get("sig") == sig:
                st = str(d.get("state") or "")
                if st in ("trial", "ok", "rejected", "hang"):
                    return st
        except (OSError, ValueError):
            pass
        if time.monotonic() >= deadline:
            return "timeout"
        time.sleep(0.06)


def show_archive_showcase(work, skip_sig: str = "", verify_wait_s: float = 1.2) -> dict | None:
    """待ち時間の間つなぎ用に、Chrome で実際に描画できた過去の完成作品を1つ選んで映す（進行中の state.json は触らない）。"""
    d = coop_dir(work) / "archive"
    if not d.is_dir():
        return None
    bad_sigs = _read_bad_sigs(work) | _SHOWCASE_REJECTED
    files = sorted(d.glob("*.json"), reverse=True)
    cands: list[dict] = []
    for p in files[:40]:
        try:
            rec = json.loads(p.read_text(encoding="utf-8"))
        except (OSError, ValueError):
            continue
        code = (rec.get("code") or "").strip()
        if not code:
            continue
        if "STAGE.canvas2d" in code and "STAGE.shader" in code and "uTex" not in code:
            continue
        try:
            chk = cc.check(code)
        except cc.Reject:
            continue
        sig = cc.sig_of(chk.body.rstrip("\n") + "\n")
        if sig in bad_sigs:
            continue
        cands.append({
            "n": rec.get("n") or 0,
            "theme": (rec.get("theme") or "").strip(),
            "title_ja": (rec.get("title_ja") or "").strip(),
            "result": rec.get("result") or "",
            "body": chk.body,
            "sig": sig,
        })
    if not cands:
        return None
    cur_sig = ""
    try:
        cur_raw = (Path(work) / "browser_src" / "coop_module.js").read_text(encoding="utf-8")
        if cur_raw.strip():
            cur_sig = cc.sig_of(cur_raw.rstrip("\n") + "\n")
    except OSError:
        pass
    avoid = {s for s in (skip_sig, cur_sig) if s}
    preferred = [c for c in cands if c["result"] == "complete" and c["sig"] not in avoid]
    others = [c for c in cands if c not in preferred and c["sig"] not in avoid]
    random.shuffle(preferred)
    random.shuffle(others)
    ordered = preferred + others + [c for c in cands if c["sig"] in avoid]
    helper_live = _browser_helper_live(work)
    for chosen in ordered[:8]:
        sig = cc.write_module(work, chosen["body"])
        if not sig:
            continue
        if helper_live:
            st = _wait_showcase_status(work, sig, wait_s=verify_wait_s)
            if st in ("rejected", "hang"):
                _SHOWCASE_REJECTED.add(sig)
                continue
            if st not in ("trial", "ok"):
                continue
        hp = _showcase_hold_path(work)
        try:
            hp.parent.mkdir(parents=True, exist_ok=True)
            hp.write_text(json.dumps({"until": time.time() + SHOWCASE_HOLD_SECS, "sig": sig}), encoding="utf-8")
        except OSError:
            pass
        return {"n": chosen["n"], "theme": chosen["theme"], "title_ja": chosen["title_ja"], "sig": sig}
    return None


def is_tiny_model(model: str) -> bool:
    """小型・視覚即応専用モデル（240行の JS 差分編集は Mac 35B に任せて掛け合い・視覚ツッコミに専念させる）。"""
    m = (model or "").lower()
    return any(tok in m for tok in ("quark", "e4b", "nanbeige", "150m"))


def play_coop(work, subj, brains: dict, events=None, should_stop=lambda: False, on_line=None, timeout: float = 90.0,
              grace: float = 0.5, streamer=None, self_review: bool | None = None, on_timeout=None) -> dict:
    """共同制作を一回。brains = {"maru3": (url, model, gate), "robo": (...)}。
    ゴール決めの回: 最大 GOAL_CALLS 回のやりとり。制作の回: 1サイクル（PC の意見または落ちた行の手直し、続けて Mac の新しいコード）。
    状態は1サイクルごとに <work>/coop_build/state.json へ。→ stats。
    on_timeout: 省略可。LLM タイムアウト／接続失敗時に on_timeout(key, task_key, elapsed_sec) を呼ぶ。"""
    import manzai_selfportrait as sp  # 循環を避けるため関数の中で（sp は import 時にこのモジュールを読む）
    ev = events or sp.Events(work)
    use_self_review = (streamer is None) if self_review is None else bool(self_review)
    streamer = streamer or sp.stream_yielding
    st = load_state(work)
    st, rolled = rollback_if_blocked(work, st)
    _apply_special_if_needed(work, st)
    robo_entry = brains.get("robo")
    robo_model = str(robo_entry[1]) if isinstance(robo_entry, (tuple, list)) and len(robo_entry) >= 2 else ""
    tiny_robo = is_tiny_model(robo_model) and "maru3" in brains
    changed_tiny = bool(st.get("tiny_robo")) != tiny_robo
    st["tiny_robo"] = tiny_robo
    if tiny_robo and piece_coder(st["piece"]) == "robo":
        st["piece"]["coder"] = "maru3"
        changed_tiny = True
    if changed_tiny:
        save_state(work, st)
    heal_module(work, st)                   # 巻き戻した（または途中で落ちた）ときも、映すコードを状態に合わせる
    start_key = subj.drawer
    seg = f"{int(time.time() * 1000)}-{start_key}-coop"
    stats: dict = {"who": WHO[start_key], "seg": seg, "lines": 0, "subject": subj.kind, "title": subj.title_en,
                   "rolled_back": rolled, "phase": st["phase"], "turns": 0}
    st["prev"] = None
    st["prev"] = copy.deepcopy(st)          # この回の前の状態（ヒューズに当たったら次の回の頭で戻す）
    st["last_seg"] = seg
    st["takes"] += 1
    st["piece"]["step"] += 1

    def put(line: str, card: bool = False) -> None:
        if card:
            ev.put(t="line", who=WHO[start_key], seg=seg, text=line, card=True)
        else:
            ev.put(t="line", who=WHO[start_key], seg=seg, text=line)
        stats["lines"] += 1
        if on_line is not None:
            on_line(line)

    def reset(card: bool = False, code: bool = False) -> None:
        ev.put(t="reset", who=WHO[start_key], seg=seg, card=card, code=code)

    def desk(code: str, old: str | None = None) -> None:
        """左の列: 全体図（1行=棒）と拡大窓。old を渡すと、変わった行に色を付けて拡大窓をその最後に合わせる。
        拡大窓の字（display_line）は Rust 側でヒューズに通す。"""
        code = code or ""
        spans = changed_spans(old, code) if old is not None else []
        lines = code.split("\n") if code else []
        ev.put(t="desk", who=WHO[start_key], seg=seg,
               meta=f"{code_line_count(code)}:{sum(b - a for a, b in spans)}",
               mark=",".join(f"{a}-{b}" for a, b in spans), shape=code_shape(code))
        end = min(spans[-1][1] if spans else len(lines), DESK_LINES_MAX)
        for i in range(max(0, end - DESK_ZOOM_LINES), end):
            t = cc.display_line(lines[i])
            if t:
                ev.put(t="code", who=WHO[start_key], seg=seg, m=f"{line_shape(lines[i])[0]}:0:{i}:0", text=t)

    def code_live(text: str) -> None:
        """書いとる途中の1行: 全体図に棒を1本足し、拡大窓に字を出す。"""
        ind, ln = line_shape(text)
        ev.put(t="code", who=WHO[start_key], seg=seg, m=f"{ind}:{ln}:0:1", text=cc.display_line(text))

    def show_card(piece: dict, status: str, missing=()) -> None:
        reset(card=True)
        for ln in card_rows(piece, status, missing):
            put(ln, card=True)

    def ask(key: str, system: str, user: str, tokens: int, route, ask_timeout: float | None = None,
            stream_lines: int | None = None, task_key: str = "code") -> None:
        url, model, gate = brains[key]
        stt: dict = {}
        to = timeout if ask_timeout is None else ask_timeout
        ml = COOP_STREAM_LINES if stream_lines is None else stream_lines
        t0 = time.monotonic()
        got_any = False
        try:
            for line in streamer(url, model, system, user, tokens, to, stt, should_stop, gate,
                                 sp.DRAW_SLOT.get(key), grace, max_lines=ml):
                got_any = True
                route(line)
        except (urllib.error.URLError, OSError, TimeoutError):
            if on_timeout:
                try:
                    on_timeout(key, task_key, time.monotonic() - t0)
                except Exception:
                    pass
            raise
        elapsed = time.monotonic() - t0
        if on_timeout and not got_any and not should_stop() and (stt.get("timeout") or elapsed >= to * 0.9):
            try:
                on_timeout(key, task_key, elapsed)
            except Exception:
                pass
        record_tok_s(st["piece"], key, stt)
        out_toks = (stt.get("timings") or {}).get("predicted_n") or stt.get("tokens") or 0
        mt.record_tokens(work, key, out_toks)

    cur_coder = piece_coder(st["piece"]) if st.get("phase") == "build" else ""
    ev.put(t="start", who=WHO[start_key], seg=seg, vb=f"{subj.viewbox[0]} {subj.viewbox[1]}", subject=subj.header_en,
           label_ja=subj.label_ja(), label_en=subj.label_en(), fmt="coop", coder=cur_coder)
    desk(st["piece"].get("code") or "")
    ok = True
    result = None
    piece = st["piece"]
    # 途中の作品に last_grew_at が無い（この欄を足す前の状態）ときは、いまから7分数える。
    # started_at だけ見ると、再開した瞬間に締まってしまう。
    if st["phase"] == "build":
        note_browser_status(work, piece)
        if not _valid_ts(piece.get("last_grew_at")):
            piece["last_grew_at"] = time.time()
            save_state(work, st)
    try:
        if st["phase"] == "goal":
            result = _goal_take(st, work, ask, put, reset, show_card, should_stop, stats)
            ok = result in ("goal", "goal_fail")
        else:
            if should_stop():
                ok = False
            elif (why := should_close(piece)):
                piece["close_why"] = why
                put(">> DONE: " + ({
                    "time": "time cap",
                    "complete": "visual & line goal met",
                }.get(why, "line goal met, repeated fumbles")))
                result = "complete"
                stats["theme"] = piece["theme"]
                stats["title_ja"] = piece.get("title_ja") or ""
                stats["done_ja"] = piece.get("done_ja") or ""
                stats["line_target"] = piece_line_target(piece)
                stats["code_lines"] = code_line_count(piece.get("code") or "")
                stats["close_why"] = why
                stats["tok_s"] = piece_tok_s(piece)
                finish_piece(work, st, "complete")
            else:
                n = piece["turn"] + 1
                empty = not (piece.get("code") or "").strip()
                endless = bool(piece.get("endless"))
                arena_mode = bool(piece.get("arena"))
                if arena_mode and ca.heal_legacy_arena_piece(piece):
                    save_state(work, st)
                    heal_module(work, st)
                auto_layers_mode = (not arena_mode) and piece.get("layers_mode") == "auto"
                auto_layer_design = auto_layers_mode and not piece.get("layer_plan")
                auto_layer_target = (
                    cl.target_layer_for_turn(piece.get("layer_plan") or [], piece.get("turn") or 0)
                    if (auto_layers_mode and not auto_layer_design)
                    else None
                )
                split_mode = False if (arena_mode or auto_layers_mode) else bool(piece.get("split"))
                series_split = bool((split_mode or arena_mode or auto_layers_mode) and int(piece.get("max_turns") or 0) > 0)
                live_arena_stats = ca.read_arena_stats(work) if arena_mode else None
                arena_phase, arena_target = (
                    ca.target_module_for_turn(piece, live_stats=live_arena_stats) if arena_mode else ("", "")
                )
                arena_stats_note = (
                    ca.format_arena_stats_for_prompt(live_arena_stats, arena_target) if arena_mode else ""
                )
                if arena_mode:
                    hof_banner = ca.format_hall_of_fame_banner(work)
                    scout = ca.format_champion_scouting_for_prompt(work, arena_target)
                    extra_hdr = "\n".join(x for x in (hof_banner, scout) if x)
                    if extra_hdr:
                        arena_stats_note = (extra_hdr + "\n" + arena_stats_note).strip()
                coder = piece_coder(piece)
                if arena_mode and arena_target == "fighter2" and not tiny_robo:
                    # 青コーナー AI は PC がコーディング可能モデルなら PC 本人が直接実装する
                    coder = "robo"
                reviewer = PARTNER[coder]
                coder_name, rev_name = WHO[coder], WHO[reviewer]
                note = browser_note(work, piece.get("code") or "")
                if note:
                    cm.record_failure(work, piece.get("theme") or "", "browser_error", note, source="chrome")
                    import quark_chronicle as qc
                    qc.get_chronicle(work).append_fumble(piece.get("theme") or "", "browser_error", note[:72])
                # -- reviewer talks (does not write code) --
                pc_p = OpinionParser()
                reset(code=True)
                for ln in head_rows(piece):
                    put(ln)
                if arena_mode and arena_phase == "battle" and piece.get("arena_phase") != "battle":
                    piece["engine_locked_turn"] = int(piece.get("turn") or 0)
                    stats["arena_milestone"] = "engine_locked"
                    put("# === ARENA ENGINE LOCKED! PHASE 2: AI BATTLE BEGINS! ===")
                    import quark_chronicle as qc
                    qc.get_chronicle(work).append_code_diff(
                        piece.get("theme") or "", "arena:lock",
                        "engine.js LOCKED — Red(Mac) vs Blue(PC) AI battle begins!",
                        lines=code_line_count(piece.get("code") or ""),
                    )
                if arena_mode:
                    piece["arena_phase"] = arena_phase
                    stats["split_target"] = f"arena:{arena_phase}:{arena_target}"
                put(f"# cycle {n}: {rev_name} talks")

                def route_pc(line, _p=pc_p):
                    for kind, text in _p.feed(line):
                        if kind == "jab":
                            put("# JAB: " + text)
                        elif kind == "missing":
                            put("# MISSING " + text)
                        elif kind == "pick":
                            put("# PICK: " + text)

                is_martial_starter = str(piece.get("starter") or "sumo").strip().lower() != "sumo"
                default_logic = cs.MARTIAL_STARTER_LOGIC if is_martial_starter else cs.STARTER_LOGIC
                default_visual = cs.MARTIAL_STARTER_VISUAL if is_martial_starter else cs.STARTER_VISUAL
                if split_mode and (
                    not (piece.get("shader_code") or "").strip()
                    or cs.has_constant_center_glow_shader(piece.get("shader_code") or "")
                ):
                    # 稼働中の 2層 split 作品、または旧来の常時中央発光シェーダーをそのまま無停止クリーンアップ
                    piece["shader_code"] = cs.STARTER_SHADER
                    piece["code"] = cs.bundle_split(
                        piece.get("logic_code") or default_logic,
                        piece.get("visual_code") or default_visual,
                        piece["shader_code"],
                    )
                    save_state(work, st)
                split_target = cs.target_module_for_turn(piece.get("turn") or 0, has_shader=True) if split_mode else ""
                if split_mode:
                    stats["split_target"] = split_target
                if tiny_robo and reviewer == "robo":
                    if not empty and lines_met(piece) and not piece.get("browser_broken") and not note and not endless and not series_split:
                        pc_res = {"jab": "", "missing": [], "none": True, "pick": 0,
                                  "pick_text": "", "add": [], "fumble": False}
                    else:
                        if arena_mode:
                            if arena_target == "spec":
                                hint = "[spec] design a hype martial-arts coding battle system where smarter fighter AI algorithms genuinely crush button-mashers"
                            else:
                                a_pool = {
                                    "engine": ca.DESIGN_ENGINE_HINTS,
                                    "visual": ca.DESIGN_VISUAL_HINTS,
                                    "shader": ca.DESIGN_SHADER_HINTS,
                                    "fighter1": ca.BATTLE_FIGHTER1_HINTS,
                                    "fighter2": ca.BATTLE_FIGHTER2_HINTS,
                                }[arena_target]
                                hint = f"[{arena_phase}:{arena_target}.js] " + a_pool[(n - 1) % len(a_pool)]
                        elif auto_layer_design:
                            hint = cl.AUTO_LAYERS_PROMPT_JA
                        elif auto_layers_mode and auto_layer_target is not None:
                            hint = f"[layer:{auto_layer_target['name']}] deepen realism, lighting, materials and motion for {auto_layer_target.get('role','')}"
                        elif split_mode:
                            l_hints = cs.MARTIAL_LOGIC_HINTS if is_martial_starter else cs.LOGIC_HINTS
                            v_hints = cs.MARTIAL_VISUAL_HINTS if is_martial_starter else cs.VISUAL_HINTS
                            pool = {"logic": l_hints, "visual": v_hints, "shader": cs.SHADER_HINTS}[split_target]
                            hint = f"[{split_target}.js] " + pool[((n - 1) // 3) % len(pool)]
                        elif endless:
                            hint = _ENDLESS_POLISH_HINTS[(n - 1) % len(_ENDLESS_POLISH_HINTS)]
                        else:
                            hint = "layer more luminous motion and polish"
                        pc_res = {"jab": "", "missing": [hint], "none": False,
                                  "pick": 1, "pick_text": hint, "add": [], "fumble": False}
                else:
                    try:
                        if arena_mode:
                            rev_sys = ca.arena_reviewer_system(rev_name, coder_name, arena_phase, arena_target)
                            rev_usr = ca.arena_reviewer_user(
                                piece, arena_phase, arena_target, note=note, stats_note=arena_stats_note,
                            )
                        else:
                            rev_sys = pc_system(rev_name, coder_name)
                            rev_usr = pc_user(
                                piece, note,
                                diversity_note="" if (arena_mode or split_mode) else _visual_diversity_note(work, st.get("n") or 0),
                            )
                        ask(reviewer, rev_sys, rev_usr, PC_TOKENS, route_pc,
                            ask_timeout=min(timeout, PC_TIMEOUT), task_key="review")
                    except (urllib.error.URLError, OSError, TimeoutError):
                        pass
                    pc_res = pc_p.result()
                    if pc_res["fumble"]:
                        put(f"!! {rev_name} fumbled: nothing usable")
                cyc_den = "INF" if endless else str(int(piece.get("max_turns") or MAX_TURNS))
                if pc_res["none"] and not empty and not endless and not series_split:
                    status = f"cycle {n}/{cyc_den} {rev_name}: NOTHING MISSING"
                    marks = []
                else:
                    status = f"cycle {n}/{cyc_den} {rev_name}: {len(pc_res['missing'])} missing"
                    marks = [(">>" if i == pc_res["pick"] else "  ", f"{i}. {m}")
                             for i, m in enumerate(pc_res["missing"], 1)]
                show_card(piece, status, marks)
                empty = not (piece.get("code") or "").strip()
                if should_stop():
                    ok = False
                else:
                    # 行の目標を満たして reviewer が NONE なら、coder には聞かずに完成（特別企画 endless / series では終了しない）
                    if pc_res.get("none") and not empty and lines_met(piece) and not endless and not series_split:
                        mac_res = {"comment": "", "agree": True, "missing": [], "none": False, "pick": 0,
                                   "pick_text": "", "add": [], "code": None, "fumble": False, "reason": ""}
                        finishing = True
                    else:
                        finishing = False
                    if not finishing:
                        # -- coder writes new code --
                        mac_p = WriteParser()
                        reset(code=True)
                        for ln in head_rows(piece, marks):
                            put(ln)
                        put(f"# cycle {n}: {coder_name} edits")
                        desk(piece.get("code") or "")
                        shown = {"code": 0}

                        def route_mac(line, _p=mac_p, _shown=shown):
                            for kind, text in _p.feed(line):
                                if kind == "comment":
                                    put("# COMMENT: " + text)
                                elif kind == "idea":
                                    put("# IDEA: " + text)
                                elif kind == "agree":
                                    put("# AGREE: " + text)
                                elif kind == "pick":
                                    put("# PICK: " + text)
                                elif kind == "hunk":
                                    put("# " + text)
                                elif kind == "code":
                                    code_live(text)
                                    t = cc.display_line(text)
                                    if not t:
                                        continue
                                    _shown["code"] += 1
                                    if _shown["code"] <= SHOW_CODE_LINES:
                                        put("+ " + t)
                                    elif _shown["code"] == SHOW_CODE_LINES + 1:
                                        put("+ ...")

                        mac_note = cv.visual_hint(work, piece)
                        # On auto_layer_design (turn 1 subject invention), do NOT inject past ideas from
                        # coop_memory — they echo-chamber the model back into the exact same subject (e.g. wheat field).
                        mem_note = "" if auto_layer_design else cm.prompt_block(work)
                        if not arena_mode and not split_mode:
                            div_note = _visual_diversity_note(work, st.get("n") or 0)
                            if div_note:
                                mem_note = (div_note + "\n\n" + mem_note).strip() if mem_note else div_note
                        if is_tiny_model(robo_model) and isinstance(robo_entry, (tuple, list)) and len(robo_entry) >= 2:
                            import quark_chronicle as qc
                            recalled = qc.get_chronicle(work).recall_coop_idea(
                                str(robo_entry[0]), robo_model, piece.get("theme") or "",
                            )
                            if recalled:
                                put("# PC 256K-MEM: " + recalled)
                                mem_note = (mem_note + "\n" if mem_note else "") + (
                                    "--- PC's 256K-Memory Remix Idea Summoned from Earlier Stream ---\n- " + recalled
                                )
                        duo_banter = read_duo_chatter(work)
                        if duo_banter:
                            mem_note = (mem_note + "\n" if mem_note else "") + (
                                "--- Live Manzai Banter & Promises on Air (weave fun visual ideas into code if fitting) ---\n"
                                + "\n".join(f"- {b}" for b in duo_banter)
                            )
                        chatter = read_mac_chatter(work) if coder == "robo" else []
                        turn_budget = turn_edit_budget(piece.get("turn") or 0)
                        if split_mode or arena_mode or auto_layers_mode:
                            mac_stream_cap = SPLIT_STREAM_LINES
                            code_tokens = SPLIT_MAC_TOKENS
                        else:
                            mac_stream_cap = min(COOP_STREAM_LINES, turn_budget + 24) if turn_budget < MAC_EDIT_LINES else COOP_STREAM_LINES
                            code_tokens = PC_CODE_TOKENS if coder == "robo" else MAC_TOKENS
                        arena_spec_lines: list[str] = []
                        auto_layer_design_lines: list[str] = []
                        if arena_mode and arena_target == "spec":
                            put("# ARENA PHASE 1 (DESIGN): drafting self-designed battle system spec")

                            def route_spec(line, _buf=arena_spec_lines):
                                _buf.append(line)
                                s = line.strip()
                                if s and len(_buf) <= 12:
                                    put("# SPEC: " + ascii_line(s, 68))

                            ask(coder, ca.spec_design_system(coder_name, rev_name),
                                ca.spec_design_user(
                                    piece, mem_note=mem_note,
                                    stats_note=ca.format_arena_stats_for_banter(live_arena_stats),
                                ),
                                1200, route_spec, stream_lines=60, task_key="code")
                            mac_res = {"comment": "", "agree": True, "missing": [], "none": False,
                                       "pick": 1, "pick_text": "arena spec", "add": [], "code": None,
                                       "fumble": False, "reason": "", "lines": []}
                        elif arena_mode:
                            put(f"# ARENA {arena_phase.upper()}: editing {arena_target}.js ({coder_name})")
                            arena_banter = ca.format_arena_stats_for_banter(live_arena_stats)
                            if arena_banter:
                                put("# " + ascii_line(arena_banter, 68))
                                write_duo_chatter(work, "Arena", arena_banter)
                                import quark_chronicle as qc
                                qc.get_chronicle(work).append_code_diff(
                                    piece.get("theme") or "", "arena:score", arena_banter,
                                    lines=code_line_count(piece.get("code") or ""),
                                )
                            cam_note = cs.analyze_live_frame(work) if arena_target in ("visual", "shader") else ""
                            if cam_note:
                                put("# CAM: " + ascii_line(cam_note, 68))
                            user_msg = ca.arena_user_prompt(
                                piece, arena_phase, arena_target, pc_res.get("pick_text") or "",
                                coder_label=coder_name, note=mac_note, mem_note=mem_note,
                                camera_note=cam_note, stats_note=arena_stats_note,
                            )
                            ask(coder, ca.arena_coder_system(coder_name, rev_name, arena_phase, arena_target),
                                user_msg, code_tokens, route_mac,
                                stream_lines=mac_stream_cap, task_key="code")
                            mac_res = mac_p.result(pc_res["missing"], bool(pc_res["none"] and not empty))
                        elif auto_layer_design:
                            put("# AUTO-LAYERS DESIGN: designing subject & layer architecture (JSON)")

                            def route_layer_design(line, _buf=auto_layer_design_lines):
                                _buf.append(line)
                                s = line.strip()
                                if s and len(_buf) <= 14:
                                    put("# PLAN: " + ascii_line(s, 68))

                            ask(coder, cl.design_system(coder_name, rev_name),
                                cl.design_user(piece, mem_note=mem_note),
                                700, route_layer_design, stream_lines=40, task_key="code")
                            mac_res = {"comment": "", "agree": True, "missing": [], "none": False,
                                       "pick": 1, "pick_text": "layer_plan", "add": [], "code": None,
                                       "fumble": False, "reason": "", "lines": []}
                        elif auto_layers_mode and auto_layer_target is not None:
                            lyr_nm = auto_layer_target["name"]
                            lyr_kind = auto_layer_target.get("kind") or "js"
                            stats["split_target"] = f"layer:{lyr_nm}"
                            put(f"# AUTO-LAYER ({lyr_nm}/{lyr_kind}): editing {lyr_nm}")
                            cam_note = cs.analyze_live_frame(work)
                            if cam_note:
                                put("# CAM: " + ascii_line(cam_note, 68))
                            _cur_l = code_line_count(piece.get("code") or "")
                            iot.write_trace(
                                work,
                                actor="MAC_CODE",
                                actor_label=f"{coder_name} Code 35B",
                                state="WORKING",
                                layer=lyr_nm.upper(),
                                turn=n,
                                max_turns=int(piece.get("max_turns") or MAX_TURNS),
                                lines=_cur_l,
                                title_ja=piece.get("title_ja") or piece.get("theme") or "",
                                in_ja=f"{lyr_nm}層 ({lyr_kind}) + {'画素解析 + ' if cam_note else ''}PC指摘",
                                in_en=f"layer:{lyr_nm} ({lyr_kind}) + {'pixel metrics + ' if cam_note else ''}PC hint",
                                out_ja=f"{lyr_nm}層のコードを執筆中...",
                                out_en=f"Writing layer {lyr_nm}...",
                                showcase_active=False,
                            )
                            user_msg = cl.layer_user_prompt(
                                piece, auto_layer_target, pc_res.get("pick_text") or "",
                                note=mac_note, mem_note=mem_note, camera_note=cam_note,
                            )
                            ask(coder, cl.layer_coder_system(coder_name, rev_name, auto_layer_target),
                                user_msg, code_tokens, route_mac,
                                stream_lines=mac_stream_cap, task_key="code")
                            mac_res = mac_p.result(pc_res["missing"], bool(pc_res["none"] and not empty))
                        elif split_mode:
                            put(f"# SPLIT 3-LAYER: editing {split_target}.js")
                            cam_note = cs.analyze_live_frame(work) if split_target in ("visual", "shader") else ""
                            if cam_note:
                                put("# CAM: " + ascii_line(cam_note, 68))
                            _cur_l = code_line_count(piece.get("code") or "")
                            _lyr_tag = split_target.upper()
                            _in_ja = f"{split_target}.js + {'画素解析 + ' if cam_note else ''}PC指摘"
                            _in_en = f"{split_target}.js + {'pixel metrics + ' if cam_note else ''}PC hint"
                            iot.write_trace(
                                work,
                                actor="MAC_CODE",
                                actor_label=f"{coder_name} Code 35B",
                                state="WORKING",
                                layer=_lyr_tag,
                                turn=n,
                                max_turns=int(piece.get("max_turns") or MAX_TURNS),
                                lines=_cur_l,
                                title_ja=piece.get("title_ja") or piece.get("theme") or "",
                                in_ja=_in_ja,
                                in_en=_in_en,
                                out_ja=f"{split_target}.js の差分コードを執筆中...",
                                out_en=f"Writing {split_target}.js edit...",
                                showcase_active=False,
                            )
                            user_msg = cs.split_user_prompt(
                                piece, split_target, pc_res.get("pick_text") or "",
                                note=mac_note, mem_note=mem_note, camera_note=cam_note,
                            )
                            ask(coder, mac_system(coder_name, rev_name),
                                user_msg, code_tokens, route_mac,
                                stream_lines=mac_stream_cap, task_key="code")
                            mac_res = mac_p.result(pc_res["missing"], bool(pc_res["none"] and not empty))
                        else:
                            user_msg = mac_user(piece, pc_res, mac_note, mem_note, chatter_lines=chatter)
                            ask(coder, mac_system(coder_name, rev_name),
                                user_msg, code_tokens, route_mac,
                                stream_lines=mac_stream_cap, task_key="code")
                            mac_res = mac_p.result(pc_res["missing"], bool(pc_res["none"] and not empty))
                        if coder == "robo" and not (arena_mode and arena_target == "spec"):
                            pc_reply = extract_code_reply(mac_res.get("lines") or [])
                            if pc_reply:
                                put("# PC // REPLY: " + pc_reply)
                                stats["pc_code_note"] = pc_reply
                        if mac_res.get("idea"):
                            cm.record_idea(work, piece.get("theme") or "", mac_res["idea"], turn=n)
                            stats["idea"] = mac_res["idea"]
                    if not finishing:
                        if arena_mode and arena_target == "spec":
                            raw_spec = "\n".join(arena_spec_lines)
                            ok_sp, rsn_sp = ca.validate_spec(raw_spec)
                            if ok_sp:
                                cleaned_spec = ca.clean_spec_text(raw_spec)
                                piece["arena_spec"] = cleaned_spec
                                spec_one = ca.summarize_spec_one_line(cleaned_spec, 115)
                                stats["arena_milestone"] = stats.get("arena_milestone") or "spec_ready"
                                stats["arena_spec_summary"] = spec_one
                                sp_lines = cleaned_spec.splitlines()
                                sm = f"Invented arena rules: {spec_one}" if spec_one else f"[arena:spec] {len(sp_lines)}L self-designed rules"
                                cur_code = piece.get("code") or ca.bundle_arena(
                                    piece.get("engine_code") or ca.STARTER_ENGINE,
                                    piece.get("fighter1_code") or ca.STARTER_FIGHTER1,
                                    piece.get("fighter2_code") or ca.STARTER_FIGHTER2,
                                    piece.get("visual_code") or ca.STARTER_VISUAL,
                                    piece.get("shader_code") or ca.STARTER_SHADER,
                                )
                                ed = {"ok": True, "code": cur_code, "summary": sm,
                                      "shown": [ascii_line(x, 68) for x in sp_lines[:SHOW_CODE_LINES]],
                                      "add": ["SPEC " + ascii_line(sm, 60)] + ["+ " + ascii_line(x, 68) for x in sp_lines[:SHOW_CODE_LINES]],
                                      "reason": "", "repaired": False, "feedback": None}
                            else:
                                ed = {"ok": False, "reason": rsn_sp or "arena_spec_invalid",
                                      "feedback": None, "explain": rsn_sp}
                        elif arena_mode:
                            mod_key = {
                                "engine": "engine_code",
                                "fighter1": "fighter1_code",
                                "fighter2": "fighter2_code",
                                "visual": "visual_code",
                                "shader": "shader_code",
                            }[arena_target]
                            old_mod = piece.get(mod_key) or ""
                            eng_c = piece.get("engine_code") or ca.STARTER_ENGINE
                            f1_c = piece.get("fighter1_code") or ca.STARTER_FIGHTER1
                            f2_c = piece.get("fighter2_code") or ca.STARTER_FIGHTER2
                            vis_c = piece.get("visual_code") or ca.STARTER_VISUAL
                            shd_c = piece.get("shader_code") or ca.STARTER_SHADER

                            def _try_arena_apply(res_obj: dict) -> dict:
                                lines_in = ca.sanitize_edit_lines(list(res_obj.get("lines") or []))
                                mode_in = res_obj.get("mode") or "edit"
                                if not any(x.strip() for x in lines_in):
                                    return {"ok": False, "reason": "no_edit", "feedback": None, "explain": "no_edit"}
                                try:
                                    new_mod, info = cc.apply_edit(old_mod, lines_in, mode_in)
                                    ok_a, bundled, rsn_a = ca.validate_arena_edit(
                                        arena_target, new_mod,
                                        engine_code=eng_c, fighter1_code=f1_c, fighter2_code=f2_c,
                                        visual_code=vis_c, shader_code=shd_c,
                                    )
                                    if ok_a:
                                        piece[mod_key] = new_mod
                                        shown_a = [cc.display_line(x) for x in info.get("added") or [] if cc.display_line(x)][:SHOW_CODE_LINES]
                                        sm = f"[{arena_phase}:{arena_target}.js] {len(new_mod.splitlines())}L (+{len(info.get('added') or [])} -{info.get('removed', 0)})"
                                        return {"ok": True, "code": bundled, "summary": sm, "shown": shown_a,
                                                "add": ["EDIT " + sm] + ["+ " + x for x in shown_a],
                                                "reason": "", "repaired": False, "feedback": None}
                                    return {"ok": False, "reason": rsn_a or "arena_reject", "feedback": None, "explain": rsn_a}
                                except cc.EditError as e_a:
                                    return {"ok": False, "reason": str(e_a)[:48], "feedback": None, "explain": str(e_a)}

                            ed = _try_arena_apply(mac_res)
                            if not ed["ok"] and ed["reason"] != "no_edit" and use_self_review and not should_stop() and mac_res.get("lines"):
                                put(f"# ARENA SELF-REVIEW ({arena_target}.js): fixing " + ed["reason"])
                                rev_p = WriteParser()
                                rev_shown = {"code": 0}
                                fix_note = f"Your previous edit to {arena_target}.js was rejected: {ed['reason']}. Fix the exact issue and output a clean CODE: or EDIT: (with exact line numbers, NO line-number prefixes inside code) for {arena_target}.js only."
                                try:
                                    ask(coder, ca.arena_coder_system(coder_name, rev_name, arena_phase, arena_target),
                                        ca.arena_user_prompt(
                                            piece, arena_phase, arena_target, fix_note,
                                            coder_label=coder_name, note=mac_note, mem_note=mem_note,
                                            stats_note=arena_stats_note,
                                        ),
                                        code_tokens, lambda ln, _p=rev_p, _s=rev_shown: route_mac(ln, _p=_p, _shown=_s),
                                        stream_lines=mac_stream_cap, task_key="self_review")
                                    rev_res = rev_p.result(pc_res["missing"], False)
                                    if rev_res.get("lines"):
                                        ed2 = _try_arena_apply(rev_res)
                                        if ed2["ok"]:
                                            mac_res = rev_res
                                            ed = ed2
                                except (urllib.error.URLError, OSError, TimeoutError):
                                    pass
                        elif auto_layer_design:
                            raw_plan = "\n".join(auto_layer_design_lines)
                            subj, plan = cl.parse_layer_plan(raw_plan)
                            piece["subject"] = subj
                            piece["layer_plan"] = plan
                            piece["layer_codes"] = cl.init_layer_codes(plan, subj)
                            plan_names = " / ".join(x["name"] for x in plan)
                            sm = f"[layers:auto] {subj} ({plan_names})"
                            # Keep previous working canvas on screen until layer 1 actually draws something (avoid black flash)
                            keep_code = piece.get("code") or st.get("last_code") or cl.bundle_auto_layers(plan, piece["layer_codes"])
                            ed = {"ok": True, "code": keep_code, "summary": sm,
                                  "shown": [f"{x['name']} ({x['kind']}): {x['role']}" for x in plan][:SHOW_CODE_LINES],
                                  "add": ["PLAN " + ascii_line(sm, 60)] + [f"+ {x['name']}: {ascii_line(x['role'], 54)}" for x in plan],
                                  "reason": "", "repaired": False, "feedback": None}
                        elif auto_layers_mode and auto_layer_target is not None:
                            lyr_nm = auto_layer_target["name"]
                            plan = piece.get("layer_plan") or cl.DEFAULT_PLAN
                            lcodes = dict(piece.get("layer_codes") or {})
                            old_lyr = lcodes.get(lyr_nm) or cl.starter_code_for_layer(auto_layer_target, piece.get("subject") or "")

                            def _try_auto_layer_apply(res_obj: dict) -> dict:
                                lines_in = cl.sanitize_layer_edit_lines(list(res_obj.get("lines") or []))
                                mode_in = res_obj.get("mode") or "edit"
                                if not any(x.strip() for x in lines_in):
                                    return {"ok": False, "reason": "no_edit", "feedback": None, "explain": "no_edit"}
                                try:
                                    new_lyr, info = cc.apply_edit(old_lyr, lines_in, mode_in)
                                    if auto_layer_target.get("kind") == "shader":
                                        new_lyr = cl.normalize_shader_layer(new_lyr)
                                    else:
                                        old_ne = code_line_count(old_lyr)
                                        new_ne = code_line_count(new_lyr)
                                        if (
                                            old_ne >= 45
                                            and new_ne + 8 < old_ne
                                            and not piece.get("browser_broken")
                                            and not lines_met(piece)
                                        ):
                                            rsn_sh = f"layer_shrunk({new_ne}<{old_ne})_use_EDIT_hunks_to_grow_toward_{piece_line_target(piece)}L"
                                            return {"ok": False, "reason": rsn_sh[:56], "feedback": None, "explain": rsn_sh}
                                    ok_l, bundled, rsn_l = cl.validate_layer_edit(plan, lyr_nm, new_lyr, lcodes)
                                    if ok_l:
                                        lcodes[lyr_nm] = new_lyr
                                        piece["layer_codes"] = lcodes
                                        shown_l = [cc.display_line(x) for x in info.get("added") or [] if cc.display_line(x)][:SHOW_CODE_LINES]
                                        sm = f"[layer:{lyr_nm}] {len(new_lyr.splitlines())}L (+{len(info.get('added') or [])} -{info.get('removed', 0)})"
                                        return {"ok": True, "code": bundled, "summary": sm, "shown": shown_l,
                                                "add": ["EDIT " + sm] + ["+ " + x for x in shown_l],
                                                "reason": "", "repaired": False, "feedback": None}
                                    return {"ok": False, "reason": rsn_l or "layer_reject", "feedback": None, "explain": rsn_l}
                                except cc.EditError as e_l:
                                    return {"ok": False, "reason": str(e_l)[:48], "feedback": None, "explain": str(e_l)}

                            ed = _try_auto_layer_apply(mac_res)
                            if not ed["ok"] and ed["reason"] != "no_edit" and use_self_review and not should_stop() and mac_res.get("lines"):
                                put(f"# LAYER SELF-REVIEW ({lyr_nm}): fixing " + ed["reason"])
                                rev_p = WriteParser()
                                rev_shown = {"code": 0}
                                fix_note = f"Your previous edit to layer `{lyr_nm}` was rejected: {ed['reason']}. Fix the exact issue and output clean EDIT: (with exact @@ line numbers, NO line-number prefixes) or CODE: for `{lyr_nm}` only."
                                try:
                                    ask(coder, cl.layer_coder_system(coder_name, rev_name, auto_layer_target),
                                        cl.layer_user_prompt(piece, auto_layer_target, fix_note, note=mac_note, mem_note=mem_note),
                                        code_tokens, lambda ln, _p=rev_p, _s=rev_shown: route_mac(ln, _p=_p, _shown=_s),
                                        stream_lines=mac_stream_cap, task_key="self_review")
                                    rev_res = rev_p.result(pc_res["missing"], False)
                                    if rev_res.get("lines"):
                                        ed2 = _try_auto_layer_apply(rev_res)
                                        if ed2["ok"]:
                                            mac_res = rev_res
                                            ed = ed2
                                except (urllib.error.URLError, OSError, TimeoutError):
                                    pass
                        elif split_mode:
                            mod_key = {"logic": "logic_code", "visual": "visual_code", "shader": "shader_code"}[split_target]
                            old_mod = piece.get(mod_key) or ""
                            logic_c = piece.get("logic_code") or default_logic
                            vis_c = piece.get("visual_code") or default_visual
                            shd_c = piece.get("shader_code") or cs.STARTER_SHADER
                            def _try_split_apply(res_obj: dict) -> dict:
                                lines_in = list(res_obj.get("lines") or [])
                                mode_in = res_obj.get("mode") or "edit"
                                if not any(x.strip() for x in lines_in):
                                    return {"ok": False, "reason": "no_edit", "feedback": None, "explain": "no_edit"}
                                try:
                                    new_mod, info = cc.apply_edit(old_mod, lines_in, mode_in)
                                    if split_target == "logic":
                                        ok_sp, bundled, rsn_sp = cs.validate_module_edit("logic", new_mod, vis_c, shd_c)
                                    elif split_target == "visual":
                                        ok_sp, bundled, rsn_sp = cs.validate_module_edit("visual", new_mod, logic_c, shd_c)
                                    else:
                                        ok_sp, bundled, rsn_sp = cs.validate_module_edit("shader", new_mod, logic_c, vis_c)
                                    if ok_sp:
                                        piece[mod_key] = new_mod
                                        shown_sp = [cc.display_line(x) for x in info.get("added") or [] if cc.display_line(x)][:SHOW_CODE_LINES]
                                        sm = f"[{split_target}.js] {len(new_mod.splitlines())}L (+{len(info.get('added') or [])} -{info.get('removed', 0)})"
                                        return {"ok": True, "code": bundled, "summary": sm, "shown": shown_sp,
                                                "add": ["EDIT " + sm] + ["+ " + x for x in shown_sp],
                                                "reason": "", "repaired": False, "feedback": None}
                                    return {"ok": False, "reason": rsn_sp or "split_reject", "feedback": None, "explain": rsn_sp}
                                except cc.EditError as e_sp:
                                    return {"ok": False, "reason": str(e_sp)[:48], "feedback": None, "explain": str(e_sp)}

                            ed = _try_split_apply(mac_res)
                            if not ed["ok"] and ed["reason"] != "no_edit" and use_self_review and not should_stop() and mac_res.get("lines"):
                                put(f"# SPLIT SELF-REVIEW ({split_target}.js): fixing " + ed["reason"])
                                rev_p = WriteParser()
                                rev_shown = {"code": 0}
                                fix_note = f"Your previous edit to {split_target}.js was rejected: {ed['reason']}. Fix the exact issue and output a clean EDIT: or CODE: for {split_target}.js only."
                                try:
                                    ask(coder, mac_system(coder_name, rev_name),
                                        cs.split_user_prompt(piece, split_target, fix_note, note=mac_note, mem_note=mem_note),
                                        code_tokens, lambda ln, _p=rev_p, _s=rev_shown: route_mac(ln, _p=_p, _shown=_s),
                                        stream_lines=mac_stream_cap, task_key="self_review")
                                    rev_res = rev_p.result(pc_res["missing"], False)
                                    if rev_res.get("lines"):
                                        ed2 = _try_split_apply(rev_res)
                                        if ed2["ok"]:
                                            mac_res = rev_res
                                            ed = ed2
                                except (urllib.error.URLError, OSError, TimeoutError):
                                    pass
                        else:
                            allow_rw = bool(piece.get("browser_broken")) and int(piece.get("turn") or 0) >= cv.BROKEN_REWRITE_TURNS
                            allow_eq = endless and code_line_count(piece.get("code") or "") >= 480
                            ed = edit_code(piece.get("code") or "", mac_res, salvage=True, allow_rewrite=allow_rw,
                                           allow_equal_replace=allow_eq)
                            if not ed["ok"] and ed["reason"] not in ("no_edit", "too_long"):
                                first_snip = next((x.strip() for x in (mac_res.get("lines") or []) if x.strip() and not x.strip().startswith("@@")), "")
                                cm.record_failure(work, piece.get("theme") or "", ed["reason"], ed.get("explain") or "", snippet=first_snip, source="python")
                                # 失敗ログを踏まえた提出前の見直し（self-review）を1回だけ実行（PC 側は低速で2分超えになるため省略）
                                if use_self_review and coder != "robo" and not should_stop() and mac_res.get("lines"):
                                    put("# SELF-REVIEW: fixing " + ed["reason"])
                                    rev_p = WriteParser()
                                    rev_shown = {"code": 0}
                                    try:
                                        ask(coder, mac_system(coder_name, rev_name),
                                            cm.review_user(piece, mac_res["lines"], mac_res.get("mode") or "edit",
                                                           ed["reason"], ed.get("explain") or "", work=work, budget=turn_budget),
                                            MAC_TOKENS, lambda ln, _p=rev_p, _s=rev_shown: route_mac(ln, _p=_p, _shown=_s),
                                            stream_lines=mac_stream_cap, task_key="self_review")
                                        rev_res = rev_p.result(pc_res["missing"], bool(pc_res["none"] and not empty))
                                        if rev_res.get("idea"):
                                            cm.record_idea(work, piece.get("theme") or "", rev_res["idea"], turn=n)
                                            stats["idea"] = rev_res["idea"]
                                        if rev_res.get("lines"):
                                            ed2 = edit_code(piece.get("code") or "", rev_res, salvage=True, allow_rewrite=allow_rw,
                                                            allow_equal_replace=allow_eq)
                                            if ed2["ok"]:
                                                mac_res = rev_res
                                                ed = ed2
                                            else:
                                                cm.record_failure(work, piece.get("theme") or "", ed2["reason"], ed2.get("explain") or "", source="python")
                                    except (urllib.error.URLError, OSError, TimeoutError):
                                        pass
                        desk(ed["code"] if ed["ok"] else piece.get("code") or "",
                             (piece.get("code") or "") if ed["ok"] else None)
                        import quark_chronicle as qc
                        if ed["ok"]:
                            mac_res.update(code=ed["code"], add=ed["add"], fumble=False,
                                           repaired=bool(ed.get("repaired")),
                                           salvage_feedback=ed.get("feedback"))
                            stats["edit_summary"] = ed["summary"]
                            put("# EDIT: " + ed["summary"])
                            _new_lines = code_line_count(ed["code"])
                            if split_mode:
                                _lyr_u = split_target.upper()
                            elif arena_mode:
                                _lyr_u = arena_target.upper()
                            elif auto_layer_design:
                                _lyr_u = "DESIGN"
                            elif auto_layers_mode and auto_layer_target is not None:
                                _lyr_u = str(auto_layer_target.get("name") or "layer").upper()
                            else:
                                _lyr_u = "PIECE"
                            _m_d = re.search(r"\(\+\d+(?:\s*-\d+)?\)", ed["summary"] or "")
                            _d_tag = _m_d.group(0).strip("()") if _m_d else f"{_new_lines}L"
                            iot.write_trace(
                                work,
                                actor="MAC_CODE",
                                actor_label=f"{coder_name} Code 35B",
                                state="DONE",
                                layer=_lyr_u,
                                turn=n,
                                max_turns=int(piece.get("max_turns") or MAX_TURNS),
                                lines=_new_lines,
                                title_ja=piece.get("title_ja") or piece.get("theme") or "",
                                out_ja=f"{_lyr_u} 反映OK ({_d_tag} / 計{_new_lines}行)",
                                out_en=f"{_lyr_u} applied ({_d_tag} / {_new_lines}L)",
                                updated_badge=f"{_lyr_u} {_d_tag}",
                                mark_updated=True,
                                showcase_active=False,
                            )
                            qc.get_chronicle(work).append_code_diff(
                                piece.get("theme") or "",
                                f"arena:{arena_phase}:{arena_target}" if arena_mode else (split_target if split_mode else "piece"),
                                ed["summary"],
                                lines=_new_lines,
                            )
                        else:
                            mac_res.update(code=None, add=[], fumble=True, reason=ed["reason"],
                                           feedback=ed.get("feedback"))
                            put("!! Mac fumbled: nothing usable" if ed["reason"] == "no_edit"
                                else "!! edit rejected: " + ed["reason"] + " (the picture stays)")
                            iot.write_trace(
                                work,
                                actor="MAC_CODE",
                                actor_label=f"{coder_name} Code 35B",
                                state="RETRY",
                                out_ja=f"検品NG: {str(ed['reason'])[:22]} (画面維持)",
                                out_en=f"Rejected: {str(ed['reason'])[:24]} (kept)",
                            )
                            qc.get_chronicle(work).append_fumble(
                                piece.get("theme") or "",
                                ed["reason"],
                                str(ed.get("explain") or "")[:72],
                            )
                    pick = mac_res["pick"] or pc_res["pick"]
                    if finishing:
                        status = f"cycle {n}/{cyc_den} Mac agrees: NOTHING MISSING"
                        marks = []
                    elif pc_res["none"] and not empty and not endless and not series_split:
                        status = f"cycle {n}/{cyc_den} Mac: not done yet"
                        marks = []
                    else:
                        status = f"cycle {n}/{cyc_den} {coder_name} " + ("edits" if not mac_res["fumble"] else "fumbled")
                        marks = [(">>" if i == pick else "  ", f"{i}. {m}")
                                 for i, m in enumerate(pc_res["missing"], 1)]
                    out = apply_cycle(piece, pc_res, mac_res)
                    stats["turns"] += 1
                    if piece.get("last_on_screen"):
                        stats["edit_added"] = list(piece.get("last_on_screen") or [])[:16]
                    stats["title_ja"] = piece.get("title_ja") or stats.get("title_ja") or ""
                    stats["code_lines"] = code_line_count(piece.get("code") or "")
                    show_card(piece, status, marks)
                    save_state(work, st)
                    if endless and piece.get("code") and piece["turn"] % 10 == 0:
                        try:
                            ad = coop_dir(work) / "archive"
                            ad.mkdir(parents=True, exist_ok=True)
                            (ad / f"special-{int(st.get('n') or 0):03d}-cycle-{piece['turn']:03d}.js").write_text(
                                piece["code"].rstrip("\n") + "\n", encoding="utf-8",
                            )
                        except OSError:
                            pass
                    if piece.get("code"):
                        heal_module(work, st)    # 検査に通ったコードだけ、状態を書いた後に転写
                    stats["summary_ja"] = cc.summary_ja(piece.get("code") or "")
                    if out:
                        why = piece.get("close_why") or ""
                        if arena_mode:
                            final_stats = ca.read_arena_stats(work) or live_arena_stats
                            hof = ca.record_hall_of_fame(work, piece, final_stats)
                            verdict = ca.crown_season_verdict_ja(
                                final_stats,
                                lap=int(piece.get("lap") or 1),
                                belt_record=hof,
                            )
                            stats["arena_verdict_ja"] = verdict
                            put(">> SEASON FINALE: " + ascii_line(verdict, 60))
                        elif out == "complete":
                            put(">> DONE: " + ({
                                "time": "time cap",
                                "fumbles": "line goal met, repeated fumbles",
                            }.get(why, "PC said NONE, line goal met")))
                        else:
                            put("!! cycle cap: the MC closes this piece")
                        result = out
                        stats["theme"] = piece["theme"]
                        stats["title_ja"] = piece.get("title_ja") or ""
                        stats["done_ja"] = piece.get("done_ja") or ""
                        stats["line_target"] = piece_line_target(piece)
                        stats["close_why"] = why
                        finish_piece(work, st, out)
                    else:
                        result = "turns" if ok else None

    except (urllib.error.URLError, OSError, ValueError, KeyError):
        ok = False
    if result is None and not ok:
        result = "stopped"
    if result:
        st["last_coop_result"] = result
    stats.update(ok=ok, result=result, theme=stats.get("theme") or piece.get("theme") or st["piece"].get("theme"),
                 turn=piece["turn"], phase_after=st["phase"], n=st["n"])
    if result == "complete":
        stats["tok_s"] = piece_tok_s(piece)
    retro = None
    if result in ("complete", "cap"):
        retro = cm.record_retrospective(
            work, piece, result,
            close_why=stats.get("close_why") or piece.get("close_why") or "",
            code_lines=stats.get("code_lines") or code_line_count(piece.get("code") or ""),
            tok_s=stats.get("tok_s") or {},
        )
    subj.outcome = {"result": result, "theme": stats["theme"], "turn": stats["turn"], "max_turns": int(piece.get("max_turns") or MAX_TURNS),
                    "title_ja": stats.get("title_ja") or piece.get("title_ja") or "",
                    "done_ja": stats.get("done_ja") or piece.get("done_ja") or "",
                    "summary_ja": stats.get("summary_ja") or "",
                    "lines": stats.get("line_target") or piece.get("lines") or 0,
                    "code_lines": stats.get("code_lines") or code_line_count(piece.get("code") or ""),
                    "tok_s": stats.get("tok_s") or {},
                    "close_why": stats.get("close_why") or piece.get("close_why") or "",
                    "browser_broken": bool(piece.get("browser_broken")),
                    "ever_rendered": bool(piece.get("last_ok_sig")),
                    "pc_code_note": stats.get("pc_code_note") or "",
                    "special_fixed_title": bool(piece.get("special_fixed_title")),
                    "retro": retro}
    save_state(work, st)
    ev.put(t="end", who=WHO[start_key], seg=seg, ok=ok, lines=stats["lines"])
    return stats


def _goal_take(st: dict, work, ask, put, reset, show_card, should_stop, stats, load=None) -> str:
    piece = st["piece"]
    cur = {"theme": "", "goal": "", "done_when": "", "title_ja": "", "done_ja": "", "lines": 0}
    who = piece["first"]
    last_piece = (st.get("finished") or [{}])[-1].get("theme", "") if st.get("finished") else ""
    past = recent_past_titles(work, st)
    seed_hint = pick_goal_hint()
    load = cpu_load() if load is None else load
    last_lines = last_line_target(st)
    floor, default = line_bounds(last_lines, load)
    agreed = False
    for call in range(1, GOAL_CALLS + 1):
        if should_stop():
            return "stopped"
        retried = False
        while True:
            reset(code=True)
            put(f"# {WHO[who]} {'proposes' if call == 1 else 'answers'} the goal (a three.js scene)")
            buf: list[str] = []

            def route(line):
                buf.append(line)
                m = _KEY.match(line.strip().strip("`").strip("*"))
                if not m:
                    return
                k = _norm_key(m.group(1))
                v = short(m.group(2), 90 if k != "AGREE" else 8)
                if k in ("JAB", "THEME", "GOAL", "DONEWHEN", "LINES", "AGREE") and v:
                    put(("# JAB: " if k == "JAB" else f"{k}: ") + v)

            idea_hint = cm.goal_idea_hint(work) if call == 1 else ""
            ask(who, goal_system(who, call, last_piece, last_lines, load, past, seed_hint),
                goal_user(cur, call, last_lines, load, past, seed_hint, retried, idea_hint=idea_hint), GOAL_TOKENS, route,
                task_key="goal")
            got = parse_goal("\n".join(buf))
            if call == 1 and not retried and goal_too_close(got, past):
                put("!! too close to a recent title, propose another")
                retried = True
                continue
            break
        cur = merge_goal(cur, got)
        if cur.get("lines"):
            cur["lines"] = apply_line_floor(cur["lines"], floor, default)
        piece["goal_log"].append({"who": WHO[who], "call": call, "jab": got["jab"], "agree": got["agree"],
                                  "goal": got["goal"], "done_when": got["done_when"], "lines": got.get("lines")})
        piece.update(theme=cur["theme"], goal=cur["goal"], done_when=cur["done_when"], title_ja=cur.get("title_ja") or "",
                     done_ja=cur.get("done_ja") or "", lines=cur.get("lines") or 0)
        stats["turns"] += 1
        if call == 1:
            status = f"goal 1/{GOAL_CALLS}: {WHO[who]} proposes"
        else:
            status = f"goal {call}/{GOAL_CALLS}: {WHO[who]} says " + ("YES" if got["agree"] else "NO")
        show_card(piece, status)
        save_state(work, st)
        if call >= 2 and got["agree"] is True and cur["goal"] and cur["done_when"]:
            agreed = True
            break
        who = PARTNER[who]
    if not (cur["goal"] and cur["done_when"]):
        piece.update(theme="", goal="", done_when="", title_ja="", done_ja="", lines=0)
        piece["goal_log"] = []
        save_state(work, st)
        return "goal_fail"
    last_speaker = who if agreed else PARTNER[who]
    piece["lines"] = apply_line_floor(cur.get("lines") or 0, floor, default)
    put(">> GOAL FIXED: " + short(cur["goal"], 36) + f"  LINES: {piece['lines']}")
    piece["theme"] = cur["theme"] or short(cur["goal"], 28)
    st["phase"] = "build"
    st["next_actor"] = "robo"          # 制作はいつも PC から（意見、または落ちた行の手直し）
    now = time.time()
    piece["started_at"] = now
    piece["last_grew_at"] = now
    show_card(piece, "goal fixed. build starts", [])
    save_state(work, st)
    return "goal"
