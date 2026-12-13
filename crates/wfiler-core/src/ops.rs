//! Low-level file operations: copy, move, delete, rename, make directory.
//!
//! These functions do not ask questions. The caller decides beforehand
//! whether an existing destination may be overwritten (see
//! [`crate::job`] for the interactive flow).
//!
//! Long operations report progress to a [`Monitor`] and stop early, with an
//! [`io::ErrorKind::Interrupted`] error, when it asks them to.

use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::fsat::{self, Dir, Kind};
use crate::origin::Origin;

/// Receives progress from long operations and tells them when to stop.
pub trait Monitor {
    /// A file (or symlink) is about to be processed.
    fn begin(&mut self, _path: &Path) {}
    /// `n` more bytes were written.
    fn bytes(&mut self, _n: u64) {}
    /// A file (or symlink) is finished. Directories are not counted.
    fn file_done(&mut self) {}
    /// A link was left out of a copy because the user may not create
    /// links (Windows without Developer Mode or administrator rights).
    fn link_skipped(&mut self, _path: &Path) {}
    /// A pipe, device or socket was left out of a copy: it has no content
    /// to copy, and reading it could block.
    fn special_skipped(&mut self, _path: &Path) {}
    /// A copy was made, but the destination could not keep the mark that
    /// says the source was downloaded (see [`crate::origin`]), e.g. a
    /// FAT or exFAT drive has no place for Windows' Mark of the Web.
    fn origin_lost(&mut self, _path: &Path) {}
    /// Whether the operation should stop as soon as possible.
    fn cancelled(&self) -> bool {
        false
    }
}

/// A monitor that ignores progress and never cancels.
pub struct NoMonitor;

impl Monitor for NoMonitor {}

/// The error returned when a [`Monitor`] cancelled the operation.
pub fn cancelled_error() -> io::Error {
    err(io::ErrorKind::Interrupted, "cancelled")
}

fn check(m: &dyn Monitor) -> io::Result<()> {
    if m.cancelled() {
        Err(cancelled_error())
    } else {
        Ok(())
    }
}

/// Bytes copied per read / write; also how often cancellation is checked.
const CHUNK: usize = 1024 * 1024;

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
///
/// Links (symlinks, and junctions on Windows) are never followed: they are
/// copied or moved as links, pointing to the same place. Directory trees
/// are walked through open directory handles (see [`crate::fsat`]), so a
/// folder swapped for a link during the operation is not followed either.
pub fn transfer(
    kind: Transfer,
    src: &Path,
    dst: &Path,
    overwrite: bool,
    m: &mut dyn Monitor,
) -> io::Result<()> {
    match kind {
        Transfer::Copy => copy_with(src, dst, overwrite, m),
        Transfer::Move => move_with(src, dst, overwrite, m),
    }
}

/// What to do with what cannot be copied: a link the user lacks the right
/// to create (Windows without Developer Mode), or a pipe, device or socket,
/// which has no content to copy and could block when read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CannotCopy {
    /// Leave it out and tell the [`Monitor`] (copy).
    Skip,
    /// Fail, so the source is kept (move).
    Error,
}

/// How many folders deep copy, move and delete go. Each level holds an
/// open directory and a stack frame; a folder nested deeper (made on
/// purpose: 30,000 levels take seconds to create) would otherwise exhaust
/// the thread's stack and abort wfiler. No path that deep can even be
/// named on Linux (`PATH_MAX` is 4096 bytes).
pub const MAX_DEPTH: usize = 2048;

/// Fail once `depth` folders have been entered below the item chosen.
fn check_depth(depth: usize, at: &Path) -> io::Result<()> {
    if depth >= MAX_DEPTH {
        return Err(err(
            io::ErrorKind::Other,
            format!(
                "nested more than {MAX_DEPTH} folders deep: {}",
                at.display()
            ),
        ));
    }
    Ok(())
}

