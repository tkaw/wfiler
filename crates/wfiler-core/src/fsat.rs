//! Directory handles that never follow links below the starting point.
//!
//! Copy, move and delete walk directory trees. A plain path-based walk can
//! be tricked: if someone swaps a sub-directory for a symlink (or, on
//! Windows, a junction) while the walk runs, the next path lookup follows
//! it and the operation suddenly works on files somewhere else. The
//! [`Dir`] type closes that gap as far as each platform allows:
//!
//! - **Unix** keeps an open file descriptor for every directory it works
//!   in and names entries relative to it (`openat`, `unlinkat`, ...,
//!   always with `O_NOFOLLOW`), so a swapped path is never looked up again.
//! - **Windows** keeps every directory it works in open without
//!   `FILE_SHARE_DELETE`, so nobody can rename or delete it (and put a
//!   junction in its place) until the walk leaves it. Every entry is opened
//!   with `FILE_FLAG_OPEN_REPARSE_POINT` and checked through its handle, so
//!   an entry that turned into a link in the meantime is refused.
//!
//! Only the directory the walk starts in (the parent of the selected item)
//! is opened normally, links included: the user chose to work there.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};

/// What a directory entry is, without following links.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    File,
    Dir,
    /// A symlink, or on Windows a junction or other name-surrogate reparse
    /// point. Never followed.
    Link,
    /// A device, pipe or socket.
    Other,
}

pub(crate) fn kind_of(ft: fs::FileType) -> Kind {
    if ft.is_symlink() {
        Kind::Link
    } else if ft.is_dir() {
        Kind::Dir
    } else if ft.is_file() {
        Kind::File
    } else {
        Kind::Other
    }
}

/// The error for an entry that became a link while we worked on it.
pub(crate) fn became_link(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "{} was replaced by a link during the operation; left alone",
            path.display()
        ),
    )
}

/// The error for a device, pipe or socket, whose "contents" are not a file.
pub(crate) fn not_regular(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!(
            "{} is not a regular file (device, pipe or socket)",
            path.display()
        ),
    )
}

/// Split `path` into an open handle on its parent and its last component.
pub(crate) fn split(path: &Path) -> io::Result<(Dir, OsString)> {
    let name = path.file_name().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{}: no file name", path.display()),
        )
    })?;
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    Ok((Dir::open(parent)?, name.to_os_string()))
}

pub(crate) use imp::Dir;

#[cfg(unix)]
mod imp {
    use super::*;
    use rustix::fs::{AtFlags, FileType, Mode, OFlags};
    use rustix::io::Errno;
    use std::os::fd::OwnedFd;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::PermissionsExt;

    /// An open directory. Entries are named relative to its descriptor.
    #[derive(Debug)]
    pub(crate) struct Dir {
        path: PathBuf,
        fd: OwnedFd,
    }

    const DIR_FLAGS: OFlags = OFlags::RDONLY
        .union(OFlags::DIRECTORY)
        .union(OFlags::CLOEXEC);

    impl Dir {
        /// Open the directory at `path` (following links in `path`).
        pub fn open(path: &Path) -> io::Result<Dir> {
            let fd = rustix::fs::open(path, DIR_FLAGS, Mode::empty())?;
            Ok(Dir {
                path: path.to_path_buf(),
                fd,
            })
        }

        pub fn child(&self, name: &OsStr) -> PathBuf {
            self.path.join(name)
        }

        pub fn stat(&self, name: &OsStr) -> io::Result<Kind> {
            let st = rustix::fs::statat(&self.fd, name, AtFlags::SYMLINK_NOFOLLOW)?;
            Ok(match FileType::from_raw_mode(st.st_mode) {
                FileType::Symlink => Kind::Link,
                FileType::Directory => Kind::Dir,
                FileType::RegularFile => Kind::File,
                _ => Kind::Other,
            })
        }

        /// Open sub-directory `name`; fails if it is (now) a link.
        pub fn open_dir(&self, name: &OsStr) -> io::Result<Dir> {
            let flags = DIR_FLAGS | OFlags::NOFOLLOW;
            match rustix::fs::openat(&self.fd, name, flags, Mode::empty()) {
                Ok(fd) => Ok(Dir {
                    path: self.child(name),
                    fd,
                }),
                Err(Errno::LOOP) | Err(Errno::NOTDIR)
                    if self.stat(name).ok() == Some(Kind::Link) =>
                {
                    Err(became_link(&self.child(name)))
                }
                Err(e) => Err(e.into()),
            }
        }

