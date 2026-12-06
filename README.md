# Nice_boat_period (`sing_like_talkin`)

**2台のローカル LLM（書く・レビューする）と、純 Rust 製の最小安全放送出口をテキスト境界で分離した、OBS・VOICEVOX 不要の自己オーケストレーション＆ストリーミング試作システム。**

## 設計思想

1. **No Text, No Air（放送出口の安全境界・Rust）**
   - すべての発話は TTS 合成前に `mini_bunshinkyoku/src/fuse.rs` を通過する。
   - 危険語・個人情報・プロンプト注入を検知した場合は音声を合成せず強制的に `NICE_BOAT` 避難画面へ切り替え、規約境界の語は 1 kHz ピー音＋字幕伏せ字（`■`）へ差し替える。
   - 画面描画 (`stage.rs`) は `<work>/canvas.json` のホワイトリスト図形のみを描き、その上から Rust 固定の字幕カード・`LIVE`/`BEEP` バッジ・全画面 `NICE_BOAT` を重ねるため、LLM 側から関所表示を上書きできない。
2. **No Gate, No Exec（コード生成・実行の安全境界・Python）**
   - ローカル LLM が生成した Python コードは既定で一切実行しない（`--exec-mode none`）。
   - 静的 AST 検査・危険構文検出・レビュアー承認ゲートを通った提案だけを保存し、実行検証が必要な場合も OS レベル隔離（`--exec-mode sandbox`）のみを許可し、隔離環境が使えない場合はホスト実行へフォールバックせずフェイルクローズする。

## アーキテクチャ

```text
[Process 1: Python 3 stdlib のみ / 依存 0]  mini_bunshinkyoku/duo/
  Writer LLM (例: :8090) ──▶ Draft / Revise ──▶ Layer 0 静的 AST 検査 (sandbox.py)
         ▲                                              │
         └──── Reviewer LLM (例: :8080) ◀───────────────┘
                        │
                        ├──▶ 提案保存: <work>/duo/proposals/<stamp>/
                        │
   ════════ テキスト専用ファイルシステム境界（配信鍵・実行権限を完全分離） ════════
                        │  write: <work>/manzai_spool/<seq:016d>.json (atomic)
                        │  write: <work>/canvas.json (atomic, --allow-canvas 時)
                        │  read : <work>/manzai_ack.jsonl
                        ▼
[Process 2: 純 Rust / 外部クレート 0]       mini_bunshinkyoku/
  manzai_spool (フォールバック: shelf)
    ──▶ fuse.rs (No Text, No Air)
    ──▶ kuda/ 内蔵声道 TTS + audio.rs (1kHz ピー音・口パク RMS)
    ──▶ stage.rs (1280x720 白紙安全キャンバス + Rust 固定オーバーレイ)
    ──▶ air.rs + obs_import.rs / rtmp_relay.rs (ffmpeg MP4 / 鍵ゼロ露出 RTMPS)
    ──▶ manzai_ack.jsonl
```

## 3 層セキュリティモデル

| 層 | 担当 | 動作 |
|---|---|---|
| **Layer 0（既定）** | `duo/sandbox.py` (`--exec-mode none`) | **非実行ゲート**。`ast.parse` 構文検査、危険な import / builtin / dunder / 機密パスリテラル検出、サイズ・行数上限、`canvas.json` ホワイトリスト検証、`<work>/duo/proposals/` への提案保存のみを行う。静的検査に失敗した場合、Reviewer が `APPROVE` を返しても強制的に `REQUEST_CHANGES` へ降格する。 |
| **Layer 1（オプトイン）** | `duo/sandbox.py` (`--exec-mode sandbox`) | **OS レベル隔離実行**。Layer 0 通過後に macOS `sandbox-exec` または Linux `docker --network=none --read-only --pids-limit=32 --memory=256m --cpus=0.5` でタイムアウト付き実行する。隔離環境が利用できない場合はフェイルクローズし、ホスト上の `python3` では絶対に実行しない。 |
| **Layer 2（放送出口隔離）** | `mini_bunshinkyoku/src/` (`fuse.rs`, `stage.rs`, `obs_import.rs`, `rtmp_relay.rs`) | **放送関所＋配信鍵メモリ隔離**。発話は `fuse.rs` で二重検品され、`stage.rs` の固定オーバーレイは上書き不可。配信鍵は `obs_import.rs` がメモリへ直接読み込み、`rtmp_relay.rs` が `ffmpeg` 引数から鍵を隠蔽するため、Python / LLM 側からも `ps` からも鍵は見えない。 |