/// Fail unless `src_kind` may be written to `name` in `dir`. Returns
/// whether something is there.
fn check_overwrite(src_kind: Kind, dir: &Dir, name: &OsStr, overwrite: bool) -> io::Result<bool> {
    let dst_kind = match dir.stat(name) {
        Ok(k) => k,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    let dst = dir.child(name);
    if !overwrite {
        return Err(err(
            io::ErrorKind::AlreadyExists,
            format!("{} already exists", dst.display()),
        ));
    }
    // A link to a directory is not a directory: nothing is merged into it.
    if (src_kind == Kind::Dir) != (dst_kind == Kind::Dir) {
        let what = if dst_kind == Kind::Dir {
            "a directory with a file"
        } else {
            "a file with a directory"
        };
        return Err(err(
            io::ErrorKind::AlreadyExists,
            format!("cannot replace {what}: {}", dst.display()),
        ));
    }
    Ok(true)
}

pub fn copy(src: &Path, dst: &Path, overwrite: bool) -> io::Result<()> {
    copy_with(src, dst, overwrite, &mut NoMonitor)
}

/// [`copy`] with progress and cancellation. A file interrupted half way is
/// removed, so the destination never holds a truncated copy.
///
/// Links that cannot be recreated for lack of rights (Windows without
/// Developer Mode) are left out and reported with [`Monitor::link_skipped`];
/// pipes, devices and sockets with [`Monitor::special_skipped`].
/// On Unix, copies never keep the set-user-ID and set-group-ID bits.
pub fn copy_with(src: &Path, dst: &Path, overwrite: bool, m: &mut dyn Monitor) -> io::Result<()> {
    check(m)?;
    let (sd, sn) = fsat::split(src)?;
    let (dd, dn) = fsat::split(dst)?;
    copy_at(&sd, &sn, &dd, &dn, overwrite, CannotCopy::Skip, 0, m)
}

/// Open (making them as needed) the folders between `root` and `dst`, a
/// path below `root`, and return the folder `dst` goes in and its name.
/// Used to copy single files into the same place of another folder tree.
///
/// The folders are walked from `root` without following links: a link
/// (or a file) where a folder should be is refused, so a copy never lands
/// somewhere else. Each name must also be one this system can hold
/// safely (see [`crate::names`]: on Windows no device names such as
/// `nul.txt`, no `name:stream`, no trailing dots). Folders made get the
/// permissions of the folder at the same place above `src`, if any.
pub(crate) fn prepare_dest(
    root: &Path,
    dst: &Path,
    src: &Path,
) -> io::Result<(Dir, std::ffi::OsString)> {
    let rel = dst.strip_prefix(root).map_err(|_| {
        err(
            io::ErrorKind::InvalidInput,
            "destination outside the folder",
        )
    })?;
    let parts: Vec<&OsStr> = rel
        .components()
        .map(|c| match c {
            std::path::Component::Normal(n) => Ok(n),
            _ => Err(err(
                io::ErrorKind::InvalidInput,
                "unexpected path component",
            )),
        })
        .collect::<io::Result<_>>()?;
    let Some((last, folders)) = parts.split_last() else {
        return Err(err(io::ErrorKind::InvalidInput, "no file name"));
    };
    for p in &parts {
        if let Some(name) = p.to_str() {
            check_name(name, false)?;
        }
    }
    let mut dir = Dir::open(root)?;
    let depth = parts.len();
    for (i, name) in folders.iter().enumerate() {
        match dir.stat(name) {
            Ok(Kind::Dir) => {}
            Ok(_) => {
                return Err(err(
                    io::ErrorKind::AlreadyExists,
                    format!("not a folder: {}", dir.child(name).display()),
                ))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                dir.mkdir(name)?;
                // The folder at the same depth above the source file.
                if let Some(meta) = src
                    .ancestors()
                    .nth(depth - 1 - i)
                    .and_then(|p| fs::symlink_metadata(p).ok())
                    .filter(|m| m.is_dir())
                {
                    if let Ok(made) = dir.open_dir(name) {
                        let _ = made.set_permissions(fsat::copy_permissions(&meta));
                    }
                }
            }
            Err(e) => return Err(e),
        }
        dir = dir.open_dir(name)?;
    }
    Ok((dir, last.to_os_string()))
}

/// Copy the file `src` to `name` in `dir` (see [`prepare_dest`]), like
/// [`copy_with`] does: links in the source are refused, the download mark
/// and the modification time are kept, set-user-ID bits are not.
pub(crate) fn copy_file_into(
    src: &Path,
    dir: &Dir,
    name: &OsStr,
    overwrite: bool,
    m: &mut dyn Monitor,
) -> io::Result<()> {
    check(m)?;
    let (sd, sn) = fsat::split(src)?;
    match sd.stat(&sn)? {
        Kind::File => {}
        Kind::Link => return Err(fsat::became_link(src)),
        _ => {
            return Err(err(
                io::ErrorKind::InvalidInput,
                format!("{} is not a file", src.display()),
            ))
        }
    }
    copy_at(&sd, &sn, dir, name, overwrite, CannotCopy::Skip, 0, m)
}

#[allow(clippy::too_many_arguments)] // the walk state is passed down as is
fn copy_at(
    sd: &Dir,
    sn: &OsStr,
    dd: &Dir,
    dn: &OsStr,
    overwrite: bool,
    cannot: CannotCopy,
    depth: usize,
    m: &mut dyn Monitor,
) -> io::Result<()> {
    check(m)?;
    let kind = sd.stat(sn)?;
    let dst_exists = check_overwrite(kind, dd, dn, overwrite)?;
    match kind {
        Kind::Link => {
            m.begin(&sd.child(sn));
            if dst_exists {
                dd.remove_file(dn)?;
            }
            match sd.copy_link(sn, dd, dn) {
                Err(e) if cannot == CannotCopy::Skip && fsat::is_link_privilege_error(&e) => {
                    m.link_skipped(&sd.child(sn));
                }
                r => r?,
            }
            m.file_done();
            Ok(())
        }
        Kind::Dir => {
            check_depth(depth, &sd.child(sn))?;
            let s = sd.open_dir(sn)?;
            if !dst_exists {
                dd.mkdir(dn)?;
            }
            let d = dd.open_dir(dn)?;
            for name in s.entries()? {
                copy_at(&s, &name, &d, &name, overwrite, cannot, depth + 1, m)?;
            }
            // Permissions last so a read-only directory can still be filled.
            if let Ok(meta) = s.metadata() {
                let _ = d.set_permissions(fsat::copy_permissions(&meta));
            }
            Ok(())
        }
        Kind::File => {
            m.begin(&sd.child(sn));
            copy_file_at(sd, sn, dd, dn, dst_exists, m)?;
            m.file_done();
            Ok(())
        }
        Kind::Other if cannot == CannotCopy::Skip => {
            m.special_skipped(&sd.child(sn));
            Ok(())
        }
        Kind::Other => Err(fsat::not_regular(&sd.child(sn))),
    }
}

fn copy_file_at(
    sd: &Dir,
    sn: &OsStr,
    dd: &Dir,
    dn: &OsStr,
    dst_exists: bool,
    m: &mut dyn Monitor,
) -> io::Result<()> {
    let mut from = sd.open_file(sn)?;
    let meta = from.metadata()?;
    // Replace, never write into, what is there: it may be a link (writing
    // would change its target) or a hard link shared with another file.
    if dst_exists {
        dd.remove_file(dn)?;
    }
    let mut to = dd.create_file(dn)?;
    if let Err(e) = copy_data(&mut from, &mut to, m) {
        drop(to);
        let _ = dd.remove_file(dn);
        return Err(e);
    }
    // Keep the "downloaded from the internet" marks, so a copy is checked
    // like the original when opened (Windows' copy keeps them too). Before
    // the times: writing a stream changes the modification time.
    let origin = Origin::read(&sd.child(sn), &from);
    if !origin.is_empty() && origin.write(&dd.child(dn), &to).is_err() && origin.guards_opening() {
        m.origin_lost(&dd.child(dn));
    }
    // Keep the modification time, like `cp -p` and Explorer do.
    if let Ok(mtime) = meta.modified() {
        let _ = to.set_modified(mtime);
    }
    // Permissions last: a read-only copy could not have been written.
    let _ = to.set_permissions(fsat::copy_permissions(&meta));
    Ok(())
}

/// Copy the contents in chunks, reporting bytes and checking for
/// cancellation between chunks.
fn copy_data(from: &mut fs::File, to: &mut fs::File, m: &mut dyn Monitor) -> io::Result<()> {
    let mut buf = vec![0; CHUNK];
    loop {
        check(m)?;
        let n = match from.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        to.write_all(&buf[..n])?;
        m.bytes(n as u64);
    }
    to.flush()
}

pub fn move_path(src: &Path, dst: &Path, overwrite: bool) -> io::Result<()> {
    move_with(src, dst, overwrite, &mut NoMonitor)
}

/// [`move_path`] with progress and cancellation. Between file systems,
/// files are moved one by one (copy, then delete the source), so a
/// cancelled move leaves each file either in the source or in the
/// destination, never in both or neither. A link that cannot be recreated
/// there is an error, and the source link stays.
pub fn move_with(src: &Path, dst: &Path, overwrite: bool, m: &mut dyn Monitor) -> io::Result<()> {
    check(m)?;
    let (sd, sn) = fsat::split(src)?;
    let (dd, dn) = fsat::split(dst)?;
    move_at(&sd, &sn, &dd, &dn, overwrite, 0, m)
}

fn move_at(
    sd: &Dir,
    sn: &OsStr,
    dd: &Dir,
    dn: &OsStr,
    overwrite: bool,
    depth: usize,
    m: &mut dyn Monitor,
) -> io::Result<()> {
    check(m)?;
    let kind = sd.stat(sn)?;
    let dst_exists = check_overwrite(kind, dd, dn, overwrite)?;
    if kind == Kind::Dir && dst_exists {
        return move_children(sd, sn, dd, dn, overwrite, depth, m);
    }
    if dst_exists {
        // rename() replaces files on both platforms, but not read-only ones
        // on Windows, and must not follow a symlink; remove it explicitly.
        dd.remove_file(dn)?;
    }
    m.begin(&sd.child(sn));
    match sd.rename(sn, dd, dn) {
        Ok(()) => {
            m.file_done();
            Ok(())
        }
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            // Different file system or drive: copy, then delete the source.
            if kind == Kind::Dir {
                check_depth(depth, &sd.child(sn))?;
                dd.mkdir(dn)?;
                move_children(sd, sn, dd, dn, overwrite, depth, m)
            } else {
                copy_at(sd, sn, dd, dn, overwrite, CannotCopy::Error, depth, m)?;
                sd.remove_file(sn)
            }
        }
        Err(e) => Err(e),
    }
}

