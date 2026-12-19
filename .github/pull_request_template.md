## Summary / 概要

<!-- What changes and why. / 何をなぜ変えるか。 -->

## Checks / 確認

<!-- How it was tested (systems, manual checks). / どう確かめたか（OS、手で確かめたこと）。 -->

## Documents updated with the code / コードと一緒に直した文書

<!--
Tick what applies, in both languages. Leave the rest unticked.
See CONTRIBUTING.md, "What to update with a change".
当てはまるものに印を付けます（英日とも）。当てはまらないものは空欄のまま。
CONTRIBUTING.ja.md の「変更と一緒に直すもの」を参照。
-->

- [ ] SPEC (feature, key, dialog, setting, default or limit / 機能・キー・ダイアログ・設定・既定値・限界)
- [ ] CHANGELOG "Unreleased" (user-visible change / 利用者に見える変更)
- [ ] Example configs, both (new setting / 新しい設定)
- [ ] DESIGN (new core module, safety measure or decision / コアのモジュール・安全対策・決定)
- [ ] TESTING (safety measure → test table, manual checks / 安全対策とテストの表、手動確認)
- [ ] Test record template (manual check added or ★ changed / 手動確認の追加・★ の変更)
- [ ] README (install, release, project layout / インストール・リリース・構成)
- [ ] Nothing to update (internal change only) / 直す文書なし（内部の変更のみ）

## Before merging / マージ前に

- [ ] `cargo fmt --all --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`
- [ ] `cargo deny check` (dependencies changed / 依存関係を変えたとき)
- [ ] `tools/security-check/break_safeguards.py` (safety measure or its test changed / 安全対策やそのテストを変えたとき)
