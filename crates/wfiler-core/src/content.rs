//! Telling what a file really is from its first bytes.
//!
//! A program renamed `photo.jpg` or `report.pdf`, or saved with no
//! extension at all, looks harmless in a file list. Programs, scripts,
//! shortcuts and installers start with a fixed signature ("magic number"),
//! so a few hundred bytes are enough to see through the name. [`inspect`]
//! reads them and reports a [`Disguise`] when the content can run code but
//! the name says it is a picture, a document, media or plain text.
//!
//! To stay quick and quiet it reads at most [`HEAD_LEN`] bytes, only of
//! regular files (never a FIFO or a device, which could block), and skips
//! cloud files that are not on this computer (OneDrive "online-only" files
//! on Windows, iCloud Drive and other File Provider "dataless" files on
//! macOS) so that looking never downloads anything. [`crate::scan::Scanner`] does the reading on a
//! background thread, so a slow network drive never stalls the screen.
//!
//! Only names that promise something harmless are judged. A `.dll` or a
//! `.dat` with a program inside is ordinary; so is an extensionless program
//! or `#!` script on Linux (the execute-permission check covers those).

use std::fs;
use std::io::{self, Read};
use std::path::Path;

use crate::lang::Lang;
use crate::tr;

/// How many bytes are read from the start of a file. One disk block or
/// network round trip, and enough to find a PE header or an HTA tag.
pub const HEAD_LEN: usize = 512;

/// Content that runs code when opened (or once renamed back).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Executable {
    /// `MZ` ... `PE\0\0`: `.exe`, `.dll`, `.scr` and other Windows programs.
    WindowsProgram,
    /// `\x7fELF`: a Linux program or library.
    LinuxProgram,
    /// Mach-O, thin or universal: a macOS program.
    MacProgram,
    /// `#!/...`: a script run by the interpreter it names.
    Script,
    /// A Windows shortcut (`.lnk`), which can run any command.
    WindowsShortcut,
    /// An OLE compound file: a Windows installer (`.msi`) or an old Office
    /// document (`.doc`, `.xls`), which can carry macros.
    OleCompound,
    /// An HTML application (`.hta`), run with full rights by `mshta`.
    HtmlApplication,
}

impl Executable {
    /// What the content is, for a sentence.
    pub fn describe(self, lang: Lang) -> &'static str {
        match self {
            Executable::WindowsProgram => lang.pick(
                "a Windows program (.exe / .dll)",
                "Windows のプログラム（.exe / .dll）",
            ),
            Executable::LinuxProgram => lang.pick("a Linux program", "Linux のプログラム"),
            Executable::MacProgram => lang.pick("a macOS program", "macOS のプログラム"),
            Executable::Script => {
                lang.pick("a script (it starts with #!)", "スクリプト（#! で始まる）")
            }
            Executable::WindowsShortcut => lang.pick(
                "a Windows shortcut (.lnk), which can run any command",
                "Windows のショートカット（.lnk、任意のコマンドを実行できる）",
            ),
            Executable::OleCompound => lang.pick(
                "a Windows installer (.msi) or an old-style Office file that can hold macros",
                "Windows のインストーラ（.msi）またはマクロを含みうる旧形式の Office ファイル",
            ),
            Executable::HtmlApplication => lang.pick(
                "an HTML application (.hta), which runs with full rights",
                "HTML アプリケーション（.hta、全権限で実行される）",
            ),
        }
    }

    /// Extensions from the harmless-looking list that are nonetheless
    /// right for this content (an old `.doc` is an OLE file, an encrypted
    /// `.docx` too; an HTA saved as `.html` just opens in a browser).
    fn fits(self, ext: &str) -> bool {
        match self {
            Executable::OleCompound => matches!(
                ext,
                "doc" | "dot" | "xls" | "xlt" | "ppt" | "pot" | "pps" | "docx" | "xlsx" | "pptx"
            ),
            Executable::HtmlApplication => matches!(ext, "html" | "htm"),
            _ => false,
        }
    }

    /// Whether a file without an extension is normal for this content:
    /// programs and scripts on Linux and macOS have none.
    fn native_without_extension(self) -> bool {
        matches!(
            self,
            Executable::LinuxProgram | Executable::MacProgram | Executable::Script
        )
    }
}

