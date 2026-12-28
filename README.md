# wfiler

**English** | [日本語](README.ja.md)

Fast, lightweight two-pane TUI file manager written in Rust. Keyboard-first with FD-style one-key commands and fully customizable keybindings. Cross-platform for Windows, Ubuntu and macOS.

The code of this app is generated with Claude Code, Anthropic's generative AI
coding tool. The maintainer decides the features and the direction, and checks
that the app works. See [How this project is made](#how-this-project-is-made).

> Status: early development. Browsing, copy / move / delete (to the trash) /
> rename / make directory work, and the last of them can be undone. Copy, move and delete run in the background
> with a progress bar and can be cancelled. Files open in their default app
> or in your text editor. Incremental search and a name filter find files
> quickly, a content search (grep) finds lines inside them, and each pane can be sorted by name, extension, size or time.
> The list shows each file's size and modification time. Recent
> directories, bookmarks and a jump to frequent folders by a few typed
> letters take you back to folders quickly.
> Control and invisible characters in file names are shown safely, and
> opening a program asks first. Messages, dialogs and the help screen are
> in English or Japanese.

## Contents

- [Speed and size](#speed-and-size)
- [Safety features](#safety-features)
- [Install](#install): [Windows](#on-windows), [Ubuntu and Debian](#on-ubuntu-and-debian),
  [macOS](#on-macos), [from source](#from-source),
  [checking a download](#download), [updating and removing](#updating-and-removing)
- [Build and run](#build-and-run)
- [Keys and features](#keys-and-features); every detail is in the [specification](docs/SPEC.md)
- [Configuration](#configuration): [where the file goes](#where-the-config-file-goes),
  [creating it](#creating-the-config-file), [common settings](#common-settings),
  [who may change it](#who-may-change-the-config-file)
- [Project layout](#project-layout), [Security](#security), [License](#license),
  [Changelog](CHANGELOG.md)
- For contributors: [design](docs/DESIGN.md) (structure, safety policy, decisions)
  and [test design](docs/TESTING.md) (what the tests guard, manual checks before a release);
  [test records](docs/test-records/) (what was tested for each release);
  [how to contribute](CONTRIBUTING.md) (setup, rules for documents and tests, adding a command)

## Speed and size

wfiler is meant to stay quick in folders with hundreds of thousands of
files and to be a single small program.

These numbers were measured on 2026-12-19 with the Linux release build of
v0.2.0 (static, x86-64 musl) on a cloud virtual machine: 4 vCPUs of an Intel Xeon at
2.3 GHz, a local disk, and the folder already in the OS file cache (second
and later runs). The folders held empty files with names like `file1.jpg`,
`ファイル2.txt` and `doc3.md`, a third of each. The tool is `examples/bench`
([Measuring speed](#measuring-speed)); it times wfiler's core, not drawing
on the terminal. Your numbers will differ with the machine and the disk; a
network drive or a folder not yet in the cache is slower.

| | 10,000 entries | 200,000 entries |
| --- | --- | --- |
| Open a folder in both panes | 16-19 ms | 0.34-0.37 s |
| Refresh both panes | 18-19 ms | 0.36-0.38 s |
| Filter (`f`), per key typed | under 0.1 ms when few names match, 3 ms when a third of them still match | 2 ms when few names match, 60-69 ms when a third of them still match |
| Sort (`s`) | 1-2 ms | 19-56 ms |
| Memory of the whole process after opening | 2 MB | 30 MB |

- **Program size**: 2.5 MiB (2,668,968 bytes) for Linux x86-64 (v0.2.0), as one file.
  There is no runtime, service or background process to install, and
  wfiler has no network code.
- **Moving the cursor and scrolling** do not depend on the size of the
  folder: only the rows on screen are drawn, and the safety checks read
  only the files on screen, on a background thread.
- **Copy, move and delete** run on a background thread with a progress bar,
  so the screen keeps responding and the operation can be cancelled.
- **Reading a folder** on Linux uses large `getdents64` calls and gets the
  file details on several threads at once.
- **The content search (`g`)** reads one file at a time. On large trees
  [ripgrep](https://github.com/BurntSushi/ripgrep) is much faster: in 7,800
  source files (123 MB) on the machine above, wfiler took 0.24-0.48 s,
  GNU `grep -r` 0.04-0.08 s and ripgrep 0.02 s;
  wfiler's search is for finding a line without leaving the file manager,
  with the [safety rules](docs/SPEC.md#find-2-searching-file-contents-grep) of the rest of
  wfiler.

## Safety features

wfiler's aim is to keep a PC as safe as possible without making file
management less convenient. It does not get in the way of ordinary files:
it points out what is unusual, asks before a step that could run something,
and never lets a file name or a file's contents control the terminal. Every
check runs on this computer; nothing is sent anywhere. Each item links to
the details.

**What you see is what is there**

- File names with escape sequences, control characters, right-to-left
  overrides (`fdp.exe` shown as `exe.pdf`) or invisible characters are shown
  with visible stand-ins and a red `!`, everywhere a name appears.
  ([Safe display of file names](docs/SPEC.md#open-5-safe-display-of-file-names))
- The preview never sends a file's control characters to the terminal, and
  points out text hidden from people but read by AI assistants: invisible
  and tag characters, Markdown comments, hidden HTML, typical injected
  phrases, Base64. ([Preview and hidden instructions for AI](docs/SPEC.md#view-3-preview-and-hidden-instructions-for-ai))
- Files that AI coding assistants obey (`CLAUDE.md`, `AGENTS.md`,
  `.mcp.json`, `.cursorrules`, ...) get a magenta `@`.

**Asking before something runs**

- Opening a program, script, shortcut, installer, disk image or Office file
  with macros asks first; so does a file with an execute bit, a hidden
  double extension (`invoice.pdf.exe`) or a download mark.
  ([Safety when opening files](docs/SPEC.md#open-2-safety-when-opening-files))
- A program disguised as a picture or document (`cat.jpg` that is really
  an `.exe`) is recognized by its first bytes and gets a red `!`.
  ([Programs disguised as documents](docs/SPEC.md#open-3-programs-disguised-as-documents))
- Files that make something run just by opening their folder in Explorer,
  VS Code, a shell or Git (`autorun.inf`, `.vscode/tasks.json`, `.envrc`,
  Git hooks, `.scf`, remote `.url` files, ...) are pointed out.
  ([Files that run when a folder is opened](docs/SPEC.md#open-4-files-that-run-when-a-folder-is-opened))
- File names are never passed through a shell, so a name cannot run commands.

**File operations do only what they say**

- Delete goes to the trash (Recycle Bin) by default, after a confirmation.
- Undo never destroys anything: copies go to the trash, items move back
  only where the name is free, and a copy edited since is kept.
  ([Undoing the last operation](docs/SPEC.md#ops-6-undoing-the-last-operation))
- Copy, move and delete never follow symbolic links or junctions, even if
  a folder is swapped for a link while they run.
  ([Links in copy, move and delete](docs/SPEC.md#ops-4-links-in-copy-move-and-delete))
- Copies drop the set-user-ID and set-group-ID bits (Linux, macOS) and skip
  devices and pipes.
- Copies keep the download mark (Windows Mark of the Web, macOS quarantine),
  so a copied download still gets the warnings.
  ([Download marks in copies](docs/SPEC.md#ops-5-download-marks-in-copies))
- Names typed for rename and new folders are refused when Windows would
  treat them differently than they look: `CON`, `nul.txt`, a trailing dot or
  space, `file:stream`, `C:foo`, `../x`.
  ([Names you type](docs/SPEC.md#ops-3-names-you-type-for-rename-and-new-folders))
- Syncing folders with their sub-folders copies only the files you select,
  never deletes, leaves newer files on the other side alone unless you pick
  them, and asks again about files that changed after the comparison.
  ([Comparing with sub-folders](docs/SPEC.md#cmp-2-comparing-with-sub-folders-and-copying-the-differences))

**Looking never costs anything**

- Cloud files that are not on this computer (OneDrive "online-only",
  iCloud Drive) are listed but never read by the preview, the checks or the
  search, so looking does not download them.
- FIFOs and devices are never opened, so nothing hangs.
- The content search stays on the disk it started on (no wandering onto
  network shares or `/proc`), skips binary and very large files, and shows
  results with controls made visible.
  ([Searching file contents](docs/SPEC.md#find-2-searching-file-contents-grep))

**Settings and releases**

- The config file can name a program to run, so wfiler ignores it if
  another user could change it.
  ([Who may change the config file](#who-may-change-the-config-file))
- Releases come with SHA-256 checksums and, while the repository is public,
  a signed build provenance. Dependencies are checked for known
  vulnerabilities and licenses in CI, and the CI actions are pinned to
  commits. ([Download](#download), [Dependency checks](#dependency-checks))

## Install

Every way below installs the same single program, `wfiler` (`wfiler.exe` on
Windows), built by this repository's release workflow. The packages and
downloads are available from the first published release.

| System | Easiest | Without a package manager |
| --- | --- | --- |
| Windows 10, 11 | [Scoop](#with-scoop) | [zip archive](#from-the-zip-archive) |
| Ubuntu 22.04+, Debian 11+ | [.deb package](#with-the-deb-package) | [tar.gz archive](#from-the-linux-archive) |
| Other Linux | [Homebrew](#with-homebrew) | [tar.gz archive](#from-the-linux-archive) |
| macOS | [Homebrew](#with-homebrew) | [tar.gz archive](#from-the-macos-archive) |
| Any, building it yourself | [cargo install](#from-source) | |

After installing, run `wfiler --version` to check, then `wfiler` to start.
To create a config file, see [Configuration](#configuration).

### On Windows

wfiler runs in Windows Terminal, PowerShell and the Command Prompt. Both
x86-64 and ARM64 builds are provided.

#### With Scoop

[Scoop](https://scoop.sh/) installs command-line programs for your user
only, without administrator rights. If you do not have it yet, install it
from PowerShell as its home page describes:

```powershell
Set-ExecutionPolicy -ExecutionPolicy RemoteSigned -Scope CurrentUser
Invoke-RestMethod -Uri https://get.scoop.sh | Invoke-Expression
```

Then add this repository as a bucket and install wfiler:

```powershell
scoop bucket add wfiler https://github.com/tkaw/wfiler
scoop install wfiler/wfiler
wfiler --version
```

Scoop downloads the zip from the Releases page and checks it against the
SHA-256 recorded in this repository (`bucket/wfiler.json`). Because Scoop
downloads it rather than a browser, the
[warnings for unsigned programs](#unsigned-binaries) usually do not appear.
The example config files are in the folder `scoop prefix wfiler` prints.

#### From the zip archive

1. From the [Releases](https://github.com/tkaw/wfiler/releases) page,
   download `wfiler-VERSION-x86_64-pc-windows-msvc.zip`
   (`aarch64` instead of `x86_64` for ARM64) and `SHA256SUMS.txt` into the
   same folder.
2. Check the download in PowerShell. `True` means it is exactly the file
   the release workflow built:
   ```powershell
   cd $HOME\Downloads
   $zip = "wfiler-VERSION-x86_64-pc-windows-msvc.zip"
   $want = (Select-String -Path SHA256SUMS.txt -Pattern $zip -SimpleMatch).Line.Split(" ")[0]
   (Get-FileHash $zip -Algorithm SHA256).Hash -eq $want
   ```
3. Now that you know it is the right file, remove the download mark so
   Windows does not warn about the unsigned program (see
   [Unsigned binaries](#unsigned-binaries)), and unpack it to a folder of
   your own, for example `%LOCALAPPDATA%\Programs\wfiler`:
   ```powershell
   Unblock-File $zip
   $dir = "$env:LOCALAPPDATA\Programs\wfiler"
   Expand-Archive $zip -DestinationPath "$env:TEMP\wfiler-unpack" -Force
   New-Item -ItemType Directory -Force $dir | Out-Null
   Copy-Item "$env:TEMP\wfiler-unpack\*\*" $dir -Force
   Remove-Item -Recurse "$env:TEMP\wfiler-unpack"
   ```
4. Add that folder to your `Path` (for your user only), then open a new
   terminal and run `wfiler --version`:
   ```powershell
   $userPath = [Environment]::GetEnvironmentVariable("Path", "User")
   if (($userPath -split ";") -notcontains $dir) {
       [Environment]::SetEnvironmentVariable("Path", "$userPath;$dir", "User")
   }
   ```

The folder also holds the README, the license and the example config files.

### On Ubuntu and Debian

#### With the .deb package

Download the `.deb` for your machine from the
[Releases](https://github.com/tkaw/wfiler/releases) page
(`wfiler_VERSION_amd64.deb` for x86-64, `wfiler_VERSION_arm64.deb` for
ARM64) together with `SHA256SUMS.txt`, check it, then install it with apt:

```sh
cd ~/Downloads
sha256sum --ignore-missing -c SHA256SUMS.txt    # must say "OK"
sudo apt install ./wfiler_VERSION_amd64.deb
wfiler --version
```

Keep the `./`: without it apt looks for a package named so in its
repositories instead of the file. This puts `wfiler` in `/usr/bin`, the
README and license in `/usr/share/doc/wfiler/`, and the example configs in
`/usr/share/doc/wfiler/examples/`. It works on Ubuntu 22.04 and newer,
Debian 11 and newer, and their derivatives, because the program inside is
the same static build as the Linux archive and needs no other packages.

wfiler is not in Ubuntu's or Debian's own repositories, so `apt upgrade`
does not update it. To update, install the `.deb` of the new release the same
way. To remove it, run `sudo apt remove wfiler`.

#### From the Linux archive

The tar.gz archive works on any Linux distribution, because the program is
statically linked. To install it for your user only, in `~/.local/bin`:

```sh
cd ~/Downloads
sha256sum --ignore-missing -c SHA256SUMS.txt    # must say "OK"
tar -xzf wfiler-VERSION-x86_64-unknown-linux-musl.tar.gz
install -D -m 755 wfiler-VERSION-x86_64-unknown-linux-musl/wfiler ~/.local/bin/wfiler
wfiler --version
```

On Ubuntu, `~/.local/bin` is added to `PATH` at login once the folder
exists; if `wfiler` is not found, log out and in again, or add
`export PATH="$HOME/.local/bin:$PATH"` to `~/.bashrc`. To install for every
user instead, use `sudo install -m 755 .../wfiler /usr/local/bin/wfiler`.
For ARM64, use the `aarch64-unknown-linux-musl` archive.

Homebrew also works on Linux, for those who already use it there
([With Homebrew](#with-homebrew)).

### On macOS

wfiler runs in Terminal, iTerm2 and other terminals, on Apple silicon and
Intel Macs. See [macOS](docs/SPEC.md#os-1-macos) for how keys and the Trash work there.

#### With Homebrew

```sh
brew tap tkaw/wfiler https://github.com/tkaw/wfiler
brew install tkaw/wfiler/wfiler
wfiler --version
```

This works the same with Homebrew on Linux. Homebrew downloads the archive
from the Releases page and checks it against the SHA-256 recorded in this
repository (`Formula/wfiler.rb`). It downloads with its own tool rather than
a browser, so the file gets no quarantine mark and macOS does not block the
[unsigned program](#unsigned-binaries). The example config files are in
`$(brew --prefix)/share/doc/wfiler/`.

#### From the macOS archive

Download `wfiler-VERSION-aarch64-apple-darwin.tar.gz` (Apple silicon) or
`wfiler-VERSION-x86_64-apple-darwin.tar.gz` (Intel) and `SHA256SUMS.txt`
from the [Releases](https://github.com/tkaw/wfiler/releases) page, then:

```sh
cd ~/Downloads
shasum -a 256 --ignore-missing -c SHA256SUMS.txt    # must say "OK"
# Checked, so remove the browser's quarantine mark before unpacking
# (see "Unsigned binaries" below).
xattr -d com.apple.quarantine wfiler-VERSION-aarch64-apple-darwin.tar.gz
tar -xzf wfiler-VERSION-aarch64-apple-darwin.tar.gz
sudo install -d /usr/local/bin
sudo install -m 755 wfiler-VERSION-aarch64-apple-darwin/wfiler /usr/local/bin/wfiler
wfiler --version
```

`xattr` says `No such xattr` if the file has no mark, which is fine.

### From source

```sh
cargo install --locked --git https://github.com/tkaw/wfiler wfiler
```

This builds the latest `main` and puts `wfiler` in `~/.cargo/bin`
(`%USERPROFILE%\.cargo\bin` on Windows), which the Rust installer adds to
`PATH`. Add `--tag vX.Y.Z` to build a release instead. It requires Rust 1.89
or newer: install Rust with [rustup](https://rustup.rs/), or update it with
`rustup update`. See also [Build and run](#build-and-run).

Rust also needs a C linker from the system, which is not part of Rust itself.
Without it the build stops with an error such as ``linker `link.exe` not found``
(Windows) or ``linker `cc` not found`` (Linux).

- **Windows**: install
  [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/)
  and select the **Desktop development with C++** workload. It brings the
  MSVC linker and the Windows SDK. The Rust installer (`rustup-init.exe`)
  also offers to install these for you. After installing, open a new
  terminal and run `cargo install` again.
- **macOS**: run `xcode-select --install` (Xcode Command Line Tools).
- **Linux**: install a C compiler, for example
  `sudo apt install build-essential` on Ubuntu.

A program you build yourself carries no download mark, so no warning
appears. The example config files are in [`docs/`](docs/).

### Download

Prebuilt binaries are on the
[Releases](https://github.com/tkaw/wfiler/releases) page. Pick the archive
for your system; each holds `wfiler` (`wfiler.exe`), the README, the
license and the example configs. The steps for each system are above.

| System | Archive |
| --- | --- |
| Linux, x86-64 (any distribution) | `wfiler-VERSION-x86_64-unknown-linux-musl.tar.gz` |
| Linux, ARM64 | `wfiler-VERSION-aarch64-unknown-linux-musl.tar.gz` |
| Windows, x86-64 | `wfiler-VERSION-x86_64-pc-windows-msvc.zip` |
| Windows, ARM64 | `wfiler-VERSION-aarch64-pc-windows-msvc.zip` |
| macOS, Apple silicon | `wfiler-VERSION-aarch64-apple-darwin.tar.gz` |
| macOS, Intel | `wfiler-VERSION-x86_64-apple-darwin.tar.gz` |
| Ubuntu, Debian, x86-64 | `wfiler_VERSION_amd64.deb` (see [.deb package](#with-the-deb-package)) |
| Ubuntu, Debian, ARM64 | `wfiler_VERSION_arm64.deb` |

The Linux builds are static, so they run on old and new distributions alike
(Ubuntu 22.04, 24.04, ...). The Windows builds need no Visual C++ runtime.

Check the download before you run it. `SHA256SUMS.txt` on the same page
lists the checksum of every archive and `.deb`:

```sh
sha256sum --ignore-missing -c SHA256SUMS.txt        # Linux
shasum -a 256 --ignore-missing -c SHA256SUMS.txt    # macOS
```

```powershell
# Windows: True when the file matches its line in SHA256SUMS.txt
$zip = "wfiler-VERSION-x86_64-pc-windows-msvc.zip"
$want = (Select-String -Path SHA256SUMS.txt -Pattern $zip -SimpleMatch).Line.Split(" ")[0]
(Get-FileHash $zip -Algorithm SHA256).Hash -eq $want
```

Releases made while the repository is public also carry a signed build
provenance attestation (Sigstore), which proves the archive was built by
this repository's release workflow from the tagged commit:

```sh
gh attestation verify wfiler-VERSION-x86_64-unknown-linux-musl.tar.gz --repo tkaw/wfiler
```

### Unsigned binaries

The binaries are not code-signed. A code signing certificate costs money
every year and, on Windows, does not stop the warning for a new program
until it has built up a reputation anyway, so wfiler relies on the checksums
and the provenance above instead. Signing may come later.

So when you download an archive with a browser, the system may warn the
first time you run wfiler. Check the checksum first, then:

- **Windows**: if "Windows protected your PC" appears, choose
  **More info**, then **Run anyway**. Or, before running it, remove the
  download mark from the program:
  ```powershell
  Unblock-File .\wfiler.exe
  ```
  With Smart App Control turned on, Windows may block wfiler because it is
  unsigned, and it has no exception for a single program. Use Scoop or
  build from source in that case, or wait for a signed release.
- **macOS**: if macOS says it cannot verify that wfiler is free of malware,
  remove the quarantine mark:
  ```sh
  xattr -d com.apple.quarantine wfiler
  ```
  Or open **System Settings > Privacy & Security** and choose
  **Open Anyway** next to the message about wfiler.

### Updating and removing

| Installed with | Update | Remove |
| --- | --- | --- |
| Scoop | `scoop update; scoop update wfiler` | `scoop uninstall wfiler` |
| .deb | install the new `.deb` the same way | `sudo apt remove wfiler` |
| Homebrew | `brew update && brew upgrade wfiler` | `brew uninstall wfiler`, then `brew untap tkaw/wfiler` |
| An archive | replace the `wfiler` file with the new one | delete the `wfiler` file (and the `Path` entry you added on Windows) |
| cargo | run the same `cargo install` again | `cargo uninstall wfiler` |

Removing the program leaves your settings and lists, so they are there if
you install it again. Delete them by hand if you no longer want them:

| | Linux, macOS | Windows |
| --- | --- | --- |
| Config file and bookmarks | `~/.config/wfiler/` | `%APPDATA%\wfiler\` |
| Recent and frequent directories | `~/.local/share/wfiler/` | `%LOCALAPPDATA%\wfiler\` |

## Build and run

```sh
cargo run --release              # both panes start in the current directory
cargo run --release -- DIR       # both panes start in DIR
cargo run --release -- LEFT RIGHT
```

The binary is `target/release/wfiler` (`wfiler.exe` on Windows).
Requires Rust 1.89 or newer and a C linker; see [From source](#from-source).

## Keys and features

Commands run immediately on a single key press, in the spirit of FD / AFX.
The keys used most, in the default FD preset:

| Key | Action |
| --- | --- |
| `Up` / `Down`, `PageUp` / `PageDown`, `Home` / `End` | Move the cursor |
| `Enter` | Enter a directory, or open a file with its app (asks first for programs) |
| `Backspace` / `Left` | Parent directory |
| `Tab` | Switch pane |
| `Space` / `a` | Mark / mark all |
| `c` / `m` | Copy / move to the other pane |
| `d` / `D` | Delete to the trash / delete for good (both ask first) |
| `r` / `k` | Rename / make directory |
| `u` | Undo the last copy / move / delete to the trash / rename / new folder (asks first) |
| `/` / `f` / `g` | Search names / filter names / search file contents |
| `s` | Sort |
| `v` | Preview the file in the other pane |
| `C` | Compare the two folders |
| `h` / `b` | Recent directories / bookmarks |
| `z` | Jump to a frequent directory by typing a few letters |
| `i` | Properties |
| `?` | Every key |
| `q` | Quit |

A `vim` preset is built in too (`preset = "vim"`), and every key can be
changed in the config file.

The **[specification](docs/SPEC.md)** describes in detail what wfiler does:
every key in both presets, how each feature, screen and dialog behaves,
every setting with its default, and the limits. For example:

- [Keys](docs/SPEC.md#keys): presets, key notation, all commands, changing keys
- [Moving around](docs/SPEC.md#moving-around): history, lining up the panes,
  [recent directories](docs/SPEC.md#nav-3-recent-directories),
  [bookmarks](docs/SPEC.md#nav-4-bookmarks),
  [frequent directories](docs/SPEC.md#nav-5-jumping-to-frequent-directories)
- [Finding files](docs/SPEC.md#finding-files): search, filter and
  [content search (grep)](docs/SPEC.md#find-2-searching-file-contents-grep)
- [Viewing](docs/SPEC.md#viewing): marks, sorting,
  [preview](docs/SPEC.md#view-3-preview-and-hidden-instructions-for-ai), properties
- [File operations](docs/SPEC.md#file-operations) and
  [comparing folders](docs/SPEC.md#comparing-folders)
- [Opening files and safety checks](docs/SPEC.md#opening-files-and-safety-checks)
- [Dialogs and mouse](docs/SPEC.md#dialogs-and-mouse),
  [macOS](docs/SPEC.md#os-1-macos)
- [Settings](docs/SPEC.md#cfg-2-settings) and [limits](docs/SPEC.md#lim-1-limits-and-fixed-values)

## Configuration

wfiler works without a config file: every setting has a default, and wfiler
never creates the file by itself. Make one only when you want to change
something, such as the key preset, the language or the editor.

### Where the config file goes

wfiler reads its settings from the first of these:

1. The file named by the `WFILER_CONFIG` environment variable (any folder,
   any file name).
2. Otherwise `config.toml` in wfiler's config folder:

| System | Config file |
| --- | --- |
| Windows | `%APPDATA%\wfiler\config.toml` (usually `C:\Users\NAME\AppData\Roaming\wfiler\config.toml`) |
| Linux | `~/.config/wfiler/config.toml`, or `$XDG_CONFIG_HOME/wfiler/config.toml` when `XDG_CONFIG_HOME` is set |
| macOS | the same as Linux (not `~/Library/Application Support`), so one set of dotfiles serves both |

The settings are read when wfiler starts, so restart it after a change.
Bookmarks (`bookmarks.toml`) are always kept in the config folder above,
also when `WFILER_CONFIG` points elsewhere.

To keep the file somewhere else, for example in a dotfiles repository, set
`WFILER_CONFIG`:

```sh
# Linux, macOS: add to ~/.bashrc or ~/.zshrc
export WFILER_CONFIG="$HOME/dotfiles/wfiler.toml"
```

```powershell
# Windows: for your user, from the next terminal on
[Environment]::SetEnvironmentVariable("WFILER_CONFIG", "D:\dotfiles\wfiler.toml", "User")
```

### Creating the config file

The easiest start is a copy of the example config. It lists every setting
with its default value and an explanation, in English
([`config.example.toml`](docs/config.example.toml)) or Japanese
([`config.example.ja.toml`](docs/config.example.ja.toml)); the two hold the
same settings. Copied as it is, it changes nothing. Then remove the `#` in
front of a setting and change its value.

Use the copy that came with your wfiler. The example on `main` may already
have settings that your version does not know, and wfiler does not use a
file with an unknown setting (see below).

| Installed with | Where the example configs are |
| --- | --- |
| Scoop | the folder `scoop prefix wfiler` prints |
| zip or tar.gz archive | the folder you unpacked |
| .deb | `/usr/share/doc/wfiler/examples/` |
| Homebrew | `$(brew --prefix)/share/doc/wfiler/` |
| From source | `docs/` in this repository; for a release, `https://raw.githubusercontent.com/tkaw/wfiler/vX.Y.Z/docs/config.example.toml` |

**Windows (PowerShell)**. Replace the source path with yours if you did not
use Scoop:

```powershell
$dir = "$env:APPDATA\wfiler"
New-Item -ItemType Directory -Force $dir | Out-Null
Copy-Item "$(scoop prefix wfiler)\config.example.toml" "$dir\config.toml"
notepad "$dir\config.toml"
```

**Linux and macOS (bash, zsh)**:

```sh
dir="${XDG_CONFIG_HOME:-$HOME/.config}/wfiler"
mkdir -p "$dir"
cp /usr/share/doc/wfiler/examples/config.example.toml "$dir/config.toml"            # .deb
# cp "$(brew --prefix)/share/doc/wfiler/config.example.toml" "$dir/config.toml"     # Homebrew
${EDITOR:-nano} "$dir/config.toml"
```

You can also write only the lines you need; a file with a single line such
as `preset = "vim"` is fine. A few rules of the format (TOML):

- Save the file as UTF-8 (with or without a byte order mark). Notepad does
  so by default. Do not create it with `>` or `Out-File` in Windows
  PowerShell 5, which write UTF-16.
- `#` starts a comment. Text values go in quotes; Windows paths are easiest
  in single quotes, which keep backslashes as they are
  (`editor = 'C:\Tools\editor.exe'`).
- Settings under a `[table]` line belong to that table, so put them below
  the right one (`[sort]`, `[keys]`, ...), as in the example.

If the file has a mistake, such as a misspelt setting name or a value of the
wrong kind, wfiler does not guess: it starts with the defaults for every
setting and shows the first error, with its line number, in the status bar.
Fix the file and start wfiler again.

### Common settings

A config file with the settings people change most often:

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

[jump]
max = 200            # frequent directories to keep (z); 0 turns them off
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

[grep]
max_file_mib = 10    # the content search skips larger files

[colors]
directory = "lightblue"  # folders; a name, "75" (256 colors) or "#rrggbb"

[keys]
quit = ["q", "Ctrl+q"]
copy = ["c", "F5"]
```

See [`docs/config.example.toml`](docs/config.example.toml) for the key
notation and every option (a Japanese version with the same content is
[`docs/config.example.ja.toml`](docs/config.example.ja.toml)). Every setting,
its values and its default are also listed in
[Settings](docs/SPEC.md#cfg-2-settings) in the specification.

### Who may change the config file

The config file can name the program wfiler runs as your editor and can
turn safety checks off, so wfiler uses it only if no one else can change
it. Otherwise it starts with the defaults and says why in the status bar.
The same check applies to `bookmarks.toml` (someone else could point a
bookmark elsewhere); until it passes, bookmarks are neither read nor saved.
Files over 1 MiB are not read.

- **Linux and macOS**: the file and every folder above it must belong to you
  (or root) and must not be writable by other users. Group write is fine
  when the group is your own private group (Ubuntu's default), and so are
  sticky folders such as `/tmp`. A file created normally in
  `~/.config/wfiler/` passes; if not, `chmod go-w` on the file or folder the
  message names fixes it.
- **Windows**: the file and its folder must belong to you, SYSTEM,
  Administrators or TrustedInstaller, and no other account or group may
  write, delete or re-permission them. Files under `%APPDATA%` pass as
  created.

## Project layout

```
crates/
  wfiler-core/   UI-independent model: directory listing, panes, cursor,
                 marks, actions, file operations, dialogs, search and
                 filter matching, sorting, size / time columns, key notation and keymap config,
                 recent directories (recent.rs), frequent directories
                 (jump.rs), bookmarks (bookmark.rs)
                 and the directory list they share (picker.rs),
                 messages in English and Japanese (lang.rs), double-click
                 detection (mouse.rs), safe display of names (sanitize.rs),
                 disguised-program check from the first bytes (content.rs),
                 files that run when a folder is opened (autorun.rs),
                 the background thread for both checks (scan.rs), the
                 file content search (grep.rs), the
                 text preview (preview.rs), hidden text aimed at AI
                 (textcheck.rs), files AI assistants obey (aifiles.rs),
                 download marks kept in copies (origin.rs) and checks
                 for names typed by the user (names.rs), comparing
                 the two panes' folders (compare.rs) and with their
                 sub-folders, to copy the differences (foldersync.rs),
                 the properties of one entry (properties.rs),
                 sorting (sort.rs), the size and time columns
                 (columns.rs), list colors (colors.rs), the help
                 screen (help.rs), undoing the last operation
                 (undo.rs), the check that a settings file is safe to
                 read (trust.rs), folder handles that never follow
                 links (fsat.rs) and which disk a path is on (volume.rs)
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
decides where the recent and frequent lists and the bookmarks are saved
(`RecentDirs::load`, `FrequentDirs::load`, `Bookmarks::load`). The content search results work
the same way: `Filer::grep`, `Filer::grep_mut` and `Filer::grep_command`;
poll `Filer::is_grepping` to redraw while it runs. A folder comparison is
`Filer::compare(mode)`, `Filer::comparison` (counts, progress) and
`Filer::diff(side, entry)` (the sign of one entry). A comparison with
sub-folders is `Filer::start_folder_sync(mode)`, then `Filer::folder_sync`,
`Filer::folder_sync_mut` and `Filer::sync_command`, like the grep results;
poll `Filer::is_syncing` to redraw while it runs. The preview's state is
`Filer::preview` (a `PreviewPanel`): `TextBody::segments` gives each line as
escaped pieces that say which finding they belong to. `Action::Properties`
opens `Filer::properties` (a `Properties`: headings and label / value
rows, some marked to warn); pass keys to `Filer::properties_key` until it
closes, and report the rows shown with `Properties::set_view`.

Why the code is split this way, the safety policy behind each check and
the main decisions are in [docs/DESIGN.md](docs/DESIGN.md). Which test
guards which safety measure, and what to check by hand before a release,
is in [docs/TESTING.md](docs/TESTING.md), and what was tested for each
release in [docs/test-records/](docs/test-records/). What wfiler does, key by key and
setting by setting, is in [docs/SPEC.md](docs/SPEC.md). Update them with the
code; [CONTRIBUTING.md](CONTRIBUTING.md) lists what to update when, and the
steps for adding a command.

### Measuring speed

`crates/wfiler-core/examples/bench.rs` times what gets slow in very large
directories: opening one in both panes, typing a filter, sorting and
refreshing.

```sh
cargo run --release -p wfiler-core --example bench -- /path/to/big/dir
```

Release builds are optimized for size (`opt-level = "s"` in `Cargo.toml`),
about 20% smaller than `opt-level = 3`, with no measurable difference in
this bench. `panic` is left at `unwind` so that a bug in a background
thread (the preview, content checks, a copy) cannot close wfiler.

The Linux release is a static musl build, whose memory allocator is much
slower than glibc's, above all when several threads allocate at once.
Measure it too when changing code that runs per entry or per file:

```sh
rustup target add x86_64-unknown-linux-musl
CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
  cargo run --release --target x86_64-unknown-linux-musl -p wfiler-core --example bench -- /path/to/big/dir
```

That is why, on Linux, a folder is read with large `getdents64` calls
into one buffer and the threads that stat the entries allocate nothing,
and why a content search reuses one buffer for every file.

### Dependency checks

CI runs [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) on every
push and once a week. It fails on dependencies with known vulnerabilities
or that are no longer maintained (RustSec), on licenses not listed in
`deny.toml`, and on crates from anywhere but crates.io. Run it locally with:

```sh
cargo install --locked cargo-deny
cargo deny check
```

The GitHub Actions in the workflows are pinned to full commit SHAs, and
Dependabot opens pull requests to update them and the crates.

### Making a release

1. Set `version` in the root `Cargo.toml` (for example `0.2.0`), run
   `cargo build` so `Cargo.lock` follows, add a `## 0.2.0` section to
   [CHANGELOG.md](CHANGELOG.md) and [CHANGELOG.ja.md](CHANGELOG.ja.md),
   and merge that to `main`. The section becomes the release text; the
   Release workflow stops if either file has none.
2. Tag the merged commit and push the tag:
   ```sh
   git tag -a v0.2.0 -m "wfiler 0.2.0"
   git push origin v0.2.0
   ```
3. The Release workflow checks that the tag matches the version, runs
   cargo-deny, builds and tests all six targets from a clean state (no
   build cache), installs the x86-64 `.deb` on Ubuntu 22.04 as a check,
   and creates a **draft** release with the archives, the `.deb` packages,
   `SHA256SUMS.txt`, the Homebrew formula and Scoop manifest (plus
   provenance while the repository is public).
4. Review the draft on the Releases page (its text is the changelog
   section, in English and Japanese) and publish it.
5. Update the Homebrew formula and the Scoop manifest. The draft carries
   `wfiler.rb` and `wfiler.json` for this version; once the release is
   published, put them in a pull request to `main`:
   ```sh
   gh release download v0.2.0 -p wfiler.rb -D Formula --clobber
   gh release download v0.2.0 -p wfiler.json -D bucket --clobber
   ```
   Until that is merged, `brew upgrade` and `scoop update` keep the previous
   version.

To try the builds without making a release, run the workflow by hand
(Actions > Release > Run workflow); the archives are then kept as workflow
artifacts.

If a build fails, fix it on `main`, then delete the tag
(`git push --delete origin v0.2.0`, `git tag -d v0.2.0`) and the draft, and
tag again.

## How this project is made

The code of wfiler is generated with
[Claude Code](https://claude.com/claude-code), Anthropic's generative AI
coding tool. The maintainer decides the features and the direction, checks
that the app works, and merges the changes. Commits written with Claude say
so in a `Co-Authored-By` line.

## Security

To report a vulnerability, see [SECURITY.md](SECURITY.md).

## License

MIT
