# wfiler

Fast, lightweight two-pane TUI file manager written in Rust. Keyboard-first with FD-style one-key commands and fully customizable keybindings. Cross-platform for Windows and Ubuntu.

> Status: early development. Browsing, copy / move / delete (to the trash) /
> rename / make directory work. Copy, move and delete run in the background
> with a progress bar and can be cancelled. Files open in their default app
> or in your text editor. Incremental search and a name filter find files
> quickly, and each pane can be sorted by name, extension, size or time.
> The list shows each file's size and modification time. Recent
> directories and bookmarks take you back to folders quickly.
> Messages, dialogs and the help screen are in English or Japanese.

## Build and run

```sh
cargo run --release              # both panes start in the current directory
cargo run --release -- DIR       # both panes start in DIR
cargo run --release -- LEFT RIGHT
```

The binary is `target/release/wfiler` (`wfiler.exe` on Windows).
Requires Rust 1.89 or newer.

## Default keys (FD preset)

Commands run immediately on a single key press, in the spirit of FD / AFX.

| Key | Action |
| --- | --- |
| `Up` / `Down` | Move cursor |
| `PageUp` / `PageDown`, `Home` / `End` | Page / jump to top or bottom |
| `Enter` | Enter directory, or open a file with its app (asks first for programs) |
| `Right` | Enter directory (never opens a file) |
| `e`, `F4` | Edit the file in your text editor |
| `Backspace` / `Left` | Parent directory |
| `Alt+Left`, `[` / `Alt+Right`, `]` | Back / forward in this pane's directory history |
| `h` | Recent directories: pick one to go there (kept across runs) |
| `b` | Bookmarks: pick one to go there; rename, reorder, remove |
| `B` | Bookmark the current directory (a name is optional) |
| `1` … `9` | Go to bookmark 1 to 9 |
| `Tab` | Switch pane |
| `o` | Open the active pane's directory in the other pane |
| `O` | Go to the other pane's directory |
| `w` | Swap the left and right panes |
| `Space` | Mark / unmark and move down |
| `a` | Mark all / clear marks |
| `.` | Show / hide hidden files |
| `Ctrl+r`, `F5` | Refresh |
| `/` | Incremental search: the cursor jumps to matching names as you type |
| `n` / `N` | Next / previous match of the last search |
| `f` | Filter: show only matching names (`*.txt` and other wildcards work) |
| `s` | Sort menu: name / extension / size / time, reverse, directories first |
| `c` / `m` | Copy / move the marked files (or the one under the cursor) to the other pane |
| `d`, `Delete` | Delete to the trash (Recycle Bin on Windows), after confirmation |
| `D`, `Shift+Delete` | Delete permanently, after confirmation |
| `r` / `k` | Rename / make directory (`a/b` creates nested directories) |
| `Esc` | Cancel the running copy / move / delete (asks first), or clear the filter |
| `?`, `F1` | Show the key list |
| `q` | Quit |

A `vim` preset (hjkl movement) is also built in; it also has `Ctrl+o` for
back, and uses `H` for the recent directories. Bookmarks use the same keys
(`b`, `B`, `1`-`9`) in both presets. In the `vim` preset `=` shows the
active pane's directory in the other pane; `O` and `w` are the same as in
the FD preset.

Each pane remembers the directories it has visited, like a web browser:
back returns to the previous directory with the cursor on the entry it was
on, and forward undoes it. `[` and `]` are there for terminals that keep
`Alt+Left` / `Alt+Right` for themselves.
ペインごとにフォルダの移動履歴を持ち、ブラウザのように戻る / 進むができます
（戻るとカーソルも元の項目に戻ります）。

### Lining up and swapping the panes

`o` makes the other pane show the active pane's directory, and `O` does the
reverse: the active pane goes to the directory the other pane shows. Either
way the cursor lands on the entry the source pane is on, and the move is
recorded like any other: back (`Alt+Left`, `[`) returns the pane to where it
was, and the directory is added to the recent directories.

`w` swaps the left and right panes with everything they hold: directory,
cursor, marks, sort, filter and back / forward history. The focus moves with
the pane it was on, so the files you were working on stay active and copy /
move still go to the other pane.

`o` で反対側のペインを今のペインと同じフォルダに、`O` で今のペインを反対側と
同じフォルダに移動します（カーソルは元のペインと同じ項目に置かれます）。移動は
戻る / 進むの履歴と最近使ったフォルダに記録されます。`w` は左右のペインを、
フォルダ・カーソル・マーク・並べ替え・絞り込み・履歴ごと入れ替えます。
カーソルのあるペインは入れ替え後もアクティブのままです。

