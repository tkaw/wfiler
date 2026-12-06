//! Compare the two panes' folders with everything inside them, and copy
//! the chosen files across (a one-way folder sync).
//!
//! [`FolderSync::start`] walks both folder trees side by side on a
//! background thread and lists the files that differ, with their path
//! below the compared folders. The list is also the selection: the files
//! worth copying from the source side (only there, or newer there) start
//! selected, and the user adds or removes files before copying them with
//! [`crate::Filer::sync_command`]. Nothing is ever deleted.
//!
//! The walk takes the same care as the content search ([`crate::grep`]):
//!
//! - links (symbolic links, Windows junctions) are never followed, and
//!   files that are links are left out;
//! - it stays on the disk each side started on, never looks into kernel
//!   and system file systems, and never lists folders that are only in
//!   the cloud. A folder skipped on one side is skipped on both, so its
//!   files never look like they are missing on the other side;
//! - hidden files and folders are left out unless both panes show them;
//! - it stops after [`MAX_FILES`] files.
//!
//! Comparing contents reads only files of the same size, never through a
//! link and never files that are only in the cloud (those are listed as
//! not checked).
//!
//! Paths are kept as found: front ends must draw them through
//! [`crate::sanitize`].

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use crate::compare::{self, name_key, CompareMode, FOLD_NAMES};
use crate::content;
use crate::entry::{self, EntryKind};
use crate::fsat;
use crate::job::SyncCopy;
use crate::lang::{Lang, Text};
use crate::sort::natural_cmp;
use crate::tr;
use crate::volume::{self, Disks};

/// The walk stops after this many files (both sides counted).
pub const MAX_FILES: u64 = 100_000;

/// A file (or what is in its place) on one side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileInfo {
    /// [`EntryKind::File`], or what is there instead of a file (a folder,
    /// a link, ...).
    pub kind: EntryKind,
    pub size: u64,
    pub modified: Option<SystemTime>,
}

/// How the two sides of a path differ. Sides are 0 = left, 1 = right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncState {
    /// Only on this side.
    Only(usize),
    /// Modified later on this side.
    Newer(usize),
    /// Same time, different size or contents.
    Differs,
    /// A file on one side, a folder, link or device on the other.
    KindDiffers,
    /// Same size; the contents are being compared.
    Checking,
    /// The contents could not be compared (only in the cloud, unreadable,
    /// or the comparison was stopped).
    Unchecked,
    /// The contents turned out to be the same: not listed.
    Same,
}

/// One path that differs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncItem {
    /// The path below the compared folders, with `/` between names, for
    /// display (not sanitized).
    pub rel: String,
    /// The path on each side; on the side where it is missing, where it
    /// would go.
    pub paths: [PathBuf; 2],
    pub info: [Option<FileInfo>; 2],
    pub state: SyncState,
    /// To be copied from the source side to the other.
    pub selected: bool,
}

impl SyncItem {
    fn is_file(&self, side: usize) -> bool {
        self.info[side].is_some_and(|i| i.kind == EntryKind::File)
    }

    /// Whether this can be copied from side `from`: a file there, and
    /// nothing or a file on the other side.
    pub fn can_copy(&self, from: usize) -> bool {
        let to = 1 - from;
        let state_ok = matches!(
            self.state,
            SyncState::Newer(_) | SyncState::Differs | SyncState::Unchecked
        ) || self.state == SyncState::Only(from);
        state_ok && self.is_file(from) && (self.info[to].is_none() || self.is_file(to))
    }

    /// Selected from the start: only on the source side, or newer there.
    fn wanted(&self, from: usize) -> bool {
        self.can_copy(from)
            && matches!(self.state, SyncState::Only(s) | SyncState::Newer(s) if s == from)
    }

    /// Whether the copy would replace a file that is newer.
    pub fn replaces_newer(&self, from: usize) -> bool {
        self.state == SyncState::Newer(1 - from)
    }

    /// One character for the list, seen from the source side `from`:
    /// `+` only there, `-` only on the other side, `>` newer there, `<`
    /// newer on the other side, `~` different, `!` file against folder or
    /// link, `?` not checked, `…` being checked.
    pub fn symbol(&self, from: usize) -> &'static str {
        match self.state {
            SyncState::Only(s) if s == from => "+",
            SyncState::Only(_) => "-",
            SyncState::Newer(s) if s == from => ">",
            SyncState::Newer(_) => "<",
            SyncState::Differs => "~",
            SyncState::KindDiffers => "!",
            SyncState::Checking => "…",
            SyncState::Unchecked => "?",
            SyncState::Same => "=",
        }
    }
}

