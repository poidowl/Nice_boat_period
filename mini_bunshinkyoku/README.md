# mini_bunshinkyoku (`sing_like_talkin`)

OBS・VOICEVOX を使わず、**純 Rust 放送出口（外部クレート `0`）** と **Python 3 デュアル LLM プロトタイプ（標準ライブラリのみ、依存 `0`）** をテキスト専用ファイル境界で分離した最小放送・自己オーケストレーションシステムです。

## モジュール構成

### Rust 放送出口 (`src/`, 外部クレート `0`)

`src/lib.rs` は以下の 12 モジュールを公開し、`src/main.rs` が単一経路の放送ループを駆動します。

| ファイル | 役割 |
|---|---|
| `src/air.rs` | `pipe:0`（RGB24 映像）＋ FIFO（24 kHz PCM 音声）による無音途切れゼロの `ffmpeg` 送出エンジン（ローカル MP4 / RTMP / `LocalRtmpRelay`） |
| `src/audio.rs` | 3 ms フェード付き 1 kHz ピー音スプライサ、フレーム単位の口パク RMS 解析 |
| `src/fuse.rs` | **No Text, No Air** 安全ヒューズ（表示テキスト＋読み仮名の二重検品、`Allow` / `BeepPass` / `HardBan` / `PromptInjection`、`■` 伏せ字、`ViewerComment` の `SilentDrop` 分離） |
| `src/jsonl_io.rs` | サイズ上限付き JSONL テールローテーションと安全読み込みヘルパ |
| `src/kanji_kana.rs` | 漢字→かな読みフォールバック補助 |
| `src/kuda/` (`mod.rs`, `rng.rs`, `score.rs`, `synth.rs`, `text.rs`) | 純 Rust 内蔵 `tokiko`（KUDA）4 分岐ケリー・ロックバウム声道 TTS（重み 0 バイト、24 kHz 合成、`work/voices.json` ホットリロード対応） |
| `src/manzai.rs` | `<work>/manzai_spool/<seq:016d>.json` のアトミック取り込みと `<work>/manzai_ack.jsonl` 応答出力 |
| `src/obs_import.rs` | `--from-obs` / `--doctor-obs` 向けの OBS `service.json` メモリ直読みと `pgrep -ix obs` 二重配信防止インターロック |
| `src/roles.rs` | 話者名から口パク対象ロール（`maru3` / `robo` / `mc`）への対応表 |
| `src/rtmp_relay.rs` | `ps` へ配信鍵を露出させないローカル RTMP→RTMPS 中継（`ffmpeg` には同長ダミー鍵を渡し、メモリ上で実鍵へ置換して `openssl s_client` へ転送） |
| `src/shelf.rs` | フォールバック用静的台本棚ローダ（`<work>/shelf/*.txt`） |
| `src/stage.rs` | `1280x720 @ 30fps` RGB24 の白紙安全キャンバス（`<work>/canvas.json` ホットリロード＋口パク連動）と、上書き不可の Rust 固定オーバーレイ（`LIVE`/`BEEP` バッジ、下部字幕カード、全画面 `AirState::NiceBoat`） |
| `src/main.rs` | 単一経路ループ（`manzai_spool` → フォールバック `shelf` → `fuse.rs` → `kuda` TTS + `audio.rs` → `stage.rs` + `air.rs` → `manzai_ack.jsonl`）と `<work>/STOP` 手動退避監視 |

### Python デュアル LLM プロトタイプ (`duo/`, Python 3 stdlib のみ)

| ファイル | 役割 |
|---|---|
| `duo/__init__.py` | パッケージ定義 |
| `duo/brain.py` | ゼロ依存 OpenAI 互換 `/v1/chat/completions` クライアント（`stream=False` / `stream=True` SSE、`/v1/models` 自動検出、TTFT / `tok_s` 計測、`<think>` 除去、`BrainError`） |
| `duo/spool.py` | Rust `src/manzai.rs` 互換のアトミックスプール書込 (`{seq:016d}.tmp` → `os.replace` → `{seq:016d}.json`)、`manzai_ack.jsonl` テイラー（ローテーション追従）、`--no-air` モード |
| `duo/sandbox.py` | **No Gate, No Exec** セキュリティ境界（Layer 0 静的 AST 検査・危険構文検出、`canvas.json` ホワイトリスト検証＆アトミック書込、Layer 1 macOS `sandbox-exec` / Linux `docker` フェイルクローズ実行） |
| `duo/review_loop.py` | Writer＋Reviewer の `Draft → Static Check → Review → Revise` 自己オーケストレーションループ、片系障害時のフェイルオーバー、スプール送出、任意 `--allow-canvas` 更新、提案保存 |
| `duo/test_duo.py` | 標準ライブラリ `unittest`＋ローカルモック HTTP/SSE サーバによる単体・結合テスト群 |

