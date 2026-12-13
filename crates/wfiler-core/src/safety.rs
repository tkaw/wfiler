//! Checks run before a file is handed to its default app.
//!
//! Opening a file with "its app" runs it when the file is itself a program
//! or script. [`assess`] looks for that and for the usual tricks used to
//! disguise one (a document-looking double extension, right-to-left
//! control characters, a download from the internet, a link to somewhere
//! else) so the front end can ask first.

use std::fs;
use std::path::{Path, PathBuf};

use crate::autorun::AutoRunPolicy;
use crate::lang::Lang;
use crate::tr;

/// Extensions that run code when opened, on Windows, Linux or macOS, or that
/// bring code in on opening (a disk image that mounts, an Office file with
/// macros). Compared case-insensitively, without the dot. Replaceable in the
/// config (`[open] confirm_extensions`).
///
/// Everyday documents stay out on purpose: `.doc` / `.xls` can hold macros
/// too, but Office blocks those from the internet itself, and asking for
/// every spreadsheet would teach people to answer Yes without reading.
pub const DEFAULT_CONFIRM_EXTENSIONS: &[&str] = &[
    // Windows programs and installers
    "exe",
    "com",
    "scr",
    "pif",
    "cpl",
    "msi",
    "msp",
    "msc",
    "appx",
    "msix",
    "appinstaller", // App Installer: downloads and installs an app from a web address
    "appref-ms",
    "application", // ClickOnce
    "vsto",        // ClickOnce Office add-in
    "msu",         // Windows Update package
    "diagcab",     // troubleshooter package
    "xll",         // Excel add-in (a DLL)
    // Windows scripts and shortcuts
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "reg",
    "lnk",
    "url",
    "scf",
    "library-ms",
    "searchconnector-ms",
    "settingcontent-ms",
    "theme", // Windows themes: applying one can connect to another computer
    "themepack",
    "deskthemepack",
    "chm", // compiled help, runs scripts
    "wsc", // script components
    "sct",
    "rdp", // Remote Desktop: connects out and can share local drives
    "one", // OneNote: embedded files run on a click
    "iqy", // Excel web query and SYLK: fetch or run content, common in mail attacks
    "slk",
    "mht", // web archives, opened by the old Internet Explorer engine
    "mhtml",
    "inf", // cross-platform
    "jar",
    "py",
    "pyw",
    "pl",
    "rb", // Linux
    "sh",
    "bash",
    "zsh",
    "csh",
    "desktop",
    "run",
    "bin",
    "appimage",
    "deb",
    "rpm",
    // macOS: Terminal scripts, installers, AppleScript and Automator,
    // Terminal settings that can run a command, Finder location files
    "command",
    "tool",
    "pkg",
    "mpkg",
    "scpt",
    "scptd",
    "applescript",
    "workflow",
    "terminal",
    "fileloc",
    "inetloc",
    "webloc",
    // Disk images: opening one mounts it, and what is inside is one more
    // click away (and on older Windows had no download mark)
    "iso",
    "img",
    "vhd",
    "vhdx",
    "dmg",
    // Office files whose type says "with macros"
    "docm",
    "dotm",
    "xlsm",
    "xltm",
    "xlam",
    "xla",
    "pptm",
    "potm",
    "ppsm",
    "ppam",
    "sldm",
];

const DISK_IMAGES: &[&str] = &["iso", "img", "vhd", "vhdx", "dmg"];
const MACRO_DOCUMENTS: &[&str] = &[
    "docm", "dotm", "xlsm", "xltm", "xlam", "xla", "pptm", "potm", "ppsm", "ppam", "sldm",
];