        /// Names of the entries, without "." and "..".
        pub fn entries(&self) -> io::Result<Vec<OsString>> {
            let mut names = Vec::new();
            for e in rustix::fs::Dir::read_from(&self.fd)? {
                let e = e?;
                let n = e.file_name().to_bytes();
                if n != b"." && n != b".." {
                    names.push(OsStr::from_bytes(n).to_os_string());
                }
            }
            Ok(names)
        }

        /// Open regular file `name` for reading; refuses links and
        /// devices, pipes and sockets.
        pub fn open_file(&self, name: &OsStr) -> io::Result<File> {
            // O_NONBLOCK: opening a pipe must not hang. It changes nothing
            // for regular files.
            let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
            let fd = match rustix::fs::openat(&self.fd, name, flags, Mode::empty()) {
                Ok(fd) => fd,
                Err(Errno::LOOP) => return Err(became_link(&self.child(name))),
                Err(e) => return Err(e.into()),
            };
            let f = File::from(fd);
            if !f.metadata()?.is_file() {
                return Err(not_regular(&self.child(name)));
            }
            Ok(f)
        }

        /// Create file `name`, which must not exist (not even as a link).
        pub fn create_file(&self, name: &OsStr) -> io::Result<File> {
            let flags =
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            let fd = rustix::fs::openat(&self.fd, name, flags, Mode::from_raw_mode(0o600))?;
            Ok(File::from(fd))
        }

        pub fn mkdir(&self, name: &OsStr) -> io::Result<()> {
            Ok(rustix::fs::mkdirat(
                &self.fd,
                name,
                Mode::from_raw_mode(0o700),
            )?)
        }

        /// Remove a file or link (a link to a directory included).
        pub fn remove_file(&self, name: &OsStr) -> io::Result<()> {
            Ok(rustix::fs::unlinkat(&self.fd, name, AtFlags::empty())?)
        }

        /// Remove empty directory `name`.
        pub fn remove_dir(&self, name: &OsStr) -> io::Result<()> {
            Ok(rustix::fs::unlinkat(&self.fd, name, AtFlags::REMOVEDIR)?)
        }

        pub fn rename(&self, name: &OsStr, to: &Dir, to_name: &OsStr) -> io::Result<()> {
            Ok(rustix::fs::renameat(&self.fd, name, &to.fd, to_name)?)
        }

        /// Recreate link `name` as `to_name` in `to`, pointing to the same
        /// place. The target is copied as text, never looked at.
        pub fn copy_link(&self, name: &OsStr, to: &Dir, to_name: &OsStr) -> io::Result<()> {
            let target = rustix::fs::readlinkat(&self.fd, name, Vec::new())?;
            Ok(rustix::fs::symlinkat(target.as_c_str(), &to.fd, to_name)?)
        }

        pub fn metadata(&self) -> io::Result<fs::Metadata> {
            File::from(self.fd.try_clone()?).metadata()
        }

        pub fn set_permissions(&self, perms: fs::Permissions) -> io::Result<()> {
            // fchmod through the handle; also sidesteps `mode_t` being
            // 16 bits on macOS and 32 on Linux.
            File::from(self.fd.try_clone()?).set_permissions(perms)
        }
    }

    /// Permissions for a copy: never set-user-ID or set-group-ID, so a
    /// copied program does not run with its owner's rights. Directories
    /// keep the sticky bit, which protects shared folders.
    pub(crate) fn copy_permissions(meta: &fs::Metadata) -> fs::Permissions {
        let keep = if meta.is_dir() { 0o1777 } else { 0o777 };
        fs::Permissions::from_mode(meta.permissions().mode() & keep)
    }

