#!/usr/bin/env python3
"""mc_brain.py: 司会（ぬくみ）専用 LLM 脳（PC 側 :8081 Qwen4-35B 想定）。

設計ポイント:
- PC 側 :8080 (Quark-150M) と同一マシン上で動かすため、呼び出し時は必ず PC 排他ロック
  (`pc_gate`, BrainGate 互換) を取得し、同時推論による Quark の速度低下を防ぐ。
- 思考モードを切って (`chat_template_kwargs: {"enable_thinking": false}`) 短い関西弁 1 文を
  ~35-50 tokens (~3.5-5秒) で生成する。
- PC 再起動直後や毎朝 4:30 の Strata 自動更新で :8081 が一時停止していても、
  自動でクールダウンに入って None を返し、既存テンプレ司会へ無音フォールバックする。
"""
from __future__ import annotations

import json
import re
import time
import urllib.error
import urllib.request
from contextlib import nullcontext

MC_SYSTEM_BASE = (
    "あなたは24時間ライブ配信『Quark & Qwen ライブコンビ漫才コーディング』の実況司会「ぬくみ」です。\n"
    "裏のPythonシステムの動きや、Macが今書いたコードの変化（動き・絵・光演出の進化）を、"
    "視聴者にわかりやすく楽しく実況します。\n"
    "絶対ルール:\n"
    "- 自然な関西弁の日本語だけで1文（50文字以内）。\n"
    "- 英字は「PC」「Mac」「Python」以外禁止。変数名・関数名・勝手な数字・前置き・絵文字も禁止。\n"
    "- コード更新のときは、プログラム用語をそのまま読まず、画面上の動きや見た目がどう進化したかに噛み砕いて伝える。\n"
    "実況パターンお手本:\n"
    "- 火加減アップ: 音声キューに余裕が出たんで、裏のシステムが火加減をぐっと強火に上げましたで！\n"
    "- 火加減ダウン・即とろ火: 待ちゼロを検知して、すかさずとろ火に落としてテンポ優先に切り替えましたわ！\n"
    "- 長期記憶検索: PCが過去の制作記録の引き出しから、昔のネタを引っ張り出してきましたで！\n"
    "- 作品完成・保存: 無事に完成版を保存して記憶にも刻んで、さあ次のお題会議へ突入ですわ！\n"
    "- 長考・過去作切替: 長考を検知したんで、待ち時間に過去作を画面へサッと切り替えときましたで！\n"
    "- コード更新(物理・動き): 選手同士の踏み込みとカウンター判定が追加されて、攻防のキレが一気に増しましたで！\n"
    "- コード更新(描画・見た目): リングのロープと飛び散る汗の粒まで描き込まれて、一気に臨場感マシマシですわ！\n"
    "- コード更新(光・演出): 画面全体に夕暮れのスポットライトと衝撃波の光が乗って、映画みたいになってきましたで！"
)

_PREFIX_RE = re.compile(r"^(?:司会|ぬくみ|MC|ホスト)\s*[：:]\s*")
_EMOJI_RE = re.compile(r"[\U00010000-\U0010ffff]")
_JP_RE = re.compile(r"[\u3040-\u309f\u30a0-\u30ff\u4e00-\u9fff]")
_THINK_CLOSED_RE = re.compile(r"<think>.*?</think>|\[MONOLOGUE\].*?\[/MONOLOGUE\]", re.I | re.S)
_THINK_UNCLOSED_RE = re.compile(r"^\s*(?:<think>|\[MONOLOGUE\]).*$", re.I | re.S)
_ANGLE_CTRL_RE = re.compile(r"<\|[^|>]{1,32}\|>")
_TECH_KANA: tuple[tuple[re.Pattern[str], str], ...] = tuple(
    (re.compile(rf"(?<![A-Za-z]){w}(?![A-Za-z])", re.I), k)
    for w, k in (
        ("nanbeige", "ナンベイジ"),
        ("quark", "クオーク"),
        ("splash", "スプラッシュ"),
        ("qwen", "クエン"),
        ("recursion", "リカーション"),
        ("promise", "プロミス"),
        ("shader", "シェーダー"),
        ("canvas", "キャンバス"),
        ("function", "関数"),
        ("loop", "ループ"),
        ("code", "コード"),
        ("errors", "エラー"),
        ("error", "エラー"),
        ("bug", "バグ"),
        ("glitch", "グリッチ"),
        ("memory", "メモリ"),
        ("stack", "スタック"),
        ("cache", "キャッシュ"),
        ("frame", "フレーム"),
        ("pixel", "ピクセル"),
    )
)


