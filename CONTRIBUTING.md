# Contributing to wfiler

**English** | [日本語](CONTRIBUTING.ja.md)

This page collects the working rules of the project in one place: how to
set up, what to check before a pull request, which documents to update
with which change, and the steps for adding a command. It is for anyone
who changes the repository: the maintainer later on, a contributor, or an
AI assistant working in it ([CLAUDE.md](CLAUDE.md) points assistants here).

To report a vulnerability, do not open an issue or a pull request; see
[SECURITY.md](SECURITY.md).

## Contents

- [Where things are written](#where-things-are-written)
- [Setting up](#setting-up)
- [Before opening a pull request](#before-opening-a-pull-request)
- [What to update with a change](#what-to-update-with-a-change)
- [Adding a command](#adding-a-command)
- [Writing code](#writing-code)
- [Writing documents](#writing-documents)
- [Pull requests and commits](#pull-requests-and-commits)
- [Releases](#releases)
- [Glossary](#glossary)

## Where things are written

| Question | Document |
|---|---|
| What does wfiler do, key by key and setting by setting? | [docs/SPEC.md](docs/SPEC.md) |
| Why is it built this way? Safety policy, threats and measures, past decisions | [docs/DESIGN.md](docs/DESIGN.md) |
| Which test guards what, and what is checked by hand before a release? | [docs/TESTING.md](docs/TESTING.md) |
| What was tested for each release? | [docs/test-records/](docs/test-records/) |
| What changed in each release? | [CHANGELOG.md](CHANGELOG.md) |
| How is a release made? How is speed measured? Which module does what? | [README.md](README.md): Making a release, Measuring speed, Project layout |
| How are the safety measures checked from outside the tests? | [tools/security-check/](tools/security-check/README.md) |
| Every setting, with comments | [docs/config.example.toml](docs/config.example.toml) |

Each document has a Japanese version next to it (`*.ja.md`, and
`config.example.ja.toml`).

## Setting up

1. Install Rust 1.89 or newer with [rustup](https://rustup.rs/), and a C
   linker for your system (see [From source](README.md#from-source)).
2. `rustup component add rustfmt clippy` if your toolchain lacks them.
3. Optional: `cargo install --locked cargo-deny` for the dependency check,
   and Python 3 for the [security checks](tools/security-check/README.md).
4. Build and run: `cargo run --release -- DIR`.

To try a config file without changing your own, name it in
`WFILER_CONFIG`: `WFILER_CONFIG=/tmp/wfiler-test.toml cargo run`. The
recent and frequent folders and the bookmarks still go to the usual places
([CFG-3](docs/SPEC.md#cfg-3-files-wfiler-writes)).

## Before opening a pull request

Run what CI runs ([ci.yml](.github/workflows/ci.yml)); all must pass on
Windows, Linux and macOS:

```sh
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

When you changed a dependency, also run `cargo deny check`. When you changed
a safety measure or its test, also run
`tools/security-check/break_safeguards.py` (see
[TESTING.md](docs/TESTING.md#safety-measures-and-their-tests)).

Never skip, ignore or weaken a test to make CI pass, and never
`#[ignore]` a safety test.

## What to update with a change

Update these in the **same pull request** as the code, in **both
languages**. Some are checked by tests (marked *test*); the rest depend on
you.

| When you… | Update |
|---|---|
| add or change a feature, key, dialog, setting, default or limit | [SPEC.md](docs/SPEC.md) and SPEC.ja.md; the "Unreleased" section of CHANGELOG.md and CHANGELOG.ja.md |
| change which keys a preset binds | the KEY-2 table in SPEC (*test*: `spec_lists_every_command_with_its_keys`) |
| add a setting | `docs/config.example.toml` and `config.example.ja.toml` at the same place (*test*: `japanese_example_config_matches_english`); the CFG-2 table in SPEC |
| add a module to `wfiler-core`, or move work between core and front end | [DESIGN.md](docs/DESIGN.md) (Main mechanisms); README "Project layout" |
| add, change or remove a safety measure | DESIGN (Threats and measures); the table in [TESTING.md](docs/TESTING.md#safety-measures-and-their-tests); a test that finds the bad case and one that leaves ordinary files alone |
| make a decision a later change could undo by accident | a new row at the end of the DESIGN decision record (never edit an old row; say what the new one replaces) |
| add, remove or mark ★ a manual check | TESTING and the template in `docs/test-records/` |
| add a user-visible message | the English and the Japanese text (`Text::new` / `tr!`) |
| change how something is installed or released | README (Install, Making a release) |

Identifiers in the documents are permanent: the SPEC section IDs
(`OPS-4`, `CFG-2`, …) and the manual check IDs (`M-1` … ) are never
renumbered and never reused. Old test records are never changed.

## Adding a command

A command is one `Action`: something a key can do. The tests point out most
of the places you forget.

1. **The action.** Add a variant to `Action` in
   [action.rs](crates/wfiler-core/src/action.rs), with its config name in
   `Action::ALL` (lower case with `_`, for example `toggle_hidden`) and its
   help text in English and Japanese in `Action::description`.
   *Test*: `names_round_trip`.
2. **What it does.** Handle it in `Filer::apply` in
   [filer.rs](crates/wfiler-core/src/filer.rs). Logic that is more than a
   few lines goes in its own module in `wfiler-core`. Anything slow runs on a
   background thread (see DESIGN, Background work); a question to the user
   is a `Dialog`, never a call into the terminal.
3. **Keys.** Give it keys in both presets in `Preset::bindings` in
   [keymap.rs](crates/wfiler-core/src/keymap.rs), without taking a key that
   is already used. *Tests*: `presets_are_valid_and_complete`,
   `presets_have_no_duplicate_keys`.
4. **Help screen.** Put it in one group of `GROUPS` in
   [help.rs](crates/wfiler-core/src/help.rs). *Test*: `every_action_listed_once`.
5. **Specification.** Add a row to the KEY-2 table in SPEC.md and SPEC.ja.md,
   and describe the feature in its section. *Test*:
   `spec_lists_every_command_with_its_keys`.
6. **Example config.** Add a commented line under `[keys]` in both example
   config files.
7. **Front end.** Only if the command needs a new screen or an `Outcome`
   only the terminal can act on: [ui.rs](crates/wfiler-tui/src/ui.rs)
   draws it, [main.rs](crates/wfiler-tui/src/main.rs) acts on the outcome.
8. **Tests.** A test of the whole flow in the `tests` module of `filer.rs`;
   a drawing test in `ui.rs` if the screen changed.
9. **Changelog and manual check.** A line in the "Unreleased" section of
   both changelogs; a manual check in TESTING if part of it can only be seen
   by hand.

## Writing code

- **Core and front end.** `wfiler-core` never prints, reads the terminal or
  depends on a terminal library; see the rules in
  [DESIGN.md](docs/DESIGN.md#structure-core-and-front-end).
- **Safety first, without nagging.** Read the
  [principles](docs/DESIGN.md#principles) before changing anything that
  opens, copies, moves, deletes or shows files. Ordinary files must not get
  slower or ask more questions.
- **No global state.** Every function that makes text for the user takes
  the `Lang`.
- **Errors.** Do not `unwrap` on anything that comes from the disk, the
  user or the config; show the error in the status line or a dialog.
- **Comments and identifiers in English.** Each module starts with a `//!`
  comment that says what it is for and, where it matters, why.
- **Formatting.** `cargo fmt`; clippy with no warnings.
- **Tests** sit next to the code in `#[cfg(test)] mod tests`, are named as
  a sentence about the behaviour (`copy_drops_setuid_and_setgid`), and
  never depend on the machine they run on (see
  [Adding a test](docs/TESTING.md#adding-a-test)).
- **Dependencies.** Add one only when it saves real work; it must pass
  `cargo deny check` (licenses listed in [deny.toml](deny.toml), crates.io
  only). Mind the binary size (about 2 MiB) and the musl build.

## Writing documents

- English goes in `NAME.md`, Japanese in `NAME.ja.md`; never mix the two
  languages in one file. Each starts with a link to the other. (The pull
  request template is the one exception: it is short and has both.)
- Keep the two in step: the same headings in the same order, the same
  number of table rows and list items.
- README holds an overview and how to install; every detail of behaviour
  belongs in SPEC, every reason in DESIGN, every test in TESTING.
- Write plainly, for readers who may not know Rust or English well.
- Check that links still work after you rename a heading. In README,
  `### Download` must keep its name (SECURITY.md links to it).

## Pull requests and commits

- One feature or fix per pull request. Fill in the
  [pull request template](.github/pull_request_template.md).
- Commit titles in English, in the imperative, short
  (`Undo the last file operation (u / Ctrl+z)`).
- `main` is protected: changes arrive only through pull requests that pass
  the four required checks (`ubuntu-latest`, `windows-latest`,
  `macos-latest`, `cargo deny`).
- Commits written with an AI assistant say so in a `Co-Authored-By` line.

## Releases

The steps are in [README.md](README.md#making-a-release). Before publishing
the draft, write the test record for the version as described in
[TESTING.md](docs/TESTING.md#test-records).

## Glossary

| Term | Meaning |
|---|---|
| Pane | One of the two file lists side by side. The *active* pane receives the keys; the other is the *opposite* pane, the usual target of copy and move |
| Mark | A selection of an entry (shown with `*`); copy, move and delete act on the marked entries, or on the one under the cursor if none is marked |
| Preset | A complete key layout: `fd` (default, in the style of the FD file manager) or `vim` |
| Action | One command a key can trigger (`Action` in the code) |
| Outcome | What `Filer::apply` asks the front end to do that only it can do: quit, show help, hand the terminal to the editor |
| Picker | The directory list used for the recent folders, frequent folders (jump) and bookmarks |
| Job | A copy, move or delete running on a background thread |
| Filter | Hides the entries that do not match what you type (`f`); search (`/`) only moves the cursor |
| Grep | Search inside file contents (`g`) |
| Download mark | What the OS attaches to a downloaded file so that opening it warns: Mark of the Web (`Zone.Identifier`) on Windows, the quarantine attribute on macOS |
| Disguised program | A program whose name looks like a document (`report.pdf.exe`, a right-to-left override, or content that does not match the extension) |
| Auto-run file | A file that runs or loads something when its folder is merely opened (`.vscode/tasks.json`, `desktop.ini`, `autorun.inf`, a `.desktop` launcher, …) |
| Hidden instructions | Text aimed at an AI assistant that a person does not see: invisible characters, HTML or Markdown comments, typical phrases |
| Dataless / cloud-only file | A file whose contents are still in the cloud (OneDrive, iCloud); reading it would download it |
| Trust check | Settings files are read only when no other user can change them |
| musl | The C library of the static Linux build; its memory allocator is slow, so code that runs per entry avoids allocating |