/// Move every entry of directory `sn` into the existing directory `dn`,
/// then remove the emptied `sn`.
fn move_children(
    sd: &Dir,
    sn: &OsStr,
    dd: &Dir,
    dn: &OsStr,
    overwrite: bool,
    depth: usize,
    m: &mut dyn Monitor,
) -> io::Result<()> {
    check_depth(depth, &sd.child(sn))?;
    {
        let s = sd.open_dir(sn)?;
        let d = dd.open_dir(dn)?;
        for name in s.entries()? {
            move_at(&s, &name, &d, &name, overwrite, depth + 1, m)?;
        }
        if let Ok(meta) = s.metadata() {
            let _ = d.set_permissions(fsat::copy_permissions(&meta));
        }
        // Both handles close here: Windows cannot remove a directory that
        // is held open.
    }
    sd.remove_dir(sn)
}

/// Delete `path` for good. Directories are removed recursively; links
/// (symlinks, and junctions on Windows) are removed as links, never
/// followed, even if one appears in place of a folder during the deletion.
pub fn remove_permanently(path: &Path) -> io::Result<()> {
    remove_with(path, &mut NoMonitor)
}

/// [`remove_permanently`] with progress and cancellation.
pub fn remove_with(path: &Path, m: &mut dyn Monitor) -> io::Result<()> {
    check(m)?;
    let (d, name) = fsat::split(path)?;
    remove_at(&d, &name, 0, m)
}

