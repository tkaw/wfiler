# Security checks

**English** | [日本語](README.ja.md)

Tools that check wfiler's safety measures from outside the unit tests. The
measures are listed in [DESIGN.md](../../docs/DESIGN.md#safety-policy) and
their tests in [TESTING.md](../../docs/TESTING.md#safety-measures-and-their-tests).
A measure is in order when what the documents say, what the code does, what
the tests check and what happens when wfiler runs all agree; these tools
look for the gaps between them. They run on Linux and macOS.

| Tool | What it checks | Needs |
|---|---|---|
| `make_hostile_files.py DIR` | Makes about 65 hostile files to look at by hand: escape sequences, right-to-left overrides and invisible characters in names, disguised programs, links, set-user-ID programs, FIFOs, files that run when a folder is opened, AI instruction files with hidden text, Windows device names, invalid UTF-8 | python3 |
| `observe.sh [WFILER]` | Runs the release binary in tmux on those files and checks the screen and every byte sent to the terminal, the question before opening a program, a planted editor in the start folder, copying a folder with FIFOs, a name padded before `.exe`, a folder nested 3000 levels deep, and a disk trash folder that is a link | tmux, python3, cargo |
| `break_safeguards.py [ID ...]` | Removes each safeguard in turn from a copy of the code and checks that `cargo test --workspace` fails. A safeguard whose removal goes unnoticed has no real test | python3, cargo |

Run them when a safety measure or its test changes, and before a release:

```sh
tools/security-check/observe.sh
tools/security-check/break_safeguards.py
cargo mutants -p wfiler-core -f crates/wfiler-core/src/fsat.rs   # optional, cargo-mutants
```

Both scripts exit with status 1 when a check fails. When
`break_safeguards.py` says an entry no longer applies, the code it breaks
has moved: update the entry together with the change. Add an entry for each
new safeguard.

Files made by `make_hostile_files.py` are inert (no working program code),
but some names confuse other tools: delete the folder with
`rm -rf -- DIR`.
