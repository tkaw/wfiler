//! Starting other programs: the system's default app for a file, and a
//! text editor.
//!
//! Opening with the default app is detached from the terminal (no shared
//! stdin/stdout), so a launcher can never draw over the TUI. Editing runs in
//! the foreground; the front end hands the terminal over to the editor while
//! it runs (see [`edit_command`]).

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Open `path` with the application the OS associates with it
/// (ShellExecute on Windows, `xdg-open` and friends on Linux).
///
/// Returns once the launcher has taken the request; the app itself keeps
/// running after wfiler exits.
pub fn open_with_default_app(path: &Path) -> io::Result<()> {
    #[cfg(all(unix, not(target_os = "macos")))]
    if !has_graphical_session(|k| std::env::var_os(k)) {
        return Err(io::Error::other(
            "no graphical session (DISPLAY / WAYLAND_DISPLAY not set); use the edit key instead",
        ));
    }
    open::that_detached(path)
}

/// Whether a desktop is there to show a GUI app. Under WSL the Windows
/// desktop is reachable even without an X server.
#[cfg(all(unix, not(target_os = "macos")))]
fn has_graphical_session(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> bool {
    ["DISPLAY", "WAYLAND_DISPLAY", "WSL_DISTRO_NAME"]
        .iter()
        .any(|k| var(k).is_some_and(|v| !v.is_empty()))
}

/// Editors tried, in order, when neither the config nor the environment
/// names one.
#[cfg(windows)]
const FALLBACK_EDITORS: &[&str] = &["notepad"];
#[cfg(not(windows))]
const FALLBACK_EDITORS: &[&str] = &["sensible-editor", "editor", "nano", "vi"];

/// The editor command line to use: the config's `editor`, else `$VISUAL`,
/// else `$EDITOR`, else the first of the OS defaults found on `PATH`.
pub fn resolve_editor(configured: Option<&[String]>) -> Vec<String> {
    resolve_editor_with(
        configured,
        |k| std::env::var(k).ok(),
        |p| find_program(p).is_some(),
    )
}

fn resolve_editor_with(
    configured: Option<&[String]>,
    var: impl Fn(&str) -> Option<String>,
    exists: impl Fn(&str) -> bool,
) -> Vec<String> {
    if let Some(cmd) = configured.filter(|c| c.first().is_some_and(|p| !p.trim().is_empty())) {
        return cmd.to_vec();
    }
    for key in ["VISUAL", "EDITOR"] {
        if let Some(cmd) = var(key)
            .map(|v| split_command(&v))
            .filter(|c| !c.is_empty())
        {
            return cmd;
        }
    }
    let fallback = FALLBACK_EDITORS
        .iter()
        .find(|p| exists(p))
        .unwrap_or(&FALLBACK_EDITORS[FALLBACK_EDITORS.len() - 1]);
    vec![fallback.to_string()]
}

/// Split a command line such as `code --wait` into words. Double or single
/// quotes group words with spaces (`"C:\Program Files\x.exe" -n`); a
/// backslash is an ordinary character so Windows paths work unquoted.
pub fn split_command(s: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    for c in s.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => cur.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                in_word = true;
            }
            None if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            None => {
                cur.push(c);
                in_word = true;
            }
        }
    }
    if in_word {
        words.push(cur);
    }
    words
}

/// Build the command that edits `path` with `editor` (as returned by
/// [`resolve_editor`]). The caller runs it with the terminal handed over.
pub fn edit_command(editor: &[String], path: &Path) -> io::Result<Command> {
    let (program, args) = editor
        .split_first()
        .ok_or_else(|| io::Error::other("no editor configured"))?;
    // Look the program up ourselves so that `code` finds `code.cmd` on
    // Windows (std only tries `.exe`). A bare name that is not found is an
    // error: handing it to the OS would search `PATH` again, relative
    // entries (`.`) included, and could run a program planted in the
    // folder wfiler was started from.
    let program = match find_program(program) {
        Some(p) => p,
        None if Path::new(program).components().count() > 1 => PathBuf::from(program),
        None => {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("editor \"{program}\" not found on PATH"),
            ))
        }
    };
    let mut cmd = Command::new(program);
    cmd.args(args).arg(path);
    Ok(cmd)
}

/// Find `name` on `PATH`, trying the `PATHEXT` extensions on Windows. A
/// name that contains a path separator is checked as given. Relative
/// `PATH` entries are skipped.
pub fn find_program(name: &str) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    if Path::new(name).components().count() > 1 {
        return candidates(Path::new(name))
            .into_iter()
            .find(|p| p.is_file());
    }
    search_path(name, &std::env::var_os("PATH")?)
}

/// Find `name` in the directories of `path` (a `PATH` value).
/// `PATH` without its relative entries (`.`, an empty entry, `bin`), or
/// `None` when it has none. wfiler sets this for itself at start, so that
/// the programs it starts by name (the opener, `xdg-open`, an editor) and
/// their children are never found in the current folder.
pub fn absolute_path_var(path: &std::ffi::OsStr) -> Option<OsString> {
    let all: Vec<PathBuf> = std::env::split_paths(path).collect();
    let kept: Vec<&PathBuf> = all.iter().filter(|d| d.is_absolute()).collect();
    if kept.len() == all.len() {
        return None;
    }
    std::env::join_paths(kept).ok()
}

fn search_path(name: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    // Relative entries ("." or an empty one) would find a program in the
    // folder wfiler was started from, which may be a downloaded one.
    std::env::split_paths(path)
        .filter(|d| d.is_absolute())
        .flat_map(|d| candidates(&d.join(name)))
        .find(|p| p.is_file())
}

