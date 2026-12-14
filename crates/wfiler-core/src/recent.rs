//! Recently used directories, kept across runs.
//!
//! Every directory a pane shows is moved to the front of the list. The
//! list is capped (see [`RecentDirs::max`]) and, unless saving is turned
//! off, written to a small text file in the user's data directory after
//! each change, so it survives a crash too.
//!
//! The file is private data: on Unix it is created readable by the owner
//! only (0600, its directory 0700), and it is replaced atomically (written
//! to a temporary file next to it, then renamed). Reading is defensive:
//! the file is size-capped, it is not read when someone else could have
//! changed it (the rule of the config file, see [`crate::trust`]: they
//! could slip in a directory of their choosing), and lines that are not
//! absolute paths are skipped. Paths with a line break, or (on Unix) names that are not valid
//! UTF-8, are not recorded.
//!
//! The front end decides where the file lives (it knows the OS data
//! directory); the core only reads and writes the path it is given.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::lang::Lang;
use crate::trust;

/// The default number of directories kept.
pub const DEFAULT_MAX: usize = 50;
/// The largest number allowed in the config file.
pub const MAX_LIMIT: usize = 1000;
/// Files larger than this are not read (they are not ours).
const MAX_FILE_BYTES: u64 = 1 << 20;
const HEADER: &str = "# wfiler recent directories v1";

/// The recently used directories, most recent first.
#[derive(Debug, Clone, Default)]
pub struct RecentDirs {
    dirs: Vec<PathBuf>,
    max: usize,
    /// Where the list is saved; `None` keeps it for this session only.
    file: Option<PathBuf>,
}

impl RecentDirs {
    /// A list that lives only as long as the program (nothing is read or
    /// written). `max` = 0 turns recording off.
    pub fn in_memory(max: usize) -> Self {
        RecentDirs {
            dirs: Vec::new(),
            max: max.min(MAX_LIMIT),
            file: None,
        }
    }

    /// Load the list saved in `file` (a missing file is an empty list) and
    /// keep saving to it. On a read error the list starts empty and the
    /// error is returned with it; saving still goes to `file`.
    pub fn load(file: impl Into<PathBuf>, max: usize) -> (Self, Option<io::Error>) {
        let file = file.into();
        let mut list = RecentDirs::in_memory(max);
        let err = match read_list(&file) {
            Ok(dirs) => {
                list.dirs = dirs;
                list.dirs.truncate(list.max);
                None
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => Some(e),
        };
        // A file others can change is left alone, also when saving.
        if !err.as_ref().is_some_and(is_untrusted) {
            list.file = Some(file);
        }
        (list, err)
    }

    /// The directories, most recent first.
    pub fn dirs(&self) -> &[PathBuf] {
        &self.dirs
    }

    pub fn max(&self) -> usize {
        self.max
    }

    /// Whether directories are recorded at all (`max` > 0).
    pub fn is_enabled(&self) -> bool {
        self.max > 0
    }

    /// The file the list is saved to, if any.
    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// Move `dir` to the front (adding it if new) and save. Returns
    /// whether the list changed.
    pub fn touch(&mut self, dir: &Path) -> io::Result<bool> {
        if !self.is_enabled() || !recordable(dir) {
            return Ok(false);
        }
        if self.dirs.first().is_some_and(|d| d == dir) {
            return Ok(false);
        }
        self.dirs.retain(|d| d != dir);
        self.dirs.insert(0, dir.to_path_buf());
        self.dirs.truncate(self.max);
        self.save().map(|_| true)
    }

    /// Take `dir` off the list and save. Returns whether it was there.
    pub fn remove(&mut self, dir: &Path) -> io::Result<bool> {
        let before = self.dirs.len();
        self.dirs.retain(|d| d != dir);
        if self.dirs.len() == before {
            return Ok(false);
        }
        self.save().map(|_| true)
    }

    /// Forget every directory and delete the saved file (also when saving
    /// is off, in case an earlier run left one behind).
    pub fn clear(&mut self) -> io::Result<()> {
        self.dirs.clear();
        match &self.file {
            Some(f) => match fs::remove_file(f) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
            None => Ok(()),
        }
    }

    /// Write the list to its file (nothing when it is kept in memory).
    pub fn save(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let mut text = String::from(HEADER);
        text.push('\n');
        for d in &self.dirs {
            if let Some(s) = d.to_str() {
                text.push_str(s);
                text.push('\n');
            }
        }
        write_private(file, text.as_bytes())
    }
}

/// Only absolute paths that fit on one line of the file.
pub(crate) fn recordable(dir: &Path) -> bool {
    dir.is_absolute() && dir.to_str().is_some_and(|s| !s.contains(['\n', '\r']))
}

/// Whether `e` says the file could be changed by someone else (see
/// [`read_capped`]).
pub(crate) fn is_untrusted(e: &io::Error) -> bool {
    e.get_ref().is_some_and(|i| i.is::<trust::Problem>())
}

/// `e` from loading a list, in `lang`, with how to fix it when the file
/// could be changed by someone else.
pub fn error_message(e: &io::Error, lang: Lang) -> String {
    match e.get_ref().and_then(|i| i.downcast_ref::<trust::Problem>()) {
        Some(p) => format!("{} ({})", p.message(lang), p.hint(lang)),
        None => e.to_string(),
    }
}

/// Read a small text file of ours (at most 1 MiB; invalid UTF-8 is
/// replaced, not an error). A file that someone else could have changed
/// is not read: the error holds the [`trust::Problem`].
pub(crate) fn read_capped(file: &Path) -> io::Result<String> {
    let f = fs::File::open(file)?;
    if let Some(problem) = trust::check(&f, file)? {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, problem));
    }
    if f.metadata()?.len() > MAX_FILE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} is too large", file.display()),
        ));
    }
    let mut bytes = Vec::new();
    f.take(MAX_FILE_BYTES).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn read_list(file: &Path) -> io::Result<Vec<PathBuf>> {
    let text = read_capped(file)?;
    let mut out: Vec<PathBuf> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let p = PathBuf::from(line);
        if recordable(&p) && !out.contains(&p) {
            out.push(p);
        }
    }
    Ok(out)
}