## ディレクトリ構成

- `mini_bunshinkyoku/` — Rust 放送出口（外部クレート 0）＋ Python デュアル LLM 試作（標準ライブラリのみ）
  - `mini_bunshinkyoku/src/` — Rust コア 12 モジュール＋`main.rs`＋内蔵 `kuda/` TTS
  - `mini_bunshinkyoku/duo/` — ゼロ依存 Python 3 デュアル LLM「書く・レビューする」プロトタイプ
  - `mini_bunshinkyoku/scripts/` — 字幕カード描画 (`render_sub_pgm.py`)・プッシュ前統合検証 (`verify_before_push.sh`)
  - `mini_bunshinkyoku/work/` — フォールバック台本 (`shelf/demo_01.txt`)・声設定例 (`voices.json.example`)

## クイックスタート

以下のコマンドは `mini_bunshinkyoku/` ディレクトリ内で実行します。

### 1. ビルド・単体テスト・プッシュ前統合検証

```bash
cd mini_bunshinkyoku

# Rust テスト・リリースビルド
cargo test
cargo build --release

# Python デュアル LLM 単体・モック結合テスト
python3 -m unittest discover -s duo -p "test_*.py" -v

# 字幕レンダラ自己テスト
python3 scripts/render_sub_pgm.py --self-test

# 全工程一括検証（Rust + Python + オフライン MP4 + Python→Rust スプール疎通）
./scripts/verify_before_push.sh
```

### 2. オフライン `.mp4` 試運転（外部通信なし）

```bash
cd mini_bunshinkyoku
./target/release/mini_bunshinkyoku --offline-fast --duration-sec 6 --out /tmp/preview.mp4
```

### 3. Python デュアル LLM の単体ドライラン（`--no-air`）

放送エンジンを起動せず、2 台の OpenAI 互換ローカル LLM（例: Writer `:8090`, Reviewer `:8080`）だけで 1 サイクル実行して提案を `<work>/duo/proposals/` に保存します。

```bash
cd mini_bunshinkyoku
python3 -m duo.review_loop \
  --writer-url http://127.0.0.1:8090/v1 \
  --reviewer-url http://127.0.0.1:8080/v1 \
  --no-air \
  --cycles 1
```

### 4. デュアル LLM ＋ Rust 放送エンジンの連動運転

2 つの端末で同じ `--work ./work` を共有して起動します。

```bash
# 端末 1: Rust 放送出口（ローカル MP4 録画例。本番 RTMPS は --from-obs を使用）
cd mini_bunshinkyoku
./target/release/mini_bunshinkyoku --work ./work --duration-sec 60 --out ./work/live_preview.mp4

# 端末 2: Python デュアル LLM オーケストレータ（ホワイトリスト canvas.json 更新あり）
cd mini_bunshinkyoku
python3 -m duo.review_loop \
  --writer-url http://127.0.0.1:8090/v1 \
  --reviewer-url http://127.0.0.1:8080/v1 \
  --work ./work \
  --allow-canvas \
  --cycles 0
```

モジュール一覧・ワイヤ仕様（`manzai_spool` / `manzai_ack.jsonl` / `canvas.json`）・全 CLI フラグ・本番 RTMPS 送出手順は [`mini_bunshinkyoku/README.md`](mini_bunshinkyoku/README.md) を参照してください。
