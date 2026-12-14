//! Whether a settings file can be trusted: only its owner (or the system's
//! administrators) may be able to change it.
//!
//! The config file can name the editor wfiler runs and can turn safety
//! checks off, so anyone who can write it can make wfiler run a program of
//! their choice. Before using it, wfiler checks who can change it, the same
//! way OpenSSH checks `~/.ssh/config`:
//!
//! - Unix: the file and every directory above it must belong to you or to
//!   root, and must not be writable by other users. Group write is fine when
//!   the group is your own private group (same id as your user, as Ubuntu and
//!   Fedora create it), and a sticky directory such as `/tmp` is fine because
//!   others cannot replace what you put there.
//! - Windows: the file and its folder must belong to you, SYSTEM,
//!   Administrators or TrustedInstaller, and no other account or group may be
//!   allowed to write, delete or re-permission them.

use std::fmt;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use crate::lang::Lang;
use crate::tr;

/// Why a file cannot be trusted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// `path` (the file or a folder above it) belongs to someone else.
    Owner { path: PathBuf, owner: String },
    /// Someone other than you can change `path`.
    Writable { path: PathBuf, by: String },
}

impl Problem {
    /// The file or folder the problem is on.
    pub fn path(&self) -> &Path {
        match self {
            Problem::Owner { path, .. } | Problem::Writable { path, .. } => path,
        }
    }

    pub fn message(&self, lang: Lang) -> String {
        match self {
            Problem::Owner { path, owner } => {
                let path = path.display();
                tr!(
                    lang,
                    "{path} belongs to another user ({owner})",
                    "{path} の所有者が別のユーザー（{owner}）です"
                )
            }
            Problem::Writable { path, by } => {
                let path = path.display();
                tr!(
                    lang,
                    "{path} can be changed by other users ({by})",
                    "{path} は他のユーザーも書き換えられます（{by}）"
                )
            }
        }
    }

    /// How to fix it, briefly (the path is in [`Problem::message`]).
    pub fn hint(&self, lang: Lang) -> String {
        if cfg!(windows) {
            tr!(
                lang,
                "remove other accounts' write access in Properties > Security",
                "プロパティ > セキュリティで他のアカウントの書き込み権限を外してください"
            )
        } else {
            match self {
                Problem::Owner { .. } => tr!(
                    lang,
                    "fix with sudo chown $USER",
                    "sudo chown $USER で直せます"
                ),
                Problem::Writable { .. } => {
                    tr!(lang, "fix with chmod go-w", "chmod go-w で直せます")
                }
            }
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message(Lang::En))
    }
}

impl std::error::Error for Problem {}

/// Check an opened settings file (`path` is the name it was opened by).
/// The file's own permissions are read from `file`, so they are those of
/// the file actually read even if `path` is swapped meanwhile.
pub fn check(file: &File, path: &Path) -> io::Result<Option<Problem>> {
    imp::check(file, path)
}

#[cfg(unix)]
mod imp {
    use std::collections::BTreeSet;
    use std::fs::{self, File};
    use std::io;
    use std::os::unix::fs::MetadataExt;
    use std::path::{Path, PathBuf};

    use super::Problem;

