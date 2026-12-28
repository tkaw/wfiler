# wfiler

[English](README.md) | **日本語**

Rust 製の高速・軽量な二画面 TUI ファイルマネージャです。FD 風の 1 キー操作を中心にキーボードで使え、キー割り当ては自由に変更できます。Windows・Ubuntu・macOS で動作します。

このアプリのコードは、Claude Code（Anthropic の生成 AI によるコーディングツール）で生成しています。機能や方針の判断と動作確認は、メンテナーが行っています。詳しくは[開発について](#開発について)をご覧ください。

> 状況: 開発初期です。フォルダの閲覧、コピー / 移動 / 削除（ゴミ箱へ）/
> 名前変更 / フォルダ作成ができ、直前の操作は元に戻せます。コピー・移動・削除はバックグラウンドで
> 進捗バー付きで実行され、途中で取り消せます。ファイルは関連付けアプリか
> テキストエディタで開けます。インクリメンタル検索と名前の絞り込みでファイルを
> すばやく探せ、内容検索（grep）でファイルの中の行も探せます。ペインごとに名前・拡張子・サイズ・日時で並べ替えられます。
> 一覧には各ファイルのサイズと更新日時が出ます。最近使ったフォルダ、
> ブックマーク、数文字で飛べるよく行くフォルダで、すぐに目的のフォルダへ戻れます。ファイル名の制御文字や
> 見えない文字は安全に表示し、プログラムを開くときは確認します。
> メッセージ・ダイアログ・ヘルプ画面は英語と日本語に対応しています。

## 目次

- [速さと大きさ](#速さと大きさ)
- [安全機能](#安全機能)
- [インストール](#インストール): [Windows](#windows-に入れる)、[Ubuntu・Debian](#ubuntudebian-に入れる)、
  [macOS](#macos-に入れる)、[ソースから](#ソースから)、
  [ダウンロードの確認](#ダウンロード)、[更新と削除](#更新と削除)
- [ビルドと起動](#ビルドと起動)
- [キーと機能](#キーと機能)。詳しい動作は[仕様書](docs/SPEC.ja.md)
- [設定](#設定): [ファイルの置き場所](#設定ファイルの置き場所)、
  [作り方](#設定ファイルの作り方)、[よく使う設定](#よく使う設定)、
  [書き換えられる人の確認](#設定ファイルを書き換えられる人の確認)
- [構成](#構成)、[セキュリティ](#セキュリティ)、[ライセンス](#ライセンス)、
  [変更履歴](CHANGELOG.ja.md)
- 開発する人向け: [設計書](docs/DESIGN.ja.md)（構成、安全方針、決定の記録）と
  [テスト設計書](docs/TESTING.ja.md)（テストが守るもの、リリース前の手動確認）、
  [テストの記録](docs/test-records/)（リリースごとに確かめたこと）、
  [開発の手引き](CONTRIBUTING.ja.md)（準備、文書とテストの決まり、コマンドの足し方）

## 速さと大きさ

wfiler は、数十万件のファイルがあるフォルダでも素早く動き、小さな一つの
プログラムであることを目指しています。

次の数値は 2026-12-19 に、配布している v0.2.0 の Linux 版（静的リンク、
x86-64 musl）で測ったものです。環境はクラウドの仮想マシン（Intel Xeon 2.3 GHz の 4 vCPU、
ローカルディスク）で、フォルダは OS のファイルキャッシュに載った状態
（2 回目以降の実行）です。フォルダの中身は `file1.jpg`、`ファイル2.txt`、
`doc3.md` のような名前の空ファイルで、3 種類が 3 分の 1 ずつです。計測には `examples/bench`
（[速度の計測](#速度の計測)）を使いました。wfiler の中核部分の時間で、端末への
描画は含みません。実際の数値はマシンやディスクで変わり、ネットワーク
ドライブやキャッシュに載っていないフォルダではもっと遅くなります。

| | 1 万件 | 20 万件 |
| --- | --- | --- |
| フォルダを両ペインで開く | 16〜19 ms | 0.34〜0.37 秒 |
| 両ペインの再読み込み | 18〜19 ms | 0.36〜0.38 秒 |
| 絞り込み（`f`）の 1 文字ごと | 一致が少なければ 0.1 ms 未満、3 分の 1 が一致したままなら 3 ms | 一致が少なければ 2 ms、3 分の 1 が一致したままなら 60〜69 ms |
| 並べ替え（`s`） | 1〜2 ms | 19〜56 ms |
| 開いた後のプロセス全体のメモリ | 2 MB | 30 MB |

- **プログラムの大きさ**: Linux x86-64 版（v0.2.0）で 2.5 MiB（2,668,968 バイト）の
  ファイル一つです。ランタイム、サービス、常駐プロセスは不要で、
  ネットワークの処理も含みません。
- **カーソル移動とスクロール**の速さはフォルダの大きさに左右されません。
  描くのは画面に見えている行だけで、安全チェックも画面に見えている
  ファイルだけを、別スレッドで読みます。
- **コピー・移動・削除**は別スレッドで進捗バー付きで動くので、その間も画面は
  反応し、途中で取り消せます。
- **フォルダの読み込み**は、Linux では大きな `getdents64` 呼び出しで名前を
  読み、ファイルの詳細を複数のスレッドで同時に取ります。
- **内容検索（`g`）**は 1 ファイルずつ読みます。大きなフォルダでは
  [ripgrep](https://github.com/BurntSushi/ripgrep) のほうがずっと速く、上の
  マシンでソースファイル 7,800 個（123 MB）を探すと、wfiler は 0.24〜0.48 秒、
  GNU の `grep -r` は 0.04〜0.08 秒、ripgrep は 0.02 秒でした。wfiler の
  検索は、ファイラから離れずに行を探すためのものです。そのかわり、ほかの
  機能と同じ[安全のための決まり](docs/SPEC.ja.md#find-2-ファイルの内容の検索grep)に従います。

## 安全機能

wfiler は、使いやすさを損なわずに、できるだけ安全に操作でき、PC がより安全に
なることを目指しています。ふつうのファイルの操作は邪魔せず、変わったものを
指摘し、何かが実行されうる操作の前には確認し、ファイル名やファイルの中身に
端末を操作させません。チェックはすべてこのコンピューターの中で行い、どこにも
送りません。各項目のリンク先に詳しい説明があります。

**見えているものが、そこにあるもの**

- エスケープシーケンス、制御文字、右から左への上書き（`fdp.exe` が
  `exe.pdf` に見える）、見えない文字を含むファイル名は、名前が出るすべての
  場所で目に見える代わりの表記にし、赤い `!` を付けます。
  （[ファイル名の安全な表示](docs/SPEC.ja.md#open-5-ファイル名の安全な表示)）
- プレビューはファイルの制御文字を端末へそのまま送りません。また、人には
  見えないのに AI アシスタントは読む文字（見えない文字・タグ文字、Markdown
  のコメント、隠した HTML、指示の乗っ取りによくある言い回し、Base64）を
  指摘します。（[プレビューと AI への隠れた指示](docs/SPEC.ja.md#view-3-プレビューと-ai-への隠れた指示)）
- AI のコーディングアシスタントが従うファイル（`CLAUDE.md`、`AGENTS.md`、
  `.mcp.json`、`.cursorrules` など）には紫の `@` を付けます。

**実行される前に確認する**

- プログラム、スクリプト、ショートカット、インストーラー、ディスクイメージ、
  マクロ付きの Office ファイルを開くときは確認します。実行権限のある
  ファイル、隠れた二重拡張子（`invoice.pdf.exe`）、ダウンロードの印が付いた
  ファイルも同じです。（[ファイルを開くときの安全確認](docs/SPEC.ja.md#open-2-ファイルを開くときの安全確認)）
- 画像や文書に見せかけたプログラム（実は `.exe` の `cat.jpg`）を先頭の
  バイト列で見分け、赤い `!` を付けます。
  （[文書に偽装したプログラム](docs/SPEC.ja.md#open-3-文書に偽装したプログラム)）
- エクスプローラー、VS Code、シェル、Git でフォルダを開くだけで何かが動く
  ファイル（`autorun.inf`、`.vscode/tasks.json`、`.envrc`、Git のフック、
  `.scf`、別のコンピューターを指す `.url` など）を指摘します。
  （[フォルダを開くだけで動くファイル](docs/SPEC.ja.md#open-4-フォルダを開くだけで動くファイル)）
- ファイル名をシェルに通さないので、名前でコマンドを実行させることは
  できません。

**ファイル操作は言ったとおりのことだけをする**

- 削除は既定でゴミ箱へ送り、その前に確認します。
- 元に戻す操作は何も失わせません。コピーはごみ箱へ送り、移動は名前が空いている
  ときだけ戻し、その後編集されたコピーは残します。
  （[直前の操作を元に戻す](docs/SPEC.ja.md#ops-6-直前の操作を元に戻す)）
- コピー・移動・削除はシンボリックリンクやジャンクションをたどりません。
  処理の途中でフォルダをリンクにすり替えられても同じです。
  （[コピー・移動・削除でのリンクの扱い](docs/SPEC.ja.md#ops-4-コピー移動削除でのリンクの扱い)）
- コピーでは set-user-ID・set-group-ID のビットを外し（Linux、macOS）、
  デバイスやパイプはコピーしません。
- コピーしてもダウンロードの印（Windows の Mark of the Web、macOS の隔離属性）
  を引き継ぐので、コピーしたダウンロードファイルにも警告が出ます。
  （[コピーでのダウンロード印の引き継ぎ](docs/SPEC.ja.md#ops-5-コピーでのダウンロード印の引き継ぎ)）
- 名前の変更やフォルダ作成では、Windows が見た目と違う扱いをする名前
  （`CON`、`nul.txt`、末尾の `.` や空白、`file:stream`、`C:foo`、`../x`）を
  断ります。（[名前の変更・フォルダ作成で入力する名前](docs/SPEC.ja.md#ops-3-名前の変更フォルダ作成で入力する名前)）
- サブフォルダ込みのフォルダ同期は、選んだファイルだけをコピーし、削除は
  せず、コピー先の新しいファイルは自分で選ばない限り残し、比較の後で
  変わったファイルは改めて確認します。
  （[サブフォルダも比較して違いをコピーする](docs/SPEC.ja.md#cmp-2-サブフォルダも比較して違いをコピーする)）

**見るだけなら何も起きない**

- このコンピューターにないクラウドのファイル（OneDrive の「オンライン
  のみ」、iCloud Drive）は一覧には出しますが、プレビュー・チェック・検索では
  読まないので、見ただけでダウンロードが始まることはありません。
- FIFO やデバイスは開かないので、固まりません。
- 内容検索は始めたディスクの中だけを探し（ネットワーク共有や `/proc` に
  さまよい出ない）、バイナリや大きすぎるファイルは飛ばし、結果は制御文字を
  見える形にして表示します。（[ファイルの内容の検索](docs/SPEC.ja.md#find-2-ファイルの内容の検索grep)）

**設定とリリース**

- 設定ファイルでは実行するプログラムを指定できるので、他のユーザーが
  書き換えられる設定ファイルは使いません。
  （[設定ファイルを書き換えられる人の確認](#設定ファイルを書き換えられる人の確認)）
- リリースには SHA-256 のチェックサムと、リポジトリが公開されている間は
  署名付きのビルド来歴が付きます。依存クレートは既知の脆弱性とライセンスを
  CI で検査し、CI のアクションはコミットで固定しています。
  （[ダウンロード](#ダウンロード)、[依存関係の検査](#依存関係の検査)）

## インストール

以下のどの方法でも、このリポジトリのリリース用ワークフローでビルドした
同じプログラム `wfiler`（Windows では `wfiler.exe`）一つが入ります。
パッケージとダウンロードは、最初のリリースが公開されてから使えます。

| 環境 | いちばん簡単 | パッケージマネージャーなしで |
| --- | --- | --- |
| Windows 10、11 | [Scoop](#scoop-で入れる) | [zip アーカイブ](#zip-アーカイブから入れる) |
| Ubuntu 22.04 以降、Debian 11 以降 | [.deb パッケージ](#deb-パッケージで入れる) | [tar.gz アーカイブ](#linux-用アーカイブから入れる) |
| その他の Linux | [Homebrew](#homebrew-で入れる) | [tar.gz アーカイブ](#linux-用アーカイブから入れる) |
| macOS | [Homebrew](#homebrew-で入れる) | [tar.gz アーカイブ](#macos-用アーカイブから入れる) |
| どれでも（自分でビルド） | [cargo install](#ソースから) | |

入れたら `wfiler --version` で確かめ、`wfiler` で起動します。設定ファイルの
作り方は[設定](#設定)を見てください。

### Windows に入れる

wfiler は Windows Terminal、PowerShell、コマンドプロンプトで動きます。
x86-64 版と ARM64 版があります。

#### Scoop で入れる

[Scoop](https://scoop.sh/) は、コマンドラインのプログラムを管理者権限なしで
自分のユーザーにだけ入れるツールです。まだ入っていなければ、ホームページの
説明どおり PowerShell で入れます。

```powershell
Set-ExecutionPolicy -ExecutionPolicy RemoteSigned -Scope CurrentUser
Invoke-RestMethod -Uri https://get.scoop.sh | Invoke-Expression
```

次に、このリポジトリを bucket として追加して wfiler を入れます。

```powershell
scoop bucket add wfiler https://github.com/tkaw/wfiler
scoop install wfiler/wfiler
wfiler --version
```

Scoop は Releases ページの zip を取得し、このリポジトリに記録した SHA-256
（`bucket/wfiler.json`）で確かめます。ブラウザではなく Scoop がダウンロード
するので、[署名のないプログラムへの警告](#署名のない実行ファイル)はふつう
出ません。設定例のファイルは、`scoop prefix wfiler` が表示するフォルダに
あります。

#### zip アーカイブから入れる

1. [Releases](https://github.com/tkaw/wfiler/releases) ページから
   `wfiler-VERSION-x86_64-pc-windows-msvc.zip`（ARM64 なら `x86_64` の代わりに
   `aarch64`）と `SHA256SUMS.txt` を同じフォルダにダウンロードします。
2. PowerShell でダウンロードしたファイルを確かめます。`True` と出れば、
   リリース用ワークフローがビルドしたファイルそのものです。
   ```powershell
   cd $HOME\Downloads
   $zip = "wfiler-VERSION-x86_64-pc-windows-msvc.zip"
   $want = (Select-String -Path SHA256SUMS.txt -Pattern $zip -SimpleMatch).Line.Split(" ")[0]
   (Get-FileHash $zip -Algorithm SHA256).Hash -eq $want
   ```
3. 正しいファイルだと確かめられたので、署名のないプログラムとして Windows が
   警告しないようダウンロードの印を外し（[署名のない実行ファイル](#署名のない実行ファイル)
   参照）、自分用のフォルダ、たとえば `%LOCALAPPDATA%\Programs\wfiler` に
   展開します。
   ```powershell
   Unblock-File $zip
   $dir = "$env:LOCALAPPDATA\Programs\wfiler"
   Expand-Archive $zip -DestinationPath "$env:TEMP\wfiler-unpack" -Force
   New-Item -ItemType Directory -Force $dir | Out-Null
   Copy-Item "$env:TEMP\wfiler-unpack\*\*" $dir -Force
   Remove-Item -Recurse "$env:TEMP\wfiler-unpack"
   ```
4. そのフォルダを（自分のユーザーの）`Path` に加え、ターミナルを開き直して
   `wfiler --version` を実行します。
   ```powershell
   $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
   if (($userPath -split ";") -notcontains $dir) {
       [Environment]::SetEnvironmentVariable("Path", "$userPath;$dir", "User")
   }
   ```

フォルダには README、ライセンス、設定例のファイルも入っています。

### Ubuntu・Debian に入れる

#### .deb パッケージで入れる

[Releases](https://github.com/tkaw/wfiler/releases) ページから、お使いの
マシンに合う `.deb`（x86-64 なら `wfiler_VERSION_amd64.deb`、ARM64 なら
`wfiler_VERSION_arm64.deb`）と `SHA256SUMS.txt` を取得し、確かめてから
apt で入れます。

```sh
cd ~/Downloads
sha256sum --ignore-missing -c SHA256SUMS.txt    # 「OK」と出ること
sudo apt install ./wfiler_VERSION_amd64.deb
wfiler --version
```

`./` は省かないでください。省くと apt はファイルではなく、その名前の
パッケージをリポジトリから探します。`wfiler` は `/usr/bin` に、README と
ライセンスは `/usr/share/doc/wfiler/` に、設定例は
`/usr/share/doc/wfiler/examples/` に入ります。中身は Linux 用アーカイブと
同じ静的リンクの実行ファイルで、ほかのパッケージを必要としないので、
Ubuntu 22.04 以降、Debian 11 以降と、その派生ディストリビューションで
使えます。

wfiler は Ubuntu や Debian の公式リポジトリには入っていないので、
`apt upgrade` では更新されません。更新するときは、新しいリリースの `.deb`
を同じ手順で入れます。削除は `sudo apt remove wfiler` です。

#### Linux 用アーカイブから入れる

tar.gz アーカイブは静的リンクなので、どの Linux ディストリビューションでも
動きます。自分のユーザーにだけ、`~/.local/bin` に入れる例です。

```sh
cd ~/Downloads
sha256sum --ignore-missing -c SHA256SUMS.txt    # 「OK」と出ること
tar -xzf wfiler-VERSION-x86_64-unknown-linux-musl.tar.gz
install -D -m 755 wfiler-VERSION-x86_64-unknown-linux-musl/wfiler ~/.local/bin/wfiler
wfiler --version
```

Ubuntu では、`~/.local/bin` が存在するとログイン時に `PATH` に加わります。
`wfiler` が見つからないときは、ログインし直すか、`~/.bashrc` に
`export PATH="$HOME/.local/bin:$PATH"` を加えてください。全ユーザー向けに
入れるなら `sudo install -m 755 .../wfiler /usr/local/bin/wfiler` です。
ARM64 では `aarch64-unknown-linux-musl` のアーカイブを使います。

Linux で Homebrew を使っているなら、Homebrew でも入れられます
（[Homebrew で入れる](#homebrew-で入れる)）。

### macOS に入れる

wfiler は Terminal、iTerm2 などの端末で、Apple シリコンと Intel の Mac で
動きます。macOS でのキーやゴミ箱の扱いは [macOS](docs/SPEC.ja.md#os-1-macos) を見てください。

#### Homebrew で入れる

```sh
brew tap tkaw/wfiler https://github.com/tkaw/wfiler
brew install tkaw/wfiler/wfiler
wfiler --version
```

Linux の Homebrew でも同じです。Homebrew は Releases ページのアーカイブを
取得し、このリポジトリに記録した SHA-256（`Formula/wfiler.rb`）で
確かめます。ブラウザではなく Homebrew 自身がダウンロードするので隔離の印が
付かず、[署名のないプログラム](#署名のない実行ファイル)でも macOS に
止められません。設定例のファイルは `$(brew --prefix)/share/doc/wfiler/` に
あります。

#### macOS 用アーカイブから入れる

[Releases](https://github.com/tkaw/wfiler/releases) ページから
`wfiler-VERSION-aarch64-apple-darwin.tar.gz`（Apple シリコン）または
`wfiler-VERSION-x86_64-apple-darwin.tar.gz`（Intel）と `SHA256SUMS.txt` を
取得して、次のようにします。

```sh
cd ~/Downloads
shasum -a 256 --ignore-missing -c SHA256SUMS.txt    # 「OK」と出ること
# 確かめたので、展開する前にブラウザが付けた隔離の印を外す
# （下の「署名のない実行ファイル」参照）
xattr -d com.apple.quarantine wfiler-VERSION-aarch64-apple-darwin.tar.gz
tar -xzf wfiler-VERSION-aarch64-apple-darwin.tar.gz
sudo install -d /usr/local/bin
sudo install -m 755 wfiler-VERSION-aarch64-apple-darwin/wfiler /usr/local/bin/wfiler
wfiler --version
```

ファイルに印がなければ `xattr` は `No such xattr` と表示しますが、問題
ありません。

### ソースから

```sh
cargo install --locked --git https://github.com/tkaw/wfiler wfiler
```

最新の `main` をビルドし、`wfiler` を `~/.cargo/bin`（Windows では
`%USERPROFILE%\.cargo\bin`）に入れます。このフォルダは Rust のインストーラーが
`PATH` に加えています。リリース版をビルドするなら `--tag vX.Y.Z` を付けます。
Rust 1.89 以降が必要です。Rust は [rustup](https://rustup.rs/) で入れ、
`rustup update` で更新できます。[ビルドと起動](#ビルドと起動)も参照してください。

Rust のほかに、OS 側の C リンカーも必要です。入っていないと
``linker `link.exe` not found``（Windows）や ``linker `cc` not found``（Linux）の
エラーでビルドが止まります。

- **Windows**:
  [Visual Studio Build Tools](https://visualstudio.microsoft.com/ja/visual-cpp-build-tools/)
  を入れ、**「C++ によるデスクトップ開発」** にチェックを入れてインストールします。
  MSVC のリンカーと Windows SDK が入ります。Rust のインストーラー
  （`rustup-init.exe`）からも、これらをまとめて入れられます。インストール後は
  ターミナルを開き直してから、もう一度 `cargo install` を実行してください。
- **macOS**: `xcode-select --install` を実行します（Xcode Command Line Tools）。
- **Linux**: C コンパイラーを入れます。Ubuntu なら
  `sudo apt install build-essential` です。

自分でビルドしたプログラムにはダウンロードの印が付かないので、警告は
出ません。設定例のファイルは [`docs/`](docs/) にあります。

### ダウンロード

ビルド済みの実行ファイルは
[Releases](https://github.com/tkaw/wfiler/releases) ページにあります。お使いの
環境に合うアーカイブを選んでください。中身は `wfiler`（`wfiler.exe`）、README、
ライセンス、設定例です。各環境での手順は上にあります。

| 環境 | アーカイブ |
| --- | --- |
| Linux, x86-64（ディストリビューションを問わず） | `wfiler-VERSION-x86_64-unknown-linux-musl.tar.gz` |
| Linux, ARM64 | `wfiler-VERSION-aarch64-unknown-linux-musl.tar.gz` |
| Windows, x86-64 | `wfiler-VERSION-x86_64-pc-windows-msvc.zip` |
| Windows, ARM64 | `wfiler-VERSION-aarch64-pc-windows-msvc.zip` |
| macOS, Apple シリコン | `wfiler-VERSION-aarch64-apple-darwin.tar.gz` |
| macOS, Intel | `wfiler-VERSION-x86_64-apple-darwin.tar.gz` |
| Ubuntu、Debian, x86-64 | `wfiler_VERSION_amd64.deb`（[.deb パッケージ](#deb-パッケージで入れる)参照） |
| Ubuntu、Debian, ARM64 | `wfiler_VERSION_arm64.deb` |

Linux 版は静的リンクなので、古いディストリビューションでも新しいものでも
動きます（Ubuntu 22.04、24.04 など）。Windows 版は Visual C++ ランタイムが
なくても動きます。

実行する前にダウンロードしたファイルを確認してください。同じページの
`SHA256SUMS.txt` に全アーカイブと `.deb` のチェックサムがあります。

```sh
sha256sum --ignore-missing -c SHA256SUMS.txt        # Linux
shasum -a 256 --ignore-missing -c SHA256SUMS.txt    # macOS
```

```powershell
# Windows: SHA256SUMS.txt の該当行と一致すれば True
$zip = "wfiler-VERSION-x86_64-pc-windows-msvc.zip"
$want = (Select-String -Path SHA256SUMS.txt -Pattern $zip -SimpleMatch).Line.Split(" ")[0]
(Get-FileHash $zip -Algorithm SHA256).Hash -eq $want
```

リポジトリが公開されている間に作ったリリースには、署名付きのビルド来歴
（provenance、Sigstore）が付きます。アーカイブがこのリポジトリのリリース用
ワークフローで、タグのコミットからビルドされたことを確かめられます。

```sh
gh attestation verify wfiler-VERSION-x86_64-unknown-linux-musl.tar.gz --repo tkaw/wfiler
```

### 署名のない実行ファイル

実行ファイルにはコード署名がありません。コード署名の証明書は毎年費用が
かかり、Windows では署名しても新しいプログラムは評判がたまるまで警告が
出るため、今は上のチェックサムと provenance で確認する方針にしています。
署名は今後加えるかもしれません。

そのため、ブラウザでアーカイブをダウンロードした場合は、初回の起動時に
OS が警告することがあります。チェックサムを確認してから、次のようにします。

- **Windows**: 「Windows によって PC が保護されました」と出たら
  **詳細情報** を選び、**実行** を押します。または起動する前に、
  プログラムからダウンロードの印を外します。
  ```powershell
  Unblock-File .\wfiler.exe
  ```
  スマート アプリ コントロールが有効だと、署名がないために wfiler が
  止められることがあり、プログラムごとの例外も設定できません。その場合は
  Scoop かソースからのビルドを使うか、署名付きのリリースを待ってください。
- **macOS**: マルウェアが含まれていないことを確認できない、と表示されたら
  隔離の印を外します。
  ```sh
  xattr -d com.apple.quarantine wfiler
  ```
  または **システム設定 > プライバシーとセキュリティ** を開き、wfiler に
  ついての表示の横にある **このまま開く** を選びます。

### 更新と削除

| 入れ方 | 更新 | 削除 |
| --- | --- | --- |
| Scoop | `scoop update; scoop update wfiler` | `scoop uninstall wfiler` |
| .deb | 新しい `.deb` を同じ手順で入れる | `sudo apt remove wfiler` |
| Homebrew | `brew update && brew upgrade wfiler` | `brew uninstall wfiler` の後 `brew untap tkaw/wfiler` |
| アーカイブ | `wfiler` のファイルを新しいものに置き換える | `wfiler` のファイルを消す（Windows では加えた `Path` も） |
| cargo | 同じ `cargo install` をもう一度実行 | `cargo uninstall wfiler` |

プログラムを削除しても設定や一覧は残るので、入れ直せばそのまま使えます。
不要なら手で消してください。

| | Linux、macOS | Windows |
| --- | --- | --- |
| 設定ファイルとブックマーク | `~/.config/wfiler/` | `%APPDATA%\wfiler\` |
| 最近使ったフォルダとよく行くフォルダ | `~/.local/share/wfiler/` | `%LOCALAPPDATA%\wfiler\` |

## ビルドと起動

```sh
cargo run --release              # 両ペインとも現在のフォルダで起動
cargo run --release -- DIR       # 両ペインとも DIR で起動
cargo run --release -- LEFT RIGHT
```

実行ファイルは `target/release/wfiler`（Windows では `wfiler.exe`）です。
Rust 1.89 以降と C リンカーが必要です（[ソースから](#ソースから)を参照）。

## キーと機能

FD / AFX の流儀で、コマンドはキーを 1 回押すとすぐ実行されます。よく使うキー
（既定の FD プリセット）は次のとおりです。

| キー | 動作 |
| --- | --- |
| `Up` / `Down`、`PageUp` / `PageDown`、`Home` / `End` | カーソル移動 |
| `Enter` | フォルダに入る、またはファイルを関連アプリで開く（プログラムは確認あり） |
| `Backspace` / `Left` | 親フォルダへ |
| `Tab` | ペインの切り替え |
| `Space` / `a` | マーク / すべてマーク |
| `c` / `m` | 反対側のペインへコピー / 移動 |
| `d` / `D` | ごみ箱へ削除 / 完全に削除（どちらも確認あり） |
| `r` / `k` | 名前の変更 / フォルダ作成 |
| `u` | 直前のコピー / 移動 / ごみ箱への削除 / 名前の変更 / フォルダ作成を元に戻す（確認あり） |
| `/` / `f` / `g` | 名前の検索 / 名前の絞り込み / ファイルの内容の検索 |
| `s` | 並べ替え |
| `v` | 反対側のペインにファイルをプレビュー |
| `C` | 左右のフォルダを比較 |
| `h` / `b` | 最近使ったフォルダ / ブックマーク |
| `z` | よく行くフォルダへ数文字で移動 |
| `i` | プロパティ |
| `?` | すべてのキー |
| `q` | 終了 |

`vim` プリセットも組み込まれていて（`preset = "vim"`）、どのキーも設定ファイルで
変えられます。

wfiler が何をするかの詳細は **[仕様書](docs/SPEC.ja.md)** にあります。両方の
プリセットのすべてのキー、各機能・画面・ダイアログの振る舞い、すべての設定と
既定値、限界です。たとえば:

- [キー](docs/SPEC.ja.md#キー): プリセット、キーの書き方、全コマンド、キーの変更
- [移動](docs/SPEC.ja.md#移動): 履歴、ペインをそろえる、
  [最近使ったフォルダ](docs/SPEC.ja.md#nav-3-最近使ったフォルダ)、
  [ブックマーク](docs/SPEC.ja.md#nav-4-ブックマーク)、
  [よく行くフォルダ](docs/SPEC.ja.md#nav-5-よく行くフォルダへ数文字で飛ぶ)
- [ファイルを探す](docs/SPEC.ja.md#ファイルを探す): 検索、絞り込み、
  [内容の検索（grep）](docs/SPEC.ja.md#find-2-ファイルの内容の検索grep)
- [表示](docs/SPEC.ja.md#表示): マーク、並べ替え、
  [プレビュー](docs/SPEC.ja.md#view-3-プレビューと-ai-への隠れた指示)、プロパティ
- [ファイル操作](docs/SPEC.ja.md#ファイル操作)と
  [フォルダの比較](docs/SPEC.ja.md#フォルダの比較)
- [ファイルを開く・安全確認](docs/SPEC.ja.md#ファイルを開く安全確認)
- [ダイアログとマウス](docs/SPEC.ja.md#ダイアログとマウス)、
  [macOS](docs/SPEC.ja.md#os-1-macos)
- [設定項目](docs/SPEC.ja.md#cfg-2-設定項目)と[限界](docs/SPEC.ja.md#lim-1-限界と固定の値)

## 設定

wfiler は設定ファイルがなくても動きます。すべての設定に既定値があり、
wfiler が設定ファイルを自分で作ることはありません。キーのプリセット、表示
言語、エディタなどを変えたいときだけ作ってください。

### 設定ファイルの置き場所

wfiler は次のうち最初に見つかったものから設定を読みます。

1. 環境変数 `WFILER_CONFIG` で指定したファイル（フォルダもファイル名も自由）。
2. なければ、wfiler の設定フォルダの `config.toml`。

| 環境 | 設定ファイル |
| --- | --- |
| Windows | `%APPDATA%\wfiler\config.toml`（ふつうは `C:\Users\ユーザー名\AppData\Roaming\wfiler\config.toml`） |
| Linux | `~/.config/wfiler/config.toml`。`XDG_CONFIG_HOME` を設定していれば `$XDG_CONFIG_HOME/wfiler/config.toml` |
| macOS | Linux と同じ（`~/Library/Application Support` ではありません）。同じ dotfiles を両方で使えます |

設定は起動時に読むので、変えたら wfiler を起動し直してください。
ブックマーク（`bookmarks.toml`）は、`WFILER_CONFIG` で別の場所を指定しても、
常に上の設定フォルダに保存します。

dotfiles のリポジトリなど別の場所に置くときは、`WFILER_CONFIG` を設定します。

```sh
# Linux、macOS: ~/.bashrc や ~/.zshrc に加える
export WFILER_CONFIG="$HOME/dotfiles/wfiler.toml"
```

```powershell
# Windows: 自分のユーザーに設定。次に開くターミナルから有効
[Environment]::SetEnvironmentVariable("WFILER_CONFIG", "D:\dotfiles\wfiler.toml", "User")
```

### 設定ファイルの作り方

設定例のファイルをコピーして始めるのが簡単です。すべての設定項目が既定値と
説明付きで並んでいて、説明が日本語の
[`config.example.ja.toml`](docs/config.example.ja.toml) と英語の
[`config.example.toml`](docs/config.example.toml) があります（設定の中身は
同じです）。そのままコピーしただけでは何も変わりません。変えたい設定の
先頭の `#` を外し、値を書き換えます。

設定例は、お使いの wfiler に付いてきたものを使ってください。`main` の設定例
には、お使いの版がまだ知らない設定が入っていることがあり、wfiler は知らない
設定のあるファイルを使いません（下記）。

| 入れ方 | 設定例のある場所 |
| --- | --- |
| Scoop | `scoop prefix wfiler` が表示するフォルダ |
| zip・tar.gz アーカイブ | 展開したフォルダ |
| .deb | `/usr/share/doc/wfiler/examples/` |
| Homebrew | `$(brew --prefix)/share/doc/wfiler/` |
| ソースから | このリポジトリの `docs/`。リリース版なら `https://raw.githubusercontent.com/tkaw/wfiler/vX.Y.Z/docs/config.example.ja.toml` |

**Windows（PowerShell）**。Scoop 以外で入れた場合は、コピー元を書き換えて
ください。

```powershell
$dir = "$env:APPDATA\wfiler"
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item "$(scoop prefix wfiler)\config.example.ja.toml" "$dir\config.toml"
notepad "$dir\config.toml"
```

**Linux と macOS（bash、zsh）**:

```sh
dir="${XDG_CONFIG_HOME:-$HOME/.config}/wfiler"
mkdir -p "$dir"
cp /usr/share/doc/wfiler/examples/config.example.ja.toml "$dir/config.toml"            # .deb
# cp "$(brew --prefix)/share/doc/wfiler/config.example.ja.toml" "$dir/config.toml"     # Homebrew
${EDITOR:-nano} "$dir/config.toml"
```

必要な行だけを書いてもかまいません。`preset = "vim"` の 1 行だけのファイルでも
使えます。書き方（TOML）の決まりをいくつか挙げます。

- UTF-8 で保存してください（BOM はあってもなくても構いません）。メモ帳は
  既定で UTF-8 で保存します。Windows PowerShell 5 の `>` や `Out-File` は
  UTF-16 で書くので、ファイルを作るのには使わないでください。
- `#` から行末まではコメントです。文字列は引用符で囲みます。Windows のパスは、
  バックスラッシュをそのまま書ける一重引用符が楽です
  （`editor = 'C:\Tools\editor.exe'`）。
- `[表の名前]` の行より下の設定はその表に属するので、設定例と同じように
  正しい表（`[sort]`、`[keys]` など）の下に書きます。

設定名のつづり違いや値の種類の誤りなど、ファイルに間違いがあると、wfiler は
推測で補わず、すべての設定を既定値にして起動し、最初のエラーを行番号付きで
ステータスバーに表示します。ファイルを直して起動し直してください。

### よく使う設定

よく変える設定を集めた例です。

```toml
preset = "fd"        # または "vim"
language = "ja"      # en | ja | auto（既定: OS の言語）
show_hidden = false
delete_to_trash = true   # false: "d" で完全に削除
editor = "code --wait"   # 既定: $VISUAL、$EDITOR、次に OS の既定
mouse = true             # false: マウスを端末に任せる（ふつうのドラッグで文字列選択）

[recent]
max = 50             # 最近使ったフォルダの保持件数。0 で無効
save = true          # false: このセッションのみ、ディスクに書かない

[jump]
max = 200            # よく行くフォルダ（z）の保持件数。0 で無効
save = true          # false: このセッションのみ、ディスクに書かない
# ブックマークはこのファイルと同じフォルダの bookmarks.toml に保存（上記参照）

[sort]
by = "time"          # name | ext | size | time
order = "desc"       # asc | desc（既定: name / ext は asc、size / time は desc）
dirs_first = true

[view]
columns = ["size", "time"]   # 名前の右に出す列

[open]
confirm_extensions = ["exe", "bat", "cmd", "ps1", "sh"]  # 内蔵の一覧を置き換える

[grep]
max_file_mib = 10    # 内容検索でこれより大きいファイルは飛ばす

[colors]
directory = "lightblue"  # フォルダの色。名前、"75"（256 色）、"#rrggbb"

[keys]
quit = ["q", "Ctrl+q"]
copy = ["c", "F5"]
```

キーの書き方とすべての設定項目は、説明を日本語にした設定例
[`docs/config.example.ja.toml`](docs/config.example.ja.toml) を参照してください
（英語版は [`docs/config.example.toml`](docs/config.example.toml)、内容は同じです）。
すべての設定の値と既定値は、仕様書の[設定項目](docs/SPEC.ja.md#cfg-2-設定項目)にも
まとめてあります。

### 設定ファイルを書き換えられる人の確認

設定ファイルではエディタとして起動するプログラムを指定でき、安全確認を
切ることもできます。そのため wfiler は、自分以外が書き換えられない場合だけ
設定ファイルを使います。そうでなければ既定の設定で起動し、理由をステータス
バーに表示します。`bookmarks.toml` も同じ確認をします（他人がブックマークの
行き先をすり替えられるため）。確認が通るまでブックマークは読み込みも保存も
しません。1 MiB を超えるファイルは読みません。

- **Linux と macOS**: ファイルとその上のすべてのフォルダが自分（または root）の
  所有で、他のユーザーが書き込めないこと。グループが自分専用のグループ
  （Ubuntu の既定）ならグループ書き込みは問題ありません。`/tmp` のような
  スティッキービット付きのフォルダも問題ありません。`~/.config/wfiler/` に
  普通に作ったファイルはそのまま通ります。通らないときは、メッセージに
  出たファイルかフォルダに `chmod go-w` をすれば直ります。
- **Windows**: ファイルとそのフォルダの所有者が自分、SYSTEM、Administrators、
  TrustedInstaller のいずれかで、それ以外のアカウントやグループに書き込み・
  削除・権限変更が許されていないこと。`%APPDATA%` の下に作ったファイルは
  そのまま通ります。

## 構成

```
crates/
  wfiler-core/   UI に依存しないモデル: フォルダの一覧、ペイン、カーソル、
                 マーク、動作、ファイル操作、ダイアログ、検索と絞り込みの
                 照合、並べ替え、サイズ / 日時の列、キーの表記とキー設定、
                 最近使ったフォルダ (recent.rs)、よく行くフォルダ (jump.rs)、
                 ブックマーク (bookmark.rs)
                 とそれらが共有するフォルダ一覧 (picker.rs)、英語と日本語の
                 メッセージ (lang.rs)、ダブルクリック判定 (mouse.rs)、
                 名前の安全な表示 (sanitize.rs)、先頭バイトによる偽装
                 プログラムの検出 (content.rs)、フォルダを開くだけで動く
                 ファイルの検出 (autorun.rs)、両方の検査を行う
                 バックグラウンドスレッド (scan.rs)、ファイルの内容検索
                 (grep.rs)、テキストのプレビュー
                 (preview.rs)、AI に向けた隠れた文の検出 (textcheck.rs)、
                 AI アシスタントが従うファイルの判定 (aifiles.rs)、コピーで
                 引き継ぐダウンロード印 (origin.rs)、入力された名前の
                 検査 (names.rs)、左右のフォルダの比較 (compare.rs)、
                 サブフォルダ込みの比較と違いのコピー (foldersync.rs)、
                 1 項目のプロパティ (properties.rs)、並べ替え (sort.rs)、
                 サイズと日時の列 (columns.rs)、一覧の色 (colors.rs)、
                 ヘルプ画面 (help.rs)、直前の操作の取り消し (undo.rs)、
                 設定ファイルを読んでよいかの確認 (trust.rs)、リンクを
                 たどらないフォルダの扱い (fsat.rs)、どのディスクに
                 あるかの判定 (volume.rs)
  wfiler-tui/    端末用フロントエンド（ratatui + crossterm）。`wfiler`
                 バイナリを作る
```

コア crate は端末に依存しないので、別のフロントエンド（たとえば GUI）からも
使えます。入力を `KeyChord` に変換して `Keymap` で引き、得られた `Action` を
`Filer::apply` に渡します。マウス入力は `Filer::click`、`Filer::click_mark`、
`Filer::scroll` へ渡し、ダブルクリックは `Filer::click` のあとに
`Action::Open` です。フォルダ一覧を開いている間（`Filer::picker`）は
`Filer::picker_mut` で移動・入力し、`Filer::picker_command` で実行します。
最近使ったフォルダ、よく行くフォルダ、ブックマークの保存先はフロントエンドが決めます
（`RecentDirs::load`、`FrequentDirs::load`、`Bookmarks::load`）。内容検索の結果一覧も同じ形で、
`Filer::grep`、`Filer::grep_mut`、`Filer::grep_command` を使い、検索中は
`Filer::is_grepping` を見て再描画します。フォルダ比較は
`Filer::compare(mode)` で始め、`Filer::comparison`（件数・進み具合）と
`Filer::diff(side, entry)`（項目ごとの記号）で結果を読みます。サブフォルダ込みの
比較は `Filer::start_folder_sync(mode)` で始め、grep の結果と同じく
`Filer::folder_sync`・`Filer::folder_sync_mut`・`Filer::sync_command` で扱い、
実行中は `Filer::is_syncing` を見て再描画します。プレビューの状態は
`Filer::preview`（`PreviewPanel`）で、`TextBody::segments` が各行を、
無害化済みでどの検出箇所に属するかが分かる断片として返します。
`Action::Properties` で `Filer::properties`（`Properties`: 見出しと「名前 / 値」の
行、注意すべき行には印つき）が開きます。閉じるまでキーを
`Filer::properties_key` に渡し、表示した行数を `Properties::set_view` で伝えます。

この分け方の理由、各確認の背後にある安全方針、主な決定は
[docs/DESIGN.ja.md](docs/DESIGN.ja.md) にあります。どのテストがどの安全対策を
守るか、リリース前に何を手で確かめるかは [docs/TESTING.ja.md](docs/TESTING.ja.md)
にあります。リリースごとに確かめたことは
[docs/test-records/](docs/test-records/) にあります。wfiler が何をするかは、キーごと・設定ごとに
[docs/SPEC.ja.md](docs/SPEC.ja.md) にあります。コードと一緒に更新してください。何をいつ更新するか、
コマンドの足し方は [CONTRIBUTING.ja.md](CONTRIBUTING.ja.md) にまとめてあります。

### 速度の計測

`crates/wfiler-core/examples/bench.rs` は、とても大きなフォルダで遅くなりやすい
処理（両ペインで開く、絞り込みの入力、並べ替え、再読み込み）の時間を測ります。

```sh
cargo run --release -p wfiler-core --example bench -- /path/to/big/dir
```

リリースビルドはサイズ優先の最適化（`Cargo.toml` の `opt-level = "s"`）で、
`opt-level = 3` より約 20% 小さく、このベンチでは速度差は見られません。
`panic` は `unwind` のままにしています。裏のスレッド（プレビュー、内容の確認、
コピーなど）の不具合で wfiler 全体が終了しないようにするためです。

Linux 版のリリースは musl の静的ビルドです。musl のメモリ確保は glibc より
かなり遅く、複数のスレッドが同時に確保すると特に遅くなります。項目ごと・
ファイルごとに動くコードを変えるときは、musl 版でも測ってください。

```sh
rustup target add x86_64-unknown-linux-musl
CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
  cargo run --release --target x86_64-unknown-linux-musl -p wfiler-core --example bench -- /path/to/big/dir
```

このため Linux では、フォルダを大きな `getdents64` 呼び出しで一つのバッファに
読み、各項目を stat するスレッドはメモリを確保しません。ファイル内容の検索も
ファイルごとに同じバッファを使い回します。

### 依存関係の検査

CI は push のたびと週に 1 回、
[cargo-deny](https://github.com/EmbarkStudios/cargo-deny) を実行します。
既知の脆弱性がある依存、保守が終わった依存（RustSec）、`deny.toml` にない
ライセンス、crates.io 以外から取得する crate があると失敗します。手元では
次のように実行します。

```sh
cargo install --locked cargo-deny
cargo deny check
```

ワークフローで使う GitHub Actions はコミット SHA に固定してあり、
Dependabot がそれらと crate の更新 PR を作ります。

### リリースの作り方

1. ルートの `Cargo.toml` の `version` を上げ（例: `0.2.0`）、`cargo build` で
   `Cargo.lock` を追従させ、[CHANGELOG.md](CHANGELOG.md) と
   [CHANGELOG.ja.md](CHANGELOG.ja.md) に `## 0.2.0` の節を書いて `main` に
   マージします。この節がリリースの説明になり、どちらかに節がないと
   Release ワークフローは止まります。
2. マージしたコミットにタグを付けて push します。
   ```sh
   git tag -a v0.2.0 -m "wfiler 0.2.0"
   git push origin v0.2.0
   ```
3. Release ワークフローがタグとバージョンの一致を確認し、cargo-deny を実行し、
   6 種類のターゲットをキャッシュなしでビルド・テストし、x86-64 の `.deb` を
   Ubuntu 22.04 に入れて確かめてから、アーカイブ、`.deb`、
   `SHA256SUMS.txt`、Homebrew の formula と Scoop の manifest（公開中なら
   provenance も）を付けた
   **下書き** リリースを作ります。
4. Releases ページで下書き（説明は変更履歴の節を英日で並べたもの）を確認し、
   公開します。
5. Homebrew の formula と Scoop の manifest を更新します。下書きにはこの
   バージョン用の `wfiler.rb` と `wfiler.json` が付いています。リリースを
   公開したら、それを `main` へのプルリクエストにします。
   ```sh
   gh release download v0.2.0 -p wfiler.rb -D Formula --clobber
   gh release download v0.2.0 -p wfiler.json -D bucket --clobber
   ```
   マージされるまで、`brew upgrade` と `scoop update` は前のバージョンの
   ままです。

リリースを作らずにビルドだけ試すときは、ワークフローを手動で実行します
（Actions > Release > Run workflow）。アーカイブはワークフローの成果物として
残ります。

ビルドが失敗したら `main` で直し、タグ（`git push --delete origin v0.2.0`、
`git tag -d v0.2.0`）と下書きを消してから付け直します。

## 開発について

wfiler のコードは [Claude Code](https://claude.com/claude-code)（Anthropic の
生成 AI によるコーディングツール）で生成しています。機能や方針の判断、動作確認、
変更のマージはメンテナーが行っています。Claude と書いたコミットには
`Co-Authored-By` 行でその旨を記しています。

## セキュリティ

脆弱性の報告は [SECURITY.md](SECURITY.md#セキュリティポリシー) を参照してください。

## ライセンス

MIT
