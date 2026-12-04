//! Low-level file operations: copy, move, delete, rename, make directory.
//!
//! These functions do not ask questions. The caller decides beforehand
//! whether an existing destination may be overwritten (see
//! [`crate::filer`] for the interactive flow).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Copy or move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transfer {
    Copy,
    Move,
}

impl Transfer {
    pub fn verb(self) -> &'static str {
        match self {
            Transfer::Copy => "copy",
            Transfer::Move => "move",
        }
    }

    pub fn past(self) -> &'static str {
        match self {
            Transfer::Copy => "Copied",
            Transfer::Move => "Moved",
        }
    }
}

fn err(kind: io::ErrorKind, msg: impl Into<String>) -> io::Error {
    io::Error::new(kind, msg.into())
}

/// True if something (including a dangling symlink) exists at `path`.
pub fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// Check that `src` can be transferred into `dest_dir`, and return the
/// destination path. Rejects copying a directory into itself and
/// transferring onto the source itself.
pub fn destination(src: &Path, dest_dir: &Path) -> io::Result<PathBuf> {
    let name = src
        .file_name()
        .ok_or_else(|| err(io::ErrorKind::InvalidInput, "no file name"))?;
    let dst = dest_dir.join(name);
    if same_path(src, &dst) {
        return Err(err(
            io::ErrorKind::InvalidInput,
            "source and destination are the same",
        ));
    }
    let src_meta = fs::symlink_metadata(src)?;
    if src_meta.is_dir() && is_within(dest_dir, src) {
        return Err(err(
            io::ErrorKind::InvalidInput,
            "cannot put a directory inside itself",
        ));
    }
    Ok(dst)
}

fn canonical(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

fn same_path(a: &Path, b: &Path) -> bool {
    a == b || (exists(b) && canonical(a) == canonical(b))
}

/// True if `inner` is `outer` or below it.
fn is_within(inner: &Path, outer: &Path) -> bool {
    canonical(inner).starts_with(canonical(outer))
}

/// Copy or move `src` to `dst` (the full destination path, not its parent).
///
/// If `dst` exists and `overwrite` is false, fails with `AlreadyExists`.
/// With `overwrite`, files and symlinks are replaced and directories are
/// merged (their contents are copied over the existing directory). A file
/// never replaces a directory or vice versa.
pub fn transfer(kind: Transfer, src: &Path, dst: &Path, overwrite: bool) -> io::Result<()> {
    match kind {
        Transfer::Copy => copy(src, dst, overwrite),
        Transfer::Move => move_path(src, dst, overwrite),
    }
}

fn check_overwrite(src_meta: &fs::Metadata, dst: &Path, overwrite: bool) -> io::Result<()> {
    let Ok(dst_meta) = fs::symlink_metadata(dst) else {
        return Ok(());
    };
    if !overwrite {
        return Err(err(
            io::ErrorKind::AlreadyExists,
            format!("{} already exists", dst.display()),
        ));
    }
    if src_meta.is_dir() != dst_meta.is_dir() {
        let what = if dst_meta.is_dir() {
            "a directory with a file"
        } else {
            "a file with a directory"
        };
        return Err(err(
            io::ErrorKind::AlreadyExists,
            format!("cannot replace {what}: {}", dst.display()),
        ));
    }
    Ok(())
}

pub fn copy(src: &Path, dst: &Path, overwrite: bool) -> io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    check_overwrite(&meta, dst, overwrite)?;
    let ft = meta.file_type();
    if ft.is_symlink() {
        copy_symlink(src, dst)
    } else if ft.is_dir() {
        match fs::create_dir(dst) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && overwrite => {}
            Err(e) => return Err(e),
        }
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            copy(&entry.path(), &dst.join(entry.file_name()), overwrite)?;
        }
        // Copy permissions last so a read-only directory can still be filled.
        let _ = fs::set_permissions(dst, meta.permissions());
        Ok(())
    } else {
        copy_file(src, dst, &meta)
    }
}

