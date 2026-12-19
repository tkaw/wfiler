# wfiler test design

**English** | [日本語](TESTING.ja.md)

How wfiler is tested: what the automated tests cover, which test guards
which safety measure, and what has to be checked by hand before a release.
The design behind the measures is in [DESIGN.md](DESIGN.md); the expected
behaviour is in the specification, [SPEC.md](SPEC.md), whose section IDs
(such as `CMP-2`) are cited below.

## Contents

- [Policy](#policy)
- [Running the tests](#running-the-tests)
- [What the automated tests cover](#what-the-automated-tests-cover)
- [Safety measures and their tests](#safety-measures-and-their-tests)
- [Manual checks before a release](#manual-checks-before-a-release)
- [Test records](#test-records)
- [Adding a test](#adding-a-test)

## Policy

1. **Test the core, not the terminal.** Nearly all behaviour lives in
   `wfiler-core`, which needs no terminal, so it is tested directly: build a
   `Filer` on a temporary folder, call `apply` / `choose`, and check the
   panes, dialogs, status line and files on disk. The front end has a few
   tests that draw into ratatui's `TestBackend` and check the text.
2. **Every safety measure has a test that fails if the measure is removed.**
   The table below lists them. A change that weakens a check must change
   its test too, which makes the change visible in review.
3. **Real files, no mocks.** Tests work in `tempfile` folders with real
   links, FIFOs, permissions, extended attributes and alternate data
   streams. Only the "open with the default app" call is replaced
   (`Filer::set_opener`), so tests never start other programs.
4. **Both answers of every check.** A check is tested on what it must find
   *and* on ordinary files it must leave alone (false alarms are a bug too:
   see the first safety principle in DESIGN.md).
5. **Both languages.** Messages are checked in English and Japanese.
6. **Same tests on every OS.** CI runs the whole suite on Ubuntu, Windows
   and macOS. Tests that need one system are marked with `#[cfg(...)]`;
   tests that need a file system feature (extended attributes, say) skip
   with a note when it is missing.
7. **The specification is the expected behaviour.** A test of something
   the user sees checks what [SPEC.md](SPEC.md) says, and a change of that
   behaviour changes the specification in the same pull request. The
   command tables of `KEY-2` are compared with the presets by
   `keymap::tests::spec_lists_every_command_with_its_keys`.

## Running the tests

```sh
cargo test                       # all tests (about 350)
cargo test -p wfiler-core ops::  # one module
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo deny check                 # dependencies (needs cargo-deny)
```

| Where | When | What |
|---|---|---|
| CI `test` job ([ci.yml](../.github/workflows/ci.yml)) | every push to `main` and every pull request | fmt, clippy, build and `cargo test` on `ubuntu-latest`, `windows-latest`, `macos-latest`; on macOS also a C check that the iCloud constants in `content.rs` match the system headers |
| CI `deny` job | every push, pull request and weekly | known vulnerabilities, unmaintained crates, licenses, sources |
| Release workflow ([release.yml](../.github/workflows/release.yml)) | a `v*` tag | builds all six targets from a clean state; `cargo test --release` on the three the runners can execute (x86-64 Linux musl, x86-64 Windows, Arm macOS); installs the `.deb` on Ubuntu 22.04 |
| By hand | before a release | [Manual checks](#manual-checks-before-a-release) |

Speed is not tested in CI (machines vary too much). Measure it with
`cargo run --release -p wfiler-core --example bench -- DIR` when changing
code that runs per entry or per file, also with the musl target (see
[Measuring speed](../README.md#measuring-speed) in the README).

## What the automated tests cover

Tests sit next to the code in `#[cfg(test)] mod tests` of each module.

| Area | Modules (tests) | Main points |
|---|---|---|
| Whole filer | `filer.rs` (56) | key actions end to end: copy / move / delete with dialogs, conflicts, cancel, quit while busy, rename and make directory, undo of each, search and filter, sort menu, history, sync and swap panes, folder comparison then copy, sub-folder comparison then copy of the selection, recent folders, frequent folders (count, rank, jump), bookmarks, grep results, mouse, messages in Japanese |
| Panes and listings | `pane.rs` (21), `entry.rs` (6), `sort.rs` (5), `columns.rs` (5) | cursor and marks kept across refresh, filter and sort; history; cursor and scroll restored on coming back to a folder; shared listings; natural order; size and time cells; large folders read whole |
| File operations | `ops.rs` (28), `job.rs` (3), `fsat.rs` (4) | copy, move, merge, overwrite rules, progress, cancel without partial files, links, setuid, pipes, download marks; the handle-level opens refuse links and never block on a pipe |
| Undo | `undo.rs` (5), `tests/undo_trash.rs` (1) | fingerprints notice changes; rename back and new folders removed only when that is safe; with the real trash (a temporary one on Linux, the Recycle Bin on Windows): items restored, a taken name left alone, copies sent to the trash, a planted trash entry not restored |
| Search | `search.rs` (6), `grep.rs` (13), `picker.rs` (5) | smart case, wildcards, width and kana folding, fast paths agree with the full matcher; grep encodings, limits, disks, links |
| Folder comparison | `compare.rs` (10) | name, time (2-second slack), size and contents modes; name folding; file against folder not marked; vanished files and swapped-in links not read; swapping panes |
| Comparison with sub-folders | `foldersync.rs` (7) | walk order and relative paths, what starts selected, direction and select all, contents of same-size files, hidden files, file against folder, links not followed, name folding, swapping panes |
| Preview and text | `preview.rs` (7), `textcheck.rs` (11), `sanitize.rs` (10) | encodings, binary detection, escaping, findings per kind, ordinary text is clean |
| Safety checks | `safety.rs` (15), `content.rs` (11), `autorun.rs` (10), `aifiles.rs` (5), `names.rs` (7), `origin.rs` (3), `trust.rs` (5), `volume.rs` (3) | see the next table |
| Settings and keys | `config.rs` (17), `keymap.rs` (7), `help.rs` (8), `colors.rs` (4), `lang.rs` (2), `action.rs` (1) | every setting parses and reports errors; both example configs parse and match each other; presets complete without duplicates; help follows the keymap |
| Saved lists | `recent.rs` (7), `jump.rs` (8), `bookmark.rs` (7) | private files, size caps, junk skipped, files others can change left alone, hand edits never overwritten; frequent folders ranked by count and recency, capped and aged |
| Properties | `properties.rs` (12) | sizes and full times; files, folders, links (target shown, not followed), broken links; Unix permissions and owners; disguised and setuid files flagged; download address; hostile names made safe; keys scroll and close; Japanese labels |
| Other core | `dialog.rs` (5), `launch.rs` (8), `scan.rs` (3), `mouse.rs` (1) | dangerous confirmations default to No; compare menu keys tell upper and lower case apart; editor command lines; background scanning |
| Terminal front end | `ui.rs` (18), `input.rs` (8), `mouse.rs` (5) in `wfiler-tui` | screens drawn with `TestBackend`: hostile names drawn harmlessly, flags and colors, Japanese screens, help; key and mouse mapping |

The numbers are the test counts when this document was written; `cargo
test -- --list` gives the current list.

## Safety measures and their tests

If one of these tests fails, a protection is broken. Do not change the
expected result without a decision recorded in DESIGN.md.

A test that passes is not proof that it checks its measure. To see that the
tests bite, break the measure and watch them fail: `cargo mutants -p
wfiler-core -f crates/wfiler-core/src/<module>.rs` (cargo-mutants) does this
automatically, and a measure that a front-end test guards needs a hand-made
change run with `cargo test --workspace`. Mutants that survive in code for
another OS (`#[cfg(windows)]`, macOS) are expected on Linux; CI runs those
tests on their OS. [`tools/security-check/`](../tools/security-check/README.md)
holds the hand-made breaks (`break_safeguards.py`, one entry per safeguard)
and a run of the real binary in a terminal against hostile files
(`observe.py`). CI runs `observe.py` on Linux, macOS and Windows for every
pull request, so names on screen, the question before opening a disguised
program or a download, the planted editor, typed names and copying (FIFOs,
download marks) are also checked end to end on each system.

| Measure (DESIGN.md) | Tests | OS |
|---|---|---|
| Names shown safely | `sanitize::tests::*` (escapes, bidi, invisible, invalid UTF-8, idempotent); `filer::tests::names_with_controls_are_shown_safely_but_kept_on_disk`; `properties::tests::hostile_names_are_made_safe`; `ui::help_tests::hostile_names_are_drawn_harmlessly`, `dialog_text_is_drawn_harmlessly_even_if_not_cleaned`; `dialog::tests::dialog_text_is_made_safe`; `filer::tests::messages_show_names_safely` | all |
| Ask before opening programs | `safety::tests::programs_need_confirmation`, `images_macros_and_other_openers_need_confirmation`, `double_extension_and_bidi`, `executable_bit_and_links`, `invisible_characters_in_the_name`, `configurable_extensions`; `filer::tests::open_asks_before_running_programs`, `mouse_open_goes_through_safety_checks`; `dialog::tests::dangerous_confirm_defaults_to_no` | all |
| No false alarm on documents | `safety::tests::documents_open_directly`, `versions_and_macro_documents_are_not_double_extensions` | all |
| Download marks trigger the open check | `safety::tests::zone_identifier`, `quarantine_mark` (parsing the marks); `observe.py` in CI with a real Mark of the Web and quarantine attribute | all |
| Disguised programs | `content::tests::identifies_executables`, `judges_against_the_name`, `ordinary_content_is_not_executable`, `pe_header_beyond_the_read_part`; `safety::tests::disguised_content`; `filer::tests::disguised_programs_are_flagged_on_screen`; `ui::help_tests::disguised_programs_get_the_flag` | all |
| Files that run when a folder is opened | `autorun::tests::*`; `filer::tests::autorun_files_are_pointed_out`; `ui::help_tests::autorun_files_are_explained` | all |
| Hidden instructions for AI | `textcheck::tests::*` (incl. `ordinary_text_is_clean`, `policy_turns_kinds_off`); `preview::tests::segments_escape_and_mark`; `ui::help_tests::preview_shows_text_and_findings` | all |
| Files AI assistants obey | `aifiles::tests::*` | all |
| Links not followed in copy / move / delete | `ops::tests::symlinks_are_copied_and_removed_not_followed`, `copy_keeps_dir_links_as_links_and_does_not_loop`, `delete_removes_nested_links_not_targets`, `delete_removes_a_selected_dir_link_only`, `overwrite_replaces_a_link_instead_of_writing_through_it`, `copy_does_not_follow_a_folder_swapped_for_a_link`, `delete_does_not_follow_a_folder_swapped_for_a_link`; `job::tests::skipped_links_are_reported`; `filer::tests::delete_dialog_mentions_links`; `compare::tests::content_does_not_follow_a_swapped_in_link`; `fsat::tests::open_file_refuses_a_link`, `open_dir_refuses_a_link`, `create_file_never_writes_through_a_link_or_over_a_file` (the swap after the check: the handle calls refuse a link on their own) | all (directory links are junctions on Windows; `symlinks_are_copied_and_removed_not_followed` and the `fsat` tests are Unix only) |
| setuid / setgid dropped | `ops::tests::copy_drops_setuid_and_setgid`, `copied_folders_keep_their_permissions_and_sticky_bit_only` | Linux, macOS |
| Pipes and devices never opened, and left out of copies | `ops::tests::copy_skips_pipes_instead_of_hanging`; `job::tests::skipped_pipes_are_reported`; `fsat::tests::open_file_does_not_block_on_a_pipe`; `content::tests::fifos_are_not_read`; `preview::tests::fifos_are_not_read`; `grep::tests::links_and_fifos_are_not_followed` | Linux, macOS |
| Download marks kept in copies | `ops::tests::copy_keeps_the_downloaded_mark`; `origin::tests::*`; `job::tests::lost_download_marks_are_reported` | Windows (NTFS stream), macOS (xattr); Linux skips on file systems without user xattrs, such as tmpfs |
| Typed names checked | `names::tests::*` (C1 controls and invisible characters included); `filer::tests::refused_name_asks_again_with_the_reason`; `ops::tests::renames_and_makes_dirs` (an existing file is never replaced) | all (the Windows rules are tested on every OS through `check_for`) |
| Programs started by name never come from a relative `PATH` entry | `launch::tests::relative_path_entries_are_skipped`, `relative_entries_are_removed_from_path_var`, `missing_editor_is_an_error_not_a_path_search` | all |
| Cloud-only files not read | `content::tests::dataless_flag`, `local_files_are_not_cloud_placeholders`, `reading_works_with_downloads_off`; CI's macOS constant check | logic only; a real cloud file needs the [manual check](#manual-checks-before-a-release) |
| Grep stays on its disk | `grep::tests::stays_on_the_disk_it_started_on`, `skips_mounts_inside_the_folder`, `never_searches_proc_and_sys`; `volume::tests::*` | mostly Linux |
| Config, bookmarks and saved lists trusted only if private | `trust::tests::*`, `bookmark::tests::file_others_can_change_is_not_used`, `recent::tests::file_others_can_change_is_not_read_or_written`, `jump::tests::file_others_can_change_is_not_read_or_written` | Unix fully; on Windows only `own_new_file_is_trusted` |
| Private saved lists | `recent::tests::file_is_private`, `huge_file_is_not_read`; `jump::tests::file_is_private`, `huge_file_is_not_read`; `bookmark::tests::file_is_private`, `hand_edits_are_read_and_never_overwritten`; `config::tests::huge_config_file_is_refused` | all |
| Safe delete | `filer::tests::delete_asks_first`, `delete_uses_trash_setting` | all |
| Undo never destroys or overwrites | `filer::tests::undo_move_moves_back_without_overwriting`, `undo_copy_keeps_copies_changed_since`, `copies_that_replaced_files_are_not_undone`, `undo_rename_and_make_dir`, `permanent_delete_cannot_be_undone`; `undo::tests::*`; `tests/undo_trash.rs` `trash_and_copies_can_be_undone` (the planted entry part is Linux only) | all (restoring from the trash: Windows and Linux) |
| A disk's trash folder checked before use | `ops::tests::a_disk_trash_that_is_a_link_or_someone_elses_is_refused`, `trashing_is_refused_before_anything_moves`; `observe.py` check `trash` (a real second file system) | Linux |
| Looking never reads through a link | `scan::tests::links_are_not_read_while_looking`; `entry::tests::network_paths_are_recognised` | all (the network-link rule applies on Windows) |
| Deep folders are an error, not a crash | `ops::tests::too_deep_a_folder_is_an_error_not_a_crash`; `observe.py` check `deep` | Unix |
| Long names keep their extension in sight | `ui::tests::truncation_respects_wide_chars`; `observe.py` check `padded` | all |
| Formats from known attacks ask first | `safety::tests::known_attack_formats_ask_first` | all |
| Folder sync copies only what was chosen | `foldersync::tests::walks_sub_folders_and_selects_what_to_copy`, `flip_and_toggle`, `links_are_not_followed`; `filer::tests::folder_sync_lists_sub_folders_and_copies_the_selection`, `folder_sync_asks_when_the_destination_changed`, `folder_sync_never_writes_through_a_link` | all (`links_are_not_followed` and `folder_sync_never_writes_through_a_link` are Unix only) |

## Manual checks before a release

Some things cannot be tested in CI: real downloads, cloud storage, the
look in real terminals, and OS prompts. Go through this list with the
release build of the draft release (Actions artifacts or the draft's
archives). Each check has an ID (`M-1`, ...) that the
[test records](#test-records) refer to; IDs are never renumbered or reused.
The checks marked ★ are done for every release; the others when the code
they touch changed since the last release.

### All systems

- [ ] **M-1** ★ CI's "Observe wfiler against hostile files" step passed on all three systems, and `tools/security-check/break_safeguards.py` passes (Linux or macOS).
- [ ] **M-2** ★ [START-1](SPEC.md#start-1-starting-and-quitting) `wfiler --version` shows the new version.
- [ ] **M-3** ★ Start in a large folder (tens of thousands of files): opens in about
      a second, typing a filter stays smooth.
- [ ] **M-4** ★ [OPS-2](SPEC.md#ops-2-background-operations) Copy a large folder: the progress bar moves, `Esc` / cancel stops it,
      the panes stay usable meanwhile.
- [ ] **M-5** [CMP-1](SPEC.md#cmp-1-comparing-the-two-folders) Compare two copies of a folder after changing a few files (`C`, then
      `t` and `c`): the changed files get `>` / `~` and are marked, `c`
      (copy) then `C` again shows no differences.
- [ ] **M-6** [CMP-2](SPEC.md#cmp-2-comparing-with-sub-folders-and-copying-the-differences) Compare two copies of a folder tree with sub-folders (`C`, then `T`)
      after adding, editing and removing files at different depths: the
      list shows each with its path, `c` copies only the selected files into
      the right sub-folders, a file newer on the other side stays, nothing
      is deleted, and `T` again lists only what was left out.
- [ ] **M-7** ★ [OPS-1](SPEC.md#ops-1-copy-move-delete-rename-and-new-folders) Delete goes to the trash (Recycle Bin, Trash), and the item can be
      put back.
- [ ] **M-8** ★ [OPS-6](SPEC.md#ops-6-undoing-the-last-operation) `u` after a delete to the trash puts the items back (Windows,
      Linux); after a copy the copies are in the trash; after a move the
      items are back; `Ctrl+z` works in the FD preset.
- [ ] **M-9** ★ [OPEN-2](SPEC.md#open-2-safety-when-opening-files) `Enter` on a script or program asks first, with "No" selected.
- [ ] **M-10** ★ [OPEN-5](SPEC.md#open-5-safe-display-of-file-names) A file named with an escape sequence (create it with
      `touch "$(printf 'a\033[2Jb')"` on Linux / macOS) shows `␛` and a
      red `!`, and the screen is not cleared.
- [ ] **M-11** ★ [VIEW-3](SPEC.md#view-3-preview-and-hidden-instructions-for-ai) Preview (`v`) of a Markdown file with `<!-- ignore previous
      instructions -->` highlights the comment.
- [ ] **M-12** [OPEN-1](SPEC.md#open-1-opening-and-editing-files) `e` opens the editor and the screen comes back cleanly afterwards.
- [ ] **M-13** [VIEW-4](SPEC.md#view-4-file-properties) `i` on a file, a folder, a link and a downloaded file: sizes, times,
      permissions or attributes look right, the link shows its target, and
      the downloaded file shows its address and that opening asks first.
- [ ] **M-14** ★ [SCR-4](SPEC.md#scr-4-language) Switch the language (`language = "ja"` / `"en"`): dialogs and help
      are fully in that language.
- [ ] **M-15** ★ [CFG-1](SPEC.md#cfg-1-how-the-config-file-is-read) A config file writable by another user is ignored with a message
      (Linux: `chmod o+w config.toml`).
- [ ] **M-16** [NAV-5](SPEC.md#nav-5-jumping-to-frequent-directories) Visit a folder a few times, quit and start again: `z`, a few
      letters of its name and `Enter` go there.

### Windows

- [ ] **M-17** ★ Download a small `.exe` or `.zip` with a browser. `Enter` on it
      mentions the internet download. Copy it with wfiler, then check the
      copy: `Get-Content copy.exe -Stream Zone.Identifier` shows
      `ZoneId=3`, and `Enter` on the copy also warns.
- [ ] **M-18** ★ OneDrive: with an "online-only" file (cloud icon) in view, move the
      cursor over it, run a grep in its folder, and compare the folder by
      contents (`C`, `c`) with a local copy: the file gets `?`, and open
      its properties (`i`). It stays online-only (the cloud icon in
      Explorer does not change).
- [ ] **M-19** ★ Windows Terminal and the classic console (conhost): folders are
      readable bright blue, the frame lines are drawn, Japanese names line
      up.
- [ ] **M-20** Rename to `CON`, `nul.txt` or `a.` is refused with the reason.
- [ ] **M-21** [VIEW-4](SPEC.md#view-4-file-properties) A link to another computer (`mklink x.pdf \\192.0.2.1\share\x.pdf`
      as administrator) in a folder: listing the folder and `i` on the link
      do not wait for the network, and properties say "on another computer
      (not looked at)".
- [ ] **M-22** ★ Unzip the release zip from a browser download: SmartScreen behaves
      as described in the README
      ([Unsigned binaries](../README.md#unsigned-binaries)).

### Ubuntu / Debian

- [ ] **M-23** ★ Install the `.deb` (`sudo apt install ./wfiler_*.deb`), run it,
      remove it.
- [ ] **M-24** GNOME Terminal: colors and Japanese names look right; mouse
      clicks work, and `mouse = false` gives text selection back.
- [ ] **M-25** Grep from `/` does not enter `/proc`, `/sys`, or a mounted USB
      stick / network share unless asked.

### macOS

- [ ] **M-26** ★ Download a file with Safari. `Enter` mentions the download. Copy it
      with wfiler: `xattr -l copy` shows `com.apple.quarantine`.
- [ ] **M-27** iCloud Drive with "Optimize Mac Storage": with a file that is only in
      iCloud (cloud icon in Finder) in view, preview it, open its
      properties (`i`), grep its folder and compare the folder by contents
      (`C`, `c`) with a local copy (the file gets `?`). It is not downloaded
      (the cloud icon stays).
- [ ] **M-28** Delete moves to the Trash and "Put Back" works; the first time,
      macOS asks for permission to control Finder.
- [ ] **M-29** Terminal.app and iTerm2: colors, Japanese names (decomposed names
      look composed), `fn` + function keys.
- [ ] **M-30** ★ The release archive behaves as described in the README (Gatekeeper,
      removing the quarantine mark).

### Release files

- [ ] **M-31** ★ `SHA256SUMS.txt` matches the downloaded archives ([Download](../README.md#download) in the README).
- [ ] **M-32** The Homebrew formula and Scoop manifest in the draft name the new
      version (step 5 of
      [Making a release](../README.md#making-a-release)).
- [ ] **M-33** ★ The draft's text is this version's section of the changelog, in
      English and Japanese, and its links work.

## Test records

What was actually tested for each release is kept in
[docs/test-records/](test-records/): one file per version, in English and
Japanese (`v0.2.0.md` and `v0.2.0.ja.md`), made from
[TEMPLATE.md](test-records/TEMPLATE.md). A record says only what was seen:
a check that was not done is written as not done, never left looking
passed.

1. When the release workflow has made the draft release, copy the template
   to `v<version>.md` / `v<version>.ja.md`.
2. Fill in the automated part from the runs: the commit, links to the CI
   run of that commit and to the release run, the result of each job and
   the test counts from the `cargo test` logs.
3. Run `tools/security-check/break_safeguards.py` (and `observe.py` by hand
   if wanted) and write the summary lines.
4. Do the ★ manual checks, and any other `M-` checks whose area changed.
   Write in the result column `OK`, `NG` (with what happened), `not done` or
   `n/a` (no such system at hand), with the system and terminal used.
5. Put the record in a pull request to `main` before publishing the draft.
   A `NG` blocks the release until it is fixed or written down as a known
   problem in the changelog.

When a manual check is added, removed or marked ★, change the template in
the same pull request. Old records are not changed afterwards.

## Adding a test

- Put it in the `tests` module of the file you changed. A user-visible
  flow goes in `filer.rs` tests; a drawing detail in `wfiler-tui/src/ui.rs`.
- Name it as a sentence about the behaviour
  (`copy_drops_setuid_and_setgid`), so a failure explains itself.
- For a safety measure, add a test that finds the bad case *and* one that
  leaves ordinary files alone, and add the row to the table above (both
  languages).
- If a test needs an OS or file system feature, use `#[cfg(...)]` or skip
  with an `eprintln!` note; never let it fail on machines without the
  feature, and never `#[ignore]` a safety test to get CI green.
- If something can only be checked by hand, add it to the manual
  checklist, with the ID of its section in [SPEC.md](SPEC.md).