### スクリプト・サンプル (`scripts/`, `work/`)

- `scripts/render_sub_pgm.py` — Niceboat 字幕カード（`386x148` バイナリ P6 PPM、黒抜き合成用）を Pillow（Linux）または macOS JXA AppKit で生成（`--self-test` 対応）
- `scripts/verify_before_push.sh` — Rust テスト＆リリースビルド・Python テスト・字幕自己テスト・オフライン `.mp4` 試運転・Python→Rust スプール＆`canvas.json` 結合検証を一括実行するプッシュ前ゲート
- `work/shelf/demo_01.txt` — フォールバック用サンプル台本（`話者：字幕｜かな` 形式）
- `work/voices.json.example` — ホットリロード用 KUDA 声プリセット例（`work/voices.json` へコピーして利用）

## ワイヤ仕様（ファイル境界契約）

### 1. スプール＆応答 (`duo/spool.py` ↔ `src/manzai.rs`)

- **スプールファイル**: `<work>/manzai_spool/<seq:016d>.json`
  - `<seq:016d>.tmp` に UTF-8 フラット JSON（ネストなし）を書き出し、`flush()` 後に `os.replace` で配置する。
  - Rust 側は 200 ms 間隔で `*.json` を辞書順に取得し、読み込んだファイルを即削除する。スプール行を受信してから 30 秒間は `shelf` フォールバックを待機する。
  - 必須フィールド:
    - `seq`: `u64`（`> 0`、単調増加）
    - `speaker`: `1..=20` 文字（例: `"Mac"`, `"PC"`, `"司会"`）
    - `text`: 非空文字列（`"字幕"` または `"字幕｜かな"`）
  - 任意フィールド: `kind` (`"llm"` | `"mc"`、既定 `"llm"`)、`round` (`u64`)、`role` (`"maru3"` | `"robo"` | `"mc"`)、`brain`、`topic`、`model`、`machine`、`tok_s` (`f64 > 0`)。
- **応答ファイル**: `<work>/manzai_ack.jsonl`（512 KB 到達時に末尾 128 KB へローテーション）
  ```json
  {"seq":17000000000000,"status":"aired","reason":"","ts_ms":1700000000100,"aired_ts_ms":1700000000100,"dur_ms":1820}
  ```
  - 非終端ステータス: `"queued"`（合成して `AirEngine` キューへ投入済み）
  - 終端ステータス: `"aired"`（再生開始済み）、`"dropped"`（形式不正・`SilentDrop`・TTS 失敗・`nice_boat:...`）、`"skipped"`（キルスイッチ有効時）

### 2. 安全キャンバス (`duo/sandbox.py` ↔ `src/stage.rs`)

- **パスと更新**: `<work>/canvas.json`（`canvas.json.tmp` → `fsync` → `os.replace` でアトミック更新）。Rust 側は 6 フレームごと（約 200 ms @ 30 fps）に `(mtime, len)` を確認してホットリロードする。
- **上限**: ファイルサイズ `<= 65536` バイト（64 KiB）、`shapes` 件数 `<= 256`、解像度 `1280x720` RGB24。
- **許可プリミティブ**:
  ```json
  {
    "bg": [18, 24, 38],
    "shapes": [
      {"kind": "rect", "x": 120, "y": 180, "w": 240, "h": 260, "color": [72, 130, 210]},
      {"kind": "circle", "cx": 240, "cy": 250, "r": 55, "color": [240, 220, 195]},
      {"kind": "ellipse", "cx": 240, "cy": 275, "rx": 16, "ry": 6, "color": [210, 80, 90], "role": "maru3", "mouth_scale": 1.2},
      {"kind": "line", "x1": 640, "y1": 100, "x2": 640, "y2": 520, "thickness": 3, "color": [90, 110, 140]}
    ]
  }
  ```
  - 許可される `kind` は `"rect"`, `"circle"`, `"ellipse"`, `"line"` の 4 種のみ。RGB 値は `0..=255` の整数。
  - 口パク連動用の任意フィールド `role` には `"maru3"` / `"robo"` / `"mc"` のみを指定する。口パク対象外の図形では **`role` キー自体を省略する**（`src/stage.rs` は `"role": ""` を不正値として扱い、キャンバス全体を待機背景へフォールバックさせるため）。`mouth_scale` は `0.0..=2.0`。
  - ファイル不在・空・サイズ超過・スキーマ違反時はクラッシュせず単色待機背景 `[18, 24, 38]` にフォールバックする。
  - Rust 固定オーバーレイ（`AirState::NiceBoat` 全画面退避、左上 `LIVE`/`BEEP` バッジ、下部字幕カード）はキャンバス描画後に必ず重ねられ、上書きできない。