fn remove_at(d: &Dir, name: &OsStr, depth: usize, m: &mut dyn Monitor) -> io::Result<()> {
    check(m)?;
    if d.stat(name)? == Kind::Dir {
        check_depth(depth, &d.child(name))?;
        {
            let sub = d.open_dir(name)?;
            for n in sub.entries()? {
                remove_at(&sub, &n, depth + 1, m)?;
            }
        }
        d.remove_dir(name)
    } else {
        m.begin(&d.child(name));
        d.remove_file(name)?;
        m.file_done();
        Ok(())
    }
}

/// Send `paths` to the desktop trash (Recycle Bin on Windows, the
/// freedesktop.org trash on Linux).
///
/// On Linux and the BSDs a file on another disk (a USB stick, a second
/// drive) goes to that disk's own trash folder, `.Trash-UID` or
/// `.Trash/UID` at the top of the disk. Whoever made the disk made those
/// folders, and the trash library follows a link there: a stick whose
/// `.Trash-1000/files` points to `~/.config/autostart` would turn
/// "move to the trash" into "install this to run at the next login". So
/// those folders are checked first, and a trash that is a link, or not
/// owned by the user, is refused; deleting permanently still works.
pub fn move_to_trash(paths: &[PathBuf]) -> io::Result<()> {
    #[cfg(all(unix, not(target_os = "macos")))]
    for p in paths {
        volume_trash::check(p)?;
    }
    trash::delete_all(paths).map_err(|e| io::Error::other(e.to_string()))
}

/// Checks on the per-disk trash folders of the freedesktop.org trash
/// specification, which the `trash` crate uses without looking at links
/// or owners (GLib checks both).
#[cfg(all(unix, not(target_os = "macos")))]
mod volume_trash {
    use std::fs;
    use std::io;
    use std::os::unix::fs::MetadataExt;
    use std::path::{Path, PathBuf};

    /// Fail if trashing `path` could use a per-disk trash folder that is a
    /// link or belongs to someone else.
    pub(super) fn check(path: &Path) -> io::Result<()> {
        let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) else {
            return Ok(());
        };
        // As the trash library does: the folder holding the item, with
        // links resolved, but not the item itself.
        let parent = parent.canonicalize()?;
        if home_trash_device()
            .is_some_and(|dev| fs::metadata(&parent).is_ok_and(|m| m.dev() == dev))
        {
            return Ok(());
        }
        let uid = rustix::process::getuid().as_raw();
        // Any folder above the item may be the top of a mount; check them
        // all rather than guess which one the library picks.
        for top in parent.ancestors() {
            let admin = top.join(".Trash");
            if fs::symlink_metadata(&admin).is_ok_and(|m| m.is_dir() && m.mode() & 0o1000 != 0) {
                own_folder(&admin.join(uid.to_string()), uid)?;
            }
            own_folder(&top.join(format!(".Trash-{uid}")), uid)?;
        }
        Ok(())
    }

    /// `dir`, if it exists, and its `files` and `info`, if they exist,
    /// must be real folders owned by `uid`.
    pub(super) fn own_folder(dir: &Path, uid: u32) -> io::Result<()> {
        for p in [dir.to_path_buf(), dir.join("files"), dir.join("info")] {
            match fs::symlink_metadata(&p) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    if p == dir {
                        return Ok(());
                    }
                }
                Err(e) => return Err(e),
                Ok(m) if m.file_type().is_dir() && m.uid() == uid => {}
                Ok(m) => {
                    let why = if m.file_type().is_symlink() {
                        "is a link"
                    } else if !m.file_type().is_dir() {
                        "is not a folder"
                    } else {
                        "belongs to another user"
                    };
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        format!(
                            "the trash on this disk is not safe to use ({} {why}); delete permanently instead",
                            p.display()
                        ),
                    ));
                }
            }
        }
        Ok(())
    }

    /// The device of the home trash (`$XDG_DATA_HOME/Trash`), or of the
    /// nearest folder above it that exists.
    fn home_trash_device() -> Option<u64> {
        let data = std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| dirs::home_dir().map(|h| h.join(".local/share")))?;
        data.join("Trash")
            .ancestors()
            .find_map(|p| fs::metadata(p).ok())
            .map(|m| m.dev())
    }
}

