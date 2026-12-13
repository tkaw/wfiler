//! The properties of one file or folder: size, times, permissions or
//! attributes, and what wfiler's safety checks say about it.
//!
//! [`Properties::inspect`] gathers everything once, when the screen is
//! opened; the front end only draws the lines and scrolls them. Like the
//! rest of wfiler it only looks:
//!
//! - links are not followed: the link itself is described, and its target
//!   is shown as text (what the link says, not what it resolves to);
//! - files kept only in the cloud (OneDrive, iCloud) are never read, so
//!   showing their properties does not download them;
//! - names, link targets, owner names and download addresses are made safe
//!   to show ([`crate::sanitize`]).

use std::fs;
use std::path::Path;
use std::time::SystemTime;

use jiff::tz::TimeZone;
use jiff::Timestamp;

use crate::action::Action;
use crate::columns::human_size;
use crate::keymap::{Key, KeyChord, Keymap};
use crate::lang::Lang;
use crate::safety::OpenPolicy;
use crate::sanitize;
use crate::tr;

/// One line of the properties screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PropLine {
    /// A section title ("General", "Safety").
    Heading(String),
    /// `label: value`. `warn` marks something to look at twice.
    Row {
        label: String,
        value: String,
        warn: bool,
    },
    Blank,
}

/// What the front end should do after a key on the properties screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropertiesOutcome {
    Continue,
    Close,
}

/// An open properties screen: the lines and the scroll position.
#[derive(Debug, Clone)]
pub struct Properties {
    /// The name shown in the title, made safe to show.
    title: String,
    lines: Vec<PropLine>,
    offset: usize,
    /// Visible rows and total rows (after the front end wraps long
    /// values), as last reported by the front end.
    height: usize,
    total: usize,
}

impl Properties {
    /// Gather the properties of `path` (not following it if it is a
    /// link). `policy` and `mark_ai_files` are the user's safety settings,
    /// so the screen says what opening the file would say.
    pub fn inspect(path: &Path, policy: &OpenPolicy, mark_ai_files: bool, lang: Lang) -> Self {
        Self::inspect_in(path, policy, mark_ai_files, lang, &TimeZone::system())
    }

    fn inspect_in(
        path: &Path,
        policy: &OpenPolicy,
        mark_ai_files: bool,
        lang: Lang,
        tz: &TimeZone,
    ) -> Self {
        let title = match path.file_name() {
            Some(n) => sanitize::os_str(n),
            None => sanitize::path(path),
        };
        let mut b = Builder::new(lang);
        match fs::symlink_metadata(path) {
            Ok(meta) => {
                general(&mut b, path, &meta, lang);
                b.blank();
                times(&mut b, &meta, lang, tz);
                b.blank();
                attributes(&mut b, path, &meta, lang);
                b.blank();
                safety(&mut b, path, &meta, policy, mark_ai_files, lang);
            }
            Err(e) => {
                b.heading(lang.pick("General", "基本"));
                b.row(lang.pick("Name", "名前"), title.clone());
                b.warn(
                    lang.pick("Error", "エラー"),
                    tr!(lang, "Cannot read: {e}", "読み取れません: {e}"),
                );
            }
        }
        let total = b.lines.len();
        Properties {
            title,
            lines: b.lines,
            offset: 0,
            height: 1,
            total,
        }
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn lines(&self) -> &[PropLine] {
        &self.lines
    }

    /// Index of the first visible row (counted after wrapping).
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// Tell the view how many rows it has and how many rows the lines
    /// take once wrapped; keeps the offset in range.
    pub fn set_view(&mut self, height: usize, total: usize) {
        self.height = height.max(1);
        self.total = total;
        self.offset = self.offset.min(self.max_offset());
    }

    fn max_offset(&self) -> usize {
        self.total.saturating_sub(self.height)
    }

    pub fn scroll_by(&mut self, delta: isize) {
        let target = self.offset as isize + delta;
        self.offset = target.clamp(0, self.max_offset() as isize) as usize;
    }

    /// Handle a key. The user's bindings for movement work here, and the
    /// properties, help, quit and cancel keys close the screen; common
    /// scrolling keys work regardless.
    pub fn handle_key(&mut self, chord: KeyChord, keymap: &Keymap) -> PropertiesOutcome {
        let page = self.height.saturating_sub(1).max(1) as isize;
        if let Some(action) = keymap.get(&chord) {
            match action {
                Action::CursorUp => return self.scrolled(-1),
                Action::CursorDown => return self.scrolled(1),
                Action::PageUp => return self.scrolled(-page),
                Action::PageDown => return self.scrolled(page),
                Action::CursorTop => return self.scrolled(isize::MIN / 2),
                Action::CursorBottom => return self.scrolled(isize::MAX / 2),
                Action::Properties | Action::Help | Action::Quit | Action::CancelJob => {
                    return PropertiesOutcome::Close
                }
                _ => {}
            }
        }
        if chord.ctrl || chord.alt {
            return PropertiesOutcome::Continue;
        }
        match chord.key {
            Key::Up | Key::Char('k') => self.scroll_by(-1),
            Key::Down | Key::Char('j') => self.scroll_by(1),
            Key::PageUp | Key::Char('b') => self.scroll_by(-page),
            Key::PageDown | Key::Char(' ') => self.scroll_by(page),
            Key::Home | Key::Char('g') => self.offset = 0,
            Key::End | Key::Char('G') => self.offset = self.max_offset(),
            Key::Esc | Key::Enter | Key::Char('q' | 'i') => return PropertiesOutcome::Close,
            _ => {}
        }
        PropertiesOutcome::Continue
    }

    fn scrolled(&mut self, delta: isize) -> PropertiesOutcome {
        self.scroll_by(delta);
        PropertiesOutcome::Continue
    }
}

struct Builder {
    lines: Vec<PropLine>,
    lang: Lang,
}

impl Builder {
    fn new(lang: Lang) -> Self {
        Builder {
            lines: Vec::new(),
            lang,
        }
    }

