//! Bookmarked directories, kept in a small TOML file you can edit by hand.
//!
//! ```toml
//! [[bookmark]]
//! name = "Projects"          # optional; the path is shown without one
//! path = "~/src"             # absolute, or starting with ~ (home)
//!
//! [[bookmark]]
//! path = 'D:\Photos'
//! ```
//!
//! The order in the file is the order of the list; the first nine are on
//! the keys 1 to 9 (fd preset). wfiler rewrites the file after each change
//! made in the program (comments are not kept). Before each change and when
//! the list is opened, the file is read again if it changed on disk, so
//! edits made by hand or by another wfiler are picked up, not overwritten.
//! If the file cannot be read (a syntax error, say), the list keeps what it
//! had and nothing is saved until the file is fixed, so a hand edit is
//! never lost.
//!
//! The file is written like the recent directories: owner-only on Unix
//! (0600 in a 0700 directory), replaced atomically, and read with a size
//! cap. Like the config file, it is not used when someone else could change
//! it (see [`crate::trust`]): they could point a bookmark somewhere else.
//! Names lose control characters, so they cannot drive the terminal.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::Deserialize;

use crate::config::{self, ReadError};
use crate::lang::Lang;
use crate::recent::write_private;
use crate::trust;

/// The most bookmarks a file may hold.
pub const MAX_BOOKMARKS: usize = 1000;
/// Names are cut to this many characters.
pub const MAX_NAME_CHARS: usize = 100;

const HEADER: &str = "\
# wfiler bookmarks. You can edit this file by hand. wfiler rewrites it when
# bookmarks are added, renamed, moved or removed in the program, so comments
# are not kept. The order here is the order of the list; the first nine are
# on the keys 1 to 9. path: absolute, or starting with ~ (your home folder).
# name: optional, shown instead of the path.
# wfiler のブックマーク。手で編集できます（wfiler で変更すると書き直され、
# コメントは残りません）。ここでの順が一覧の順で、先頭 9 件は数字キー 1〜9
# で移動できます。path は絶対パスか ~（ホーム）で始まるパス、name は省略可。
";

/// One bookmarked directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    pub path: PathBuf,
    /// Shown instead of the path, if set.
    pub name: Option<String>,
    /// The path as written in the file when it starts with `~`, kept so
    /// saving does not expand it.
    written: Option<String>,
}

impl Bookmark {
    pub fn new(path: impl Into<PathBuf>, name: Option<&str>) -> Self {
        Bookmark {
            path: path.into(),
            name: name.and_then(clean_name),
            written: None,
        }
    }

    /// The name, or the path when there is none.
    pub fn label(&self) -> String {
        match &self.name {
            Some(n) => n.clone(),
            None => self.path.display().to_string(),
        }
    }
}

/// A name as kept: control characters dropped, spaces trimmed, at most
/// [`MAX_NAME_CHARS`] characters. Empty means no name.
pub fn clean_name(name: &str) -> Option<String> {
    let s: String = name.chars().filter(|c| !c.is_control()).collect();
    let s: String = s.trim().chars().take(MAX_NAME_CHARS).collect();
    let s = s.trim_end().to_string();
    (!s.is_empty()).then_some(s)
}

/// Why the bookmarks file is not used.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Problem {
    /// It cannot be read or parsed.
    Read(String),
    /// Someone else could have changed it.
    Untrusted(trust::Problem),
}

impl Problem {
    fn message(&self, lang: Lang) -> String {
        match self {
            Problem::Read(e) => e.clone(),
            Problem::Untrusted(p) => {
                let (why, hint) = (p.message(lang), p.hint(lang));
                crate::tr!(lang, "{why}; {hint}", "{why}。{hint}")
            }
        }
    }
}

/// The bookmarks, in list order.
#[derive(Debug, Clone, Default)]
pub struct Bookmarks {
    items: Vec<Bookmark>,
    /// Where they are saved; `None` keeps them for this session only.
    file: Option<PathBuf>,
    /// The home directory, for `~` in the file.
    home: Option<PathBuf>,
    /// Size and time of the file when it was last read or written.
    stamp: Option<(u64, Option<SystemTime>)>,
    /// Why the file could not be read. Nothing is saved meanwhile.
    problem: Option<Problem>,
}