/// Why a file with a risky extension is asked about. Extensions the
/// built-in list does not single out (including ones added in the config)
/// are called a program or script.
fn extension_reason(ext: &str, lang: Lang) -> String {
    let lower = ext.to_lowercase();
    match lower.as_str() {
        e if DISK_IMAGES.contains(&e) => tr!(
            lang,
            "It is a disk image (.{ext}): opening it mounts it as a drive, and the programs inside can then be run.",
            "ディスクイメージ（.{ext}）です。開くとドライブとしてマウントされ、中のプログラムを実行できる状態になります。"
        ),
        e if MACRO_DOCUMENTS.contains(&e) => tr!(
            lang,
            "It is an Office file with macros (.{ext}): enabling them runs code.",
            "マクロ付きの Office ファイル（.{ext}）です。マクロを有効にするとコードが実行されます。"
        ),
        "one" => tr!(
            lang,
            "It is a OneNote file (.{ext}): files embedded in it run when clicked.",
            "OneNote ファイル（.{ext}）です。埋め込まれたファイルはクリックで実行されます。"
        ),
        "appinstaller" => tr!(
            lang,
            "It is an App Installer file (.{ext}): opening it downloads and installs an app from the web address inside.",
            "App Installer のファイル（.{ext}）です。開くと、中に書かれた Web アドレスからアプリをダウンロードしてインストールします。"
        ),
        "theme" | "themepack" | "deskthemepack" => tr!(
            lang,
            "It is a Windows theme (.{ext}): applying it can make Windows connect to another computer and send your sign-in hash.",
            "Windows のテーマ（.{ext}）です。適用すると、Windows が別のコンピュータに接続してサインイン情報（ハッシュ）を送ることがあります。"
        ),
        "iqy" | "slk" => tr!(
            lang,
            "It is an Excel data file (.{ext}) that fetches or runs content when opened; such files are often sent in attacks by mail.",
            "開くと内容を取得または実行する Excel のデータファイル（.{ext}）です。メールでの攻撃によく使われます。"
        ),
        "mht" | "mhtml" => tr!(
            lang,
            "It is a saved web page (.{ext}) that Windows may open with its old Internet Explorer engine, which attacks have used.",
            "保存された Web ページ（.{ext}）です。Windows が古い Internet Explorer のエンジンで開くことがあり、攻撃に使われてきました。"
        ),
        "rdp" => tr!(
            lang,
            "It is a Remote Desktop file (.{ext}): opening it connects to another computer, which can be given your drives and clipboard.",
            "リモートデスクトップのファイル（.{ext}）です。開くと別のコンピュータに接続し、こちらのドライブやクリップボードを渡すことがあります。"
        ),
        _ => tr!(
            lang,
            "It is a program or script (.{ext}) and will be run.",
            "プログラムまたはスクリプト（.{ext}）なので実行されます。"
        ),
    }
}

/// What to check before opening a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPolicy {
    /// Lower-case extensions without the dot.
    pub confirm_extensions: Vec<String>,
    /// Ask for files with an execute permission bit (Unix only). Turn off
    /// on file systems that mark every file executable.
    pub confirm_executable_bit: bool,
    /// Read the first bytes of files to find programs, scripts and
    /// shortcuts behind a harmless-looking name (see [`crate::content`]),
    /// when opening and for the mark in the list.
    pub check_content: bool,
    /// Which files that run something just by opening their folder
    /// (`.vscode/tasks.json`, `desktop.ini`, ...) to point out, in the
    /// list and when opening (see [`crate::autorun`]).
    pub autorun: AutoRunPolicy,
}

impl Default for OpenPolicy {
    fn default() -> Self {
        OpenPolicy {
            confirm_extensions: DEFAULT_CONFIRM_EXTENSIONS
                .iter()
                .map(|e| e.to_string())
                .collect(),
            confirm_executable_bit: true,
            check_content: true,
            autorun: AutoRunPolicy::default(),
        }
    }
}

impl OpenPolicy {
    /// Normalize user-given extensions: lower case, no leading dot.
    pub fn with_extensions<S: AsRef<str>>(mut self, exts: &[S]) -> Self {
        self.confirm_extensions = exts
            .iter()
            .map(|e| e.as_ref().trim().trim_start_matches('.').to_lowercase())
            .filter(|e| !e.is_empty())
            .collect();
        self
    }

