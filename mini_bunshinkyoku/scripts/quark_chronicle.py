#!/usr/bin/env python3
"""Quark-150M-1M-RL 向け「追記専用（Append-Only）256K 全記憶クロニクル」。

PC 側の `quark-150m-1m-rl`（165M params / 256K ctx × 4 slots）の超巨大コンテキストと
`llama.cpp` の KV キャッシュ再利用（`id_slot=1` + `cache_prompt=True`）を活かし、
先頭プレフィックスを1バイトも書き換えずに「過去の全作品・失敗黒歴史・未回収アイデア・
視聴者コメント・漫才ハイライト」を末尾へ追記し続ける。

- `id_slot=0` は通常の即答ボケ＆定期 `probe()` 専用に空けておき、`id_slot=1` を全記憶専用に固定。
- 起動時はバックグラウンドスレッドで 12,000 文字（約 3,500 tok）ずつ段階的にプレフィルして
  KV キャッシュを温めるため、初回からタイムアウトや配信停止を起こさない。
- ウォーム中やロック競合時は `blocking=False` で即座に `None` を返し、`id_slot=0` の通常ボケ（TTFT ~20ms）にフォールバックする。
"""
from __future__ import annotations

import json
import random
import re
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path

CHRONICLE_SLOT = 1
CODE_RADAR_SLOT = 2
FAST_SLOT = 0
WARM_CHUNK_CHARS = 12_000
MAX_CHRONICLE_CHARS = 120_000  # ~40K tokens (Quark の通常ボケ TTFT を圧迫しない上限)
TRIM_TARGET_CHARS = 80_000
MAX_LIVE_CODE_CHARS = 24_000   # ライブコード抜粋上限（prefill 詰まり防止）

STATIC_SYSTEM = (
    "You are PC (Quark-150M-1M-RL), a witty 150M-parameter AI comedian on a live coding stream with Mac (35B). "
    "Mac has a big 35B brain for coding but forgets everything after 8 lines. "
    "You have a tiny 150M brain, yet you hold a 256K-token photographic memory of every past episode, mistake, "
    "unused visual idea, viewer comment, and boast from the entire livestream."
)

STATIC_CODE_SYSTEM = (
    "You are PC (Quark-150M-1M-RL), a sharp-eyed AI comedian reading EVERY line of Mac's live JavaScript and GLSL code "
    "in your 256K context window. Tease or riff on concrete visual/physics details from the live code."
)

_EP_RE = re.compile(r"^\[Ep#(\d+)\]\s+'([^']+)'\s+\((\d+)L,\s+fumbles=(\d+):([^)]*)\)\s+idea:\s+(.*)$")
_FUMBLE_RE = re.compile(r"^\[Fumble\]\s+'([^']+)':\s+(.+)$")


def _clean_one_line(s: str | dict | None, limit: int = 140) -> str:
    if isinstance(s, dict):
        s = str(s.get("text") or s.get("comment") or s.get("body") or "")
    txt = re.sub(r"\s+", " ", str(s or "").strip())
    txt = "".join(c for c in txt if 32 <= ord(c) <= 126)
    return txt[:limit].strip()