/// Number of files (everything but directories) and bytes of regular files
/// under `path`, without following symlinks. Unreadable parts are skipped.
/// Stops early, returning what was counted, when `m` is cancelled;
/// `on_progress` is called with the running totals now and then.
pub fn measure(path: &Path, m: &dyn Monitor, on_progress: &mut dyn FnMut(u64, u64)) -> (u64, u64) {
    let mut totals = (0, 0);
    let mut stack = vec![path.to_path_buf()];
    while let Some(p) = stack.pop() {
        if m.cancelled() {
            break;
        }
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        if meta.is_dir() {
            if let Ok(rd) = fs::read_dir(&p) {
                stack.extend(rd.flatten().map(|e| e.path()));
            }
        } else {
            totals.0 += 1;
            if meta.is_file() {
                totals.1 += meta.len();
            }
            if totals.0 % 256 == 0 {
                on_progress(totals.0, totals.1);
            }
        }
    }
    totals
}

/// How many links (symlinks, and junctions on Windows) are among `paths`
/// or inside them, looking at no more than `budget` entries. Links are not
/// followed. Returns the count and whether every entry was looked at.
pub fn count_links(paths: &[PathBuf], budget: usize) -> (u64, bool) {
    let mut links = 0;
    let mut seen = 0;
    let mut stack: Vec<PathBuf> = paths.iter().rev().cloned().collect();
    while let Some(p) = stack.pop() {
        if seen >= budget {
            return (links, false);
        }
        seen += 1;
        let Ok(meta) = fs::symlink_metadata(&p) else {
            continue;
        };
        match fsat::kind_of(meta.file_type()) {
            Kind::Link => links += 1,
            Kind::Dir => {
                if let Ok(rd) = fs::read_dir(&p) {
                    stack.extend(rd.flatten().map(|e| e.path()));
                }
            }
            Kind::File | Kind::Other => {}
        }
    }
    (links, true)
}