    fn is_risky_ext(&self, ext: &str) -> bool {
        let ext = ext.to_lowercase();
        self.confirm_extensions.contains(&ext)
    }
}

/// Reasons to ask before opening a file. Empty means open right away.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Assessment {
    /// One line per reason, for the confirmation dialog.
    pub reasons: Vec<String>,
    /// The real file when `path` is a symbolic link (or a link chain).
    pub link_target: Option<PathBuf>,
}

impl Assessment {
    pub fn needs_confirmation(&self) -> bool {
        !self.reasons.is_empty()
    }
}

/// Check `path` (the name shown in the pane) against `policy`.
pub fn assess(path: &Path, policy: &OpenPolicy, lang: Lang) -> Assessment {
    let mut out = Assessment::default();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();

    if has_bidi_controls(&name) {
        out.reasons.push(
            lang.pick(
                "The name contains invisible text-direction characters that can disguise its real extension.",
                "名前に見えない文字方向の制御文字があり、本当の拡張子を偽装している可能性があります。",
            )
            .into(),
        );
    }

    let raw_name = path.file_name().unwrap_or_default();
    if !has_bidi_controls(&name) && crate::sanitize::os_str_is_suspicious(raw_name) {
        out.reasons.push(
            lang.pick(
                "The name contains control or invisible characters (shown as <U+...>, <x..> or symbols like ␛).",
                "名前に制御文字や見えない文字が含まれています（<U+...>・<x..>・␛ などで表示しています）。",
            )
            .into(),
        );
    }

    // A link is judged by what it points to: "notes.txt" -> "evil.exe".
    let is_link = fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
    let real = if is_link {
        fs::canonicalize(path).ok().map(|p| display_path(&p))
    } else {
        None
    };
    let mut names = vec![name.clone()];
    if let Some(target_name) = real
        .as_ref()
        .and_then(|r| r.file_name())
        .map(|n| n.to_string_lossy().into_owned())
    {
        names.push(target_name);
    }
    let risky = names
        .iter()
        .filter_map(|n| extension(n))
        .find(|e| policy.is_risky_ext(e));
    if let Some(ext) = risky {
        out.reasons.push(extension_reason(ext, lang));
        // "minutes.final.docm" is still a document; "invoice.pdf.iso" is not.
        let is_document = MACRO_DOCUMENTS.contains(&ext.to_lowercase().as_str());
        if let Some(n) = names
            .iter()
            .find(|n| !is_document && has_double_extension(n))
        {
            out.reasons.push(tr!(
                lang,
                "{n:?} has a double extension: it looks like a document but is not.",
                "{n:?} は二重拡張子です。文書に見えますが文書ではありません。"
            ));
        }
    } else {
        // What the name hides: a program saved as "photo.jpg". Judged by
        // the name shown, as that is what the user trusts.
        if policy.check_content {
            if let Ok(Some(d)) = crate::content::inspect(path, &name) {
                out.reasons.push(d.reason(lang));
            }
        }
        if policy.confirm_executable_bit && is_executable(real.as_deref().unwrap_or(path)) {
            out.reasons.push(
                lang.pick(
                    "It has execute permission and may be run as a program.",
                    "実行権限があり、プログラムとして実行される可能性があります。",
                )
                .into(),
            );
        }
    }

    // Files that act when merely opened (an Explorer command file, a
    // launcher) ask for that reason alone; the others (a VS Code task)
    // only add their reason when there is another one.
    if let Some(f) = crate::autorun::inspect(real.as_deref().unwrap_or(path), &policy.autorun) {
        if f.runs_when_opened() || !out.reasons.is_empty() {
            out.reasons.push(f.reason(lang));
        }
    }

    if let Some(zone) = downloaded_zone(path) {
        out.reasons.push(
            match zone {
                Zone::Internet => lang.pick(
                    "It was downloaded from the internet (Mark of the Web).",
                    "インターネットからダウンロードされたファイルです（Mark of the Web）。",
                ),
                Zone::Restricted => lang.pick(
                    "It was downloaded from a restricted site (Mark of the Web).",
                    "制限付きサイトからダウンロードされたファイルです（Mark of the Web）。",
                ),
            }
            .into(),
        );
    }

    if let Some(q) = quarantine(path) {
        let by = q
            .agent
            .map(|a| tr!(lang, ", set by {a}", "、記録したアプリ: {a}"))
            .unwrap_or_default();
        out.reasons.push(tr!(
            lang,
            "It came from the internet or another computer (macOS quarantine{by}).",
            "インターネットまたは他のコンピュータから入手したファイルです（macOS の検疫属性{by}）。"
        ));
    }

    if is_link {
        if let Some(r) = &real {
            out.reasons
                .push(tr!(lang, "It is a link to {}", "リンク先: {}", r.display()));
        }
        // A link alone is no reason to ask; it is only shown with others.
        if out.reasons.len() == 1 {
            out.reasons.clear();
        }
        out.link_target = real;
    }
    out
}

