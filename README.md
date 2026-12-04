# wfiler

Fast, lightweight two-pane TUI file manager written in Rust. Keyboard-first with FD-style one-key commands and fully customizable keybindings. Cross-platform for Windows and Ubuntu.

> Status: early development. Browsing, copy / move / delete (to the trash) /
> rename / make directory work. Copy, move and delete run in the background
> with a progress bar and can be cancelled.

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
| `Enter` / `Right` | Enter directory |
| `Backspace` / `Left` | Parent directory |
| `Tab` | Switch pane |
| `o` | Open the active pane's directory in the other pane |
| `Space` | Mark / unmark and move down |
| `a` | Mark all / clear marks |
| `.` | Show / hide hidden files |
| `Ctrl+r`, `F5` | Refresh |
| `c` / `m` | Copy / move the marked files (or the one under the cursor) to the other pane |
| `d`, `Delete` | Delete to the trash (Recycle Bin on Windows), after confirmation |
| `D`, `Shift+Delete` | Delete permanently, after confirmation |
| `r` / `k` | Rename / make directory (`a/b` creates nested directories) |
| `Esc` | Cancel the running copy / move / delete (asks first) |
| `?`, `F1` | Show the key list |
| `q` | Quit |

A `vim` preset (hjkl movement) is also built in.

### Help screen

`?` or `F1` opens a list of every key. It is built from the bindings in
effect, so it shows your preset and any overrides from the config file
(an action with no key shows `(none)`). Scroll with `Up`/`Down`, `j`/`k`,
`PageUp`/`PageDown`, `Space`, `Home`/`End` or your own cursor keys, and close
it with `Esc`, `q`, `?` or `F1`.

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

## Configuration

wfiler reads a TOML file from `$WFILER_CONFIG`, or else from
`~/.config/wfiler/config.toml` on Linux and `%APPDATA%\wfiler\config.toml`
on Windows. Pick a preset and override any action:

```toml
preset = "fd"        # or "vim"
show_hidden = false
delete_to_trash = true   # false: "d" deletes for good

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
                 marks, actions, file operations, dialogs, key notation
                 and keymap config
  wfiler-tui/    Terminal front end (ratatui + crossterm), builds the
                 `wfiler` binary
```

The core crate has no terminal dependency, so another front end (for
example a GUI) can reuse it: translate input into `KeyChord`s, look them up
in a `Keymap`, and pass the resulting `Action`s to `Filer::apply`.

## License

MIT