### Recent directories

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
`~/.local/share/wfiler/` on Linux (or `$XDG_DATA_HOME/wfiler/`) and
`%LOCALAPPDATA%\wfiler\` on Windows. On Linux the file is readable by you
only (mode 600). Settings:

```toml
[recent]
max = 50        # how many to keep (0 to 1000); 0 turns the list off
save = true     # false: keep the list for this session only
```

With `save = false` (or `max = 0`) nothing is written, and a list saved by
an earlier run is deleted when wfiler starts.

`h` で最近使ったフォルダの一覧（新しい順）を開き、選んで `Enter`
（ダブルクリック）でアクティブなペインをそのフォルダへ移動します。
文字を入力すると検索と同じ規則（パスの一部やワイルドカード、全角半角・
ひらがなカタカナの同一視）で絞り込めます。見つからなくなったフォルダは
`（見つかりません）` と薄く表示し、`Delete` で一覧から削除、`Shift+Delete`
で確認のうえ一覧をすべて消去（保存ファイルも削除）します。一覧は起動を
またいで保存されます（Linux: `~/.local/share/wfiler/recent.txt`、所有者
のみ読み書き可。Windows: `%LOCALAPPDATA%\wfiler\recent.txt`）。
保存したくない場合は設定の `[recent]` で `save = false`（このセッション
の間だけ保持し、以前の保存ファイルは起動時に削除）、件数は `max` で
変更できます（`0` で無効）。

### Bookmarks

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
`~/.config/wfiler/bookmarks.toml` on Linux (readable by you only, mode 600)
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

`B` で現在のフォルダをブックマークに追加します（名前は任意。空欄ならパスを
表示）。`b` で一覧を開き、選んで `Enter` で移動します。先頭 9 件には番号が
付き、通常画面で数字キー `1`〜`9` を押すと一覧を開かずにすぐ移動できます。
一覧では文字入力で名前・パスから絞り込み、`Insert` で現在のフォルダを追加、
`F2` で名前変更、`Ctrl+↑` / `Ctrl+↓`（または `Alt+↑` / `Alt+↓`）で並べ替え
（番号が変わります）、`Delete` で一覧から削除（フォルダ自体は消えません）。
見つからないフォルダは最近使ったフォルダと同じく `（見つかりません）` と
薄く表示し、一覧には残します。
保存先は設定ファイルと同じフォルダの `bookmarks.toml`（Linux:
`~/.config/wfiler/bookmarks.toml`、所有者のみ読み書き可。Windows:
`%APPDATA%\wfiler\bookmarks.toml`）。wfiler が変更のたびに書き直すため、
コメントや書式を壊さないよう `config.toml` とは別ファイルにしています。
手で編集でき（上の例を参照。`~` はホームフォルダ）、ファイルの順が一覧の順
です。手で直した内容は次に一覧を開くときや変更するときに読み直すので上書き
されません。書式に誤りがあるとステータスバーに表示し、直すまで保存しません。

### Help screen

`?` or `F1` opens a list of every key. It is built from the bindings in
effect, so it shows your preset and any overrides from the config file
(an action with no key shows `(none)`). Scroll with `Up`/`Down`, `j`/`k`,
`PageUp`/`PageDown`, `Space`, `Home`/`End` or your own cursor keys, and close
it with `Esc`, `q`, `?` or `F1`.

### Search and filter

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

### Size and time columns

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

一覧には名前の右にサイズと更新日時が出ます。今年の日時は「月/日 時:分」、
それより前は「年/月/日」です。全角の名前でも列はそろいます。画面が狭いときは
右側の列（既定では日時、次にサイズ）から省いて名前を優先します。表示する列と
順番は設定ファイルの `[view] columns` で選べます。

### Sorting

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

### Opening and editing files

`Enter` on a file opens it with the app your system associates with it
(ShellExecute on Windows, `xdg-open` and friends on Linux). The app runs
detached from the terminal, so it never draws over wfiler. On Linux without
a desktop (no `DISPLAY` / `WAYLAND_DISPLAY`, e.g. over SSH) wfiler says so
instead; use `e`.

`e` or `F4` edits the file in the terminal: wfiler steps aside while the
editor runs and comes back, refreshed, when it exits. The editor is the
config's `editor`, else `$VISUAL`, else `$EDITOR`, else `sensible-editor`,
`editor`, `nano` or `vi` on Linux and `notepad` on Windows. A GUI editor
works too if it waits until closed (e.g. `code --wait`).

### Safety when opening files

Opening a program runs it, so `Enter` asks first (default answer: No) when
the file:

- has an extension that runs code: `.exe .bat .cmd .ps1 .vbs .js .msi .scr
  .lnk ...` on Windows, `.sh .desktop .appimage ...` on Linux (the list is in
  the config, `[open] confirm_extensions`);
- has an execute permission bit (Linux; `[open] confirm_executable_bit`);
- hides its real extension behind a document-like one (`invoice.pdf.exe`)
  or behind invisible right-to-left characters;
- has control or invisible characters in its name (see below);
- is a program, script or shortcut behind a picture, document or text
  name (`cat.jpg` that is really an `.exe`; see below);
- was downloaded from the internet (Windows "Mark of the Web").

A symbolic link is judged by the file it points to, and the dialog shows
that real path. File names are never passed through a shell (`cmd /c`,
`sh -c`), for opening or for the editor, so special characters in a name
cannot run commands.

### Programs disguised as documents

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
are never opened, and Windows "online-only" cloud files (OneDrive) are
skipped so that looking never downloads them. Turn it off with
`[open] check_content = false`.

### Safe display of file names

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

ファイル名には、端末が「表示せずに実行してしまう」文字を仕込めます（画面を
消す・ウィンドウのタイトルを変える・偽の文字を出すエスケープシーケンス、C1
制御文字、`fdp.exe` を `exe.pdf` に見せる文字方向の制御文字、ゼロ幅文字や
ソフトウェアだけが読めるタグ文字などの見えない文字）。wfiler はこれらを端末に
そのまま出さず、名前やパスを表示するすべての場所（一覧、ペインの枠、
ダイアログ、名前変更の入力欄、進捗、メッセージ、最近使ったフォルダ・
ブックマークの一覧）で、上の表のように目に見える表記に置き換えます。
該当する名前には一覧で赤い `!` が付き、開くときは確認が出ます。変わるのは
表示だけで、操作には常に実際の名前を使います（名前変更の欄の初期値も実際の
名前で、変更せずに確定しても何も起きません）。日本語などの全角文字、絵文字、
異体字セレクタ付きの漢字は通常どおり表示されます。

### Background operations

Copy, move and delete run in the background. While they run, a progress
bar above the status line shows the percentage, files and bytes done, the
speed and the current file, and you can keep browsing both panes. Other
file operations wait until the current one ends. `Esc` stops it after
confirmation: files already done stay done, and a file copied half way is
removed. Quitting during an operation asks first and cancels it. A move
between drives or file systems goes file by file, so a cancelled move never
leaves a file in both places or in neither.

### Dialogs

Deleting always asks first. When a copy or move would overwrite an
existing file, wfiler asks: `o` overwrite, `s` skip, `a` overwrite all,
`k` skip all, `c` cancel. Overwriting a directory merges its contents; a file
never replaces a directory or the other way round. In any dialog `Enter`
picks the highlighted answer (for permanent deletion and conflicts that is
the safe one) and `Esc` cancels. Text fields accept `Left`/`Right`,
`Home`/`End`, `Backspace`/`Delete` and `Ctrl+u`.

### Mouse

The keyboard is the main way to use wfiler, but the mouse works too:

| Mouse | Action |
|-------|--------|
| Click | Make that pane active and put the cursor on the item |
| Double-click | Same as `Enter`: enter a directory, `..` goes up, a file opens with its app (after the same safety questions as the keyboard) |
| Right-click | Mark / unmark the item |
| Wheel | Move the cursor in the pane under the pointer |
| Click in a dialog | Pick that answer (`[y] Yes`, `Enter: OK`, ...); clicks elsewhere do nothing |
| Click outside the help | Close the help |
| In the recent directories or bookmarks list | Click to select, double-click to go there, wheel to move, click a key hint to run it, click outside to close |

The mouse's back / forward (side) buttons cannot be used for the history
yet: the terminal library wfiler uses (crossterm 0.29) does not report
them, and Windows Terminal does not pass them to programs. Use the keys
above instead.
マウスの戻る / 進むボタン（サイドボタン）は、使用している端末ライブラリ
crossterm がまだ対応しておらず（Windows Terminal も送ってこない）、今は
使えません。キーの `Alt+←` / `Alt+→`（または `[` / `]`）を使ってください。

While wfiler takes the mouse, the terminal no longer selects text with a
plain drag. Hold `Shift` while dragging to select text (Windows Terminal,
GNOME Terminal, Konsole, xterm and most others; iTerm2 uses `Option`). To
leave the mouse to the terminal altogether, set `mouse = false` in the config
file.

キーボード操作が基本ですが、マウスも使えます。クリックでペインと項目を選択、
ダブルクリックで `Enter` と同じ動作（フォルダに入る、`..` で上の階層へ、
ファイルはキー操作と同じ安全確認を経て関連付けアプリで開く）、右クリックで
マーク、ホイールでポインタの下のペインを移動、ダイアログは答えをクリックして
選べます（それ以外の場所のクリックは無視）。マウスを使っている間は、端末で
文字列を選択するときに `Shift` を押しながらドラッグしてください。
設定ファイルで `mouse = false` にすると、マウスは端末に任せます（従来どおり）。

### Language

Explanations on screen (the help screen, dialogs, status messages, the sort
menu and progress) are shown in English or Japanese. Key names and short
labels such as `Name ↑` stay in English. By default wfiler follows the OS
language: `LANGUAGE`, `LC_ALL`, `LC_MESSAGES` or `LANG` on Linux (for
example `ja_JP.UTF-8`), the display language on Windows. Anything other
than Japanese shows English. To choose explicitly, set `language` in the
config file:

```toml
language = "ja"      # en | ja | auto (default)
```

画面上の説明（ヘルプ、確認ダイアログ、ステータス表示、並べ替えメニュー、
進捗表示）は英語と日本語を切り替えられます。キー名や `Name ↑` のような短い
ラベルは英語のままです。既定では OS の言語に従います（Linux は `LANG` などの
環境変数、Windows は表示言語）。設定ファイルで `language = "ja"` または
`"en"` を指定すると固定できます。

## Configuration

wfiler reads a TOML file from `$WFILER_CONFIG`, or else from
`~/.config/wfiler/config.toml` on Linux and `%APPDATA%\wfiler\config.toml`
on Windows. Pick a preset and override any action:

```toml
preset = "fd"        # or "vim"
language = "ja"      # en | ja | auto (default: the OS language)
show_hidden = false
delete_to_trash = true   # false: "d" deletes for good
editor = "code --wait"   # default: $VISUAL, $EDITOR, then the OS default
mouse = true             # false: leave the mouse to the terminal (plain-drag text selection)

