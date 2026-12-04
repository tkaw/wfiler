# wfiler

Fast, lightweight two-pane TUI file manager written in Rust. Keyboard-first with FD-style one-key commands and fully customizable keybindings. Cross-platform for Windows and Ubuntu.

> Status: early development. Browsing both panes works; file operations
> (copy / move / delete / rename / mkdir) are bound but not implemented yet.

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
| `c` / `m` / `d` | Copy / move / delete *(not implemented yet)* |
| `r` / `k` | Rename / make directory *(not implemented yet)* |
| `q` | Quit |

A `vim` preset (hjkl movement) is also built in.

## Configuration

wfiler reads a TOML file from `$WFILER_CONFIG`, or else from
`~/.config/wfiler/config.toml` on Linux and `%APPDATA%\wfiler\config.toml`
on Windows. Pick a preset and override any action:

```toml
preset = "fd"        # or "vim"
show_hidden = false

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
                 marks, actions, key notation and keymap config
  wfiler-tui/    Terminal front end (ratatui + crossterm), builds the
                 `wfiler` binary
```

The core crate has no terminal dependency, so another front end (for
example a GUI) can reuse it: translate input into `KeyChord`s, look them up
in a `Keymap`, and pass the resulting `Action`s to `Filer::apply`.

## License

MIT
