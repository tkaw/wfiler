//! Undo the last file operation.
//!
//! [`crate::Filer`] keeps a [`Record`] of the last copy, move, move to the
//! trash, rename or new folder, and can put things back the way they were.
//! Undoing never destroys anything:
//!
//! - a copy is undone by moving the copies to the trash, and only copies
//!   that are still exactly as they were made (see [`Fingerprint`]): one
//!   edited since may hold work;
//! - a move or rename is undone by moving back, and only where the old
//!   name is still free: nothing is overwritten;
//! - a new folder is removed only while it is empty;
//! - a move to the trash is undone by restoring the very items that went
//!   there (matched by original place, time and, on Linux, file identity),
//!   again only where the old name is still free.
//!
//! Items replaced by a copy or move are gone; those items are left as they
//! are and the dialog says so. Deleting permanently cannot be undone.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::lang::Lang;
use crate::tr;

/// What a tree looked like: enough to notice that it was changed. Times
/// are those of files (a folder's own time changes when a file in it is
/// opened by some programs).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fingerprint {
    dirs: u64,
    files: u64,
    bytes: u64,
    newest: Option<SystemTime>,
}

/// The [`Fingerprint`] of `path`, without following links; `None` when
/// it cannot be read completely.
pub(crate) fn fingerprint(path: &Path) -> Option<Fingerprint> {
    let mut fp = Fingerprint {
        dirs: 0,
        files: 0,
        bytes: 0,
        newest: None,
    };
    let mut stack = vec![(path.to_path_buf(), 0usize)];
    while let Some((p, depth)) = stack.pop() {
        let meta = fs::symlink_metadata(&p).ok()?;
        if meta.is_dir() {
            if depth >= crate::ops::MAX_DEPTH {
                return None;
            }
            fp.dirs += 1;
            for e in fs::read_dir(&p).ok()? {
                stack.push((e.ok()?.path(), depth + 1));
            }
        } else {
            fp.files += 1;
            fp.bytes += meta.len();
            let t = meta.modified().ok();
            fp.newest = fp.newest.max(t);
        }
    }
    Some(fp)
}

/// Something that identifies a file wherever it is renamed to on the same
/// disk (device and inode), where the system has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FileId(u64, u64);

pub(crate) fn file_id(path: &Path) -> Option<FileId> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        fs::symlink_metadata(path)
            .ok()
            .map(|m| FileId(m.dev(), m.ino()))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// Seconds since 1970, as the trash records deletion times.
pub(crate) fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// One item sent to the trash.
#[derive(Debug, Clone)]
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) struct Trashed {
    /// Where it was, with the folder's links resolved as the trash
    /// records it.
    pub path: PathBuf,
    pub id: Option<FileId>,
    /// When it was sent, in seconds since 1970: a little before and after.
    pub from: i64,
    pub to: i64,
}

/// One item a copy or move made.
#[derive(Debug, Clone)]
pub(crate) struct Made {
    pub src: PathBuf,
    pub dst: PathBuf,
    /// The copy as it was made (copies only).
    pub fingerprint: Option<Fingerprint>,
}

/// Operations that cannot be undone, for the message saying so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Irreversible {
    DeletedPermanently,
    FolderSync,
    /// Every item replaced one that was there: undoing would lose both.
    AllReplaced,
    /// The trash cannot be read back on this system (macOS).
    TrashUnsupported,
}

/// The last file operation, as far as it can be undone.
#[derive(Debug, Clone)]
pub(crate) enum Record {
    Copy {
        dest_dir: PathBuf,
        items: Vec<Made>,
        /// Items that replaced an existing one; left alone by undo.
        replaced: usize,
    },
    Move {
        src_dir: PathBuf,
        dest_dir: PathBuf,
        items: Vec<Made>,
        replaced: usize,
    },
    Trash {
        items: Vec<Trashed>,
    },
    Rename {
        /// The name now.
        path: PathBuf,
        /// The name before.
        old: OsString,
    },
    MakeDir {
        /// Folders made, outermost first.
        created: Vec<PathBuf>,
    },
    Irreversible(Irreversible),
}