    fn heading(&mut self, t: &str) {
        self.lines.push(PropLine::Heading(t.to_string()));
    }

    fn blank(&mut self) {
        self.lines.push(PropLine::Blank);
    }

    fn push(&mut self, label: &str, value: String, warn: bool) {
        self.lines.push(PropLine::Row {
            label: label.to_string(),
            value,
            warn,
        });
    }

    fn row(&mut self, label: &str, value: String) {
        self.push(label, value, false);
    }

    fn warn(&mut self, label: &str, value: String) {
        self.push(label, value, true);
    }

    fn yes_no(&self, b: bool) -> String {
        if b {
            self.lang.pick("yes", "はい").into()
        } else {
            self.lang.pick("no", "いいえ").into()
        }
    }
}

fn general(b: &mut Builder, path: &Path, meta: &fs::Metadata, lang: Lang) {
    b.heading(lang.pick("General", "基本"));
    let name = path
        .file_name()
        .map(sanitize::os_str)
        .unwrap_or_else(|| sanitize::path(path));
    b.row(lang.pick("Name", "名前"), name);
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        b.row(lang.pick("Location", "場所"), sanitize::path(parent));
    }
    let ft = meta.file_type();
    b.row(lang.pick("Kind", "種類"), kind_text(&ft, lang));
    if ft.is_symlink() {
        let target = match fs::read_link(path) {
            Ok(t) => sanitize::path(&t),
            Err(e) => tr!(lang, "(cannot read: {e})", "（読み取れません: {e}）"),
        };
        b.row(lang.pick("Link to", "リンク先"), target);
        // Asking what the target is reads its metadata only, and is not
        // asked of a target on another computer (see
        // `entry::link_leaves_computer`).
        let looked = if crate::entry::link_leaves_computer(path) {
            None
        } else {
            Some(fs::metadata(path))
        };
        let points_to = match looked {
            None => lang
                .pick(
                    "on another computer (not looked at)",
                    "別のコンピュータ上（見に行きません）",
                )
                .to_string(),
            Some(looked) => match looked {
                Ok(m) if m.is_dir() => lang.pick("a folder", "フォルダ").to_string(),
                Ok(m) if m.is_file() => tr!(
                    lang,
                    "a file of {}",
                    "ファイル（{}）",
                    size_text(m.len(), lang)
                ),
                Ok(_) => lang.pick("something else", "その他").to_string(),
                Err(_) => lang
                    .pick("nothing (a broken link)", "なし（リンク切れ）")
                    .to_string(),
            },
        };
        b.row(lang.pick("Target is", "リンク先の種類"), points_to);
    }
    if ft.is_file() {
        b.row(lang.pick("Size", "サイズ"), size_text(meta.len(), lang));
    } else if ft.is_dir() {
        b.row(
            lang.pick("Size", "サイズ"),
            lang.pick(
                "(not counted for folders)",
                "（フォルダの合計は数えません）",
            )
            .into(),
        );
    }
}