fn copy_file(src: &Path, dst: &Path, meta: &fs::Metadata) -> io::Result<()> {
    // Never write through a symlink that sits at the destination.
    if fs::symlink_metadata(dst).is_ok_and(|m| m.file_type().is_symlink()) {
        fs::remove_file(dst)?;
    }
    // A read-only destination cannot be opened for writing (always on
    // Windows); clear the flag first. fs::copy restores the source's.
    if let Ok(m) = fs::metadata(dst) {
        let mut perms = m.permissions();
        if perms.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            fs::set_permissions(dst, perms)?;
        }
    }
    fs::copy(src, dst)?;
    // Keep the modification time, like `cp -p` and Explorer do.
    if let Ok(mtime) = meta.modified() {
        if let Ok(f) = fs::OpenOptions::new().write(true).open(dst) {
            let _ = f.set_modified(mtime);
        }
    }
    Ok(())
}

fn copy_symlink(src: &Path, dst: &Path) -> io::Result<()> {
    let target = fs::read_link(src)?;
    if exists(dst) {
        fs::remove_file(dst)?;
    }
    make_symlink(src, &target, dst)
}

#[cfg(unix)]
fn make_symlink(_src: &Path, target: &Path, dst: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, dst)
}

#[cfg(windows)]
fn make_symlink(src: &Path, target: &Path, dst: &Path) -> io::Result<()> {
    use std::os::windows::fs::{symlink_dir, symlink_file};
    // Windows distinguishes file and directory links; follow the source.
    if fs::metadata(src).is_ok_and(|m| m.is_dir()) {
        symlink_dir(target, dst)
    } else {
        symlink_file(target, dst)
    }
}

#[cfg(not(any(unix, windows)))]
fn make_symlink(_src: &Path, _target: &Path, _dst: &Path) -> io::Result<()> {
    Err(err(
        io::ErrorKind::Unsupported,
        "symlinks are not supported",
    ))
}

pub fn move_path(src: &Path, dst: &Path, overwrite: bool) -> io::Result<()> {
    let meta = fs::symlink_metadata(src)?;
    check_overwrite(&meta, dst, overwrite)?;
    if meta.is_dir() && exists(dst) {
        // Merge into the existing directory, then drop the emptied source.
        for entry in fs::read_dir(src)? {
            let entry = entry?;
            move_path(&entry.path(), &dst.join(entry.file_name()), overwrite)?;
        }
        return fs::remove_dir(src);
    }
    if !meta.is_dir() && exists(dst) {
        // rename() replaces files on both platforms, but not read-only ones
        // on Windows, and must not follow a symlink; remove it explicitly.
        remove_one(dst)?;
    }
    match fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            // Different file system or drive: copy, then delete the source.
            copy(src, dst, overwrite)?;
            remove_permanently(src)
        }
        Err(e) => Err(e),
    }
}

/// Remove a single file or symlink, clearing the read-only flag if needed.
fn remove_one(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            let meta = fs::symlink_metadata(path)?;
            let mut perms = meta.permissions();
            if !perms.readonly() {
                return Err(e);
            }
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            fs::set_permissions(path, perms)?;
            fs::remove_file(path)
        }
        // A symlink to a directory is removed with remove_dir on Windows.
        #[cfg(windows)]
        Err(e) if fs::symlink_metadata(path).is_ok_and(|m| m.is_dir()) => {
            fs::remove_dir(path).map_err(|_| e)
        }
        r => r,
    }
}

/// Delete `path` for good. Directories are removed recursively; symlinks
/// are removed, never followed.
pub fn remove_permanently(path: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.is_dir() && !meta.file_type().is_symlink() {
        fs::remove_dir_all(path)
    } else {
        remove_one(path)
    }
}

/// Send `paths` to the desktop trash (Recycle Bin on Windows, the
/// freedesktop.org trash on Linux).
pub fn move_to_trash(paths: &[PathBuf]) -> io::Result<()> {
    trash::delete_all(paths).map_err(|e| io::Error::other(e.to_string()))
}