impl Irreversible {
    pub fn message(self, lang: Lang) -> String {
        match self {
            Irreversible::DeletedPermanently => lang
                .pick(
                    "undo: the last operation, deleting permanently, cannot be undone",
                    "元に戻す: 直前の操作（完全に削除）は元に戻せません",
                )
                .into(),
            Irreversible::FolderSync => lang
                .pick(
                    "undo: the last operation, copying a folder comparison, cannot be undone",
                    "元に戻す: 直前の操作（フォルダ比較からのコピー）は元に戻せません",
                )
                .into(),
            Irreversible::AllReplaced => lang
                .pick(
                    "undo: every item of the last operation replaced an existing one, so it cannot be undone",
                    "元に戻す: 直前の操作はすべて既存の項目を上書きしたので、元に戻せません",
                )
                .into(),
            Irreversible::TrashUnsupported => lang
                .pick(
                    "undo: items cannot be taken back out of the trash on this system; use the Finder's Put Back",
                    "元に戻す: このシステムではごみ箱から取り出せません。Finder の「戻す」を使ってください",
                )
                .into(),
        }
    }
}

/// Undo a rename: give `path` its old name back, unless something has
/// that name now. Returns the restored path.
pub(crate) fn undo_rename(path: &Path, old: &OsString) -> io::Result<PathBuf> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no folder"))?;
    if fs::symlink_metadata(path).is_err() {
        return Err(gone());
    }
    let back = parent.join(old);
    let Some(old_str) = old.to_str() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the old name is not valid text; rename it by hand",
        ));
    };
    // Same checks as a rename typed by the user: the old name may have
    // been one that is refused now (that is why it was renamed).
    crate::ops::rename(path, old_str).map_err(|e| {
        if e.kind() == io::ErrorKind::AlreadyExists {
            in_the_way(&back)
        } else {
            e
        }
    })
}

/// Undo making folders: remove them, innermost first, each only while it
/// is a real, empty folder. Returns how many were removed and the reason
/// the first one left in place was kept.
pub(crate) fn undo_make_dir(created: &[PathBuf]) -> (usize, Option<io::Error>) {
    let mut removed = 0;
    for dir in created.iter().rev() {
        let r = match fs::symlink_metadata(dir) {
            Err(_) => Err(gone()),
            Ok(m) if !m.is_dir() => Err(io::Error::other("it is not a folder any more")),
            Ok(_) => match fs::read_dir(dir).map(|mut rd| rd.next().is_none()) {
                Ok(true) => fs::remove_dir(dir),
                Ok(false) => Err(io::Error::other("it is not empty any more")),
                Err(e) => Err(e),
            },
        };
        match r {
            Ok(()) => removed += 1,
            Err(e) => return (removed, Some(e)),
        }
    }
    (removed, None)
}

/// How undoing a move to the trash went.
#[derive(Debug, Default)]
pub(crate) struct Restored {
    pub done: usize,
    /// Something else has the old name now.
    pub in_the_way: usize,
    /// Not found in the trash (emptied, or put back already).
    pub gone: usize,
    pub errors: Vec<String>,
}

impl Restored {
    pub fn message(&self, lang: Lang) -> (String, bool) {
        let n = crate::job::items(self.done, lang);
        let mut msg = tr!(
            lang,
            "Undo: restored {n} from the trash",
            "元に戻す: {n}をごみ箱から戻しました"
        );
        push_kept(&mut msg, 0, self.gone, self.in_the_way, lang);
        let failed = !self.errors.is_empty() || self.done == 0;
        if let Some(first) = self.errors.first() {
            msg.push_str(&tr!(lang, "; failed: {first}", "。失敗: {first}"));
        }
        (msg, failed)
    }
}

/// Add the reasons items were left as they were to an undo message.
pub(crate) fn push_kept(msg: &mut String, changed: usize, gone: usize, taken: usize, lang: Lang) {
    if changed > 0 {
        msg.push_str(&tr!(
            lang,
            "; {changed} kept because they changed since",
            "。{changed} 個はその後変更されたので残しました"
        ));
    }
    if gone > 0 {
        msg.push_str(&tr!(
            lang,
            "; {gone} not found any more",
            "。{gone} 個は見つかりませんでした"
        ));
    }
    if taken > 0 {
        msg.push_str(&tr!(
            lang,
            "; {taken} left where they are because the name is taken",
            "。{taken} 個は同じ名前があるので、そのままにしました"
        ));
    }
}