/// How far the walk got and what it left out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncStats {
    /// Files looked at (both sides).
    pub files: u64,
    /// Links and special files left out.
    pub links: u64,
    /// Folders on another disk or network share, not looked into.
    pub other_disks: u64,
    /// Folders on kernel and system file systems, not looked into.
    pub system: u64,
    /// Folders only in the cloud, not listed.
    pub cloud: u64,
    /// Folders that could not be listed (on either side).
    pub errors: u64,
    /// The walk stopped at [`MAX_FILES`].
    pub truncated: bool,
}

enum Msg {
    Items(Vec<SyncItem>, SyncStats),
    /// The contents of item `index` were compared.
    Checked {
        index: usize,
        same: Option<bool>,
    },
    /// Bytes of contents read (on each side).
    Bytes(u64),
    /// Bytes of contents to read in all.
    Total(u64),
    Done(SyncStats),
}

/// Something the user can do in the list, by key or by clicking its
/// hint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncCommand {
    /// Select or unselect the file under the cursor.
    Toggle,
    /// Unselect everything; when nothing is selected, select every file
    /// that can be copied, except those newer on the other side.
    ToggleAll,
    /// Copy the other way (the selection starts over).
    Direction,
    /// Copy the selected files (asks first).
    Copy,
    /// Go to the file in the active pane.
    Open,
    /// Compare again.
    Again,
    /// Stop the comparison while it runs, otherwise close the list.
    Close,
}

impl SyncCommand {
    pub const ALL: [SyncCommand; 7] = [
        SyncCommand::Toggle,
        SyncCommand::ToggleAll,
        SyncCommand::Direction,
        SyncCommand::Copy,
        SyncCommand::Open,
        SyncCommand::Again,
        SyncCommand::Close,
    ];

    /// The key shown in the hint row. The front end binds these keys.
    pub fn key(self) -> &'static str {
        match self {
            SyncCommand::Toggle => "Space",
            SyncCommand::ToggleAll => "a",
            SyncCommand::Direction => "Tab",
            SyncCommand::Copy => "c",
            SyncCommand::Open => "Enter",
            SyncCommand::Again => "F5",
            SyncCommand::Close => "Esc",
        }
    }

    pub fn label(self, lang: Lang, running: bool) -> &'static str {
        let t = match self {
            SyncCommand::Toggle => Text::new("select", "選択"),
            SyncCommand::ToggleAll => Text::new("all / none", "全選択・解除"),
            SyncCommand::Direction => Text::new("other way", "向きを反対に"),
            SyncCommand::Copy => Text::new("copy selected", "選んだファイルをコピー"),
            SyncCommand::Open => Text::new("go to file", "ファイルへ移動"),
            SyncCommand::Again => Text::new("compare again", "比べ直す"),
            SyncCommand::Close if running => Text::new("stop", "中止"),
            SyncCommand::Close => Text::new("close", "閉じる"),
        };
        t.get(lang)
    }
}

/// What a copy of the selection would do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Selection {
    pub files: usize,
    pub bytes: u64,
    /// Files that replace a file on the other side.
    pub replace: usize,
    /// Of those, files that replace a newer file.
    pub replace_newer: usize,
}

/// A comparison of two folder trees and its list of differences.
pub struct FolderSync {
    mode: CompareMode,
    roots: [PathBuf; 2],
    show_hidden: bool,
    fold: bool,
    /// The side files are copied from.
    from: usize,
    items: Vec<SyncItem>,
    /// Indexes into `items` of the items listed (all but the same ones).
    shown: Vec<usize>,
    cursor: usize,
    offset: usize,
    height: usize,
    stats: SyncStats,
    worker: Option<(Receiver<Msg>, Arc<AtomicBool>)>,
    stopped: bool,
    started: Instant,
    elapsed: Duration,
    done_bytes: u64,
    total_bytes: u64,
}

impl std::fmt::Debug for FolderSync {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FolderSync")
            .field("mode", &self.mode)
            .field("roots", &self.roots)
            .field("items", &self.items.len())
            .field("running", &self.is_running())
            .finish()
    }
}

impl FolderSync {
    /// Compare `roots` (left, right) by `mode`, copying from side `from`.
    pub fn start(mode: CompareMode, roots: [PathBuf; 2], show_hidden: bool, from: usize) -> Self {
        Self::start_with(mode, roots, show_hidden, from, FOLD_NAMES)
    }

    pub(crate) fn start_with(
        mode: CompareMode,
        roots: [PathBuf; 2],
        show_hidden: bool,
        from: usize,
        fold: bool,
    ) -> Self {
        let mut s = FolderSync {
            mode,
            roots,
            show_hidden,
            fold,
            from: from.min(1),
            items: Vec::new(),
            shown: Vec::new(),
            cursor: 0,
            offset: 0,
            height: 1,
            stats: SyncStats::default(),
            worker: None,
            stopped: false,
            started: Instant::now(),
            elapsed: Duration::ZERO,
            done_bytes: 0,
            total_bytes: 0,
        };
        s.spawn();
        s
    }