def strip_mc_think(raw: str) -> str:
    """Nanbeige / Qwen 等の <think>...</think> や特殊制御トークンを剥がす。"""
    s = _THINK_CLOSED_RE.sub("", raw or "")
    s = _ANGLE_CTRL_RE.sub("", s)
    if "</think>" in s.lower():
        s = re.split(r"</think>", s, flags=re.I)[-1]
    s = _THINK_UNCLOSED_RE.sub("", s)
    return s.strip()


def clean_en_diff_line(raw: str, max_chars: int = 120) -> str:
    """左カラム用の短い英語 Diff 要約（ASCII のみ）を整形する。"""
    s = strip_mc_think(raw)
    if not s:
        return ""
    s = re.sub(r"^(?:EN|DIFF|SUMMARY)\s*[：:]\s*", "", s, flags=re.I).strip()
    s = s.replace("`", "").replace("*", "")
    if len(s) >= 2 and ((s[0] == '"' and s[-1] == '"') or (s[0] == "'" and s[-1] == "'")):
        s = s[1:-1].strip()
    # ASCII 印字文字のみ残す
    s = "".join(ch if (32 <= ord(ch) < 127) else " " for ch in s)
    s = re.sub(r"\s+", " ", s).strip()
    if len(s) < 4 or not re.search(r"[A-Za-z]{2,}", s):
        return ""
    if len(s) > max_chars:
        s = s[: max_chars - 3].rstrip() + "..."
    return s


def fallback_en_diff_summary(layer: str = "", edit_summary: str = "", code_lines: int = 0) -> str:
    """LLM の英語要約が取れないときの安全な英語フォールバック。"""
    en = clean_en_diff_line(edit_summary)
    if en:
        return en
    lmap = {"logic": "physics & logic", "visual": "2D visuals & stage", "shader": "GLSL shader & glow"}
    desc = lmap.get((layer or "").strip().lower(), "live piece")
    if code_lines > 0:
        return f"Updated {desc} ({int(code_lines)} lines)"
    return f"Updated {desc}"


def clean_mc_line(raw: str, max_chars: int = 68) -> str:
    """LLM の出力から司会用のきれいな関西弁 1 文を取り出す。使えなければ空文字。"""
    s = strip_mc_think(raw)
    if not s:
        return ""
    # 改行がある場合は最初の非空行を採用（2行目が短ければ繋ぐ）
    lines = [ln.strip() for ln in s.splitlines() if ln.strip()]
    if not lines:
        return ""
    s = lines[0]
    if len(s) < 18 and len(lines) > 1 and not lines[1].startswith(("(", "（", "-", "*", "#")):
        s = s + " " + lines[1]
    s = _EMOJI_RE.sub("", s)
    s = s.replace("`", "").replace("*", "")
    s = _PREFIX_RE.sub("", s).strip()
    if len(s) >= 2 and ((s[0] == "「" and s[-1] == "」") or (s[0] == '"' and s[-1] == '"')):
        s = s[1:-1].strip()
    for pat, kana in _TECH_KANA:
        s = pat.sub(kana, s)
    s = re.sub(r"\s+", " ", s).strip()
    if re.search(r"(?<![A-Za-z])(?!Python\b|Mac\b)[a-z]{3,}", s):
        return ""
    if len(s) < 6 or not _JP_RE.search(s):
        return ""
    if len(s) > max_chars:
        cut = s[:max_chars]
        for sep in ("。", "！", "？", "!", "?"):
            idx = cut.rfind(sep)
            if idx >= 12:
                return cut[: idx + 1]
        return cut.rstrip("、, ") + "。"
    return s


