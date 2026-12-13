# 安全対策の点検

[English](README.md) | **日本語**

ユニットテストの外側から wfiler の安全対策を確かめる道具です。対策の一覧は
[DESIGN.ja.md](../../docs/DESIGN.ja.md#安全方針)、そのテストは
[TESTING.ja.md](../../docs/TESTING.ja.md#安全対策とそのテスト) にあります。
文書が言っていること、コードがすること、テストが確かめること、実際に動かした
ときの振る舞いがすべて一致していれば、その対策は正しく働いています。これらの
道具はその間のずれを探します。`observe.py` はプルリクエストのたびに CI の
Linux・macOS・Windows で動きます。ほかは手で実行します。

| 道具 | 確かめること | 必要なもの |
|---|---|---|
| `make_hostile_files.py DIR` | 手で見るための悪いファイルを約 65 個作る: 名前の中のエスケープシーケンス・右から左への上書き・見えない文字、偽装したプログラム、リンク、setuid のプログラム、FIFO、フォルダを開くだけで動くファイル、隠れた文を含む AI 向けファイル、Windows のデバイス名、正しくない UTF-8、その OS のダウンロード印が付いたファイル。Windows では Windows が持てる名前だけ（約 40 個） | python3 |
| `observe.py [WFILER]` | 本物の端末（疑似端末、Windows では ConPTY）で wfiler をそのファイルに対して動かし、画面と端末へ送られた全バイト、偽装したプログラムやダウンロードしたファイルを開く前の確認、起動フォルダに仕込まれたエディタ、入力した名前（右から左への上書き、Windows では `CON`）、フォルダのコピー（FIFO は外す、ダウンロード印は残す）、`.exe` の前に空白を詰めた名前、3000 階層のフォルダ、リンクになったディスク用のごみ箱フォルダを確かめる。WFILER を省くとリリース版をビルドする | python3 と `requirements.txt` のパッケージ、cargo |
| `break_safeguards.py [ID ...]` | コードの写しから安全対策を 1 つずつ外し、`cargo test --workspace` が失敗するかを確かめる。外しても気づかれない対策には実質テストがない | python3、cargo |

安全対策やそのテストを変えたときと、リリースの前に実行します:

```sh
python3 -m venv /tmp/observe && /tmp/observe/bin/pip install --require-hashes -r tools/security-check/requirements.txt
/tmp/observe/bin/python tools/security-check/observe.py
tools/security-check/break_safeguards.py
cargo mutants -p wfiler-core -f crates/wfiler-core/src/fsat.rs   # 任意、cargo-mutants
```

`requirements.txt` は pyte（画面を読む端末エミュレータ）、wcwidth、Windows では
pywinpty（ConPTY）を、ハッシュで特定のファイルに固定しています。Windows では
venv の `bin/python` の代わりに `Scripts\python` を使います。

どちらのスクリプトも確認に失敗すると終了コード 1 で終わります。
`break_safeguards.py` が「NO LONGER APPLIES」と言ったら、壊す対象のコードが
動いています。その変更と一緒に項目を直してください。新しい安全対策には項目を
足します。

`make_hostile_files.py` が作るファイルは無害です（動くプログラムのコードは
ありません）が、名前がほかの道具を混乱させることがあります。フォルダは
`rm -rf -- DIR` で消してください。
