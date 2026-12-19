# wfiler design

**English** | [日本語](DESIGN.ja.md)

This document explains how wfiler is put together and, above all, *why*.
It is for anyone who changes the code: the maintainer later on, a
contributor, or an AI assistant working in the repository. What each
feature does for the user is in the [specification](SPEC.md); how it is
tested is in [TESTING.md](TESTING.md).

## Contents

- [Goals](#goals)
- [Structure: core and front end](#structure-core-and-front-end)
- [Main mechanisms](#main-mechanisms)
- [Safety policy](#safety-policy)
- [Decision record](#decision-record)
- [Keeping this document current](#keeping-this-document-current)

## Goals

wfiler is a two-pane file manager for the terminal that runs on Windows,
Linux (Ubuntu first) and macOS.

1. **Keep the PC as safe as possible without making file management less
   convenient.** This is the concept that decides most trade-offs below.
   Ordinary files must never be slowed down or nagged about; what is unusual
   is pointed out, and a step that could run something is asked about first.
2. **Light and fast.** A single small binary (about 2 MiB), quick start, and
   large folders (200,000 entries) that stay usable.
3. **Keyboard first.** One-key commands in the style of the FD file manager,
   with every key replaceable in a config file.
4. **Cross-platform behaviour that matches each OS**: the Recycle Bin and
   the Mark of the Web on Windows, the Trash and quarantine on macOS, the
   XDG folders on Linux.

## Structure: core and front end

```
crates/
  wfiler-core/   everything that is not drawing or reading the terminal
  wfiler-tui/    the terminal front end (ratatui + crossterm), the `wfiler` binary
```

**Why split it.** A GUI front end may come later. Anything a GUI would also
need (the panes, the file operations, every safety check, the dialogs and
their texts in both languages) lives in `wfiler-core`, which does not depend
on any terminal library. `wfiler-tui` only turns key and mouse events into
core calls and draws the core's state.

**Rules for the split**

- The core never prints, never reads stdin and never knows the screen size.
  It gets a page height as an argument where it needs one.
- A question to the user is a [`Dialog`](../crates/wfiler-core/src/dialog.rs)
  value, not a call into the UI. The front end shows it and answers with
  `Filer::choose`.
- Text for the user comes from the core in the chosen language
  ([`lang.rs`](../crates/wfiler-core/src/lang.rs)); the core has no global
  state, so every function that makes text takes the `Lang`.
- A color is a name or a number in the core
  ([`colors.rs`](../crates/wfiler-core/src/colors.rs)); the front end turns it
  into its own color type.
- Where files live (config, recent list, bookmarks) is decided by the front
  end; the core reads and writes the paths it is given.
- `ui.rs` draws as a pure function of the core state, and records where
  things were drawn (`HitMap`) so a mouse click can be mapped back.

**Flow of one key press**

```
crossterm event ─► input.rs ─► KeyChord ─► Keymap ─► Action ─► Filer::apply ─► Outcome
                                                                     │
                     ui::draw(frame, &Filer) ◄── state changed ◄─────┘
```

`main.rs` runs one loop: `Filer::tick` collects results from background
threads, the screen is drawn, and the next event is read with a timeout
(100 ms while something runs in the background, 500 ms otherwise). An
`Outcome` asks the front end for things only it can do: quit, show help,
or hand the terminal to the editor.

## Main mechanisms

### Panes and listings ([`pane.rs`](../crates/wfiler-core/src/pane.rs), [`entry.rs`](../crates/wfiler-core/src/entry.rs))

[`Filer`](../crates/wfiler-core/src/filer.rs) owns two `Pane`s, the active
side, the status line, the open dialog and the background workers. A pane
holds its directory, the listing, cursor, marks, filter, sort order and
history.

- The listing is an `Arc<Vec<Entry>>`. Two panes on the same folder share
  one listing, and every change of the listing bumps a `generation` number
  so background checks know when their results are stale.
- On Linux a folder is read with large `getdents64` calls into one buffer,
  and the threads that `stat` the entries allocate nothing. The release
  build uses musl, whose allocator is slow under contention, so this keeps
  200,000 entries at about 0.4 s. Other systems use `std::fs::read_dir`.
- Filtering and sorting keep the cursor, the marks and the filter where the
  user expects them; a change of directory clears the filter.
- When a pane leaves a directory it notes the entry under the cursor and
  the scroll offset (the last 200 directories, in memory only), and puts
  them back when it returns there by any route. A name the move asks for
  (the folder come from, a history entry) wins over the note.

### Sorting, columns and mouse ([`sort.rs`](../crates/wfiler-core/src/sort.rs), [`columns.rs`](../crates/wfiler-core/src/columns.rs), [`mouse.rs`](../crates/wfiler-core/src/mouse.rs))

- Each pane keeps its own sort key (name, extension, size, time), order
  and "folders first" choice. Names sort naturally: digits compare as
  numbers (`file2` before `file10`) and case is ignored.
- The size and time cells have a fixed width, so a front end only pads the
  name. When a pane is narrow, `columns::fit` drops the columns listed last
  first; the name always keeps a minimum width.
- The core does not know where a click landed. The front end works that out
  from where it drew things (the `HitMap` that `ui.rs` records) in
  `wfiler-tui/src/mouse.rs`, and calls `Filer::click`, `Filer::click_mark` or `Filer::scroll`. A double
  click becomes `Action::Open`, so it asks the same safety questions as the
  keyboard.

### Keys and settings ([`keymap.rs`](../crates/wfiler-core/src/keymap.rs), [`config.rs`](../crates/wfiler-core/src/config.rs), [`action.rs`](../crates/wfiler-core/src/action.rs), [`help.rs`](../crates/wfiler-core/src/help.rs))

- Every user command is an `Action`. Keys are written as text (`"Ctrl+q"`,
  `"F5"`, `"C"` for Shift+c) and map to actions through a `Keymap`.
- Two presets, `fd` (default) and `vim`. The config file picks a preset and
  overrides single keys; binding a key to a new action removes it from the
  old one. Tests check that each preset binds every action and no key twice.
- The help screen is built from the live keymap, so it always shows the
  keys in effect. Its groups are listed in `help.rs`, and a test fails if
  an action is in no group or in two.
- The config is TOML. `docs/config.example.toml` and its Japanese version are
  parsed by the tests, so the examples cannot drift from the code.
- The config can name the editor and turn checks off, so it is only read if
  no other user can change it ([`trust.rs`](../crates/wfiler-core/src/trust.rs),
  see [Safety policy](#safety-policy)).

### Background work

Anything that can be slow runs on its own thread, so a slow network drive
or a big copy never freezes the screen. The UI thread only polls.

| Worker | Module | What it does |
|---|---|---|
| Job | [`job.rs`](../crates/wfiler-core/src/job.rs), [`ops.rs`](../crates/wfiler-core/src/ops.rs) | copy, move, delete, and undoing a copy or move; publishes `Progress`, can be cancelled, sends "overwrite?" questions back and waits for the answer |
| Scanner | [`scan.rs`](../crates/wfiler-core/src/scan.rs) | reads the first bytes of files on screen for the disguise and auto-run checks |
| Preview | [`preview.rs`](../crates/wfiler-core/src/preview.rs) | reads the start of the file under the cursor and runs the hidden-text check |
| Grep | [`grep.rs`](../crates/wfiler-core/src/grep.rs) | searches file contents and streams matching lines back |
| Compare | [`compare.rs`](../crates/wfiler-core/src/compare.rs) | reads same-size files on both sides to compare their contents, streams the differences back, can be stopped |
| Folder sync | [`foldersync.rs`](../crates/wfiler-core/src/foldersync.rs) | walks both folder trees side by side, reads same-size files when comparing contents, streams the files that differ back, can be stopped |

Only one job (copy, move or delete) runs at a time; the panes stay usable
while it runs. `ops.rs` does not ask questions: `job.rs` decides with the
user beforehand, and `ops.rs` reports progress and stops when asked.
`panic = "unwind"` is kept in release builds so that a bug in one of these
threads ends only that thread.

### Search, filter and grep ([`search.rs`](../crates/wfiler-core/src/search.rs), [`grep.rs`](../crates/wfiler-core/src/grep.rs))

One `Matcher` serves the incremental search, the filter, the directory lists
and grep: substring or wildcards, smart case, full / half width, composed /
decomposed, hiragana = katakana. An ASCII fast path is tested to agree with
the full matcher. Grep decodes text like the preview (UTF-8, UTF-16,
Shift_JIS, EUC-JP, ISO-2022-JP), reuses one buffer, skips binary and large
files, and stays on the disk it started on.

### Folder comparison ([`compare.rs`](../crates/wfiler-core/src/compare.rs))

`C` matches the two panes' shown entries by name (case-insensitive on
Windows and macOS, NFC on macOS) and records per side how each differs:
only here, newer / older (2-second slack for FAT), different size or
contents, file against folder, not checked. What is worth copying to the
other side is marked, so compare then copy syncs one level. Sub-folders
are not entered. Names, times and sizes come from the listing already in
memory, so this is instant even for large folders; only the contents mode
reads files, in the background, through the directory handles of
`fsat.rs` (no link followed) and never reading cloud-only files. The result
belongs to the two listings: when either is read again it is dropped.

### Folder comparison with sub-folders ([`foldersync.rs`](../crates/wfiler-core/src/foldersync.rs))

`T`, `S` and `C` in the compare menu walk both folder trees side by side on
a background thread, folder by folder, matching names as above. The result
is a list of files with their path below the two folders, not marks, since
a mark can only be on an entry of the open folder, and marking a sub-folder
would copy it whole and overwrite newer files on the other side. The list
is the selection: files only on the source side or newer there start
selected, files newer on the other side do not, and files only on the
other side cannot be selected (nothing is deleted).

Copying hands the selected (source, destination) pairs to the same job as
any copy (`Job::start_sync`). For each file it opens the folders on the way
from the destination root with the `fsat.rs` handles, making the missing
ones and refusing a link or a file where a folder should be
(`ops::prepare_dest`), then copies with the usual routine (download mark,
times, no setuid). A destination that was older when compared is replaced
without another question only if it is still not newer than the source;
anything else goes through the usual "overwrite?" question.

The walk never follows links, keeps each side on its disk, skips system
file systems and cloud-only folders, and leaves such a folder out on both
sides, so its files never look missing. It stops at 100,000 files.

### Preview ([`preview.rs`](../crates/wfiler-core/src/preview.rs), [`textcheck.rs`](../crates/wfiler-core/src/textcheck.rs))

The preview reads at most `max_kib` from the start of a regular file and
turns each line into segments: control and invisible characters become
visible stand-ins, and each segment says which finding it belongs to so the
front end can highlight it. Nothing from a file reaches the terminal
unescaped.

### Directory lists ([`picker.rs`](../crates/wfiler-core/src/picker.rs), [`recent.rs`](../crates/wfiler-core/src/recent.rs), [`jump.rs`](../crates/wfiler-core/src/jump.rs), [`bookmark.rs`](../crates/wfiler-core/src/bookmark.rs))

The recent folders, the frequent folders and the bookmarks share one list
screen (`Picker`). The frequent folders (`FrequentDirs`) keep a visit count
and the last visit time per path and rank them like `zoxide` (count times
a weight for how recent; aging when the counts add up past 10,000); the
picker narrows them by space-separated words and puts those whose own name
holds the last word first. All three files are private (0600 in a 0700
folder on Unix), replaced atomically and read with a size cap, and only if
no other user can change them (`trust.rs`): a planted entry could send you
somewhere else. A recent or frequent list that fails that check is used for
the session only and its file is left alone. The bookmarks file can be edited by hand: it is read
again when it changed on disk, and never written while it has an error, so
a hand edit is never lost.

### Opening and editing ([`launch.rs`](../crates/wfiler-core/src/launch.rs))

A file opens in its default app detached from the terminal. The editor runs
in the foreground while the front end suspends the TUI. Program and file
name are passed as separate arguments; no shell ever sees a file name.
At start, `main.rs` drops relative entries (`.`, empty) from the process's
`PATH` (`launch::absolute_path_var`), so every program started by name,
the opener's `xdg-open` included, comes from an absolute folder. An editor
that is not found is reported, never handed to the OS to search again.

### Properties ([`properties.rs`](../crates/wfiler-core/src/properties.rs))

`Properties::inspect` gathers the properties of one entry once, when the
screen opens: general facts, times, OS attributes and a safety section. The
safety section runs the same `safety::assess` as opening, so it always
says exactly what `Enter` would ask and why, plus the auto-run and AI-file
findings and the download address from the origin marks. It uses
`symlink_metadata` and `read_link`, so a link is described, not followed;
a cloud-only file gets only its metadata. Every name, path and address is
sanitized in the core, so a front end only draws rows (`PropLine`) and
wraps long values. Folder sizes are not counted: that would walk the whole
tree on the UI thread.

### Undo ([`undo.rs`](../crates/wfiler-core/src/undo.rs))

`Filer` keeps one `Record` of the last copy, move, move to the trash,
rename or new folder, in memory only. The job reports what it did in its
`Summary` (each item made, how many replaced an existing item, and for the
trash the place, the time and on Unix the device and inode of each item);
`Filer` turns that into the record when the job ends. An operation that
changed nothing keeps the record before it; deleting permanently and folder
sync leave a record that says they cannot be undone.

Undo asks first, then does the opposite with the same safe tools: the
copies go to the trash through a job that first compares each copy with a
fingerprint taken right after it was made (number of files and folders,
bytes, newest file time), and a move goes back through a move job whose
overwrite answer is fixed to "skip". Renames and new folders are undone on
the UI thread (one rename, a few empty folders). Restoring from the trash
uses `trash::os_limited` (Windows, freedesktop.org), after checking that
the entry is the item wfiler sent (place, time window and, on Linux, the
inode of the stored file), the name is free and the folder is still the
same real folder. macOS has no such interface, so there undo says to use
the Finder.

## Safety policy

### Principles

1. **Do not get in the way of ordinary files.** A check that warns about
   everyday files trains people to click "yes". Checks look only at
   well-known names in meaningful places, judge by content where they can,
   and stay silent otherwise.
2. **Point out, ask, or refuse, in that order.** Most findings are only
   shown (a red `!`, a magenta `@`, a highlighted line). A step that could
   run code asks first, with "No" as the default. Only names that cannot be
   created safely are refused.
3. **What you see is what is there.** No file name or file content may
   control the terminal or hide what it really is.
4. **Looking never costs anything.** Browsing must not run, download, block
   or wander: no FIFOs or devices opened, no cloud-only files read, no links
   followed by the checks, no network.
5. **Operations do exactly what they say.** Copy, move and delete act on what
   the user chose, not on what a link points to, and do not drop the
   system's own protections (download marks) or add new risks (setuid).
6. **Every check is local and explains itself** in the user's language.
   Where a check could be noisy for some people, it can be turned off in the
   config, one kind at a time.

### Threats and measures

| Threat | Measure | Where |
|---|---|---|
| Escape sequences, controls, right-to-left overrides or invisible characters in a name take over the terminal or disguise the name (`fdp.exe` shown as `exe.pdf`) | Shown with visible stand-ins and a red `!` wherever a name is drawn; disk names are untouched | [`sanitize.rs`](../crates/wfiler-core/src/sanitize.rs), `ui.rs` |
| A long name hides its real extension behind padding (`invoice.pdf` + 120 spaces + `.exe`) | A name too long for its column or a dialog loses its middle, not its extension | `ui.rs` |
| Opening a program by accident ("open" runs it) | Programs, scripts, shortcuts, installers, disk images, macro documents, execute bit, double extensions, download marks: ask first, default No | [`safety.rs`](../crates/wfiler-core/src/safety.rs) |
| A program disguised as a picture or document (`cat.jpg` that is an `.exe`) | First bytes are compared with what the name promises; mismatch gets a red `!` and the open check asks | [`content.rs`](../crates/wfiler-core/src/content.rs) |
| Files that run something when their folder is opened (`autorun.inf`, `desktop.ini`/`.scf` to a remote host, `.vscode/tasks.json` on folder open, `.envrc`, Git hooks and config) | Pointed out with a one-line reason; judged by content to avoid false alarms | [`autorun.rs`](../crates/wfiler-core/src/autorun.rs) |
| Instructions hidden in text for an AI assistant (prompt injection) | Preview highlights invisible and tag characters, Markdown comments, hidden HTML, typical phrases (English and Japanese), Base64 text | [`textcheck.rs`](../crates/wfiler-core/src/textcheck.rs) |
| Files that AI assistants obey (`CLAUDE.md`, `AGENTS.md`, `.mcp.json`, ...) | Marked with `@` and a reason, by name only | [`aifiles.rs`](../crates/wfiler-core/src/aifiles.rs) |
| A folder swapped for a symlink or junction while copy / move / delete walks it | Directory handles: `openat`/`O_NOFOLLOW` on Unix; no `FILE_SHARE_DELETE` and `FILE_FLAG_OPEN_REPARSE_POINT` on Windows. Links are copied and removed as links | [`fsat.rs`](../crates/wfiler-core/src/fsat.rs), [`ops.rs`](../crates/wfiler-core/src/ops.rs) |
| A copy creates a set-user-ID program, or hangs on a FIFO / device | setuid / setgid are dropped; pipes, devices and sockets are left out of the copy and counted in the result | `ops.rs` |
| A disk's own trash folder (`.Trash-UID`, made by whoever made the disk) is a link, so "move to the trash" puts the file somewhere else, such as `~/.config/autostart` | Before trashing a file on another disk, `.Trash-UID`, `.Trash/UID` and their `files` / `info` must be real folders owned by the user, or the trash is refused (Linux); the `trash` crate does not check | `ops.rs` |
| Looking at a link reaches its target: on Windows a link to `\\server\share` makes the system connect and send the sign-in hash (NTLM) | The background checks never read through a link; the list and the properties screen do not ask about a target on another computer | `scan.rs`, [`entry.rs`](../crates/wfiler-core/src/entry.rs), `properties.rs` |
| A folder nested thousands of levels deep exhausts the stack and aborts wfiler during copy, move or delete | At most 2048 levels below the item chosen; the job thread has a 16 MiB stack | `ops.rs`, `job.rs` |
| A copy "launders" a download (wfiler copies the bytes itself) | Mark of the Web, macOS quarantine and XDG origin attributes are copied; a lost mark is reported | [`origin.rs`](../crates/wfiler-core/src/origin.rs), `job.rs` |
| A typed name that Windows treats differently (`CON`, `nul.txt`, trailing dot, `a:stream`, `C:foo`, `../x`) | Refused with the reason. The Windows rules apply on Windows; `../x`, separators, control characters (C0, DEL and C1) and the invisible or text-direction characters that the name display flags are refused everywhere | [`names.rs`](../crates/wfiler-core/src/names.rs), [`sanitize.rs`](../crates/wfiler-core/src/sanitize.rs) |
| Looking at a cloud-only file downloads it (OneDrive, iCloud Drive, File Provider) | Placeholders are recognised from metadata and never read by preview, checks, grep, folder comparison or the properties screen; on macOS the reading threads also turn off materialization | `content.rs`, `preview.rs`, `grep.rs`, `compare.rs`, `foldersync.rs`, `properties.rs` |
| Grep walks onto network shares, other disks or `/proc` | Stays on the starting disk unless asked; kernel file systems never searched | [`volume.rs`](../crates/wfiler-core/src/volume.rs), `grep.rs` |
| A folder sync overwrites newer files, deletes, or is redirected by a link on the other side | Only selected files are copied, never whole folders, never deletes; newer files on the other side start unselected; a file changed since the comparison is asked about; folders on the way are opened without following links | [`foldersync.rs`](../crates/wfiler-core/src/foldersync.rs), `job.rs`, `ops.rs` |
| Someone else edits the config to run their program as "the editor" or turn checks off | Config used only if no other user can change it (OpenSSH-style check); the same for `bookmarks.toml`, `recent.txt` and `jump.txt`; settings files over 1 MiB are not read | [`trust.rs`](../crates/wfiler-core/src/trust.rs), `config.rs`, `bookmark.rs`, `recent.rs` |
| Undo destroys or overwrites something, or "restores" a file someone planted in the trash under the user's path | Copies go to the trash and only if unchanged since; nothing is moved back over an existing name; new folders are removed only while empty; a trash entry is restored only if its place, time and (Linux) inode match the item sent, and only into the same real folder | [`undo.rs`](../crates/wfiler-core/src/undo.rs), `job.rs` |
| A file name is interpreted by a shell | No shell anywhere; arguments are passed directly | `launch.rs`, `main.rs` |
| A program planted in the folder wfiler is started from runs as the editor or as the default-app launcher (`xdg-open`) | wfiler drops relative `PATH` entries (`.`, empty) from its own environment at start, so nothing it starts by name, nor their children, is found there; an editor that is not found is an error, not a second search by the OS | `launch.rs`, `main.rs` |
| A tampered release or dependency | SHA-256 sums and provenance; cargo-deny in CI; Actions pinned to commit SHAs | `.github/workflows/` |

### Deliberate limits

- Checks inform; they are not an antivirus. A file that passes is not
  proven safe.
- `.dll`, `.dat` and extensionless programs are not "disguised": nothing
  promises they are harmless. On Linux the execute-bit check covers them.
- Build files (`Makefile`, `package.json`) are not reported as auto-run:
  they run only when asked.
- `.cab`, `.doc`, `.xls` are deliberately not in the default confirm list
  (see the decision record); the list can be replaced in the config.
- Release binaries are not code-signed (cost); checksums and provenance are
  offered instead, and the README explains the OS warnings.
- Undo keeps only the last operation, in memory. What a copy or move
  replaced is not kept, so it cannot be brought back; on macOS items cannot
  be taken back out of the trash by a program.

## Decision record

Newest last. The repository was recreated before the first release
(December 2026), and its pull requests were numbered again from #1. The
"PR" numbers in the rows before 0.1.0 are those of the earlier repository;
those pull requests are gone, and the same numbers in this repository are
other changes. The commit history kept the work itself. Later rows name no
pull request; `git log` on the file in question finds it.

| When | Decision | Why |
|---|---|---|
| Start | Rust, TUI with ratatui + crossterm | One small native binary for Windows, Linux and macOS; memory safety; no runtime |
| Start | Split into `wfiler-core` and `wfiler-tui` | A GUI may follow; keeps every rule testable without a terminal |
| Start | Two panes, FD-style keys, keys replaceable in TOML | Familiar to FD users and quick by keyboard; a `vim` preset for others |
| Start | Delete goes to the trash by default | Mistakes can be undone; `D` and a setting for permanent delete |
| PR #16 | Show names safely instead of refusing to list them | The user must still be able to see and fix such files |
| PR #18 | README in English and Japanese as separate files | Each reader gets one language; the two are kept in step |
| PR #20 | Never follow links in copy / move / delete, also against races | A folder swapped for a link must not redirect a delete |
| PR #22 | Prompt-injection check in the preview, informative only | AI assistants read files people do not; blocking would be wrong |
| PR #23 | Keep download marks when copying | Copying must not remove the OS's own warning |
| PR #24 | Support macOS too, tested in CI | Same code with small OS backends (quarantine, Trash, dataless files) |
| PR #25, #32 | Fast reading of large folders, also with musl | 200,000 entries must open in under a second on the static Linux build; no extra allocator, so no C toolchain is needed |
| PR #26 | Refuse names that Windows treats differently than they look | Such names hide data (streams), open devices or become impossible to delete |
| PR #27 | Extend the confirm list, but not to `.cab`, `.doc`, `.xls` | Common, rarely dangerous today; asking about them would be noise |
| PR #28 | cargo-deny, Actions pinned to SHAs, releases from tags as drafts | Supply-chain safety; the maintainer publishes each release by hand |
| PR #29 | Config trust check; `opt-level = "s"`; keep `panic = "unwind"` | Config can run programs; size −20 % at no speed cost; a thread panic must not close wfiler |
| PR #31 | No paid code signing for now; checksums and provenance instead | Cost versus benefit for a small project |
| PR #33 | Grep stays on its starting disk | Avoid slow or surprising network and system file systems |
| PR #34 | Never read cloud-only files when only looking | Looking must not download |
| PR #37 | Folders in bright blue by default, colors configurable | Plain blue is unreadable on the default Windows console |
| PR #39 | `.deb` packages for Ubuntu and Debian | The usual way to install on the main Linux target |
| PR #43 | Folder comparison marks what to copy, one level only, `C` in both presets | Compare then copy is the common sync; a recursive compare would be slow and harder to read, so it is left for later |
| PR #44 | Comparison with sub-folders as a list of files to pick and copy (`T` / `S` / `C` in the compare menu), one way, no deletion | Marking a sub-folder would copy it whole over newer files; a list shows each file and its direction before anything is written |
| 0.1.0 | Release text from CHANGELOG.md and CHANGELOG.ja.md, required for every release | Readers in both languages see what changed; generated notes would only list pull requests |
| After 0.1.0 | Trust check and 1 MiB cap for `bookmarks.toml` too; editor lookup skips relative `PATH` entries; the "editing" line sanitizes the file name | Review of the settings files: a planted bookmark, a planted program or an escape sequence in a name must not get through |
| After 0.1.0 | Security cross-check (documents, code, tests and a run against hostile files): relative `PATH` entries are dropped for the whole process, not only for the editor lookup; pipes and devices are left out of a folder copy and counted instead of stopping it; typed names refuse C1 controls too; the handle-level defences against a swap (`O_NOFOLLOW`, `O_EXCL`, `O_NONBLOCK`) have their own tests | A planted `./editor` or `./xdg-open` still ran through the OS's own `PATH` search; a folder with a FIFO was copied half way; tests passed with those defences removed. Replaces the editor-only `PATH` rule of the row above |
| After 0.1.0 | Typed names also refuse invisible and text-direction characters (the ones `sanitize::is_suspicious` flags). The security checks live in `tools/security-check/`: hostile files, a run of the real binary in tmux, and breaking each safeguard to see a test fail | wfiler warned about such names but let the user create them. The checks keep the documents, code, tests and real behaviour in step |
| After 0.1.0 | Properties screen on `i` (both presets): its safety section reuses the open check; no folder sizes | One place to see why a file is flagged; a second set of rules could disagree with what opening does, and counting a folder could take minutes |
| After 0.1.0 | Checked against known attacks on file managers, archivers and terminals (18 kinds): a disk's trash folder is checked before use, looking never reads through a link nor asks a network link target, copy / move / delete stop at 2048 levels, long names keep their extension in sight, App Installer, theme, Excel web query / SYLK and MHTML files ask first, `trash` 5.4.1 | A stick could make "move to the trash" install a program to run at login (the `trash` crate follows links there); on Windows looking at a link to `\\server` leaks the sign-in hash; a deep folder crashed wfiler; padding hid `.exe`; 5.4.1 no longer deletes for good what the Recycle Bin cannot hold |
| After 0.1.0 | Each pane remembers the cursor and scroll position of the last 200 folders it left, in memory only, and restores them on any return | Going in and out of folders should not lose your place; writing the list to disk would leave a record of where you looked |
| After 0.1.0 | Jump to frequent folders on `z` (`Z` in vim): a ranked list like `zoxide`, narrowed in the same picker as the recent folders, saved in its own `jump.txt`. The recent and frequent lists are now read only when no other user can change them, as `bookmarks.toml` already was | Typing a few letters beats scrolling a list of 50; a separate file keeps `recent.txt` a plain list. The specification already said both lists were checked, but `recent.txt` was not |
| After 0.1.0 | Undo the last operation on `u` (FD also `Ctrl+z`): one level, in memory, no redo; always asks; copies go to the trash and only if unchanged; nothing is overwritten; replaced items and permanent deletes are not undone; trash entries are matched to the item sent | Undo must not become a way to lose data; a history of many steps would mostly hold steps that can no longer be undone safely. Keeping replaced files would change how overwriting works, so it is left for later |

When a new decision changes one of these, add a row rather than editing the
old one, and say what it replaces.

## Keeping this document current

Update this file in the same pull request when you:

- add a module to `wfiler-core` or move responsibility between core and
  front end;
- add, change or remove a safety measure (also update the table in
  [TESTING.md](TESTING.md));
- make a decision that a later change could easily undo by accident.

When you add or change a feature, a key, a dialog, a setting, a default or
a limit, update [SPEC.md](SPEC.md) (both languages) in the same pull
request.

Keep the English and Japanese versions in step: the same sections in the
same order.

All the rules for keeping documents, tests and code together are collected
in [CONTRIBUTING.md](../CONTRIBUTING.md).