    pub fn check(file: &File, path: &Path) -> io::Result<Option<Problem>> {
        let me = Me {
            uid: rustix::process::geteuid().as_raw(),
            gid: rustix::process::getegid().as_raw(),
        };
        let real = fs::canonicalize(path)?;
        if let Some(p) = judge(&file.metadata()?, false, me, &real) {
            return Ok(Some(p));
        }
        // Every directory above the file, and above the name it was opened
        // by when that is a link: whoever can write one of them can put
        // another file (or link) in its place.
        let mut dirs = BTreeSet::new();
        dirs.extend(real.ancestors().skip(1).map(Path::to_path_buf));
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            let parent = fs::canonicalize(parent)?;
            dirs.extend(parent.ancestors().map(Path::to_path_buf));
        }
        // Report the outermost problem first: it is the one to fix.
        for dir in dirs {
            if let Some(p) = judge(&fs::metadata(&dir)?, true, me, &dir) {
                return Ok(Some(p));
            }
        }
        Ok(None)
    }

    #[derive(Clone, Copy)]
    pub(super) struct Me {
        pub uid: u32,
        pub gid: u32,
    }

    fn judge(meta: &fs::Metadata, is_dir: bool, me: Me, path: &Path) -> Option<Problem> {
        judge_raw(meta.uid(), meta.gid(), meta.mode(), is_dir, me, path)
    }

    pub(super) fn judge_raw(
        uid: u32,
        gid: u32,
        mode: u32,
        is_dir: bool,
        me: Me,
        path: &Path,
    ) -> Option<Problem> {
        let path = PathBuf::from(path);
        if uid != me.uid && uid != 0 {
            return Some(Problem::Owner {
                path,
                owner: format!("uid {uid}"),
            });
        }
        // In a sticky directory only a file's owner (or the directory's)
        // can remove or rename it.
        if is_dir && mode & 0o1000 != 0 {
            return None;
        }
        if mode & 0o002 != 0 {
            return Some(Problem::Writable {
                path,
                by: "o+w".into(),
            });
        }
        // A user private group has the user's own id; anything else may
        // have other members.
        let private_group = gid == me.gid && gid == me.uid;
        if mode & 0o020 != 0 && !private_group {
            return Some(Problem::Writable {
                path,
                by: format!("g+w, gid {gid}"),
            });
        }
        None
    }
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::fs::{self, File, OpenOptions};
    use std::io;
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;
    use std::path::{Path, PathBuf};
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE};
    use windows_sys::Win32::Security::Authorization::{
        ConvertSidToStringSidW, GetSecurityInfo, SE_FILE_OBJECT,
    };
    use windows_sys::Win32::Security::{
        GetAce, GetTokenInformation, LookupAccountSidW, TokenUser, ACCESS_ALLOWED_ACE, ACE_HEADER,
        ACL, DACL_SECURITY_INFORMATION, INHERIT_ONLY_ACE, OWNER_SECURITY_INFORMATION,
        PSECURITY_DESCRIPTOR, PSID, SID_NAME_USE, TOKEN_QUERY, TOKEN_USER,
    };
    use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_BACKUP_SEMANTICS, READ_CONTROL};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    use super::Problem;

    /// Accounts that may own and change settings besides the user: they can
    /// change anything on the machine anyway.
    const SYSTEM_SIDS: &[&str] = &[
        "S-1-5-18",                                                    // SYSTEM
        "S-1-5-32-544",                                                // Administrators
        "S-1-3-0", // CREATOR OWNER (stands for the owner)
        "S-1-5-80-956008885-3425870976-2347424992-3018822048-1520093", // TrustedInstaller
    ];

    const ACCESS_ALLOWED_ACE_TYPE: u8 = 0;
    const DELETE: u32 = 0x0001_0000;
    const WRITE_DAC: u32 = 0x0004_0000;
    const WRITE_OWNER: u32 = 0x0008_0000;
    const GENERIC_ALL: u32 = 0x1000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const COMMON: u32 = DELETE | WRITE_DAC | WRITE_OWNER | GENERIC_ALL | GENERIC_WRITE;
    /// FILE_WRITE_DATA, FILE_APPEND_DATA.
    const FILE_WRITE: u32 = COMMON | 0x2 | 0x4;
    /// FILE_ADD_FILE, FILE_DELETE_CHILD. Adding a subfolder (0x4) is
    /// allowed: it cannot replace the file (`C:\` grants it to all users).
    const DIR_WRITE: u32 = COMMON | 0x2 | 0x40;

    pub fn check(file: &File, path: &Path) -> io::Result<Option<Problem>> {
        let me = current_user_sid()?;
        let real = fs::canonicalize(path)?;
        let handle = file.as_raw_handle() as HANDLE;
        if let Some(p) = judge(handle, false, &me, &real)? {
            return Ok(Some(p));
        }
        // Only the folder the file is in: the folders above it inherit
        // their permissions from the user profile or the drive, and the
        // drive root lets every user add folders.
        if let Some(dir) = real.parent() {
            let dir_file = OpenOptions::new()
                .access_mode(READ_CONTROL)
                .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
                .open(dir)?;
            let handle = dir_file.as_raw_handle() as HANDLE;
            return judge(handle, true, &me, dir);
        }
        Ok(None)
    }

    fn trusted(sid: &str, me: &str) -> bool {
        sid == me || SYSTEM_SIDS.contains(&sid)
    }

    fn judge(handle: HANDLE, is_dir: bool, me: &str, path: &Path) -> io::Result<Option<Problem>> {
        let mut owner: PSID = null_mut();
        let mut dacl: *mut ACL = null_mut();
        let mut sd: PSECURITY_DESCRIPTOR = null_mut();
        // SAFETY: valid handle and out pointers; `sd` owns the buffer the
        // other pointers point into and is freed below.
        let err = unsafe {
            GetSecurityInfo(
                handle,
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
                &mut owner,
                null_mut(),
                &mut dacl,
                null_mut(),
                &mut sd,
            )
        };
        if err != 0 {
            return Err(io::Error::from_raw_os_error(err as i32));
        }
        let _free = LocalBox(sd);
        let path = PathBuf::from(path);
        if !owner.is_null() && !trusted(&sid_string(owner)?, me) {
            return Ok(Some(Problem::Owner {
                path,
                owner: account_name(owner),
            }));
        }
        if dacl.is_null() {
            // No access list at all: everyone has full access.
            return Ok(Some(Problem::Writable {
                path,
                by: "Everyone".into(),
            }));
        }
        let write = if is_dir { DIR_WRITE } else { FILE_WRITE };
        // SAFETY: `dacl` points into `sd`, which is alive.
        let count = unsafe { (*dacl).AceCount };
        for i in 0..count as u32 {
            let mut ace: *mut c_void = null_mut();
            // SAFETY: index below AceCount; GetAce returns a pointer into
            // the ACL.
            if unsafe { GetAce(dacl, i, &mut ace) } == 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: every ACE starts with an ACE_HEADER.
            let header = unsafe { &*(ace as *const ACE_HEADER) };
            if header.AceType != ACCESS_ALLOWED_ACE_TYPE
                || u32::from(header.AceFlags) & INHERIT_ONLY_ACE != 0
            {
                // Deny entries only take access away; inherit-only ones
                // apply to what is created inside, not to this object.
                continue;
            }
            // SAFETY: the type says this is an ACCESS_ALLOWED_ACE.
            let allowed = unsafe { &*(ace as *const ACCESS_ALLOWED_ACE) };
            if allowed.Mask & write == 0 {
                continue;
            }
            let sid = &allowed.SidStart as *const u32 as PSID;
            if !trusted(&sid_string(sid)?, me) {
                return Ok(Some(Problem::Writable {
                    path,
                    by: account_name(sid),
                }));
            }
        }
        Ok(None)
    }

    /// Frees a buffer Windows allocated with LocalAlloc.
    struct LocalBox(*mut c_void);

    impl Drop for LocalBox {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: allocated by the API that returned it.
                unsafe { LocalFree(self.0) };
            }
        }
    }

    fn sid_string(sid: PSID) -> io::Result<String> {
        let mut out: *mut u16 = null_mut();
        // SAFETY: `sid` is a valid SID; `out` is freed by LocalBox.
        if unsafe { ConvertSidToStringSidW(sid, &mut out) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let _free = LocalBox(out.cast());
        // SAFETY: a NUL-terminated string from the API.
        let len = (0..).take_while(|&i| unsafe { *out.add(i) } != 0).count();
        let s = unsafe { std::slice::from_raw_parts(out, len) };
        Ok(String::from_utf16_lossy(s))
    }

    /// `DOMAIN\name` for a SID, or the SID itself when it has no name.
    fn account_name(sid: PSID) -> String {
        let mut name = [0u16; 256];
        let mut domain = [0u16; 256];
        let mut name_len = name.len() as u32;
        let mut domain_len = domain.len() as u32;
        let mut kind: SID_NAME_USE = 0;
        // SAFETY: buffers and their lengths match.
        let ok = unsafe {
            LookupAccountSidW(
                null(),
                sid,
                name.as_mut_ptr(),
                &mut name_len,
                domain.as_mut_ptr(),
                &mut domain_len,
                &mut kind,
            )
        };
        if ok == 0 {
            return sid_string(sid).unwrap_or_else(|_| "?".into());
        }
        let name = String::from_utf16_lossy(&name[..name_len as usize]);
        let domain = String::from_utf16_lossy(&domain[..domain_len as usize]);
        if domain.is_empty() {
            name
        } else {
            format!("{domain}\\{name}")
        }
    }

    fn current_user_sid() -> io::Result<String> {
        let mut token: HANDLE = null_mut();
        // SAFETY: the pseudo handle of this process; the token is closed below.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
            return Err(io::Error::last_os_error());
        }
        struct Token(HANDLE);
        impl Drop for Token {
            fn drop(&mut self) {
                // SAFETY: opened above.
                unsafe { CloseHandle(self.0) };
            }
        }
        let token = Token(token);
        let mut len = 0u32;
        // SAFETY: asks for the size only.
        unsafe { GetTokenInformation(token.0, TokenUser, null_mut(), 0, &mut len) };
        // u64 keeps the buffer aligned for TOKEN_USER.
        let mut buf = vec![0u64; (len as usize).div_ceil(8)];
        // SAFETY: the buffer holds `len` bytes.
        if unsafe {
            GetTokenInformation(token.0, TokenUser, buf.as_mut_ptr().cast(), len, &mut len)
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: filled in as a TOKEN_USER above.
        let user = unsafe { &*(buf.as_ptr() as *const TOKEN_USER) };
        sid_string(user.User.Sid)
    }
}