    pub(crate) fn is_link_privilege_error(_e: &io::Error) -> bool {
        false
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_SHARE_WRITE: u32 = 0x2;
    const FILE_SHARE_DELETE: u32 = 0x4;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    const ERROR_PRIVILEGE_NOT_HELD: i32 = 1314;

    /// An open directory, held so it cannot be renamed or replaced.
    #[derive(Debug)]
    pub(crate) struct Dir {
        path: PathBuf,
        guard: File,
    }

    /// Open a directory handle that blocks renaming and deleting it. If
    /// someone else already holds it with delete access, fall back to a
    /// handle that shares delete (still checked to be a real directory).
    fn guard(path: &Path, no_follow: bool) -> io::Result<File> {
        let mut flags = FILE_FLAG_BACKUP_SEMANTICS;
        if no_follow {
            flags |= FILE_FLAG_OPEN_REPARSE_POINT;
        }
        let open = |share| {
            fs::OpenOptions::new()
                .read(true)
                .share_mode(share)
                .custom_flags(flags)
                .open(path)
        };
        match open(FILE_SHARE_READ | FILE_SHARE_WRITE) {
            Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => {
                open(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
            }
            r => r,
        }
    }

    impl Dir {
        /// Open the directory at `path` (following links in `path`).
        pub fn open(path: &Path) -> io::Result<Dir> {
            let guard = guard(path, false)?;
            Ok(Dir {
                path: path.to_path_buf(),
                guard,
            })
        }

        pub fn child(&self, name: &OsStr) -> PathBuf {
            self.path.join(name)
        }

        pub fn stat(&self, name: &OsStr) -> io::Result<Kind> {
            Ok(kind_of(fs::symlink_metadata(self.child(name))?.file_type()))
        }

        /// Open sub-directory `name`; fails if it is (now) a link.
        pub fn open_dir(&self, name: &OsStr) -> io::Result<Dir> {
            let path = self.child(name);
            let guard = guard(&path, true)?;
            let meta = guard.metadata()?;
            if meta.file_type().is_symlink() {
                return Err(became_link(&path));
            }
            if !meta.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::NotADirectory,
                    format!("{} is not a directory", path.display()),
                ));
            }
            Ok(Dir { path, guard })
        }

        pub fn entries(&self) -> io::Result<Vec<OsString>> {
            fs::read_dir(&self.path)?
                .map(|e| e.map(|e| e.file_name()))
                .collect()
        }

        /// Open regular file `name` for reading; refuses links.
        pub fn open_file(&self, name: &OsStr) -> io::Result<File> {
            let path = self.child(name);
            let f = fs::OpenOptions::new()
                .read(true)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&path)?;
            let meta = f.metadata()?;
            if meta.file_type().is_symlink() {
                return Err(became_link(&path));
            }
            if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                // Not a link but another reparse point, e.g. a OneDrive
                // placeholder: open it normally so its contents are fetched.
                let f = File::open(&path)?;
                if !f.metadata()?.is_file() {
                    return Err(not_regular(&path));
                }
                return Ok(f);
            }
            if !meta.is_file() {
                return Err(not_regular(&path));
            }
            Ok(f)
        }

        /// Create file `name`, which must not exist (not even as a link).
        pub fn create_file(&self, name: &OsStr) -> io::Result<File> {
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(self.child(name))
        }

        pub fn mkdir(&self, name: &OsStr) -> io::Result<()> {
            fs::create_dir(self.child(name))
        }

        /// Remove a file or link (a link to a directory included),
        /// clearing the read-only flag if needed.
        pub fn remove_file(&self, name: &OsStr) -> io::Result<()> {
            let path = self.child(name);
            let meta = fs::symlink_metadata(&path)?;
            if meta.file_type().is_symlink()
                && meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0
            {
                // A directory symlink or junction: RemoveDirectory removes
                // the link itself, never what it points to.
                return fs::remove_dir(&path);
            }
            match fs::remove_file(&path) {
                Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                    let mut perms = meta.permissions();
                    if !perms.readonly() {
                        return Err(e);
                    }
                    #[allow(clippy::permissions_set_readonly_false)]
                    perms.set_readonly(false);
                    fs::set_permissions(&path, perms)?;
                    fs::remove_file(&path)
                }
                r => r,
            }
        }

        /// Remove empty directory `name`, clearing the read-only flag if
        /// needed.
        pub fn remove_dir(&self, name: &OsStr) -> io::Result<()> {
            let path = self.child(name);
            match fs::remove_dir(&path) {
                Err(e) => {
                    let meta = fs::symlink_metadata(&path)?;
                    let mut perms = meta.permissions();
                    if !perms.readonly() || meta.file_type().is_symlink() {
                        return Err(e);
                    }
                    #[allow(clippy::permissions_set_readonly_false)]
                    perms.set_readonly(false);
                    fs::set_permissions(&path, perms).map_err(|_| e)?;
                    fs::remove_dir(&path)
                }
                r => r,
            }
        }

        pub fn rename(&self, name: &OsStr, to: &Dir, to_name: &OsStr) -> io::Result<()> {
            fs::rename(self.child(name), to.child(to_name))
        }

        /// Recreate link `name` as `to_name` in `to`, pointing to the same
        /// place. A junction is recreated as a directory symlink.
        pub fn copy_link(&self, name: &OsStr, to: &Dir, to_name: &OsStr) -> io::Result<()> {
            use std::os::windows::fs::{symlink_dir, symlink_file};
            let src = self.child(name);
            let target = fs::read_link(&src)?;
            let is_dir =
                fs::symlink_metadata(&src)?.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0;
            let dst = to.child(to_name);
            if is_dir {
                symlink_dir(target, dst)
            } else {
                symlink_file(target, dst)
            }
        }

        pub fn metadata(&self) -> io::Result<fs::Metadata> {
            self.guard.metadata()
        }

        pub fn set_permissions(&self, perms: fs::Permissions) -> io::Result<()> {
            fs::set_permissions(&self.path, perms)
        }
    }

    pub(crate) fn copy_permissions(meta: &fs::Metadata) -> fs::Permissions {
        meta.permissions()
    }

    /// Creating a symlink needs Developer Mode or administrator rights.
    pub(crate) fn is_link_privilege_error(e: &io::Error) -> bool {
        e.raw_os_error() == Some(ERROR_PRIVILEGE_NOT_HELD)
    }
}

