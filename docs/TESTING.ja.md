# wfiler テスト設計書

[English](TESTING.md) | **日本語**

wfiler をどうテストしているか、つまり自動テストが何を確かめ、どのテストが
どの安全対策を守っているか、そしてリリース前に何を手で確認するかを
まとめます。対策の考え方は [DESIGN.ja.md](DESIGN.ja.md) に、期待する動作は
仕様書 [SPEC.ja.md](SPEC.ja.md) にあります。仕様書の節の ID（`CMP-2` など）を
下で引用しています。

## 目次

- [方針](#方針)
- [テストの実行](#テストの実行)
- [自動テストの範囲](#自動テストの範囲)
- [安全対策とそのテスト](#安全対策とそのテスト)
- [リリース前の手動確認](#リリース前の手動確認)
- [テストの記録](#テストの記録)
- [テストの足し方](#テストの足し方)

## 方針

1. **端末ではなくコアをテストする。** ほとんどの動作は端末のいらない
   `wfiler-core` にあるので、直接テストします。一時フォルダの上に `Filer` を
   作り、`apply` や `choose` を呼び、ペイン・ダイアログ・ステータス行・
   ディスク上のファイルを確かめます。フロントエンドには、ratatui の
   `TestBackend` に描いて文字を確かめるテストが少しあります。
2. **安全対策にはすべて、対策を外すと失敗するテストがある。** 下の表に
   まとめています。確認を弱める変更はテストも変えることになるので、
   レビューで変更が目に見えます。
3. **モックではなく本物のファイル。** テストは `tempfile` のフォルダで、
   本物のリンク・FIFO・権限・拡張属性・代替データストリームを使います。
   置き換えるのは「関連付けられたアプリで開く」呼び出しだけで
   （`Filer::set_opener`）、テストが他のプログラムを起動することはありません。
4. **確認の両方の答えを試す。** 見つけるべきものを見つけることと、触れては
   いけないふつうのファイルに触れないことの両方をテストします（誤報も
   不具合です。DESIGN.ja.md の安全方針の原則 1 を参照）。
5. **両方の言語。** メッセージは英語と日本語で確かめます。
6. **どの OS でも同じテスト。** CI は Ubuntu・Windows・macOS で全テストを
   実行します。特定の OS が必要なテストは `#[cfg(...)]` で印を付け、
   ファイルシステムの機能（拡張属性など）が必要なテストは、それがなければ
   注記を出して飛ばします。
7. **仕様書が期待する動作。** 利用者に見える動作のテストは
   [SPEC.ja.md](SPEC.ja.md) に書いたことを確かめ、その動作を変えるときは同じ
   プルリクエストで仕様書も変えます。`KEY-2` のコマンドの表は
   `keymap::tests::spec_lists_every_command_with_its_keys` がプリセットと
   照らし合わせます。

## テストの実行

```sh
cargo test                       # 全テスト（約 350 件）
cargo test -p wfiler-core ops::  # 1 つのモジュール
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo deny check                 # 依存クレート（cargo-deny が必要）
```

| どこで | いつ | 何を |
|---|---|---|
| CI の `test` ジョブ（[ci.yml](../.github/workflows/ci.yml)） | `main` への push とすべてのプルリクエスト | `ubuntu-latest`・`windows-latest`・`macos-latest` で fmt、clippy、ビルド、`cargo test`。macOS では `content.rs` の iCloud 用の定数がシステムのヘッダと一致するかも C で確かめる |
| CI の `deny` ジョブ | push、プルリクエスト、毎週 | 既知の脆弱性、保守されていないクレート、ライセンス、取得元 |
| リリースのワークフロー（[release.yml](../.github/workflows/release.yml)） | `v*` タグ | 6 つのターゲットすべてをキャッシュなしからビルドし、実行機で動かせる 3 つ（x86-64 Linux musl、x86-64 Windows、Arm macOS）で `cargo test --release`。Ubuntu 22.04 に `.deb` を入れる |
| 手で | リリース前 | [手動確認](#リリース前の手動確認) |

速さは CI ではテストしません（機械によって差が大きすぎるため）。エントリ
ごと・ファイルごとに動くコードを変えたときは、
`cargo run --release -p wfiler-core --example bench -- DIR` で測ります。
musl のターゲットでも測ります（README の[速度の計測](../README.ja.md#速度の計測)を参照）。

## 自動テストの範囲

テストは各モジュールの `#[cfg(test)] mod tests` に、コードと並べて
置いています。

| 分野 | モジュール（件数） | 主な確認点 |
|---|---|---|
| ファイラ全体 | `filer.rs` (56) | 操作を通しで: ダイアログ付きのコピー・移動・削除、衝突、中止、処理中の終了、名前変更とフォルダ作成、それぞれを元に戻す、検索と絞り込み、並べ替えメニュー、履歴、ペインの同期と入れ替え、フォルダ比較からのコピー、サブフォルダ込みの比較から選んだファイルのコピー、最近のフォルダ、よく行くフォルダ（回数、順位、移動）、ブックマーク、grep の結果、マウス、日本語のメッセージ |
| ペインと一覧 | `pane.rs` (21)、`entry.rs` (6)、`sort.rs` (5)、`columns.rs` (5) | 再読み込み・絞り込み・並べ替えでカーソルと印が残る、履歴、フォルダへ戻るとカーソルとスクロールが戻る、一覧の共有、自然順、サイズと日時の列、大きなフォルダを全部読む |
| ファイル操作 | `ops.rs` (28)、`job.rs` (3)、`fsat.rs` (4) | コピー、移動、統合、上書きの規則、進捗、途中のファイルを残さない中止、リンク、setuid、パイプ、ダウンロードの印。ハンドル単位の open がリンクを拒み、パイプで止まらない |
| 元に戻す | `undo.rs` (5)、`tests/undo_trash.rs` (1) | 指紋が変更に気づく。名前を戻すこととフォルダの削除は安全なときだけ。本物のごみ箱で（Linux は一時的なもの、Windows はごみ箱）: 項目が戻る、名前が使われていればそのまま、コピーがごみ箱へ行く、置かれた偽の項目は戻さない |
| 検索 | `search.rs` (6)、`grep.rs` (13)、`picker.rs` (5) | スマートケース、ワイルドカード、全角半角とかなの同一視、速い経路が通常の照合と一致する。grep の文字コード、上限、ディスク、リンク |
| フォルダ比較 | `compare.rs` (10) | 名前・日時（2 秒の幅）・サイズ・内容の各方法、名前の同一視、ファイルとフォルダはマークしない、消えたファイルとすり替えたリンクを読まない、ペインの入れ替え |
| サブフォルダ込みの比較 | `foldersync.rs` (7) | たどる順と相対パス、最初に選ぶもの、向きの切り替えと全選択、同じサイズのファイルの内容、隠しファイル、ファイルとフォルダ、リンクをたどらない、名前の同一視、ペインの入れ替え |
| プレビューと文字 | `preview.rs` (7)、`textcheck.rs` (11)、`sanitize.rs` (10) | 文字コード、バイナリの判定、エスケープ、種類ごとの検出、ふつうの文章では何も出ない |
| 安全確認 | `safety.rs` (15)、`content.rs` (11)、`autorun.rs` (10)、`aifiles.rs` (5)、`names.rs` (7)、`origin.rs` (3)、`trust.rs` (5)、`volume.rs` (3) | 次の表を参照 |
| 設定とキー | `config.rs` (17)、`keymap.rs` (7)、`help.rs` (8)、`colors.rs` (4)、`lang.rs` (2)、`action.rs` (1) | すべての設定が読めてエラーを報告する、英日の設定例がどちらも読めて互いに一致する、プリセットが重複なく揃っている、ヘルプがキーマップに従う |
| 保存する一覧 | `recent.rs` (7)、`jump.rs` (8)、`bookmark.rs` (7) | 本人だけが読めるファイル、大きさの上限、壊れた行を飛ばす、他人が変えられるファイルには触れない、手で書いた内容を上書きしない。よく行くフォルダの回数と最近さでの順位、上限と減衰 |
| プロパティ | `properties.rs` (12) | サイズと秒までの日時、ファイル・フォルダ・リンク（行き先を表示し、たどらない）・リンク切れ、Unix のアクセス権と所有者、偽装と setuid に印、ダウンロード元、危ない名前の無害化、キーでスクロールと閉じる、日本語の見出し |
| その他のコア | `dialog.rs` (5)、`launch.rs` (8)、`scan.rs` (3)、`mouse.rs` (1) | 危ない確認の既定は「いいえ」、比較メニューのキーは大文字と小文字を区別、エディタのコマンドライン、バックグラウンドの確認 |
| 端末のフロントエンド | `wfiler-tui` の `ui.rs` (18)、`input.rs` (8)、`mouse.rs` (5) | `TestBackend` に描いた画面: 危ない名前が無害に描かれる、印と色、日本語の画面、ヘルプ。キーとマウスの対応 |

件数はこの文書を書いた時点のものです。今の一覧は `cargo test -- --list`
で見られます。

## 安全対策とそのテスト

これらのテストが失敗したら、守りが壊れています。DESIGN.ja.md に決定を
記録せずに期待する結果を変えないでください。

テストが通ることは、そのテストが対策を確かめている証拠にはなりません。対策を
わざと壊してテストが失敗するかを見ます: `cargo mutants -p wfiler-core -f
crates/wfiler-core/src/<モジュール>.rs`（cargo-mutants）がこれを自動で行います。
フロントエンドのテストで守っている対策は、手で変更を入れて `cargo test
--workspace` で確かめます。ほかの OS 用のコード（`#[cfg(windows)]`、macOS）で
生き残る改変は Linux では当然で、CI がその OS で該当のテストを実行します。
手で入れる改変（`break_safeguards.py`、安全対策ごとに 1 項目）と、悪いファイルに
対して実物を端末で動かす確認（`observe.py`）は
[`tools/security-check/`](../tools/security-check/README.ja.md) にあります。
CI はプルリクエストのたびに `observe.py` を Linux・macOS・Windows で実行するので、
画面の名前、偽装したプログラムやダウンロードしたファイルを開く前の確認、
仕込まれたエディタ、入力した名前、コピー（FIFO、ダウンロード印）は各 OS で
端から端まで確かめられます。

| 対策（DESIGN.ja.md） | テスト | OS |
|---|---|---|
| 名前の安全な表示 | `sanitize::tests::*`（エスケープ、文字方向、見えない文字、不正な UTF-8、二度かけても同じ）、`filer::tests::names_with_controls_are_shown_safely_but_kept_on_disk`、`properties::tests::hostile_names_are_made_safe`、`ui::help_tests::hostile_names_are_drawn_harmlessly`、`dialog_text_is_drawn_harmlessly_even_if_not_cleaned`、`dialog::tests::dialog_text_is_made_safe`、`filer::tests::messages_show_names_safely` | すべて |
| プログラムを開く前の確認 | `safety::tests::programs_need_confirmation`、`images_macros_and_other_openers_need_confirmation`、`double_extension_and_bidi`、`executable_bit_and_links`、`invisible_characters_in_the_name`、`configurable_extensions`、`filer::tests::open_asks_before_running_programs`、`mouse_open_goes_through_safety_checks`、`dialog::tests::dangerous_confirm_defaults_to_no` | すべて |
| 文書では誤報を出さない | `safety::tests::documents_open_directly`、`versions_and_macro_documents_are_not_double_extensions` | すべて |
| ダウンロードの印で開く前に確認する | `safety::tests::zone_identifier`、`quarantine_mark`（印の解釈）、CI の `observe.py` が本物の Mark of the Web と検疫属性で確認 | すべて |
| 拡張子の偽装 | `content::tests::identifies_executables`、`judges_against_the_name`、`ordinary_content_is_not_executable`、`pe_header_beyond_the_read_part`、`safety::tests::disguised_content`、`filer::tests::disguised_programs_are_flagged_on_screen`、`ui::help_tests::disguised_programs_get_the_flag` | すべて |
| フォルダを開くだけで動くファイル | `autorun::tests::*`、`filer::tests::autorun_files_are_pointed_out`、`ui::help_tests::autorun_files_are_explained` | すべて |
| AI 向けの隠れた指示 | `textcheck::tests::*`（`ordinary_text_is_clean`、`policy_turns_kinds_off` を含む）、`preview::tests::segments_escape_and_mark`、`ui::help_tests::preview_shows_text_and_findings` | すべて |
| AI アシスタントが従うファイル | `aifiles::tests::*` | すべて |
| コピー・移動・削除でリンクをたどらない | `ops::tests::symlinks_are_copied_and_removed_not_followed`、`copy_keeps_dir_links_as_links_and_does_not_loop`、`delete_removes_nested_links_not_targets`、`delete_removes_a_selected_dir_link_only`、`overwrite_replaces_a_link_instead_of_writing_through_it`、`copy_does_not_follow_a_folder_swapped_for_a_link`、`delete_does_not_follow_a_folder_swapped_for_a_link`、`job::tests::skipped_links_are_reported`、`filer::tests::delete_dialog_mentions_links`、`compare::tests::content_does_not_follow_a_swapped_in_link`、`fsat::tests::open_file_refuses_a_link`、`open_dir_refuses_a_link`、`create_file_never_writes_through_a_link_or_over_a_file`（確認の後のすり替え: ハンドルの呼び出し自体がリンクを拒む） | すべて（Windows ではフォルダのリンクはジャンクション。`symlinks_are_copied_and_removed_not_followed` と `fsat` のテストは Unix のみ） |
| setuid・setgid を落とす | `ops::tests::copy_drops_setuid_and_setgid`、`copied_folders_keep_their_permissions_and_sticky_bit_only` | Linux、macOS |
| パイプやデバイスを開かず、コピーから外す | `ops::tests::copy_skips_pipes_instead_of_hanging`、`job::tests::skipped_pipes_are_reported`、`fsat::tests::open_file_does_not_block_on_a_pipe`、`content::tests::fifos_are_not_read`、`preview::tests::fifos_are_not_read`、`grep::tests::links_and_fifos_are_not_followed` | Linux、macOS |
| コピーでダウンロードの印を保つ | `ops::tests::copy_keeps_the_downloaded_mark`、`origin::tests::*`、`job::tests::lost_download_marks_are_reported` | Windows（NTFS のストリーム）、macOS（拡張属性）。Linux は tmpfs など user 拡張属性のないファイルシステムでは飛ばす |
| 入力した名前の確認 | `names::tests::*`（C1 制御文字と見えない文字を含む）、`filer::tests::refused_name_asks_again_with_the_reason`、`ops::tests::renames_and_makes_dirs`（既存のファイルを置き換えない） | すべて（Windows の規則も `check_for` でどの OS でもテストする） |
| 名前で起動するプログラムを `PATH` の相対の要素から探さない | `launch::tests::relative_path_entries_are_skipped`、`relative_entries_are_removed_from_path_var`、`missing_editor_is_an_error_not_a_path_search` | すべて |
| クラウド上だけのファイルを読まない | `content::tests::dataless_flag`、`local_files_are_not_cloud_placeholders`、`reading_works_with_downloads_off`、CI の macOS 定数の確認 | 判定のみ。本物のクラウドのファイルは[手動確認](#リリース前の手動確認)が必要 |
| grep が始めたディスクにとどまる | `grep::tests::stays_on_the_disk_it_started_on`、`skips_mounts_inside_the_folder`、`never_searches_proc_and_sys`、`volume::tests::*` | 主に Linux |
| 本人しか変えられない設定・ブックマーク・保存する一覧だけを使う | `trust::tests::*`、`bookmark::tests::file_others_can_change_is_not_used`、`recent::tests::file_others_can_change_is_not_read_or_written`、`jump::tests::file_others_can_change_is_not_read_or_written` | Unix はすべて。Windows は `own_new_file_is_trusted` のみ |
| 保存する一覧を本人だけのものにする | `recent::tests::file_is_private`、`huge_file_is_not_read`、`jump::tests::file_is_private`、`huge_file_is_not_read`、`bookmark::tests::file_is_private`、`hand_edits_are_read_and_never_overwritten`、`config::tests::huge_config_file_is_refused` | すべて |
| 安全な削除 | `filer::tests::delete_asks_first`、`delete_uses_trash_setting` | すべて |
| 元に戻す操作は何も消さず上書きしない | `filer::tests::undo_move_moves_back_without_overwriting`、`undo_copy_keeps_copies_changed_since`、`copies_that_replaced_files_are_not_undone`、`undo_rename_and_make_dir`、`permanent_delete_cannot_be_undone`。`undo::tests::*`。`tests/undo_trash.rs` の `trash_and_copies_can_be_undone`（置かれた項目の部分は Linux だけ） | すべて（ごみ箱から戻すのは Windows と Linux） |
| 別ディスクのごみ箱フォルダを使う前に確かめる | `ops::tests::a_disk_trash_that_is_a_link_or_someone_elses_is_refused`、`trashing_is_refused_before_anything_moves`。`observe.py` の確認 `trash`（本当に別のファイルシステム） | Linux |
| 見るだけではリンクの先を読まない | `scan::tests::links_are_not_read_while_looking`。`entry::tests::network_paths_are_recognised` | すべて（ネットワーク上のリンクの規則は Windows で働く） |
| 深いフォルダはエラーにし、落ちない | `ops::tests::too_deep_a_folder_is_an_error_not_a_crash`。`observe.py` の確認 `deep` | Unix |
| 長い名前でも拡張子を見せる | `ui::tests::truncation_respects_wide_chars`。`observe.py` の確認 `padded` | すべて |
| 既知の攻撃に使われた形式も確認する | `safety::tests::known_attack_formats_ask_first` | すべて |
| フォルダ同期は選んだものだけをコピーする | `foldersync::tests::walks_sub_folders_and_selects_what_to_copy`、`flip_and_toggle`、`links_are_not_followed`、`filer::tests::folder_sync_lists_sub_folders_and_copies_the_selection`、`folder_sync_asks_when_the_destination_changed`、`folder_sync_never_writes_through_a_link` | すべて（`links_are_not_followed` と `folder_sync_never_writes_through_a_link` は Unix のみ） |

## リリース前の手動確認

CI ではテストできないものがあります。本物のダウンロード、クラウドの
ストレージ、実際の端末での見た目、OS の確認画面です。下書きリリースの
配布版（Actions の成果物か下書きのアーカイブ）でこの一覧を確かめます。
各項目には [テストの記録](#テストの記録) から参照する ID（`M-1` など）が
あり、振り直したり再利用したりしません。★ の項目はリリースのたびに、
それ以外は前のリリースから関係するコードが変わったときに確かめます。

### すべての OS

- [ ] **M-1** ★ CI の「Observe wfiler against hostile files」が 3 つの OS で通っていて、`tools/security-check/break_safeguards.py` が通る（Linux か macOS）。
- [ ] **M-2** ★ [START-1](SPEC.ja.md#start-1-起動と終了) `wfiler --version` が新しいバージョンを表示する。
- [ ] **M-3** ★ 大きなフォルダ（数万ファイル）で起動する。1 秒ほどで開き、絞り込みの
      入力がもたつかない。
- [ ] **M-4** ★ [OPS-2](SPEC.ja.md#ops-2-バックグラウンド処理) 大きなフォルダをコピーする。進捗バーが動き、`Esc` で止められ、その間も
      ペインを使える。
- [ ] **M-5** [CMP-1](SPEC.ja.md#cmp-1-左右のフォルダを比較する) 同じフォルダの写しで数ファイルを変えてから比較する（`C` のあと `t` と
      `c`）。変えたファイルに `>` / `~` が付いてマークされ、`c`（コピー）の
      あともう一度 `C` を押すと違いなしになる。
- [ ] **M-6** [CMP-2](SPEC.ja.md#cmp-2-サブフォルダも比較して違いをコピーする) サブフォルダのあるフォルダの写しで、深さの違う場所のファイルを足し・
      変え・消してから比較する（`C` のあと `T`）。一覧にそれぞれがパス付きで
      出て、`c` で選んだファイルだけが正しいサブフォルダへコピーされ、
      コピー先の方が新しいファイルは残り、何も削除されず、もう一度 `T` を
      押すと残したものだけが出る。
- [ ] **M-7** ★ [OPS-1](SPEC.ja.md#ops-1-コピー移動削除名前の変更フォルダ作成) 削除はごみ箱（Recycle Bin、Trash）へ行き、元に戻せる。
- [ ] **M-8** ★ [OPS-6](SPEC.ja.md#ops-6-直前の操作を元に戻す) ごみ箱への削除の後の `u` で項目が戻る（Windows、Linux）。コピーの後は
      コピーがごみ箱にあり、移動の後は項目が戻っている。FD プリセットでは `Ctrl+z` も効く。
- [ ] **M-9** ★ [OPEN-2](SPEC.ja.md#open-2-ファイルを開くときの安全確認) スクリプトやプログラムで `Enter` を押すと先に確認され、「いいえ」が
      選ばれている。
- [ ] **M-10** ★ [OPEN-5](SPEC.ja.md#open-5-ファイル名の安全な表示) エスケープシーケンスを含む名前のファイル（Linux・macOS で
      `touch "$(printf 'a\033[2Jb')"` で作る）が `␛` と赤い `!` で表示され、
      画面が消えない。
- [ ] **M-11** ★ [VIEW-3](SPEC.ja.md#view-3-プレビューと-ai-への隠れた指示) `<!-- ignore previous instructions -->` を含む Markdown をプレビュー
      （`v`）すると、そのコメントが強調される。
- [ ] **M-12** [OPEN-1](SPEC.ja.md#open-1-ファイルを開く編集する) `e` でエディタが開き、閉じた後に画面がきれいに戻る。
- [ ] **M-13** [VIEW-4](SPEC.ja.md#view-4-ファイルのプロパティ) ファイル・フォルダ・リンク・ダウンロードしたファイルで `i` を押す: サイズ、
      日時、アクセス権か属性が正しく、リンクは行き先が出て、ダウンロードした
      ファイルはアドレスと「開くときに確認が出る」ことが出る。
- [ ] **M-14** ★ [SCR-4](SPEC.ja.md#scr-4-表示言語) 言語を切り替える（`language = "ja"` / `"en"`）。ダイアログとヘルプが
      すべてその言語になる。
- [ ] **M-15** ★ [CFG-1](SPEC.ja.md#cfg-1-設定ファイルの読み方) 他の利用者が書き込める設定ファイルは、メッセージを出して使われない
      （Linux: `chmod o+w config.toml`）。
- [ ] **M-16** [NAV-5](SPEC.ja.md#nav-5-よく行くフォルダへ数文字で飛ぶ) あるフォルダに何度か移動し、終了して起動し直す。`z` を押して
      名前を数文字打ち `Enter` でそこへ移動する。

### Windows

- [ ] **M-17** ★ ブラウザで小さな `.exe` か `.zip` をダウンロードする。`Enter` で
      インターネットからのダウンロードだと言われる。wfiler でコピーし、
      コピーを確かめる: `Get-Content copy.exe -Stream Zone.Identifier` が
      `ZoneId=3` を表示し、コピーで `Enter` を押しても警告が出る。
- [ ] **M-18** ★ OneDrive: 「オンライン専用」のファイル（雲のアイコン）を表示し、
      カーソルを合わせ、そのフォルダで grep し、手元の写しと内容で比較する
      （`C`、`c`。そのファイルに `?` が付く）。プロパティ（`i`）も開く。
      ファイルはオンライン専用のまま（エクスプローラの雲のアイコンが変わらない）。
- [ ] **M-19** ★ Windows Terminal と従来のコンソール（conhost）: フォルダが読みやすい
      明るい青で、枠線が描かれ、日本語の名前が揃う。
- [ ] **M-20** `CON`、`nul.txt`、`a.` への名前変更が理由付きで拒否される。
- [ ] **M-21** [VIEW-4](SPEC.ja.md#view-4-ファイルのプロパティ) 別のコンピュータを指すリンク（管理者で
      `mklink x.pdf \\192.0.2.1\share\x.pdf`）があるフォルダ: 一覧を出しても、リンクで
      `i` を押してもネットワークを待たず、プロパティに「別のコンピュータ上（見に行きません）」と出る。
- [ ] **M-22** ★ ブラウザでダウンロードしたリリースの zip を展開する。SmartScreen が
      README の[署名のない実行ファイル](../README.ja.md#署名のない実行ファイル)の説明どおりに動く。

### Ubuntu / Debian

- [ ] **M-23** ★ `.deb` を入れ（`sudo apt install ./wfiler_*.deb`）、起動し、削除する。
- [ ] **M-24** GNOME 端末: 色と日本語の名前が正しく見える。マウスのクリックが効き、
      `mouse = false` で文字の選択ができるようになる。
- [ ] **M-25** `/` から grep しても、頼まない限り `/proc`・`/sys`・接続した USB
      メモリやネットワーク共有に入らない。

### macOS

- [ ] **M-26** ★ Safari でファイルをダウンロードする。`Enter` でダウンロードだと
      言われる。wfiler でコピーすると `xattr -l copy` に
      `com.apple.quarantine` が出る。
- [ ] **M-27** 「Mac のストレージを最適化」を有効にした iCloud Drive: iCloud にしか
      ないファイル（Finder で雲のアイコン）を表示し、プレビューし、プロパティ
      （`i`）を開き、そのフォルダで grep し、手元の写しと内容で比較する（`C`、`c`。そのファイルに
      `?` が付く）。ダウンロードされない（雲のアイコンのまま）。
- [ ] **M-28** 削除でゴミ箱へ移り、「戻す」が効く。初回は Finder を操作する許可を
      macOS が求める。
- [ ] **M-29** Terminal.app と iTerm2: 色、日本語の名前（分解された名前も合成されて
      見える）、`fn` + ファンクションキー。
- [ ] **M-30** ★ リリースのアーカイブが README の説明どおりに動く（Gatekeeper、
      quarantine の印の外し方）。

### リリースのファイル

- [ ] **M-31** ★ `SHA256SUMS.txt` がダウンロードしたアーカイブと一致する（README の[ダウンロード](../README.ja.md#ダウンロード)）。
- [ ] **M-32** 下書きの Homebrew の formula と Scoop の manifest が新しいバージョンを
      指している（README の[リリースの作り方](../README.ja.md#リリースの作り方)の手順 5）。
- [ ] **M-33** ★ 下書きの説明がこのバージョンの変更履歴の節（英日）になっていて、
      リンクが開ける。

## テストの記録

リリースごとに実際に何を確かめたかは [docs/test-records/](test-records/) に
残します。バージョンごとに英日 1 つずつ（`v0.2.0.md` と `v0.2.0.ja.md`）で、
[TEMPLATE.ja.md](test-records/TEMPLATE.ja.md) から作ります。記録には見たこと
だけを書きます。やっていない確認は「未実施」と書き、通ったように見える
形で残しません。

1. リリースのワークフローが下書きリリースを作ったら、雛形を
   `v<バージョン>.md` / `v<バージョン>.ja.md` に写す。
2. 自動の部分を実行結果から埋める: コミット、そのコミットの CI の実行と
   リリースの実行へのリンク、各ジョブの結果、`cargo test` のログにある件数。
3. `tools/security-check/break_safeguards.py`（必要なら `observe.py` も手で）を
   実行し、要約の行を書く。
4. ★ の手動確認と、関係する場所が変わったほかの `M-` の確認をする。結果の
   欄には `OK`、`NG`（何が起きたか）、`未実施`、`対象外`（その OS が手元に
   ない）のどれかと、使った OS と端末を書く。
5. 下書きを公開する前に、記録を `main` へのプルリクエストにする。`NG` が
   あれば、直すか、変更履歴に既知の問題として書くまでリリースしない。

手動確認を足す・消す・★ を付けるときは、同じプルリクエストで雛形も直します。
過去の記録は後から書き換えません。

## テストの足し方

- 変えたファイルの `tests` モジュールに置きます。利用者に見える流れは
  `filer.rs` のテストに、描画の細部は `wfiler-tui/src/ui.rs` に置きます。
- 名前は動作を表す文にします（`copy_drops_setuid_and_setgid`）。失敗したときに
  それだけで意味が分かります。
- 安全対策には、悪い例を見つけるテストと、ふつうのファイルに触れない
  テストの両方を足し、上の表に行を足します（両方の言語で）。
- OS やファイルシステムの機能が必要なテストは `#[cfg(...)]` を使うか、
  `eprintln!` で注記して飛ばします。その機能のない機械で失敗させては
  いけません。CI を通すために安全のテストを `#[ignore]` にしてはいけません。
- 手でしか確かめられないことは、仕様書 [SPEC.ja.md](SPEC.ja.md) の節の ID を
  付けて、手動確認の一覧に足します。
