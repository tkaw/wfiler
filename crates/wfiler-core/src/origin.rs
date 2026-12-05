//! Marks that say where a file came from, kept when a file is copied.
//!
//! Browsers and mail programs tag what they download so the system can warn
//! before it is opened:
//!
//! - Windows: the *Mark of the Web*, an alternate data stream named
//!   `Zone.Identifier` (`ZoneId=3` = the internet). SmartScreen, Office
//!   Protected View and the "this file came from another computer" prompt
//!   rely on it, and wfiler's own open check reads it ([`crate::safety`]).
//! - macOS: the `com.apple.quarantine` extended attribute. Gatekeeper
//!   checks a quarantined program before its first run, and wfiler's own
//!   open check reads it too ([`crate::safety`]). Browsers also record the
//!   download address in `com.apple.metadata:kMDItemWhereFroms`.
//! - Linux: the `user.xdg.origin.url` and `user.xdg.referrer.url` extended
//!   attributes some browsers set (freedesktop.org convention). Nothing
//!   enforces them, but they record where the file came from.
//!
//! wfiler copies file contents itself (in chunks, for progress and
//! cancellation), which on its own would drop these marks and silently
//! "launder" a download. [`Origin::read`] takes the marks from the source
//! and [`Origin::write`] puts them on the copy.
//!
//! Another platform's mark only needs a backend here: [`crate::ops`] does
//! not change.

use std::fs;
use std::io;
use std::path::Path;

/// The largest mark kept. Real ones are a few hundred bytes; anything
/// bigger is not a mark we know and is not worth holding in memory.
const MAX_MARK: usize = 64 * 1024;

/// The origin marks of one file. Empty for most files.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Origin {
    marks: Vec<Mark>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Mark {
    /// Which mark (stream or attribute name), from [`imp::MARKS`].
    name: &'static str,
    value: Vec<u8>,
}

impl Origin {
    /// Read the marks of the file at `path`, open as `file`. Marks that
    /// cannot be read are treated as absent: a file system without
    /// streams or extended attributes has none.
    pub fn read(path: &Path, file: &fs::File) -> Origin {
        let marks = imp::MARKS
            .iter()
            .filter_map(|&name| {
                let value = imp::get(path, file, name).ok().flatten()?;
                Some(Mark { name, value })
            })
            .collect();
        Origin { marks }
    }

    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }

    /// Whether losing these marks weakens a safety check (Windows' Mark
    /// of the Web, macOS quarantine), as opposed to only losing
    /// information.
    pub fn guards_opening(&self) -> bool {
        self.marks.iter().any(|m| imp::GUARDS.contains(&m.name))
    }

    /// Put the marks on the file at `path`, open for writing as `file`.
    /// Fails if the destination cannot hold them (e.g. a FAT or exFAT USB
    /// drive has no alternate data streams).
    pub fn write(&self, path: &Path, file: &fs::File) -> io::Result<()> {
        for m in &self.marks {
            imp::set(path, file, m.name, &m.value)?;
        }
        Ok(())
    }
}

#[cfg(windows)]
mod imp {
    use super::MAX_MARK;
    use std::ffi::OsString;
    use std::fs;
    use std::io::{self, Read, Write};
    use std::path::{Path, PathBuf};

    pub const MARKS: &[&str] = &["Zone.Identifier"];
    pub const GUARDS: &[&str] = &["Zone.Identifier"];

    /// `C:\dir\file` + `Zone.Identifier` → `C:\dir\file:Zone.Identifier`.
    fn stream(path: &Path, name: &str) -> PathBuf {
        let mut s = OsString::from(path.as_os_str());
        s.push(":");
        s.push(name);
        PathBuf::from(s)
    }

    pub fn get(path: &Path, _: &fs::File, name: &str) -> io::Result<Option<Vec<u8>>> {
        let f = match fs::File::open(stream(path, name)) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let mut value = Vec::new();
        f.take(MAX_MARK as u64 + 1).read_to_end(&mut value)?;
        Ok((value.len() <= MAX_MARK).then_some(value))
    }

    pub fn set(path: &Path, _: &fs::File, name: &str, value: &[u8]) -> io::Result<()> {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(stream(path, name))?;
        f.write_all(value)?;
        f.flush()
    }
}