fn kind_text(ft: &fs::FileType, lang: Lang) -> String {
    let t = if ft.is_symlink() {
        lang.pick("Symbolic link", "シンボリックリンク")
    } else if ft.is_dir() {
        lang.pick("Folder", "フォルダ")
    } else if ft.is_file() {
        lang.pick("File", "ファイル")
    } else {
        special_kind(ft, lang)
    };
    t.to_string()
}

#[cfg(unix)]
fn special_kind(ft: &fs::FileType, lang: Lang) -> &'static str {
    use std::os::unix::fs::FileTypeExt;
    if ft.is_fifo() {
        lang.pick("Named pipe (FIFO)", "名前付きパイプ（FIFO）")
    } else if ft.is_socket() {
        lang.pick("Socket", "ソケット")
    } else if ft.is_block_device() {
        lang.pick("Block device", "ブロックデバイス")
    } else if ft.is_char_device() {
        lang.pick("Character device", "キャラクタデバイス")
    } else {
        lang.pick("Other", "その他")
    }
}

#[cfg(not(unix))]
fn special_kind(_: &fs::FileType, lang: Lang) -> &'static str {
    lang.pick("Other", "その他")
}

/// `1,234,567 bytes (1.2M)`.
fn size_text(n: u64, lang: Lang) -> String {
    let exact = group_digits(n);
    if n < 1024 {
        tr!(lang, "{exact} bytes", "{exact} バイト")
    } else {
        let short = human_size(n);
        tr!(lang, "{exact} bytes ({short})", "{exact} バイト（{short}）")
    }
}

