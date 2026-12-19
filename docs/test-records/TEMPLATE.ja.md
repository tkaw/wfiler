# テストの記録: wfiler vX.Y.Z

[English](TEMPLATE.md) | **日本語**

<!-- このファイルを vX.Y.Z.ja.md に（TEMPLATE.md を vX.Y.Z.md に）写し、
docs/TESTING.ja.md の「テストの記録」のとおりに埋めます。見たことだけを書き、
やっていない確認は「未実施」とします。 -->

wfiler vX.Y.Z を公開する前に確かめたことの記録です。テストの設計と手動確認の
全項目は [TESTING.ja.md](../TESTING.ja.md) にあります。

- **コミット:** `<コミットのハッシュ全体>`（タグ `vX.Y.Z`）
- **記録した人 / 日付:** <名前>、<日付>

## 自動テスト

| 実行 | 結果 | メモ |
|---|---|---|
| [CI](<そのコミットの CI の実行へのリンク>): `ubuntu-latest` | | テスト件数: `wfiler` <n>、`wfiler-core` <n> |
| CI: `windows-latest` | | テスト件数: `wfiler` <n>、`wfiler-core` <n> |
| CI: `macos-latest` | | テスト件数: `wfiler` <n>、`wfiler-core` <n> |
| CI: `cargo deny` | | |
| [リリース](<リリースの実行へのリンク>): タグと依存クレートの確認 | | |
| リリース: 6 つのターゲットのビルド | | |
| リリース: `cargo test --release`（x86-64 Linux musl、x86-64 Windows、Arm macOS） | | |
| リリース: Ubuntu 22.04 への `.deb` のインストール | | |

## 安全対策の点検

| 道具 | 結果 | メモ |
|---|---|---|
| `observe.py`（CI の「Observe wfiler against hostile files」、3 つの OS） | | |
| `break_safeguards.py` | | 使った OS、確かめた対策の数、気づかれなかった対策 |

## 手動確認

[リリース前の手動確認](../TESTING.ja.md#リリース前の手動確認) の ★ の項目です。
結果は `OK`、`NG`（何が起きたかも）、`未実施`、`対象外`（その OS が手元に
ない）のどれかです。

| ID | 確認 | 結果 | OS / 端末 | メモ |
|---|---|---|---|---|
| M-1 | 安全対策の点検の道具が通る | | | |
| M-2 | `wfiler --version` がバージョンを表示する | | | |
| M-3 | 大きなフォルダがすぐ開き、絞り込みが滑らか | | | |
| M-4 | 大きなコピー: 進捗バー、取り消し、ペインが使える | | | |
| M-7 | 削除はごみ箱へ行き、元に戻せる | | | |
| M-8 | 元に戻す（`u`、`Ctrl+z`） | | | |
| M-9 | プログラムで `Enter` を押すと先に確認される | | | |
| M-10 | 名前の中のエスケープシーケンスが安全に表示される | | | |
| M-11 | プレビューが隠れた指示を強調する | | | |
| M-14 | 表示言語の切り替え | | | |
| M-15 | 他人が書き込める設定ファイルは使われない | | | |
| M-17 | Windows: コピーでダウンロードの印が残る | | | |
| M-18 | Windows: OneDrive のオンライン専用ファイルがダウンロードされない | | | |
| M-19 | Windows: Windows Terminal と conhost で正しく見える | | | |
| M-22 | Windows: SmartScreen が README のとおり | | | |
| M-23 | Ubuntu: `.deb` を入れ、起動し、削除できる | | | |
| M-26 | macOS: コピーで quarantine の印が残る | | | |
| M-30 | macOS: Gatekeeper が README のとおり | | | |
| M-31 | `SHA256SUMS.txt` がアーカイブと一致する | | | |
| M-33 | 下書きの説明が変更履歴の節になっている | | | |

この版で行ったほかの `M-` の確認（関係する場所が変わったもの）:

- なし

## 見つかった問題

- なし