/// Check a single name typed by the user (rename, make directory).
fn check_name(name: &str, allow_nested: bool) -> io::Result<()> {
    Ok(crate::names::check(name, allow_nested)?)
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

    /// A folder nested `levels` deep under `root/name`, made relative to
    /// each level (the full path is longer than the OS allows).
    #[cfg(unix)]
    fn nest(root: &Path, name: &str, levels: usize) {
        use rustix::fs::{mkdirat, openat, Mode, OFlags, CWD};
        let mut fd = openat(CWD, root, OFlags::DIRECTORY | OFlags::RDONLY, Mode::empty()).unwrap();
        let mut n = name;
        for _ in 0..levels {
            mkdirat(&fd, n, Mode::from_raw_mode(0o755)).unwrap();
            fd = openat(&fd, n, OFlags::DIRECTORY | OFlags::RDONLY, Mode::empty()).unwrap();
            n = "a";
        }
    }

    /// Raise the open-file limit enough to walk `levels` folders, or say
    /// why not.
    #[cfg(unix)]
    fn enough_files(levels: u64) -> bool {
        use rustix::process::{getrlimit, setrlimit, Resource, Rlimit};
        let lim = getrlimit(Resource::Nofile);
        let want = levels * 2 + 64;
        if lim.current.is_some_and(|c| c >= want) {
            return true;
        }
        if lim.maximum.is_some_and(|m| m < want) {
            return false;
        }
        setrlimit(
            Resource::Nofile,
            Rlimit {
                current: Some(want),
                maximum: lim.maximum,
            },
        )
        .is_ok()
    }

    #[test]
    #[cfg(unix)]
    fn too_deep_a_folder_is_an_error_not_a_crash() {
        if !enough_files(MAX_DEPTH as u64 + 8) {
            eprintln!("skipped: the open-file limit is too low");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        nest(&root, "deep", MAX_DEPTH + 5);
        // As deep as the job thread allows: the same stack size.
        let r = std::thread::Builder::new()
            .stack_size(crate::job::JOB_STACK)
            .spawn(move || {
                let copied = copy(&root.join("deep"), &root.join("copy"), false);
                let moved = move_path(&root.join("copy"), &root.join("moved"), false);
                let removed = remove_permanently(&root.join("deep"));
                (copied, moved, removed)
            })
            .unwrap()
            .join()
            .expect("no stack overflow");
        for e in [r.0.unwrap_err(), r.2.unwrap_err()] {
            assert!(e.to_string().contains("folders deep"), "{e}");
        }
        // The partial copy was within the limit, so moving it works.
        r.1.unwrap();
        // tempdir's own clean-up uses std's remove_dir_all, which copes.
    }

    #[test]
    #[cfg(all(unix, not(target_os = "macos")))]
    fn a_disk_trash_that_is_a_link_or_someone_elses_is_refused() {
        use super::volume_trash::own_folder;
        let uid = rustix::process::getuid().as_raw();
        let tmp = tempfile::tempdir().unwrap();
        let t = tmp.path();
        // Missing: the library creates it, fine.
        own_folder(&t.join(".Trash-1000"), uid).unwrap();
        // A real folder of ours, with real files/ and info/.
        fs::create_dir_all(t.join("ok/files")).unwrap();
        fs::create_dir_all(t.join("ok/info")).unwrap();
        own_folder(&t.join("ok"), uid).unwrap();
        // files/ pointing elsewhere (the autostart attack).
        fs::create_dir_all(t.join("bad/info")).unwrap();
        fs::create_dir(t.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(t.join("elsewhere"), t.join("bad/files")).unwrap();
        let e = own_folder(&t.join("bad"), uid).unwrap_err();
        assert!(e.to_string().contains("is a link"), "{e}");
        // The trash folder itself a link.
        std::os::unix::fs::symlink(t.join("ok"), t.join("linked")).unwrap();
        assert!(own_folder(&t.join("linked"), uid).is_err());
        // Someone else's.
        assert!(own_folder(&t.join("ok"), uid + 1).is_err());
        // A file where the folder should be.
        fs::write(t.join("file"), "").unwrap();
        assert!(own_folder(&t.join("file"), uid).is_err());
    }

    #[test]
    #[cfg(all(unix, not(target_os = "macos")))]
    fn trashing_is_refused_before_anything_moves() {
        // `check` looks at every folder above the item; plant a bad
        // .Trash-UID next to it. When the temp folder is on the home
        // trash's disk nothing is checked (the home trash is used), so the
        // refusal is asserted only where it applies; observe.sh covers a
        // real second disk.
        let uid = rustix::process::getuid().as_raw();
        let tmp = tempfile::tempdir().unwrap();
        let t = tmp.path();
        fs::create_dir(t.join("elsewhere")).unwrap();
        std::os::unix::fs::symlink(t.join("elsewhere"), t.join(format!(".Trash-{uid}"))).unwrap();
        fs::write(t.join("x.desktop"), "").unwrap();
        if let Err(e) = super::volume_trash::check(&t.join("x.desktop")) {
            assert!(e.to_string().contains("not safe"), "{e}");
        }
        assert!(t.join("x.desktop").exists());
    }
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
    fn copy_keeps_the_downloaded_mark() {
        use crate::origin::{mark_for_test, read_for_test, test_mark};
        let Some((name, value)) = test_mark() else {
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        fs::create_dir(&src).unwrap();
        let file = src.join("setup.exe");
        fs::write(&file, "MZ").unwrap();
        if !mark_for_test(&file, name, value) {
            eprintln!("file system cannot hold {name}; skipped");
            return;
        }
        let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
        let f = fs::OpenOptions::new().write(true).open(&file).unwrap();
        f.set_modified(old).unwrap();
        let mut perms = f.metadata().unwrap().permissions();
        perms.set_readonly(true);
        drop(f);
        fs::set_permissions(&file, perms).unwrap();

        // A single file, a file inside a copied folder, and an overwrite.
        let one = tmp.path().join("one.exe");
        copy(&file, &one, false).unwrap();
        assert_eq!(read_for_test(&one, name).as_deref(), Some(value));
        assert_eq!(fs::metadata(&one).unwrap().modified().unwrap(), old);
        let tree = tmp.path().join("tree");
        copy(&src, &tree, false).unwrap();
        assert_eq!(
            read_for_test(&tree.join("setup.exe"), name).as_deref(),
            Some(value)
        );
        let plain = tmp.path().join("plain");
        fs::write(&plain, "x").unwrap();
        copy(&plain, &one, true).unwrap();
        assert_eq!(read_for_test(&one, name), None, "no stale mark");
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
        // An existing file is never replaced (a plain rename would).
        fs::write(tmp.path().join("other.txt"), "other").unwrap();
        let e = rename(&p, "other.txt").unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(read(tmp.path().join("other.txt")), "other");
        assert_eq!(read(&p), "f");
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

    /// Counts progress and cancels after `stop_after` bytes.
    #[derive(Default)]
    struct Counter {
        files: u64,
        bytes: u64,
        stop_after: Option<u64>,
    }

    impl Monitor for Counter {
        fn bytes(&mut self, n: u64) {
            self.bytes += n;
        }
        fn file_done(&mut self) {
            self.files += 1;
        }
        fn cancelled(&self) -> bool {
            self.stop_after.is_some_and(|n| self.bytes >= n)
        }
    }

    #[test]
    fn reports_progress() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        tree(&src);
        fs::write(src.join("d/big"), vec![7u8; CHUNK * 2 + 5]).unwrap();
        let mut c = Counter::default();
        copy_with(&src, &tmp.path().join("dst"), false, &mut c).unwrap();
        assert_eq!(c.files, 4);
        assert_eq!(c.bytes, (CHUNK * 2 + 5 + 3) as u64);
        assert_eq!(
            measure(&src, &NoMonitor, &mut |_, _| {}),
            (c.files, c.bytes)
        );
        assert_eq!(
            fs::read(tmp.path().join("dst/d/big")).unwrap().len(),
            CHUNK * 2 + 5
        );
    }

    #[test]
    fn cancelled_copy_leaves_no_partial_file() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a"), tmp.path().join("b"));
        fs::write(&a, vec![1u8; CHUNK * 3]).unwrap();
        let mut c = Counter {
            stop_after: Some(1),
            ..Counter::default()
        };
        let e = copy_with(&a, &b, false, &mut c).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::Interrupted);
        assert_eq!(c.bytes, CHUNK as u64, "stopped after the first chunk");
        assert!(!exists(&b), "partial copy removed");
        assert!(a.exists());
    }

    #[test]
    fn cancelled_delete_and_move_stop_early() {
        let tmp = tempfile::tempdir().unwrap();
        tree(tmp.path());
        let mut c = Counter {
            stop_after: Some(0),
            ..Counter::default()
        };
        assert!(remove_with(&tmp.path().join("d"), &mut c).is_err());
        assert!(tmp.path().join("d/a.txt").exists());
        let e = move_with(&tmp.path().join("d"), &tmp.path().join("e"), false, &mut c);
        assert_eq!(e.unwrap_err().kind(), io::ErrorKind::Interrupted);
        assert!(tmp.path().join("d/a.txt").exists());
    }

    /// Make a directory link: a symlink on Unix, a junction on Windows
    /// (which needs no special rights).
    fn dir_link(target: &Path, link: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(target, link).unwrap();
        #[cfg(windows)]
        {
            // mklink takes "/" as a switch: pass paths with "\\" only.
            let out = std::process::Command::new("cmd")
                .arg("/C")
                .arg("mklink")
                .arg("/J")
                .arg(link)
                .arg(target)
                .output()
                .unwrap();
            assert!(out.status.success(), "mklink /J failed: {out:?}");
        }
    }

    fn is_link(p: &Path) -> bool {
        fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
    }

    /// `outside` holds the same names as the tree under `victim`, so a
    /// delete or copy that wrongly follows a link would touch them.
    fn outside(root: &Path) -> PathBuf {
        let out = root.join("outside");
        fs::create_dir_all(out.join("sub")).unwrap();
        for i in 0..5 {
            fs::write(out.join(format!("f{i}")), "secret").unwrap();
        }
        fs::write(out.join("sub/g"), "secret").unwrap();
        out
    }

    fn victim(root: &Path) -> PathBuf {
        let v = root.join("victim");
        fs::create_dir_all(v.join("sub")).unwrap();
        for i in 0..5 {
            fs::write(v.join(format!("f{i}")), "mine").unwrap();
        }
        fs::write(v.join("sub/g"), "mine").unwrap();
        v
    }

    fn outside_intact(out: &Path) {
        for i in 0..5 {
            assert_eq!(read(out.join(format!("f{i}"))), "secret");
        }
        assert_eq!(read(out.join("sub/g")), "secret");
    }

    #[test]
    fn delete_removes_nested_links_not_targets() {
        let tmp = tempfile::tempdir().unwrap();
        let out = outside(tmp.path());
        let v = victim(tmp.path());
        dir_link(&out, &v.join("sub").join("link"));
        assert_eq!(count_links(std::slice::from_ref(&v), 100), (1, true));
        assert_eq!(count_links(std::slice::from_ref(&v), 2), (0, false));
        remove_permanently(&v).unwrap();
        assert!(!exists(&v));
        outside_intact(&out);
    }

    #[test]
    fn delete_removes_a_selected_dir_link_only() {
        let tmp = tempfile::tempdir().unwrap();
        let out = outside(tmp.path());
        let link = tmp.path().join("link");
        dir_link(&out, &link);
        remove_permanently(&link).unwrap();
        assert!(!exists(&link));
        outside_intact(&out);
    }

    #[test]
    fn copy_keeps_dir_links_as_links_and_does_not_loop() {
        let tmp = tempfile::tempdir().unwrap();
        let out = outside(tmp.path());
        let v = victim(tmp.path());
        dir_link(&out, &v.join("out"));
        // A link back to its own parent would loop forever if followed.
        dir_link(&v, &v.join("sub").join("loop"));
        let dst = tmp.path().join("copy");
        let mut c = Counter::default();
        copy_with(&v, &dst, false, &mut c).unwrap();
        assert_eq!(read(dst.join("sub/g")), "mine");
        assert!(is_link(&dst.join("out")));
        assert!(is_link(&dst.join("sub/loop")));
        assert_eq!(
            fs::read_link(dst.join("out")).unwrap(),
            fs::read_link(v.join("out")).unwrap()
        );
        assert_eq!(c.files, 8, "5 + g + 2 links");
        outside_intact(&out);
        // Moving keeps links as links too.
        let moved = tmp.path().join("moved");
        move_path(&dst, &moved, false).unwrap();
        assert!(is_link(&moved.join("out")));
        // And deleting the copy leaves the original and the target alone.
        remove_permanently(&moved).unwrap();
        assert_eq!(read(v.join("f0")), "mine");
        outside_intact(&out);
    }

    #[test]
    fn overwrite_replaces_a_link_instead_of_writing_through_it() {
        let tmp = tempfile::tempdir().unwrap();
        let out = outside(tmp.path());
        let v = victim(tmp.path());
        let dst = tmp.path().join("dst");
        fs::create_dir(&dst).unwrap();
        // dst/sub is a link to `outside`: a directory must not merge into it.
        dir_link(&out, &dst.join("sub"));
        let e = copy(&v.join("sub"), &dst.join("sub"), true).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
        outside_intact(&out);
    }

    #[cfg(unix)]
    #[test]
    fn overwrite_replaces_a_file_link() {
        let tmp = tempfile::tempdir().unwrap();
        let out = outside(tmp.path());
        let v = victim(tmp.path());
        let dst = tmp.path().join("f0");
        std::os::unix::fs::symlink(out.join("f0"), &dst).unwrap();
        copy(&v.join("f0"), &dst, true).unwrap();
        assert!(!is_link(&dst));
        assert_eq!(read(&dst), "mine");
        outside_intact(&out);
    }

    /// Swaps `victim` for a link to `outside` when the first file starts,
    /// imitating an attacker racing the operation.
    struct Swapper {
        victim: PathBuf,
        outside: PathBuf,
        done: bool,
    }

    impl Monitor for Swapper {
        fn begin(&mut self, _path: &Path) {
            if self.done {
                return;
            }
            self.done = true;
            let aside = self.victim.with_file_name("aside");
            // On Windows the open directory cannot be renamed: the race is
            // blocked outright.
            if fs::rename(&self.victim, &aside).is_ok() {
                dir_link(&self.outside, &self.victim);
            }
        }
    }

    #[test]
    fn delete_does_not_follow_a_folder_swapped_for_a_link() {
        let tmp = tempfile::tempdir().unwrap();
        let out = outside(tmp.path());
        let v = victim(tmp.path());
        let mut m = Swapper {
            victim: v.clone(),
            outside: out.clone(),
            done: false,
        };
        let _ = remove_with(&v, &mut m);
        assert!(m.done);
        outside_intact(&out);
    }

    #[test]
    fn copy_does_not_follow_a_folder_swapped_for_a_link() {
        let tmp = tempfile::tempdir().unwrap();
        let out = outside(tmp.path());
        let v = victim(tmp.path());
        let dst = tmp.path().join("copy");
        let mut m = Swapper {
            victim: v.clone(),
            outside: out.clone(),
            done: false,
        };
        let _ = copy_with(&v, &dst, false, &mut m);
        assert!(m.done);
        for i in 0..5 {
            let p = dst.join(format!("f{i}"));
            assert!(!p.exists() || read(&p) == "mine", "copied from the link");
        }
        if dst.join("sub/g").exists() {
            assert_eq!(read(dst.join("sub/g")), "mine");
        }
    }

    #[cfg(unix)]
    #[test]
    fn copy_drops_setuid_and_setgid() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("prog");
        fs::write(&src, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&src, fs::Permissions::from_mode(0o6755)).unwrap();
        let mode = fs::metadata(&src).unwrap().permissions().mode();
        if mode & 0o6000 == 0 {
            return; // The file system ignores the bits (e.g. nosuid).
        }
        copy(&src, &tmp.path().join("copy"), false).unwrap();
        let mode = fs::metadata(tmp.path().join("copy"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o7777, 0o755);
    }

    #[cfg(unix)]
    #[test]
    fn copied_folders_keep_their_permissions_and_sticky_bit_only() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("shared");
        fs::create_dir(&src).unwrap();
        fs::write(src.join("f"), "f").unwrap();
        fs::set_permissions(&src, fs::Permissions::from_mode(0o3750)).unwrap();
        copy(&src, &tmp.path().join("copy"), false).unwrap();
        let mode = fs::metadata(tmp.path().join("copy"))
            .unwrap()
            .permissions()
            .mode();
        // Sticky kept (it protects shared folders), set-group-ID dropped.
        assert_eq!(mode & 0o7777, 0o1750);
    }

    #[cfg(unix)]
    #[test]
    fn copy_skips_pipes_instead_of_hanging() {
        #[derive(Default)]
        struct Specials(Vec<PathBuf>);
        impl Monitor for Specials {
            fn special_skipped(&mut self, path: &Path) {
                self.0.push(path.to_path_buf());
            }
        }
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("src");
        fs::create_dir(&src).unwrap();
        // Names around the pipe so it is neither first nor last.
        fs::write(src.join("a.txt"), "a").unwrap();
        fs::write(src.join("z.txt"), "z").unwrap();
        let fifo = src.join("m.fifo");
        let ok = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return;
        }
        // A folder holding a pipe: everything else is copied, the pipe is
        // left out and reported.
        let mut m = Specials::default();
        copy_with(&src, &tmp.path().join("copy"), false, &mut m).unwrap();
        assert_eq!(read(tmp.path().join("copy/a.txt")), "a");
        assert_eq!(read(tmp.path().join("copy/z.txt")), "z");
        assert!(fs::symlink_metadata(tmp.path().join("copy/m.fifo")).is_err());
        assert_eq!(m.0, vec![fifo.clone()]);
        // A pipe chosen on its own: nothing is made, and it is reported.
        let mut m = Specials::default();
        copy_with(&fifo, &tmp.path().join("one"), false, &mut m).unwrap();
        assert!(fs::symlink_metadata(tmp.path().join("one")).is_err());
        assert_eq!(m.0.len(), 1);
    }
}
