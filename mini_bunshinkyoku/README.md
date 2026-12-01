# mini_bunshinkyoku（ミニマル文心局）

`ローカルLLM → Nice_boat_period → OBS` の **OBS と VOICEVOX を丸ごと撤去**し、純Rust（外部クレート `0`）＋自作物理声道TTS `tokiko`（`kuda.mjs`）＋`ffmpeg` 直送だけで番組映像・口パク・字幕・1kHzピー音・緊急避難（`NICE_BOAT`）を完結させる最小放送エンジンです。

## 3台構成「文心局」での役割マッピング

| 拠点 | マシン | 役割 |
| :--- | :--- | :--- |
| **🏯神社** | Windows PC (`RTX 4060 8GB` / `Strata 0.2.13` + `Qwen3.8-Flash-Next Q2_0`) | 長尺ネタ帳の事前仕込み（`work/shelf/*.txt` への書き出し）または `--llm-url` 提供 |
| **📿イタコ** | M6 Mac mini 32GB | 視聴者コメント選別・掛け合い台本生成（`work/now.txt` 更新、またはローカル OpenAI 互換 API） |
| **📡放送局** | M1 Mac mini 8GB | 本リポジトリ `mini_bunshinkyoku` 実行（`kuda.mjs` 音声合成＋安全ヒューズ＋RGB24描画＋`h264_videotoolbox` で送出） |

## ディレクトリ構成（1ファイル1責務・外部クレート0）

- `src/fuse.rs` — **No Text, No Air 安全ヒューズ**（正規化・形態素境界ガード・`■■■` 伏字・`ViewerComment` の `SilentDrop` 分離）
- `src/audio.rs` — 24kHz 16bit WAV デコーダ、3ms フェード付き 1kHz ピー音スプライサ、フレーム単位の口パク RMS 解析
- `src/stage.rs` — 1280x720 @ 30fps 純Rust RGB24 ソフトウェア描画（`ぬくみ`＆`ロボ` 口パクスタジオ＋P6/P5字幕合成＋`NICE_BOAT` ヨット避難画面）
- `src/air.rs` — `pipe:0`（映像）＋`/tmp/*.pcm` FIFO（音声）の2系統を `ffmpeg` へ無音途切れゼロで直送する送出器
- `src/main.rs` — `work/` 平文ファイル血流ループ（`work/STOP` 物理緊急停止、`work/now.txt` 1件つまみ上げ、`work/shelf/*.txt` 棚フォールバック）
- `vendor/kuda.mjs` & `scripts/kuda_say.mjs` — `tokiko` 物理声道TTS（`24,000Hz` モノラルPCM＋モーラ単位のピー音ミリ秒区間算出）
- `scripts/render_sub_pgm.py` — `ffmpeg` の `drawtext` 非依存で日本語字幕を P6 PPM マスク化する極小スクリプト（macOS 標準 JXA `AppKit` / Pillow 両対応）

## 安全なローカル `.mp4` 試運転（デフォルト：本番配信には一切触れません）

本番稼働中の放送を絶対に止めないよう、デフォルト出力はローカル `.mp4` ファイルになっています。

```bash
cargo test
cargo run --release -- --work ./work --scripts ./scripts --out ./work/air_preview.mp4 --duration-sec 20
```

- **物理緊急停止テスト**: 実行中に別ターミナルで `touch ./work/STOP` を叩くと、再生キューが即座に破棄され `NICE_BOAT` 画面＋完全無音へ移行します。
- **視聴者コメント投入テスト**: `echo "今日のヒーターあったかいね｜きょうのひーたーあったかいね" > ./work/now.txt` で次のビート境界に1件だけ拾われます（荒らしやプロンプトインジェクションは `SilentDrop` で無視され、`NICE_BOAT` 乗っ取りは起きません）。
- **YouTube Live 本番送出時のみ**: 明示的に `--rtmp-url "rtmps://a.rtmp.youtube.com/live2/..."` を渡したときだけ RTMP 送出に切り替わります（macOS では自動で `h264_videotoolbox` ハードウェアエンコードを使用）。