class QuarkChronicle:
    def __init__(self, work: Path | str):
        self.work = Path(work)
        self.chronicle_path = self.work / "quark_chronicle.txt"
        self.meta_path = self.work / "quark_chronicle_meta.json"
        self._data_lock = threading.Lock()
        self._slot_lock = threading.Lock()
        self._code_lock = threading.Lock()
        self._text = ""
        self._meta = {"retro_offset": 0, "ep_seq": 0, "viewer_count": 0, "chat_count": 0, "diff_count": 0, "fumble_count": 0}
        self._warmed_chars = 0
        self._ready = False
        self._warm_thread: threading.Thread | None = None
        self._turn_counter = 0
        self._radar_turn = 0
        self._last_insight: dict = {}
        self._load_or_seed()

    # ------------------------------------------------------------------ persistence & append-only growth
    def _load_or_seed(self) -> None:
        with self._data_lock:
            if self.chronicle_path.is_file():
                try:
                    self._text = self.chronicle_path.read_text(encoding="utf-8", errors="replace")
                except OSError:
                    self._text = ""
            if self.meta_path.is_file():
                try:
                    loaded = json.loads(self.meta_path.read_text(encoding="utf-8"))
                    if isinstance(loaded, dict):
                        self._meta.update(loaded)
                except (OSError, ValueError):
                    pass
            if not self._text:
                header = "=== LIVESTREAM ETERNAL CHRONICLE (APPEND-ONLY MEMORY) ===\n"
                self._text = header
                self._write_raw_unlocked(header, append=False)
        self.sync_retrospectives()

    def _save_meta_unlocked(self) -> None:
        try:
            self.work.mkdir(parents=True, exist_ok=True)
            tmp = self.meta_path.with_suffix(".tmp")
            tmp.write_text(json.dumps(self._meta, ensure_ascii=False), encoding="utf-8")
            tmp.replace(self.meta_path)
        except OSError:
            pass

    def _write_raw_unlocked(self, chunk: str, *, append: bool = True) -> None:
        if not chunk:
            return
        try:
            self.work.mkdir(parents=True, exist_ok=True)
            mode = "a" if append else "w"
            with self.chronicle_path.open(mode, encoding="utf-8") as f:
                f.write(chunk)
        except OSError:
            pass

    def _append_lines_unlocked(self, new_lines: list[str]) -> None:
        cleaned = [ln for ln in new_lines if ln.strip()]
        if not cleaned:
            return
        blob = "\n".join(cleaned) + "\n"
        self._text += blob
        if len(self._text) > MAX_CHRONICLE_CHARS:
            # 数日連続配信で上限を超えた場合のみ、古い前半を [Ep# 境界で切り詰めて再ウォーム対象にする
            cut = self._text.find("\n[Ep#", len(self._text) - TRIM_TARGET_CHARS)
            if cut < 0:
                cut = len(self._text) - TRIM_TARGET_CHARS
            self._text = "=== LIVESTREAM ETERNAL CHRONICLE (APPEND-ONLY MEMORY) ===\n" + self._text[cut + 1:]
            self._write_raw_unlocked(self._text, append=False)
            self._warmed_chars = 0
            self._ready = False
        else:
            self._write_raw_unlocked(blob, append=True)

    def sync_retrospectives(self) -> int:
        """coop_build/retrospectives.jsonl の未取り込み行だけを末尾に追記する。"""
        retro_path = self.work / "coop_build" / "retrospectives.jsonl"
        if not retro_path.is_file():
            return 0
        try:
            rows = [ln for ln in retro_path.read_text(encoding="utf-8", errors="replace").splitlines() if ln.strip()]
        except OSError:
            return 0
        with self._data_lock:
            off = int(self._meta.get("retro_offset") or 0)
            if off > len(rows):
                off = len(rows)
            new_rows = rows[off:]
            if not new_rows:
                return 0
            out: list[str] = []
            ep_seq = int(self._meta.get("ep_seq") or 0)
            for raw in new_rows:
                try:
                    r = json.loads(raw)
                except ValueError:
                    continue
                theme = _clean_one_line(r.get("theme") or "Untitled", 60)
                if not theme:
                    continue
                ep_seq += 1
                code_lines = int(r.get("code_lines") or 0)
                fumbles = int(r.get("fumble_count") or 0)
                rsns = _clean_one_line(",".join((r.get("fumble_reasons") or [])[:2]) or "clean", 48)
                ideas_list = r.get("ideas") or []
                idea = _clean_one_line(ideas_list[0] if ideas_list else "none", 110) or "none"
                out.append(f"[Ep#{ep_seq}] '{theme}' ({code_lines}L, fumbles={fumbles}:{rsns}) idea: {idea}")
            self._append_lines_unlocked(out)
            self._meta["retro_offset"] = len(rows)
            self._meta["ep_seq"] = ep_seq
            self._save_meta_unlocked()
            return len(out)

    def append_viewer(self, comment: str) -> None:
        c = _clean_one_line(comment, 110)
        if not c:
            return
        with self._data_lock:
            self._meta["viewer_count"] = int(self._meta.get("viewer_count") or 0) + 1
            n = self._meta["viewer_count"]
            self._append_lines_unlocked([f"[Viewer#{n}] {c}"])
            self._save_meta_unlocked()

    def append_dialogue(self, who_label: str, en_line: str) -> None:
        """印象的な漫才英語セリフを追記する（間引いて呼ぶことでトークン増加を穏やかに保つ）。"""
        c = _clean_one_line(en_line, 110)
        if not c:
            return
        with self._data_lock:
            self._meta["chat_count"] = int(self._meta.get("chat_count") or 0) + 1
            self._append_lines_unlocked([f"[Chat] {who_label}: {c}"])
            self._save_meta_unlocked()

    def append_code_diff(self, theme: str, layer: str, summary_en: str, lines: int = 0) -> None:
        """制作中のコード更新（Diff）をリアルタイムで 256K 追記専用クロニクルへ刻む。"""
        th = _clean_one_line(theme or "Live Piece", 52)
        ly = _clean_one_line((layer or "piece").upper(), 12)
        sm = _clean_one_line(summary_en, 110)
        if not sm:
            return
        ltag = f", {int(lines)}L" if lines and int(lines) > 0 else ""
        with self._data_lock:
            self._meta["diff_count"] = int(self._meta.get("diff_count") or 0) + 1
            self._append_lines_unlocked([f"[Diff] '{th}' ({ly}{ltag}): {sm}"])
            self._save_meta_unlocked()

    def append_fumble(self, theme: str, reason: str, detail: str = "") -> None:
        """制作中の失敗・Chrome実行エラーをリアルタイムで 256K 追記専用クロニクルへ刻む。"""
        th = _clean_one_line(theme or "Live Piece", 52)
        rsn = _clean_one_line(reason, 48)
        det = _clean_one_line(detail, 72)
        if not rsn:
            return
        body = f"{rsn} ({det})" if det else rsn
        with self._data_lock:
            self._meta["fumble_count"] = int(self._meta.get("fumble_count") or 0) + 1
            self._append_lines_unlocked([f"[Fumble] '{th}': {body}"])
            self._save_meta_unlocked()

    def record_insight(self, kind: str, text: str) -> None:
        """Quark が 256K 記憶やコード全文から引き抜いた最新ツッコミを M6 / 司会と共有する。"""
        c = _clean_one_line(text, 140)
        if not c:
            return
        with self._data_lock:
            self._last_insight = {"kind": _clean_one_line(kind, 32), "text": c, "ts": time.monotonic()}

    def latest_insight(self, max_age_s: float = 240.0) -> str:
        """直近 max_age_s 秒以内に Quark が発した長期記憶・コード監視メモを返す（無ければ空文字）。"""
        with self._data_lock:
            ins = dict(self._last_insight) if self._last_insight else {}
        if not ins or not ins.get("text"):
            return ""
        if (time.monotonic() - float(ins.get("ts") or 0.0)) > max_age_s:
            return ""
        kind = ins.get("kind") or "memory"
        return f"[{kind}] {ins['text']}"

    def snapshot_text(self) -> str:
        with self._data_lock:
            return self._text

    def stats(self) -> dict:
        with self._data_lock:
            return {
                "chars": len(self._text),
                "approx_tokens": len(self._text) // 3,
                "episodes": int(self._meta.get("ep_seq") or 0),
                "ready": self._ready,
                "warmed_chars": self._warmed_chars,
            }

    # ------------------------------------------------------------------ background KV warmup on id_slot=1
    def ensure_warmup(self, url: str, model: str, should_stop=lambda: False, gate=None) -> None:
        if self._ready:
            return
        th = self._warm_thread
        if th is not None and th.is_alive():
            return
        th = threading.Thread(
            target=self._warmup_worker,
            args=(url.rstrip("/"), model, should_stop, gate),
            name="quark-chronicle-warmup",
            daemon=True,
        )
        self._warm_thread = th
        th.start()

    def _warmup_worker(self, url: str, model: str, should_stop, gate=None) -> None:
        from contextlib import nullcontext
        while not should_stop():
            text = self.snapshot_text()
            if self._warmed_chars >= len(text):
                self._ready = True
                return
            end = min(len(text), self._warmed_chars + WARM_CHUNK_CHARS)
            # 改行境界で切ってトークン境界ズレを防ぐ
            nl = text.find("\n", end)
            if 0 < nl <= end + 400:
                end = nl + 1
            prefix = text[:end]
            body = {
                "model": model,
                "id_slot": CHRONICLE_SLOT,
                "cache_prompt": True,
                "messages": [
                    {"role": "system", "content": STATIC_SYSTEM},
                    {"role": "user", "content": prefix},
                ],
                "max_tokens": 1,
                "temperature": 0.1,
                "chat_template_kwargs": {"enable_thinking": False},
                "stream": False,
            }
            req = urllib.request.Request(
                url + "/chat/completions",
                data=json.dumps(body).encode(),
                headers={"Content-Type": "application/json"},
            )
            try:
                ctx = gate.manzai() if (gate is not None and hasattr(gate, "manzai")) else nullcontext()
                with ctx, self._slot_lock:
                    with urllib.request.urlopen(req, timeout=25.0) as r:
                        r.read()
                self._warmed_chars = end
                if self._warmed_chars >= len(self.snapshot_text()):
                    self._ready = True
                    return
                time.sleep(0.6)
            except (urllib.error.URLError, OSError, ValueError):
                time.sleep(3.0)
                return

    # ------------------------------------------------------------------ picking historical targets
    def _parse_episodes(self, text: str) -> list[dict]:
        eps: list[dict] = []
        for ln in text.splitlines():
            m = _EP_RE.match(ln.strip())
            if not m:
                continue
            eps.append({
                "num": int(m.group(1)),
                "theme": m.group(2),
                "lines": int(m.group(3)),
                "fumbles": int(m.group(4)),
                "reasons": m.group(5),
                "idea": m.group(6),
            })
        return eps

    def pick_callback_query(self, theme_en: str, partner_line: str, live_diff: str = "") -> tuple[str, str]:
        """クロニクル内の古いエピソード（黒歴史 or お蔵入りアイデア）や直近リアルタイム履歴を指名するクエリを作る。
        戻り値: (kind, query_str)。"""
        text = self.snapshot_text()
        eps = self._parse_episodes(text)
        # 直近すぎる2件は避けて「そんな昔の覚えてんの！？」感を出す
        older = eps[:-2] if len(eps) > 4 else eps
        fumbled = [e for e in older if e["fumbles"] > 0 or (0 < e["lines"] < 90)]
        with_ideas = [e for e in older if e["idea"] and e["idea"].lower() != "none"]
        diff_ctx = f"Latest live code change on '{theme_en}': {live_diff}\n" if live_diff else ""

        self._turn_counter += 1
        if fumbled and (self._turn_counter % 2 == 1 or not with_ideas):
            target = random.choice(fumbled)
            q = (
                f"{diff_ctx}Mac just boasted: \"{partner_line or 'My 35B coding is always flawless!'}\"\n"
                f"Look at [Ep#{target['num']}] in the chronicle above. "
                f"Remind Mac of [Ep#{target['num']}] ('{target['theme']}') with polite, wide-eyed junior fondness that accidentally "
                "exposes Mac's lovable fumble in ONE short funny sentence (under 16 words, plain English, no emojis):"
            )
            return f"roast_ep{target['num']}", q
        if with_ideas:
            target = random.choice(with_ideas)
            q = (
                f"{diff_ctx}We are now building '{theme_en}'. Look at [Ep#{target['num']}] in the chronicle above "
                f"and suggest remixing its idea into '{theme_en}' in ONE short witty sentence "
                "(under 16 words, plain English, no emojis):"
            )
            return f"idea_ep{target['num']}", q
        q = (
            f"{diff_ctx}Mac just said: \"{partner_line or 'Watch me draw this live canvas!'}\"\n"
            "Reply to Mac using your long livestream memory in ONE short funny sentence "
            "(under 16 words, plain English, no emojis):"
        )
        return "general_memory", q

    # ------------------------------------------------------------------ live recall calls on id_slot=1 & id_slot=2
    def should_fire_manzai_callback(self, partner_line: str = "") -> bool:
        """256K 記憶ボケ（slot 1）を発動するか（自慢ワードがあれば即発動、通常も2ターンに1回で高頻度活用）。"""
        if not self._ready:
            return False
        lo = (partner_line or "").lower()
        boast = any(w in lo for w in ("flawless", "perfect", "never", "always", "genius", "faster", "masterpiece", "smooth", "clean"))
        if boast:
            return True
        self._turn_counter += 1
        return (self._turn_counter % 2) == 0

    def should_fire_code_radar(self, full_code: str, *, force_on_alert: bool = False) -> bool:
        """slot 2 の全文コード監視レーダーを発動するか（コードが十分あり、エラー/Diff直後か交互ターンで発動）。"""
        if not full_code or len(full_code.strip().splitlines()) < 6:
            return False
        if force_on_alert:
            return True
        self._radar_turn += 1
        return (self._radar_turn % 2) == 1

    def _stream_slot_completion(self, url: str, body: dict, *, gate=None, timeout: float = 10.0) -> dict | None:
        req = urllib.request.Request(
            url.rstrip("/") + "/chat/completions",
            data=json.dumps(body).encode(),
            headers={"Content-Type": "application/json"},
        )
        t0 = time.monotonic()
        t_first = None
        chunks: list[str] = []
        timings: dict = {}
        usage_toks = None
        ctx = gate.manzai() if gate is not None else _null_ctx()
        with ctx, urllib.request.urlopen(req, timeout=timeout) as r:
            for raw in r:
                if time.monotonic() - t0 > timeout:
                    return None
                line = raw.decode("utf-8", "replace").strip()
                if not line.startswith("data:"):
                    continue
                data = line[5:].strip()
                if data == "[DONE]":
                    break
                try:
                    obj = json.loads(data)
                except ValueError:
                    continue
                if obj.get("timings"):
                    timings = obj["timings"]
                if (obj.get("usage") or {}).get("completion_tokens") is not None:
                    usage_toks = obj["usage"]["completion_tokens"]
                ch = (obj.get("choices") or [{}])[0]
                piece = (ch.get("delta") or {}).get("content") or ""
                if piece:
                    if t_first is None:
                        t_first = time.monotonic()
                    chunks.append(piece)
        t_end = time.monotonic()
        txt = "".join(chunks).strip()
        if not txt:
            return None
        ttft_ms = int(((t_first or t_end) - t0) * 1000)
        gen_ms = int((t_end - t0) * 1000)
        toks = timings.get("predicted_n") or usage_toks or max(1, len(chunks))
        tok_s = timings.get("predicted_per_second")
        if not tok_s:
            gen_s = max(t_end - (t_first or t0), 1e-3)
            tok_s = toks / gen_s
        return {
            "text": txt,
            "ttft_ms": ttft_ms,
            "gen_ms": gen_ms,
            "tokens": toks,
            "tok_s": tok_s,
            "tok_s_src": "llama_timings" if timings.get("predicted_per_second") else "stream_chunks",
            "surprise": None,
        }

    def recall_manzai_line(
        self,
        url: str,
        model: str,
        theme_en: str,
        partner_line: str,
        *,
        live_diff: str = "",
        gate=None,
        timeout: float = 10.0,
    ) -> dict | None:
        """id_slot=1 の 256K KV キャッシュを使って過去記憶ボケを1行生成する。
        ウォーム未完了またはロック競合時はブロックせず None を返す。"""
        if not self._ready:
            self.ensure_warmup(url, model)
            return None
        if not self._slot_lock.acquire(blocking=False):
            return None
        try:
            self.sync_retrospectives()
            chronicle = self.snapshot_text()
            cb_kind, query = self.pick_callback_query(theme_en, partner_line, live_diff=live_diff)
            body = {
                "model": model,
                "id_slot": CHRONICLE_SLOT,
                "cache_prompt": True,
                "messages": [
                    {"role": "system", "content": STATIC_SYSTEM},
                    {"role": "user", "content": chronicle + "\n=== NOW ON STREAM ===\n" + query},
                ],
                "max_tokens": 60,
                "temperature": 0.72,
                "top_p": 0.85,
                "presence_penalty": 0.5,
                "chat_template_kwargs": {"enable_thinking": False},
                "stream": True,
                "stream_options": {"include_usage": True},
            }
            res = self._stream_slot_completion(url, body, gate=gate, timeout=timeout)
            if not res:
                return None
            self._warmed_chars = max(self._warmed_chars, len(chronicle))
            res["chronicle_kind"] = cb_kind
            res["chronicle_chars"] = len(chronicle)
            self.record_insight(cb_kind, res["text"])
            return res
        except (urllib.error.URLError, OSError, ValueError):
            return None
        finally:
            self._slot_lock.release()

    def inspect_live_code_line(
        self,
        url: str,
        model: str,
        theme_en: str,
        goal_en: str,
        full_code: str,
        partner_line: str,
        *,
        live_diff: str = "",
        browser_health: str = "",
        arena_mode: bool = False,
        arena_score: str = "",
        gate=None,
        timeout: float = 10.0,
    ) -> dict | None:
        """id_slot=2 (CODE_RADAR_SLOT) の KV キャッシュに現在の制作コード全文（最大90KB）を丸ごと載せ、
        実際の関数・描画・シェーダー・物理処理（アリーナ時は赤/青ファイターAIの弱点や当たり判定）に噛み合った一言ツッコミを生成する。"""
        code_src = (full_code or "").strip()
        if not code_src or len(code_src.splitlines()) < 6:
            return None
        if len(code_src) > MAX_LIVE_CODE_CHARS:
            code_src = code_src[:MAX_LIVE_CODE_CHARS]
        if not self._code_lock.acquire(blocking=False):
            return None
        try:
            stable_prefix = (
                f"=== CURRENT LIVE PIECE CODE ===\n"
                f"Theme: {_clean_one_line(theme_en or 'Live Piece', 72)}\n"
                f"Goal: {_clean_one_line(goal_en or 'Interactive visual scene', 140)}\n"
                f"--- FULL CODE ---\n{code_src}\n"
            )
            tail_parts = ["=== LIVE TURN ==="]
            if arena_score:
                tail_parts.append("Live Arena Scoreboard: " + _clean_one_line(arena_score, 130))
            if live_diff:
                tail_parts.append("Latest code diff: " + _clean_one_line(live_diff, 130))
            if browser_health:
                tail_parts.append("Browser status: " + _clean_one_line(browser_health, 130))
            if partner_line:
                tail_parts.append(f"Mac just said: \"{_clean_one_line(partner_line, 130)}\"")
            if arena_mode:
                tail_parts.append(
                    "You are Blue Corner (PC, `thinkP2`) inspecting Red Corner Mac's `thinkP1` and the `stepArena` referee code above! "
                    "Call out ONE concrete tactical flaw in Mac's fighter AI, hitbox/energy rule, or live fight score in ONE sharp sentence "
                    "(under 16 words, plain English, no code syntax, no emojis):"
                )
            else:
                tail_parts.append(
                    "Point out ONE concrete visual effect, physics detail, missing touch, or funny quirk from the code above "
                    "to tease or riff with Mac in ONE short witty sentence (under 16 words, plain English, no code syntax, no emojis):"
                )
            body = {
                "model": model,
                "id_slot": CODE_RADAR_SLOT,
                "cache_prompt": True,
                "messages": [
                    {"role": "system", "content": STATIC_CODE_SYSTEM},
                    {"role": "user", "content": stable_prefix + "\n".join(tail_parts)},
                ],
                "max_tokens": 60,
                "temperature": 0.72,
                "top_p": 0.85,
                "presence_penalty": 0.5,
                "chat_template_kwargs": {"enable_thinking": False},
                "stream": True,
                "stream_options": {"include_usage": True},
            }
            res = self._stream_slot_completion(url, body, gate=gate, timeout=timeout)
            if not res:
                return None
            res["chronicle_kind"] = "code_radar"
            res["chronicle_chars"] = len(code_src)
            self.record_insight("code_radar", res["text"])
            return res
        except (urllib.error.URLError, OSError, ValueError):
            return None
        finally:
            self._code_lock.release()

    def recall_coop_idea(self, url: str, model: str, theme_en: str, timeout: float = 8.0) -> str:
        """制作サイクルで Mac に渡す『過去のお蔵入りアイデア召喚』を1行取得する（非ブロッキング）。"""
        if not self._ready or not self._slot_lock.acquire(blocking=False):
            return ""
        try:
            self.sync_retrospectives()
            chronicle = self.snapshot_text()
            eps = [e for e in self._parse_episodes(chronicle)[:-1] if e["idea"] and e["idea"].lower() != "none"]
            if not eps:
                return ""
            pick = random.choice(eps)
            q = (
                f"We are coding '{theme_en}'. Look at [Ep#{pick['num']}] in the chronicle above "
                f"and adapt its visual idea into ONE concrete visual effect for '{theme_en}' "
                "(1 short English sentence, max 22 words, no code):"
            )
            body = {
                "model": model,
                "id_slot": CHRONICLE_SLOT,
                "cache_prompt": True,
                "messages": [
                    {"role": "system", "content": STATIC_SYSTEM},
                    {"role": "user", "content": chronicle + "\n=== NOW ON STREAM ===\n" + q},
                ],
                "max_tokens": 48,
                "temperature": 0.65,
                "chat_template_kwargs": {"enable_thinking": False},
                "stream": False,
            }
            req = urllib.request.Request(
                url.rstrip("/") + "/chat/completions",
                data=json.dumps(body).encode(),
                headers={"Content-Type": "application/json"},
            )
            with urllib.request.urlopen(req, timeout=timeout) as r:
                obj = json.loads(r.read().decode("utf-8", "replace"))
            raw = ((obj.get("choices") or [{}])[0].get("message") or {}).get("content") or ""
            self._warmed_chars = max(self._warmed_chars, len(chronicle))
            idea = _clean_one_line(raw.splitlines()[0] if raw.strip() else "", 130).strip("\"' ")
            return f"(Recalled from Ep#{pick['num']} '{pick['theme']}'): {idea}" if idea else ""
        except (urllib.error.URLError, OSError, ValueError, KeyError, IndexError):
            return ""
        finally:
            self._slot_lock.release()


class _null_ctx:
    def __enter__(self):
        return None

    def __exit__(self, *exc):
        return False


_INSTANCES: dict[str, QuarkChronicle] = {}
_INST_LOCK = threading.Lock()


def get_chronicle(work: Path | str) -> QuarkChronicle:
    key = str(Path(work).resolve())
    with _INST_LOCK:
        inst = _INSTANCES.get(key)
        if inst is None:
            inst = QuarkChronicle(work)
            _INSTANCES[key] = inst
        return inst