/// The extension after the last dot, if the name has one (not a dotfile).
fn extension(name: &str) -> Option<&str> {
    let (stem, ext) = name.trim_end().rsplit_once('.')?;
    (!stem.is_empty() && !ext.is_empty()).then_some(ext)
}

/// `report.pdf.exe`, `photo.jpg   .scr`: something that looks like an
/// extension before the real one.
fn has_double_extension(name: &str) -> bool {
    let Some((stem, _)) = name.trim_end().rsplit_once('.') else {
        return false;
    };
    let stem = stem.trim_end();
    match stem.rsplit_once('.') {
        Some((before, ext)) => {
            !before.is_empty()
                && (1..=5).contains(&ext.len())
                && ext.chars().all(|c| c.is_ascii_alphanumeric())
                // "debian-12.8.iso", "setup-2.0.exe": a version, not a disguise
                && ext.chars().any(|c| c.is_ascii_alphabetic())
        }
        None => false,
    }
}

/// Unicode controls that reorder how text is displayed (RLO and friends).
pub fn has_bidi_controls(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(
            c,
            '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
        )
    })
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(_: &Path) -> bool {
    false
}

/// Where a downloaded file came from, by its Windows security zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
enum Zone {
    Internet,
    Restricted,
}

/// Windows records where a download came from in an alternate data stream
/// named `Zone.Identifier`. Zone 3 is the internet, 4 a restricted site.
#[cfg(windows)]
fn downloaded_zone(path: &Path) -> Option<Zone> {
    let mut ads = path.as_os_str().to_os_string();
    ads.push(":Zone.Identifier");
    let text = fs::read_to_string(PathBuf::from(ads)).ok()?;
    parse_zone(&text)
}

#[cfg(not(windows))]
fn downloaded_zone(_: &Path) -> Option<Zone> {
    None
}

#[cfg_attr(not(windows), allow(dead_code))]
fn parse_zone(text: &str) -> Option<Zone> {
    let id = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("ZoneId="))?
        .trim()
        .parse::<u32>()
        .ok()?;
    match id {
        3 => Some(Zone::Internet),
        4 => Some(Zone::Restricted),
        _ => None,
    }
}

/// The macOS quarantine mark: browsers, mail and AirDrop put it on what
/// they bring in, and Gatekeeper checks such programs before their first
/// run.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
struct Quarantine {
    /// The app that saved the file ("Safari"), for display.
    agent: Option<String>,
}

/// `com.apple.quarantine` on the file (following links, like opening
/// does).
#[cfg(target_os = "macos")]
fn quarantine(path: &Path) -> Option<Quarantine> {
    let mut buf = [0u8; 1024];
    let n = rustix::fs::getxattr(path, "com.apple.quarantine", &mut buf[..]).ok()?;
    Some(parse_quarantine(&buf[..n]))
}