/// Replace `file` with `data`, readable by the owner only on Unix.
pub(crate) fn write_private(file: &Path, data: &[u8]) -> io::Result<()> {
    let dir = file
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    create_private_dir(dir)?;
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.tmp", std::process::id()));
    let result = (|| {
        let mut f = open_private(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, file)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(unix)]
fn create_private_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    if dir.is_dir() {
        return Ok(());
    }
    fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
}

#[cfg(not(unix))]
fn create_private_dir(dir: &Path) -> io::Result<()> {
    // The per-user data folder (%LOCALAPPDATA%) is already private.
    fs::create_dir_all(dir)
}

#[cfg(unix)]
fn open_private(path: &Path) -> io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

#[cfg(not(unix))]
fn open_private(path: &Path) -> io::Result<fs::File> {
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn abs(name: &str) -> PathBuf {
        std::env::temp_dir().join(name)
    }

    #[test]
    fn touch_moves_to_front_and_caps() {
        let mut r = RecentDirs::in_memory(3);
        for n in ["a", "b", "c", "b", "d"] {
            r.touch(&abs(n)).unwrap();
        }
        assert_eq!(r.dirs(), [abs("d"), abs("b"), abs("c")]);
        assert!(!r.touch(&abs("d")).unwrap(), "already first");
        assert!(r.remove(&abs("b")).unwrap());
        assert!(!r.remove(&abs("b")).unwrap());
        assert_eq!(r.dirs(), [abs("d"), abs("c")]);
        // Relative paths and line breaks are never recorded.
        assert!(!r.touch(Path::new("relative")).unwrap());
        assert!(!r.touch(&abs("x\ny")).unwrap());
        assert_eq!(r.dirs().len(), 2);
    }

    #[test]
    fn zero_turns_recording_off() {
        let mut r = RecentDirs::in_memory(0);
        assert!(!r.is_enabled());
        assert!(!r.touch(&abs("a")).unwrap());
        assert!(r.dirs().is_empty());
    }

    #[test]
    fn saves_loads_and_clears() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("sub").join("recent.txt");
        let (mut r, err) = RecentDirs::load(&file, 10);
        assert!(err.is_none(), "missing file is fine");
        r.touch(&abs("one")).unwrap();
        r.touch(&abs("二")).unwrap();
        let (r2, err) = RecentDirs::load(&file, 10);
        assert!(err.is_none());
        assert_eq!(r2.dirs(), [abs("二"), abs("one")]);
        // A smaller limit keeps the most recent.
        let (r3, _) = RecentDirs::load(&file, 1);
        assert_eq!(r3.dirs(), [abs("二")]);
        // No temporary files are left behind.
        let names: Vec<_> = fs::read_dir(file.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["recent.txt"]);
        r.clear().unwrap();
        assert!(r.dirs().is_empty());
        assert!(!file.exists());
        r.clear().unwrap(); // twice is fine
    }

    #[cfg(unix)]
    #[test]
    fn file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("wfiler");
        let file = dir.join("recent.txt");
        let (mut r, _) = RecentDirs::load(&file, 10);
        r.touch(&abs("a")).unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&file), 0o600);
        assert_eq!(mode(&dir), 0o700);
    }

    #[test]
    fn reading_skips_junk_and_duplicates() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("recent.txt");
        let a = abs("a");
        let text = format!(
            "{HEADER}\r\n{}\r\nrelative/path\n\n# comment\n{}\n",
            a.display(),
            a.display()
        );
        fs::write(&file, text).unwrap();
        let (r, err) = RecentDirs::load(&file, 10);
        assert!(err.is_none());
        assert_eq!(r.dirs(), [a]);
    }

    #[cfg(unix)]
    #[test]
    fn file_others_can_change_is_not_read_or_written() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("recent.txt");
        fs::write(&file, format!("{HEADER}\n{}\n", abs("a").display())).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o666)).unwrap();
        let (mut r, err) = RecentDirs::load(&file, 10);
        let err = err.unwrap();
        assert!(is_untrusted(&err));
        assert!(error_message(&err, Lang::Ja).contains("chmod go-w"));
        assert!(r.dirs().is_empty());
        assert!(r.file().is_none());
        r.touch(&abs("b")).unwrap();
        assert!(fs::read_to_string(&file).unwrap().contains("/a"));
    }

    #[test]
    fn huge_file_is_not_read() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("recent.txt");
        fs::write(&file, vec![b'x'; (MAX_FILE_BYTES + 1) as usize]).unwrap();
        let (r, err) = RecentDirs::load(&file, 10);
        assert!(err.is_some());
        assert!(r.dirs().is_empty());
    }
}