fn group_digits(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn times(b: &mut Builder, meta: &fs::Metadata, lang: Lang, tz: &TimeZone) {
    b.heading(lang.pick("Times", "日時"));
    let unknown = || {
        lang.pick("(not available)", "（取得できません）")
            .to_string()
    };
    let fmt = |t: std::io::Result<SystemTime>| t.ok().map(|t| format_time(t, tz));
    b.row(
        lang.pick("Modified", "更新"),
        fmt(meta.modified()).unwrap_or_else(unknown),
    );
    b.row(
        lang.pick("Created", "作成"),
        fmt(meta.created()).unwrap_or_else(unknown),
    );
    b.row(
        lang.pick("Accessed", "アクセス"),
        fmt(meta.accessed()).unwrap_or_else(unknown),
    );
}

/// `2026-12-09 21:05:03`, in `tz`.
fn format_time(t: SystemTime, tz: &TimeZone) -> String {
    match Timestamp::try_from(t) {
        Ok(ts) => tz.to_datetime(ts).strftime("%Y-%m-%d %H:%M:%S").to_string(),
        Err(_) => "????-??-?? ??:??:??".to_string(),
    }
}

fn attributes(b: &mut Builder, path: &Path, meta: &fs::Metadata, lang: Lang) {
    b.heading(lang.pick("Attributes", "属性"));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let hidden = crate::entry::is_hidden(&name, meta);
    b.row(lang.pick("Hidden", "隠し"), b.yes_no(hidden));
    os::attributes(b, meta, lang);
}

#[cfg(unix)]
mod os {
    use super::Builder;
    use crate::lang::Lang;
    use crate::{sanitize, tr};
    use std::fs;
    use std::os::unix::fs::MetadataExt;

    pub fn attributes(b: &mut Builder, meta: &fs::Metadata, lang: Lang) {
        let mode = meta.mode();
        b.row(
            lang.pick("Permissions", "アクセス権"),
            format!("{} ({:04o})", mode_string(mode), mode & 0o7777),
        );
        let is_file = meta.file_type().is_file();
        if mode & 0o4000 != 0 {
            let note = if is_file {
                lang.pick(
                    "setuid: runs with its owner's rights",
                    "setuid: 実行すると所有者の権限で動きます",
                )
            } else {
                lang.pick("setuid", "setuid")
            };
            b.push(lang.pick("Special", "特別な権限"), note.into(), is_file);
        }
        if mode & 0o2000 != 0 {
            let note = if is_file {
                lang.pick(
                    "setgid: runs with its group's rights",
                    "setgid: 実行するとグループの権限で動きます",
                )
            } else {
                lang.pick(
                    "setgid: new items get this folder's group",
                    "setgid: 中に作った項目はこのフォルダのグループになります",
                )
            };
            b.push(lang.pick("Special", "特別な権限"), note.into(), is_file);
        }
        if mode & 0o1000 != 0 {
            b.row(
                lang.pick("Special", "特別な権限"),
                lang.pick(
                    "sticky: only owners may delete items in it",
                    "スティッキー: 中の項目は所有者しか削除できません",
                )
                .into(),
            );
        }
        if mode & 0o002 != 0 && !meta.file_type().is_symlink() {
            b.warn(
                lang.pick("Note", "注意"),
                lang.pick(
                    "Anyone on this computer may change it",
                    "このコンピュータの誰でも書き換えられます",
                )
                .into(),
            );
        }
        let (uid, gid) = (meta.uid(), meta.gid());
        b.row(
            lang.pick("Owner", "所有者"),
            with_name(lookup("/etc/passwd", uid), uid),
        );
        b.row(
            lang.pick("Group", "グループ"),
            with_name(lookup("/etc/group", gid), gid),
        );
        if meta.nlink() > 1 && !meta.is_dir() {
            b.row(
                lang.pick("Hard links", "ハードリンク"),
                tr!(
                    lang,
                    "{} names share this file",
                    "{} 個の名前がこのファイルを共有しています",
                    meta.nlink()
                ),
            );
        }
        macos(b, meta, lang);
    }

    #[cfg(target_os = "macos")]
    fn macos(b: &mut Builder, meta: &fs::Metadata, lang: Lang) {
        use std::os::macos::fs::MetadataExt;
        const UF_IMMUTABLE: u32 = 0x2;
        const SF_IMMUTABLE: u32 = 0x2_0000;
        let flags = meta.st_flags();
        if flags & (UF_IMMUTABLE | SF_IMMUTABLE) != 0 {
            b.row(
                lang.pick("Locked", "ロック"),
                lang.pick(
                    "yes: cannot be changed or deleted",
                    "はい: 変更も削除もできません",
                )
                .into(),
            );
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn macos(_: &mut Builder, _: &fs::Metadata, _: Lang) {}

    fn with_name(name: Option<String>, id: u32) -> String {
        match name {
            Some(n) => format!("{} ({id})", sanitize::sanitize(&n)),
            None => id.to_string(),
        }
    }

    /// The name for `id` in a `name:x:id:...` file (`/etc/passwd`,
    /// `/etc/group`). Users only known to a directory service (LDAP,
    /// macOS Open Directory) are shown by number.
    fn lookup(file: &str, id: u32) -> Option<String> {
        let text = fs::read_to_string(file).ok()?;
        find_id(&text, id)
    }

    pub(super) fn find_id(text: &str, id: u32) -> Option<String> {
        text.lines().filter(|l| !l.starts_with('#')).find_map(|l| {
            let mut f = l.split(':');
            let name = f.next()?;
            let _ = f.next()?;
            (f.next()?.parse::<u32>().ok()? == id && !name.is_empty()).then(|| name.to_string())
        })
    }

    /// `drwxr-xr-x`, as `ls -l` shows it.
    pub(super) fn mode_string(mode: u32) -> String {
        let kind = match mode & 0o170000 {
            0o040000 => 'd',
            0o120000 => 'l',
            0o010000 => 'p',
            0o140000 => 's',
            0o060000 => 'b',
            0o020000 => 'c',
            _ => '-',
        };
        let mut s = String::with_capacity(10);
        s.push(kind);
        let special = [(0o4000, 's', 'S'), (0o2000, 's', 'S'), (0o1000, 't', 'T')];
        for (i, (bit, set, unset)) in special.iter().enumerate() {
            let shift = 6 - 3 * i as u32;
            let p = (mode >> shift) & 0o7;
            s.push(if p & 4 != 0 { 'r' } else { '-' });
            s.push(if p & 2 != 0 { 'w' } else { '-' });
            let x = p & 1 != 0;
            s.push(match (mode & bit != 0, x) {
                (true, true) => *set,
                (true, false) => *unset,
                (false, true) => 'x',
                (false, false) => '-',
            });
        }
        s
    }
}

#[cfg(windows)]
mod os {
    use super::Builder;
    use crate::lang::Lang;
    use std::fs;
    use std::os::windows::fs::MetadataExt;

    /// `FILE_ATTRIBUTE_*` values and their names.
    const ATTRS: &[(u32, &str, &str)] = &[
        (0x1, "read-only", "読み取り専用"),
        (0x2, "hidden", "隠し"),
        (0x4, "system", "システム"),
        (0x20, "archive", "アーカイブ"),
        (0x100, "temporary", "一時"),
        (0x200, "sparse", "スパース"),
        (0x400, "reparse point", "再解析ポイント"),
        (0x800, "compressed", "圧縮"),
        (0x1000, "offline", "オフライン"),
        (0x2000, "not indexed", "インデックスなし"),
        (0x4000, "encrypted", "暗号化"),
        (0x8_0000, "always on this PC", "常にこの PC に保持"),
        (0x10_0000, "online-only", "オンラインのみ"),
        (0x4_0000, "recall on open", "開くとダウンロード"),
        (0x40_0000, "recall on access", "読むとダウンロード"),
    ];

    pub fn attributes(b: &mut Builder, meta: &fs::Metadata, lang: Lang) {
        let a = meta.file_attributes();
        let names: Vec<&str> = ATTRS
            .iter()
            .filter(|(bit, _, _)| a & bit != 0)
            .map(|(_, en, ja)| lang.pick(en, ja))
            .collect();
        let value = if names.is_empty() {
            lang.pick("(none)", "（なし）").to_string()
        } else {
            names.join(", ")
        };
        b.row(
            lang.pick("Attributes", "属性"),
            format!("{value} (0x{a:X})"),
        );
        b.row(
            lang.pick("Read-only", "読み取り専用"),
            b.yes_no(a & 0x1 != 0),
        );
    }
}

#[cfg(not(any(unix, windows)))]
mod os {
    use super::Builder;
    use crate::lang::Lang;
    use std::fs;

    pub fn attributes(b: &mut Builder, meta: &fs::Metadata, lang: Lang) {
        b.row(
            lang.pick("Read-only", "読み取り専用"),
            b.yes_no(meta.permissions().readonly()),
        );
    }
}

fn safety(
    b: &mut Builder,
    path: &Path,
    meta: &fs::Metadata,
    policy: &OpenPolicy,
    mark_ai_files: bool,
    lang: Lang,
) {
    b.heading(lang.pick("Safety", "安全"));
    let ft = meta.file_type();
    let cloud = crate::content::is_cloud_placeholder(meta);
    if cloud {
        b.warn(
            lang.pick("In the cloud", "クラウド"),
            lang.pick(
                "Only in the cloud: not read here, so its contents were not checked",
                "クラウド上だけにあります。読み込まないので中身は確認していません",
            )
            .into(),
        );
    }
    let raw_name = path.file_name().unwrap_or_default();
    let is_dir = ft.is_dir();
    let label = lang.pick("Opening", "開くとき");
    // A cloud-only file is not checked: even reading its download mark
    // could fetch it.
    if !cloud && (ft.is_file() || ft.is_symlink() && !path.is_dir()) {
        // The same check as opening, so this says exactly what opening
        // would ask about (and why).
        let a = crate::safety::assess(path, policy, lang);
        if a.reasons.is_empty() {
            b.row(
                label,
                lang.pick("opens without asking", "確認なしで開きます")
                    .into(),
            );
        } else {
            b.warn(
                label,
                lang.pick("asks first, because:", "確認が出ます。理由:")
                    .into(),
            );
            for r in a.reasons {
                b.warn("", sanitize::sanitize(&r).into_owned());
            }
        }
    } else if sanitize::os_str_is_suspicious(raw_name) {
        b.warn(
            lang.pick("Name", "名前"),
            lang.pick(
                "contains control or invisible characters (shown as <U+...>, <x..> or symbols like ␛)",
                "制御文字や見えない文字が含まれています（<U+...>・<x..>・␛ などで表示しています）",
            )
            .into(),
        );
    }
    // Opening only mentions some of these; here they are always shown.
    if !cloud {
        if let Some(f) = crate::autorun::inspect(path, &policy.autorun) {
            b.warn(lang.pick("Runs by itself", "自動実行"), f.reason(lang));
        }
    }
    if mark_ai_files {
        if let Some(ai) = crate::aifiles::classify(path, is_dir) {
            let name = raw_name.to_string_lossy();
            b.warn(lang.pick("For AI tools", "AI 向け"), ai.reason(&name, lang));
        }
    }
    if ft.is_file() && !cloud {
        for url in download_sources(path) {
            b.row(lang.pick("Downloaded from", "ダウンロード元"), url);
        }
    }
}

/// The addresses a file's download marks record, made safe to show.
/// Opens the file without blocking (it may be a FIFO by now) and reads
/// only its marks.
fn download_sources(path: &Path) -> Vec<String> {
    let Ok(file) = crate::content::open_no_block(path) else {
        return Vec::new();
    };
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Vec::new();
    }
    crate::origin::Origin::read(path, &file)
        .sources()
        .iter()
        .map(|u| sanitize::sanitize(&shorten(u, 300)).into_owned())
        .collect()
}

fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max).collect();
        out.push('…');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn rows(p: &Properties) -> Vec<(String, String, bool)> {
        p.lines()
            .iter()
            .filter_map(|l| match l {
                PropLine::Row { label, value, warn } => Some((label.clone(), value.clone(), *warn)),
                _ => None,
            })
            .collect()
    }

    fn value(p: &Properties, label: &str) -> String {
        rows(p)
            .into_iter()
            .find(|(l, _, _)| l == label)
            .map(|(_, v, _)| v)
            .unwrap_or_else(|| panic!("no row {label}: {:?}", rows(p)))
    }

    fn inspect(path: &Path) -> Properties {
        Properties::inspect_in(path, &OpenPolicy::default(), true, Lang::En, &TimeZone::UTC)
    }

    #[test]
    fn sizes_and_digits() {
        assert_eq!(group_digits(0), "0");
        assert_eq!(group_digits(999), "999");
        assert_eq!(group_digits(1000), "1,000");
        assert_eq!(group_digits(1234567), "1,234,567");
        assert_eq!(size_text(5, Lang::En), "5 bytes");
        assert_eq!(size_text(1536, Lang::En), "1,536 bytes (1.5K)");
        assert_eq!(size_text(1536, Lang::Ja), "1,536 バイト（1.5K）");
    }

    #[test]
    fn times_are_full() {
        let t = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_765_000_000);
        assert_eq!(format_time(t, &TimeZone::UTC), "2025-12-06 05:46:40");
    }

    #[test]
    fn plain_file() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("notes.txt");
        fs::write(&p, "hello").unwrap();
        let props = inspect(&p);
        assert_eq!(props.title(), "notes.txt");
        assert_eq!(value(&props, "Name"), "notes.txt");
        assert_eq!(value(&props, "Kind"), "File");
        assert_eq!(value(&props, "Size"), "5 bytes");
        assert_eq!(value(&props, "Hidden"), "no");
        assert_eq!(value(&props, "Opening"), "opens without asking");
        assert!(value(&props, "Modified").starts_with("20"));
        assert!(rows(&props).iter().all(|(_, _, warn)| !warn));
    }

    #[test]
    fn folder_is_not_counted() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path().join(".claude");
        fs::create_dir(&d).unwrap();
        let props = inspect(&d);
        assert_eq!(value(&props, "Kind"), "Folder");
        assert!(value(&props, "Size").contains("not counted"));
        assert_eq!(value(&props, "Hidden"), "yes");
        // A folder AI tools read is pointed out.
        assert!(rows(&props)
            .iter()
            .any(|(l, _, warn)| l == "For AI tools" && *warn));
    }

    #[test]
    fn disguised_program_is_explained() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("photo.jpg");
        let mut exe = b"\x7fELF\x02\x01\x01".to_vec();
        exe.resize(256, 0);
        fs::write(&p, exe).unwrap();
        let props = inspect(&p);
        let rows = rows(&props);
        let at = rows.iter().position(|(l, _, _)| l == "Opening").unwrap();
        assert!(rows[at].2, "{rows:?}");
        assert!(rows[at + 1..].iter().any(|(l, _, w)| l.is_empty() && *w));
    }

    #[test]
    fn hostile_names_are_made_safe() {
        let tmp = tempfile::tempdir().unwrap();
        // Windows forbids control characters in names.
        let name = if cfg!(windows) {
            "evil\u{200B}name\u{202E}txt.exe"
        } else {
            "evil\x1b[2Jname\u{202E}txt.exe"
        };
        let p = tmp.path().join(name);
        fs::write(&p, "x").unwrap();
        let props = inspect(&p);
        for l in props.lines() {
            let text = match l {
                PropLine::Row { label, value, .. } => format!("{label}{value}"),
                PropLine::Heading(t) => t.clone(),
                PropLine::Blank => String::new(),
            };
            assert!(
                !text.contains('\x1b') && !text.contains('\u{202E}'),
                "{text:?}"
            );
        }
        assert!(!props.title().contains('\x1b'));
    }

    #[cfg(unix)]
    #[test]
    fn links_are_described_not_followed() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("real.txt");
        fs::write(&target, "12345678").unwrap();
        let link = tmp.path().join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let props = inspect(&link);
        assert_eq!(value(&props, "Kind"), "Symbolic link");
        assert_eq!(value(&props, "Link to"), sanitize::path(&target));
        assert_eq!(value(&props, "Target is"), "a file of 8 bytes");
        // No size row for the link itself.
        assert!(rows(&props).iter().all(|(l, _, _)| l != "Size"));

        let broken = tmp.path().join("broken");
        std::os::unix::fs::symlink(tmp.path().join("gone"), &broken).unwrap();
        let props = inspect(&broken);
        assert_eq!(value(&props, "Target is"), "nothing (a broken link)");
    }

    #[cfg(unix)]
    #[test]
    fn unix_permissions() {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(os::mode_string(0o100755), "-rwxr-xr-x");
        assert_eq!(os::mode_string(0o040755), "drwxr-xr-x");
        assert_eq!(os::mode_string(0o104755), "-rwsr-xr-x");
        assert_eq!(os::mode_string(0o102644), "-rw-r-Sr--");
        assert_eq!(os::mode_string(0o041777), "drwxrwxrwt");
        assert_eq!(
            os::find_id(
                "# c\nroot:x:0:0::/root:/bin/sh\nme:x:1000:1000::/h:/bin/sh\n",
                1000
            )
            .as_deref(),
            Some("me")
        );
        assert_eq!(os::find_id("root:x:0:0\n", 5), None);

        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("tool");
        fs::write(&p, "x").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o4755)).unwrap();
        let props = inspect(&p);
        assert_eq!(value(&props, "Permissions"), "-rwsr-xr-x (4755)");
        assert!(rows(&props)
            .iter()
            .any(|(l, v, w)| l == "Special" && v.starts_with("setuid") && *w));
        // Executable: opening asks.
        assert!(rows(&props).iter().any(|(l, _, w)| l == "Opening" && *w));
    }

    #[test]
    fn download_address_is_shown() {
        let Some((name, value_bytes)) = crate::origin::test_mark() else {
            return;
        };
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("a.exe");
        fs::write(&p, "x").unwrap();
        if !crate::origin::mark_for_test(&p, name, value_bytes) {
            return;
        }
        let props = inspect(&p);
        if cfg!(target_os = "macos") {
            // The quarantine mark holds no address; opening mentions it.
            return;
        }
        assert_eq!(
            value(&props, "Downloaded from"),
            "https://example.com/a.exe"
        );
    }

    #[test]
    fn missing_file_reports_error() {
        let tmp = tempfile::tempdir().unwrap();
        let props = inspect(&tmp.path().join("gone"));
        assert!(rows(&props).iter().any(|(l, _, w)| l == "Error" && *w));
    }

    #[test]
    fn keys_scroll_and_close() {
        let cfg = Config::default();
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("a");
        fs::write(&p, "x").unwrap();
        let mut props = inspect(&p);
        props.set_view(5, 20);
        let k = |s: &str| s.parse::<KeyChord>().unwrap();
        assert_eq!(
            props.handle_key(k("Down"), &cfg.keymap),
            PropertiesOutcome::Continue
        );
        assert_eq!(props.offset(), 1);
        props.handle_key(k("End"), &cfg.keymap);
        assert_eq!(props.offset(), 15);
        props.handle_key(k("Home"), &cfg.keymap);
        assert_eq!(props.offset(), 0);
        for key in ["Esc", "q", "i", "Enter"] {
            assert_eq!(
                props.handle_key(k(key), &cfg.keymap),
                PropertiesOutcome::Close
            );
        }
    }

    #[test]
    fn japanese_labels() {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path().join("a.txt");
        fs::write(&p, "x").unwrap();
        let props =
            Properties::inspect_in(&p, &OpenPolicy::default(), true, Lang::Ja, &TimeZone::UTC);
        assert_eq!(value(&props, "種類"), "ファイル");
        assert_eq!(value(&props, "サイズ"), "1 バイト");
    }
}
