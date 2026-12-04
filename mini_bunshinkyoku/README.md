# mini_bunshinkyoku（ミニマル文心局 v0.2）

`ローカルLLM → Nice_boat_period → OBS` から **OBS・VOICEVOX・Node.js をすべて撤去**し、純Rust単一バイナリ（外部クレート `0`）＋内蔵物理声道TTS `tokiko`（`src/kuda/`）＋`ffmpeg` / `openssl` 直送だけで番組映像・口パク・Niceboat字幕・1kHzピー音・緊急避難（`NICE_BOAT`）・鍵ゼロ露出RTMPS送出を完結させる最小放送エンジンです。

## ディレクトリ構成（外部クレート `0`）

- `src/kuda/` — **純Rust内蔵 `tokiko`（KUDA）4分岐ケリー・ロックバウム声道TTS**（0バイト重み・24kHz合成 約90ms・`work/voices.json` ホットリロード対応）
- `src/fuse.rs` — **No Text, No Air 安全ヒューズ**（漢字＋ひらがな二重検品・境界ガード・`■■■` 伏字・`ViewerComment` の `SilentDrop` 分離）
- `src/obs_import.rs` — **`--from-obs` 設定引き継ぎ＆OBS稼働インターロック**（`global.ini` の `ProfileDir` から `service.json` をメモリ直読み・`pgrep -ix obs` で二重配信阻止）
- `src/rtmp_relay.rs` — **`ps aux` 鍵ゼロ化ローカルRTMP→RTMPS中継**（`ffmpeg` には同長ダミー鍵を渡し、`releaseStream` / `FCPublish` / `publish` のダミー鍵をメモリ内で本物に置換して `openssl s_client` へ中継）
- `src/audio.rs` — 3ms フェード付き 1kHz ピー音スプライサ、フレーム単位の口パク RMS 解析
- `src/stage.rs` & `scripts/render_sub_pgm.py` — 1280x720 @ 30fps RGB24 スタジオ描画＋Niceboat字幕カード（LIVE/BEEPバッジ・`■■■` アンバー伏字）＋`NICE_BOAT` 避難画面
- `src/rust_nukumi.rs` & `src/nukumi_outfit.rs` & `assets/rust_nukumi/` & `scripts/bake_rust_nukumi.py` — **ハイスピードRustぬくみ（実験）**: Canvasぬくみの動かん部分を衣装ごとに焼いた RGBA 層と、目・眉・口の形の多角形データを、毎フレーム CPU で貼る・塗る（約1.4ms/フレーム）。口は tokiko のモーラ時刻表（`kuda::MouthSpan`）に合わせる。右の側柱（x 851..1271, y 150..720）に出る。台本（shelf 寸劇・`interview_*`・LLM の1拍）が切り替わるたびに Canvasぬくみの `LOOKS` 順で一着進め、手元に目立つ字幕でその衣装名を出す。順番は `<--work>/rust_nukumi_outfit` に残す。止める: 起動時 `RUST_NUKUMI=0`、配信中は `<--work>/rust_nukumi.off`。名前だけ消す: `RUST_NUKUMI_LABEL=0` または `<--work>/rust_nukumi_label.off`。着替えを止める: `RUST_NUKUMI_ROTATE=0` または `<--work>/rust_nukumi_rotate.off`。
- `src/roles.rs` — **話者ごとの口（口パク分離）**: 話者名から役を決める。`ぬくみ`＝中央の丸三つぬくみ、`ロボアンカ`、`司会`＝右の着替えぬくみ（Rustぬくみ・司会）。それぞれ自分の行だけ口が動く。司会の名前に `ぬくみ` は入れない（`司会ぬくみ` も司会として読む）。司会の行ではカメラは動かず、ゲストも出ない。司会の声は `司会`（丸三つとロボの中間、`work/voices.json.example`）。旧の一本口に戻す: 起動時 `MOUTH_SPLIT=0`、配信中は `<--work>/mouth_split.off`（約1秒ごとに確認）。
- `src/manzai.rs` — **漫才スプール取り込み**: `scripts/manzai_loop.py` が `<--work>/manzai_spool/<seq>.json`（`seq`,`round`,`speaker`,`text`,`kind`=`llm`|`mc`,`brain`,`topic`,`role`=`robo`|`maru3`|`mc`）に1行ずつ置き、放送ループが番号順に取って `<--work>/manzai_ack.jsonl` に `queued`/`aired`（`aired_ts_ms`,`dur_ms`）/`dropped`/`skipped` を返す。LLMの行が禁止語に当たったら NICE_BOAT にせず落として ack（再生成はオーケストレーター）、それ以外は従来どおり NICE_BOAT。スプールが空なら何もしない。行が来ている間は棚が待ち、30秒来なければ棚に戻る。1ラウンド＝1台本（`manzai:<round>`）で着替える。芸人は自分の芸名でしゃべる（既定 `くえんPCふぉー`＝ロボアンカの絵と声、`Qwenまっく4`＝丸三つぬくみの絵と声。芸名に `ロボ`/`ぬくみ` は入れない）。芸名と絵の対応は `src/roles.rs` の芸名表で、既定の2つは常に登録済み、改名したらスプールの `role` で自動登録される。一人称の決まり（ロボ側＝ボク、ぬくみ側＝ワシ）も絵の側に従い、外れたLLM行は `persona_drift` で落とす。止める: `MANZAI=0` または `<--work>/manzai.off`（溜まった行は `skipped`）。司会の行だけ止める: `MANZAI_MC=0` または `<--work>/manzai_mc.off`。
- `src/air.rs` — `pipe:0`（映像）＋`/tmp/*.pcm` FIFO（音声）の無音途切れゼロ `ffmpeg` 直送エンジン
- `src/main.rs` — `work/` 平文ファイル血流ループ（`work/STOP` 退避＆削除復帰、`work/now.txt` お便り、`work/voices.json` 声パラメータ、`work/shelf/*.txt` 棚）

