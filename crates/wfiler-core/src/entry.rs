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
        let meta = fs::symlink_metadata(&path)?;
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
    let mut entries: Vec<Entry> = fs::read_dir(dir)?
        .filter_map(|r| r.ok())
        .filter_map(|de| Entry::from_dir_entry(&de).ok())
        .filter(|e| show_hidden || !e.hidden)
        .collect();
    order.sort(&mut entries);
    if let Some(parent) = dir.parent() {
        entries.insert(0, Entry::parent(parent));
    }
    Ok(entries)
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
    fn file_size_is_recorded() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("f"), "hello").unwrap();
        let e = read_dir(tmp.path(), false, &SortOrder::default()).unwrap();
        assert_eq!(e.iter().find(|e| e.name == "f").unwrap().size, 5);
    }
}