### 3. 提案アーカイブ (`duo/review_loop.py`)

各サイクルの結果は `<work>/duo/proposals/<YYYYMMDD_HHMMSS_ffffff>/` に `proposal.py`, `review.md`, `history.json`, `meta.json` として保存される。

## CLI リファレンス

### Rust 放送エンジン (`mini_bunshinkyoku`)

| フラグ | 引数 | 既定値 | 説明 |
|---|---|---|---|
| `--out` | `<MP4>` | `./work/air_preview.mp4` | ローカル MP4 出力先（`--from-obs` / `--rtmp-url` 未指定時） |
| `--work` | `<DIR>` | `./work` | 共有作業ディレクトリ（`manzai_spool/`, `manzai_ack.jsonl`, `canvas.json`, `STOP`, `voices.json`, `air_log.jsonl`, `state.json` 等） |
| `--scripts` | `<DIR>` | `./scripts`（無ければリポジトリの `scripts`） | `render_sub_pgm.py` を置くディレクトリ |
| `--shelf-dir`（別名 `--shelf`） | `<DIR>` | `<work>/shelf`（未指定時はリポジトリの `work/shelf` も参照） | 静的台本棚ディレクトリ。明示指定するとリポジトリ既定棚へのフォールバックは無効化される |
| `--shelf-history` | `<PATH>` | なし | 再生済み台本履歴の保存先 |
| `--duration-sec` | `<SEC>` | MP4 時は `20`、RTMP 時は無制限 | 実時間（ウォールクロック）での自動停止秒数（`0` で無制限） |
| `--auto-recover-sec` | `<SEC>` | `8`（下限 `2`） | `NICE_BOAT` からの自動復帰クールダウン秒数 |
| `--sw-encode` | *(bool)* | `false` | ソフトウェアエンコーダ `libx264` を強制使用 |
| `--offline-fast` | *(bool)* | `false` | リアルタイム待機を外して高速にローカル MP4 を生成 |
| `--from-obs` | *(bool)* | `false` | OBS `service.json` から配信先・鍵をメモリ直読みして送出（OBS 起動中はインターロックで中止） |
| `--doctor-obs` | *(bool)* | `false` | OBS `service.json` のメタ情報を JSON 出力（鍵の中身は一切表示しない） |
| `--rtmp-url` | `<URL>` | なし | RTMP(S) 送出先 URL を直接指定（OBS 起動中は中止） |
| `--rtmp-url2` | `<URL>` | なし | 2 本目の同時送出先 URL（`ffmpeg` `tee` muxer） |
| `--plain-rtmp` | *(bool)* | `false` | YouTube `rtmp://` から `rtmps://:443` への自動昇格を無効化 |
| `--obs-config-dir` | `<DIR>` | OS 既定の OBS 設定パス | OBS 設定ディレクトリの上書き |
| `-h`, `--help` | *(bool)* | `false` | ヘルプを表示して終了 `0` |

- **手動緊急退避**: `touch <work>/STOP` で即座に `NICE_BOAT` へ退避し、`rm <work>/STOP` で `LIVE` へ復帰する。
- **声パラメータ即時反映**: `work/voices.json.example` を `<work>/voices.json` へコピーして編集すると、再ビルドなしで次の発話から反映される。
- **運用スイッチ（環境変数 / `<work>/` フラグファイル）**: `MANZAI=0` (`manzai.off`), `MANZAI_MC=0` (`manzai_mc.off`), `MANZAI_VOICE_MAP=0` (`manzai_voice_map.off`), `MANZAI_TALK_SPEED` (`manzai_speed`, 既定 `1.15`, `0.8..=1.5`), `MOUTH_SPLIT=0` (`mouth_split.off`), `MINI_FFMPEG`。

### Python デュアル LLM オーケストレータ (`python3 -m duo.review_loop`)

