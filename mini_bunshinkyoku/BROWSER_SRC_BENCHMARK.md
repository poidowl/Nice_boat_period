# `browser_src` オフライン測定記録（§10）

## 1. 1行テレメトリと測定コマンド

`browser_src` がオンの間（または比較用に `BROWSER_SRC_BENCH=1` を付けたとき）、5秒ごとに stderr と `<work>/browser_src/metrics.jsonl` へ 1 行ずつ `FRAME` 時間（平均 / p95 / 最大 ms）と実効キャプチャ fps（`cap_fps`）を記録します。

M1 実機でオンエアに `browser_src.on` を置く前に、ライブディレクトリ（`/Users/yy/Nice_boat_period_minimal`）を触らず別 worktree / クローン上で以下を実行すると、オフライン（`--from-obs` なし・一時 `--work`）で **A（オフ）/ B（Chrome GPUあり）/ C（Chrome `--disable-gpu`）** を 30 秒ずつ自動計測し、JSON で出力します。

```bash
cd mini_bunshinkyoku
cargo build --release
/usr/bin/python3 scripts/measure_browser_src.py --duration-sec 30 --out-json /tmp/m1_browser_src_abc.json
```

## 2. ビルド・単体検証環境での 30 秒オフライン実測（Linux Pre-flight: A vs B パイプライン）

Chrome 非搭載の検証環境にて、`mini_bunshinkyoku` リリースバイナリ（30 fps）＋ `browser_src_helper.py` ＋ 常駐 `ffmpeg`（MPJPEG → 390×338 RGB24）＋ `frame.bin` 原子更新（12 fps）＋ `browser_src::blit` 行コピーまでの実測値（各 30 秒）は以下のとおりです。

| ケース | モード | FRAME avg (ms) | FRAME p95 (ms) | 実効 cap_fps | Renderer CPU / RSS | Helper CPU / RSS | Decode ffmpeg CPU / RSS | Swap | 終了後残存PID |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| **A: スイッチオフ** | `off` | 1.79 | 1.83 | 0.00 | 17.4% / 58.5 MiB | 0.0% / 0.0 MiB | 0.0% / 0.0 MiB | 0.0M | `[]` (0件) |
| **B: スイッチオン (12fps decode+blit)** | `on` (`mpjpeg`→`frame.bin`→`blit`) | 1.84 | 1.91 | 11.97 | 17.6% / 58.9 MiB | 8.7% / 46.5 MiB | 1.4% / 48.8 MiB | 0.0M | `[]` (0件) |

- 30 fps レンダラ側の追加コストは **平均 +0.05 ms / p95 +0.08 ms**（予算 33.3 ms・目安上限 25 ms に対して十分な余裕）、常駐メモリ増加は **+0.4 MiB**（390×338 RGB24 `Arc` バッファ相当）。
- M1 実機では上記 `scripts/measure_browser_src.py --duration-sec 30` を実行することで `/Applications/Google Chrome.app/Contents/MacOS/Google Chrome` を含む **A / B (GPU on) / C (`--disable-gpu`)** の Chrome RSS・`memory_pressure`・`vm.swapusage` がそのまま採取されます。

## 3. Linux 実 Chrome での 12 秒 A/B/C（レビュー時に実測。M1 実機の数字は未取得）

`BROWSER_SRC_CHROME=/usr/bin/google-chrome python3 scripts/measure_browser_src.py --duration-sec 12`（Chrome 156 / Linux / ソフトウェア GL）。**M1 では必ず同じコマンドで測ってからオンにすること。**

| ケース | FRAME avg / p95 (ms) | cap_fps | Renderer CPU / RSS | Helper CPU / RSS | Chrome CPU / RSS 合計 | decode ffmpeg CPU / RSS | Swap | 残存PID |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| A: オフ | 1.70 / 2.18 | 0.00 | 22.6% / 58.4 MiB | - | - | - | 0.0M | 0 |
| B: オン（GPU あり） | 1.78 / 2.19 | 11.98 | 23.0% / 58.5 MiB | 2.6% / 23.8 MiB | 95.8% / 1315 MiB | 2.0% / 50.7 MiB | 0.0M | 0 |
| C: オン（`--disable-gpu`） | 1.61 / 1.58 | 11.79 | 20.9% / 58.5 MiB | 2.3% / 23.8 MiB | 80.4% / 1314 MiB | 1.9% / 50.9 MiB | 0.0M | 0 |

- レンダラの FRAME は影響なし。重いのは Chrome 本体（RSS は子プロセス合計で共有ページを二重に数えるため過大。M1 の 8GB では要実測）。
- 初回 `Target.createTarget` に `width`/`height` を渡すと Chrome 156 が拒否するため、ヘルパー側で外した（`Target position can only be set for new windows`）。