/// Extensions that promise a picture, a document, media, text or an
/// archive: something that only opens in a viewer.
const HARMLESS_LOOKING: &[&str] = &[
    // pictures
    "jpg", "jpeg", "jpe", "jfif", "png", "gif", "bmp", "webp", "tif", "tiff", "ico", "svg", "heic",
    "heif", "avif", "psd", // documents
    "pdf", "txt", "text", "md", "rst", "log", "csv", "tsv", "json", "xml", "yaml", "yml", "toml",
    "ini", "cfg", "conf", "rtf", "doc", "docx", "dot", "xls", "xlsx", "xlt", "ppt", "pptx", "pot",
    "pps", "odt", "ods", "odp", "epub", "html", "htm", // audio and video
    "mp3", "m4a", "wav", "flac", "ogg", "oga", "opus", "aac", "wma", "mp4", "m4v", "mkv", "mov",
    "avi", "wmv", "webm", "mpg", "mpeg", "ogv", "3gp", // archives
    "zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "xz", "zst",
];

/// Identify executable content from the first bytes of a file.
pub fn identify(head: &[u8]) -> Option<Executable> {
    if is_pe(head) {
        return Some(Executable::WindowsProgram);
    }
    if head.starts_with(b"\x7fELF") {
        return Some(Executable::LinuxProgram);
    }
    if is_mach_o(head) {
        return Some(Executable::MacProgram);
    }
    if is_shebang(head) {
        return Some(Executable::Script);
    }
    const LNK: [u8; 20] = [
        0x4C, 0, 0, 0, 0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46,
    ];
    if head.starts_with(&LNK) {
        return Some(Executable::WindowsShortcut);
    }
    if head.starts_with(&[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1]) {
        return Some(Executable::OleCompound);
    }
    if contains_ignore_case(head, b"<hta:application") {
        return Some(Executable::HtmlApplication);
    }
    None
}

/// `MZ`, and the `PE\0\0` signature where the DOS header points (or, when
/// that lies beyond what was read, a plausible pointer). A text file that
/// merely starts with "MZ" does not pass.
fn is_pe(head: &[u8]) -> bool {
    if !head.starts_with(b"MZ") || head.len() < 0x40 {
        return false;
    }
    let lfanew = u32::from_le_bytes([head[0x3C], head[0x3D], head[0x3E], head[0x3F]]) as usize;
    match head.get(lfanew..lfanew + 4) {
        Some(sig) => sig == b"PE\0\0",
        None => (0x40..0x10000).contains(&lfanew) && lfanew + 4 > head.len(),
    }
}

fn is_mach_o(head: &[u8]) -> bool {
    let Some(magic) = head.get(..4) else {
        return false;
    };
    match magic {
        [0xFE, 0xED, 0xFA, 0xCE | 0xCF] | [0xCE | 0xCF, 0xFA, 0xED, 0xFE] => true,
        // Universal binaries share CAFEBABE with Java classes; a class file
        // has its version (45 or more) where these have a small arch count.
        [0xCA, 0xFE, 0xBA, 0xBE] => head
            .get(4..8)
            .map(|n| u32::from_be_bytes([n[0], n[1], n[2], n[3]]))
            .is_some_and(|n| (1..=20).contains(&n)),
        _ => false,
    }
}

/// `#!/bin/sh`, `#! /usr/bin/env python3`, after an optional UTF-8 BOM.
fn is_shebang(head: &[u8]) -> bool {
    let head = head.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(head);
    let Some(rest) = head.strip_prefix(b"#!") else {
        return false;
    };
    let rest = rest.strip_prefix(b" ").unwrap_or(rest);
    rest.starts_with(b"/")
}

fn contains_ignore_case(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len())
        .any(|w| w.eq_ignore_ascii_case(needle))
}

/// Executable content behind a name that does not say so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Disguise {
    pub content: Executable,
    /// The (lower-case) extension of the name, `None` when it has none.
    pub extension: Option<String>,
}

impl Disguise {
    /// One line for the confirmation dialog.
    pub fn reason(&self, lang: Lang) -> String {
        let what = self.content.describe(lang);
        match &self.extension {
            Some(ext) => tr!(
                lang,
                "The name ends in .{ext}, but the content is {what}.",
                "名前は .{ext} ですが、中身は{what}です。"
            ),
            None => tr!(
                lang,
                "The name has no extension, but the content is {what}.",
                "名前に拡張子がありませんが、中身は{what}です。"
            ),
        }
    }
}

