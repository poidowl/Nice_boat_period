# `browser_src` オフライン測定記録（§10 / v2 コマ落ち対策版）

## 1. v1 で `cap_fps=2` になった原因と v2 の対策

1. **Chromium `DevToolsVideoConsumer` の 10 fps 上限 × `everyNthFrame=5` による 1/5 間引き（`10 / 5 = 2.0 fps`）**:
   - `Page.startScreencast` は Chromium 内部で `kDefaultMinCapturePeriod = 100 ms`（上限 10 fps）を持つため、そこに `everyNthFrame = 5`（`60 / 12` 想定）を渡すと **10 fps ÷ 5 = 秒間 2 コマ**に固定されていました。
   - **v2 対策**: `index.html` 側にドリフト無しの位相アキュムレータ（既定 `12.0 fps`、`rAF` ＋ `setInterval(16)` バックアップ付き）を置き、`renderer.render()` 直後に CDP `Runtime.addBinding`（`window.__bunshinFrame`）で JPEG を直接プッシュする方式へ変更しました（未対応ページ読込時のみ `startScreencast(everyNthFrame=1)` ＋ 静止画キープアライブへ自動フォールバック）。さらに WebGL 描画自体も秒間 60 回ではなくキャプチャ対象の 12 回だけ回すため、M1 の GPU/CPU 負荷も大幅に下がります。
2. **CDP 受信と `ffmpeg` デコード／書込の直列待ち**:
   - **v2 対策**: 1 スロット最新フレーム郵便受け（`FrameMailbox`）で CDP パイプ受信スレッドとデコードスレッドを分離し、`<work>/browser_src/frame.bin` を事前確保 2 スロットのダブルバッファ（`BSRC` v2、`790,952` bytes）にして単一 fd への `pwrite` で更新（毎フレームの `open`/`close`/`rename` を撤廃）。
3. **漫才の音声合成・字幕カード焼き（`synth_utterance` / JXA）による取り込み停止**:
   - **v2 対策**: `main.rs` ループと独立した専用バックグラウンドスレッド（`browser_src::start`、8 ms 周期で 32B ヘッダを `pread`）に分離し、台詞合成中も 3D フレームの更新が止まらないようにしました。

## 2. オフライン A/B/C 測定コマンド

```bash
cd mini_bunshinkyoku
cargo build --release
/usr/bin/python3 scripts/measure_browser_src.py --duration-sec 30 --out-json /tmp/m1_browser_src_abc.json
```

環境変数 `BROWSER_SRC_FPS`（既定 `12.0`、例: `BROWSER_SRC_FPS=15`）で再ビルドなしに目標 fps を変更できます。

## 3. 単体検証環境でのオフライン実測（A vs B v2 パイプライン）

| ケース | モード | FRAME avg (ms) | FRAME p95 (ms) | 実効 cap_fps | Renderer CPU / RSS | Helper CPU / RSS | Decode ffmpeg CPU / RSS | Swap | 終了後残存PID |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **A: スイッチオフ** | `off` | 1.93 | 1.90 | 0.00 | 23.2% / 58.5 MiB | 0.0% / 0.0 MiB | 0.0% / 0.0 MiB | 0.0M | `[]` (0件) |
| **B: スイッチオン (v2 2-slot pwrite/pread)** | `on` (`mpjpeg`→`v2 frame.bin`→`blit`) | 1.99 | 1.98 | 11.98 | 23.3% / 59.1 MiB | 1.6% / 22.1 MiB | 2.0% / 48.9 MiB | 0.0M | `[]` (0件) |

- Chrome 156 は初回 `Target.createTarget` の `width`/`height` を拒否するため、ヘルパーでは渡さず `Emulation.setDeviceMetricsOverride` で寸法を固定している（`Target position can only be set for new windows`）。