## 使い方

### 1. 安全なローカル `.mp4` 試運転（デフォルト：外へは一切飛びません）

```bash
cargo test
cargo run --release
# -> ./work/air_preview.mp4 に20秒プレビューを生成
```

### 2. JS版 `tokiko` で作った声パラメータの反映（再ビルド不要）

`work/voices.json.example` を `work/voices.json` にコピーして数値（`hz`, `flatHz`, `smile`, `rdBase`, `scoop`, `rate` 等）を書き換えるだけで、配信中でも次のセリフから即時反映されます。

### 3. M1 Mac での OBS 設定事前チェック（鍵の中身は一切表示しません）

```bash
cargo run --release -- --doctor-obs
# -> {"ok":true,"obs_running":true,"scheme":"rtmps","host":"a.rtmp.youtube.com","port":443,"app":"live2","key_len":24}
```

### 4. OBS を閉じて本番 YouTube Live 送出（`--from-obs`）

```bash
# OBS起動中ならインターロックで自動アボートします。OBS終了後に実行：
cargo run --release -- --from-obs --work ./work --scripts ./scripts
```

- **物理緊急退避＆復帰**: `touch ./work/STOP` で即座にキュー破棄＋`NICE_BOAT` 無音避難、`rm ./work/STOP` で `LIVE` 復帰。
- **視聴者コメント投入**: `echo "今夜もぬるいね！｜こんやもぬるいね！" > ./work/now.txt`

### 5. 台本を磨く（画面はそのまま）

配信のプログラムとは別に `daihon_kobo` があります。ローカルの文章係に、今ある台本の言い回しだけを磨かせて、放送が読んでいる棚へ足します。新しい配信の仕組みは足していません。一回で磨くのは数本までで、一日分の時間割は作りません。

文章係の住所は、放送の `--llm-url` と同じ種類（`http://` で始まるチャットの入口）です。モデル名を省くと `mlx-community/Qwen3-30B-A3B-Instruct-2507-4bit` を送ります。重みファイルは入れません。

ビルド道具で放送プログラムを作ると、台本工房も同じ場所に出来ます。

```bash
./target/release/daihon_kobo --llm-url http://127.0.0.1:8090/v1/chat/completions --work ./work
```

- 磨いた台本: `./work/shelf/kobo_<時刻>_<番号>.txt`（今ある台本ファイルは書き換えません）
- 新しいお題: `./work/topics.txt` の末尾（今ある行は残します）

`--work` は放送プログラムと同じフォルダにしてください。放送は再起動なしで、次の棚読み込みからこの台本を拾います。配信の鍵、配信の開始、`work/STOP` は人の手元のままです。
