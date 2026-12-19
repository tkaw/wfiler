# wfiler specification

**English** | [日本語](SPEC.ja.md)

This document says **what wfiler does**: what each key does in each preset,
how the screen and the dialogs behave, what every setting means and its
default, and what happens on errors and at the limits. It is the reference
for users and for tests: when wfiler behaves differently from what is
written here, either wfiler or this document is wrong, and the fix updates
both.

How to install wfiler is in the [README](../README.md). How wfiler is built
and why is in [DESIGN.md](DESIGN.md); how it is tested is in
[TESTING.md](TESTING.md).

## Contents

- [Conventions](#conventions)
- [Starting](#starting)
  - [START-1 Starting and quitting](#start-1-starting-and-quitting)
- [Screen](#screen)
  - [SCR-1 Layout](#scr-1-layout)
  - [SCR-2 Size and time columns](#scr-2-size-and-time-columns)
  - [SCR-3 Colors](#scr-3-colors)
  - [SCR-4 Language](#scr-4-language)
  - [SCR-5 Help screen](#scr-5-help-screen)
- [Keys](#keys)
  - [KEY-1 Presets and key notation](#key-1-presets-and-key-notation)
  - [KEY-2 Commands and their keys](#key-2-commands-and-their-keys)
  - [KEY-3 Changing keys](#key-3-changing-keys)
- [Moving around](#moving-around)
  - [NAV-1 Moving and the history](#nav-1-moving-and-the-history)
  - [NAV-2 Lining up and swapping the panes](#nav-2-lining-up-and-swapping-the-panes)
  - [NAV-3 Recent directories](#nav-3-recent-directories)
  - [NAV-4 Bookmarks](#nav-4-bookmarks)
  - [NAV-5 Jumping to frequent directories](#nav-5-jumping-to-frequent-directories)
- [Finding files](#finding-files)
  - [FIND-1 Search and filter](#find-1-search-and-filter)
  - [FIND-2 Searching file contents (grep)](#find-2-searching-file-contents-grep)
- [Viewing](#viewing)
  - [VIEW-1 Marks, hidden files and refreshing](#view-1-marks-hidden-files-and-refreshing)
  - [VIEW-2 Sorting](#view-2-sorting)
  - [VIEW-3 Preview and hidden instructions for AI](#view-3-preview-and-hidden-instructions-for-ai)
  - [VIEW-4 File properties](#view-4-file-properties)
- [File operations](#file-operations)
  - [OPS-1 Copy, move, delete, rename and new folders](#ops-1-copy-move-delete-rename-and-new-folders)
  - [OPS-2 Background operations](#ops-2-background-operations)
  - [OPS-3 Names you type for rename and new folders](#ops-3-names-you-type-for-rename-and-new-folders)
  - [OPS-4 Links in copy, move and delete](#ops-4-links-in-copy-move-and-delete)
  - [OPS-5 Download marks in copies](#ops-5-download-marks-in-copies)
  - [OPS-6 Undoing the last operation](#ops-6-undoing-the-last-operation)
- [Comparing folders](#comparing-folders)
  - [CMP-1 Comparing the two folders](#cmp-1-comparing-the-two-folders)
  - [CMP-2 Comparing with sub-folders and copying the differences](#cmp-2-comparing-with-sub-folders-and-copying-the-differences)
- [Opening files and safety checks](#opening-files-and-safety-checks)
  - [OPEN-1 Opening and editing files](#open-1-opening-and-editing-files)
  - [OPEN-2 Safety when opening files](#open-2-safety-when-opening-files)
  - [OPEN-3 Programs disguised as documents](#open-3-programs-disguised-as-documents)
  - [OPEN-4 Files that run when a folder is opened](#open-4-files-that-run-when-a-folder-is-opened)
  - [OPEN-5 Safe display of file names](#open-5-safe-display-of-file-names)
- [Dialogs and mouse](#dialogs-and-mouse)
  - [DLG-1 Dialogs](#dlg-1-dialogs)
  - [MOUSE-1 Mouse](#mouse-1-mouse)
- [Systems](#systems)
  - [OS-1 macOS](#os-1-macos)
- [Configuration](#configuration)
  - [CFG-1 How the config file is read](#cfg-1-how-the-config-file-is-read)
  - [CFG-2 Settings](#cfg-2-settings)
  - [CFG-3 Files wfiler writes](#cfg-3-files-wfiler-writes)
- [Limits](#limits)
  - [LIM-1 Limits and fixed values](#lim-1-limits-and-fixed-values)
- [Keeping this document current](#keeping-this-document-current)

## Conventions

- Each section has an ID such as `NAV-3` or `OPS-1`. The IDs are the same
  in the English and the Japanese version, are not renumbered, and are not
  reused when a section is removed, so tests, the manual checklist in
  [TESTING.md](TESTING.md) and pull requests can cite them.
- Keys are those of the default **FD preset**. [KEY-2](#key-2-commands-and-their-keys) lists
  every command with its keys in both presets; a key changed in the config
  file ([KEY-3](#key-3-changing-keys)) changes everywhere this document names it.
- "Asks first" means a yes / no dialog ([DLG-1](#dlg-1-dialogs)). "The status
  line" is the bottom line of the screen ([SCR-1](#scr-1-layout)).
- Paths are written for Linux and macOS (`~/.config/wfiler/`); the Windows
  equivalents are in [CFG-1](#cfg-1-how-the-config-file-is-read) and [CFG-3](#cfg-3-files-wfiler-writes).

## Starting

### START-1 Starting and quitting

```sh
wfiler                 # both panes show the current directory
wfiler DIR             # both panes show DIR
wfiler LEFT RIGHT      # the left pane shows LEFT, the right pane RIGHT
wfiler -h | --help     # print the usage and exit
wfiler -V | --version  # print "wfiler X.Y.Z" and exit
```

- More than two directories: wfiler prints `too many arguments` and the
  usage, and exits with an error before the screen opens.
- A directory that cannot be opened (missing, not a directory, no
  permission): wfiler prints `cannot open LEFT / RIGHT` with the reason and
  exits with an error.
- At start wfiler reads the config file ([CFG-1](#cfg-1-how-the-config-file-is-read)), then the
  recent and frequent directories and the bookmarks ([CFG-3](#cfg-3-files-wfiler-writes)). If any of them
  has a problem, wfiler still starts and the status line shows the first
  problem.
- The left pane is active at start. Both panes start with the order set in
  `[sort]` and with hidden files shown or not as `show_hidden` says.
- `q` quits at once when no copy, move or delete is running. While one
  runs, it asks first (default answer: No) and cancels the operation when
  you answer yes ([OPS-2](#ops-2-background-operations)). A running content search or
  comparison is not asked about; it just stops.
- On quitting (also after a crash) the terminal is restored: the screen,
  the cursor and the mouse are given back to the terminal.

## Screen

### SCR-1 Layout

From top to bottom the screen holds:

1. **Two panes** side by side, of equal width. The active pane has a cyan
   border, the other a dark gray one.
   - The top border shows the directory (its path shown safely, see
     [OPEN-5](#open-5-safe-display-of-file-names)) and `[3 marked]` while items are marked.
   - Each row is: `*` when the item is marked; a red `!` (a warning: see
     [OPEN-2](#open-2-safety-when-opening-files) to [OPEN-5](#open-5-safe-display-of-file-names)) or a magenta `@` (a file
     AI assistants obey, [VIEW-3](#view-3-preview-and-hidden-instructions-for-ai)); during a comparison, its
     sign ([CMP-1](#cmp-1-comparing-the-two-folders)); the name; then the detail columns
     ([SCR-2](#scr-2-size-and-time-columns)). Folders end with `/`. `..` (the parent folder) is
     the first row when there is one.
   - The bottom border shows the sort order (`Name ↑`), the comparison
     counts, the filter and how many entries it shows (in yellow), and,
     while hidden files are not shown, hidden files that matter
     (`! hidden: .vscode`, `@ AI: .claude`).
   - While the preview is on ([VIEW-3](#view-3-preview-and-hidden-instructions-for-ai)), it takes the place of
     the inactive pane.
2. **The progress bar** (two lines), only while a copy, move or delete
   runs ([OPS-2](#ops-2-background-operations)).
3. **The status line**. A message from the last command stays until the
   next key: errors in red, other messages in green. With no message, it
   explains the `!` or `@` of the item under the cursor, or shows key hints.
   While you type a search or a filter, the status line is the text field
   ([FIND-1](#find-1-search-and-filter)).

Lists and screens that open over the panes: the help ([SCR-5](#scr-5-help-screen)),
the properties ([VIEW-4](#view-4-file-properties)), the recent directories, bookmarks and frequent directories
([NAV-3](#nav-3-recent-directories), [NAV-4](#nav-4-bookmarks), [NAV-5](#nav-5-jumping-to-frequent-directories)), the content search results
([FIND-2](#find-2-searching-file-contents-grep)) and the sub-folder comparison ([CMP-2](#cmp-2-comparing-with-sub-folders-and-copying-the-differences)).
Dialogs ([DLG-1](#dlg-1-dialogs)) open on top of everything. While one of these is
open, keys go to it and not to the panes.

### SCR-2 Size and time columns

Each row shows the name, then the size and the modification time:

```
 フォルダ/                     <DIR> 12/04 21:25
 memo.txt                          5 2020/06/15
 報告書.txt                     2.0K 2020/06/15
```

- Sizes are in bytes up to 1023, then `K`, `M`, `G`, `T` (1024-based, one
  decimal below 10: `1.5K`, `20M`). Directories show `<DIR>`, symbolic
  links to files `<LNK>`.
- Times are local. This year's show month, day and time (`12/04 21:25`);
  older (and future-year) ones show the date (`2020/06/15`).
- Japanese and other full-width names take two columns per character, and
  the columns stay in line.
- When a pane is too narrow, columns are dropped from the right, last
  listed first (by default the time goes, then the size), so the name always
  keeps at least 16 columns.

Choose the columns and their order in the config file:

```toml
[view]
columns = ["size", "time"]   # default; ["time"], ["time", "size"] or [] also work
```

### SCR-3 Colors

Folders are drawn in bold bright blue, links in cyan and hidden files in
dark gray. These are the terminal's standard colors, so its color scheme
decides the exact shade and they suit dark and light backgrounds alike.
Plain blue is avoided because it is hard to read in many schemes, such as
Campbell in the Windows console and Windows Terminal. To change a color, set
it in the config file:

```toml
[colors]
directory = "lightcyan"  # folders (bold); default "lightblue"
symlink = "cyan"
hidden = "darkgray"
```

A color is a name (`black`, `red`, `green`, `yellow`, `blue`, `magenta`,
`cyan`, `gray`, `darkgray`, the `light` versions such as `lightblue`, or
`white`), `default` (the normal text color), a 256-color index such as
`"75"`, or `"#rrggbb"`. Names follow the terminal's scheme; the other two
are fixed colors, and terminals without true color show `#rrggbb`
approximately. Setting the `NO_COLOR` environment variable turns all colors
off.

### SCR-4 Language

Explanations on screen (the help screen, dialogs, status messages, the sort
menu and progress) are shown in English or Japanese. Key names and short
labels such as `Name ↑` stay in English. By default wfiler follows the OS
language: `LANGUAGE`, `LC_ALL`, `LC_MESSAGES` or `LANG` on Linux (for
example `ja_JP.UTF-8`), the display language on Windows and macOS. Anything other
than Japanese shows English. To choose explicitly, set `language` in the
config file:

```toml
language = "ja"      # en | ja | auto (default)
```

### SCR-5 Help screen

`?` or `F1` opens a list of every key. It is built from the bindings in
effect, so it shows your preset and any overrides from the config file
(an action with no key shows `(none)`). Scroll with `Up`/`Down`, `j`/`k`,
`PageUp`/`PageDown`, `Space`, `Home`/`End` or your own cursor keys, and close
it with `Esc`, `q`, `?` or `F1`.

## Keys

### KEY-1 Presets and key notation

Commands run immediately on a single key press, in the spirit of FD / AFX.
Two sets of keys are built in, chosen with `preset` in the config file:

- `fd` (default): one-letter commands, arrows to move.
- `vim`: `hjkl` to move, `g` / `G` for top and bottom, and some commands on
  other letters so that they do not clash with those.

Keys are written as follows, in the config file and in this document:

| Written | Means |
| --- | --- |
| `c`, `C` | The letter key; upper case is Shift plus the letter (`C` = `Shift+c`) |
| `Enter`, `Backspace`, `Tab`, `Esc`, `Space` | Those keys (`Return`, `BS`, `Escape` also work) |
| `Up`, `Down`, `Left`, `Right`, `Home`, `End`, `PageUp`, `PageDown` | Cursor keys (`PgUp`, `PgDn` also work) |
| `Insert`, `Delete` | Those keys (`Ins`, `Del` also work) |
| `F1` … `F24` | Function keys |
| `Ctrl+`, `Alt+`, `Shift+` | Held together with the key (`Ctrl+r`, `Alt+Left`, `Shift+Delete`); `Control+` and `Meta+` also work |

Letters are case-sensitive; modifier and key names are not (`ctrl+Alt+left`
works). A key name wfiler does not know, a modifier it does not know or a
function key above `F24` is an error in the config file ([CFG-1](#cfg-1-how-the-config-file-is-read)).

### KEY-2 Commands and their keys

Every command, grouped as on the help screen ([SCR-5](#scr-5-help-screen)). "Setting
name" is the name to use in `[keys]` ([KEY-3](#key-3-changing-keys)). `—` means no key.
Keys inside lists, the search line and dialogs are fixed and described in
their sections.

#### Move

| Setting name | FD preset | vim preset | What it does | See |
| --- | --- | --- | --- | --- |
| `cursor_up` | `Up` | `k`, `Up` | Cursor up | [NAV-1](#nav-1-moving-and-the-history) |
| `cursor_down` | `Down` | `j`, `Down` | Cursor down | [NAV-1](#nav-1-moving-and-the-history) |
| `page_up` | `PageUp` | `Ctrl+b`, `PageUp` | Page up | [NAV-1](#nav-1-moving-and-the-history) |
| `page_down` | `PageDown` | `Ctrl+f`, `PageDown` | Page down | [NAV-1](#nav-1-moving-and-the-history) |
| `cursor_top` | `Home` | `g` | Jump to the top | [NAV-1](#nav-1-moving-and-the-history) |
| `cursor_bottom` | `End` | `G` | Jump to the bottom | [NAV-1](#nav-1-moving-and-the-history) |
| `enter` | `Right` | `l`, `Right` | Enter directory | [NAV-1](#nav-1-moving-and-the-history) |
| `parent` | `Left`, `Backspace` | `h`, `Left`, `Backspace` | Parent directory | [NAV-1](#nav-1-moving-and-the-history) |
| `history_back` | `[`, `Alt+Left` | `[`, `Ctrl+o`, `Alt+Left` | Back to the previous directory | [NAV-1](#nav-1-moving-and-the-history) |
| `history_forward` | `]`, `Alt+Right` | `]`, `Alt+Right` | Forward again | [NAV-1](#nav-1-moving-and-the-history) |
| `recent_dirs` | `h` | `H` | Recent directories: pick one to go there | [NAV-3](#nav-3-recent-directories) |
| `jump` | `z` | `Z` | Jump to a frequent directory: type a few letters | [NAV-5](#nav-5-jumping-to-frequent-directories) |
| `switch_pane` | `Tab` | `Tab` | Switch pane | [NAV-2](#nav-2-lining-up-and-swapping-the-panes) |
| `sync_other_pane` | `o` | `=` | Show this directory in the other pane | [NAV-2](#nav-2-lining-up-and-swapping-the-panes) |
| `sync_from_other_pane` | `O` | `O` | Go to the other pane's directory | [NAV-2](#nav-2-lining-up-and-swapping-the-panes) |
| `swap_panes` | `w` | `w` | Swap the left and right panes | [NAV-2](#nav-2-lining-up-and-swapping-the-panes) |

#### Compare folders

| Setting name | FD preset | vim preset | What it does | See |
| --- | --- | --- | --- | --- |
| `compare` | `C` | `C` | Compare the two folders (name / time / size / content): mark the differences, or with sub-folders list them to copy | [CMP-1](#cmp-1-comparing-the-two-folders) |

#### Bookmarks

| Setting name | FD preset | vim preset | What it does | See |
| --- | --- | --- | --- | --- |
| `bookmarks` | `b` | `b` | Bookmarks: pick one to go there, rename, reorder | [NAV-4](#nav-4-bookmarks) |
| `add_bookmark` | `B` | `B` | Bookmark this directory (name optional) | [NAV-4](#nav-4-bookmarks) |
| `bookmark_1` | `1` | `1` | Go to bookmark 1 | [NAV-4](#nav-4-bookmarks) |
| `bookmark_2` | `2` | `2` | Go to bookmark 2 | [NAV-4](#nav-4-bookmarks) |
| `bookmark_3` | `3` | `3` | Go to bookmark 3 | [NAV-4](#nav-4-bookmarks) |
| `bookmark_4` | `4` | `4` | Go to bookmark 4 | [NAV-4](#nav-4-bookmarks) |
| `bookmark_5` | `5` | `5` | Go to bookmark 5 | [NAV-4](#nav-4-bookmarks) |
| `bookmark_6` | `6` | `6` | Go to bookmark 6 | [NAV-4](#nav-4-bookmarks) |
| `bookmark_7` | `7` | `7` | Go to bookmark 7 | [NAV-4](#nav-4-bookmarks) |
| `bookmark_8` | `8` | `8` | Go to bookmark 8 | [NAV-4](#nav-4-bookmarks) |
| `bookmark_9` | `9` | `9` | Go to bookmark 9 | [NAV-4](#nav-4-bookmarks) |

#### Open and edit

| Setting name | FD preset | vim preset | What it does | See |
| --- | --- | --- | --- | --- |
| `open` | `Enter` | `Enter` | Enter directory / open file with its app | [OPEN-1](#open-1-opening-and-editing-files) |
| `edit` | `e`, `F4` | `e`, `F4` | Edit file in the text editor | [OPEN-1](#open-1-opening-and-editing-files) |
| `properties` | `i` | `i` | Properties: size, times, permissions / attributes, safety checks | [VIEW-4](#view-4-file-properties) |

#### Preview

| Setting name | FD preset | vim preset | What it does | See |
| --- | --- | --- | --- | --- |
| `preview` | `v`, `F3` | `P`, `F3` | Preview the file in the other pane, pointing out hidden text (on / off) | [VIEW-3](#view-3-preview-and-hidden-instructions-for-ai) |
| `preview_down` | `J`, `Shift+Down` | `Ctrl+e`, `Shift+Down` | Scroll the preview down | [VIEW-3](#view-3-preview-and-hidden-instructions-for-ai) |
| `preview_up` | `K`, `Shift+Up` | `Ctrl+y`, `Shift+Up` | Scroll the preview up | [VIEW-3](#view-3-preview-and-hidden-instructions-for-ai) |
| `preview_page_down` | `Shift+PageDown` | `Ctrl+d`, `Shift+PageDown` | Scroll the preview a page down | [VIEW-3](#view-3-preview-and-hidden-instructions-for-ai) |
| `preview_page_up` | `Shift+PageUp` | `Ctrl+u`, `Shift+PageUp` | Scroll the preview a page up | [VIEW-3](#view-3-preview-and-hidden-instructions-for-ai) |
| `preview_next_finding` | `}` | `}` | Next finding in the preview | [VIEW-3](#view-3-preview-and-hidden-instructions-for-ai) |
| `preview_prev_finding` | `{` | `{` | Previous finding in the preview | [VIEW-3](#view-3-preview-and-hidden-instructions-for-ai) |

#### Search and filter

| Setting name | FD preset | vim preset | What it does | See |
| --- | --- | --- | --- | --- |
| `search` | `/` | `/` | Search: jump to names as you type | [FIND-1](#find-1-search-and-filter) |
| `search_next` | `n` | `n` | Next match of the last search | [FIND-1](#find-1-search-and-filter) |
| `search_prev` | `N` | `N` | Previous match of the last search | [FIND-1](#find-1-search-and-filter) |
| `filter` | `f` | `f` | Filter: show only matching names (*.txt) | [FIND-1](#find-1-search-and-filter) |
| `grep` | `g` | `Ctrl+g` | Search file contents below here (or in the marked items) | [FIND-2](#find-2-searching-file-contents-grep) |

#### Select and view

| Setting name | FD preset | vim preset | What it does | See |
| --- | --- | --- | --- | --- |
| `toggle_mark` | `Space` | `v`, `Space` | Mark / unmark and move down | [VIEW-1](#view-1-marks-hidden-files-and-refreshing) |
| `mark_all` | `a` | `V` | Mark all / clear marks | [VIEW-1](#view-1-marks-hidden-files-and-refreshing) |
| `toggle_hidden` | `.` | `z` | Show / hide hidden files | [VIEW-1](#view-1-marks-hidden-files-and-refreshing) |
| `sort` | `s` | `s` | Sort by name / extension / size / time | [VIEW-2](#view-2-sorting) |
| `refresh` | `F5`, `Ctrl+r` | `Ctrl+r` | Refresh both panes | [VIEW-1](#view-1-marks-hidden-files-and-refreshing) |

#### File operations

| Setting name | FD preset | vim preset | What it does | See |
| --- | --- | --- | --- | --- |
| `copy` | `c` | `y` | Copy to the other pane | [OPS-1](#ops-1-copy-move-delete-rename-and-new-folders) |
| `move` | `m` | `p` | Move to the other pane | [OPS-1](#ops-1-copy-move-delete-rename-and-new-folders) |
| `delete` | `d`, `Delete` | `D`, `Delete` | Delete (to the trash by default) | [OPS-1](#ops-1-copy-move-delete-rename-and-new-folders) |
| `delete_permanently` | `D`, `Shift+Delete` | `X`, `Shift+Delete` | Delete permanently | [OPS-1](#ops-1-copy-move-delete-rename-and-new-folders) |
| `rename` | `r` | `r` | Rename | [OPS-1](#ops-1-copy-move-delete-rename-and-new-folders) |
| `make_dir` | `k` | `K` | Make directory | [OPS-1](#ops-1-copy-move-delete-rename-and-new-folders) |
| `undo` | `u`, `Ctrl+z` | `u` | Undo the last copy / move / move to trash / rename / new folder | [OPS-6](#ops-6-undoing-the-last-operation) |
| `cancel_job` | `Esc` | `Esc` | Cancel the running copy / move / delete or comparison, or clear the filter | [OPS-2](#ops-2-background-operations) |

#### Other

| Setting name | FD preset | vim preset | What it does | See |
| --- | --- | --- | --- | --- |
| `help` | `?`, `F1` | `?`, `F1` | Show this help | [SCR-5](#scr-5-help-screen) |
| `quit` | `q` | `q` | Quit | [START-1](#start-1-starting-and-quitting) |

### KEY-3 Changing keys

In the `[keys]` table of the config file, a command's setting name takes
one key or a list of keys:

```toml
[keys]
quit = ["q", "Ctrl+q"]   # a list: these keys and no others
copy = "F5"              # one key
grep = []                # no key at all
```

- Listing a command replaces **all** of its preset keys; commands not
  listed keep theirs.
- A key listed for a command is taken away from the command the preset
  gave it to (`copy = "d"` leaves delete with `Delete` only). Do not list
  the same key for two commands: only one of them gets it.
- An unknown command name or key is an error: the whole config file is not
  used ([CFG-1](#cfg-1-how-the-config-file-is-read)).
- The help screen, the status line hints and the key hints in lists show
  the keys in effect, so they follow your changes.
- Keys that never reach wfiler cannot be bound: `Cmd` on macOS, and keys the
  terminal keeps for itself (often `Alt+Left` / `Alt+Right`, `F11`,
  `Ctrl+Shift+...`).

## Moving around

### NAV-1 Moving and the history

- `Up` / `Down` move the cursor one row, `PageUp` / `PageDown` one page,
  `Home` / `End` to the first / last row. The cursor stops at the ends (it
  does not wrap).
- `Enter` on a folder or `..` goes into it; on a file it opens it
  ([OPEN-1](#open-1-opening-and-editing-files)). `Right` only ever goes into a folder.
- `Backspace` / `Left` go to the parent folder, with the cursor on the
  folder you came from. At the top of a drive or of `/` nothing happens.
- Coming back to a folder visited before, by any route (going in again,
  up, a bookmark, the recent list), puts the cursor on the entry it was on
  when you left, and scrolls the view as it was. If that entry is gone, or
  the move names an entry to land on (up, back, a grep result), the cursor
  goes there or to the top instead. Each pane remembers this for its last
  200 folders, for the session only; nothing is written to disk.
- Changing folder clears the marks and the filter of that pane; the sort
  order stays.
- If a folder cannot be read (no permission, removed), the pane stays where
  it was and the status line says why.

Each pane remembers the directories it has visited, like a web browser:
back (`Alt+Left`, `[`) returns to the previous directory with the cursor on
the entry it was on, and forward (`Alt+Right`, `]`) undoes it. At either
end of the history (each direction keeps 100) the status line says `No earlier directory` / `No later
directory`. `[` and `]` are there for terminals that keep `Alt+Left` /
`Alt+Right` for themselves.

### NAV-2 Lining up and swapping the panes

`Tab` makes the other pane active.

`o` makes the other pane show the active pane's directory, and `O` does the
reverse: the active pane goes to the directory the other pane shows. Either
way the cursor lands on the entry the source pane is on, and the move is
recorded like any other: back (`Alt+Left`, `[`) returns the pane to where it
was, and the directory is added to the recent directories.

`w` swaps the left and right panes with everything they hold: directory,
cursor, marks, sort, filter and back / forward history. The focus moves with
the pane it was on, so the files you were working on stay active and copy /
move still go to the other pane.

### NAV-3 Recent directories

`h` opens the list of directories you used recently, newest first, over
the panes. Type to narrow it (same rules as the search: part of the path or
wildcards, smart case, full / half width, hiragana = katakana), move with
`Up` / `Down` (or `Ctrl+p` / `Ctrl+n`, `PageUp` / `PageDown`) and press
`Enter` to go there in the active pane. The cursor starts on the directory
before the one you are in, so `h` `Enter` toggles between the last two.
`Esc` closes the list. With the mouse: click to select, double-click to go,
wheel to move, click outside to close; the key hints at the bottom are
clickable too.

Every directory a pane shows is recorded. Directories that cannot be found
any more (deleted, or on a drive that is not connected) stay listed, dimmed
and marked `(not found)`, so they work again when the drive is back;
`Delete` removes the selected one from the list. `Shift+Delete` clears the
whole list after asking, and deletes the saved file.

The list is saved to `recent.txt` in wfiler's data folder:
`~/.local/share/wfiler/` on Linux and macOS (or `$XDG_DATA_HOME/wfiler/`)
and `%LOCALAPPDATA%\wfiler\` on Windows. On Linux and macOS the file is
readable by you only (mode 600). Settings:

```toml
[recent]
max = 50        # how many to keep (0 to 1000); 0 turns the list off
save = true     # false: keep the list for this session only
```

With `save = false` (or `max = 0`) nothing is written, and a list saved by
an earlier run is deleted when wfiler starts.

### NAV-4 Bookmarks

`B` bookmarks the directory of the active pane. You may give it a name
(for example `Projects`), or leave the name empty to show the path. `b`
opens the list of bookmarks; the first nine are numbered, and `1` … `9` on
the main screen go straight to that bookmark without opening the list.

In the list, type to narrow it (by name or path, same rules as the
search), move with `Up` / `Down` and press `Enter` to go there. Other keys:

| Key | Action |
| --- | --- |
| `Insert` | Bookmark the current directory |
| `F2` | Change the name |
| `Ctrl+Up` / `Ctrl+Down` (or `Alt+Up` / `Alt+Down`) | Move the bookmark up / down (this changes its number) |
| `Delete` | Remove the bookmark (the directory itself is not touched) |
| `Esc` | Close |

The mouse works as in the recent directories list. A bookmarked directory
that cannot be found (deleted, or on a drive that is not connected) stays
in the list, dimmed and marked `(not found)`, like the recent directories;
`Delete` removes it.

Bookmarks are kept in `bookmarks.toml` next to the config file:
`~/.config/wfiler/bookmarks.toml` on Linux and macOS (readable by you only, mode 600)
and `%APPDATA%\wfiler\bookmarks.toml` on Windows. It is a separate file
rather than a `[bookmarks]` table in `config.toml` because wfiler rewrites
it whenever you change a bookmark, and rewriting `config.toml` would lose
your comments and layout there. It is plain TOML, easy to edit by hand,
back up or copy to another machine:

```toml
[[bookmark]]
name = "Projects"
path = "~/src"          # absolute, or starting with ~ (your home folder)

[[bookmark]]
path = 'D:\Photos'      # single quotes: backslashes are kept as they are
```

The order in the file is the order of the list (and of the keys `1` … `9`).
wfiler reads the file again when it has changed (an edit by hand, or
another wfiler window), before showing the list and before each change, so
your edit is not overwritten. If the file has a mistake, wfiler shows it in
the status bar and does not save bookmarks until the file is fixed.
Comments in the file are not kept when wfiler rewrites it.

### NAV-5 Jumping to frequent directories

`z` (`Z` in the vim preset) opens the list of directories you go to often,
best first, and you type a few letters of the one you want: `proj`
`Enter` takes you to `~/work/proj` if that is where you usually go. The
ranking counts every visit and favors recent ones, the way the `zoxide`
and `z` shell tools do: a directory's visit count is multiplied by 4 if
the last visit was within the hour, by 2 within the day, by 1/2 within
the week and by 1/4 after that. The directory you are in is left out.

Typing narrows the list with the search rules (part of the path or
wildcards, smart case, full / half width, hiragana = katakana). Words
separated by spaces must each be in the path, in any order: `wo pro`
finds `~/work/proj`. Directories whose own name holds the last word come
first (`proj` puts `~/work/proj` above `~/proj/old/docs`), keeping the
ranking within each group. The cursor goes back to the top as you type,
so `Enter` always takes the best match. Directories that cannot be found
any more stay listed last, marked `(not found)`; `Delete` removes the
selected one, and `Shift+Delete` clears the whole list and the visit
counts after asking. Moving with the keys and the mouse works as in the
recent directories list ([NAV-3](#nav-3-recent-directories)).

A visit is counted each time a pane shows a directory, as for the recent
directories. When the counts add up to more than 10,000 they all shrink
by a tenth and directories left under one visit are forgotten, so places
you stopped using fade away. The list is saved to `jump.txt` next to
`recent.txt` (readable by you only, mode 600), with only the paths, the
counts and the time of the last visit: the directories themselves are
not read to rank them. Settings:

```toml
[jump]
max = 200       # how many to keep (0 to 1000); 0 turns the list off
save = true     # false: keep the list for this session only
```

With `save = false` (or `max = 0`) nothing is written, and a list saved by
an earlier run is deleted when wfiler starts.

## Finding files

### FIND-1 Search and filter

`/` opens a search line at the bottom. As you type, the cursor jumps to the
first matching name at or below where it was; the line shows which match
you are on (`2/5`) or `no match`. `Down`/`Up` (or `Ctrl+n`/`Ctrl+p`, `Tab`)
move to the next / previous match, wrapping around. `Enter` keeps the
cursor there, `Esc` goes back to where you started. Afterwards `n` and `N`
jump to the next / previous match of that search.

`f` opens a filter line: the pane shows only the names that match, live,
and the pane border shows the filter and how many entries are shown
(`Filter: *.txt  12/340`). `Enter` keeps the filter, `Esc` puts back the
previous one. While a filter is on, marking all (`a`) and copy / move /
delete act only on the entries you can see; marks on entries that get
hidden are dropped. The filter stays when the pane refreshes and is
cleared when you change directory, when you press `Esc`, or when you
accept an empty filter (`f`, `Ctrl+u`, `Enter`).

How names match, for both:

- Any part of the name matches (`rep` finds `report.txt`). With `*` or
  `?` the query is a wildcard pattern for the whole name (`*.txt`,
  `IMG_????.jpg`).
- Case is ignored unless the query has an upper-case letter (smart case).
- Full-width and half-width letters are the same (`ＡＢＣ` = `ABC`, `ｶﾅ` =
  `カナ`), and so are composed and decomposed characters, so a `が` in a
  file name that came from macOS matches the `が` you type.
- When case is ignored, hiragana and katakana are the same too
  (`ふぁいる` finds `ファイル.txt`), and so are small and large kana, the way
  lower and upper case are: `く`, `ク`, `ｸ` and the small `ㇰ` (Katakana
  Phonetic Extensions, used for Ainu) all find each other, as do `っ`/`つ`,
  `ゃ`/`や`, `ヵ`/`か` and `ㇷ゚`/`プ`.
- Japanese typed through an IME works: the text is matched once it is
  committed.

While typing, the line editing keys of dialogs work (`Left`/`Right`,
`Home`/`End`, `Backspace`/`Delete`, `Ctrl+u`), and every letter goes into
the text, so letters bound to commands never fire by accident.

### FIND-2 Searching file contents (grep)

`g` (`Ctrl+g` in the vim preset) asks for a text and searches the contents
of every file under the active pane's directory, or only the marked files
and folders when some are marked. The text follows the same rules as the
name search (smart case, full / half width, hiragana / katakana); `*` and
`?` work as wildcards anywhere in a line. The last text is filled in, and
submitting the same text in the same place shows the last results again.

The results open in a large list as they are found, one line each as
`path:line: text`, while the search runs on a background thread; the
summary above the list counts the lines and files and what was skipped.

| Key | In the results |
|---|---|
| typing | Narrow the results (matched against the path and the line) |
| `Up` / `Down`, `PageUp` / `PageDown` | Move (also `Ctrl+p` / `Ctrl+n`, `Ctrl+Home` / `Ctrl+End`) |
| `Enter` (or double-click) | Go to the file in the active pane; with the preview on, it scrolls to the line and marks it |
| `F4` | Edit the file |
| `F5`, `Ctrl+r` | Search again (files may have changed) |
| `F6` | Search again, this time also on the other disks that were skipped (shown only then) |
| `Esc`, `Ctrl+c` | Stop the search while it runs; when stopped, close the list |

The search is careful in the same ways as the rest of wfiler:

- Links (symbolic links, Windows junctions) are not followed, so it never
  loops or leaves the folders you chose.
- It stays on the disk it started on. Another disk, a network share (NFS,
  SMB, sshfs) or a USB stick mounted somewhere inside the folder is
  skipped and counted in the summary ("on other disks"), so searching
  from `/` or a home folder does not wander across the network. `F6` in
  the results searches them too, once; `cross_filesystems = true` makes
  that the default. Kernel and system file systems (`/proc`, `/sys`,
  `/dev/pts`, cgroups, automount points that would connect to a share,
  macOS `devfs`) are never searched. On macOS the system and data
  volumes count as one disk. On Windows a folder can only lead to another
  drive through a mount folder or junction, which is a link and is not
  followed.
- FIFOs, devices and other special files are never opened (they could
  hang), nor are cloud files and folders that are not on this computer
  (OneDrive "online-only", iCloud Drive files not downloaded): reading
  them would download them.
- Binary files are skipped, and so are files over 10 MiB; hidden files
  and folders (such as `.git`) are skipped unless the pane shows them.
- Text is read as UTF-8, UTF-16, Shift_JIS, EUC-JP or ISO-2022-JP, like
  the preview.
- Paths and lines are shown with control and invisible characters made
  visible, so a file cannot send escape sequences to your terminal.
- The search stops at 10,000 matching lines and says so.

The limits can be changed in the config file:

```toml
[grep]
max_file_mib = 10    # larger files are skipped, 1 to 1024
max_hits = 10000     # stop after this many lines, 1 to 1000000
cross_filesystems = false  # true: also search other disks and network shares
```

## Viewing

### VIEW-1 Marks, hidden files and refreshing

- `Space` marks or unmarks the item under the cursor and moves down. `..`
  cannot be marked. `a` marks every item shown; when all are marked
  already, it clears the marks.
- Copy, move, delete and the content search act on the marked items, or on
  the item under the cursor when nothing is marked. With nothing marked and
  the cursor on `..`, the status line says `nothing selected`.
- `.` shows or hides hidden files in both panes: names starting with `.`,
  and on Windows and macOS files with the hidden attribute or flag. Marks
  on items that get hidden are dropped.
- `Ctrl+r` / `F5` read both panes again. The cursor stays on the same
  name (or the same row, if that name is gone), and marks on items still
  there, the filter and the sort order stay.
- The panes are also read again after each copy, move, delete, rename,
  new folder and edit.

### VIEW-2 Sorting

`s` opens the sort menu for the active pane:

| Key | Sort by |
| --- | --- |
| `n` | Name (A to Z) |
| `e` | Extension, then name (A to Z) |
| `s` | Size (largest first) |
| `t` | Modification time (newest first) |
| `r` | Reverse the current order |
| `d` | Directories first on / off |

Picking the key already in use reverses the order, so `s` `t` `s` `t`
switches between newest and oldest first. `Enter` or `Esc` closes the menu
unchanged. The bottom border of each pane shows its order (`Name ↑`,
`Time ↓`; `mixed` when directories are not listed first).

- Each pane keeps its own order, also when you change directory.
- Names sort naturally: numbers compare by value (`file2` before
  `file10`) and case is ignored.
- Directories are listed first by default (they have no extension or
  size, so they sort by name for those keys); `..` is always on top.
- Ties in size or time fall back to the name.
- The cursor stays on the same file, and marks, the filter and the last
  search stay as they are.

The order both panes start with is set in the config file (`[sort]`).

### VIEW-3 Preview and hidden instructions for AI

`v` (or `F3`) shows the start of the file under the cursor, as text, in the
other pane, and follows the cursor until pressed again. Scroll it with `J` /
`K` (or `Shift+Down` / `Shift+Up`, `Shift+PageDown` / `Shift+PageUp`, or
the mouse wheel over it) while the cursor stays in the list.

- At most the first 256 KiB are read (`[preview] max_kib`), in the
  background. Like the other checks, the preview never reads a FIFO or a
  device, nor a cloud file that is not on this computer (which would
  download it); the preview says so instead.
- UTF-8 and UTF-16 (with or without a byte order mark), Shift_JIS, EUC-JP
  and ISO-2022-JP are recognized; the encoding is shown at the bottom.
  Binary files are not shown; if one is a program, the preview says what
  kind.
- Escape sequences and other controls are shown as `␛` and other symbols,
  invisible characters as `<U+200B>`, a sentence written in invisible tag
  characters as `<TAG:the sentence>`, and a run of variation selectors as
  `<VS×12>`. Nothing in the file reaches the terminal as is.

An AI assistant that reads a file may follow instructions its human never
saw. The preview points out such text, highlights it (invisible characters
in red, the rest in yellow), shows how many were found of each kind, and
explains the current one above the text. `}` / `{` jump from one finding
to the next.

| Kind (`check_ignore` name) | What is pointed out |
|---|---|
| Invisible characters (`invisible`) | Zero-width spaces, joiners and other invisible characters where no script needs them |
| Direction (`bidi`) | Characters that change the reading direction, so text reads differently than it is stored |
| Tag text (`tags`) | Unicode tag characters: an invisible sentence, which is shown decoded |
| Selectors (`variation_selectors`) | Several variation selectors in a row, which can carry hidden data (decoded when it is text) |
| Comment (`comment`) | A Markdown comment (`<!-- ... -->`, `[//]: # (...)`) with a sentence in it, which disappears when the file is displayed |
| Hidden HTML (`hidden_html`) | `display:none`, `visibility:hidden`, `font-size:0` or `opacity:0` in Markdown |
| Phrase (`phrase`) | Wording typical of injected instructions, in English and Japanese ("ignore all previous instructions", "do not tell the user", "if you are an AI", and their Japanese equivalents), and chat-template markers such as `<\|im_start\|>` in prose |
| Base64 (`base64`) | Base64 of 40 characters or more that decodes to readable text (the text is shown) |

To keep false alarms rare, real emoji sequences, flags and kanji variants,
direction marks in right-to-left text, short comments and tool directives
(`<!-- prettier-ignore -->`), and Base64 of binary data (images, hashes)
are not reported. A finding only explains; it never blocks anything.
Everything is judged on this computer from the text alone.

Files that AI coding assistants read and obey get a magenta `@` in the
list, and the status bar says why: instructions (`CLAUDE.md`, `AGENTS.md`,
`GEMINI.md`, `.cursorrules`, `.windsurfrules`, `.clinerules`,
`.github/copilot-instructions.md`, `*.instructions.md`, `*.prompt.md`,
`SKILL.md`), settings that can start programs (`.mcp.json`,
`.vscode/mcp.json`, `.claude/settings.json`), and tool folders (`.claude`,
`.cursor`, `.windsurf`, `.gemini`, ...). While hidden files are not shown,
hidden ones are named at the bottom of the pane (`@ AI: .claude`). This is
by name only; preview them to check what they say.

```toml
[preview]
max_kib = 256                 # 1 to 16384
check_text = true             # false: no findings
check_ignore = ["comment"]    # kinds not to point out (names above)
mark_ai_files = true          # false: no @ marks
```

### VIEW-4 File properties

`i` shows the properties of the entry under the cursor (of the current
folder on `..`) in a box over the panes. `Esc`, `q`, `i` or `Enter` closes
it; the arrow and page keys scroll it.

- **General**: name, location, kind (file, folder, link, pipe, device ...),
  size in bytes and in short form. For a link: what it points to, as
  written in the link, and whether that is a file, a folder or nothing
  (a broken link). On Windows a link to another computer (`\\server\...`)
  is not looked at: looking would connect to it and send it your sign-in
  hash. A folder's total size is not counted.
- **Times**: modified, created and last accessed, to the second.
- **Attributes**: hidden or not. On Linux and macOS the permissions
  (`-rwxr-xr-x (0755)`), owner, group, setuid / setgid / sticky, hard
  links and, on macOS, the lock flag; on Windows the file attributes
  (read-only, hidden, system, archive, compressed, encrypted, online-only
  ...).
- **Safety**: what `Enter` would do: open right away, or ask first, with
  every reason (a program, a disguised or double extension, a download
  mark, execute permission, invisible characters in the name ...). Also
  files that run something by themselves, files and folders AI tools read,
  the address a file was downloaded from (when the browser recorded it),
  and whether a file is only in the cloud.

Looking is all it does: links are not followed, and a file that is only
in the cloud (OneDrive, iCloud) is not read, so it is not downloaded (and
its contents are not checked). Names, link targets, owner names and
addresses are shown the same safe way as in the list. Owner names come
from `/etc/passwd` and `/etc/group`; users known only to a directory
service are shown by number.

## File operations

### OPS-1 Copy, move, delete, rename and new folders

| Key | Does | Asks first |
| --- | --- | --- |
| `c` | Copies the targets ([VIEW-1](#view-1-marks-hidden-files-and-refreshing)) into the other pane's folder | Only when a name exists there |
| `m` | Moves the targets into the other pane's folder | Only when a name exists there |
| `d`, `Delete` | Deletes the targets: to the trash (Recycle Bin, Trash), or for good when `delete_to_trash = false` | Always (default answer: Yes for the trash, No for good) |
| `D`, `Shift+Delete` | Deletes the targets for good, never using the trash | Always (default answer: No) |
| `r` | Renames the item under the cursor | Text field with the current name, the cursor before the extension |
| `k` | Makes a folder; `a/b` makes nested folders | Empty text field |

- The delete dialog names up to 8 items (`... and 5 more`), says when the
  selection contains links ([OPS-4](#ops-4-links-in-copy-move-and-delete)) and, for good, says `This
  cannot be undone.`
- When a name exists at the destination, wfiler asks for each one:
  `o` overwrite, `s` skip, `a` overwrite all, `k` skip all, `c` cancel
  (default: skip). Overwriting a folder merges its contents; a file never
  replaces a folder or the other way round.
- Copying or moving an item onto itself (both panes show the same folder)
  or a folder into its own sub-folder is refused with a message.
- Rename and new folder refuse names that would not do what they look like
  ([OPS-3](#ops-3-names-you-type-for-rename-and-new-folders)) and show the field again with what you typed. A name
  that already exists is refused with a message in the status line.
  Accepting a rename unchanged does nothing. On Windows a change of
  case only (`a.txt` → `A.txt`) works.
- Only one copy, move or delete runs at a time. Starting another, or a
  rename, new folder or undo, meanwhile says `busy, wait for the current
  operation or cancel it`.
- After the operation both panes are read again, and the status line says
  what was done, what was skipped and why.

### OPS-2 Background operations

Copy, move and delete run in the background. While they run, a progress
bar above the status line shows the percentage, files and bytes done, the
speed and the current file, and you can keep browsing both panes. Other
file operations wait until the current one ends. `Esc` stops it after
confirmation: files already done stay done, and a file copied half way is
removed. Quitting during an operation asks first and cancels it. A move
between drives or file systems goes file by file, so a cancelled move never
leaves a file in both places or in neither.

### OPS-3 Names you type for rename and new folders

When renaming (`r`) or making a directory (`k`), wfiler refuses names that
would not do what they look like, says why, and shows the field again with
what you typed so you can fix it:

| Name | Why it is refused |
|---|---|
| `../x`, `/x`, `\x` (Windows) | Leaves the current folder |
| Control characters (newline, tab, ESC, DEL, and C1 controls such as U+0085 and U+009B) | Hard to see and type, breaks scripts; some terminals obey C1 controls |
| Invisible and text-direction characters (right-to-left override, zero-width space, BOM, tag characters, ...), the ones [OPEN-5](#open-5-safe-display-of-file-names) shows as `<U+202E>` | The name would look different from what it is (`x<U+202E>fdp.exe` reads as `xexe.pdf`). The reason shows them as stand-ins. Emoji sequences and variation selectors after kanji are allowed |
| `C:foo` (Windows) | A drive-relative path: it lands in drive C:'s current folder, not here |
| `file.txt:hidden` (Windows) | `:` makes an alternate data stream, a hidden part of a file most tools do not show |
| `CON`, `PRN`, `AUX`, `NUL`, `COM0`-`COM9`, `LPT0`-`LPT9`, `CONIN$`, `CONOUT$` (Windows, any case, also with an extension like `nul.txt`) | Reserved device names: they open a device instead of a file, and such files are hard to delete |
| A name ending in `.` or a space (Windows) | Windows drops it silently, so the file gets another name than the one typed and some tools cannot open or delete it |
| `<` `>` `"` `\|` `?` `*` (Windows) | Not allowed in Windows names |

On Linux and macOS the Windows-only rules do not apply: names like
`12:30 notes.txt` or `con.txt` are ordinary there.

### OPS-4 Links in copy, move and delete

Symbolic links, and junctions on Windows, are never followed when copying,
moving or deleting:

- **Delete** (trash or permanent) removes a link itself, also inside a
  folder being deleted. What it points to is never touched. The confirmation
  dialog says when the selection contains links ("Includes 2 link(s). Only
  the links are removed; ...").
- **Copy and move** recreate a link as a link pointing to the same place,
  instead of copying everything behind it. A link back to a parent folder
  therefore cannot make a copy loop forever. On Windows, creating a symbolic
  link needs Developer Mode or administrator rights; without them a copy
  leaves the link out and the status line says how many links were not
  copied and why (a move fails instead, keeping the original link).
  Junctions are copied as directory symbolic links.
- **Swapping a folder for a link while an operation runs** does not redirect
  it. On Linux and macOS, folders are worked on through open directory handles and
  every entry is opened without following links; on Windows, every folder
  being worked on is kept open so that it cannot be renamed or replaced, and
  every entry is checked through its own handle. An entry that turned into a
  link is left alone and reported.
- A file at the destination is replaced, never written into, so an existing
  link there cannot redirect the copy to another file. A folder is never
  merged into a link that points to a folder. When the destination is a
  link, the "Destination exists" dialog says so: overwriting replaces the
  link itself, and a folder cannot replace a link.
- **The trash on another disk** (Linux): a file on a USB stick or a second
  drive goes to that disk's own trash folder, `.Trash-UID` or `.Trash/UID`
  at its top. Whoever made the disk made those folders, so they are checked
  first: when one of them, or its `files` / `info` folder, is a link or
  belongs to another user, moving to the trash is refused with the reason,
  and nothing is moved. Deleting for good (`D`) still works. Without this
  check a disk whose `.Trash-1000/files` points to `~/.config/autostart`
  would make "move to the trash" install the file to run at the next login.
- **Folders nested very deep**: copy, move and delete go at most 2048
  folders below the item chosen; deeper parts are an error, not a crash.
- Copies on Linux and macOS drop the set-user-ID and set-group-ID bits, so a copied
  program never runs with its owner's rights. Devices, pipes and sockets are
  not copied (reading them could hang or never end): they are left out, the
  rest of the folder is copied, and the status line says how many were left
  out.

### OPS-5 Download marks in copies

Files downloaded from the internet carry a mark saying so, and copying a
file with wfiler keeps it, so a copy is checked like the original when it
is opened:

- **Windows**: the "Mark of the Web" (the `Zone.Identifier` stream). It is
  what makes SmartScreen, Office Protected View and wfiler's own open check
  ([OPEN-2](#open-2-safety-when-opening-files)) warn. Without it a copy would open with no warning at all.
- **macOS**: the quarantine attribute (`com.apple.quarantine`), which makes
  Gatekeeper check a program before its first run and wfiler's open check
  warn, and the download address browsers record
  (`com.apple.metadata:kMDItemWhereFroms`).
- **Linux**: the `user.xdg.origin.url` and `user.xdg.referrer.url`
  attributes some browsers record (where the file came from).

This applies to copies and to moves to another drive (a move within a
drive keeps everything anyway), including files inside copied folders.
When the destination cannot store the mark, such as a FAT or exFAT USB
drive on Windows, the file is still copied and the status line says how
many copies lost the mark and that they will open without the download
warning.

### OPS-6 Undoing the last operation

`u` (FD preset also `Ctrl+z`, vim preset `u`) undoes the last copy, move,
move to the trash, rename or new folder. It always shows what it will do
and asks first (default answer: Yes). Undoing never destroys anything:

| Last operation | Undo does | Left as it is |
| --- | --- | --- |
| Copy | Moves the copies to the trash | Copies changed since (size, time or the files in a folder) |
| Move | Moves the items back to the folder they came from | Items whose old name is taken there now |
| Move to the trash | Takes the items back out of the trash to where they were (Windows, Linux) | Items whose old name is taken now, and items no longer in the trash |
| Rename | Gives the old name back | When something has the old name now, or the old name is refused now ([OPS-3](#ops-3-names-you-type-for-rename-and-new-folders)) |
| New folder | Removes the folders it made, innermost first | Folders that are not empty any more |

- Only the last operation is kept, until wfiler quits. Undoing it clears
  it; there is no redo. An operation that changed nothing (all skipped,
  or cancelled before anything was done) leaves the one before as the
  last operation.
- Items that a copy or move put in place of an existing item cannot be
  brought back (the replaced item is gone): undo leaves them as they are
  and the dialog says how many. When every item replaced one, undo says it
  cannot be undone.
- Deleting permanently and copying from a folder comparison
  ([CMP-2](#cmp-2-comparing-with-sub-folders-and-copying-the-differences)) cannot be undone; undo says so.
- Undoing a copy or move runs in the background like the operation itself
  ([OPS-2](#ops-2-background-operations)). The status line says what was undone and how many items were
  left as they were, and why.
- An item is taken out of the trash only if it is the very item wfiler sent
  there: the same place, sent at that time, and on Linux the same file. An
  entry that claims that place but holds another file, such as one put in
  the trash folder of a USB stick by someone else, is not restored. The
  folder it goes back to must still be the same folder, not reached
  through a link.
- **macOS**: the system gives no way to take items back out of the trash,
  so undoing a move to the trash says to use the Finder's Put Back.

## Comparing folders

### CMP-1 Comparing the two folders

`C` compares the folders open in the two panes and asks what to look at
(`Enter` picks time):

| Key | Compares | Marked on each side |
| --- | --- | --- |
| `n` | Names only | Entries only on this side |
| `t` | Modification time | Entries only on this side, and files newer here |
| `s` | Size | Entries only on this side, and files whose size differs (on both sides) |
| `c` | Contents | Entries only on this side, and files whose bytes differ (on both sides) |

Both panes get their marks at once (marks made before are replaced), so
`c` (copy) right away brings the other side up to date; existing files ask
before they are overwritten, as usual. A sign before each name says how it
differs, and the bottom of each pane shows the counts, for example
` Compared by time: +3 >2 `:

| Sign | Meaning |
| --- | --- |
| `+` (green) | Only on this side |
| `>` / `<` | Newer / older than on the other side |
| `~` | Different size or contents; or a file on one side and a folder on the other (not marked) |
| `?` | Contents not checked: only in the cloud, unreadable, or the comparison was stopped |

- Only the two folders themselves are compared: a sub-folder on both sides
  counts as the same, whatever is inside it.
- Names are matched the way the system does: ignoring upper / lower case on
  Windows and macOS (and Unicode composition on macOS), exactly on Linux.
- Times up to 2 seconds apart count as the same, because FAT and exFAT
  drives (USB sticks, SD cards) keep times in 2-second steps.
- What is filtered out or hidden is not compared.
- Comparing contents reads only files of the same size, in the background
  with a progress percentage; `Esc` stops it. It never follows a link, and
  links are compared by their own time only. Files that are only in the
  cloud (OneDrive, iCloud Drive) are not downloaded: they count as not
  checked.
- Leaving either folder, refreshing, or a copy / move / delete clears the
  signs. Press `C` again to compare the new state.

### CMP-2 Comparing with sub-folders and copying the differences

The upper-case keys of the same menu look into the sub-folders too:
`T` (time), `S` (size) or `C` (contents). The result is a list of the files
that differ, with their path below the two folders, shown over the panes.
Files are copied from the active pane's side to the other side; `Tab`
turns that around.

```
 Copy left → right: /home/me/photos  →  /media/usb/photos
 Compared by time: 4 differences in 1200 files (0.3s); selected 2 (5.1M)
                                          left              │ right
 [x] + 2026/12/new.jpg                    2.4M 12/05 10:12 │     -
 [x] > 2026/11/edited.jpg                 2.7M 12/04 18:30 │  2.6M 11/30 09:01
 [ ] < notes.txt                           812 11/01 08:00 │   901 12/05 22:40
     - old/removed.jpg                       -             │  1.9M 2025/03/02
```

| Sign | Meaning | Selected at first |
| --- | --- | --- |
| `+` | Only on the source side | Yes |
| `>` | Newer on the source side | Yes |
| `<` | Newer on the other side: copying would replace a newer file | No |
| `~` | Same time, but a different size or contents | No |
| `-` | Only on the other side (shown, never deleted) | Cannot be selected |
| `!` | A file on one side, a folder or link on the other | Cannot be selected |
| `?` | Contents not checked (only in the cloud, unreadable, stopped) | No |

| Key | Action |
| --- | --- |
| `Space` | Select / unselect the file |
| `a` | Unselect all; when nothing is selected, select all (except `<`) |
| `Tab` | Copy the other way (the selection starts over) |
| `c` | Copy the selected files (asks first) |
| `Enter` | Go to the file in the active pane (`C` then `r` shows the list again) |
| `F5` / `Ctrl+r` | Compare again |
| `Esc` | Stop the comparison; when stopped, close the list |
| `Up` / `Down` / `j` / `k`, `PageUp` / `PageDown`, `Home` / `End` | Move |

`c` asks once, with the number of files, their size, how many replace an
older file, and a warning when one replaces a newer file. Then only the
selected files are copied, each into the same sub-folder on the other side
(made if missing), in the background like any copy: progress, `Esc` to
stop, the download mark kept, set-user-ID bits dropped.

- Nothing is ever deleted, and whole folders are never copied over: a
  newer file on the other side stays unless you select it yourself.
- A file that changed after the comparison (now newer on the other side,
  or there when it was not) is asked about before it is replaced.
- Links are never followed: a link where a folder should be on the other
  side stops that file's copy instead of writing through it. Links in the
  folders compared are left out and counted.
- Each side stays on its own disk, never looks into system file systems
  (`/proc`, ...) and never lists folders that are only in the cloud. A
  folder left out on one side is left out on both, so its files do not
  look missing.
- Hidden files are compared only when both panes show them.
- Names on the way must be valid for the destination (on Windows no device
  names such as `nul.txt`, no `:`, no trailing dot or space).
- Comparing contents reads only files of the same size. The walk stops
  after 100,000 files and says so.

## Opening files and safety checks

### OPEN-1 Opening and editing files

`Enter` on a file opens it with the app your system associates with it
(ShellExecute on Windows, `open` on macOS, `xdg-open` and friends on
Linux). The app runs
detached from the terminal, so it never draws over wfiler. On Linux without
a desktop (no `DISPLAY` / `WAYLAND_DISPLAY`, e.g. over SSH) wfiler says so
instead; use `e`.

`e` or `F4` edits the file in the terminal: wfiler steps aside while the
editor runs and comes back, refreshed, when it exits. The editor is the
config's `editor`, else `$VISUAL`, else `$EDITOR`, else `sensible-editor`,
`editor`, `nano` or `vi` on Linux and macOS and `notepad` on Windows. A GUI editor
works too if it waits until closed (e.g. `code --wait`).

Programs are only looked up in absolute `PATH` folders: an entry such as
`.` or an empty one is ignored, so a program saved in the folder you
started wfiler from never runs as the editor or as `xdg-open`. An editor
that is not found is reported in the status line.

### OPEN-2 Safety when opening files

Opening a program runs it, so `Enter` asks first (default answer: No) when
the file:

- has an extension that runs code: `.exe .bat .cmd .ps1 .vbs .js .msi .scr
  .lnk ...` on Windows, `.sh .desktop .appimage ...` on Linux, `.command
  .pkg .scpt .workflow .terminal .webloc ...` on macOS (the list is in the
  config, `[open] confirm_extensions`);
- is a disk image that mounts when opened (`.iso .img .vhd .vhdx .dmg`), an
  Office file with macros (`.docm .xlsm .pptm ...`), or another file that
  brings code in: `.chm .xll .one .application .msu .wsc .sct .rdp ...`.
  Everyday documents (`.docx .xlsx .doc .xls ...`) open without a question;
- has an execute permission bit (Linux and macOS;
  `[open] confirm_executable_bit`);
- hides its real extension behind a document-like one (`invoice.pdf.exe`)
  or behind invisible right-to-left characters;
- has control or invisible characters in its name ([OPEN-5](#open-5-safe-display-of-file-names));
- is a program, script or shortcut behind a picture, document or text
  name (`cat.jpg` that is really an `.exe`; [OPEN-3](#open-3-programs-disguised-as-documents));
- was downloaded from the internet (Windows "Mark of the Web", macOS
  quarantine; the dialog names the app that saved it, such as Safari);
- acts as soon as it is opened even though it looks like a setting: an
  Explorer command file (`.scf`), a `.url` or library file pointing to
  another computer, a `.desktop` launcher outside the usual places
  ([OPEN-4](#open-4-files-that-run-when-a-folder-is-opened)).

A symbolic link is judged by the file it points to, and the dialog shows
that real path. File names are never passed through a shell (`cmd /c`,
`sh -c`), for opening or for the editor, so special characters in a name
cannot run commands.

### OPEN-3 Programs disguised as documents

The name of a file says nothing certain about what is inside: a program
renamed `cat.jpg` or `invoice.pdf`, or saved with no extension, still is a
program, and may be renamed back or run by another tool later. Programs
and the like start with a fixed signature, so wfiler reads the first 512
bytes of a file and compares them with its name. It recognizes:

| Content | Signature |
|---|---|
| Windows program (`.exe`, `.dll`, `.scr`, ...) | `MZ` with a `PE` header |
| Linux program | `\x7fELF` |
| macOS program | Mach-O |
| Script | `#!/...` |
| Windows shortcut (can run any command) | `.lnk` header |
| Windows installer (`.msi`) or old Office file that can hold macros | OLE compound file |
| HTML application (runs with full rights) | `<HTA:APPLICATION` |

When such content has a name ending in a picture, document, media, text or
archive extension (`.jpg .png .pdf .txt .docx .mp4 .zip ...`), or has no
extension at all (programs and `#!` scripts without one are normal on Linux
and are left to the execute-permission check), the file gets a red `!` in
the list and opening it asks first, saying what the content really is. An
honest name is never flagged: `setup.exe`, `tool.dll`, `run.sh`, an old
`.doc` (which is an OLE file), an encrypted `.docx`.

Checking stays out of the way: only the files on screen are read, only
their first 512 bytes, on a background thread (a slow network drive never
freezes the screen), once per file version. Directories, FIFOs and devices
are never opened, links are not read through (their target may be on
another disk or computer; opening a link still checks its target), and cloud files that are not on this computer (OneDrive
"online-only" on Windows, iCloud Drive on macOS) are skipped so that
looking never downloads them. Turn it off with
`[open] check_content = false`.

### OPEN-4 Files that run when a folder is opened

Some files make something run without being opened themselves: just
showing the folder in Explorer, opening it in VS Code, or entering it in a
shell is enough. A downloaded project or a USB stick can carry them next to
harmless files. wfiler points them out with a red `!` and explains each in
the status bar when the cursor is on it:

| File | What runs, and when |
|---|---|
| `.vscode/tasks.json` with `"runOn": "folderOpen"` | A task, as soon as the folder is opened in VS Code |
| `.vscode/settings.json` (or `*.code-workspace`) that chooses a program: `python.defaultInterpreterPath`, `*.executablePath`, `terminal.integrated.*`, `git.path`, `task.allowAutomaticTasks` ... | That program, when VS Code opens the folder |
| `devcontainer.json` with `initializeCommand` | A command on this computer, before the dev container starts |
| `.envrc` | Run by direnv each time a shell enters the folder (once allowed) |
| `.git/config` with a `core.fsmonitor` command or a `filter` (except Git LFS) | A command on `git status`, which prompts and editors run on entering |
| `.git/hooks/*` (not `*.sample`, executable on Linux) | A script on commit, checkout and so on |
| `autorun.inf` | The program Windows starts when the drive or disc is opened |
| `desktop.ini` with `CLSID` / `UICLSID` (outside the Windows folder) | Other code loaded by Explorer for the folder |
| `.scf` | Read by Explorer as soon as the folder is shown |
| `desktop.ini`, `.url`, `.library-ms`, `.searchConnector-ms` pointing to `\\host\...` or a URL | Windows connects to that computer when the folder is shown, which can hand over the Windows sign-in (NTLM hash) |
| `.desktop` outside `applications`, `autostart` and the desktop | Its command, when opened; its shown name can differ from the file name |
| `.bashrc`, `.profile`, `.zshrc` ... outside the home folder | Every new shell, if copied home |

Hidden ones (`.vscode`, `.devcontainer`, `.git`, `.envrc`, Windows' hidden
`desktop.ini`) are named at the bottom of the pane while hidden files are
not shown (`! hidden: .vscode`), and the status bar explains the first one.
Folders are judged by what is inside: `.vscode` gets the `!` only when its
`tasks.json` or `settings.json` would run something.

To keep false alarms rare, only these well-known names in their usual
places are looked at, and most are judged by their content: a normal
`tasks.json`, `desktop.ini`, web shortcut or Git LFS setup is not flagged,
and build files such as `Makefile` or `package.json`, which only run when
asked to, are left alone. Only small files are read (at most 64 KiB), on
the same background thread as the disguised-program check. Opening an
`.scf`, a remote `.url` or library file, or a stray `.desktop` file asks
first; for the others the reason is added when opening asks for another
reason.

Turn the check off with `[open] check_autorun = false`, or drop some kinds
with `[open] autorun_ignore = ["direnv", "shell_startup"]` (the kinds are
`autorun_inf`, `desktop_ini`, `explorer_command`, `remote_share`,
`vscode_tasks`, `vscode_settings`, `devcontainer`, `direnv`, `git_hook`,
`git_config`, `desktop_launcher`, `shell_startup`).

### OPEN-5 Safe display of file names

A file name may contain characters that a terminal obeys instead of
showing: escape sequences that clear the screen, change the window title or
fake text, C1 controls, right-to-left overrides that make `fdp.exe` read
as `exe.pdf`, and invisible characters (zero-width spaces, Unicode "tag"
characters that only software reads, a run of variation selectors) that
can hide text in a name. wfiler never writes them to the terminal. Wherever
a name or path is shown (the list, pane titles, dialogs, the text field
when renaming, progress, messages, the recent and bookmark lists) they are
replaced by visible stand-ins:

| In the name | Shown as |
|---|---|
| Control characters (ESC, newline, tab, ...) and DEL | `␛` `␊` `␉` ... `␡` |
| C1 controls, direction overrides, zero-width and other invisible characters | `<U+202E>` |
| Bytes that are not valid UTF-8 (Linux) | `<xFF>` |
| Unpaired UTF-16 surrogates (Windows) | `<U+D800>` |

Such a name gets a red `!` before it in the list, and opening such a file
asks first. Only the display changes: the real name is used for every
operation, and the rename field starts with the real name (accepting it
unchanged leaves the file alone, even when it is not valid text). Ordinary
text is untouched, including Japanese and other wide characters, emoji
sequences (👨‍👩‍👧, keycaps, flags) and a kanji with its variation selector.

A name too long for its column, or for a dialog, loses its middle, not its
end: `Invoice_December.pdf~.exe`. Padding a name with spaces before the
real extension therefore cannot hide it.

## Dialogs and mouse

### DLG-1 Dialogs

A dialog opens in the middle of the screen and takes every key until it is
answered. Its answers are shown as buttons (`[y] Yes`); pressing the letter
picks that answer (upper case works too, except where the upper-case letter
is an answer of its own, as in the compare menu). `Enter` picks the
highlighted answer, `Esc` cancels.

| Dialog | Answers | `Enter` picks |
| --- | --- | --- |
| Question: delete to the trash, stop an operation, a sub-folder copy that replaces no file | `y` Yes, `n` No | Yes |
| Question that cannot be undone or may be risky: delete for good, open a file that may run something, quit during an operation, clear the recent or frequent list, a sub-folder copy that replaces files | `y` Yes, `n` No | No |
| The name exists at the destination | `o` overwrite, `s` skip, `a` overwrite all, `k` skip all, `c` cancel | Skip |
| Sort menu ([VIEW-2](#view-2-sorting)) | `n` `e` `s` `t` `r` `d` | Closes it unchanged |
| Compare menu ([CMP-1](#cmp-1-comparing-the-two-folders)) | `n` `t` `s` `c`, `T` `S` `C`, `r` (last list) | Time (`t`) |
| Text field: rename, new folder, bookmark name, grep text | Typing | Accepts the text |

Risky questions, and a name field shown again after a refused name, are
drawn in a warning color. Text fields
accept `Left` / `Right`, `Home` / `End`, `Backspace` / `Delete` and
`Ctrl+u` (clear before the cursor), and text typed through an IME. Names in
dialogs are shown safely ([OPEN-5](#open-5-safe-display-of-file-names)).

### MOUSE-1 Mouse

The keyboard is the main way to use wfiler, but the mouse works too:

| Mouse | Action |
|-------|--------|
| Click | Make that pane active and put the cursor on the item |
| Double-click | Same as `Enter`: enter a directory, `..` goes up, a file opens with its app (after the same safety questions as the keyboard) |
| Right-click | Mark / unmark the item |
| Wheel | Move the cursor in the pane under the pointer |
| Click in a dialog | Pick that answer (`[y] Yes`, `Enter: OK`, ...); clicks elsewhere do nothing |
| Click outside the help | Close the help |
| In the recent directories, bookmarks or frequent directories list | Click to select, double-click to go there, wheel to move, click a key hint to run it, click outside to close |

The mouse's back / forward (side) buttons cannot be used for the history
yet: the terminal library wfiler uses (crossterm 0.29) does not report
them, and Windows Terminal does not pass them to programs. Use the keys
of [KEY-2](#key-2-commands-and-their-keys) instead.

While wfiler takes the mouse, the terminal no longer selects text with a
plain drag. Hold `Shift` while dragging to select text (Windows Terminal,
GNOME Terminal, Konsole, xterm and most others; iTerm2 uses `Option`). To
leave the mouse to the terminal altogether, set `mouse = false` in the config
file.

A double-click is two clicks on the same row within 0.5 seconds; one
wheel step moves the cursor 3 rows.

## Systems

### OS-1 macOS

wfiler runs in Terminal, iTerm2 and other macOS terminals. Things that work
differently there:

- **Keys**: `Cmd` shortcuts belong to the terminal and never reach wfiler.
  The Mac `delete` key is Backspace (go to the parent folder); delete files
  with `d` (or `fn`+`delete`, the Delete key). Function keys may need `fn`;
  every one of them has a letter key too (`?`, `v`, `e`, `Ctrl+r`). For
  `Alt+Left` / `Alt+Right` turn on "Use Option as Meta key" in the
  terminal's settings, or use `[` and `]`.
- **Trash**: deleting moves items to the Trash through Finder, so "Put
  Back" works. The first time, macOS asks whether your terminal may
  control Finder; without that permission use `D` (delete for good) or
  allow it in System Settings > Privacy & Security > Automation.
- **Apps**: an `.app` is a folder, so `Enter` goes into it rather than
  launching it.
- **Hidden files**: files hidden in Finder (`chflags hidden`, such as
  `~/Library`) are hidden like dotfiles; `.` shows them.
- **Names**: macOS often stores names decomposed (`が` as `か` + `゙`);
  wfiler shows them composed, so they look the same as names typed in.
- **iCloud Drive**: with "Optimize Mac Storage" on, files that are only in
  iCloud (a cloud icon in Finder) are listed as usual, but the preview,
  the content search and the safety checks do not read them, so just
  looking never downloads anything. This also covers Dropbox, OneDrive and
  Google Drive when they use Apple's File Provider. Opening (`Enter`) or
  copying such a file downloads it as usual, because you asked for it.
- **Config and data** live in `~/.config/wfiler/` and
  `~/.local/share/wfiler/`, as on Linux.

## Configuration

### CFG-1 How the config file is read

- wfiler reads the first of: the file named by the `WFILER_CONFIG`
  environment variable; otherwise `config.toml` in the config folder
  (`~/.config/wfiler/`, or `$XDG_CONFIG_HOME/wfiler/` when that is set, on
  Linux and macOS; `%APPDATA%\wfiler\` on Windows).
- It is read once, at start. wfiler never creates or changes it.
- No file: every setting has its default (the table in [CFG-2](#cfg-2-settings)),
  with no message.
- The file is used only if no one else can change it. On Linux and macOS
  the file and every folder above it must belong to you (or root) and must
  not be writable by other users; group write is accepted when the group is
  your own private group, and so are sticky folders such as `/tmp`. On
  Windows the file and its folder must belong to you, SYSTEM,
  Administrators or TrustedInstaller, and no other account or group may
  write, delete or re-permission them.
- The file is not used, and wfiler starts with every default and shows why
  in the status line, when: someone else can change it; it is over 1 MiB;
  it is not valid TOML or not UTF-8 (a byte order mark is fine); it has a
  setting wfiler does not know (also a misspelt one, or one from a newer
  version); a value is of the wrong kind or out of range; or a key, command,
  preset, language, column, color or check kind is unknown. Only the first
  problem is shown, with its line where TOML gives one. wfiler never uses
  part of a file.

### CFG-2 Settings

Every setting, with its default. Settings in a table (`[sort]` ...) are
written below that table's line; the table name is shown before the dot.
The example config ([`config.example.toml`](config.example.toml)) has the
same settings with comments.

| Setting | Values | Default | Meaning | See |
| --- | --- | --- | --- | --- |
| `preset` | `"fd"`, `"vim"` | `"fd"` | Built-in key set | [KEY-1](#key-1-presets-and-key-notation) |
| `language` | `"en"`, `"ja"`, `"auto"` | `"auto"` | Language of messages; `auto` follows the OS, anything but Japanese is English | [SCR-4](#scr-4-language) |
| `show_hidden` | `true`, `false` | `false` | Show hidden files at start | [VIEW-1](#view-1-marks-hidden-files-and-refreshing) |
| `delete_to_trash` | `true`, `false` | `true` | `d` uses the trash; `false` deletes for good | [OPS-1](#ops-1-copy-move-delete-rename-and-new-folders) |
| `editor` | a command line, or a list of words | `$VISUAL`, `$EDITOR`, then the OS default | Editor for `e`; the file name is added at the end | [OPEN-1](#open-1-opening-and-editing-files) |
| `mouse` | `true`, `false` | `true` | Take the mouse; `false` leaves it to the terminal | [MOUSE-1](#mouse-1-mouse) |
| `recent.max` | 0 to 1000 | 50 | Recent directories kept; 0 turns the list off | [NAV-3](#nav-3-recent-directories) |
| `recent.save` | `true`, `false` | `true` | Save the list to `recent.txt`; `false` deletes a saved one at start | [NAV-3](#nav-3-recent-directories) |
| `jump.max` | 0 to 1000 | 200 | Frequent directories kept; 0 turns the list off | [NAV-5](#nav-5-jumping-to-frequent-directories) |
| `jump.save` | `true`, `false` | `true` | Save the list to `jump.txt`; `false` deletes a saved one at start | [NAV-5](#nav-5-jumping-to-frequent-directories) |
| `keys.<name>` | a key, or a list of keys | the preset's | Keys of one command | [KEY-3](#key-3-changing-keys) |
| `sort.by` | `"name"`, `"ext"`, `"size"`, `"time"` | `"name"` | Order both panes start with | [VIEW-2](#view-2-sorting) |
| `sort.order` | `"asc"`, `"desc"` | `asc` for name and ext, `desc` for size and time | Direction | [VIEW-2](#view-2-sorting) |
| `sort.dirs_first` | `true`, `false` | `true` | Folders before files | [VIEW-2](#view-2-sorting) |
| `view.columns` | a list of `"size"`, `"time"`, each once | `["size", "time"]` | Detail columns after the name, in order | [SCR-2](#scr-2-size-and-time-columns) |
| `open.confirm_extensions` | a list of extensions without the dot | the built-in list | Extensions that ask before opening; replaces the built-in list | [OPEN-2](#open-2-safety-when-opening-files) |
| `open.confirm_executable_bit` | `true`, `false` | `true` | Ask before opening a file with an execute bit (Linux, macOS) | [OPEN-2](#open-2-safety-when-opening-files) |
| `open.check_content` | `true`, `false` | `true` | Read the first bytes to find disguised programs | [OPEN-3](#open-3-programs-disguised-as-documents) |
| `open.check_autorun` | `true`, `false` | `true` | Point out files that run when a folder is opened | [OPEN-4](#open-4-files-that-run-when-a-folder-is-opened) |
| `open.autorun_ignore` | a list of kinds | `[]` | Kinds of those files not to point out | [OPEN-4](#open-4-files-that-run-when-a-folder-is-opened) |
| `preview.max_kib` | 1 to 16384 | 256 | KiB of a file the preview reads | [VIEW-3](#view-3-preview-and-hidden-instructions-for-ai) |
| `preview.check_text` | `true`, `false` | `true` | Point out hidden text in the preview | [VIEW-3](#view-3-preview-and-hidden-instructions-for-ai) |
| `preview.check_ignore` | a list of kinds | `[]` | Kinds of hidden text not to point out | [VIEW-3](#view-3-preview-and-hidden-instructions-for-ai) |
| `preview.mark_ai_files` | `true`, `false` | `true` | Mark files AI assistants obey with `@` | [VIEW-3](#view-3-preview-and-hidden-instructions-for-ai) |
| `grep.max_file_mib` | 1 to 1024 | 10 | Larger files are skipped by the content search | [FIND-2](#find-2-searching-file-contents-grep) |
| `grep.max_hits` | 1 to 1000000 | 10000 | The content search stops after this many lines | [FIND-2](#find-2-searching-file-contents-grep) |
| `grep.cross_filesystems` | `true`, `false` | `false` | The content search also enters other disks and network shares | [FIND-2](#find-2-searching-file-contents-grep) |
| `colors.directory` | a color | `"lightblue"` | Color of folder names (bold) | [SCR-3](#scr-3-colors) |
| `colors.symlink` | a color | `"cyan"` | Color of links and junctions | [SCR-3](#scr-3-colors) |
| `colors.hidden` | a color | `"darkgray"` | Color of hidden files | [SCR-3](#scr-3-colors) |

### CFG-3 Files wfiler writes

wfiler writes only these three files, and nothing else outside the folders
you copy, move or delete into:

| File | Where | Written when |
| --- | --- | --- |
| `recent.txt` | `~/.local/share/wfiler/` (or `$XDG_DATA_HOME/wfiler/`); `%LOCALAPPDATA%\wfiler\` on Windows | A pane shows a new directory, or an entry is removed; deleted when the list is cleared, or at start when `recent.save = false` or `recent.max = 0` |
| `jump.txt` | Next to `recent.txt` | A pane shows a new directory, or an entry is removed; deleted when the list is cleared, or at start when `jump.save = false` or `jump.max = 0` |
| `bookmarks.toml` | The config folder of [CFG-1](#cfg-1-how-the-config-file-is-read), also when `WFILER_CONFIG` points elsewhere | A bookmark is added, renamed, moved or removed |

- On Linux and macOS all are created readable by you only (mode 600).
- All are read only if no one else can change them (the rule of
  [CFG-1](#cfg-1-how-the-config-file-is-read)) and only up to 1 MiB. Otherwise they are neither read
  nor written, and the status line says why.
- `bookmarks.toml` is read again before each change and before the list is
  shown, so an edit by hand or by another wfiler window is not lost. If it
  has a mistake, bookmarks are not saved until it is fixed. Comments in it
  are not kept.
- A file that cannot be written leaves the list working for this session;
  the status line says so.

## Limits

### LIM-1 Limits and fixed values

| What | Value | Can be changed with |
| --- | --- | --- |
| Recent directories kept | 50 | `recent.max` (0 to 1000) |
| Frequent directories kept | 200 | `jump.max` (0 to 1000) |
| Visit counts added up before they all shrink by a tenth | 10,000 | — |
| Bookmarks reachable with `1` … `9` | The first 9 in the list | — |
| Size of `config.toml`, `bookmarks.toml`, `recent.txt`, `jump.txt` | 1 MiB | — |
| Bytes read to recognize a disguised program | First 512 | — |
| Size of a file read to find files that run when a folder is opened | 64 KiB | — |
| Bytes the preview reads | 256 KiB | `preview.max_kib` (1 to 16384) |
| Shortest Base64 the preview reports | 40 characters | — |
| Largest file the content search reads | 10 MiB | `grep.max_file_mib` (1 to 1024) |
| Matching lines the content search lists | 10,000 | `grep.max_hits` (1 to 1,000,000) |
| Files the sub-folder comparison walks | 100,000 | — |
| Folder levels that copy, move and delete go below the item chosen | 2048 | — |
| Times that count as the same when comparing | Up to 2 seconds apart | — |
| Narrowest name column before detail columns are hidden | 16 columns | — |
| Items named in the delete dialog | 8 | — |
| Items named in the undo dialog | 8 | — |
| Operations that can be undone | The last one, until wfiler quits | — |
| Entries looked at to count links for the delete dialog | 20,000 (then shown as `n+`) | — |
| Directories kept in each pane's back / forward history | 100 each | — |
| Double-click interval / rows per wheel step | 0.5 s / 3 | — |
| Function keys | `F1` to `F24` | — |

## Keeping this document current

Update this file in the same pull request when you add or change a
feature, a key, a dialog, a setting, a default or a limit. Keep the English
and Japanese versions in step: the same sections with the same IDs in the
same order, and tables with the same rows. The command tables in
[KEY-2](#key-2-commands-and-their-keys) are checked against the presets by a test
(`keymap::tests::spec_lists_every_command_with_its_keys`).