/// Linux and macOS keep the marks in extended attributes, read and
/// written through the open file so a swapped path is never followed.
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod imp {
    use super::MAX_MARK;
    use rustix::fs::{fgetxattr, fgetxattr_query, fsetxattr, XattrFlags};
    use rustix::io::Errno;
    use std::fs;
    use std::io;
    use std::path::Path;

    #[cfg(target_os = "linux")]
    pub const MARKS: &[&str] = &["user.xdg.origin.url", "user.xdg.referrer.url"];
    #[cfg(target_os = "linux")]
    pub const GUARDS: &[&str] = &[];

    #[cfg(target_os = "macos")]
    pub const MARKS: &[&str] = &[
        "com.apple.quarantine",
        "com.apple.metadata:kMDItemWhereFroms",
    ];
    #[cfg(target_os = "macos")]
    pub const GUARDS: &[&str] = &["com.apple.quarantine"];

    /// "No such attribute" (`ENODATA` on Linux, `ENOATTR` on macOS) or
    /// "this file system has none".
    fn absent(e: Errno) -> bool {
        #[cfg(target_os = "macos")]
        if e == Errno::NOATTR {
            return true;
        }
        e == Errno::NODATA || e == Errno::NOTSUP
    }

    pub fn get(_: &Path, file: &fs::File, name: &str) -> io::Result<Option<Vec<u8>>> {
        let len = match fgetxattr_query(file, name) {
            Ok(n) => n,
            Err(e) if absent(e) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        if len > MAX_MARK {
            return Ok(None);
        }
        let mut value = vec![0; len];
        // ERANGE if it grew in between: rare enough to leave out.
        let n = fgetxattr(file, name, &mut value[..])?;
        value.truncate(n);
        Ok(Some(value))
    }

    pub fn set(_: &Path, file: &fs::File, name: &str, value: &[u8]) -> io::Result<()> {
        Ok(fsetxattr(file, name, value, XattrFlags::empty())?)
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
mod imp {
    use std::fs;
    use std::io;
    use std::path::Path;

    pub const MARKS: &[&str] = &[];
    pub const GUARDS: &[&str] = &[];

    pub fn get(_: &Path, _: &fs::File, _: &str) -> io::Result<Option<Vec<u8>>> {
        Ok(None)
    }

    pub fn set(_: &Path, _: &fs::File, _: &str, _: &[u8]) -> io::Result<()> {
        Ok(())
    }
}

/// Give `path` a mark, for tests. Returns false where the file system
/// cannot hold it (then the test has nothing to check).
#[cfg(test)]
pub(crate) fn mark_for_test(path: &Path, name: &str, value: &[u8]) -> bool {
    let f = fs::OpenOptions::new().write(true).open(path).unwrap();
    imp::set(path, &f, name, value).is_ok()
}

#[cfg(test)]
pub(crate) fn read_for_test(path: &Path, name: &str) -> Option<Vec<u8>> {
    let f = fs::File::open(path).unwrap();
    imp::get(path, &f, name).unwrap()
}

/// The mark this platform uses for downloads, if any, for tests.
#[cfg(test)]
pub(crate) fn test_mark() -> Option<(&'static str, &'static [u8])> {
    if cfg!(windows) {
        Some((
            "Zone.Identifier",
            b"[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://example.com/a.exe\r\n",
        ))
    } else if cfg!(target_os = "macos") {
        Some((
            "com.apple.quarantine",
            b"0083;5f000000;Safari;00000000-0000-0000-0000-000000000000",
        ))
    } else if cfg!(target_os = "linux") {
        Some(("user.xdg.origin.url", b"https://example.com/a.exe"))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_files_have_no_marks() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("a.txt");
        fs::write(&p, "x").unwrap();
        let o = Origin::read(&p, &fs::File::open(&p).unwrap());
        assert!(o.is_empty());
        assert!(!o.guards_opening());
    }

    #[test]
    fn marks_are_read_and_written() {
        let Some((name, value)) = test_mark() else {
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        fs::write(&a, "x").unwrap();
        fs::write(&b, "x").unwrap();
        if !mark_for_test(&a, name, value) {
            eprintln!("file system cannot hold {name}; skipped");
            return;
        }
        let o = Origin::read(&a, &fs::File::open(&a).unwrap());
        assert!(!o.is_empty());
        assert_eq!(o.guards_opening(), cfg!(any(windows, target_os = "macos")));
        let f = fs::OpenOptions::new().write(true).open(&b).unwrap();
        o.write(&b, &f).unwrap();
        assert_eq!(read_for_test(&b, name).as_deref(), Some(value));
    }
}
