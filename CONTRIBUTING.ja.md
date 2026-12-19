# wfiler 開発の手引き

[English](CONTRIBUTING.md) | **日本語**

このプロジェクトで作業するときの決まりを 1 か所にまとめたページです。準備の
しかた、プルリクエストの前に確かめること、どの変更でどの文書を直すか、
コマンドの足し方を書いています。リポジトリを変更するすべての人（将来の
メンテナ、協力者、リポジトリで作業する AI アシスタント）向けです
（AI アシスタントは [CLAUDE.md](CLAUDE.md) からここへ案内されます）。

脆弱性の報告は Issue やプルリクエストにせず、[SECURITY.md](SECURITY.md) に
従ってください。

## 目次

- [何がどこに書いてあるか](#何がどこに書いてあるか)
- [準備](#準備)
- [プルリクエストを出す前に](#プルリクエストを出す前に)
- [変更と一緒に直すもの](#変更と一緒に直すもの)
- [コマンドの足し方](#コマンドの足し方)
- [コードの書き方](#コードの書き方)
- [文書の書き方](#文書の書き方)
- [プルリクエストとコミット](#プルリクエストとコミット)
- [リリース](#リリース)
- [用語集](#用語集)

## 何がどこに書いてあるか

| 知りたいこと | 文書 |
|---|---|
| wfiler は何をするか（キーごと・設定ごと） | [docs/SPEC.ja.md](docs/SPEC.ja.md) |
| なぜこう作ったか。安全方針、脅威と対策、過去の決定 | [docs/DESIGN.ja.md](docs/DESIGN.ja.md) |
| どのテストが何を守るか。リリース前に手で確かめること | [docs/TESTING.ja.md](docs/TESTING.ja.md) |
| リリースごとに何を確かめたか | [docs/test-records/](docs/test-records/) |
| リリースごとに何が変わったか | [CHANGELOG.ja.md](CHANGELOG.ja.md) |
| リリースの作り方、速さの測り方、どのモジュールが何をするか | [README.ja.md](README.ja.md) の「リリースの作り方」「速度の計測」「構成」 |
| テストの外から安全対策を確かめる方法 | [tools/security-check/](tools/security-check/README.ja.md) |
| すべての設定（説明つき） | [docs/config.example.ja.toml](docs/config.example.ja.toml) |

どの文書にも英語版が隣にあります（`*.md` と `*.ja.md`、
`config.example.toml` と `config.example.ja.toml`）。

## 準備

1. [rustup](https://rustup.rs/) で Rust 1.89 以降を入れ、OS 用の C リンカも
   入れます（[ソースから](README.ja.md#ソースから)を参照）。
2. rustfmt と clippy が無ければ `rustup component add rustfmt clippy`。
3. 必要に応じて、依存関係の点検用に `cargo install --locked cargo-deny`、
   [安全対策の点検](tools/security-check/README.ja.md)用に Python 3。
4. ビルドと起動: `cargo run --release -- DIR`。

自分の設定を変えずに別の設定ファイルを試すには、`WFILER_CONFIG` で指定します:
`WFILER_CONFIG=/tmp/wfiler-test.toml cargo run`。最近使ったフォルダ、よく行く
フォルダ、ブックマークはいつもの場所に保存されます
（[CFG-3](docs/SPEC.ja.md#cfg-3-wfiler-が書き込むファイル)）。

## プルリクエストを出す前に

CI（[ci.yml](.github/workflows/ci.yml)）と同じものを実行します。Windows・
Linux・macOS のすべてで通る必要があります。

```sh
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

依存関係を変えたときは `cargo deny check` も実行します。安全対策やその
テストを変えたときは `tools/security-check/break_safeguards.py` も実行します
（[TESTING.ja.md](docs/TESTING.ja.md#安全対策とそのテスト)を参照）。

CI を通すためにテストを飛ばす・無効にする・弱めることはしません。安全の
テストに `#[ignore]` を付けることもしません。

## 変更と一緒に直すもの

コードと**同じプルリクエスト**で、**英日両方**を直します。テストで検出
されるもの（*テスト* と記載）もありますが、それ以外は人が気を付けるしか
ありません。

| こういうとき | 直すもの |
|---|---|
| 機能・キー・ダイアログ・設定・既定値・限界を足す・変える | [SPEC.ja.md](docs/SPEC.ja.md) と SPEC.md、CHANGELOG.md と CHANGELOG.ja.md の「Unreleased」の節 |
| プリセットのキー割り当てを変える | SPEC の KEY-2 の表（*テスト*: `spec_lists_every_command_with_its_keys`） |
| 設定を足す | `docs/config.example.toml` と `config.example.ja.toml` の同じ位置（*テスト*: `japanese_example_config_matches_english`）、SPEC の CFG-2 の表 |
| `wfiler-core` にモジュールを足す、コアとフロントエンドの間で役割を動かす | [DESIGN.ja.md](docs/DESIGN.ja.md)（主要な仕組み）、README の「構成」 |
| 安全対策を足す・変える・外す | DESIGN（脅威と対策）、[TESTING.ja.md](docs/TESTING.ja.md#安全対策とそのテスト) の表、危ない場合を見つけるテストと普通のファイルを素通しするテスト |
| 後の変更でうっかり覆されやすい決定をする | DESIGN の決定の記録の末尾に行を足す（古い行は書き換えず、どの行を置き換えるかを書く） |
| 手動確認を足す・外す・★ を付け替える | TESTING と `docs/test-records/` の雛形 |
| 利用者に見せる文言を足す | 英語と日本語の両方（`Text::new` / `tr!`） |
| インストールやリリースのしかたを変える | README（インストール、リリースの作り方） |

文書の ID は変えません。SPEC の節 ID（`OPS-4`、`CFG-2` など）と手動確認の
ID（`M-1` など）は振り直さず、再利用もしません。過去のテストの記録は
書き換えません。

## コマンドの足し方

コマンドとは `Action` の 1 つ、つまりキーで実行できる操作です。忘れやすい
箇所のほとんどはテストが教えてくれます。

1. **操作を定義する。** [action.rs](crates/wfiler-core/src/action.rs) の
   `Action` に項目を足し、`Action::ALL` に設定で使う名前（小文字と `_`、
   例: `toggle_hidden`）を、`Action::description` に英語と日本語の説明を
   足します。*テスト*: `names_round_trip`。
2. **動きを書く。** [filer.rs](crates/wfiler-core/src/filer.rs) の
   `Filer::apply` で扱います。数行を超える処理は `wfiler-core` に専用の
   モジュールを作ります。時間がかかりうる処理はバックグラウンドのスレッドで
   動かします（DESIGN の「バックグラウンドの処理」）。利用者への質問は
   `Dialog` で表し、端末を直接呼びません。
3. **キー。** [keymap.rs](crates/wfiler-core/src/keymap.rs) の
   `Preset::bindings` で、両方のプリセットに使われていないキーを割り当てます。
   *テスト*: `presets_are_valid_and_complete`、
   `presets_have_no_duplicate_keys`。
4. **ヘルプ画面。** [help.rs](crates/wfiler-core/src/help.rs) の `GROUPS` の
   どれか 1 つのまとまりに入れます。*テスト*: `every_action_listed_once`。
5. **仕様書。** SPEC.md と SPEC.ja.md の KEY-2 の表に行を足し、該当する節に
   機能を書きます。*テスト*: `spec_lists_every_command_with_its_keys`。
6. **設定例。** 両方の設定例の `[keys]` にコメントの行を足します。
7. **フロントエンド。** 新しい画面や、端末にしかできない `Outcome` が要る
   ときだけ: [ui.rs](crates/wfiler-tui/src/ui.rs) で描き、
   [main.rs](crates/wfiler-tui/src/main.rs) で `Outcome` を処理します。
8. **テスト。** `filer.rs` の `tests` に流れ全体のテストを、画面が変わる
   なら `ui.rs` に描画のテストを足します。
9. **変更履歴と手動確認。** 両方の CHANGELOG の「Unreleased」に 1 行。手で
   しか確かめられない部分があれば TESTING に手動確認を足します。

## コードの書き方

- **コアとフロントエンド。** `wfiler-core` は表示も端末の読み取りもせず、
  端末のライブラリに依存しません。決まりは
  [DESIGN.ja.md](docs/DESIGN.ja.md#構成-コアとフロントエンド) にあります。
- **安全を優先し、うるさくしない。** ファイルを開く・コピーする・移動する・
  消す・表示する部分を変える前に[原則](docs/DESIGN.ja.md#原則)を読みます。
  普通のファイルが遅くなったり、質問が増えたりしてはいけません。
- **グローバルな状態を持たない。** 利用者向けの文言を作る関数はすべて
  `Lang` を受け取ります。
- **エラー。** ディスク・利用者・設定から来る値に `unwrap` を使わず、
  エラーはステータス行かダイアログで見せます。
- **コメントと名前は英語。** 各モジュールの先頭に `//!` のコメントで、何の
  ためのものか、必要なら理由を書きます。
- **整形。** `cargo fmt` で整え、clippy の警告をゼロにします。
- **テスト**はコードの隣の `#[cfg(test)] mod tests` に置き、振る舞いを文に
  した名前（`copy_drops_setuid_and_setgid`）を付け、実行するマシンに左右
  されないようにします（[テストの足し方](docs/TESTING.ja.md#テストの足し方)）。
- **依存関係。** 本当に手間が省けるときだけ足します。`cargo deny check` を
  通る必要があります（ライセンスは [deny.toml](deny.toml) にあるもの、
  crates.io のものだけ）。バイナリの大きさ（約 2 MiB）と musl 版にも
  気を付けます。

## 文書の書き方

- 英語は `NAME.md`、日本語は `NAME.ja.md` に書き、1 つのファイルに 2 つの
  言語を混ぜません。冒頭で互いにリンクします（プルリクエストのひな形だけは
  短いので、1 つのファイルに両方を書いています）。
- 英日を揃えます。見出しは同じものを同じ順に、表の行数と箇条書きの数も
  同じにします。
- README には概要とインストール方法だけを書きます。動作の詳細は SPEC、
  理由は DESIGN、テストは TESTING に書きます。
- Rust や英語に詳しくない読み手にもわかるよう、平易に書きます。
- 見出しを変えたら、リンクが切れていないか確かめます。README の
  `### ダウンロード`（英語版は `### Download`）は名前を変えません
  （SECURITY.md からリンクされています）。

## プルリクエストとコミット

- 1 つのプルリクエストには 1 つの機能か修正だけを入れます。
  [プルリクエストのひな形](.github/pull_request_template.md)を埋めます。
- コミットの題は英語で、命令形で短く書きます
  （`Undo the last file operation (u / Ctrl+z)`）。
- `main` は保護されています。変更は、4 つの必須チェック（`ubuntu-latest`、
  `windows-latest`、`macos-latest`、`cargo deny`）を通ったプルリクエスト
  からだけ入ります。
- AI アシスタントと書いたコミットには `Co-Authored-By` の行でそう書きます。

## リリース

手順は [README.ja.md](README.ja.md#リリースの作り方) にあります。下書きを
公開する前に、[TESTING.ja.md](docs/TESTING.ja.md#テストの記録) のとおりに
その版のテストの記録を書きます。

## 用語集

| 用語 | 意味 |
|---|---|
| ペイン | 左右に並ぶ 2 つのファイル一覧の 1 つ。キーを受け取る方が「アクティブなペイン」、もう一方が「反対のペイン」で、コピーや移動の行き先になります |
| マーク（印） | 項目の選択（`*` で表示）。コピー・移動・削除はマークした項目に、マークが無ければカーソルの項目に働きます |
| プリセット | キー配置一式。`fd`（既定、FD 風）か `vim` |
| Action | キーで実行できる 1 つの操作（コードの `Action`） |
| Outcome | `Filer::apply` がフロントエンドにしかできないことを頼む結果。終了、ヘルプ表示、端末をエディタに渡す |
| ピッカー | 最近使ったフォルダ、よく行くフォルダ（ジャンプ）、ブックマークで使うフォルダ一覧の画面 |
| ジョブ | バックグラウンドのスレッドで動くコピー・移動・削除 |
| 絞り込み | 入力に合わない項目を隠す（`f`）。検索（`/`）はカーソルを動かすだけ |
| grep | ファイルの中身を検索する（`g`） |
| ダウンロード印 | ダウンロードしたファイルに OS が付ける印で、開くときに警告が出ます。Windows の Mark of the Web（`Zone.Identifier`）、macOS の quarantine 属性 |
| 偽装したプログラム | 名前が文書に見えるプログラム（`report.pdf.exe`、右から左への書き換え文字、拡張子と中身が合わないもの） |
| 自動実行ファイル | フォルダを開くだけで何かを動かしたり読み込ませたりするファイル（`.vscode/tasks.json`、`desktop.ini`、`autorun.inf`、`.desktop` ランチャーなど） |
| 隠れた指示 | 人には見えないが AI アシスタントに向けた文。見えない文字、HTML や Markdown のコメント、典型的な言い回し |
| dataless / クラウド上だけのファイル | 中身がまだクラウド（OneDrive、iCloud）にあるファイル。読むとダウンロードが始まります |
| 信頼の確認 | 設定ファイルは、ほかの利用者が変更できない場合だけ読みます |
| musl | Linux の静的ビルドが使う C ライブラリ。メモリ確保が遅いので、項目ごとに動く処理ではメモリを確保しません |