/// Judge `content` against the file `name` (the name the user sees).
pub fn judge(name: &str, content: Executable) -> Option<Disguise> {
    match extension(name) {
        Some(ext) => {
            let ext = ext.to_ascii_lowercase();
            (HARMLESS_LOOKING.contains(&ext.as_str()) && !content.fits(&ext)).then_some(Disguise {
                content,
                extension: Some(ext),
            })
        }
        None if name.starts_with('.') => None,
        None => (!content.native_without_extension()).then_some(Disguise {
            content,
            extension: None,
        }),
    }
}

/// The extension after the last dot, if the name has one (not a dotfile).
fn extension(name: &str) -> Option<&str> {
    let (stem, ext) = name.trim_end().rsplit_once('.')?;
    (!stem.is_empty() && !ext.is_empty()).then_some(ext)
}

/// Read the start of `path` and judge it against `name`. `Ok(None)` when
/// the content is harmless, fits the name, or was not read (not a regular
/// file, empty, a cloud placeholder).
pub fn inspect(path: &Path, name: &str) -> io::Result<Option<Disguise>> {
    // Nothing to judge when the name cannot promise anything.
    if let Some(ext) = extension(name) {
        if !HARMLESS_LOOKING.contains(&ext.to_ascii_lowercase().as_str()) {
            return Ok(None);
        }
    }
    let head = read_head(path)?;
    Ok(identify(&head).and_then(|c| judge(name, c)))
}

/// Up to [`HEAD_LEN`] bytes from the start of a regular file. Empty for
/// anything else, and for files that are not on this computer.
pub fn read_head(path: &Path) -> io::Result<Vec<u8>> {
    read_start(path, HEAD_LEN)
}

/// Up to `len` bytes from the start of a regular file, with the same
/// care as [`read_head`] (no FIFOs or devices, no cloud downloads).
pub fn read_start(path: &Path, len: usize) -> io::Result<Vec<u8>> {
    let meta = fs::metadata(path)?;
    if !meta.is_file() || meta.len() == 0 || is_cloud_placeholder(&meta) {
        return Ok(Vec::new());
    }
    let file = open_no_block(path)?;
    // The file may have been swapped for a FIFO since the check above.
    if !file.metadata()?.is_file() {
        return Ok(Vec::new());
    }
    let mut head = Vec::with_capacity(len.min(HEAD_LEN));
    file.take(len as u64).read_to_end(&mut head)?;
    Ok(head)
}

#[cfg(unix)]
pub(crate) fn open_no_block(path: &Path) -> io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    // The value differs between Linux (0o4000) and macOS (0x4).
    let nonblock = rustix::fs::OFlags::NONBLOCK.bits() as i32;
    fs::OpenOptions::new()
        .read(true)
        .custom_flags(nonblock)
        .open(path)
}

#[cfg(not(unix))]
pub(crate) fn open_no_block(path: &Path) -> io::Result<fs::File> {
    fs::File::open(path)
}

