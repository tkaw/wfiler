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

    fn from_dir_entry(de: &fs::DirEntry) -> io::Result<Self> {
        let path = de.path();
        let name = de.file_name().to_string_lossy().into_owned();
        // Does not follow links, like `fs::symlink_metadata`, but needs no
        // path lookup: on Windows the data comes with the listing itself,
        // elsewhere it is one `fstatat` relative to the open directory.
        let meta = de.metadata()?;
        let ft = meta.file_type();
        let (kind, points_to_dir) = if ft.is_symlink() {
            let target_is_dir = fs::metadata(&path).map(|m| m.is_dir()).unwrap_or(false);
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
    let listing: Vec<fs::DirEntry> = fs::read_dir(dir)?.filter_map(|r| r.ok()).collect();
    let mut entries = stat_all(listing, show_hidden);
    order.sort(&mut entries);
    if let Some(parent) = dir.parent() {
        entries.insert(0, Entry::parent(parent));
    }
    Ok(entries)
}

/// Directories at least this large are looked at by several threads.
const PARALLEL_MIN: usize = 4096;

/// Turn the listing into entries, dropping hidden ones unless asked.
///
/// Except on Windows, where the listing already carries everything, each
/// entry costs a system call; in a large directory those are split among
/// a few threads, which on Linux and macOS roughly halves the time.
fn stat_all(listing: Vec<fs::DirEntry>, show_hidden: bool) -> Vec<Entry> {
    let one = |de: &fs::DirEntry| {
        Entry::from_dir_entry(de)
            .ok()
            .filter(|e| show_hidden || !e.hidden)
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(8));
    if cfg!(windows) || threads < 2 || listing.len() < PARALLEL_MIN {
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

#[cfg(test)]
mod tests {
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

    #[test]
    fn file_size_is_recorded() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("f"), "hello").unwrap();
        let e = read_dir(tmp.path(), false, &SortOrder::default()).unwrap();
        assert_eq!(e.iter().find(|e| e.name == "f").unwrap().size, 5);
    }
}
