use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::sort::SortOrder;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryKind {
    /// The synthetic `..` entry that leads to the parent directory.
    Parent,
    Dir,
    File,
    Symlink,
    Other,
}

/// One row of a directory listing.
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub path: PathBuf,
    pub kind: EntryKind,
    /// For symlinks: whether the target is a directory.
    pub points_to_dir: bool,
    pub size: u64,
    pub modified: Option<SystemTime>,
    pub hidden: bool,
}

impl Entry {
    /// True if entering this entry should change directory.
    pub fn is_dir_like(&self) -> bool {
        matches!(self.kind, EntryKind::Parent | EntryKind::Dir)
            || (self.kind == EntryKind::Symlink && self.points_to_dir)
    }

    /// The name as it should be shown: controls, invisible characters and
    /// invalid encoding replaced by visible stand-ins (see
    /// [`crate::sanitize`]). `name` stays the real (lossily decoded) name.
    pub fn display_name(&self) -> String {
        match (self.kind, self.path.file_name()) {
            (EntryKind::Parent, _) | (_, None) => {
                crate::sanitize::sanitize(&self.name).into_owned()
            }
            (_, Some(n)) => crate::sanitize::os_str(n),
        }
    }

    /// Whether the name holds controls, invisible characters or invalid
    /// encoding, so a front end can flag it.
    pub fn name_is_suspicious(&self) -> bool {
        match (self.kind, self.path.file_name()) {
            (EntryKind::Parent, _) | (_, None) => false,
            (_, Some(n)) => crate::sanitize::os_str_is_suspicious(n),
        }
    }

