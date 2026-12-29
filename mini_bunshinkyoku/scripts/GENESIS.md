# 配信中のぬくみの声を更新する

TTS-LABO の Genesis に concepts/genesis/on_air が入った後、minimal を通常どおり一度ビルド・反映する。既存の Genesis 導入済み環境（current/credit.txt あり）で auto_sync_minimal.sh が毎回、別プロセスで同期する。局側の Genesis 有効条件、素材、VOICEVOX、クレジットの扱いは従来どおり。

同期には Git、Python 3、Node が必要。配信ユーザー権限で poidowl/TTS-LABO の Genesis のレンダラと Neon のテストを実行するので、両ブランチの書き込み権限を管理すること。別の信頼済みミラーは NUKUMI_LAB_REMOTE で指定できる。初回取得は各ブランチの浅い fetch。通信に失敗しても配信は前版を使う。

- Genesis の render.cjs、sparkless.cjs、sieve.cjs と任意の approved-model.json をまとめ、試験音の長さ・有限値・振幅を検査してから Genesis.json を原子的に更新する。音質の優劣は判定しない。
- 追加コードが必要な場合は Genesis の `concepts/genesis/on_air/release.json` に下記マニフェストを置く。同じコミットの依存ファイルを `source/` 以下の元のパスに保存し、宣言テストと FS01 の実レンダラを実行してから切り替える。依存だけが変わったマージも自動検査。未接続の研究コードや私的な規則表は勝手に放送へ流さない。
- 従来の外部レンダラは発話ごとに1版を使う。描画失敗、1.5秒超過、異常な PCM は同じ発話を内蔵版で再生成する。明示選択した Kokoro の行ではこの再生成を行わない。
- Neon は DM01 テスト合格版を Neon.json に記録する。放送には使わない。
- 研究結果の自動採用はしない。承認した篩のモデルを下記ディレクトリに approved-model.json として一時ファイルから rename すると、次の同期で試験される。取り除けば次の同期で補正なしに戻る。

### Genesis の配信用依存ファイルの宣言

```json
{
  "abi": 1,
  "files": ["concepts/genesis/on_air/runtime.mjs", "concepts/genesis/on_air/runtime.test.mjs"],
  "tests": ["concepts/genesis/on_air/runtime.test.mjs"]
}
```

例のファイル名は説明用。実際の配信入口である `on_air/render.cjs` から `./source/concepts/genesis/...` を参照する。依存同士の相対 import は元の構造で解決される。`files` は `concepts/genesis/`、`concepts/akina/neon/`、`test/` 配下の JS ソースに限定する（最大128ファイル、合計16 MiB）。音声素材やモデルデータ、シンボリックリンクは対象外。`tests` は同じ一覧内の Node テスト（1〜16本）。テストまたは描画の失敗・ファイル欠損・マニフェストの不意な消失では直前の版を保持する。従来の3ファイルだけのリリースはそのまま対応。心理モデルそのものを有効化するには、著者が配信用入口と必要なローカルデータを明示的に接続する必要がある。

Kokoro 配信用の宣言では `clock_probe` を必須にする（`files` 内の JS パス）。本番と同じ入口を呼ぶ薄い試験用 CLI として、標準入力 JSON `{"reading":"きょーー"}` を受け、標準出力で JSON `moras`（実際の読み順）、`marks`（各 [開始, 中心, 終端]、10 ms刻み）、`fs01` / `before_fs01`、`pcm_f32` / `before_pcm_f32`（メタデータ投影前後の実際のバイト列 Base64）を返す。局側は独立に固定8ケースを検査、同一拍数でも語の違い、長音・連続/終端促音の脱落、逆順や重複時刻、PCM/FS01の変更、欠損・非有限値を拒否する。テスト専用の偽の出力ではなく配信入口の実装から取る。数値と音声は試験中だけローカルに置く。これは実装と接続して初めて働くゲートであり、現在の3ファイルの旧リリースを変更するものではない。

以下はリポジトリのルートから実行。status.json は同期、last-render.json は直近の外部レンダラ試行結果。画面の局バイナリ版とは別に確認する。

```sh
d="$HOME/.local/share/nukumi-genesis/engines"
mkdir -p "$d"
python3 mini_bunshinkyoku/scripts/sync_genesis.py
cat "$d/status.json" "$d/last-render.json"
```