fn gone() -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, "it is not there any more")
}

fn in_the_way(p: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::AlreadyExists,
        format!("{} exists now", crate::sanitize::file_name(p)),
    )
}

/// Where `path` will be recorded in the trash: its folder with links
/// resolved, as the trash library does.
pub(crate) fn trash_path(path: &Path) -> PathBuf {
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) if !parent.as_os_str().is_empty() => parent
            .canonicalize()
            .map(|p| p.join(name))
            .unwrap_or_else(|_| path.to_path_buf()),
        _ => path.to_path_buf(),
    }
}

/// Take `items` back out of the trash.
#[cfg(any(windows, all(unix, not(target_os = "macos"))))]
pub(crate) fn restore(items: &[Trashed]) -> Restored {
    let mut r = Restored::default();
    let listed = match trash::os_limited::list() {
        Ok(l) => l,
        Err(e) => {
            r.errors.push(e.to_string());
            return r;
        }
    };
    for t in items {
        match restore_one(t, &listed) {
            Ok(()) => r.done += 1,
            Err(e) if e.kind() == io::ErrorKind::NotFound => r.gone += 1,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => r.in_the_way += 1,
            Err(e) => r
                .errors
                .push(format!("{}: {e}", crate::sanitize::file_name(&t.path))),
        }
    }
    r
}

#[cfg(target_os = "macos")]
pub(crate) fn restore(_items: &[Trashed]) -> Restored {
    Restored {
        errors: vec!["not supported on macOS".into()],
        ..Restored::default()
    }
}

/// Whether items can be taken back out of the trash here.
pub(crate) const CAN_RESTORE: bool = cfg!(any(windows, all(unix, not(target_os = "macos"))));

#[cfg(any(windows, all(unix, not(target_os = "macos"))))]
fn restore_one(t: &Trashed, listed: &[trash::TrashItem]) -> io::Result<()> {
    // The entry for this very item: same place, sent at that time and,
    // where the system tells, the same file. Anyone can put an entry in
    // the trash folder of a USB stick, claiming any original place; the
    // file identity check keeps such an entry from being "restored" over
    // the user's file.
    let mut found: Vec<&trash::TrashItem> = listed
        .iter()
        .filter(|i| same_place(&i.original_path(), &t.path))
        .filter(|i| i.time_deleted >= t.from && i.time_deleted <= t.to)
        .filter(|i| t.id.is_none() || stored_id(i) == t.id)
        .collect();
    found.sort_by_key(|i| i.time_deleted);
    let Some(item) = found.pop() else {
        return Err(gone());
    };
    if fs::symlink_metadata(&t.path).is_ok() {
        return Err(in_the_way(&t.path));
    }
    // The folder it goes back to must still be the same real folder: the
    // trash library makes missing folders and follows links on the way.
    let parent = t.path.parent().unwrap_or(Path::new(""));
    match fs::symlink_metadata(parent) {
        Ok(m) if m.is_dir() => {}
        _ => {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "its folder is not there any more",
            ))
        }
    }
    if !same_place(&parent.canonicalize()?, parent) {
        return Err(io::Error::other(
            "its folder is reached through a link now; restore it from the trash by hand",
        ));
    }
    match trash::os_limited::restore_all([item.clone()]) {
        Ok(()) => Ok(()),
        Err(trash::Error::RestoreCollision { path, .. }) => Err(in_the_way(&path)),
        Err(e) => Err(io::Error::other(e.to_string())),
    }
}

/// The identity of the file an entry of the freedesktop.org trash keeps:
/// `info/NAME.trashinfo` describes `files/NAME`.
#[cfg(all(unix, not(target_os = "macos")))]
fn stored_id(item: &trash::TrashItem) -> Option<FileId> {
    let info = Path::new(&item.id);
    let name = info.file_stem()?;
    let file = info.parent()?.parent()?.join("files").join(name);
    file_id(&file)
}