#[cfg(not(any(unix, windows)))]
mod imp {
    use super::Problem;
    use std::fs::File;
    use std::io;
    use std::path::Path;

    pub fn check(_file: &File, _path: &Path) -> io::Result<Option<Problem>> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn own_new_file_is_trusted() {
        let dir = tempfile::tempdir().unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o700)).unwrap();
        }
        let path = dir.path().join("config.toml");
        fs::write(&path, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        }
        let file = File::open(&path).unwrap();
        assert_eq!(check(&file, &path).unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn world_writable_file_or_folder_is_not() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("wfiler");
        fs::create_dir(&sub).unwrap();
        let path = sub.join("config.toml");
        fs::write(&path, "").unwrap();
        let set =
            |p: &Path, mode| fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
        set(dir.path(), 0o700);
        set(&sub, 0o700);

        set(&path, 0o646);
        let file = File::open(&path).unwrap();
        let p = check(&file, &path).unwrap().expect("o+w file");
        assert!(matches!(&p, Problem::Writable { path: p, .. } if p.ends_with("config.toml")));
        assert!(p.hint(Lang::En).contains("chmod go-w"));

        set(&path, 0o600);
        set(&sub, 0o777);
        let p = check(&file, &path).unwrap().expect("o+w folder");
        assert!(matches!(&p, Problem::Writable { path: p, .. } if p.ends_with("wfiler")));

        // Sticky folders (like /tmp) are fine.
        set(&sub, 0o1777);
        assert_eq!(check(&file, &path).unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn link_to_a_file_in_an_open_folder_is_not() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let set =
            |p: &Path, mode| fs::set_permissions(p, fs::Permissions::from_mode(mode)).unwrap();
        set(dir.path(), 0o700);
        let open = dir.path().join("open");
        let mine = dir.path().join("mine");
        fs::create_dir(&open).unwrap();
        fs::create_dir(&mine).unwrap();
        let target = mine.join("config.toml");
        fs::write(&target, "").unwrap();
        set(&target, 0o600);
        let link = open.join("config.toml");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        set(&open, 0o777);
        let file = File::open(&link).unwrap();
        let p = check(&file, &link).unwrap().expect("link in o+w folder");
        assert!(p.path().ends_with("open"));
        set(&open, 0o700);
        assert_eq!(check(&file, &link).unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn owners_and_groups() {
        use super::imp::{judge_raw, Me};
        let p = Path::new("/x");
        // Ubuntu-style private group: same id as the user.
        let me = Me {
            uid: 1000,
            gid: 1000,
        };
        assert_eq!(judge_raw(1000, 1000, 0o664, false, me, p), None);
        assert_eq!(judge_raw(0, 0, 0o644, false, me, p), None);
        assert!(matches!(
            judge_raw(1001, 1000, 0o644, false, me, p),
            Some(Problem::Owner { .. })
        ));
        // A shared group.
        assert!(matches!(
            judge_raw(1000, 100, 0o664, false, me, p),
            Some(Problem::Writable { .. })
        ));
        let shared = Me {
            uid: 1000,
            gid: 100,
        };
        assert!(judge_raw(1000, 100, 0o664, false, shared, p).is_some());
        assert_eq!(judge_raw(1000, 100, 0o644, false, shared, p), None);
        // root may not trust files of other users.
        let root = Me { uid: 0, gid: 0 };
        assert!(judge_raw(1000, 1000, 0o600, false, root, p).is_some());
    }

    #[cfg(windows)]
    #[test]
    fn file_everyone_may_write_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "").unwrap();
        let file = File::open(&path).unwrap();
        // *S-1-1-0 = Everyone, whatever the system language calls it.
        let status = std::process::Command::new("icacls")
            .arg(&path)
            .args(["/grant", "*S-1-1-0:(W)"])
            .stdout(std::process::Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
        let p = check(&file, &path).unwrap().expect("Everyone can write");
        assert!(matches!(p, Problem::Writable { .. }), "{p:?}");
    }
}