### 同じ FS01 版で承認済みの現行組と直前組を切り替える

1. 局と同じ私用設定で、退避した対象組の `kokoro-pairs/selected` を原子的に戻す。起動時の組へ戻す場合は `selected` を私用領域へ退避し、同期にも起動時の3変数を渡す。両組のファイルは残す。
2. `python3 mini_bunshinkyoku/scripts/sync_genesis.py --pair-only` を実行する。既存の検証を通し、定期同期待ち・Git 取得・局の再ビルド・再接続なしで次の発話から反映する。新しい版や未承認の組には従来の通常同期を使う。
3. `Genesis.json` の承認組と更新時刻を確認し、切替後の対象経路の `mc_ears.jsonl` と `air_log.jsonl` を同じ `scene_id` で照合する。司会 LIVE の実送出時刻を完了時刻とする。`packet-produced` は合成のみ。

### 版の復帰と同期保留

前版に戻して同期を保留する。同期中は終了後に再実行する。

```sh
python3 mini_bunshinkyoku/scripts/sync_genesis.py --rollback
```

内蔵版に固定するには `touch "$d/off"`。更新だけ止めるには `touch "$d/hold"`。復帰は `rm -f "$d/off" "$d/hold"`。旧版と Git キャッシュは自動削除しない。

オフライン回帰試験は `python3 mini_bunshinkyoku/scripts/test_sync_genesis.py`。

### Kokoro と司会の接続を人工データで試す

既定は無効。出力形式、時刻、送出前の拒否、版の切り替えを確認する。実モデルの公開送出は保留。音質や素材の利用条件、クレジットはこの検査では判定しない。

局のリポジトリ直下から実行する。Git、Python 3.10 以上、Node 20 以上、局をビルドできる Rust と Cargo が必要。最後の引数には公開版 TTS-LABO のコミット `3c90748f193e0cfe36aaed9ad45f294dddb898aa` を含むローカル Git リポジトリを指定する。作業ツリーの変更や私用ファイルは読まない。

```sh
cd mini_bunshinkyoku
(cd scripts && python3 -B -m unittest test_genesis_clock_gate test_sync_genesis test_voice_lab)
RUSTFLAGS="-D warnings" cargo test --offline --lib kokoro::tests
RUSTFLAGS="-D warnings" cargo test --offline --bin mini_bunshinkyoku kokoro_station_test
python3 -B scripts/check_kokoro.py /path/to/TTS-LABO
```

通常の Cargo 試験でも、私用設定がないまま Kokoro を選んだ司会の行が拒否されることを別プロセスで確認する。最後のコマンドでは一時 HOME に人工データを生成し、実際の同期処理と Rust の司会入口を通す。局の起動、送出、ネット取得は行わない。

- 長音・促音の8例、字幕、口の時刻、同じコードでのデータ更新、補正の有無、旧版への復帰と同期保留を試す。
- Kokoro の選択2通り、行の種類4通り（司会・マスク・別話者・明示した別経路）、入力3通り（正常・承認ハッシュ不一致・人工データにない音）を掛け合わせた24通りを全探索する。実際の `synth_utterance` で採用経路または拒否理由が期待と違えば、反例となった組を表示する。
- 試験用の子プロセスだけで、実際の KKR1 の末尾切れ、時刻異常、非有限サンプル、出力後の異常終了、時間切れを作る。各行の拒否と次の正常な行の復帰を確認する。

#### 私用モデルの設定契約

同期プロセスと局プロセスの両方に同じ3項目を渡す。検査済みの版ごとにディレクトリを分け、ファイルの上書きは避ける。

| 環境変数 | 値 |
| --- | --- |
| `KOKORO_DIR` | Git 管理外の私用ディレクトリの絶対パス |
| `KOKORO_LAWS_SHA256` | `voice.laws.json` のファイル全体の SHA-256 |
| `KOKORO_UNITS_SHA256` | `units.json` のファイル全体の SHA-256 |

ハッシュはどちらも小文字の16進64桁。信頼できる配布元で確認済みの値を別に渡す。改行を含む実バイトが対象。`units.json` の `model` は前者と一致し、`unit` が尺度を持つ。ファイル、実ハッシュ、私用パスはリポジトリやログに書かない。自動同期による私用ファイルの転送はない。試験用の空ファイルを実機の有効化に使わない。