/// Check a single name typed by the user (rename, make directory).
fn check_name(name: &str, allow_nested: bool) -> io::Result<()> {
    let invalid = |msg: &str| Err(err(io::ErrorKind::InvalidInput, msg));
    if name.trim().is_empty() {
        return invalid("name is empty");
    }
    let is_sep = |c: char| c == '/' || std::path::is_separator(c);
    if !allow_nested && name.contains(is_sep) {
        return invalid("name must not contain a path separator");
    }
    if Path::new(name).is_absolute() || name.split(is_sep).any(|p| p == "..") {
        return invalid("name must stay inside the current directory");
    }
    Ok(())
}

/// Rename `path` to `new_name` in the same directory. Returns the new path.
pub fn rename(path: &Path, new_name: &str) -> io::Result<PathBuf> {
    check_name(new_name, false)?;
    let parent = path
        .parent()
        .ok_or_else(|| err(io::ErrorKind::InvalidInput, "cannot rename a root"))?;
    let dst = parent.join(new_name);
    let old_name = path.file_name().map(|n| n.to_string_lossy());
    // A case-only change ("a.txt" -> "A.txt") is the same file on Windows.
    let case_change = old_name.is_some_and(|o| o.to_lowercase() == new_name.to_lowercase());
    if exists(&dst) && !case_change {
        return Err(err(
            io::ErrorKind::AlreadyExists,
            format!("{new_name} already exists"),
        ));
    }
    fs::rename(path, &dst)?;
    Ok(dst)
}