pub(crate) use imp::{copy_permissions, is_link_privilege_error};

#[cfg(all(test, unix))]
mod tests {
    //! The handle-based calls themselves, with a link already in place.
    //! This is what a folder or file swapped for a link between wfiler's
    //! check and its open looks like to them: the checks before (in
    //! `ops.rs`) cannot see the swap, so these must refuse on their own.

    use super::*;
    use std::os::unix::fs::symlink;
    use std::sync::mpsc;
    use std::time::Duration;

    fn name(s: &str) -> &OsStr {
        OsStr::new(s)
    }

    #[test]
    fn open_file_refuses_a_link() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("real.txt"), "secret").unwrap();
        symlink(tmp.path().join("real.txt"), tmp.path().join("link")).unwrap();
        let dir = Dir::open(tmp.path()).unwrap();
        let e = dir.open_file(name("link")).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::InvalidData, "{e}");
        assert!(dir.open_file(name("real.txt")).is_ok());
    }

    #[test]
    fn open_dir_refuses_a_link() {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("real")).unwrap();
        symlink(tmp.path().join("real"), tmp.path().join("link")).unwrap();
        let dir = Dir::open(tmp.path()).unwrap();
        let Err(e) = dir.open_dir(name("link")) else {
            panic!("a link is not opened");
        };
        assert_eq!(e.kind(), io::ErrorKind::InvalidData, "{e}");
        assert!(dir.open_dir(name("real")).is_ok());
    }

    #[test]
    fn create_file_never_writes_through_a_link_or_over_a_file() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("target.txt");
        fs::write(&target, "keep").unwrap();
        symlink(&target, tmp.path().join("link")).unwrap();
        let dir = Dir::open(tmp.path()).unwrap();
        assert!(dir.create_file(name("link")).is_err());
        assert!(dir.create_file(name("target.txt")).is_err());
        assert_eq!(fs::read_to_string(&target).unwrap(), "keep");
        assert!(dir.create_file(name("new.txt")).is_ok());
    }

    #[test]
    fn open_file_does_not_block_on_a_pipe() {
        let tmp = tempfile::tempdir().unwrap();
        let fifo = tmp.path().join("fifo");
        let ok = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let path = tmp.path().to_path_buf();
        // Without O_NONBLOCK the open waits for a writer forever; the
        // thread is then left behind and the test fails on the timeout.
        std::thread::spawn(move || {
            let dir = Dir::open(&path).unwrap();
            let _ = tx.send(dir.open_file(name("fifo")).map(|_| ()));
        });
        let r = rx
            .recv_timeout(Duration::from_secs(10))
            .expect("opening a pipe blocked");
        assert_eq!(r.unwrap_err().kind(), io::ErrorKind::InvalidInput);
    }
}
