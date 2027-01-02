#!/usr/bin/env python3
"""オート推論火加減調整システム（SimmerGovernor）。

音声読み上げ（tokiko）の再生待ちで生じる実測の遊休時間（`idle_wait_ms`）と
未放送スプール行列の深さ（`queue_depth`）を毎ターン監視し、2台のローカルLLMの推論火力を
0（とろ火）〜 3（強火）の4段階で自動フィードバック制御する。

制御則:
- **緊急消火（待ちゼロ検知）**:
  - `queue_depth == 0`（放送バッファが空＝無音寸前）なら、現在レベルに関わらず即座に `L0（とろ火）` へ直行。
  - `idle_wait_ms < LOW_WAIT_MS`（350ms 未満＝ほぼ待ち無し）なら 1段階火力を下げる（`-1`）。
- **ちょろちょろ昇温（余裕検知）**:
  - `queue_depth >= ahead` かつ `idle_wait_ms >= HIGH_WAIT_MS`（1,200ms 以上遊んで待っていた）なら
    1ターンにつき 1段階だけ火力を上げる（`+1`、最大 `L3`）。
- **安定維持**:
  - `350ms <= idle_wait_ms < 1,200ms` のスイートスポットでは現在の火力をキープする。

各レベルの推論内容:
- `L0`（とろ火）: Mac / PC とも思考オフ・1発最速生成（無音回避最優先）
- `L1`（弱火）  : PC（Quark 150M）のみ RL モノローグ思考 ON（`max_tokens=180`）。Mac は思考オフ即答
- `L2`（中火）  : PC は RL 思考 ON × Best-of-2 選抜、Mac（Qwen4 35B）も `reasoning_effort="low"` 思考 ON（`max_tokens=200`）
- `L3`（強火）  : PC は RL 思考 ON × Best-of-3 ガチャ → Mac（35B）が一番面白い1本を審査選抜、Mac 自身も `reasoning_effort="low"`（`max_tokens=240`）
"""
from __future__ import annotations

import json
import time
from pathlib import Path

MAX_LEVEL = 3
LOW_WAIT_MS = 350
HIGH_WAIT_MS = 1200

LEVEL_NAMES = {
    0: "とろ火(L0:最速即答)",
    1: "弱火(L1:PC思考ON)",
    2: "中火(L2:両機思考ON+PC二択)",
    3: "強火(L3:PC三連ガチャMac審査+両機思考)",
}