/// `base` with each executable extension appended.
fn candidates(base: &Path) -> Vec<PathBuf> {
    executable_extensions()
        .iter()
        .map(|e| {
            let mut s = base.as_os_str().to_os_string();
            s.push(e);
            PathBuf::from(s)
        })
        .collect()
}

fn executable_extensions() -> Vec<OsString> {
    let mut exts = vec![OsString::new()];
    if cfg!(windows) {
        let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
        exts.extend(
            pathext
                .split(';')
                .filter(|e| !e.is_empty())
                .map(OsString::from),
        );
    }
    exts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(s: &[&str]) -> Vec<String> {
        s.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn splits_command_lines() {
        assert_eq!(split_command("vim"), words(&["vim"]));
        assert_eq!(
            split_command("  code   --wait "),
            words(&["code", "--wait"])
        );
        assert_eq!(
            split_command(r#""C:\Program Files\Notepad++\notepad++.exe" -multiInst"#),
            words(&[r"C:\Program Files\Notepad++\notepad++.exe", "-multiInst"])
        );
        assert_eq!(
            split_command("emacs -nw 'a b'"),
            words(&["emacs", "-nw", "a b"])
        );
        assert_eq!(
            split_command(r"C:\tools\ed.exe"),
            words(&[r"C:\tools\ed.exe"])
        );
        assert_eq!(split_command(r#""""#), words(&[""]));
        assert!(split_command("   ").is_empty());
    }

    #[test]
    fn editor_priority() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| {
                pairs
                    .iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| v.to_string())
            }
        };
        let none = |_: &str| false;
        let cfg = words(&["hx"]);
        let both = env(&[("VISUAL", "code --wait"), ("EDITOR", "vim")]);
        assert_eq!(resolve_editor_with(Some(&cfg), both, none), cfg);
        assert_eq!(
            resolve_editor_with(None, both, none),
            words(&["code", "--wait"])
        );
        // An empty setting is ignored.
        let empty_cfg = words(&[""]);
        let editor_only = env(&[("VISUAL", " "), ("EDITOR", "vim")]);
        assert_eq!(
            resolve_editor_with(Some(&empty_cfg), editor_only, none),
            words(&["vim"])
        );
        // Nothing set: the first OS default that exists, else the last one.
        let unset = env(&[]);
        let last = FALLBACK_EDITORS[FALLBACK_EDITORS.len() - 1];
        assert_eq!(resolve_editor_with(None, unset, none), words(&[last]));
        let first = FALLBACK_EDITORS[0];
        assert_eq!(
            resolve_editor_with(None, unset, |p: &str| p == first),
            words(&[first])
        );
    }

    #[test]
    fn edit_command_appends_the_path() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join("my-editor");
        std::fs::write(&exe, "").unwrap();
        let cmd =
            edit_command(&words(&[exe.to_str().unwrap(), "-n"]), Path::new("a b.txt")).unwrap();
        assert_eq!(cmd.get_program(), exe.as_os_str());
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args, ["-n", "a b.txt"]);
        assert!(edit_command(&[], Path::new("x")).is_err());
    }

    #[test]
    fn missing_editor_is_an_error_not_a_path_search() {
        // Falling back to the bare name would let the OS search PATH, "."
        // included, and run a program planted in the current folder.
        let e = edit_command(&words(&["no-such-editor-xyz"]), Path::new("a")).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
        // A path is used as given; the OS does not search PATH for it.
        let cmd = edit_command(&words(&["./no-such-editor-xyz"]), Path::new("a")).unwrap();
        assert_eq!(cmd.get_program(), "./no-such-editor-xyz");
    }

    #[test]
    fn relative_entries_are_removed_from_path_var() {
        let abs = std::env::current_dir().unwrap();
        let clean = std::env::join_paths([&abs]).unwrap();
        assert_eq!(absolute_path_var(&clean), None, "nothing to remove");
        for entry in [".", "", "bin", "./x"] {
            let path =
                std::env::join_paths([abs.as_os_str(), std::ffi::OsStr::new(entry)]).unwrap();
            assert_eq!(
                absolute_path_var(&path),
                Some(clean.clone()),
                "PATH entry {entry:?}"
            );
        }
    }

    #[test]
    fn relative_path_entries_are_skipped() {
        // cargo runs tests in the crate folder, which holds Cargo.toml.
        let here = std::env::current_dir().unwrap();
        assert!(here.join("Cargo.toml").is_file());
        for entry in [".", "", "./"] {
            let path = std::env::join_paths([entry]).unwrap();
            assert_eq!(search_path("Cargo.toml", &path), None, "PATH={entry:?}");
        }
        let path = std::env::join_paths([&here]).unwrap();
        assert_eq!(
            search_path("Cargo.toml", &path),
            Some(here.join("Cargo.toml"))
        );
    }

    #[test]
    fn finds_programs_by_path() {
        let tmp = tempfile::tempdir().unwrap();
        let exe = tmp.path().join("tool");
        std::fs::write(&exe, "").unwrap();
        assert_eq!(find_program(exe.to_str().unwrap()), Some(exe));
        assert_eq!(
            find_program(tmp.path().join("nope").to_str().unwrap()),
            None
        );
        assert_eq!(find_program(""), None);
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn graphical_session_detection() {
        let with = |k: &'static str, v: &'static str| {
            move |n: &str| (n == k).then(|| std::ffi::OsString::from(v))
        };
        assert!(has_graphical_session(with("DISPLAY", ":0")));
        assert!(has_graphical_session(with("WAYLAND_DISPLAY", "wayland-0")));
        assert!(has_graphical_session(with("WSL_DISTRO_NAME", "Ubuntu")));
        assert!(!has_graphical_session(with("DISPLAY", "")));
        assert!(!has_graphical_session(|_: &str| None));
    }
}