class McBrain:
    """司会ぬくみ用の軽量 LLM クライアント（PC 排他ロック＋自動クールダウン付き）。"""

    def __init__(
        self,
        url: str,
        model: str,
        *,
        pc_gate=None,
        timeout: float = 12.0,
        max_tokens: int = 96,
        temperature: float = 0.75,
        cooldown_s: float = 60.0,
        min_gap_s: float = 22.0,
        requester=None,
    ):
        self.url = (url or "").rstrip("/")
        self.model = (model or "").strip()
        self.pc_gate = pc_gate
        self.timeout = float(timeout)
        self.max_tokens = int(max_tokens)
        self.temperature = float(temperature)
        self.cooldown_s = float(cooldown_s)
        self.min_gap_s = float(min_gap_s)
        self._requester = requester
        self._down_until = 0.0
        self._last_spoke = 0.0
        self._warmed = False
        self.last_meta: dict = {}

    def enabled(self) -> bool:
        return bool(self.url and self.model)

    def available(self) -> bool:
        if not self.enabled():
            return False
        now = time.monotonic()
        if now < self._down_until:
            return False
        if self._last_spoke > 0 and (now - self._last_spoke) < self.min_gap_s:
            return False
        return True

    def _post_chat(
        self,
        messages: list[dict],
        max_tokens: int | None = None,
    ) -> tuple[str, dict]:
        payload = {
            "model": self.model,
            "messages": messages,
            "max_tokens": int(max_tokens or self.max_tokens),
            "temperature": self.temperature,
            "stream": False,
            "cache_prompt": True,
            "id_slot": 0,
            "chat_template_kwargs": {"enable_thinking": False},
        }
        if self._requester is not None:
            return self._requester(self.url, payload, self.timeout)

        t0 = time.monotonic()
        req = urllib.request.Request(
            f"{self.url}/chat/completions",
            data=json.dumps(payload).encode("utf-8"),
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        with urllib.request.urlopen(req, timeout=self.timeout) as resp:
            data = json.loads(resp.read().decode("utf-8"))
        gen_ms = int((time.monotonic() - t0) * 1000)
        msg = ((data.get("choices") or [{}])[0].get("message") or {})
        text = str(msg.get("content") or "").strip()
        timings = data.get("timings") or {}
        tok_s = timings.get("predicted_per_second")
        ttft_ms = timings.get("prompt_ms")
        meta = {
            "gen_ms": gen_ms,
            "ttft_ms": int(ttft_ms) if isinstance(ttft_ms, (int, float)) else None,
            "cache_n": int(timings.get("cache_n") or 0) if isinstance(timings.get("cache_n"), (int, float)) else 0,
            "prompt_n": int(timings.get("prompt_n") or 0) if isinstance(timings.get("prompt_n"), (int, float)) else 0,
            "tok_s": round(float(tok_s), 1) if isinstance(tok_s, (int, float)) else None,
        }
        return text, meta

    def _ask_raw(self, user: str, *, mode: str, force: bool = False, max_tokens: int | None = None) -> tuple[str, dict] | None:
        if not self.enabled():
            return None
        now = time.monotonic()
        if now < self._down_until:
            return None
        if not force and self._last_spoke > 0 and (now - self._last_spoke) < self.min_gap_s:
            return None
        ctx = self.pc_gate.manzai() if (self.pc_gate is not None and hasattr(self.pc_gate, "manzai")) else nullcontext()
        try:
            with ctx:
                if not self._warmed and self._requester is None:
                    # DeltaNet 再帰チェックポイントを system 末尾に打つための 1-token ウォームアップ
                    self._post_chat(
                        [{"role": "system", "content": MC_SYSTEM_BASE}, {"role": "user", "content": "開始"}],
                        max_tokens=1,
                    )
                    self._warmed = True
                messages = [
                    {"role": "system", "content": MC_SYSTEM_BASE},
                    {"role": "user", "content": "開始"},
                    {"role": "assistant", "content": "了解"},
                    {"role": "user", "content": user},
                ]
                raw, meta = self._post_chat(messages, max_tokens=max_tokens)
        except (urllib.error.URLError, TimeoutError, OSError, ValueError, RuntimeError) as exc:
            self._down_until = time.monotonic() + self.cooldown_s
            self._warmed = False
            self.last_meta = {"mode": mode, "ok": False, "err": f"{type(exc).__name__}:{str(exc)[:60]}"}
            return None
        return raw, (meta or {})

    def _ask(self, user: str, *, mode: str, force: bool = False, max_tokens: int | None = None) -> str | None:
        res = self._ask_raw(user, mode=mode, force=force, max_tokens=max_tokens)
        if res is None:
            return None
        raw, meta = res
        cleaned = clean_mc_line(raw)
        if not cleaned:
            self.last_meta = {"mode": mode, "ok": False, "err": "empty_or_invalid", **meta}
            return None
        self._last_spoke = time.monotonic()
        self.last_meta = {"mode": mode, "ok": True, **meta}
        return cleaned

    def narrate_action(self, action_ja: str, detail_ja: str = "", *, force: bool = False) -> str | None:
        """裏側の Python システムが実行したアクションを視聴者向けにわかりやすく1文実況する。"""
        act = (action_ja or "").strip()
        if not act:
            return None
        user = f"{act}（{detail_ja.strip()}）" if detail_ja.strip() else act
        return self._ask(user, mode="narrate_action", force=force)

    def narrate_code_change(
        self,
        *,
        title_ja: str = "",
        theme: str = "",
        layer: str = "",
        edit_summary: str = "",
        added_lines: list[str] | None = None,
        code_lines: int = 0,
        force: bool = False,
    ) -> str | None:
        """Mac が通した直近のコード変更を読み解き、動き・見た目・演出の進化を関西弁1文で実況する。"""
        snippets = [ln.strip()[:96] for ln in (added_lines or []) if ln and ln.strip() and ln.strip() not in ("{", "}", ");", "};")][:12]
        if not snippets and not (edit_summary or "").strip():
            return None
        layer_map = {"logic": "物理・動き", "visual": "描画・見た目", "shader": "光・演出"}
        layer_ja = layer_map.get((layer or "").strip().lower(), "全体")
        label = (title_ja or theme or "制作中の作品").strip()
        parts = [f"コード更新({layer_ja}): 作品『{label}』"]
        if edit_summary:
            parts.append(f"変更概要: {edit_summary.strip()}")
        if code_lines > 0:
            parts.append(f"現在計{int(code_lines)}行")
        if snippets:
            parts.append("追加された処理の抜粋:\n" + "\n".join(snippets))
        parts.append("変数名や英単語は出さず、動きや見た目がどう進化したかを関西弁1文で実況して！")
        return self._ask("\n".join(parts), mode="narrate_code_change", force=force, max_tokens=72)

    def narrate_code_change_bilingual(
        self,
        *,
        title_ja: str = "",
        theme: str = "",
        layer: str = "",
        edit_summary: str = "",
        added_lines: list[str] | None = None,
        code_lines: int = 0,
        recent_banter: list[str] | None = None,
        force: bool = False,
    ) -> tuple[str | None, str]:
        """音声用の関西弁1文と、左カラム用の短い英語Diff要約(1行)を1回の推論で返す。"""
        fb_en = fallback_en_diff_summary(layer=layer, edit_summary=edit_summary, code_lines=code_lines)
        snippets = [ln.strip()[:96] for ln in (added_lines or []) if ln and ln.strip() and ln.strip() not in ("{", "}", ");", "};")][:12]
        if not snippets and not (edit_summary or "").strip():
            return None, fb_en
        layer_map = {"logic": "物理・動き", "visual": "描画・見た目", "shader": "光・演出"}
        layer_ja = layer_map.get((layer or "").strip().lower(), "全体")
        label = (title_ja or theme or "制作中の作品").strip()
        parts = [f"コード更新({layer_ja}): 作品『{label}』"]
        if edit_summary:
            parts.append(f"変更概要: {edit_summary.strip()}")
        if code_lines > 0:
            parts.append(f"現在計{int(code_lines)}行")
        if snippets:
            parts.append("追加された処理の抜粋:\n" + "\n".join(snippets))
        banter = [b.strip() for b in (recent_banter or []) if b and b.strip()][-2:]
        if banter:
            parts.append("直前の漫才のやりとり（自然に触れられれば軽く絡めてOK）:\n" + "\n".join(banter))
        parts.append(
            "次の2行だけ出力して：\n"
            "JA: 変数名や英単語は出さず、動きや見た目がどう進化したかを自然な関西弁1文(50文字以内)\n"
            "EN: 変更内容を10語以内の短い英語1文で要約(例: added counter-hit detection and lunge step)"
        )
        res = self._ask_raw("\n".join(parts), mode="narrate_code_change", force=force, max_tokens=140)
        if res is None:
            return None, fb_en
        raw, meta = res
        cleaned_raw = strip_mc_think(raw)
        ja_raw = ""
        en_raw = ""
        for ln in cleaned_raw.splitlines():
            s = ln.strip()
            if not s:
                continue
            if re.match(r"^JA\s*[：:]", s, re.I) and not ja_raw:
                ja_raw = re.sub(r"^JA\s*[：:]\s*", "", s, flags=re.I).strip()
            elif re.match(r"^EN\s*[：:]", s, re.I) and not en_raw:
                en_raw = re.sub(r"^EN\s*[：:]\s*", "", s, flags=re.I).strip()
            elif not ja_raw:
                ja_raw = s
        ja_clean = clean_mc_line(ja_raw)
        en_clean = clean_en_diff_line(en_raw) or fb_en
        if not ja_clean:
            self.last_meta = {"mode": "narrate_code_change", "ok": False, "err": "empty_or_invalid", **meta}
            return None, en_clean
        self._last_spoke = time.monotonic()
        self.last_meta = {"mode": "narrate_code_change", "ok": True, **meta}
        return ja_clean, en_clean

    def chime_banter(
        self,
        recent_banter: list[str],
        *,
        title_ja: str = "",
        theme: str = "",
        latest_diff: str = "",
        quark_insight: str = "",
    ) -> str | None:
        """二人の漫才の流れ＋今の制作状況を受けて、司会ぬくみが1文だけ合いの手ツッコミを入れる。"""
        banter = [b.strip()[:90] for b in (recent_banter or []) if b and b.strip()][-2:]
        if not banter:
            return None
        label = (title_ja or theme or "制作中の作品").strip()
        parts = [f"現在制作中の作品: 『{label}』"]
        if latest_diff:
            parts.append(f"最新の画面進化: {latest_diff.strip()[:100]}")
        if quark_insight:
            parts.append(f"PC(Quark長期記憶)の指摘: {quark_insight.strip()[:110]}")
        parts.append("直前のMacとPCの漫才:\n" + "\n".join(banter))
        parts.append(
            "二人の会話と今の画面制作を噛み合わせる、司会としての軽快な合いの手・ツッコミを自然な関西弁1文(50文字以内)で！"
        )
        return self._ask("\n".join(parts), mode="chime_banter", max_tokens=110)

    def review_piece(
        self,
        *,
        title_ja: str = "",
        theme: str = "",
        code_lines: int = 0,
        turns: int = 0,
        fumbles: int = 0,
        summary_ja: str = "",
    ) -> str | None:
        """作品完成時に、裏の制作パイプラインが完走・保存した動きを実況する。"""
        label = title_ja or theme or "今回の作品"
        detail = "立て直しあり" if fumbles > 0 else "一発完走"
        return self.narrate_action(f"作品『{label}』完成保存→次のお題へ", detail, force=True)

    def timeout_quip(self, waiting_who: str | None, task_key: str, *, title_ja: str = "", showcase_ja: str = "") -> str | None:
        """応答待ちのつなぎに、裏のシステムが待ち対策で動いたことを実況する（PC 待ちの時は呼ばない）。"""
        if waiting_who == "robo":
            return None
        who_ja = "Mac" if waiting_who == "maru3" else "両機"
        detail = f"過去作『{showcase_ja}』へ画面切替" if showcase_ja else "自動待機中"
        return self.narrate_action(f"{who_ja}長考検知", detail, force=True)
