# wfiler

**English** | [日本語](README.ja.md)

Fast, lightweight two-pane TUI file manager written in Rust. Keyboard-first with FD-style one-key commands and fully customizable keybindings. Cross-platform for Windows, Ubuntu and macOS.

> Status: early development. Browsing, copy / move / delete (to the trash) /
> rename / make directory work. Copy, move and delete run in the background
> with a progress bar and can be cancelled. Files open in their default app
> or in your text editor. Incremental search and a name filter find files
> quickly, a content search (grep) finds lines inside them, and each pane can be sorted by name, extension, size or time.
> The list shows each file's size and modification time. Recent
> directories and bookmarks take you back to folders quickly.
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
- [Default keys (FD preset)](#default-keys-fd-preset) and how each feature works
- [macOS](#macos)
- [Configuration](#configuration): [where the file goes](#where-the-config-file-goes),
  [creating it](#creating-the-config-file), [common settings](#common-settings),
  [who may change it](#who-may-change-the-config-file)
- [Project layout](#project-layout), [Security](#security), [License](#license),
  [Changelog](CHANGELOG.md)
- For contributors: [design](docs/DESIGN.md) (structure, safety policy, decisions)
  and [test design](docs/TESTING.md) (what the tests guard, manual checks before a release)

## Speed and size

wfiler is meant to stay quick in folders with hundreds of thousands of
files and to be a single small program.

These numbers were measured on 2026-12-05 with the Linux release build
(static, x86-64 musl) on a cloud virtual machine: 4 vCPUs of an Intel Xeon at
2.3 GHz, a local disk, and the folder already in the OS file cache (second
and later runs). The folders held empty files with names like `file1.jpg`
and `ファイル2.txt`. The tool is `examples/bench`
([Measuring speed](#measuring-speed)); it times wfiler's core, not drawing
on the terminal. Your numbers will differ with the machine and the disk; a
network drive or a folder not yet in the cache is slower.

| | 10,000 entries | 200,000 entries |
| --- | --- | --- |
| Open a folder in both panes | 17-23 ms | 0.36-0.37 s |
| Refresh both panes | 14-18 ms | 0.40-0.45 s |
| Filter (`f`), per key typed | under 0.5 ms | 2-6 ms when few names match, 60-90 ms when a third of them still match |
| Sort (`s`) | 1-2 ms | 18-75 ms |
| Memory of the whole process after opening | 2 MB | 30 MB |

- **Program size**: 2.2 MiB (2,352,680 bytes) for Linux x86-64, as one file.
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
  [ripgrep](https://github.com/BurntSushi/ripgrep) is several times faster;
  wfiler's search is for finding a line without leaving the file manager,
  with the [safety rules](#searching-file-contents-grep) of the rest of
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
  ([Safe display of file names](#safe-display-of-file-names))
- The preview never sends a file's control characters to the terminal, and
  points out text hidden from people but read by AI assistants: invisible
  and tag characters, Markdown comments, hidden HTML, typical injected
  phrases, Base64. ([Preview and hidden instructions for AI](#preview-and-hidden-instructions-for-ai))
- Files that AI coding assistants obey (`CLAUDE.md`, `AGENTS.md`,
  `.mcp.json`, `.cursorrules`, ...) get a magenta `@`.

**Asking before something runs**

- Opening a program, script, shortcut, installer, disk image or Office file
  with macros asks first; so does a file with an execute bit, a hidden
  double extension (`invoice.pdf.exe`) or a download mark.
  ([Safety when opening files](#safety-when-opening-files))
- A program disguised as a picture or document (`cat.jpg` that is really
  an `.exe`) is recognized by its first bytes and gets a red `!`.
  ([Programs disguised as documents](#programs-disguised-as-documents))
- Files that make something run just by opening their folder in Explorer,
  VS Code, a shell or Git (`autorun.inf`, `.vscode/tasks.json`, `.envrc`,
  Git hooks, `.scf`, remote `.url` files, ...) are pointed out.
  ([Files that run when a folder is opened](#files-that-run-when-a-folder-is-opened))
- File names are never passed through a shell, so a name cannot run commands.

**File operations do only what they say**

- Delete goes to the trash (Recycle Bin) by default, after a confirmation.
- Copy, move and delete never follow symbolic links or junctions, even if
  a folder is swapped for a link while they run.
  ([Links in copy, move and delete](#links-in-copy-move-and-delete))
- Copies drop the set-user-ID and set-group-ID bits (Linux, macOS) and skip
  devices and pipes.
- Copies keep the download mark (Windows Mark of the Web, macOS quarantine),
  so a copied download still gets the warnings.
  ([Download marks in copies](#download-marks-in-copies))
- Names typed for rename and new folders are refused when Windows would
  treat them differently than they look: `CON`, `nul.txt`, a trailing dot or
  space, `file:stream`, `C:foo`, `../x`.
  ([Names you type](#names-you-type-for-rename-and-new-folders))
- Syncing folders with their sub-folders copies only the files you select,
  never deletes, leaves newer files on the other side alone unless you pick
  them, and asks again about files that changed after the comparison.
  ([Comparing with sub-folders](#comparing-with-sub-folders-and-copying-the-differences))

**Looking never costs anything**

- Cloud files that are not on this computer (OneDrive "online-only",
  iCloud Drive) are listed but never read by the preview, the checks or the
  search, so looking does not download them.
- FIFOs and devices are never opened, so nothing hangs.
- The content search stays on the disk it started on (no wandering onto
  network shares or `/proc`), skips binary and very large files, and shows
  results with controls made visible.
  ([Searching file contents](#searching-file-contents-grep))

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
Intel Macs. See [macOS](#macos) for how keys and the Trash work there.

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
| Recent directories | `~/.local/share/wfiler/` | `%LOCALAPPDATA%\wfiler\` |

## Build and run

```sh
cargo run --release              # both panes start in the current directory
cargo run --release -- DIR       # both panes start in DIR
cargo run --release -- LEFT RIGHT
```

The binary is `target/release/wfiler` (`wfiler.exe` on Windows).
Requires Rust 1.89 or newer and a C linker; see [From source](#from-source).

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
| `C` | Compare the two folders (name / time / size / content): mark what differs, or with sub-folders list the files to copy |
| `Space` | Mark / unmark and move down |
| `a` | Mark all / clear marks |
| `.` | Show / hide hidden files |
| `Ctrl+r`, `F5` | Refresh |
| `/` | Incremental search: the cursor jumps to matching names as you type |
| `n` / `N` | Next / previous match of the last search |
| `f` | Filter: show only matching names (`*.txt` and other wildcards work) |
| `g` | Search the contents of the files below here (or in the marked items) |
| `s` | Sort menu: name / extension / size / time, reverse, directories first |
| `c` / `m` | Copy / move the marked files (or the one under the cursor) to the other pane |
| `d`, `Delete` | Delete to the trash (Recycle Bin on Windows), after confirmation |
| `D`, `Shift+Delete` | Delete permanently, after confirmation |
| `r` / `k` | Rename / make directory (`a/b` creates nested directories) |
| `Esc` | Cancel the running copy / move / delete (asks first), stop a content comparison, or clear the filter |
| `v`, `F3` | Preview the file under the cursor in the other pane, pointing out hidden text (on / off) |
| `J`, `Shift+Down` / `K`, `Shift+Up` | Scroll the preview a line (`Shift+PageDown` / `Shift+PageUp`: a page) |
| `}` / `{` | Jump to the next / previous finding in the preview |
| `i` | Properties of the entry under the cursor: size, times, permissions / attributes, safety checks |
| `?`, `F1` | Show the key list |
| `q` | Quit |

A `vim` preset is also built in (`preset = "vim"` in the config file). It
differs from the FD preset in these keys; everything else is the same
(`Enter`, `e`, `Tab`, `b` / `B` / `1`-`9`, `/` / `n` / `N`, `f`, `s`, `r`,
`O`, `w`, `C`, `i`, `?`, `q`, ...):

| Key | Action |
| --- | --- |
| `k` / `j` | Move cursor (`Up` / `Down` also work) |
| `Ctrl+b` / `Ctrl+f` | Page up / down |
| `g` / `G` | Jump to top / bottom |
| `l`, `Right` | Enter directory |
| `h`, `Left`, `Backspace` | Parent directory |
| `Ctrl+o` | Back (`Alt+Left`, `[` and `Alt+Right`, `]` also work) |
| `H` | Recent directories |
| `=` | Open the active pane's directory in the other pane |
| `v`, `Space` / `V` | Mark / mark all |
| `z` | Show / hide hidden files |
| `y` / `p` | Copy / move to the other pane |
| `D`, `Delete` / `X`, `Shift+Delete` | Delete to the trash / delete permanently |
| `K` | Make directory |
| `P`, `F3` | Preview on / off |
| `Ctrl+e` / `Ctrl+y`, `Ctrl+d` / `Ctrl+u` | Scroll the preview a line / a page (`Shift+` arrows and page keys also work) |

The vim preset has no `F5` (refresh is `Ctrl+r`).

Each pane remembers the directories it has visited, like a web browser:
back returns to the previous directory with the cursor on the entry it was
on, and forward undoes it. `[` and `]` are there for terminals that keep
`Alt+Left` / `Alt+Right` for themselves.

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

### Comparing the two folders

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

### Comparing with sub-folders and copying the differences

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

### Searching file contents (grep)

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

### File properties

`i` shows the properties of the entry under the cursor (of the current
folder on `..`) in a box over the panes. `Esc`, `q`, `i` or `Enter` closes
it; the arrow and page keys scroll it.

- **General**: name, location, kind (file, folder, link, pipe, device ...),
  size in bytes and in short form. For a link: what it points to, as
  written in the link, and whether that is a file, a folder or nothing
  (a broken link). A folder's total size is not counted.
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

### Safety when opening files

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
- has control or invisible characters in its name (see below);
- is a program, script or shortcut behind a picture, document or text
  name (`cat.jpg` that is really an `.exe`; see below);
- was downloaded from the internet (Windows "Mark of the Web", macOS
  quarantine; the dialog names the app that saved it, such as Safari);
- acts as soon as it is opened even though it looks like a setting: an
  Explorer command file (`.scf`), a `.url` or library file pointing to
  another computer, a `.desktop` launcher outside the usual places (see
  "Files that run when a folder is opened" below).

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
are never opened, and cloud files that are not on this computer (OneDrive
"online-only" on Windows, iCloud Drive on macOS) are skipped so that
looking never downloads them. Turn it off with
`[open] check_content = false`.

### Files that run when a folder is opened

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

### Preview and hidden instructions for AI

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

### Names you type for rename and new folders

When renaming (`r`) or making a directory (`k`), wfiler refuses names that
would not do what they look like, says why, and shows the field again with
what you typed so you can fix it:

| Name | Why it is refused |
|---|---|
| `../x`, `/x`, `\x` (Windows) | Leaves the current folder |
| Control characters (newline, tab, ESC, ...) | Hard to see and type, breaks scripts |
| `C:foo` (Windows) | A drive-relative path: it lands in drive C:'s current folder, not here |
| `file.txt:hidden` (Windows) | `:` makes an alternate data stream, a hidden part of a file most tools do not show |
| `CON`, `PRN`, `AUX`, `NUL`, `COM0`-`COM9`, `LPT0`-`LPT9`, `CONIN$`, `CONOUT$` (Windows, any case, also with an extension like `nul.txt`) | Reserved device names: they open a device instead of a file, and such files are hard to delete |
| A name ending in `.` or a space (Windows) | Windows drops it silently, so the file gets another name than the one typed and some tools cannot open or delete it |
| `<` `>` `"` `\|` `?` `*` (Windows) | Not allowed in Windows names |

On Linux and macOS the Windows-only rules do not apply: names like
`12:30 notes.txt` or `con.txt` are ordinary there.

### Links in copy, move and delete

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
  merged into a link that points to a folder.
- Copies on Linux and macOS drop the set-user-ID and set-group-ID bits, so a copied
  program never runs with its owner's rights. Devices, pipes and sockets are
  not copied (reading them could hang or never end).

### Download marks in copies

Files downloaded from the internet carry a mark saying so, and copying a
file with wfiler keeps it, so a copy is checked like the original when it
is opened:

- **Windows**: the "Mark of the Web" (the `Zone.Identifier` stream). It is
  what makes SmartScreen, Office Protected View and wfiler's own open check
  (see above) warn. Without it a copy would open with no warning at all.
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

While wfiler takes the mouse, the terminal no longer selects text with a
plain drag. Hold `Shift` while dragging to select text (Windows Terminal,
GNOME Terminal, Konsole, xterm and most others; iTerm2 uses `Option`). To
leave the mouse to the terminal altogether, set `mouse = false` in the config
file.

### Language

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

### Colors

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

## macOS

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
[`docs/config.example.ja.toml`](docs/config.example.ja.toml)). The sections
above about each feature show its settings too.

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
                 recent directories (recent.rs), bookmarks (bookmark.rs)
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
                 the properties of one entry (properties.rs)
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
(`RecentDirs::load`, `Bookmarks::load`). The content search results work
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
is in [docs/TESTING.md](docs/TESTING.md). Update them with the code.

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

wfiler is developed with [Claude Code](https://claude.com/claude-code),
Anthropic's generative AI coding tool. The maintainer makes the design
decisions and reviews and merges every change; commits written with Claude
say so in a `Co-Authored-By` line.

## Security

To report a vulnerability, see [SECURITY.md](SECURITY.md).

## License

MIT
