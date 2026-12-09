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

    /// The web addresses the marks record (where the file was downloaded
    /// from, and the page that linked to it), raw: sanitize before showing.
    pub fn sources(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for m in &self.marks {
            for url in urls_in(m.name, &m.value) {
                if !out.contains(&url) {
                    out.push(url);
                }
            }
        }
        out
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

/// The ASCII strings of a binary property list: a `0x5N` marker (`N`
/// bytes) or `0x5F` and an integer object (`0x1K`, then `2^K` bytes,
/// big-endian) for the length, then the bytes. Scanning every byte finds
/// them without parsing the rest; a stray match only yields text that the
/// caller drops.
fn plist_ascii_strings(v: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < v.len() {
        let marker = v[i];
        i += 1;
        if marker & 0xF0 != 0x50 {
            continue;
        }
        let (len, start) = if marker & 0x0F != 0x0F {
            (usize::from(marker & 0x0F), i)
        } else {
            let Some(&int) = v.get(i) else { break };
            if int & 0xF0 != 0x10 || int & 0x0F > 3 {
                continue;
            }
            let n = 1usize << (int & 0x0F);
            let Some(bytes) = v.get(i + 1..i + 1 + n) else {
                break;
            };
            let len = bytes.iter().fold(0usize, |acc, &b| {
                acc.saturating_mul(256).saturating_add(usize::from(b))
            });
            (len, i + 1 + n)
        };
        if let Some(bytes) = v.get(start..start.saturating_add(len)) {
            if let Ok(s) = std::str::from_utf8(bytes) {
                out.push(s.to_string());
                i = start + len;
            }
        }
    }
    out
}

/// The addresses in one mark. Windows' `Zone.Identifier` has
/// `HostUrl=` and `ReferrerUrl=` lines; the Linux attributes are the
/// address itself; macOS keeps them in a binary property list, where
/// ASCII strings are stored as they are.
fn urls_in(name: &str, value: &[u8]) -> Vec<String> {
    let web =
        |s: &str| s.starts_with("http://") || s.starts_with("https://") || s.starts_with("ftp://");
    match name {
        "Zone.Identifier" => String::from_utf8_lossy(value)
            .lines()
            .filter_map(|l| {
                let l = l.trim();
                l.strip_prefix("HostUrl=")
                    .or_else(|| l.strip_prefix("ReferrerUrl="))
                    .map(str::trim)
            })
            .filter(|u| !u.is_empty())
            .map(str::to_string)
            .collect(),
        "user.xdg.origin.url" | "user.xdg.referrer.url" => {
            let s = String::from_utf8_lossy(value);
            let s = s.trim_end_matches('\0').trim();
            if s.is_empty() {
                Vec::new()
            } else {
                vec![s.to_string()]
            }
        }
        "com.apple.metadata:kMDItemWhereFroms" => plist_ascii_strings(value)
            .into_iter()
            .filter(|s| web(s))
            .collect(),
        _ => Vec::new(),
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
    fn addresses_in_marks() {
        assert_eq!(
            urls_in(
                "Zone.Identifier",
                b"[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://example.com/\r\nHostUrl=https://example.com/a.exe\r\n"
            ),
            ["https://example.com/", "https://example.com/a.exe"]
        );
        assert_eq!(
            urls_in("Zone.Identifier", b"[ZoneTransfer]\r\nZoneId=3\r\n"),
            Vec::<String>::new()
        );
        assert_eq!(
            urls_in("user.xdg.origin.url", b"https://example.com/a.exe"),
            ["https://example.com/a.exe"]
        );
        // Two strings in a row: the second's marker ('_') must not stick
        // to the first.
        let mut plist = b"bplist00\xa2\x01\x02".to_vec();
        plist.extend_from_slice(b"\x5f\x10\x19https://example.com/a.dmg");
        plist.extend_from_slice(b"\x5f\x10\x10https://e.com/x/");
        plist.extend_from_slice(b"\x08\x0b\x00");
        assert_eq!(
            urls_in("com.apple.metadata:kMDItemWhereFroms", &plist),
            ["https://example.com/a.dmg", "https://e.com/x/"]
        );
        assert!(urls_in("com.apple.quarantine", b"0083;0;Safari;").is_empty());
    }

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