impl Bookmarks {
    /// Bookmarks that live only as long as the program.
    pub fn in_memory() -> Self {
        Bookmarks::default()
    }

    /// Load the bookmarks saved in `file` (a missing file is an empty
    /// list) and keep saving to it. `home` expands a leading `~`. On a read
    /// error the list starts empty, the error is returned, and nothing is
    /// saved until the file can be read (see [`Bookmarks::problem`]).
    pub fn load(file: impl Into<PathBuf>, home: Option<PathBuf>) -> (Self, Option<String>) {
        let mut b = Bookmarks {
            file: Some(file.into()),
            home,
            ..Bookmarks::default()
        };
        b.reload_if_changed();
        let err = b.problem(Lang::En);
        (b, err)
    }

    /// The bookmarks, in list order.
    pub fn items(&self) -> &[Bookmark] {
        &self.items
    }

    /// The `n`-th bookmark, counting from 1.
    pub fn nth(&self, n: usize) -> Option<&Bookmark> {
        n.checked_sub(1).and_then(|i| self.items.get(i))
    }

    /// The position of `dir` in the list, counting from 1.
    pub fn number_of(&self, dir: &Path) -> Option<usize> {
        self.items.iter().position(|b| b.path == dir).map(|i| i + 1)
    }

    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// Why the file could not be read, if it could not. Changes are
    /// refused until it is fixed.
    pub fn problem(&self, lang: Lang) -> Option<String> {
        self.problem.as_ref().map(|p| p.message(lang))
    }

    /// Whether the file could not be read (see [`Bookmarks::problem`]).
    pub fn has_problem(&self) -> bool {
        self.problem.is_some()
    }

    /// Read the file again if it changed on disk since it was last read
    /// or written. Returns whether anything changed (the list, or a
    /// problem appeared or went away).
    pub fn reload_if_changed(&mut self) -> bool {
        let Some(file) = self.file.clone() else {
            return false;
        };
        let stamp = match fs::metadata(&file) {
            Ok(m) => Some((m.len(), m.modified().ok())),
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => {
                let changed = self.problem.is_none();
                self.problem = Some(Problem::Read(e.to_string()));
                return changed;
            }
        };
        // Fixing the permissions changes neither size nor time: check again.
        let untrusted = matches!(self.problem, Some(Problem::Untrusted(_)));
        if stamp.is_some() && stamp == self.stamp && !untrusted {
            return false;
        }
        let Some(_) = stamp else {
            // No file: deleted by hand (an empty list now) or never saved.
            let changed = self.stamp.is_some() || self.problem.is_some();
            if self.stamp.is_some() {
                self.items.clear();
            }
            self.stamp = None;
            self.problem = None;
            return changed;
        };
        self.stamp = stamp;
        let parsed = match config::read_file(&file) {
            // Deleted just now: an empty list, as above.
            Ok(text) => {
                parse(&text.unwrap_or_default(), self.home.as_deref()).map_err(Problem::Read)
            }
            Err(ReadError::Io(e)) => Err(Problem::Read(e.to_string())),
            Err(ReadError::Untrusted(p)) => Err(Problem::Untrusted(p)),
        };
        match parsed {
            Ok(items) => {
                let changed = items != self.items || self.problem.is_some();
                self.items = items;
                self.problem = None;
                changed
            }
            Err(e) => {
                let changed = self.problem.as_ref() != Some(&e);
                self.problem = Some(e);
                changed
            }
        }
    }