| フラグ | 型 | 既定値 | 説明 |
|---|---|---|---|
| `--writer-url` | `str` | `http://127.0.0.1:8090/v1` | Writer 側 OpenAI 互換ベース URL |
| `--reviewer-url` | `str` | `http://127.0.0.1:8080/v1` | Reviewer 側 OpenAI 互換ベース URL |
| `--writer-model` | `str` | `""` | Writer モデル ID（空なら `/v1/models` で自動検出） |
| `--reviewer-model` | `str` | `""` | Reviewer モデル ID（空なら `/v1/models` で自動検出） |
| `--writer-name` | `str` | `"Mac"` | Writer 話者名（`<= 20` 文字、`role="maru3"`） |
| `--reviewer-name` | `str` | `"PC"` | Reviewer 話者名（`<= 20` 文字、`role="robo"`） |
| `--work` | `str` | `"./work"` | Rust 放送エンジンと共有する作業ディレクトリ |
| `--topic` | `str` | `"2台ローカルLLMのターン制御オーケストレータを設計・実装する"` | サイクルのお題プロンプト |
| `--max-rounds` | `int` | `3` | 1 サイクル内の最大 Draft/Review ラウンド数（`>= 1`） |
| `--timeout` | `float` | `30.0` | LLM 呼び出し 1 回あたりの HTTP タイムアウト秒数 |
| `--ack-timeout` | `float` | `45.0` | `manzai_ack.jsonl` の終端ステータス待機秒数（`0` で待機スキップ） |
| `--exec-mode` | `{none,sandbox}` | `"none"` | `none`: Layer 0 静的検査のみ / `sandbox`: Layer 1 OS 隔離実行（利用不可時はフェイルクローズ） |
| `--sandbox-image` | `str` | `"python:3.12-alpine"` | Linux で `--exec-mode sandbox` 時に使う Docker イメージ |
| `--no-air` | *(flag)* | `False` | `manzai_spool/` に書かず、発話を標準出力（`[NO-AIR]`）へ出す |
| `--no-stream` | *(flag)* | `False` | SSE ストリーミングを無効化し `stream=False` で取得する |
| `--allow-canvas` | *(flag)* | `False` | 検証済みの `<work>/canvas.json` アトミック更新を許可する |
| `--cycles` | `int` | `1` | 実行サイクル数（`0` で連続運転） |

### Read/Write 分離ロボット (`python3 -m duo.rw_robot` / `rowot`)

`rowot read`（既定 PC `:8080`, `role="robo"`, 読み込み専用）と `rowot write`（既定 Mac `:8090`, `role="maru3"`, 書き込み専用）に権限を物理分離し、`<work>/robot_memory/` を挟んで質問・記憶保存・検品を回しながら放送スプールへ流します。

```bash
python3 -m duo.rw_robot \
  --reader-url http://192.168.50.228:8080/v1 \
  --writer-url http://192.168.50.185:8090/v1 \
  --work ./work \
  --cycles 0
```

- **ライブ権限没収（取り上げ）**: `touch <work>/revoke_read.off` / `touch <work>/revoke_write.off` で再起動なしに片側の権限を即時停止（`rm` で復帰）。
- **記憶の全没収リセット**: `touch <work>/reset_memory.trigger`（または起動時 `--reset-memory`）で `<work>/robot_memory/` を全消去してゼロから再開。
- **`.py` 書き込み関所**: `rowot write` が `.py` を書く際は必ず `duo/sandbox.py` の `check_python_code()` を通し、危険構文は保存前に拒否します（実行はしません）。
- **観測ログ**: 毎ターンの履歴は `<work>/duo/rw_history.jsonl`（LLM からは触れない外部パス）へ記録されます。

## 本番 RTMPS 送出（`--doctor-obs` / `--from-obs`）

```bash
# 1. OBS service.json の設定確認（配信鍵の値は表示しません）
cargo run --release -- --doctor-obs

# 2. OBS を終了してから本番送出（OBS 稼働中はインターロックで自動中止）
cargo run --release -- --from-obs --work ./work --scripts ./scripts
```

- `service.json` の `settings` に `"x_server"` と `"x_key"` を併記すると、単一エンコードのまま `ffmpeg` の `tee` muxer で同時配信できます（いずれも `LocalRtmpRelay` 経由で `ps` に鍵が出ません）。

## 検証コマンド

```bash
# Rust 単体テスト & リリースビルド（警告をエラー扱い）
RUSTFLAGS="-D warnings" cargo test
RUSTFLAGS="-D warnings" cargo build --release

# Python 単体・モック結合テスト
python3 -m unittest discover -s duo -p "test_*.py" -v

# 字幕レンダラ自己テスト
python3 scripts/render_sub_pgm.py --self-test

# ローカル .mp4 試運転（外部通信なし）
./target/release/mini_bunshinkyoku --offline-fast --sw-encode --duration-sec 6 --out /tmp/preview.mp4

# プッシュ前フル検証（上記すべて＋Python→Rust スプール＆canvas.json 結合検証）
./scripts/verify_before_push.sh
```