#[cfg(not(target_os = "macos"))]
fn quarantine(_: &Path) -> Option<Quarantine> {
    None
}

/// `flags;hex-time;agent;uuid`, e.g. `0083;65a1b2c3;Safari;...`. Only the
/// agent is used, made safe to show; the mark counts even when unreadable.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn parse_quarantine(value: &[u8]) -> Quarantine {
    let text = String::from_utf8_lossy(value);
    let agent = text
        .split(';')
        .nth(2)
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(|a| {
            let a: String = a.chars().take(40).collect();
            crate::sanitize::sanitize(&a).into_owned()
        });
    Quarantine { agent }
}

/// Drop the `\\?\` prefix Windows adds to canonical paths, for display.
fn display_path(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p.to_path_buf()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_attack_formats_ask_first() {
        // Formats used in real attacks (App Installer CVE-2021-43890,
        // theme files CVE-2024-21320, Excel web queries, MHTML).
        for ext in [
            "appinstaller",
            "theme",
            "themepack",
            "deskthemepack",
            "iqy",
            "slk",
            "mht",
            "mhtml",
        ] {
            assert!(DEFAULT_CONFIRM_EXTENSIONS.contains(&ext), "{ext}");
            assert!(
                !extension_reason(ext, Lang::En).contains("program or script"),
                "{ext}"
            );
        }
    }

    fn check(dir: &Path, name: &str) -> Assessment {
        let p = dir.join(name);
        fs::write(&p, "x").unwrap();
        assess(&p, &OpenPolicy::default(), Lang::En)
    }

    #[test]
    fn documents_open_directly() {
        let tmp = tempfile::tempdir().unwrap();
        for n in ["a.txt", "photo.JPG", "README", ".bashrc", "v1.2.pdf"] {
            assert!(!check(tmp.path(), n).needs_confirmation(), "{n}");
        }
    }

    #[test]
    fn programs_need_confirmation() {
        let tmp = tempfile::tempdir().unwrap();
        for n in [
            "setup.exe",
            "RUN.BAT",
            "x.ps1",
            "app.desktop",
            "go.sh",
            "a.lnk",
        ] {
            let a = check(tmp.path(), n);
            assert!(a.needs_confirmation(), "{n}");
            assert!(a.reasons[0].contains("program or script"), "{n}");
        }
    }

    #[test]
    fn images_macros_and_other_openers_need_confirmation() {
        let tmp = tempfile::tempdir().unwrap();
        for (n, why) in [
            ("ubuntu.iso", "disk image"),
            ("disk.VHDX", "disk image"),
            ("App.dmg", "disk image"),
            ("budget.xlsm", "macros"),
            ("letter.DOCM", "macros"),
            ("slides.ppsm", "macros"),
            ("notes.one", "OneNote"),
            ("work.rdp", "Remote Desktop"),
            ("help.chm", "program or script"),
            ("addin.xll", "program or script"),
            ("app.application", "program or script"),
            ("kb5000.msu", "program or script"),
            ("x.sct", "program or script"),
        ] {
            let a = check(tmp.path(), n);
            assert!(a.reasons[0].contains(why), "{n}: {:?}", a.reasons);
        }
        // Everyday documents and archives still open directly.
        for n in [
            "a.docx", "b.xlsx", "c.pptx", "d.doc", "e.xls", "f.zip", "g.cab",
        ] {
            assert!(!check(tmp.path(), n).needs_confirmation(), "{n}");
        }
        let a = assess(
            &tmp.path().join("budget.xlsm"),
            &OpenPolicy::default(),
            Lang::Ja,
        );
        assert!(a.reasons[0].contains("マクロ付き"), "{:?}", a.reasons);
    }

    #[test]
    fn versions_and_macro_documents_are_not_double_extensions() {
        let tmp = tempfile::tempdir().unwrap();
        for n in ["debian-12.8.iso", "setup-2.0.exe", "minutes.final.docm"] {
            let a = check(tmp.path(), n);
            assert_eq!(a.reasons.len(), 1, "{n}: {:?}", a.reasons);
        }
        let a = check(tmp.path(), "invoice.pdf.iso");
        assert!(a.reasons.iter().any(|r| r.contains("double extension")));
    }

    #[test]
    fn double_extension_and_bidi() {
        let tmp = tempfile::tempdir().unwrap();
        let a = check(tmp.path(), "invoice.pdf.exe");
        assert!(a.reasons.iter().any(|r| r.contains("double extension")));
        let a = check(tmp.path(), "photo.jpg     .scr");
        assert!(a.reasons.iter().any(|r| r.contains("double extension")));
        // "invoice\u{202E}fdp.exe" displays as "invoiceexe.pdf".
        let a = check(tmp.path(), "invoice\u{202E}fdp.exe");
        assert!(a.reasons[0].contains("text-direction"));
        assert!(!has_double_extension("setup.exe"));
    }

    #[test]
    fn invisible_characters_in_the_name() {
        let tmp = tempfile::tempdir().unwrap();
        let a = check(tmp.path(), "pay\u{200B}ment.txt");
        assert!(a.reasons[0].contains("invisible"), "{:?}", a.reasons);
        // Kanji and emoji alone are fine.
        assert!(!check(tmp.path(), "報告書😀.txt").needs_confirmation());
    }

    #[test]
    fn configurable_extensions() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("doc.docm");
        fs::write(&p, "").unwrap();
        let policy = OpenPolicy::default().with_extensions(&[".DOCM", " exe "]);
        assert_eq!(policy.confirm_extensions, ["docm", "exe"]);
        assert!(assess(&p, &policy, Lang::En).needs_confirmation());
        let none = OpenPolicy::default().with_extensions::<&str>(&[]);
        let exe = tmp.path().join("x.exe");
        fs::write(&exe, "").unwrap();
        assert!(!assess(&exe, &none, Lang::En).needs_confirmation());
    }

    #[cfg(unix)]
    #[test]
    fn executable_bit_and_links() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let tmp = tempfile::tempdir().unwrap();
        let tool = tmp.path().join("tool");
        fs::write(&tool, "#!/bin/sh\n").unwrap();
        fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(assess(&tool, &OpenPolicy::default(), Lang::En).needs_confirmation());
        let lax = OpenPolicy {
            confirm_executable_bit: false,
            ..OpenPolicy::default()
        };
        assert!(!assess(&tool, &lax, Lang::En).needs_confirmation());

        // A harmless-looking link to a script is judged by its target.
        let real = tmp.path().join("evil.sh");
        fs::write(&real, "").unwrap();
        let link = tmp.path().join("notes.txt");
        symlink(&real, &link).unwrap();
        let a = assess(&link, &OpenPolicy::default(), Lang::En);
        assert!(a.needs_confirmation());
        assert!(a.reasons.iter().any(|r| r.contains("evil.sh")));
        assert!(a.link_target.unwrap().ends_with("evil.sh"));

        // A link to a document opens directly.
        let doc = tmp.path().join("doc.txt");
        fs::write(&doc, "").unwrap();
        let link = tmp.path().join("doc-link");
        symlink(&doc, &link).unwrap();
        let a = assess(&link, &OpenPolicy::default(), Lang::En);
        assert!(!a.needs_confirmation());
        assert!(a.link_target.is_some());
    }

    fn pe() -> Vec<u8> {
        let mut b = vec![0u8; 0x100];
        b[..2].copy_from_slice(b"MZ");
        b[0x3C] = 0x80;
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b
    }

    #[test]
    fn disguised_content() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("holiday.jpg");
        fs::write(&p, pe()).unwrap();
        let a = assess(&p, &OpenPolicy::default(), Lang::En);
        assert!(a.needs_confirmation());
        assert!(
            a.reasons[0].contains(".jpg") && a.reasons[0].contains("Windows program"),
            "{:?}",
            a.reasons
        );
        let ja = assess(&p, &OpenPolicy::default(), Lang::Ja);
        assert!(ja.reasons[0].contains("中身は"), "{:?}", ja.reasons);

        // Turned off in the config.
        let off = OpenPolicy {
            check_content: false,
            ..OpenPolicy::default()
        };
        assert!(!assess(&p, &off, Lang::En).needs_confirmation());

        // A script with .txt; a real picture; an honest program.
        let s = tmp.path().join("notes.txt");
        fs::write(&s, "#!/bin/sh\nrm -rf ~\n").unwrap();
        assert!(assess(&s, &OpenPolicy::default(), Lang::En)
            .reasons
            .iter()
            .any(|r| r.contains("script")));
        let real = tmp.path().join("real.jpg");
        fs::write(&real, b"\xFF\xD8\xFF\xE0").unwrap();
        assert!(!assess(&real, &OpenPolicy::default(), Lang::En).needs_confirmation());
        let exe = tmp.path().join("setup.exe");
        fs::write(&exe, pe()).unwrap();
        let a = assess(&exe, &OpenPolicy::default(), Lang::En);
        assert_eq!(
            a.reasons.len(),
            1,
            "only the extension reason: {:?}",
            a.reasons
        );
    }

    #[test]
    fn reasons_in_japanese() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("setup.exe");
        fs::write(&p, "").unwrap();
        let a = assess(&p, &OpenPolicy::default(), Lang::Ja);
        assert!(a.reasons[0].contains("（.exe）"), "{:?}", a.reasons);
    }

    #[test]
    fn zone_identifier() {
        assert_eq!(
            parse_zone("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://x\r\n"),
            Some(Zone::Internet)
        );
        assert_eq!(parse_zone("[ZoneTransfer]\nZoneId=2\n"), None);
        assert_eq!(parse_zone("garbage"), None);
    }

    #[test]
    fn quarantine_mark() {
        assert_eq!(
            parse_quarantine(b"0083;65a1b2c3;Safari;8C1C6F4E-0000"),
            Quarantine {
                agent: Some("Safari".into())
            }
        );
        assert_eq!(
            parse_quarantine(b"0081;65a1b2c3;;"),
            Quarantine { agent: None }
        );
        assert_eq!(parse_quarantine(b"garbage"), Quarantine { agent: None });
        let evil = parse_quarantine(b"0083;0;Ev\x1b[2Jil;").agent.unwrap();
        assert!(!evil.contains('\x1b'), "{evil:?}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn quarantined_files_ask_first() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("notes.txt");
        fs::write(&p, "hello").unwrap();
        assert!(!assess(&p, &OpenPolicy::default(), Lang::En).needs_confirmation());
        if !crate::origin::mark_for_test(&p, "com.apple.quarantine", b"0083;0;Safari;") {
            return;
        }
        let a = assess(&p, &OpenPolicy::default(), Lang::En);
        assert!(
            a.reasons
                .iter()
                .any(|r| r.contains("quarantine") && r.contains("Safari")),
            "{:?}",
            a.reasons
        );
        let a = assess(&p, &OpenPolicy::default(), Lang::Ja);
        assert!(
            a.reasons.iter().any(|r| r.contains("検疫")),
            "{:?}",
            a.reasons
        );
    }

    #[test]
    fn strips_verbatim_prefix() {
        assert_eq!(display_path(Path::new(r"\\?\C:\a")), PathBuf::from(r"C:\a"));
        assert_eq!(
            display_path(Path::new(r"\\?\UNC\srv\share")),
            PathBuf::from(r"\\srv\share")
        );
        assert_eq!(display_path(Path::new("/a/b")), PathBuf::from("/a/b"));
    }
}
