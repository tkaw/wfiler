# Test record: wfiler vX.Y.Z

**English** | [日本語](TEMPLATE.ja.md)

<!-- Copy this file to vX.Y.Z.md (and TEMPLATE.ja.md to vX.Y.Z.ja.md), then
fill it in as described in docs/TESTING.md, "Test records". Write only what
was seen; a check that was not done is "not done". -->

What was tested before wfiler vX.Y.Z was published. How the tests are
designed, and the full manual checklist, are in
[TESTING.md](../TESTING.md).

- **Commit:** `<full commit hash>` (tag `vX.Y.Z`)
- **Recorded by / on:** <name>, <date>

## Automated tests

| Run | Result | Notes |
|---|---|---|
| [CI](<link to the CI run of the commit>): `ubuntu-latest` | | tests: `wfiler` <n>, `wfiler-core` <n> |
| CI: `windows-latest` | | tests: `wfiler` <n>, `wfiler-core` <n> |
| CI: `macos-latest` | | tests: `wfiler` <n>, `wfiler-core` <n> |
| CI: `cargo deny` | | |
| [Release](<link to the release run>): tag and dependency check | | |
| Release: build of the six targets | | |
| Release: `cargo test --release` (x86-64 Linux musl, x86-64 Windows, Arm macOS) | | |
| Release: `.deb` installed on Ubuntu 22.04 | | |

## Security checks

| Tool | Result | Notes |
|---|---|---|
| `observe.py` (CI step "Observe wfiler against hostile files", three systems) | | |
| `break_safeguards.py` | | system used; safeguards checked; any not caught |

## Manual checks

The ★ checks of [Manual checks before a release](../TESTING.md#manual-checks-before-a-release).
Result: `OK`, `NG` (say what happened), `not done`, or `n/a` (no such
system at hand).

| ID | Check | Result | System / terminal | Notes |
|---|---|---|---|---|
| M-1 | Security-check tools pass | | | |
| M-2 | `wfiler --version` shows the version | | | |
| M-3 | A large folder opens quickly, filtering is smooth | | | |
| M-4 | Large copy: progress bar, cancel, panes usable | | | |
| M-7 | Delete goes to the trash and can be put back | | | |
| M-8 | Undo (`u`, `Ctrl+z`) | | | |
| M-9 | `Enter` on a program asks first | | | |
| M-10 | An escape sequence in a name is shown safely | | | |
| M-11 | Preview highlights hidden instructions | | | |
| M-14 | Switching the language | | | |
| M-15 | A config file others can write is ignored | | | |
| M-17 | Windows: the download mark is kept on copy | | | |
| M-18 | Windows: an online-only OneDrive file is not downloaded | | | |
| M-19 | Windows: Windows Terminal and conhost look right | | | |
| M-22 | Windows: SmartScreen behaves as in the README | | | |
| M-23 | Ubuntu: `.deb` installs, runs, is removed | | | |
| M-26 | macOS: the quarantine mark is kept on copy | | | |
| M-30 | macOS: Gatekeeper behaves as in the README | | | |
| M-31 | `SHA256SUMS.txt` matches the archives | | | |
| M-33 | The draft's text is the changelog section | | | |

Other `M-` checks done for this release (their area changed):

- none

## Problems found

- none