    /// Pick up outside changes, then refuse if the file is broken.
    fn prepare(&mut self) -> io::Result<()> {
        self.reload_if_changed();
        match &self.problem {
            Some(p) => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                p.message(Lang::En),
            )),
            None => Ok(()),
        }
    }

    /// Add `dir` at the end and save. Returns `false` when it is already
    /// there (nothing changes).
    pub fn add(&mut self, dir: &Path, name: Option<&str>) -> io::Result<bool> {
        self.prepare()?;
        if self.number_of(dir).is_some() {
            return Ok(false);
        }
        if !dir.is_absolute() || dir.to_str().is_none_or(|s| s.contains(char::is_control)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("{} cannot be bookmarked", dir.display()),
            ));
        }
        if self.items.len() >= MAX_BOOKMARKS {
            return Err(io::Error::other(format!(
                "too many bookmarks (at most {MAX_BOOKMARKS})"
            )));
        }
        self.items.push(Bookmark::new(dir, name));
        self.save().map(|_| true)
    }

    /// Take `dir` off the list and save. Returns whether it was there.
    pub fn remove(&mut self, dir: &Path) -> io::Result<bool> {
        self.prepare()?;
        let before = self.items.len();
        self.items.retain(|b| b.path != dir);
        if self.items.len() == before {
            return Ok(false);
        }
        self.save().map(|_| true)
    }

    /// Set the name of `dir` (`None` or blank: no name) and save. Returns
    /// whether it is bookmarked.
    pub fn rename(&mut self, dir: &Path, name: Option<&str>) -> io::Result<bool> {
        self.prepare()?;
        let Some(b) = self.items.iter_mut().find(|b| b.path == dir) else {
            return Ok(false);
        };
        let name = name.and_then(clean_name);
        if b.name == name {
            return Ok(true);
        }
        b.name = name;
        self.save().map(|_| true)
    }

    /// Move `dir` one place up (`up`) or down and save. Returns its new
    /// number (from 1), or `None` when it is not bookmarked or already at
    /// that end.
    pub fn move_one(&mut self, dir: &Path, up: bool) -> io::Result<Option<usize>> {
        self.prepare()?;
        let Some(i) = self.items.iter().position(|b| b.path == dir) else {
            return Ok(None);
        };
        let j = if up {
            match i.checked_sub(1) {
                Some(j) => j,
                None => return Ok(None),
            }
        } else if i + 1 < self.items.len() {
            i + 1
        } else {
            return Ok(None);
        };
        self.items.swap(i, j);
        self.save().map(|_| Some(j + 1))
    }

    /// Write the list to its file (nothing when kept in memory, or while
    /// the file has a problem).
    pub fn save(&mut self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        if let Some(p) = &self.problem {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                p.message(Lang::En),
            ));
        }
        write_private(file, to_toml(&self.items).as_bytes())?;
        self.stamp = fs::metadata(file)
            .ok()
            .map(|m| (m.len(), m.modified().ok()));
        Ok(())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawFile {
    #[serde(default)]
    bookmark: Vec<RawBookmark>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBookmark {
    path: String,
    #[serde(default)]
    name: Option<String>,
}

fn parse(text: &str, home: Option<&Path>) -> Result<Vec<Bookmark>, String> {
    let raw: RawFile = toml::from_str(text).map_err(|e| {
        let msg = e.to_string();
        msg.lines().next().unwrap_or(&msg).to_string()
    })?;
    if raw.bookmark.len() > MAX_BOOKMARKS {
        return Err(format!("too many bookmarks (at most {MAX_BOOKMARKS})"));
    }
    let mut out: Vec<Bookmark> = Vec::new();
    for (i, rb) in raw.bookmark.into_iter().enumerate() {
        let n = i + 1;
        if rb.path.contains(char::is_control) {
            return Err(format!("bookmark {n}: the path has a control character"));
        }
        let (path, written) = match expand_home(&rb.path, home) {
            Some(p) => (p, Some(rb.path.clone())),
            None => (PathBuf::from(&rb.path), None),
        };
        if !path.is_absolute() {
            return Err(format!(
                "bookmark {n}: path {:?} is not absolute (start it with / , a drive like C:\\ or ~)",
                rb.path
            ));
        }
        if out.iter().any(|b| b.path == path) {
            continue;
        }
        out.push(Bookmark {
            path,
            name: rb.name.as_deref().and_then(clean_name),
            written,
        });
    }
    Ok(out)
}

/// `~`, `~/x` (and `~\x` on Windows) under `home`; `None` for other paths.
fn expand_home(s: &str, home: Option<&Path>) -> Option<PathBuf> {
    let rest = s.strip_prefix('~')?;
    let home = home?;
    if rest.is_empty() {
        return Some(home.to_path_buf());
    }
    let seps: &[char] = if cfg!(windows) { &['/', '\\'] } else { &['/'] };
    let rest = rest.strip_prefix(seps)?;
    Some(home.join(rest))
}

fn to_toml(items: &[Bookmark]) -> String {
    let mut out = String::from(HEADER);
    for b in items {
        out.push_str("\n[[bookmark]]\n");
        if let Some(n) = &b.name {
            out.push_str(&format!("name = {}\n", toml_string(n)));
        }
        let path = match &b.written {
            Some(w) => w.clone(),
            None => b.path.to_string_lossy().into_owned(),
        };
        out.push_str(&format!("path = {}\n", toml_string(&path)));
    }
    out
}

/// A TOML string: a literal string ('C:\Users') when possible, as it is
/// the easiest to read and edit, else a basic string with escapes.
fn toml_string(s: &str) -> String {
    if !s.contains(['\'']) && !s.contains(char::is_control) {
        return format!("'{s}'");
    }
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn abs(name: &str) -> PathBuf {
        std::env::temp_dir().join(name)
    }

    fn paths(b: &Bookmarks) -> Vec<PathBuf> {
        b.items().iter().map(|b| b.path.clone()).collect()
    }

    #[test]
    fn add_rename_move_remove() {
        let mut b = Bookmarks::in_memory();
        assert!(b.add(&abs("a"), None).unwrap());
        assert!(b.add(&abs("b"), Some("  Bee\u{1b}[31m ")).unwrap());
        assert!(!b.add(&abs("a"), Some("again")).unwrap(), "already there");
        assert!(b.add(Path::new("relative"), None).is_err());
        assert_eq!(b.nth(2).unwrap().name.as_deref(), Some("Bee[31m"));
        assert_eq!(b.nth(1).unwrap().label(), abs("a").display().to_string());
        assert!(b.nth(0).is_none() && b.nth(3).is_none());
        assert_eq!(b.number_of(&abs("b")), Some(2));

        assert!(b.rename(&abs("a"), Some("Aye")).unwrap());
        assert!(b.rename(&abs("b"), Some("   ")).unwrap());
        assert_eq!(b.nth(2).unwrap().name, None);
        assert!(!b.rename(&abs("zz"), Some("x")).unwrap());

        assert_eq!(b.move_one(&abs("b"), true).unwrap(), Some(1));
        assert_eq!(paths(&b), [abs("b"), abs("a")]);
        assert_eq!(b.move_one(&abs("b"), true).unwrap(), None, "at the top");
        assert_eq!(b.move_one(&abs("a"), false).unwrap(), None, "at the end");
        assert!(b.remove(&abs("b")).unwrap());
        assert!(!b.remove(&abs("b")).unwrap());
        assert_eq!(paths(&b), [abs("a")]);
        assert_eq!(clean_name(&"x".repeat(500)).unwrap().len(), MAX_NAME_CHARS);
    }

    #[test]
    fn saves_and_loads_a_hand_editable_file() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("cfg").join("bookmarks.toml");
        let (mut b, err) = Bookmarks::load(&file, None);
        assert!(err.is_none(), "missing file is fine");
        let odd = abs("it's \"odd\"");
        b.add(&abs("one"), Some("最初")).unwrap();
        b.add(&odd, None).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("# wfiler bookmarks"));
        assert!(text.contains("name = '最初'"), "{text}");
        let (again, err) = Bookmarks::load(&file, None);
        assert!(err.is_none(), "{err:?}");
        assert_eq!(again.items(), b.items());
        assert_eq!(again.nth(2).unwrap().path, odd);
        // No temporary files are left behind.
        let names: Vec<_> = fs::read_dir(file.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["bookmarks.toml"]);
    }

    #[test]
    fn hand_edits_are_read_and_never_overwritten() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("bookmarks.toml");
        let home = tmp.path().join("home");
        let a = abs("a");
        let text = format!(
            "# mine\n[[bookmark]]\npath = '~/src'\nname = 'Source'\n\n[[bookmark]]\npath = {}\n[[bookmark]]\npath = {}\n",
            toml_string(&a.to_string_lossy()),
            toml_string(&a.to_string_lossy()),
        );
        fs::write(&file, text).unwrap();
        let (mut b, err) = Bookmarks::load(&file, Some(home.clone()));
        assert!(err.is_none(), "{err:?}");
        // ~ is expanded, duplicates dropped.
        assert_eq!(paths(&b), [home.join("src"), a.clone()]);
        // Saving keeps "~/src" as written.
        b.add(&abs("new"), None).unwrap();
        assert!(fs::read_to_string(&file)
            .unwrap()
            .contains("path = '~/src'"));

        // A broken file: the list stays, nothing is saved.
        let broken = "[[bookmark]]\npath = \n";
        // Different length, so the change is seen even with a coarse clock.
        fs::write(&file, broken).unwrap();
        assert!(b.reload_if_changed());
        assert!(b.has_problem());
        assert_eq!(b.items().len(), 3);
        let e = b.add(&abs("x"), None).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidData);
        assert!(b.remove(&a).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), broken);

        // Fixed by hand: picked up before the next change.
        let fixed = abs("fixed");
        let text = format!(
            "[[bookmark]]\npath = {}\nname = 'F'\n",
            toml_string(&fixed.to_string_lossy())
        );
        fs::write(&file, text).unwrap();
        assert!(b.add(&abs("y"), None).unwrap());
        assert!(!b.has_problem());
        assert_eq!(paths(&b), [fixed, abs("y")]);
        assert_eq!(b.nth(1).unwrap().name.as_deref(), Some("F"));

        // Deleted by hand: an empty list.
        fs::remove_file(&file).unwrap();
        assert!(b.reload_if_changed());
        assert!(b.items().is_empty());
    }

    #[test]
    fn rejects_bad_entries() {
        for text in [
            "[[bookmark]]\npath = 'relative/dir'\n",
            "[[bookmark]]\nname = 'no path'\n",
            "[[bookmark]]\npath = '/x'\ncolour = 'red'\n",
            "[[bookmark]]\npath = \"/x\\ny\"\n",
            "[[bookmark]]\npath = '~/x'\n", // no home known
        ] {
            assert!(parse(text, None).is_err(), "{text}");
        }
        assert!(parse("", None).unwrap().is_empty());
    }

    #[test]
    fn toml_strings_round_trip() {
        for s in ["C:\\Users\\me", "it's", "a\"b\\c", "tab\there", "日本語"] {
            let text = format!("v = {}", toml_string(s));
            let v: toml::Table = toml::from_str(&text).unwrap();
            assert_eq!(v["v"].as_str(), Some(s), "{text}");
        }
        assert_eq!(toml_string("C:\\Users"), "'C:\\Users'");
    }

    #[cfg(unix)]
    #[test]
    fn file_others_can_change_is_not_used() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("bookmarks.toml");
        let text = format!(
            "[[bookmark]]\npath = {}\n",
            toml_string(&abs("a").to_string_lossy())
        );
        fs::write(&file, &text).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o666)).unwrap();
        let (mut b, err) = Bookmarks::load(&file, None);
        assert!(err.unwrap().contains("other users"));
        assert!(b.items().is_empty());
        assert!(b.problem(Lang::Ja).unwrap().contains("chmod go-w"));
        // Nothing is written to it either.
        assert!(b.add(&abs("b"), None).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), text);
        // Fixed: used again.
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
        assert!(b.add(&abs("b"), None).unwrap());
        assert_eq!(paths(&b), [abs("a"), abs("b")]);
    }

    #[cfg(unix)]
    #[test]
    fn file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("wfiler").join("bookmarks.toml");
        let (mut b, _) = Bookmarks::load(&file, None);
        b.add(&abs("a"), None).unwrap();
        let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
}
