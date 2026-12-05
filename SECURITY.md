# Security policy

**English** | [日本語](#セキュリティポリシー)

## Reporting a vulnerability

Please do not open a public issue for a security problem. Report it
privately on GitHub instead: open the **Security** tab of this repository
and choose **Report a vulnerability**. Only the maintainer can see the
report.

Please include what you did, what happened and what you expected, the
wfiler version (`wfiler --version`) and your system (Windows, Linux
distribution or macOS, with versions). A file name or folder layout that
shows the problem helps most.

You should get a first reply within a week. Once a fix is released, the
advisory is published with credit to you, unless you ask not to be named.

## What counts

wfiler tries to keep you safe while you work with files, so besides the
usual bugs (memory safety, crashes on crafted input), these count as
security problems:

- a way around one of its safety checks: the confirmation before opening a
  program, disguised programs, files that run when a folder is opened,
  hidden instructions for AI, download marks on copies, unsafe names;
- a file name, file content or config that makes wfiler run a program,
  follow a link, or change or delete something the user did not choose;
- a release archive that does not match its checksum or provenance (see
  [Download](README.md#download)).

## Supported versions

Only the latest release gets security fixes.

---

# セキュリティポリシー

[English](#security-policy) | **日本語**

## 脆弱性の報告

セキュリティの問題は公開の Issue に書かないでください。GitHub で非公開で
報告してください。このリポジトリの **Security** タブを開き、
**Report a vulnerability** を選びます。報告はメンテナだけが見られます。

何をして、何が起き、本来どうなるべきだったか、wfiler のバージョン
（`wfiler --version`）、お使いの環境（Windows、Linux のディストリビューション、
macOS とそのバージョン）を書いてください。問題が起きるファイル名やフォルダの
構成があると、いちばん助かります。

1 週間以内に最初の返事をします。修正を公開したら、名前を出さないよう
希望がない限り、報告者のクレジットを付けてアドバイザリを公開します。

## 対象

wfiler はファイル操作を安全に行えることを目指しているので、ふつうの不具合
（メモリ安全性、細工した入力でのクラッシュ）に加えて、次のものも
セキュリティの問題として扱います。

- 安全確認をすり抜ける方法: プログラムを開く前の確認、拡張子の偽装、
  フォルダを開くだけで動くファイル、AI 向けの隠れた指示、コピー時の
  ダウンロードの印、危ない名前
- ファイル名・ファイルの中身・設定ファイルによって、利用者が選んでいない
  プログラムの実行、リンクの追従、変更や削除が起きること
- リリースのアーカイブがチェックサムや provenance と一致しないこと
  （[ダウンロード](README.ja.md#ダウンロード)を参照）

## サポートするバージョン

セキュリティ修正は最新のリリースにだけ行います。
