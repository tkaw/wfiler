# Changelog

**English** | [日本語](CHANGELOG.ja.md)

What changed in each release of wfiler. The newest release comes first.
The section for a version is also the text of its GitHub release.

## Unreleased

## 0.2.0

Undo, frequent folders, a properties screen, and many safety fixes found by
checking wfiler against known attacks.

### Features

- `i` shows the properties of the entry under the cursor: size, times
  (modified, created, accessed), permissions, owner and group (Linux,
  macOS) or file attributes (Windows), where a link points, and what the
  safety checks say about it (whether opening asks first and why, download
  address, files that run by themselves, files AI tools read, cloud-only
  files). Links are not followed and cloud-only files are not read.
- Coming back to a folder puts the cursor where it was when you left, and
  the view scrolled as it was, however you return (going in again, a
  bookmark, the recent list). Each pane remembers its last 200 folders for
  the session only.
- `z` (`Z` in the vim preset) jumps to a folder you go to often: type a
  few letters of its name and press `Enter`. Folders are ranked by how
  often and how recently you visited them, like `zoxide`. Set with
  `[jump]` in the config; the list is kept in `jump.txt`.
- `u` (also `Ctrl+z` in the FD preset) undoes the last copy, move, delete
  to the trash, rename or new folder, after showing what it will do.
  Nothing is lost by undoing: copies go to the trash, and only if they were
  not changed since; items move back only where their name is free; new
  folders are removed only while empty. Taking items back out of the trash
  works on Windows and Linux.

### Safety

- The recent folders list (`recent.txt`) and the new `jump.txt` are not
  read or written while someone else could change them, as the
  specification already said.
- `bookmarks.toml` is checked like the config file: it is not used while
  someone else could change it. Settings files over 1 MiB are not read.
- Looking for the editor skips relative `PATH` entries such as `.`, so a
  program in the folder wfiler was started from is not run as the editor.
- The "editing ..." line shown while an editor runs no longer prints control
  characters of the file name to the terminal.
- Relative `PATH` entries are now ignored for every program wfiler starts
  by name, including `xdg-open` when opening a file, and an editor that is
  not installed is reported instead of being searched for by the OS, which
  could still run a program from the current folder.
- Copying a folder that holds a pipe, device or socket no longer stops half
  way: those are left out, the rest is copied, and the status line says how
  many were left out.
- Rename and new folder also refuse C1 control characters (such as U+0085
  and U+009B), which some terminals obey, and the invisible and
  text-direction characters that wfiler flags in names (a right-to-left
  override makes `xfdp.exe` read as `xexe.pdf`). Emoji sequences stay
  allowed.

- Moving to the trash checks a disk's own trash folder first (Linux): a
  USB stick or second drive whose `.Trash-UID` (or its `files` / `info`)
  is a link or belongs to someone else is refused, with the reason. Such a
  stick could make "move to the trash" put a file in
  `~/.config/autostart`, to run at the next login. Deleting for good still
  works.
- Looking at a folder no longer reads files through links (the checks for
  disguised programs and auto-run files), and on Windows the list and the
  properties screen do not ask about a link that points to another computer
  (`\\server\...`): asking would connect to it and send the sign-in hash.
- Copy, move and delete stop with an error at 2048 folder levels instead of
  crashing on a folder nested deeper.
- A name too long for its column or a dialog loses its middle, not its end,
  so spaces before `.exe` cannot hide it.
- `.appinstaller`, Windows theme files (`.theme`, `.themepack`,
  `.deskthemepack`), Excel web queries and SYLK files (`.iqy`, `.slk`) and
  saved web pages (`.mht`, `.mhtml`) ask before opening.
- The "Destination exists" dialog says when the destination is a link.
- On Windows, a file that the Recycle Bin cannot hold (on a network share,
  or too large) is no longer deleted for good when moved to the trash; it
  stays and the reason is shown (`trash` 5.4.1).

### Documentation

- `tools/security-check/` checks the safety measures from outside the unit
  tests: hostile files, a run of the real binary that records every byte
  sent to the terminal, and breaking each safeguard to see a test fail.
  CI runs the real binary against the hostile files on Linux, macOS and
  Windows for every pull request.
- New specification, `docs/SPEC.md`: what every key does in
  both presets, how each screen and dialog behaves, every setting with its
  default, and the limits. The README now gives an overview and links to it.
- Test records, `docs/test-records/`: for each release, what the CI and
  release runs showed, the security-check results and the manual checks
  done, with their results. The manual checks in `docs/TESTING.md` now have
  IDs (`M-1`, ...), and ★ marks the ones done for every release.
- `CONTRIBUTING.md`: the working rules in one place: setting up, what to
  run before a pull request, which documents to update with which change,
  the steps for adding a command, and a glossary. Pull requests get a
  template with a checklist of the documents to update.

## 0.1.0

The first release.

### Features

- Two-pane file manager for the terminal, for Windows, Linux and macOS,
  with FD-style one-key commands. Keys can be changed in a TOML config file
  (`fd` and `vim` presets).
- Copy, move, delete (to the trash), rename and make directory. Copy, move
  and delete run in the background with a progress bar and can be cancelled.
- Incremental search, a name filter, and a content search (grep) that stays
  on one disk.
- Sorting by name, extension, size or time; size and time columns.
- Recent folders, bookmarks, back and forward, lining up and swapping the
  panes.
- Comparing the two folders, with or without sub-folders, and copying the
  differences (never deletes).
- Preview of text files; opening files in their default app or a text
  editor; mouse support.
- Messages, dialogs and help in English or Japanese.

### Safety

- File names with control or invisible characters, or a right-to-left
  override, are shown with visible stand-ins and a red `!`.
- Opening a program, script, installer or a file with a download mark asks
  first. Programs disguised as documents are recognized by their contents.
- Files that run something when their folder is opened (`autorun.inf`,
  `.vscode/tasks.json`, `.envrc`, Git hooks, ...) and files that AI coding
  assistants obey (`CLAUDE.md`, `.mcp.json`, ...) are pointed out. The
  preview shows text hidden from people but read by AI assistants.
- Copy, move and delete never follow links. Copies drop the setuid bits and
  keep the download mark (Mark of the Web, macOS quarantine).
- Names that Windows would treat differently than they look (`CON`,
  `nul.txt`, a trailing dot) are refused.
- Cloud files that are not on this computer are never read.

### Downloads

- Archives for Windows (x86-64, ARM64), Linux (x86-64, ARM64, static) and
  macOS (Apple silicon, Intel), `.deb` packages for Ubuntu and Debian,
  `SHA256SUMS.txt` and a signed build provenance. The programs are not
  code-signed; see "Unsigned binaries" in the README.