[recent]
max = 50             # recent directories to keep; 0 turns them off
save = true          # false: this session only, nothing on disk
# Bookmarks are kept in bookmarks.toml next to this file (see above).

[sort]
by = "time"          # name | ext | size | time
order = "desc"       # asc | desc (default: asc for name / ext, desc for size / time)
dirs_first = true

[view]
columns = ["size", "time"]   # detail columns after the name

[open]
confirm_extensions = ["exe", "bat", "cmd", "ps1", "sh"]  # replaces the built-in list

[keys]
quit = ["q", "Ctrl+q"]
copy = ["c", "F5"]
```

See [`docs/config.example.toml`](docs/config.example.toml) for the key
notation and every option.

## Project layout

```
crates/
  wfiler-core/   UI-independent model: directory listing, panes, cursor,
                 marks, actions, file operations, dialogs, search and
                 filter matching, sorting, size / time columns, key notation and keymap config,
                 recent directories (recent.rs), bookmarks (bookmark.rs)
                 and the directory list they share (picker.rs),
                 messages in English and Japanese (lang.rs), double-click
                 detection (mouse.rs), safe display of names (sanitize.rs),
                 disguised-program check from the first bytes (content.rs)
  wfiler-tui/    Terminal front end (ratatui + crossterm), builds the
                 `wfiler` binary
```

The core crate has no terminal dependency, so another front end (for
example a GUI) can reuse it: translate input into `KeyChord`s, look them up
in a `Keymap`, and pass the resulting `Action`s to `Filer::apply`. Mouse
input goes to `Filer::click`, `Filer::click_mark` and `Filer::scroll`; a
double click is `Filer::click` followed by `Action::Open`. While a
directory list is open (`Filer::picker`), move and type in it with
`Filer::picker_mut` and act with `Filer::picker_command`; the front end
decides where the recent list and the bookmarks are saved
(`RecentDirs::load`, `Bookmarks::load`).

## License

MIT