#[cfg(windows)]
fn stored_id(_item: &trash::TrashItem) -> Option<FileId> {
    None
}

/// The same path, ignoring how Windows spells it (`\\?\`, letter case).
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn same_place(a: &Path, b: &Path) -> bool {
    #[cfg(windows)]
    {
        let norm = |p: &Path| {
            let s = p.to_string_lossy();
            let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
            s.trim_end_matches('\\').to_lowercase()
        };
        norm(a) == norm(b)
    }
    #[cfg(not(windows))]
    {
        a == b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fingerprint_notices_changes() {
        let d = tempfile::tempdir().unwrap();
        let top = d.path().join("t");
        fs::create_dir_all(top.join("sub")).unwrap();
        fs::write(top.join("sub/a.txt"), "one").unwrap();
        let before = fingerprint(&top).unwrap();
        assert_eq!(fingerprint(&top).unwrap(), before);
        fs::write(top.join("sub/a.txt"), "two!").unwrap();
        assert_ne!(fingerprint(&top).unwrap(), before);
        let again = fingerprint(&top).unwrap();
        fs::write(top.join("b.txt"), "").unwrap();
        assert_ne!(fingerprint(&top).unwrap(), again);
        assert!(fingerprint(&d.path().join("missing")).is_none());
    }

    #[test]
    fn rename_goes_back_unless_the_name_is_taken() {
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("new.txt"), "x").unwrap();
        let back = undo_rename(&d.path().join("new.txt"), &"old.txt".into()).unwrap();
        assert_eq!(back, d.path().join("old.txt"));
        assert!(back.exists());

        fs::write(d.path().join("new.txt"), "y").unwrap();
        let e = undo_rename(&d.path().join("new.txt"), &"old.txt".into()).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read_to_string(d.path().join("old.txt")).unwrap(), "x");

        let e = undo_rename(&d.path().join("gone.txt"), &"other.txt".into()).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn made_folders_are_removed_only_while_empty() {
        let d = tempfile::tempdir().unwrap();
        let a = d.path().join("a");
        let b = a.join("b");
        fs::create_dir_all(&b).unwrap();
        let created = vec![a.clone(), b.clone()];
        fs::write(b.join("work.txt"), "keep").unwrap();
        let (n, e) = undo_make_dir(&created);
        assert_eq!(n, 0);
        assert!(e.unwrap().to_string().contains("not empty"));
        assert!(b.join("work.txt").exists());

        fs::remove_file(b.join("work.txt")).unwrap();
        let (n, e) = undo_make_dir(&created);
        assert_eq!(n, 2);
        assert!(e.is_none());
        assert!(!a.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_place_of_a_made_folder_is_left_alone() {
        let d = tempfile::tempdir().unwrap();
        let target = d.path().join("target");
        fs::create_dir(&target).unwrap();
        let made = d.path().join("made");
        std::os::unix::fs::symlink(&target, &made).unwrap();
        let (n, e) = undo_make_dir(std::slice::from_ref(&made));
        assert_eq!(n, 0);
        assert!(e.is_some());
        assert!(target.exists());
        assert!(fs::symlink_metadata(&made).is_ok());
    }

    #[test]
    fn messages_in_both_languages() {
        for k in [
            Irreversible::DeletedPermanently,
            Irreversible::FolderSync,
            Irreversible::AllReplaced,
            Irreversible::TrashUnsupported,
        ] {
            assert!(k.message(Lang::En).starts_with("undo:"));
            assert!(k.message(Lang::Ja).starts_with("元に戻す:"));
        }
        let r = Restored {
            done: 2,
            in_the_way: 1,
            ..Restored::default()
        };
        let (en, failed) = r.message(Lang::En);
        assert!(!failed);
        assert!(
            en.contains("restored 2 items") && en.contains("1 left where"),
            "{en}"
        );
        let (ja, _) = r.message(Lang::Ja);
        assert!(ja.contains("2 個をごみ箱から戻しました"), "{ja}");
    }
}
