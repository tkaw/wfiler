//! Which disk (file system) a file or folder is on, so that a search
//! through a folder tree can stay on the disk it started on.
//!
//! - Unix (Linux, macOS): the device number (`st_dev`) of each item, which
//!   the folder listing already has. A mounted disk, a network share
//!   (NFS, SMB, sshfs), a USB stick or `/proc` inside the tree has a
//!   different one.
//! - Kernel and system file systems (`/proc`, `/sys`, `/dev/pts`,
//!   cgroups, debugfs, automount points, macOS `devfs`, ...) are told
//!   apart with `statfs`, and are never searched: reading them shows
//!   nothing useful, can be slow or block, and an automount point would
//!   connect to a network share.
//! - macOS: the system and the data volumes are one disk to the user
//!   (`/Users` on the read-only system volume is a "firmlink" to the data
//!   volume), so they count as the same.
//! - Windows: a folder tree can only lead to another volume through a
//!   mount folder or a junction, both reparse points that are never
//!   followed (they are links), so every item reached is on the starting
//!   volume and there is nothing to check.

use std::fs::Metadata;
use std::path::Path;

/// Tells whether an item is on the same disk as the folder it is in.
#[derive(Debug, Clone, Default)]
pub(crate) struct Disks {
    /// macOS: the system and the data volume.
    #[cfg(target_os = "macos")]
    same: Option<(u64, u64)>,
}

impl Disks {
    pub(crate) fn new() -> Self {
        Disks {
            #[cfg(target_os = "macos")]
            same: macos_volumes(),
        }
    }

    /// The disk `meta` (not following links) is on.
    pub(crate) fn id(&self, meta: &Metadata) -> u64 {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            meta.dev()
        }
        #[cfg(not(unix))]
        {
            let _ = meta;
            0
        }
    }

    /// Whether `child`, at `path`, is on the same disk as the folder it
    /// was found in, `parent`.
    pub(crate) fn same(&self, parent: u64, child: u64, path: &Path) -> bool {
        if parent == child {
            return true;
        }
        #[cfg(target_os = "macos")]
        if let Some((sys, data)) = self.same {
            // The data volume itself, under /System/Volumes, is the same
            // files again that the firmlinks (/Users, /Applications, ...)
            // lead to: keep it out, so nothing is found twice.
            let pair = (parent == sys && child == data) || (parent == data && child == sys);
            return pair && path != Path::new(MACOS_DATA);
        }
        let _ = path;
        false
    }
}

#[cfg(target_os = "macos")]
const MACOS_DATA: &str = "/System/Volumes/Data";

#[cfg(target_os = "macos")]
fn macos_volumes() -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let sys = std::fs::symlink_metadata("/").ok()?.dev();
    let data = std::fs::symlink_metadata(MACOS_DATA).ok()?.dev();
    (sys != data).then_some((sys, data))
}

/// Whether `path` is on a kernel or system file system that a search
/// should never look into (see the module documentation).
#[cfg(target_os = "linux")]
pub(crate) fn is_system(path: &Path) -> bool {
    let Ok(st) = rustix::fs::statfs(path) else {
        return false;
    };
    // The magic numbers are 32 bits; f_type is signed on some targets.
    is_system_magic(st.f_type as u32)
}

#[cfg(target_os = "linux")]
fn is_system_magic(magic: u32) -> bool {
    matches!(
        magic,
        0x0000_9fa0 // proc
            | 0x6265_6572 // sysfs
            | 0x0000_1cd1 // devpts
            | 0x6462_6720 // debugfs
            | 0x7472_6163 // tracefs
            | 0x7363_6673 // securityfs
            | 0x0027_e0eb // cgroup
            | 0x6367_7270 // cgroup2
            | 0xcafe_4a11 // bpf
            | 0x6165_676c // pstore
            | 0x6265_6570 // configfs
            | 0xde5e_81e4 // efivarfs
            | 0x6573_5543 // fusectl
            | 0x4249_4e4d // binfmt_misc
            | 0x1980_0202 // mqueue
            | 0xf97c_ff8c // selinuxfs
            | 0x4341_5d53 // smackfs
            | 0x6e73_6673 // nsfs
            | 0x0000_0187 // autofs (would mount a share)
    )
}

#[cfg(target_os = "macos")]
pub(crate) fn is_system(path: &Path) -> bool {
    let Ok(st) = rustix::fs::statfs(path) else {
        return false;
    };
    let name: Vec<u8> = st
        .f_fstypename
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u8)
        .collect();
    matches!(&name[..], b"devfs" | b"fdesc" | b"autofs")
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub(crate) fn is_system(_path: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_folder_same_disk() {
        let d = tempfile::tempdir().unwrap();
        let disks = Disks::new();
        let a = disks.id(&std::fs::symlink_metadata(d.path()).unwrap());
        std::fs::create_dir(d.path().join("x")).unwrap();
        let b = disks.id(&std::fs::symlink_metadata(d.path().join("x")).unwrap());
        assert!(disks.same(a, b, &d.path().join("x")));
        assert!(!is_system(d.path()));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn proc_and_sys_are_system() {
        assert!(is_system(Path::new("/proc")));
        assert!(is_system(Path::new("/proc/self")));
        if Path::new("/sys/kernel").exists() {
            assert!(is_system(Path::new("/sys")));
        }
        assert!(!is_system(Path::new("/")));
    }

    #[cfg(unix)]
    #[test]
    fn proc_is_another_disk_than_root() {
        // Where /proc is mounted (not in every sandbox).
        let disks = Disks::new();
        let (Ok(root), Ok(proc)) = (
            std::fs::symlink_metadata("/"),
            std::fs::symlink_metadata("/proc"),
        ) else {
            return;
        };
        if cfg!(target_os = "linux") {
            assert!(!disks.same(disks.id(&root), disks.id(&proc), Path::new("/proc")));
        }
    }
}