- `runtime.mjs` を宣言した版は、同期時に独立した8例の検査に加えて、同じ読みを実入口に渡す。KKR1 の拍数、UTF-8 区間、開始・子音終了・核中心・終端と全 PCM バイトを検査する。各拍の時刻は10 ms 単位。時刻と 48 kHz モノラル Float32 の音声は同じ譜面に由来する。
- 更新時は検査に成功した場合だけ `engines/Genesis.json` の `active` を原子的に切り替える。コードと補正の版 ID、検査済みの私用ファイルの組を識別する `kokoro` を一緒に記録する。どちらかのファイルを替えたら同じコードでも再検査する。失敗時は直前の採用記録を保持し、それと一致する設定の局は同じ Kokoro を使い続ける。旧版へ戻す場合は旧版のファイルと信頼値を先に用意する。

#### 局が行を拒否する条件

`NUKUMI_KOKORO=1` を指定し、MAXI が第1候補になる日本語司会の行だけが対象。明示無効、既存の停止スイッチ、意図的な別経路、マスク、他の話者、オフライン処理は従来どおり。標準入力は読みとモーラ列のみ。

選択した行で検査や合成が失敗したら、`summit_mc_rejected: kokoro_…` を局へ返し、音声をキューに入れない。漫才の連番がある行は既存処理が `dropped` と理由を記録する。MAXI、Neon、AKINA、Summit で読み直さない。次の行は改めて判定する。

| 拒否理由 | 確認する箇所 |
| --- | --- |
| `kokoro_config`、`kokoro_switch`、`kokoro_not_ready` | 設定、停止スイッチへのアクセス、導入済みの印とクレジット |
| `kokoro_release`、`kokoro_pair_mismatch` | 採用記録、配備済みコード、局に渡した2つの承認ハッシュ |
| `kokoro_private_voice`、`kokoro_sieve` | 実ファイルとそのハッシュ、規則表との対応、補正の読み込み |
| `kokoro_request`、`kokoro_render` | 入力制約、欠落音や譜面の不整合を含む合成段階。CLI が返す段階より細かい原因は断定しない |
| `kokoro_packet` | KKR1 の長さ、拍と文字の対応、時刻、PCM |
| `kokoro_runtime`、`kokoro_node`、`kokoro_io`、`kokoro_output`、`kokoro_timeout` | 実行環境、子プロセス、入出力、1.5秒の制限 |

- `~/.local/share/nukumi-genesis/kokoro.off` があれば次の行からこの経路だけを停止する。`engines/last-kokoro.json` の `packet-produced` は出力の記録。Rust が受け付けた行は `Genesis / Kokoro / FS01` と表示し、24 kHz に変換して字幕と口の時刻を渡す。MAXI の接合成績や実験用の音声収集には加えない。既存の MAXI 用クレジットをこの経路に転用しない。どの記録も配信先での再生は保証しない。

## ぬくみの並列実験

初回は minimal をビルドして反映する。Genesis 経路と外部レンダラが稼働する局で、auto_sync_minimal.sh の周期ごとに voice_lab.py が低優先度で起動する。音声生成は裏の実験完了を待たない。通常は次の順で進む。

1. 同期時に局の band.cjs をレンダラと同じ版に固定する。実験側は発話を1つ要求する。
2. 次の対象発話（0.25〜12秒）の FS01 をローカルに一度だけ保存。台詞の文字列・素材庫は渡さない。FS01 から声を再生できるので音声と同じ扱いにする。
3. 次の同期周期に同じ発話を基準・bright・soft で再描画。既定2並列、10分間隔。3.3〜6.5 kHz の部分音を ±0.5 dB 動かしてから、配信と同じ承認モデル・レンダラに通す。無音と残差優勢のフレームはそのまま。結果は lab/take-* の最新3回分。放送用の入力や生成音はアップロードしない。
4. 既定の放送は base。試聴を選んだ場合も、発話ごとに使う処理は1案のみ。研究の WAV を放送に流すことはない。

### 試聴と確認

リポジトリのルートで実行。各コマンドは独立して使える。

```sh
lab=mini_bunshinkyoku/scripts/voice_lab.py
python3 "$lab" --status
python3 "$lab" --air rotate
python3 "$lab" --air bright
python3 "$lab" --air base
```