class SimmerGovernor:
    def __init__(self, work: Path | str | None = None):
        self.work = Path(work) if work is not None else None
        self.level: int = 0
        self.ema_wait_ms: float = 0.0
        self.last_wait_ms: int = 0
        self.last_queue: int = 0
        self.transitions: int = 0

    def label(self) -> str:
        return LEVEL_NAMES.get(self.level, f"L{self.level}")

    def reset_to_zero(self, reason: str = "emergency") -> tuple[int, int, str]:
        prev = self.level
        self.level = 0
        self.ema_wait_ms = 0.0
        if prev != 0:
            self.transitions += 1
        self._persist(reason)
        return prev, self.level, reason

    def watch_off(self) -> bool:
        return (Path.home() / "nukumi_autofix" / "air_watch.off").exists()

    def _cap(self) -> dict:
        """<work>/simmer_cap.json {"max_level": N, "until_ts_ms": T} が有効なら N を返す（air_watch が書く）。"""
        if self.work is None:
            return {}
        try:
            d = json.loads((self.work / "simmer_cap.json").read_text(encoding="utf-8"))
            if isinstance(d, dict) and time.time() * 1000 < float(d.get("until_ts_ms", 0)):
                if d.get("set_by") == "air_watch" and self.watch_off():
                    return {}
                return d
        except (OSError, ValueError, TypeError):
            pass
        return {}

    def supply_relief(self) -> bool:
        d = self._cap()
        return d.get("set_by") == "air_watch" and d.get("cause") == "autonomy"

    def cap_level(self) -> int | None:
        try:
            return max(0, min(MAX_LEVEL, int(self._cap()["max_level"])))
        except (KeyError, ValueError, TypeError):
            return None

    def observe_turn(self, idle_wait_ms: int, queue_depth: int, ahead: int = 2, backlog: bool = False) -> dict:
        """1ターン終了時の実測待ち時間と未放送キュー数から、次ターンの火加減レベルを更新する。
        backlog=True（放送側が詰まって待たされている）なら余裕と見なさず、上げずに1段下げる。"""
        w = max(0, int(idle_wait_ms))
        q = max(0, int(queue_depth))
        ah = max(1, int(ahead))
        self.last_wait_ms = w
        self.last_queue = q
        self.ema_wait_ms = w if self.ema_wait_ms == 0.0 else (0.6 * w + 0.4 * self.ema_wait_ms)

        prev = self.level
        reason = "hold"
        if q == 0:
            # 待ちゼロ（放送バッファ空）→ 無音を防ぐため即座にとろ火へ落とす
            self.level = 0
            reason = "zero_queue_drop"
        elif w < LOW_WAIT_MS or q < ah:
            if self.level > 0:
                self.level -= 1
                reason = "low_slack_step_down"
        elif w >= HIGH_WAIT_MS and q >= ah:
            if backlog:
                # 行列が詰まったまま長く待った＝余裕ではなく放送側の滞留。火力は上げない
                if self.level > 0:
                    self.level -= 1
                    reason = "backlog_step_down"
                else:
                    reason = "backlog_hold"
            elif self.level < MAX_LEVEL:
                self.level += 1
                reason = "high_slack_step_up"
        cap = self.cap_level()
        if cap is not None and self.level > cap:
            self.level = cap
            reason = "cap_file"

        changed = self.level != prev
        if changed:
            self.transitions += 1
        self._persist(reason)
        return {
            "prev": prev,
            "level": self.level,
            "label": self.label(),
            "changed": changed,
            "reason": reason,
            "idle_wait_ms": w,
            "ema_wait_ms": round(self.ema_wait_ms, 1),
            "queue": q,
        }

    def plan_for(self, who: str, *, is_quark: bool = False, attempt: int = 0) -> dict:
        """指定された芸人（'robo' / 'maru3'）の今ターンの推論パラメータ計画を返す。
        リトライ時（attempt > 0）は安全のため常に L0（思考オフ最速）に落とす。"""
        cap = self.cap_level()
        if cap is not None and self.level > cap:
            self.level = cap
        lvl = 0 if attempt > 0 else self.level
        if is_quark:
            if lvl == 0:
                return {"level": 0, "think": False, "effort": None, "max_tokens": 56, "candidates": 1, "mac_judge": False}
            if lvl == 1:
                return {"level": 1, "think": True, "effort": None, "max_tokens": 180, "candidates": 1, "mac_judge": False}
            if lvl == 2:
                return {"level": 2, "think": True, "effort": None, "max_tokens": 210, "candidates": 2, "mac_judge": False}
            return {"level": 3, "think": True, "effort": None, "max_tokens": 220, "candidates": 3, "mac_judge": True}

        # Mac (Qwen4-35B) または通常の大規模モデル
        if lvl <= 1:
            return {"level": lvl, "think": False, "effort": "off", "max_tokens": 80, "candidates": 1, "mac_judge": False}
        if lvl == 2:
            return {"level": 2, "think": True, "effort": "low", "max_tokens": 200, "candidates": 1, "mac_judge": False}
        return {"level": 3, "think": True, "effort": "low", "max_tokens": 240, "candidates": 1, "mac_judge": False}

    def _persist(self, reason: str) -> None:
        if self.work is None:
            return
        try:
            self.work.mkdir(parents=True, exist_ok=True)
            payload = {
                "level": self.level,
                "label": self.label(),
                "reason": reason,
                "last_wait_ms": self.last_wait_ms,
                "ema_wait_ms": round(self.ema_wait_ms, 1),
                "last_queue": self.last_queue,
                "transitions": self.transitions,
                "updated_at_ms": int(time.time() * 1000),
            }
            p = self.work / "simmer_state.json"
            tmp = p.with_suffix(".tmp")
            tmp.write_text(json.dumps(payload, ensure_ascii=False), encoding="utf-8")
            tmp.replace(p)
        except OSError:
            pass