/// Create directory `name` (which may be nested, like `a/b`) under `parent`.
/// Returns the path of the top-level directory created, for selection.
pub fn make_dir(parent: &Path, name: &str) -> io::Result<PathBuf> {
    check_name(name, true)?;
    let path = parent.join(name);
    if exists(&path) {
        return Err(err(
            io::ErrorKind::AlreadyExists,
            format!("{name} already exists"),
        ));
    }
    fs::create_dir_all(&path)?;
    let first = Path::new(name)
        .components()
        .next()
        .map(|c| parent.join(c))
        .unwrap_or(path);
    Ok(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(root: &Path) {
        fs::create_dir_all(root.join("d/sub")).unwrap();
        fs::write(root.join("d/a.txt"), "a").unwrap();
        fs::write(root.join("d/sub/b.txt"), "b").unwrap();
        fs::write(root.join("f.txt"), "f").unwrap();
    }

    fn read(p: impl AsRef<Path>) -> String {
        fs::read_to_string(p).unwrap()
    }

    #[test]
    fn copies_files_and_directories() {
        let tmp = tempfile::tempdir().unwrap();
        let (src, dst) = (tmp.path().join("src"), tmp.path().join("dst"));
        tree(&src);
        fs::create_dir(&dst).unwrap();
        copy(&src.join("d"), &dst.join("d"), false).unwrap();
        copy(&src.join("f.txt"), &dst.join("f.txt"), false).unwrap();
        assert_eq!(read(dst.join("d/sub/b.txt")), "b");
        assert_eq!(read(dst.join("f.txt")), "f");
        assert!(src.join("d/a.txt").exists(), "source kept");
    }

    #[test]
    fn copy_keeps_mtime() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("a");
        fs::write(&src, "x").unwrap();
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        fs::OpenOptions::new()
            .write(true)
            .open(&src)
            .unwrap()
            .set_modified(old)
            .unwrap();
        copy(&src, &tmp.path().join("b"), false).unwrap();
        let m = fs::metadata(tmp.path().join("b"))
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(m, old);
    }

    #[test]
    fn refuses_to_overwrite_unless_asked() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        fs::write(&a, "new").unwrap();
        fs::write(&b, "old").unwrap();
        let e = copy(&a, &b, false).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(read(&b), "old");
        copy(&a, &b, true).unwrap();
        assert_eq!(read(&b), "new");
    }

    #[test]
    fn overwrites_read_only_file() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        fs::write(&a, "new").unwrap();
        fs::write(&b, "old").unwrap();
        let mut p = fs::metadata(&b).unwrap().permissions();
        p.set_readonly(true);
        fs::set_permissions(&b, p).unwrap();
        copy(&a, &b, true).unwrap();
        assert_eq!(read(&b), "new");
        fs::write(&a, "newer").unwrap();
        let mut p = fs::metadata(&b).unwrap().permissions();
        p.set_readonly(true);
        fs::set_permissions(&b, p).unwrap();
        move_path(&a, &b, true).unwrap();
        assert_eq!(read(&b), "newer");
    }

    #[test]
    fn overwrite_merges_directories() {
        let tmp = tempfile::tempdir().unwrap();
        let (src, dst) = (tmp.path().join("src"), tmp.path().join("dst"));
        tree(&src);
        fs::create_dir_all(dst.join("d")).unwrap();
        fs::write(dst.join("d/a.txt"), "old").unwrap();
        fs::write(dst.join("d/keep.txt"), "keep").unwrap();
        copy(&src.join("d"), &dst.join("d"), true).unwrap();
        assert_eq!(read(dst.join("d/a.txt")), "a");
        assert_eq!(read(dst.join("d/keep.txt")), "keep");
        assert_eq!(read(dst.join("d/sub/b.txt")), "b");
    }

    #[test]
    fn file_never_replaces_directory() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("x"), "").unwrap();
        fs::create_dir(tmp.path().join("y")).unwrap();
        assert!(copy(&tmp.path().join("x"), &tmp.path().join("y"), true).is_err());
        assert!(tmp.path().join("y").is_dir());
    }

    #[test]
    fn moves_and_merges() {
        let tmp = tempfile::tempdir().unwrap();
        let (src, dst) = (tmp.path().join("src"), tmp.path().join("dst"));
        tree(&src);
        fs::create_dir_all(dst.join("d")).unwrap();
        fs::write(dst.join("d/a.txt"), "old").unwrap();
        move_path(&src.join("f.txt"), &dst.join("f.txt"), false).unwrap();
        assert!(!src.join("f.txt").exists());
        assert_eq!(read(dst.join("f.txt")), "f");
        assert!(move_path(&src.join("d"), &dst.join("d"), false).is_err());
        move_path(&src.join("d"), &dst.join("d"), true).unwrap();
        assert!(!src.join("d").exists());
        assert_eq!(read(dst.join("d/a.txt")), "a");
        assert_eq!(read(dst.join("d/sub/b.txt")), "b");
    }

    #[test]
    fn destination_checks() {
        let tmp = tempfile::tempdir().unwrap();
        tree(tmp.path());
        let d = tmp.path().join("d");
        assert!(destination(&d, tmp.path()).is_err(), "same place");
        assert!(destination(&d, &d.join("sub")).is_err(), "into itself");
        assert_eq!(
            destination(&tmp.path().join("f.txt"), &d).unwrap(),
            d.join("f.txt")
        );
    }

    #[test]
    fn removes_permanently() {
        let tmp = tempfile::tempdir().unwrap();
        tree(tmp.path());
        remove_permanently(&tmp.path().join("d")).unwrap();
        remove_permanently(&tmp.path().join("f.txt")).unwrap();
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn symlinks_are_copied_and_removed_not_followed() {
        let tmp = tempfile::tempdir().unwrap();
        tree(tmp.path());
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(tmp.path().join("d"), &link).unwrap();
        copy(&link, &tmp.path().join("link2"), false).unwrap();
        assert!(fs::symlink_metadata(tmp.path().join("link2"))
            .unwrap()
            .file_type()
            .is_symlink());
        remove_permanently(&link).unwrap();
        assert!(tmp.path().join("d/a.txt").exists(), "target untouched");
    }

    #[test]
    fn renames_and_makes_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        tree(tmp.path());
        let p = rename(&tmp.path().join("f.txt"), "g.txt").unwrap();
        assert_eq!(read(&p), "f");
        assert!(rename(&p, "d").is_err(), "exists");
        assert!(rename(&p, "x/y").is_err(), "separator");
        assert!(rename(&p, " ").is_err(), "empty");
        let p = rename(&p, "G.txt").unwrap();
        assert!(p.ends_with("G.txt"));

        let made = make_dir(tmp.path(), "new/deep").unwrap();
        assert_eq!(made, tmp.path().join("new"));
        assert!(tmp.path().join("new/deep").is_dir());
        assert!(make_dir(tmp.path(), "new").is_err());
        assert!(make_dir(tmp.path(), "../escape").is_err());
    }
}