    fn spawn(&mut self) {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let walker = Walker {
            mode: self.mode,
            show_hidden: self.show_hidden,
            fold: self.fold,
            cancel: cancel.clone(),
            tx,
            stats: SyncStats::default(),
            batch: Vec::new(),
            count: 0,
            last_send: Instant::now(),
            disks: Disks::new(),
            pairs: Vec::new(),
        };
        let roots = self.roots.clone();
        let spawned = thread::Builder::new()
            .name("wfiler-sync".into())
            .spawn(move || {
                content::never_download_on_this_thread();
                walker.run(roots)
            });
        if spawned.is_ok() {
            self.worker = Some((rx, cancel));
        } else {
            self.stats.errors += 1;
        }
    }

    /// Compare again (files may have changed). The direction stays.
    pub fn restart(&mut self) {
        self.stop();
        self.worker = None;
        self.items.clear();
        self.shown.clear();
        self.cursor = 0;
        self.offset = 0;
        self.stats = SyncStats::default();
        self.stopped = false;
        self.started = Instant::now();
        self.elapsed = Duration::ZERO;
        self.done_bytes = 0;
        self.total_bytes = 0;
        self.spawn();
    }

    /// Collect what the walk found since last time. True if anything
    /// changed.
    pub fn poll(&mut self) -> bool {
        let Some((rx, _)) = &self.worker else {
            return false;
        };
        let mut changed = false;
        let mut done = false;
        let mut regroup = false;
        loop {
            let msg = match rx.try_recv() {
                Ok(m) => m,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    done = true;
                    break;
                }
            };
            changed = true;
            match msg {
                Msg::Items(items, stats) => {
                    self.stats = stats;
                    for mut item in items {
                        item.selected = item.wanted(self.from);
                        self.shown.push(self.items.len());
                        self.items.push(item);
                    }
                }
                Msg::Checked { index, same } => {
                    if let Some(item) = self.items.get_mut(index) {
                        item.state = match same {
                            Some(true) => {
                                regroup = true;
                                SyncState::Same
                            }
                            Some(false) => {
                                newer_side(&item.info).map_or(SyncState::Differs, SyncState::Newer)
                            }
                            None => SyncState::Unchecked,
                        };
                        item.selected = item.wanted(self.from);
                    }
                }
                Msg::Bytes(n) => self.done_bytes += n,
                Msg::Total(n) => self.total_bytes = n,
                Msg::Done(stats) => {
                    self.stats = stats;
                    done = true;
                    break;
                }
            }
        }
        if done {
            self.worker = None;
            self.elapsed = self.started.elapsed();
            self.settle_checking();
            regroup = true;
        }
        if regroup {
            self.regroup();
        }
        changed
    }

    /// Files whose contents were not compared (stopped half way) count
    /// as not checked.
    fn settle_checking(&mut self) {
        for item in &mut self.items {
            if item.state == SyncState::Checking {
                item.state = SyncState::Unchecked;
                item.selected = false;
            }
        }
    }

    /// List again without the files found to be the same, keeping the
    /// cursor on its file.
    fn regroup(&mut self) {
        let keep = self.shown.get(self.cursor).copied();
        self.shown = (0..self.items.len())
            .filter(|&i| self.items[i].state != SyncState::Same)
            .collect();
        self.cursor = keep
            .and_then(|k| self.shown.iter().position(|&i| i >= k))
            .unwrap_or(self.shown.len().saturating_sub(1));
        self.fix_offset();
    }

    /// Block until the walk ends. For tests.
    pub fn wait(&mut self) {
        while self.worker.is_some() {
            self.poll();
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// Stop the comparison; what was found so far stays (files not
    /// compared yet count as not checked).
    pub fn stop(&mut self) {
        if let Some((_, cancel)) = &self.worker {
            cancel.store(true, Ordering::Relaxed);
            self.stopped = true;
        }
    }

    pub fn is_running(&self) -> bool {
        self.worker.is_some()
    }

    pub fn was_stopped(&self) -> bool {
        self.stopped
    }

    pub fn mode(&self) -> CompareMode {
        self.mode
    }

    /// The compared folders, left and right.
    pub fn roots(&self) -> &[PathBuf; 2] {
        &self.roots
    }

    /// The side files are copied from (0 = left, 1 = right).
    pub fn from(&self) -> usize {
        self.from
    }

    /// Copy the other way; the selection starts over.
    pub fn flip(&mut self) {
        self.from = 1 - self.from;
        let from = self.from;
        for item in &mut self.items {
            item.selected = item.wanted(from);
        }
    }

    pub(crate) fn swap(&mut self) {
        self.roots.swap(0, 1);
        self.from = 1 - self.from;
        let swap_side = |s: usize| 1 - s;
        for item in &mut self.items {
            item.paths.swap(0, 1);
            item.info.swap(0, 1);
            item.state = match item.state {
                SyncState::Only(s) => SyncState::Only(swap_side(s)),
                SyncState::Newer(s) => SyncState::Newer(swap_side(s)),
                other => other,
            };
        }
    }

    pub fn stats(&self) -> SyncStats {
        self.stats
    }

    /// The listed files, in order.
    pub fn shown(&self) -> impl Iterator<Item = &SyncItem> {
        self.shown.iter().map(|&i| &self.items[i])
    }

    pub fn shown_count(&self) -> usize {
        self.shown.len()
    }

    /// The file under the cursor.
    pub fn current(&self) -> Option<&SyncItem> {
        self.shown.get(self.cursor).map(|&i| &self.items[i])
    }

    /// Select or unselect the file under the cursor. False when it cannot
    /// be copied.
    pub fn toggle(&mut self) -> bool {
        let from = self.from;
        let Some(item) = self.shown.get(self.cursor).map(|&i| &mut self.items[i]) else {
            return false;
        };
        if !item.can_copy(from) {
            return false;
        }
        item.selected = !item.selected;
        true
    }

    /// Unselect everything, or when nothing is selected, select every
    /// file that can be copied, except those newer on the other side.
    pub fn toggle_all(&mut self) {
        let from = self.from;
        let any = self.items.iter().any(|i| i.selected);
        for item in &mut self.items {
            item.selected = !any && item.can_copy(from) && !item.replaces_newer(from);
        }
    }

    /// What copying the selection would do.
    pub fn selection(&self) -> Selection {
        let from = self.from;
        let mut s = Selection::default();
        for item in self.items.iter().filter(|i| i.selected) {
            s.files += 1;
            s.bytes += item.info[from].map_or(0, |i| i.size);
            if item.info[1 - from].is_some() {
                s.replace += 1;
                if item.replaces_newer(from) {
                    s.replace_newer += 1;
                }
            }
        }
        s
    }

    /// The selected files as copies for [`crate::job::Job::start_sync`].
    pub(crate) fn copies(&self) -> Vec<SyncCopy> {
        let (from, to) = (self.from, 1 - self.from);
        self.items
            .iter()
            .filter(|i| i.selected && i.can_copy(from))
            .map(|i| SyncCopy {
                src: i.paths[from].clone(),
                dst: i.paths[to].clone(),
                replace: i.info[to].is_some(),
            })
            .collect()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn offset(&self) -> usize {
        self.offset
    }

    pub fn move_cursor(&mut self, delta: isize) {
        let last = self.shown.len().saturating_sub(1);
        self.cursor = self.cursor.saturating_add_signed(delta).min(last);
        self.fix_offset();
    }

    pub fn cursor_top(&mut self) {
        self.cursor = 0;
        self.fix_offset();
    }

    pub fn cursor_bottom(&mut self) {
        self.cursor = self.shown.len().saturating_sub(1);
        self.fix_offset();
    }

    pub fn page(&mut self, down: bool) {
        let h = self.height.max(1) as isize;
        self.move_cursor(if down { h } else { -h });
    }

    /// Mouse: put the cursor on visible row `row`. False when there is
    /// no file there.
    pub fn click_row(&mut self, row: usize) -> bool {
        let i = self.offset + row;
        if i < self.shown.len() {
            self.cursor = i;
            true
        } else {
            false
        }
    }

    /// Mouse wheel: move the cursor.
    pub fn scroll(&mut self, delta: isize) {
        self.move_cursor(delta);
    }

    /// The number of rows the list has on screen.
    pub fn set_height(&mut self, rows: usize) {
        self.height = rows.max(1);
        self.fix_offset();
    }

    fn fix_offset(&mut self) {
        let h = self.height.max(1);
        if self.cursor < self.offset {
            self.offset = self.cursor;
        } else if self.cursor >= self.offset + h {
            self.offset = self.cursor + 1 - h;
        }
        self.offset = self.offset.min(self.shown.len().saturating_sub(h));
    }

    /// One line: progress or counts, what was left out, and the
    /// selection.
    pub fn summary(&self, lang: Lang) -> String {
        let how = self.mode.describe(lang);
        let s = self.stats;
        let files = s.files;
        let n = self.shown.len();
        let mut out = if self.is_running() {
            if self.total_bytes > 0 {
                let p = (self.done_bytes * 100)
                    .checked_div(self.total_bytes)
                    .unwrap_or(0);
                tr!(
                    lang,
                    "Comparing contents... {p}% ({n} differences so far)",
                    "内容を比較中… {p}%（ここまでの違い {n} 件）"
                )
            } else {
                tr!(
                    lang,
                    "Comparing by {how}... {files} files looked at, {n} differences",
                    "{how}で比較中… {files} ファイルを確認、違い {n} 件"
                )
            }
        } else {
            let secs = format!("{:.1}", self.elapsed.as_secs_f64());
            tr!(
                lang,
                "Compared by {how}: {n} differences in {files} files ({secs}s)",
                "{how}で比較: {files} ファイル中 違い {n} 件（{secs} 秒）"
            )
        };
        let mut left_out = Vec::new();
        if s.links > 0 {
            let k = s.links;
            left_out.push(tr!(lang, "{k} links / special", "リンク・特殊 {k}"));
        }
        if s.cloud > 0 {
            let k = s.cloud;
            left_out.push(tr!(
                lang,
                "{k} cloud-only folders",
                "クラウド上だけのフォルダ {k}"
            ));
        }
        if s.other_disks > 0 {
            let k = s.other_disks;
            left_out.push(tr!(lang, "{k} on other disks", "別のディスク {k}"));
        }
        if s.system > 0 {
            let k = s.system;
            left_out.push(tr!(lang, "{k} system", "システム領域 {k}"));
        }
        if s.errors > 0 {
            let k = s.errors;
            left_out.push(tr!(lang, "{k} unreadable folders", "読めないフォルダ {k}"));
        }
        if !left_out.is_empty() {
            let list = left_out.join(", ");
            out.push_str(&tr!(lang, "; left out: {list}", "／ 対象外: {list}"));
        }
        if s.truncated {
            out.push_str(&tr!(
                lang,
                "; stopped at {MAX_FILES} files",
                "／ {MAX_FILES} ファイルで打ち切り"
            ));
        } else if self.stopped && !self.is_running() {
            out.push_str(lang.pick("; stopped", "／ 中止しました"));
        }
        let sel = self.selection();
        if sel.files > 0 {
            let k = sel.files;
            let size = crate::columns::human_size(sel.bytes);
            out.push_str(&tr!(
                lang,
                "; selected {k} ({size})",
                "／ 選択 {k} 件（{size}）"
            ));
        }
        out
    }
}

impl Drop for FolderSync {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The side modified later (by more than the 2-second slack), if any.
fn newer_side(info: &[Option<FileInfo>; 2]) -> Option<usize> {
    let (a, b) = (info[0]?.modified?, info[1]?.modified?);
    if compare::later(a, b) {
        Some(0)
    } else if compare::later(b, a) {
        Some(1)
    } else {
        None
    }
}

/// A folder to compare: its path on each side (where it would be on a
/// side that lacks it), whether it is there, and its disk.
struct Node {
    paths: [PathBuf; 2],
    exists: [bool; 2],
    disks: [u64; 2],
    rel: String,
}

/// One entry of a listed folder.
struct Child {
    name: String,
    os: OsString,
    meta: fs::Metadata,
}

/// How often found items are sent to the screen.
const SEND_EVERY: Duration = Duration::from_millis(50);

/// The walking thread.
struct Walker {
    mode: CompareMode,
    show_hidden: bool,
    fold: bool,
    cancel: Arc<AtomicBool>,
    tx: Sender<Msg>,
    stats: SyncStats,
    batch: Vec<SyncItem>,
    /// Items sent or in `batch` (the index of the next one).
    count: usize,
    last_send: Instant,
    disks: Disks,
    /// Items whose contents must be read, by index.
    pairs: Vec<(usize, [PathBuf; 2], u64)>,
}

fn kind_of(meta: &fs::Metadata) -> EntryKind {
    let ft = meta.file_type();
    if ft.is_symlink() {
        EntryKind::Symlink
    } else if ft.is_dir() {
        EntryKind::Dir
    } else if ft.is_file() {
        EntryKind::File
    } else {
        EntryKind::Other
    }
}

fn info_of(meta: &fs::Metadata) -> FileInfo {
    FileInfo {
        kind: kind_of(meta),
        size: if meta.is_file() { meta.len() } else { 0 },
        modified: meta.modified().ok(),
    }
}

impl Walker {
    fn stopping(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn run(mut self, roots: [PathBuf; 2]) {
        let metas = [fs::metadata(&roots[0]), fs::metadata(&roots[1])];
        match metas {
            [Ok(a), Ok(b)] if a.is_dir() && b.is_dir() => {
                let disks = [self.disks.id(&a), self.disks.id(&b)];
                self.walk(Node {
                    paths: roots,
                    exists: [true, true],
                    disks,
                    rel: String::new(),
                });
            }
            _ => self.stats.errors += 1,
        }
        self.send();
        self.read_contents();
        let _ = self.tx.send(Msg::Done(self.stats));
    }

    /// Depth first, in name order: the files of a folder come before
    /// what is inside its sub-folders.
    fn walk(&mut self, root: Node) {
        let mut stack = vec![root];
        while let Some(node) = stack.pop() {
            if self.stopping() || self.stats.truncated {
                return;
            }
            let mut sub = self.folder(&node);
            sub.reverse();
            stack.extend(sub);
            if self.stats.files >= MAX_FILES {
                self.stats.truncated = true;
            }
            if self.last_send.elapsed() >= SEND_EVERY {
                self.send();
            }
        }
    }

    /// The entries of `dir`, or `None` when it cannot be listed.
    fn list(&mut self, dir: &Path) -> Option<Vec<Child>> {
        let rd = fs::read_dir(dir).ok()?;
        let mut out = Vec::new();
        for de in rd {
            let de = de.ok()?;
            // Not following links; on Unix this has the disk too.
            let meta = de.metadata().ok()?;
            let os = de.file_name();
            let name = os.to_string_lossy().into_owned();
            if !self.show_hidden && entry::is_hidden(&name, &meta) {
                continue;
            }
            out.push(Child { name, os, meta });
        }
        Some(out)
    }

    /// Compare the folder `node`; returns its sub-folders to look into,
    /// in name order.
    fn folder(&mut self, node: &Node) -> Vec<Node> {
        let mut lists: [Vec<Child>; 2] = [Vec::new(), Vec::new()];
        for (side, list) in lists.iter_mut().enumerate() {
            if node.exists[side] {
                match self.list(&node.paths[side]) {
                    Some(l) => *list = l,
                    None => {
                        // Leave the folder out on both sides: its files
                        // would look missing on the other.
                        self.stats.errors += 1;
                        return Vec::new();
                    }
                }
            }
        }
        let [left, right] = lists;
        let mut pairs: Vec<[Option<Child>; 2]> = Vec::new();
        let mut index: HashMap<String, usize> = HashMap::new();
        for (side, list) in [(0, left), (1, right)] {
            for child in list {
                let key = name_key(&child.name, self.fold).into_owned();
                match index.get(&key) {
                    Some(&i) if pairs[i][side].is_none() => pairs[i][side] = Some(child),
                    Some(_) => {} // Two names the same when folded: keep the first.
                    None => {
                        index.insert(key, pairs.len());
                        let mut p = [None, None];
                        p[side] = Some(child);
                        pairs.push(p);
                    }
                }
            }
        }
        let display = |p: &[Option<Child>; 2]| -> String {
            p[0].as_ref()
                .or(p[1].as_ref())
                .map(|c| c.name.clone())
                .unwrap_or_default()
        };
        pairs.sort_by(|a, b| natural_cmp(&display(a), &display(b)));

        let mut sub = Vec::new();
        for pair in pairs {
            let name = display(&pair);
            let rel = if node.rel.is_empty() {
                name
            } else {
                format!("{}/{name}", node.rel)
            };
            let os = |s: usize| {
                pair[s]
                    .as_ref()
                    .or(pair[1 - s].as_ref())
                    .map(|c| c.os.clone())
            };
            let paths = [0, 1].map(|s| node.paths[s].join(os(s).unwrap_or_default()));
            let kinds = [0, 1].map(|s| pair[s].as_ref().map(|c| kind_of(&c.meta)));
            let files = kinds
                .iter()
                .filter(|k| **k == Some(EntryKind::File))
                .count();
            self.stats.files += files as u64;
            match kinds {
                [Some(EntryKind::Dir), Some(EntryKind::Dir)]
                | [Some(EntryKind::Dir), None]
                | [None, Some(EntryKind::Dir)] => {
                    if let Some(disks) = self.enter(node, &pair, &paths) {
                        sub.push(Node {
                            paths,
                            exists: kinds.map(|k| k.is_some()),
                            disks,
                            rel,
                        });
                    }
                }
                [Some(EntryKind::File), Some(EntryKind::File)] => {
                    let info = [0, 1].map(|s| pair[s].as_ref().map(|c| info_of(&c.meta)));
                    if let (Some(a), Some(b)) = (info[0], info[1]) {
                        if let Some(state) = self.compare_files(a, b) {
                            if state == SyncState::Checking {
                                self.pairs.push((self.count, paths.clone(), a.size));
                            }
                            self.push(rel, paths, info, state);
                        }
                    }
                }
                [Some(EntryKind::File), None] | [None, Some(EntryKind::File)] => {
                    let side = usize::from(kinds[0].is_none());
                    let info = [0, 1].map(|s| pair[s].as_ref().map(|c| info_of(&c.meta)));
                    self.push(rel, paths, info, SyncState::Only(side));
                }
                [Some(a), Some(b)] if a != b => {
                    let info = [0, 1].map(|s| pair[s].as_ref().map(|c| info_of(&c.meta)));
                    self.push(rel, paths, info, SyncState::KindDiffers);
                }
                _ => self.stats.links += 1,
            }
        }
        sub
    }

    /// Whether to look into the sub-folder `pair` (at `paths`) of `node`:
    /// on each side where it is, it must be on the same disk, not on a
    /// system file system and not only in the cloud. Returns its disks.
    fn enter(
        &mut self,
        node: &Node,
        pair: &[Option<Child>; 2],
        paths: &[PathBuf; 2],
    ) -> Option<[u64; 2]> {
        let mut disks = node.disks;
        for side in 0..2 {
            let Some(c) = &pair[side] else {
                continue;
            };
            if content::is_cloud_placeholder(&c.meta) {
                self.stats.cloud += 1;
                return None;
            }
            let here = self.disks.id(&c.meta);
            if !self.disks.same(node.disks[side], here, &paths[side]) {
                if volume::is_system(&paths[side]) {
                    self.stats.system += 1;
                } else {
                    self.stats.other_disks += 1;
                }
                return None;
            }
            disks[side] = here;
        }
        Some(disks)
    }

    /// How two files of the same path differ, `None` when they count as
    /// the same.
    fn compare_files(&self, a: FileInfo, b: FileInfo) -> Option<SyncState> {
        let newer = newer_side(&[Some(a), Some(b)]);
        let by_size =
            || (a.size != b.size).then(|| newer.map_or(SyncState::Differs, SyncState::Newer));
        match self.mode {
            CompareMode::Time => match newer {
                Some(n) => Some(SyncState::Newer(n)),
                None => by_size(),
            },
            CompareMode::Name | CompareMode::Size => by_size(),
            CompareMode::Content => {
                if a.size != b.size {
                    by_size()
                } else if a.size == 0 {
                    None
                } else {
                    Some(SyncState::Checking)
                }
            }
        }
    }

    fn push(
        &mut self,
        rel: String,
        paths: [PathBuf; 2],
        info: [Option<FileInfo>; 2],
        state: SyncState,
    ) {
        self.batch.push(SyncItem {
            rel,
            paths,
            info,
            state,
            selected: false,
        });
        self.count += 1;
    }

    fn send(&mut self) {
        self.last_send = Instant::now();
        let items = std::mem::take(&mut self.batch);
        if self.tx.send(Msg::Items(items, self.stats)).is_err() {
            // The list was closed.
            self.cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Read the contents of same-size files, in list order.
    fn read_contents(&mut self) {
        let pairs = std::mem::take(&mut self.pairs);
        let total: u64 = pairs.iter().map(|p| p.2).sum();
        if pairs.is_empty() {
            return;
        }
        let _ = self.tx.send(Msg::Total(total));
        let mut buf = vec![0u8; 2 * compare::CHUNK];
        for (index, paths, _) in pairs {
            if self.stopping() {
                return;
            }
            let same = self.same(&paths, &mut buf);
            if self.tx.send(Msg::Checked { index, same }).is_err() {
                return;
            }
        }
    }

    fn same(&self, paths: &[PathBuf; 2], buf: &mut [u8]) -> Option<bool> {
        let open = |p: &Path| {
            let (dir, _) = fsat::split(p)?;
            compare::open_to_compare(&dir, p)
        };
        let mut a = open(&paths[0]).ok()?;
        let mut b = open(&paths[1]).ok()?;
        let tx = &self.tx;
        compare::same_streams(
            &mut a,
            &mut b,
            &self.cancel,
            &mut |n| {
                let _ = tx.send(Msg::Bytes(n));
            },
            buf,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    fn tempdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "wfiler-sync-{tag}-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("L")).unwrap();
        fs::create_dir_all(d.join("R")).unwrap();
        d
    }

    fn write(path: &Path, body: &str, secs: u64) {
        if let Some(p) = path.parent() {
            fs::create_dir_all(p).unwrap();
        }
        fs::write(path, body).unwrap();
        let f = fs::File::options().write(true).open(path).unwrap();
        f.set_modified(UNIX_EPOCH + Duration::from_secs(secs))
            .unwrap();
    }

    fn run(d: &Path, mode: CompareMode, hidden: bool) -> FolderSync {
        let mut s = FolderSync::start_with(mode, [d.join("L"), d.join("R")], hidden, 0, false);
        s.wait();
        s
    }

    fn listed(s: &FolderSync) -> Vec<(String, &'static str, bool)> {
        s.shown()
            .map(|i| (i.rel.clone(), i.symbol(s.from()), i.selected))
            .collect()
    }

    #[test]
    fn walks_sub_folders_and_selects_what_to_copy() {
        let d = tempdir("walk");
        let (l, r) = (d.join("L"), d.join("R"));
        write(&l.join("same.txt"), "x", 1000);
        write(&r.join("same.txt"), "x", 1000);
        write(&l.join("a/new.txt"), "n", 1000);
        write(&l.join("a/b/newer.txt"), "new", 5000);
        write(&r.join("a/b/newer.txt"), "old", 1000);
        write(&l.join("a/b/older.txt"), "old", 1000);
        write(&r.join("a/b/older.txt"), "new", 5000);
        write(&r.join("a/right.txt"), "r", 1000);
        write(&l.join("onlyleft/deep/f.txt"), "f", 1000);
        write(&l.join("sz.txt"), "long", 1000);
        write(&r.join("sz.txt"), "s", 1000);
        let s = run(&d, CompareMode::Time, false);
        assert_eq!(
            listed(&s),
            vec![
                ("sz.txt".into(), "~", false),
                ("a/new.txt".into(), "+", true),
                ("a/right.txt".into(), "-", false),
                ("a/b/newer.txt".into(), ">", true),
                ("a/b/older.txt".into(), "<", false),
                ("onlyleft/deep/f.txt".into(), "+", true),
            ]
        );
        let sel = s.selection();
        assert_eq!((sel.files, sel.replace, sel.replace_newer), (3, 1, 0));
        let copies = s.copies();
        assert_eq!(copies[0].dst, r.join("a/new.txt"));
        assert!(!copies[0].replace);
        assert_eq!(copies[2].dst, r.join("onlyleft/deep/f.txt"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn flip_and_toggle() {
        let d = tempdir("flip");
        let (l, r) = (d.join("L"), d.join("R"));
        write(&l.join("n.txt"), "new", 5000);
        write(&r.join("n.txt"), "old", 1000);
        write(&r.join("only.txt"), "o", 1000);
        let mut s = run(&d, CompareMode::Time, false);
        assert_eq!(
            listed(&s),
            vec![("n.txt".into(), ">", true), ("only.txt".into(), "-", false)]
        );
        // Only on the other side: cannot be selected.
        s.move_cursor(1);
        assert!(!s.toggle());
        s.flip();
        assert_eq!(
            listed(&s),
            vec![("n.txt".into(), "<", false), ("only.txt".into(), "+", true)]
        );
        // "all" leaves out what would replace a newer file.
        s.toggle_all();
        assert_eq!(s.selection().files, 0);
        s.toggle_all();
        assert_eq!(
            listed(&s),
            vec![("n.txt".into(), "<", false), ("only.txt".into(), "+", true)]
        );
        // One by one it can be chosen, and it is counted.
        s.cursor_top();
        assert!(s.toggle());
        assert_eq!(s.selection().replace_newer, 1);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn contents_of_same_size_files() {
        let d = tempdir("content");
        let (l, r) = (d.join("L"), d.join("R"));
        write(&l.join("x/same.bin"), "abcd", 5000);
        write(&r.join("x/same.bin"), "abcd", 1000);
        write(&l.join("x/diff.bin"), "abcd", 1000);
        write(&r.join("x/diff.bin"), "abce", 1000);
        let s = run(&d, CompareMode::Content, false);
        assert_eq!(listed(&s), vec![("x/diff.bin".into(), "~", false)]);
        // By time, the same file counts as newer.
        let s = run(&d, CompareMode::Time, false);
        assert_eq!(listed(&s), vec![("x/same.bin".into(), ">", true)]);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn hidden_and_kind_differences() {
        let d = tempdir("hidden");
        let (l, r) = (d.join("L"), d.join("R"));
        write(&l.join(".secret"), "s", 1000);
        write(&l.join("thing"), "file", 1000);
        fs::create_dir_all(r.join("thing")).unwrap();
        let s = run(&d, CompareMode::Time, false);
        assert_eq!(listed(&s), vec![("thing".into(), "!", false)]);
        let mut s = run(&d, CompareMode::Time, true);
        assert_eq!(
            listed(&s),
            vec![(".secret".into(), "+", true), ("thing".into(), "!", false)]
        );
        s.cursor_bottom();
        assert!(!s.toggle());
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn links_are_not_followed() {
        let d = tempdir("links");
        let l = d.join("L");
        write(&d.join("outside/secret.txt"), "s", 1000);
        std::os::unix::fs::symlink(d.join("outside"), l.join("dirlink")).unwrap();
        std::os::unix::fs::symlink(d.join("outside/secret.txt"), l.join("filelink")).unwrap();
        let s = run(&d, CompareMode::Time, false);
        assert_eq!(s.shown_count(), 0);
        assert_eq!(s.stats().links, 2);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn folded_names_match() {
        let d = tempdir("fold");
        let (l, r) = (d.join("L"), d.join("R"));
        write(&l.join("Dir/File.txt"), "a", 1000);
        write(&r.join("dir/file.txt"), "a", 1000);
        let mut s = FolderSync::start_with(CompareMode::Time, [l, r.clone()], false, 0, true);
        s.wait();
        assert_eq!(s.shown_count(), 0);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn swap_exchanges_sides() {
        let d = tempdir("swap");
        let (l, r) = (d.join("L"), d.join("R"));
        write(&l.join("a.txt"), "a", 1000);
        let mut s = run(&d, CompareMode::Time, false);
        s.swap();
        assert_eq!(s.roots(), &[r.clone(), l.clone()]);
        assert_eq!(s.from(), 1);
        assert_eq!(listed(&s), vec![("a.txt".into(), "+", true)]);
        assert_eq!(s.copies()[0].dst, r.join("a.txt"));
        let _ = fs::remove_dir_all(&d);
    }
}