/// Cloud files whose content is not on this computer: reading them would
/// download them. On Windows the OneDrive (Cloud Files) "online-only"
/// attributes; on macOS the `SF_DATALESS` flag that iCloud Drive and
/// other File Provider apps (Dropbox, OneDrive, Google Drive) set on files
/// and folders kept only in the cloud. Asking does not download: the
/// attributes come with the listing (`stat`).
#[cfg(windows)]
pub(crate) fn is_cloud_placeholder(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x40_0000;
    meta.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

#[cfg(target_os = "macos")]
pub(crate) fn is_cloud_placeholder(meta: &fs::Metadata) -> bool {
    use std::os::macos::fs::MetadataExt;
    is_dataless(meta.st_flags())
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn is_cloud_placeholder(_: &fs::Metadata) -> bool {
    false
}

/// `SF_DATALESS` from `<sys/stat.h>`: the content (or a folder's
/// entries) is not on this computer. CI checks the value on macOS.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const SF_DATALESS: u32 = 0x4000_0000;

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn is_dataless(st_flags: u32) -> bool {
    st_flags & SF_DATALESS != 0
}

/// Make reads on the calling thread fail instead of downloading cloud
/// files, for the threads that only look (content checks, preview,
/// grep). [`is_cloud_placeholder`] already keeps them from opening such
/// files; this also covers a file that the system moves to the cloud
/// between that check and the read. Only this thread is affected:
/// copying and opening a file still download it as usual.
///
/// On macOS this is the thread's "materialize dataless files" I/O policy
/// (`setiopolicy_np(3)`); elsewhere it does nothing (Windows has no
/// per-thread switch, and Linux has no such files). Returns whether the
/// policy is now in place.
#[cfg(target_os = "macos")]
pub fn never_download_on_this_thread() -> bool {
    // <sys/resource.h>; CI checks the values on macOS.
    const IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES: i32 = 3;
    const IOPOL_SCOPE_THREAD: i32 = 1;
    const IOPOL_MATERIALIZE_DATALESS_FILES_OFF: i32 = 1;
    extern "C" {
        fn setiopolicy_np(iotype: i32, scope: i32, policy: i32) -> i32;
    }
    // SAFETY: plain integer arguments; it only changes this thread's
    // I/O policy.
    unsafe {
        setiopolicy_np(
            IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES,
            IOPOL_SCOPE_THREAD,
            IOPOL_MATERIALIZE_DATALESS_FILES_OFF,
        ) == 0
    }
}

#[cfg(not(target_os = "macos"))]
pub fn never_download_on_this_thread() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dataless_flag() {
        assert!(is_dataless(SF_DATALESS));
        // UF_HIDDEN and SF_RESTRICTED alone are not "in the cloud".
        assert!(!is_dataless(0x8000 | 0x8_0000));
        assert!(!is_dataless(0));
    }

    #[test]
    fn local_files_are_not_cloud_placeholders() {
        let tmp = tempfile::tempdir().unwrap();
        let f = tmp.path().join("a.txt");
        fs::write(&f, b"hello").unwrap();
        assert!(!is_cloud_placeholder(&fs::metadata(&f).unwrap()));
        assert!(!is_cloud_placeholder(&fs::metadata(tmp.path()).unwrap()));
    }

    #[test]
    fn reading_works_with_downloads_off() {
        // A thread of its own: the policy stays with it.
        let tmp = tempfile::tempdir().unwrap();
        let f = tmp.path().join("a.txt");
        fs::write(&f, b"hello").unwrap();
        let read = std::thread::spawn(move || {
            assert!(never_download_on_this_thread());
            read_head(&f).unwrap()
        })
        .join()
        .unwrap();
        assert_eq!(read, b"hello");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn downloads_off_is_per_thread() {
        extern "C" {
            fn getiopolicy_np(iotype: i32, scope: i32) -> i32;
        }
        const TYPE: i32 = 3;
        const THREAD: i32 = 1;
        // SAFETY: plain integer arguments.
        let get = || unsafe { getiopolicy_np(TYPE, THREAD) };
        let (before, after) = std::thread::spawn(move || {
            let before = get();
            assert!(never_download_on_this_thread());
            (before, get())
        })
        .join()
        .unwrap();
        assert_eq!(after, 1, "the thread's policy is OFF");
        // Other threads (copying, opening) keep the usual policy.
        assert_eq!(std::thread::spawn(get).join().unwrap(), before);
        assert_eq!(get(), before);
    }

    fn pe() -> Vec<u8> {
        let mut b = vec![0u8; 0x100];
        b[..2].copy_from_slice(b"MZ");
        b[0x3C] = 0x80;
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b
    }

    const LNK: [u8; 20] = [
        0x4C, 0, 0, 0, 0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46,
    ];
    const OLE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

    #[test]
    fn identifies_executables() {
        assert_eq!(identify(&pe()), Some(Executable::WindowsProgram));
        assert_eq!(
            identify(b"\x7fELF\x02\x01\x01"),
            Some(Executable::LinuxProgram)
        );
        assert_eq!(
            identify(&[0xCF, 0xFA, 0xED, 0xFE, 7, 0, 0, 1]),
            Some(Executable::MacProgram)
        );
        assert_eq!(
            identify(&[0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 2]),
            Some(Executable::MacProgram)
        );
        assert_eq!(identify(b"#!/bin/sh\necho"), Some(Executable::Script));
        assert_eq!(
            identify(b"\xEF\xBB\xBF#! /usr/bin/env python3\n"),
            Some(Executable::Script)
        );
        assert_eq!(identify(&LNK), Some(Executable::WindowsShortcut));
        assert_eq!(identify(&OLE), Some(Executable::OleCompound));
        assert_eq!(
            identify(b"<html><head><HTA:APPLICATION ID=x>"),
            Some(Executable::HtmlApplication)
        );
    }

    #[test]
    fn ordinary_content_is_not_executable() {
        for head in [
            &b"\xFF\xD8\xFF\xE0\0\x10JFIF"[..],
            b"\x89PNG\r\n\x1a\n",
            b"%PDF-1.7",
            b"PK\x03\x04",
            b"hello world",
            b"MZ is a nice prefix for a text file, but no header follows here.",
            b"#!not a path",
            b"# Heading\n#!/bin/sh in markdown",
            // A Java class file (version 52), not a universal binary.
            &[0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 52],
            b"",
        ] {
            assert_eq!(identify(head), None, "{head:?}");
        }
    }

    #[test]
    fn pe_header_beyond_the_read_part() {
        let mut b = vec![0u8; 0x40];
        b[..2].copy_from_slice(b"MZ");
        b[0x3C..0x40].copy_from_slice(&0x400u32.to_le_bytes());
        assert_eq!(identify(&b), Some(Executable::WindowsProgram));
        // A pointer that is inside the head but has no signature.
        let mut b = pe();
        b[0x80] = b'X';
        assert_eq!(identify(&b), None);
    }

    #[test]
    fn judges_against_the_name() {
        use Executable::*;
        let d = judge("holiday.JPG", WindowsProgram).unwrap();
        assert_eq!(d.extension.as_deref(), Some("jpg"));
        assert!(judge("invoice.pdf", LinuxProgram).is_some());
        assert!(judge("notes.txt", Script).is_some());
        assert!(judge("readme.md", WindowsShortcut).is_some());
        assert!(judge("photo.png", OleCompound).is_some());
        // The right or an unknown extension is fine.
        assert!(judge("setup.exe", WindowsProgram).is_none());
        assert!(judge("lib.dll", WindowsProgram).is_none());
        assert!(judge("game.dat", WindowsProgram).is_none());
        assert!(judge("run.sh", Script).is_none());
        assert!(judge("old.doc", OleCompound).is_none());
        assert!(judge("secret.xlsx", OleCompound).is_none());
        assert!(judge("page.html", HtmlApplication).is_none());
        // No extension: normal for Linux programs and scripts only.
        assert!(judge("ls", LinuxProgram).is_none());
        assert!(judge("deploy", Script).is_none());
        assert!(judge(".profile", Script).is_none());
        assert!(judge("invoice", WindowsProgram).is_some());
        assert!(judge("document", WindowsShortcut).is_some());
    }

    #[test]
    fn reasons_in_both_languages() {
        let d = judge("cat.jpg", Executable::WindowsProgram).unwrap();
        assert!(d.reason(Lang::En).contains(".jpg"));
        assert!(d.reason(Lang::En).contains("Windows program"));
        assert!(d.reason(Lang::Ja).contains("名前は .jpg"));
        let d = judge("invoice", Executable::WindowsProgram).unwrap();
        assert!(d.reason(Lang::En).contains("no extension"));
        assert!(d.reason(Lang::Ja).contains("拡張子がありません"));
    }

    #[test]
    fn inspects_files() {
        let tmp = tempfile::tempdir().unwrap();
        let fake = tmp.path().join("cat.jpg");
        fs::write(&fake, pe()).unwrap();
        let d = inspect(&fake, "cat.jpg").unwrap().unwrap();
        assert_eq!(d.content, Executable::WindowsProgram);

        let real = tmp.path().join("real.jpg");
        fs::write(&real, b"\xFF\xD8\xFF\xE0\0\x10JFIF").unwrap();
        assert_eq!(inspect(&real, "real.jpg").unwrap(), None);

        let empty = tmp.path().join("empty.txt");
        fs::write(&empty, b"").unwrap();
        assert_eq!(inspect(&empty, "empty.txt").unwrap(), None);

        // Directories are not read.
        assert_eq!(inspect(tmp.path(), "dir.txt").unwrap(), None);

        // Only HEAD_LEN bytes are read, however big the file.
        let big = tmp.path().join("big.txt");
        fs::write(&big, vec![b'a'; 100_000]).unwrap();
        assert_eq!(read_head(&big).unwrap().len(), HEAD_LEN);
    }

    #[cfg(unix)]
    #[test]
    fn fifos_are_not_read() {
        let tmp = tempfile::tempdir().unwrap();
        let fifo = tmp.path().join("pipe.txt");
        let status = std::process::Command::new("mkfifo").arg(&fifo).status();
        if !status.is_ok_and(|s| s.success()) {
            return; // no mkfifo here
        }
        // Would block forever if it were opened for reading.
        assert_eq!(inspect(&fifo, "pipe.txt").unwrap(), None);
        // The open itself must not wait either: a file can be swapped for
        // a pipe after the check above. Left behind on a timeout.
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(open_no_block(&fifo).is_ok());
        });
        let opened = rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("opening a pipe blocked");
        assert!(opened);
    }
}
