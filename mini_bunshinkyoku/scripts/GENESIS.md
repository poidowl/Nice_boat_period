# 配信中のぬくみの声を更新する

TTS-LABO の Genesis に concepts/genesis/on_air が入った後、minimal を通常どおり一度ビルド・反映する。既存の Genesis 導入済み環境（current/credit.txt あり）で auto_sync_minimal.sh が毎回、別プロセスで同期する。局側の Genesis 有効条件、素材、VOICEVOX、クレジットの扱いは従来どおり。

同期には Git、Python 3、Node が必要。配信ユーザー権限で poidowl/TTS-LABO の Genesis のレンダラと Neon のテストを実行するので、両ブランチの書き込み権限を管理すること。別の信頼済みミラーは NUKUMI_LAB_REMOTE で指定できる。初回取得は各ブランチの浅い fetch。通信に失敗しても配信は前版を使う。

- Genesis の render.cjs、sparkless.cjs、sieve.cjs と任意の approved-model.json をまとめ、試験音の長さ・有限値・振幅を検査してから Genesis.json を原子的に更新する。音質の優劣は判定しない。
- 発話ごとに1版を使う。描画失敗、1.5秒超過、異常な PCM は同じ発話を内蔵版で再生成する。次の発話では再度試す。
- Neon は DM01 テスト合格版を Neon.json に記録する。放送には使わない。
- 研究結果の自動採用はしない。承認した篩のモデルを下記ディレクトリに approved-model.json として一時ファイルから rename すると、次の同期で試験される。取り除けば次の同期で補正なしに戻る。

以下はリポジトリのルートから実行。status.json は同期、last-render.json は直近の外部レンダラ試行結果。画面の局バイナリ版とは別に確認する。

```sh
d="$HOME/.local/share/nukumi-genesis/engines"
mkdir -p "$d"
python3 mini_bunshinkyoku/scripts/sync_genesis.py
cat "$d/status.json" "$d/last-render.json"
```

前版に戻して同期を保留する。同期中は終了後に再実行する。

```sh
python3 mini_bunshinkyoku/scripts/sync_genesis.py --rollback
```

内蔵版に固定するには `touch "$d/off"`。更新だけ止めるには `touch "$d/hold"`。復帰は `rm -f "$d/off" "$d/hold"`。旧版と Git キャッシュは自動削除しない。

オフライン回帰試験は `python3 mini_bunshinkyoku/scripts/test_sync_genesis.py`。
