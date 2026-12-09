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
    "あなたは24時間ライブ配信『Quark & Qwen ライブコンビ漫才コーディング』のシステム実況司会「ぬくみ」です。"
    "MacとPCの会話やコードの中身には踏み込まず、裏側の制御システム（Python）が『いま何の判断をして、何を実行したか』だけを"
    "視聴者にわかりやすく楽しく実況します。\n"
    "ルール:\n"
    "- 必ず自然な関西弁の日本語だけで答える。アルファベットは「PC」「Mac」「Python」以外使わない"
    "（専門用語は必ずカタカナか平易な日本語にする）。\n"
    "- コードの中身やMac・PCの細かいセリフには触れず、裏のシステムが動いた出来事だけを実況する。\n"
    "- 1〜2文、45文字以内でスパッと短く（前置きや「司会：」「ぬくみ：」などのラベルは書かない）。\n"
    "- 指示されていない数字（秒数・行数・トークン数・ワット数）は絶対に捏造しない。\n"
    "- 人格攻撃・差別・下ネタ・暴力・違法行為は厳禁。"
)

_PREFIX_RE = re.compile(r"^(?:司会|ぬくみ|MC|ホスト)\s*[：:]\s*")
_EMOJI_RE = re.compile(r"[\U00010000-\U0010ffff]")
_JP_RE = re.compile(r"[\u3040-\u309f\u30a0-\u30ff\u4e00-\u9fff]")
_TECH_KANA: tuple[tuple[re.Pattern[str], str], ...] = tuple(
    (re.compile(rf"(?<![A-Za-z]){w}(?![A-Za-z])", re.I), k)
    for w, k in (
        ("recursion", "リカーション"),
        ("promise", "プロミス"),
        ("shader", "シェーダー"),
        ("canvas", "キャンバス"),
        ("function", "関数"),
        ("loop", "ループ"),
        ("code", "コード"),
        ("bug", "バグ"),
        ("glitch", "グリッチ"),
        ("memory", "メモリ"),
        ("stack", "スタック"),
        ("cache", "キャッシュ"),
        ("frame", "フレーム"),
        ("pixel", "ピクセル"),
    )
)


def clean_mc_line(raw: str, max_chars: int = 68) -> str:
    """LLM の出力から司会用のきれいな関西弁 1 文を取り出す。使えなければ空文字。"""
    s = (raw or "").strip()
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
        max_tokens: int = 56,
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

    def _post_chat(self, system: str, user: str, max_tokens: int | None = None) -> tuple[str, dict]:
        payload = {
            "model": self.model,
            "messages": [
                {"role": "system", "content": system},
                {"role": "user", "content": user},
            ],
            "max_tokens": int(max_tokens or self.max_tokens),
            "temperature": self.temperature,
            "stream": False,
            "cache_prompt": True,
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
            "tok_s": round(float(tok_s), 1) if isinstance(tok_s, (int, float)) else None,
        }
        return text, meta

    def _ask(self, user: str, *, mode: str, force: bool = False, max_tokens: int | None = None) -> str | None:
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
                raw, meta = self._post_chat(MC_SYSTEM_BASE, user, max_tokens=max_tokens)
        except (urllib.error.URLError, TimeoutError, OSError, ValueError, RuntimeError) as exc:
            self._down_until = time.monotonic() + self.cooldown_s
            self.last_meta = {"mode": mode, "ok": False, "err": f"{type(exc).__name__}:{str(exc)[:60]}"}
            return None
        cleaned = clean_mc_line(raw)
        if not cleaned:
            self.last_meta = {"mode": mode, "ok": False, "err": "empty_or_invalid", **(meta or {})}
            return None
        self._last_spoke = time.monotonic()
        self.last_meta = {"mode": mode, "ok": True, **(meta or {})}
        return cleaned

    def narrate_action(self, action_ja: str, detail_ja: str = "", *, force: bool = False) -> str | None:
        """裏側の Python システムが実行したアクションを視聴者向けにわかりやすく1文実況する。"""
        act = (action_ja or "").strip()
        if not act:
            return None
        info = f"出来事: {act}"
        if detail_ja:
            info += f"\n補足: {detail_ja.strip()}"
        user = (
            f"{info}\n\n"
            "この裏側システムの動きを、司会ぬくみとして視聴者が「へぇ〜！」と楽しく聞ける関西弁1文で実況して"
            "（コードの中身や勝手な数字は言わない）。"
        )
        return self._ask(user, mode="narrate_action", force=force)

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
        detail = (
            f"お題『{label}』の完成版をアーカイブ保存し、長期記憶にも追記して次のお題会議へ切り替えた。"
            + ("途中でつまずきを自動検出して立て直した。" if fumbles > 0 else "つまずきなしでスムーズに完走した。")
        )
        return self.narrate_action("作品の完成・保存と次のお題への切り替え", detail, force=True)

    def timeout_quip(self, waiting_who: str | None, task_key: str, *, title_ja: str = "", showcase_ja: str = "") -> str | None:
        """応答待ちのつなぎに、裏のシステムが待ち対策で動いたことを実況する（PC 待ちの時は呼ばない）。"""
        if waiting_who == "robo":
            return None
        who_ja = "Mac" if waiting_who == "maru3" else "両機"
        detail = f"{who_ja}の長考を検知した。" + (
            f"待ち時間のあいだ、過去作『{showcase_ja}』を画面へ切り替えた。" if showcase_ja else "応答が返るまで自動で待機している。"
        )
        return self.narrate_action("長考検知と画面の自動つなぎ", detail, force=True)
