# 安全対策の点検

[English](README.md) | **日本語**

ユニットテストの外側から wfiler の安全対策を確かめる道具です。対策の一覧は
[DESIGN.ja.md](../../docs/DESIGN.ja.md#安全方針)、そのテストは
[TESTING.ja.md](../../docs/TESTING.ja.md#安全対策とそのテスト) にあります。
文書が言っていること、コードがすること、テストが確かめること、実際に動かした
ときの振る舞いがすべて一致していれば、その対策は正しく働いています。これらの
道具はその間のずれを探します。Linux と macOS で動きます。

| 道具 | 確かめること | 必要なもの |
|---|---|---|
| `make_hostile_files.py DIR` | 手で見るための悪いファイルを約 65 個作る: 名前の中のエスケープシーケンス・右から左への上書き・見えない文字、偽装したプログラム、リンク、setuid のプログラム、FIFO、フォルダを開くだけで動くファイル、隠れた文を含む AI 向けファイル、Windows のデバイス名、正しくない UTF-8 | python3 |
| `observe.sh [WFILER]` | リリース版を tmux でそのファイルに対して動かし、画面と端末へ送られた全バイト、プログラムを開く前の確認、起動フォルダに仕込まれたエディタ、FIFO を含むフォルダのコピー、`.exe` の前に空白を詰めた名前、3000 階層のフォルダ、リンクになったディスク用のごみ箱フォルダを確かめる | tmux、python3、cargo |
| `break_safeguards.py [ID ...]` | コードの写しから安全対策を 1 つずつ外し、`cargo test --workspace` が失敗するかを確かめる。外しても気づかれない対策には実質テストがない | python3、cargo |

安全対策やそのテストを変えたときと、リリースの前に実行します:

```sh
tools/security-check/observe.sh
tools/security-check/break_safeguards.py
cargo mutants -p wfiler-core -f crates/wfiler-core/src/fsat.rs   # 任意、cargo-mutants
```

どちらのスクリプトも確認に失敗すると終了コード 1 で終わります。
`break_safeguards.py` が「NO LONGER APPLIES」と言ったら、壊す対象のコードが
動いています。その変更と一緒に項目を直してください。新しい安全対策には項目を
足します。

`make_hostile_files.py` が作るファイルは無害です（動くプログラムのコードは
ありません）が、名前がほかの道具を混乱させることがあります。フォルダは
`rm -rf -- DIR` で消してください。