- rotate は選択時と新しい回の完了時に基準・通過案を順番に試す。bright や soft で指定案を固定、base で試聴解除。選択は次回以降も保存される。busy は実験中で受付前。緊急停止は下記 off を使う。
- 1.5秒以内に正しい長さと有限の振幅で描画でき、共通ゲインで飽和せず、基準からの RMS 差が1 dB以内で実際に WAV に差が出た案のみ通す。かわいさ、聞き取りやすさの判定はしない。指定案が通らない・別の版・期限切れ（2周期＋120秒）の場合は基準。外部レンダラ自体の失敗時は従来の内蔵版。
- --status の waiting-release は同期待ち、waiting-score は発話またはその取り込み待ち、ready は試験完了。latest.json は試験結果、air.json は選択、history.json は直近64件の選択記録。実際にどの処理で描画したかは engines/last-render.json の trial、experiment、changed を見る。changed は FS01 の変更有無で、配信先への到達確認ではない。
- 停止は `d="$HOME/.local/share/nukumi-genesis/engines/lab"; mkdir -p "$d"; touch "$d/off"`。発話の取り込みと試聴が止まり、実行中の研究は終了まで続く。再開は `rm "$d/off"`。既存の研究成果は残る。engines/hold と engines/off の間も研究休止。

### 計画を変える

lab/plan.json は任意。指定する項目だけ書く。例えば次で3並列、15分間隔に変更する。recipes は1〜8件で、値は下限Hz・上限Hz（含まず）・半dBの符号。jobs は1〜4、minutes は1〜1440。

```json
{"jobs":3,"minutes":15,"recipes":{"bright":[3300,6500,1],"soft":[3300,6500,-1],"mid":[1400,3100,1]}}
```

### Genesis 研究所と yata を併用する

同じ plan.json に必要な項目を加える。ローカルの信頼するチェックアウトのみ指定する。実行環境は Python 3.10 以上、Node 20 以上。研究所は NumPy と既存の非公開環境、試験用コーパスが必要。

```json
{
  "jobs": 2,
  "yata": "/path/to/yata",
  "institute": {
    "checkout": "/path/to/TTS-LABO",
    "private_dir": "/path/to/private-root",
    "corpus": "/path/to/corpus-XXXX",
    "ctc": "/path/to/japanese-ctc",
    "minutes": 360
  }
}
```

yata を指定すると各 take の mirror/index.html に比較画面を生成。研究所は別ロック・別プロセスで毎回の同期から時刻を確認し、指定間隔（15分〜7日）で institute.py を起動する。既定は Genesis #30 の6研究。studies にローカル計画のパスを指定して対象を絞れる。認識済みコーパスなら ctc を省略できる。局の発話を自動で教師や学習素材に使わない。jobs は各プロセスの上限で両方が重なる場合がある。

institute.json に実行結果と研究台帳のパスを記録。研究所の出力は自動削除しないため、保存容量に注意。研究所で得た処理式やモデルは自動採用しない。試聴への反映は上記の局内の帯域実験のみ。

### 漫才の Mac・PC の補正をまとめて切り替える

局の私用領域 `~/.local/share/nukumi-genesis/duo-pairs/` を使う。司会の `kokoro-pairs` と独立していて、局にこの版を導入したあとは再ビルド不要。

- ディレクトリは配信ユーザー所有で 0700、通常ファイルは 0600。検証済みの組を `<SHA256>.json` に保存し、ファイル内容の SHA256 を小文字16進で書いた `selected` を同じディレクトリ内で原子的に置き換える。旧組は残す。音源と補正値は Git に入れない。
- JSON は `schema` が 1、`profiles` 内の `Mac` と `PC` に各3行。強母音、弱母音、摩擦音の順に各10個の帯域補正量（−10〜10 dB）。どちらかの検証に失敗した場合は両席とも内蔵版を使う。
- `<work>/duo_profile.off` を置くと、次に合成する台詞から両席とも内蔵版に戻る。解除は同ファイルを外す。合成済みの台詞には遡らない。声の経路表示は同じなので、切替確認には送出した両席の WAV を同じ読みと速度での再合成結果と照合する。
- `node scripts/test_duo_profile.cjs` で架空の数値を使った読み込みテストができる。