    fn parent(path: &Path) -> Self {
        Entry {
            name: "..".into(),
            path: path.to_path_buf(),
            kind: EntryKind::Parent,
            points_to_dir: true,
            size: 0,
            modified: None,
            hidden: false,
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn from_dir_entry(de: &fs::DirEntry) -> io::Result<Self> {
        let path = de.path();
        let name = de.file_name().to_string_lossy().into_owned();
        // Does not follow links, like `fs::symlink_metadata`, but needs no
        // path lookup: on Windows the data comes with the listing itself,
        // elsewhere it is one `fstatat` relative to the open directory.
        let meta = de.metadata()?;
        let ft = meta.file_type();
        let (kind, points_to_dir) = if ft.is_symlink() {
            // Asking whether the target is a folder reaches it; a link to
            // another computer is not asked about (see `link_leaves_computer`).
            let target_is_dir = !link_leaves_computer(&path)
                && fs::metadata(&path).map(|m| m.is_dir()).unwrap_or(false);
            (EntryKind::Symlink, target_is_dir)
        } else if ft.is_dir() {
            (EntryKind::Dir, true)
        } else if ft.is_file() {
            (EntryKind::File, false)
        } else {
            (EntryKind::Other, false)
        };
        let hidden = is_hidden(&name, &meta);
        Ok(Entry {
            name,
            path,
            kind,
            points_to_dir,
            size: if kind == EntryKind::File {
                meta.len()
            } else {
                0
            },
            modified: meta.modified().ok(),
            hidden,
        })
    }
}

#[cfg(windows)]
pub(crate) fn is_hidden(name: &str, meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    name.starts_with('.') || meta.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0
}

/// macOS also hides files with the `UF_HIDDEN` flag (`chflags hidden`),
/// such as `~/Library`, the way Finder does.
#[cfg(target_os = "macos")]
pub(crate) fn is_hidden(name: &str, meta: &fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    const UF_HIDDEN: u32 = 0x8000;
    name.starts_with('.') || meta.st_flags() & UF_HIDDEN != 0
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn is_hidden(name: &str, _meta: &fs::Metadata) -> bool {
    name.starts_with('.')
}

/// Read `dir` and return its entries sorted by `order`.
///
/// A `..` entry is prepended unless `dir` is a file-system root. Entries that
/// cannot be stat'ed (e.g. removed while listing) are skipped.
pub fn read_dir(dir: &Path, show_hidden: bool, order: &SortOrder) -> io::Result<Vec<Entry>> {
    let mut entries = list(dir, show_hidden)?;
    order.sort(&mut entries);
    if let Some(parent) = dir.parent() {
        entries.insert(0, Entry::parent(parent));
    }
    Ok(entries)
}

/// The entries of `dir`, unsorted, without `..`.
#[cfg(target_os = "linux")]
fn list(dir: &Path, show_hidden: bool) -> io::Result<Vec<Entry>> {
    linux::list(dir, show_hidden)
}

#[cfg(not(target_os = "linux"))]
fn list(dir: &Path, show_hidden: bool) -> io::Result<Vec<Entry>> {
    let listing: Vec<fs::DirEntry> = fs::read_dir(dir)?.filter_map(|r| r.ok()).collect();
    Ok(stat_all(listing, show_hidden))
}

/// Directories at least this large are looked at by several threads.
const PARALLEL_MIN: usize = 4096;

/// How many threads look at a directory of `len` entries.
fn threads_for(len: usize) -> usize {
    if len < PARALLEL_MIN {
        return 1;
    }
    std::thread::available_parallelism().map_or(1, |n| n.get().min(8))
}

/// Turn the listing into entries, dropping hidden ones unless asked.
///
/// Except on Windows, where the listing already carries everything, each
/// entry costs a system call; in a large directory those are split among
/// a few threads, which on Linux and macOS roughly halves the time.
#[cfg(not(target_os = "linux"))]
fn stat_all(listing: Vec<fs::DirEntry>, show_hidden: bool) -> Vec<Entry> {
    let one = |de: &fs::DirEntry| {
        Entry::from_dir_entry(de)
            .ok()
            .filter(|e| show_hidden || !e.hidden)
    };
    let threads = threads_for(listing.len());
    if cfg!(windows) || threads < 2 {
        return listing.iter().filter_map(one).collect();
    }
    let chunk = listing.len().div_ceil(threads);
    std::thread::scope(|s| {
        let workers: Vec<_> = listing
            .chunks(chunk)
            .map(|part| s.spawn(move || part.iter().filter_map(one).collect::<Vec<_>>()))
            .collect();
        let mut entries = Vec::with_capacity(listing.len());
        for w in workers {
            // A worker only panics if the system is out of memory; let the
            // panic through rather than show half a directory.
            entries.extend(w.join().unwrap_or_else(|e| std::panic::resume_unwind(e)));
        }
        entries
    })
}

/// Listing on Linux, with as few memory allocations as possible.
///
/// `std::fs::read_dir` makes several small allocations per entry, and a
/// stat per entry from several threads then fights over the allocator.
/// With musl (the static Linux build) that fight made a 200,000-entry
/// directory about three times slower than with glibc. Here the names
/// are read with large `getdents64` calls into one buffer, the threads
/// only make system calls, and the entries are built afterwards.
#[cfg(target_os = "linux")]
mod linux {
    use std::ffi::{CStr, OsStr};
    use std::io;
    use std::os::fd::OwnedFd;
    use std::os::unix::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use rustix::fs::{AtFlags, FileType, Mode, OFlags, RawDir};

    use super::{threads_for, Entry, EntryKind};

    /// Bytes asked for per `getdents64` call (musl's `readdir` uses 2 KiB).
    const DENTS_BUF: usize = 64 * 1024;

    /// What one stat tells about an entry.
    #[derive(Clone, Copy)]
    struct Info {
        kind: EntryKind,
        points_to_dir: bool,
        size: u64,
        modified: Option<SystemTime>,
    }

    pub(super) fn list(dir: &Path, show_hidden: bool) -> io::Result<Vec<Entry>> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        let fd = rustix::fs::open(dir, flags, Mode::empty())?;
        let (names, starts) = names(&fd, show_hidden);
        let name = |i: usize| -> &CStr {
            CStr::from_bytes_until_nul(&names[starts[i]..]).expect("names end in NUL")
        };

        let threads = threads_for(starts.len());
        let infos: Vec<Option<Info>> = if threads < 2 {
            (0..starts.len()).map(|i| stat(&fd, name(i))).collect()
        } else {
            let chunk = starts.len().div_ceil(threads);
            std::thread::scope(|s| {
                let workers: Vec<_> = (0..starts.len())
                    .step_by(chunk)
                    .map(|from| {
                        let (fd, name) = (&fd, &name);
                        let to = (from + chunk).min(starts.len());
                        s.spawn(move || (from..to).map(|i| stat(fd, name(i))).collect::<Vec<_>>())
                    })
                    .collect();
                let mut infos = Vec::with_capacity(starts.len());
                for w in workers {
                    // A worker only panics if the system is out of memory;
                    // let the panic through rather than show half a
                    // directory.
                    infos.extend(w.join().unwrap_or_else(|e| std::panic::resume_unwind(e)));
                }
                infos
            })
        };

        let dir_len = dir.as_os_str().len();
        let mut entries = Vec::with_capacity(starts.len());
        for (i, info) in infos.into_iter().enumerate() {
            // Entries that cannot be stat'ed (removed meanwhile) are skipped.
            let Some(info) = info else { continue };
            let raw = OsStr::from_bytes(name(i).to_bytes());
            let mut path = PathBuf::with_capacity(dir_len + 1 + raw.len());
            path.push(dir);
            path.push(raw);
            let name = raw.to_string_lossy().into_owned();
            let hidden = name.starts_with('.');
            entries.push(Entry {
                name,
                path,
                kind: info.kind,
                points_to_dir: info.points_to_dir,
                size: info.size,
                modified: info.modified,
                hidden,
            });
        }
        Ok(entries)
    }

    /// The names in the directory, NUL-terminated one after another, and
    /// where each starts. Hidden names are left out unless asked for.
    /// A read error ends the listing, like `std::fs::read_dir` did.
    fn names(fd: &OwnedFd, show_hidden: bool) -> (Vec<u8>, Vec<usize>) {
        let mut buf: Vec<u8> = Vec::with_capacity(DENTS_BUF);
        let mut dents = RawDir::new(fd, buf.spare_capacity_mut());
        let mut names = Vec::new();
        let mut starts = Vec::new();
        while let Some(Ok(e)) = dents.next() {
            let n = e.file_name().to_bytes_with_nul();
            if n == b".\0" || n == b"..\0" || (!show_hidden && n.starts_with(b".")) {
                continue;
            }
            starts.push(names.len());
            names.extend_from_slice(n);
        }
        (names, starts)
    }

    /// Stat `name` without following links (and, for a link, whether it
    /// leads to a directory). Makes no allocations.
    fn stat(fd: &OwnedFd, name: &CStr) -> Option<Info> {
        let st = rustix::fs::statat(fd, name, AtFlags::SYMLINK_NOFOLLOW).ok()?;
        let (kind, points_to_dir) = match FileType::from_raw_mode(st.st_mode as _) {
            FileType::Symlink => {
                let target = rustix::fs::statat(fd, name, AtFlags::empty());
                let is_dir = target
                    .is_ok_and(|t| FileType::from_raw_mode(t.st_mode as _) == FileType::Directory);
                (EntryKind::Symlink, is_dir)
            }
            FileType::Directory => (EntryKind::Dir, true),
            FileType::RegularFile => (EntryKind::File, false),
            _ => (EntryKind::Other, false),
        };
        Some(Info {
            kind,
            points_to_dir,
            size: if kind == EntryKind::File {
                st.st_size as u64
            } else {
                0
            },
            #[allow(clippy::unnecessary_cast)]
            modified: time(st.st_mtime as i64, st.st_mtime_nsec as i64),
        })
    }

    /// A stat time as `SystemTime`, the way `Metadata::modified` makes it.
    fn time(secs: i64, nsec: i64) -> Option<SystemTime> {
        let nsec = u32::try_from(nsec).ok().filter(|&n| n < 1_000_000_000)?;
        if secs >= 0 {
            UNIX_EPOCH.checked_add(Duration::new(secs as u64, nsec))
        } else {
            UNIX_EPOCH
                .checked_sub(Duration::new(secs.unsigned_abs(), 0))?
                .checked_add(Duration::new(0, nsec))
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn times_match_std() {
            assert_eq!(time(0, 0), Some(UNIX_EPOCH));
            assert_eq!(time(5, 7), Some(UNIX_EPOCH + Duration::new(5, 7)));
            assert_eq!(
                time(-2, 500_000_000),
                Some(UNIX_EPOCH - Duration::from_millis(1500))
            );
            assert_eq!(time(1, 1_000_000_000), None);
        }
    }
}

/// Whether following the link at `path` would reach another computer: its
/// target is a network path (`\\server\share\...`). On Windows, merely
/// looking at such a target connects to that computer and sends it the
/// user's sign-in hash (NTLM), so a folder holding such a link must be
/// safe to look at without following it. Only the link's own target is
/// read. Elsewhere looking at a network path sends nothing: always false.
pub fn link_leaves_computer(path: &Path) -> bool {
    if !cfg!(windows) {
        return false;
    }
    match fs::read_link(path) {
        Ok(t) => is_network_path(&t.to_string_lossy()),
        // Unreadable: do not follow it.
        Err(_) => true,
    }
}

/// Whether `target` names a path on another computer, in any of the
/// spellings Windows accepts (`\\host\x`, `//host/x`, `\\?\UNC\host\x`,
/// `\??\UNC\host\x`). `\\?\C:\x` and `\\.\C:\x` are local.
pub fn is_network_path(target: &str) -> bool {
    let t = target.replace('/', "\\");
    let upper = t.to_ascii_uppercase();
    if upper.starts_with(r"\\?\UNC\") || upper.starts_with(r"\??\UNC\") {
        return true;
    }
    t.starts_with(r"\\") && !t.starts_with(r"\\?\") && !t.starts_with(r"\\.\")
}

#[cfg(test)]
mod tests {
    use super::is_network_path;

    #[test]
    fn network_paths_are_recognised() {
        for t in [
            r"\\host\share\x.pdf",
            "//host/share",
            r"\\?\UNC\host\share",
            r"\??\UNC\host\s",
            r"\\?\unc\h\s",
        ] {
            assert!(is_network_path(t), "{t}");
        }
        for t in [
            r"C:\x",
            r"\\?\C:\x",
            r"\\.\C:\x",
            r"\??\C:\x",
            "x.pdf",
            "../x",
            "/etc/passwd",
        ] {
            assert!(!is_network_path(t), "{t}");
        }
    }

    use super::*;

    #[test]
    fn sorts_dirs_first_and_adds_parent() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("b.txt"), "x").unwrap();
        fs::write(tmp.path().join("A.txt"), "x").unwrap();
        fs::create_dir(tmp.path().join("zdir")).unwrap();
        fs::write(tmp.path().join(".hidden"), "x").unwrap();

        let names: Vec<_> = read_dir(tmp.path(), false, &SortOrder::default())
            .unwrap()
            .into_iter()
            .map(|e| e.name)
            .collect();
        assert_eq!(names, ["..", "zdir", "A.txt", "b.txt"]);

        let with_hidden = read_dir(tmp.path(), true, &SortOrder::default()).unwrap();
        assert!(with_hidden.iter().any(|e| e.name == ".hidden"));
    }

    #[test]
    fn large_directory_is_read_whole() {
        let tmp = tempfile::tempdir().unwrap();
        let n = PARALLEL_MIN + 100;
        for i in 0..n {
            fs::write(tmp.path().join(format!("f{i}")), "").unwrap();
        }
        fs::write(tmp.path().join(".hidden"), "").unwrap();
        let e = read_dir(tmp.path(), false, &SortOrder::default()).unwrap();
        assert_eq!(e.len(), n + 1, "every file plus ..");
        assert_eq!(e[1].name, "f0");
        assert_eq!(e[n].name, format!("f{}", n - 1));
        let e = read_dir(tmp.path(), true, &SortOrder::default()).unwrap();
        assert_eq!(e.len(), n + 2);
    }

    #[cfg(unix)]
    #[test]
    fn links_odd_names_and_times() {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("d")).unwrap();
        fs::write(tmp.path().join("f"), "abc").unwrap();
        symlink("d", tmp.path().join("to_dir")).unwrap();
        symlink("f", tmp.path().join("to_file")).unwrap();
        symlink("missing", tmp.path().join("broken")).unwrap();
        // macOS (APFS) refuses names that are not UTF-8.
        let odd = std::ffi::OsStr::from_bytes(b"bad\xFFname");
        let odd_made = fs::write(tmp.path().join(odd), "").is_ok();
        assert!(odd_made || cfg!(target_os = "macos"));
        let e = read_dir(tmp.path(), false, &SortOrder::default()).unwrap();
        let get = |n: &str| e.iter().find(|e| e.name == n).unwrap();
        assert_eq!(get("d").kind, EntryKind::Dir);
        let to_dir = get("to_dir");
        assert_eq!(
            (to_dir.kind, to_dir.points_to_dir),
            (EntryKind::Symlink, true)
        );
        assert!(to_dir.is_dir_like());
        let to_file = get("to_file");
        assert_eq!(
            (to_file.kind, to_file.points_to_dir),
            (EntryKind::Symlink, false)
        );
        assert_eq!(to_file.size, 0, "a link's size is not shown");
        assert!(!get("broken").points_to_dir);
        let f = get("f");
        assert_eq!(f.path, tmp.path().join("f"));
        let meta = fs::symlink_metadata(&f.path).unwrap();
        assert_eq!(f.modified, meta.modified().ok());
        if odd_made {
            let bad = get("bad\u{FFFD}name");
            assert_eq!(bad.path, tmp.path().join(odd), "the real name is kept");
        }
        assert!(read_dir(&tmp.path().join("f"), false, &SortOrder::default()).is_err());
    }

    #[test]
    fn file_size_is_recorded() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("f"), "hello").unwrap();
        let e = read_dir(tmp.path(), false, &SortOrder::default()).unwrap();
        assert_eq!(e.iter().find(|e| e.name == "f").unwrap().size, 5);
    }
}
