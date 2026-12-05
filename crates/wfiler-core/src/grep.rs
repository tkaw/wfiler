//! Searching the contents of files (grep).
//!
//! [`Grep::start`] looks through the files under one or more folders on a
//! background thread and sends back the matching lines as it finds them,
//! so the screen never stalls and the search can be stopped at any time.
//! The query follows the same rules as the file name search ([`Matcher`]:
//! substring or wildcards, smart case, full / half width, hiragana /
//! katakana), applied to each line.
//!
//! The search takes the same care as the preview:
//!
//! - links (symbolic links, Windows junctions) are never followed, so the
//!   search cannot loop or wander outside the folders it was given;
//! - FIFOs, devices and other special files are never opened (they could
//!   block), nor are cloud files and folders that are not on this
//!   computer (OneDrive "online-only" on Windows, iCloud Drive and other
//!   "dataless" files on macOS): reading them would download them;
//! - binary files are skipped, and so are files over
//!   [`GrepSettings::max_file_bytes`];
//! - hidden files and folders are skipped unless the pane shows them;
//! - the search stops after [`GrepSettings::max_hits`] matching lines;
//! - it stays on the disk it started on: another disk, a network share or
//!   a USB stick mounted inside the folder is skipped (and counted) unless
//!   [`GrepSettings::cross_filesystems`] is set or the user asks for it
//!   ([`GrepCommand::Wider`]); kernel and system file systems (`/proc`,
//!   `/sys`, automount points, ...) are always skipped.
//!
//! Text is decoded like the preview does (UTF-8, UTF-16, Shift_JIS,
//! EUC-JP, ISO-2022-JP). Lines and paths are kept as found: front ends
//! must draw them through [`crate::sanitize`].
//!
//! [`Grep`] is also the state of the results list: the hits, the text that
//! narrows them, and the cursor.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use crate::content;
use crate::dialog::LineInput;
use crate::entry;
use crate::lang::{Lang, Text};
use crate::preview;
use crate::search::Matcher;
use crate::sort::natural_cmp;
use crate::volume::{self, Disks};

/// Files larger than this are skipped by default (MiB).
pub const DEFAULT_MAX_FILE_MIB: u64 = 10;
/// The most that can be configured (MiB).
pub const MAX_FILE_MIB_LIMIT: u64 = 1024;
/// The search stops after this many matching lines by default.
pub const DEFAULT_MAX_HITS: usize = 10_000;
/// The most that can be configured.
pub const MAX_HITS_LIMIT: usize = 1_000_000;
/// How much of a matching line is kept (characters).
pub const LINE_KEEP: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GrepSettings {
    /// Larger files are skipped.
    pub max_file_bytes: u64,
    /// The search stops after this many matching lines.
    pub max_hits: usize,
    /// Also search other disks and network shares mounted inside the
    /// folder (kernel and system file systems are never searched).
    pub cross_filesystems: bool,
}

impl Default for GrepSettings {
    fn default() -> Self {
        GrepSettings {
            max_file_bytes: DEFAULT_MAX_FILE_MIB * 1024 * 1024,
            max_hits: DEFAULT_MAX_HITS,
            cross_filesystems: false,
        }
    }
}

/// One matching line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrepHit {
    /// The file.
    pub path: PathBuf,
    /// The file relative to the folder the search started from, for
    /// display (not sanitized).
    pub rel: String,
    /// Line number, from 1.
    pub line: usize,
    /// The line (its start, when very long; not sanitized).
    pub text: String,
}

/// How far the search got.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct GrepStats {
    /// Files read and searched.
    pub files: u64,
    /// Files skipped as binary.
    pub binary: u64,
    /// Files skipped as too large.
    pub large: u64,
    /// Links not followed, special and online-only files not opened.
    pub skipped: u64,
    /// Files and folders that could not be read.
    pub errors: u64,
    /// Folders (and files) on another disk or network share, not searched.
    pub other_disks: u64,
    /// Folders on kernel and system file systems (`/proc`, ...), not
    /// searched.
    pub system: u64,
    /// The search stopped at the hit limit.
    pub truncated: bool,
}

enum Msg {
    Hits(Vec<GrepHit>, GrepStats),
    Done(GrepStats),
}

/// The query as a line matcher: a wildcard pattern may match anywhere in
/// the line, not only the whole line as it does for names.
pub fn line_matcher(query: &str) -> Option<Matcher> {
    if query.contains(['*', '?']) {
        Matcher::new(&format!("*{query}*"))
    } else {
        Matcher::new(query)
    }
}

/// Something the user can do in the results list, by key or by clicking
/// its hint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GrepCommand {
    /// Go to the file in the active pane (the preview shows the line).
    Open,
    /// Edit the file.
    Edit,
    /// Run the same search again.
    Again,
    /// Search again, this time also on the other disks the search
    /// skipped (offered only then: [`Grep::commands`]).
    Wider,
    /// Stop the search while it runs, otherwise close the list.
    Close,
}

impl GrepCommand {
    pub const ALL: [GrepCommand; 5] = [
        GrepCommand::Open,
        GrepCommand::Edit,
        GrepCommand::Again,
        GrepCommand::Wider,
        GrepCommand::Close,
    ];

    /// The key shown in the hint row. The front end binds these keys.
    pub fn key(self) -> &'static str {
        match self {
            GrepCommand::Open => "Enter",
            GrepCommand::Edit => "F4",
            GrepCommand::Again => "F5",
            GrepCommand::Wider => "F6",
            GrepCommand::Close => "Esc",
        }
    }

    /// The hint label; [`GrepCommand::Close`] says "stop" while the
    /// search runs.
    pub fn label(self, lang: Lang, running: bool) -> &'static str {
        let t = match self {
            GrepCommand::Open => Text::new("go to file", "ファイルへ移動"),
            GrepCommand::Edit => Text::new("edit", "編集"),
            GrepCommand::Again => Text::new("search again", "再検索"),
            GrepCommand::Wider => Text::new("include other disks", "他のディスクも検索"),
            GrepCommand::Close if running => Text::new("stop", "中止"),
            GrepCommand::Close => Text::new("close", "閉じる"),
        };
        t.get(lang)
    }
}

/// A content search and its results list.
pub struct Grep {
    query: String,
    roots: Vec<PathBuf>,
    base: PathBuf,
    show_hidden: bool,
    settings: GrepSettings,
    hits: Vec<GrepHit>,
    stats: GrepStats,
    worker: Option<(Receiver<Msg>, Arc<AtomicBool>)>,
    stopped: bool,
    started: Instant,
    elapsed: Duration,
    /// The text that narrows the list.
    input: LineInput,
    narrow: Option<Matcher>,
    /// Indexes into `hits` of the hits shown, in order.
    shown: Vec<usize>,
    /// Position in `shown`.
    cursor: usize,
    offset: usize,
    height: usize,
}

impl std::fmt::Debug for Grep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Grep")
            .field("query", &self.query)
            .field("roots", &self.roots)
            .field("hits", &self.hits.len())
            .field("running", &self.is_running())
            .finish()
    }
}

impl Grep {
    /// Start searching for `query` in `roots` (folders are searched
    /// through, files are searched themselves). Paths are shown relative
    /// to `base`. `None` for an empty query.
    pub fn start(
        query: &str,
        roots: Vec<PathBuf>,
        base: PathBuf,
        show_hidden: bool,
        settings: GrepSettings,
    ) -> Option<Self> {
        let matcher = line_matcher(query)?;
        let mut grep = Grep {
            query: query.to_string(),
            roots,
            base,
            show_hidden,
            settings,
            hits: Vec::new(),
            stats: GrepStats::default(),
            worker: None,
            stopped: false,
            started: Instant::now(),
            elapsed: Duration::ZERO,
            input: LineInput::default(),
            narrow: None,
            shown: Vec::new(),
            cursor: 0,
            offset: 0,
            height: 1,
        };
        grep.spawn(matcher);
        Some(grep)
    }

    fn spawn(&mut self, matcher: Matcher) {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let job = Walk::new(
            matcher,
            self.base.clone(),
            self.show_hidden,
            self.settings,
            cancel.clone(),
            tx,
        );
        let roots = self.roots.clone();
        let spawned = thread::Builder::new()
            .name("wfiler-grep".into())
            .spawn(move || {
                content::never_download_on_this_thread();
                job.run(roots)
            });
        if spawned.is_ok() {
            self.worker = Some((rx, cancel));
        } else {
            self.stats.errors += 1;
        }
    }

    /// Search again with the same query and places (files may have
    /// changed). The typed narrowing text stays.
    pub fn restart(&mut self) {
        self.stop();
        self.worker = None;
        self.hits.clear();
        self.shown.clear();
        self.cursor = 0;
        self.offset = 0;
        self.stats = GrepStats::default();
        self.stopped = false;
        self.started = Instant::now();
        self.elapsed = Duration::ZERO;
        if let Some(m) = line_matcher(&self.query) {
            self.spawn(m);
        }
    }

    /// Search again, also on other disks and network shares mounted
    /// inside the folders (for this search only).
    pub fn widen(&mut self) {
        self.settings.cross_filesystems = true;
        self.restart();
    }

    /// Whether [`GrepCommand::Wider`] would search anything more: the
    /// search skipped other disks.
    pub fn can_widen(&self) -> bool {
        !self.settings.cross_filesystems && self.stats.other_disks > 0
    }

    /// The commands that apply now, in the order of their hints.
    pub fn commands(&self) -> Vec<GrepCommand> {
        GrepCommand::ALL
            .into_iter()
            .filter(|c| *c != GrepCommand::Wider || self.can_widen())
            .collect()
    }

    /// Whether this search looks for `query` in `roots` the same way.
    pub fn is_same(&self, query: &str, roots: &[PathBuf], show_hidden: bool) -> bool {
        self.query == query && self.roots == roots && self.show_hidden == show_hidden
    }

    /// Collect what the search found since last time. True if anything
    /// changed.
    pub fn poll(&mut self) -> bool {
        let Some((rx, _)) = &self.worker else {
            return false;
        };
        let mut new = Vec::new();
        let mut done = false;
        loop {
            match rx.try_recv() {
                Ok(Msg::Hits(hits, stats)) => {
                    new.extend(hits);
                    self.stats = stats;
                }
                Ok(Msg::Done(stats)) => {
                    self.stats = stats;
                    done = true;
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    done = true;
                    break;
                }
            }
        }
        let changed = done || !new.is_empty();
        for hit in new {
            let i = self.hits.len();
            if self.narrow.as_ref().is_none_or(|m| matches(m, &hit)) {
                self.shown.push(i);
            }
            self.hits.push(hit);
        }
        if done {
            self.worker = None;
            self.elapsed = self.started.elapsed();
        }
        changed
    }

    /// Block until the search ends. For tests.
    pub fn wait(&mut self) {
        while self.worker.is_some() {
            self.poll();
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// Stop the search; what was found so far stays.
    pub fn stop(&mut self) {
        if let Some((_, cancel)) = &self.worker {
            cancel.store(true, Ordering::Relaxed);
            self.stopped = true;
        }
    }

    pub fn is_running(&self) -> bool {
        self.worker.is_some()
    }

    /// The search was stopped by the user before it finished.
    pub fn was_stopped(&self) -> bool {
        self.stopped
    }

    /// How long the search took (so far, while it runs).
    pub fn elapsed(&self) -> Duration {
        if self.is_running() {
            self.started.elapsed()
        } else {
            self.elapsed
        }
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }

    /// The folder paths are shown relative to.
    pub fn base(&self) -> &Path {
        &self.base
    }

    pub fn stats(&self) -> GrepStats {
        self.stats
    }

    pub fn hits(&self) -> &[GrepHit] {
        &self.hits
    }

    pub fn total_count(&self) -> usize {
        self.hits.len()
    }

    pub fn shown_count(&self) -> usize {
        self.shown.len()
    }

    /// The hits that match the narrowing text, in order.
    pub fn shown(&self) -> impl Iterator<Item = &GrepHit> {
        self.shown.iter().map(|&i| &self.hits[i])
    }

    pub fn is_narrowed(&self) -> bool {
        self.narrow.is_some()
    }

    pub fn input(&self) -> &LineInput {
        &self.input
    }

    /// Edit the narrowing text; the list follows. Matched against the
    /// path and the line.
    pub fn edit(&mut self, f: impl FnOnce(&mut LineInput)) {
        let before = self.input.text();
        f(&mut self.input);
        let text = self.input.text();
        if text == before {
            return;
        }
        let keep = self.current_index();
        self.narrow = line_matcher(&text);
        self.shown = match &self.narrow {
            None => (0..self.hits.len()).collect(),
            Some(m) => (0..self.hits.len())
                .filter(|&i| matches(m, &self.hits[i]))
                .collect(),
        };
        self.cursor = keep
            .and_then(|k| self.shown.iter().position(|&i| i == k))
            .unwrap_or(0);
        self.offset = 0;
        self.fix_offset();
    }

    fn current_index(&self) -> Option<usize> {
        self.shown.get(self.cursor).copied()
    }

    /// The hit under the cursor.
    pub fn current(&self) -> Option<&GrepHit> {
        self.current_index().map(|i| &self.hits[i])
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
    /// no hit there.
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

    /// A one-line summary: counts, what was skipped, and whether the
    /// search ran to the end.
    pub fn summary(&self, lang: Lang) -> String {
        let s = self.stats;
        let hits = self.hits.len();
        let files = s.files;
        let mut out = if self.is_running() {
            crate::tr!(
                lang,
                "Searching... {hits} lines in {files} files",
                "検索中… {files} 個のファイルで {hits} 行"
            )
        } else {
            let secs = format!("{:.1}", self.elapsed().as_secs_f64());
            crate::tr!(
                lang,
                "{hits} lines, {files} files searched in {secs}s",
                "{hits} 行が一致（{files} 個のファイルを {secs} 秒で検索）"
            )
        };
        let mut skipped = Vec::new();
        if s.binary > 0 {
            let n = s.binary;
            skipped.push(crate::tr!(lang, "{n} binary", "バイナリ {n}"));
        }
        if s.large > 0 {
            let n = s.large;
            let mib = self.settings.max_file_bytes / (1024 * 1024);
            skipped.push(crate::tr!(lang, "{n} over {mib} MiB", "{mib} MiB 超 {n}"));
        }
        if s.other_disks > 0 {
            let n = s.other_disks;
            skipped.push(crate::tr!(lang, "{n} on other disks", "別のディスク {n}"));
        }
        if s.system > 0 {
            let n = s.system;
            skipped.push(crate::tr!(
                lang,
                "{n} system (/proc etc.)",
                "システム領域 {n}（/proc など）"
            ));
        }
        if s.skipped > 0 {
            let n = s.skipped;
            skipped.push(crate::tr!(lang, "{n} links / special", "リンク・特殊 {n}"));
        }
        if s.errors > 0 {
            let n = s.errors;
            skipped.push(crate::tr!(lang, "{n} unreadable", "読めない {n}"));
        }
        if !skipped.is_empty() {
            let list = skipped.join(", ");
            out.push_str(&crate::tr!(lang, "; skipped: {list}", "／ 対象外: {list}"));
        }
        if s.truncated {
            let n = self.settings.max_hits;
            out.push_str(&crate::tr!(
                lang,
                "; stopped at {n} lines",
                "／ {n} 行で打ち切り"
            ));
        } else if self.stopped && !self.is_running() {
            out.push_str(lang.pick("; stopped", "／ 中止しました"));
        }
        out
    }
}

impl Drop for Grep {
    fn drop(&mut self) {
        self.stop();
    }
}

fn matches(m: &Matcher, hit: &GrepHit) -> bool {
    m.is_match(&hit.rel) || m.is_match(&hit.text)
}

/// The search thread.
struct Walk {
    matcher: Matcher,
    base: PathBuf,
    show_hidden: bool,
    settings: GrepSettings,
    cancel: Arc<AtomicBool>,
    tx: Sender<Msg>,
    stats: GrepStats,
    batch: Vec<GrepHit>,
    found: usize,
    last_send: Instant,
    /// Reused for every file, so that a search does not ask the memory
    /// allocator for two file-sized blocks per file (slow with musl, the
    /// static Linux build, which maps and unmaps large blocks each time).
    buf: Vec<u8>,
    lower: String,
    disks: Disks,
}

/// A file or folder to look at, with the disk of the folder it was found
/// in (`None` for the places the search started from).
type Item = (PathBuf, fs::Metadata, Option<u64>);

/// How often found lines are sent to the screen.
const SEND_EVERY: Duration = Duration::from_millis(50);

impl Walk {
    fn new(
        matcher: Matcher,
        base: PathBuf,
        show_hidden: bool,
        settings: GrepSettings,
        cancel: Arc<AtomicBool>,
        tx: Sender<Msg>,
    ) -> Self {
        Walk {
            matcher,
            base,
            show_hidden,
            settings,
            cancel,
            tx,
            stats: GrepStats::default(),
            batch: Vec::new(),
            found: 0,
            last_send: Instant::now(),
            buf: Vec::new(),
            lower: String::new(),
            disks: Disks::new(),
        }
    }

    fn run(mut self, roots: Vec<PathBuf>) {
        // Depth first, in name order: the stack holds the next items on
        // top.
        let mut stack: Vec<Item> = Vec::new();
        for root in roots.into_iter().rev() {
            match fs::symlink_metadata(&root) {
                Ok(meta) => stack.push((root, meta, None)),
                Err(_) => self.stats.errors += 1,
            }
        }
        while let Some((path, meta, parent)) = stack.pop() {
            if self.stopping() {
                break;
            }
            let ft = meta.file_type();
            // Links, FIFOs, devices, sockets.
            if ft.is_symlink() || !(ft.is_dir() || ft.is_file()) {
                self.stats.skipped += 1;
            } else if let Some(disk) = self.disk(&path, &meta, parent) {
                if ft.is_dir() {
                    // A folder kept only in the cloud: listing it would
                    // download its entries.
                    if content::is_cloud_placeholder(&meta) {
                        self.stats.skipped += 1;
                    } else {
                        self.list(&path, disk, &mut stack);
                    }
                } else {
                    self.file(&path, &meta);
                }
            }
            self.maybe_send(false);
        }
        self.maybe_send(true);
        let _ = self.tx.send(Msg::Done(self.stats));
    }

    fn stopping(&self) -> bool {
        self.cancel.load(Ordering::Relaxed) || self.stats.truncated
    }

    /// The disk `path` is on, or `None` (counted) when it is not to be
    /// searched: on another disk than the folder it is in (unless that is
    /// allowed), or on a system file system. The file system is only
    /// asked about where the disk changes, and for the starting places.
    fn disk(&mut self, path: &Path, meta: &fs::Metadata, parent: Option<u64>) -> Option<u64> {
        let here = self.disks.id(meta);
        if parent.is_some_and(|p| self.disks.same(p, here, path)) {
            return Some(here);
        }
        if volume::is_system(path) {
            self.stats.system += 1;
            return None;
        }
        if parent.is_some() && !self.settings.cross_filesystems {
            self.stats.other_disks += 1;
            return None;
        }
        Some(here)
    }

    /// Push the entries of `dir` (on disk `disk`) on the stack, first
    /// name on top.
    fn list(&mut self, dir: &Path, disk: u64, stack: &mut Vec<Item>) {
        let Ok(rd) = fs::read_dir(dir) else {
            self.stats.errors += 1;
            return;
        };
        let mut items: Vec<(String, PathBuf, fs::Metadata)> = Vec::new();
        // Not following links; on Linux and macOS this has the disk
        // (st_dev) too.
        for de in rd {
            let Ok(de) = de else {
                self.stats.errors += 1;
                continue;
            };
            let Ok(meta) = de.metadata() else {
                self.stats.errors += 1;
                continue;
            };
            let name = de.file_name().to_string_lossy().into_owned();
            if !self.show_hidden && entry::is_hidden(&name, &meta) {
                continue;
            }
            items.push((name, de.path(), meta));
        }
        items.sort_by(|a, b| natural_cmp(&b.0, &a.0));
        stack.extend(items.into_iter().map(|(_, p, m)| (p, m, Some(disk))));
    }

    fn file(&mut self, path: &Path, meta: &fs::Metadata) {
        if content::is_cloud_placeholder(meta) {
            self.stats.skipped += 1;
            return;
        }
        if meta.len() > self.settings.max_file_bytes {
            self.stats.large += 1;
            return;
        }
        if meta.len() == 0 {
            self.stats.files += 1;
            return;
        }
        let mut bytes = std::mem::take(&mut self.buf);
        let read = read(path, self.settings.max_file_bytes, &mut bytes);
        self.read_file(path, &bytes, read);
        self.buf = bytes;
    }

    fn read_file(&mut self, path: &Path, bytes: &[u8], read: std::io::Result<bool>) {
        match read {
            Ok(true) => {}
            Ok(false) => {
                self.stats.skipped += 1;
                return;
            }
            Err(_) => {
                self.stats.errors += 1;
                return;
            }
        };
        if bytes.len() as u64 > self.settings.max_file_bytes {
            // It grew since it was listed.
            self.stats.large += 1;
            return;
        }
        let Some(text) = text_of(bytes) else {
            self.stats.binary += 1;
            return;
        };
        self.stats.files += 1;
        self.search(path, &text);
    }

    fn search(&mut self, path: &Path, text: &str) {
        // Fast path: a plain ASCII query looks through ASCII lines with
        // the standard substring search, on a lower-cased copy when case
        // does not matter (same byte offsets). Lines with other
        // characters go through the matcher, which also normalizes them
        // (a full-width "ＴＯＤＯ" matches "todo").
        let fast = self.matcher.plain_ascii();
        let mut lower = std::mem::take(&mut self.lower);
        let hay = match fast {
            Some((pat, false)) if pat.bytes().any(|b| b.is_ascii_alphabetic()) => {
                lower.clear();
                lower.push_str(text);
                lower.make_ascii_lowercase();
                &lower[..]
            }
            _ => text,
        };
        self.search_in(path, text, hay);
        self.lower = lower;
    }

    /// Search `text`, with `hay` its lower-cased copy when case does not
    /// matter for a plain ASCII query.
    fn search_in(&mut self, path: &Path, text: &str, hay: &str) {
        let fast = self.matcher.plain_ascii();
        // Whether an ASCII line can match at all.
        let anywhere = fast.is_none_or(|(pat, _)| hay.contains(pat));
        if !anywhere && text.is_ascii() {
            return;
        }
        let mut rel: Option<String> = None;
        let mut start = 0;
        for (n, raw) in text.split('\n').enumerate() {
            let at = start;
            start += raw.len() + 1;
            if n % 4096 == 4095 && self.cancel.load(Ordering::Relaxed) {
                return;
            }
            let line = raw.strip_suffix('\r').unwrap_or(raw);
            let hit = match fast {
                Some((pat, _)) if line.is_ascii() => {
                    anywhere && hay[at..at + line.len()].contains(pat)
                }
                _ => self.matcher.is_match(line),
            };
            if !hit {
                continue;
            }
            let rel = rel.get_or_insert_with(|| relative(path, &self.base));
            self.batch.push(GrepHit {
                path: path.to_path_buf(),
                rel: rel.clone(),
                line: n + 1,
                text: keep_start(line),
            });
            self.found += 1;
            if self.found >= self.settings.max_hits {
                self.stats.truncated = true;
                return;
            }
        }
    }

    fn maybe_send(&mut self, force: bool) {
        if !force && self.last_send.elapsed() < SEND_EVERY {
            return;
        }
        self.last_send = Instant::now();
        let hits = std::mem::take(&mut self.batch);
        if self.tx.send(Msg::Hits(hits, self.stats)).is_err() {
            // The list was closed.
            self.cancel.store(true, Ordering::Relaxed);
        }
    }
}

/// `bytes` as text, or `None` when they are binary. Plain UTF-8 (the
/// common case) is used as is; anything else is decoded the way the
/// preview does it.
fn text_of(bytes: &[u8]) -> Option<std::borrow::Cow<'_, str>> {
    use std::borrow::Cow;
    let body = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    // NUL: binary or UTF-16. ESC: maybe ISO-2022-JP.
    if !body.contains(&0) && !body.contains(&0x1B) {
        if let Ok(s) = std::str::from_utf8(body) {
            // Like the preview: binary when over 5% are controls (counted
            // against bytes here, which only matters for odd text).
            let controls = body
                .iter()
                .filter(|&&b| b < 0x20 && !matches!(b, b'\t' | b'\n' | b'\r' | 0x0C) || b == 0x7F)
                .count();
            return (controls * 20 <= body.len()).then_some(Cow::Borrowed(s));
        }
    }
    preview::decode(bytes, false).map(|(s, _)| Cow::Owned(s))
}

/// Read a whole regular file, at most `max + 1` bytes, into `bytes`
/// (emptied first). False when it turned out not to be a regular file
/// (swapped for a FIFO).
fn read(path: &Path, max: u64, bytes: &mut Vec<u8>) -> std::io::Result<bool> {
    bytes.clear();
    let file = content::open_no_block(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Ok(false);
    }
    bytes.reserve(meta.len().min(max) as usize);
    file.take(max + 1).read_to_end(bytes)?;
    Ok(true)
}

fn relative(path: &Path, base: &Path) -> String {
    let p = path.strip_prefix(base).unwrap_or(path);
    p.to_string_lossy().into_owned()
}

/// The start of a long line.
fn keep_start(line: &str) -> String {
    match line.char_indices().nth(LINE_KEEP) {
        Some((i, _)) => format!("{}…", &line[..i]),
        None => line.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(dir: &Path, query: &str, hidden: bool, settings: GrepSettings) -> Grep {
        let mut g = Grep::start(
            query,
            vec![dir.to_path_buf()],
            dir.to_path_buf(),
            hidden,
            settings,
        )
        .unwrap();
        g.wait();
        g
    }

    fn found(g: &Grep) -> Vec<(String, usize)> {
        g.hits()
            .iter()
            .map(|h| (h.rel.replace('\\', "/"), h.line))
            .collect()
    }

    #[test]
    fn finds_lines_in_name_order_and_recurses() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        fs::create_dir(d.join("sub")).unwrap();
        fs::write(d.join("b.txt"), "one\nTODO two\r\nthree todo\n").unwrap();
        fs::write(d.join("a10.txt"), "todo").unwrap();
        fs::write(d.join("a2.txt"), "nothing").unwrap();
        fs::write(d.join("sub/c.md"), "x\ny\nTodo z").unwrap();
        let g = run(d, "todo", false, GrepSettings::default());
        assert_eq!(
            found(&g),
            [
                ("a10.txt".into(), 1),
                ("b.txt".into(), 2),
                ("b.txt".into(), 3),
                ("sub/c.md".into(), 3)
            ]
        );
        assert_eq!(g.hits()[1].text, "TODO two");
        assert_eq!(g.stats().files, 4);
        // Smart case.
        let g = run(d, "TODO", false, GrepSettings::default());
        assert_eq!(found(&g), [("b.txt".into(), 2)]);
        // A wildcard matches anywhere in the line.
        let g = run(d, "t?o", false, GrepSettings::default());
        assert_eq!(found(&g), [("b.txt".into(), 2)]);
    }

    fn walk(cross: bool) -> Walk {
        let settings = GrepSettings {
            cross_filesystems: cross,
            ..GrepSettings::default()
        };
        let (tx, _) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        Walk::new(
            Matcher::new("x").unwrap(),
            PathBuf::new(),
            false,
            settings,
            cancel,
            tx,
        )
    }

    #[test]
    fn stays_on_the_disk_it_started_on() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let meta = fs::symlink_metadata(d).unwrap();
        let mut w = walk(false);
        let disk = w.disks.id(&meta);
        // A starting place, and a folder on the same disk.
        assert_eq!(w.disk(d, &meta, None), Some(disk));
        assert_eq!(w.disk(d, &meta, Some(disk)), Some(disk));
        // Found in a folder on another disk (a mount point inside it).
        let other = disk.wrapping_add(1);
        if cfg!(unix) {
            assert_eq!(w.disk(d, &meta, Some(other)), None);
            assert_eq!(w.stats.other_disks, 1);
            // Allowed by the setting (or F6).
            let mut w = walk(true);
            assert_eq!(w.disk(d, &meta, Some(other)), Some(disk));
            assert_eq!(w.stats.other_disks, 0);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn never_searches_proc_and_sys() {
        let Ok(meta) = fs::symlink_metadata("/proc") else {
            return;
        };
        for cross in [false, true] {
            let mut w = walk(cross);
            let other = w.disks.id(&meta).wrapping_add(1);
            assert_eq!(w.disk(Path::new("/proc"), &meta, Some(other)), None);
            // Not even when the search starts there.
            assert_eq!(w.disk(Path::new("/proc"), &meta, None), None);
            assert_eq!(w.stats.system, 2);
            assert_eq!(w.stats.other_disks, 0);
        }
        // The whole search.
        let g = run(Path::new("/proc"), "x", false, GrepSettings::default());
        assert_eq!(g.stats().system, 1);
        assert_eq!(g.stats().files, 0);
        assert!(g.summary(Lang::En).contains("1 system (/proc etc.)"));
        assert!(!g.can_widen());
    }

    /// /dev usually has /dev/shm (tmpfs, another disk) and /dev/pts
    /// (devpts, a system file system) mounted in it.
    #[cfg(target_os = "linux")]
    #[test]
    fn skips_mounts_inside_the_folder() {
        use std::os::unix::fs::MetadataExt;
        let dev = |p: &str| fs::symlink_metadata(p).map(|m| m.dev()).ok();
        let Some(top) = dev("/dev") else {
            return;
        };
        let shm = dev("/dev/shm").is_some_and(|d| d != top);
        let pts = dev("/dev/pts").is_some_and(|d| d != top);
        let mut g = run(
            Path::new("/dev"),
            "wfiler-no-such-text",
            true,
            GrepSettings::default(),
        );
        if shm {
            assert!(g.stats().other_disks >= 1);
            assert!(g.can_widen());
            assert!(g.commands().contains(&GrepCommand::Wider));
            assert!(g.summary(Lang::Ja).contains("別のディスク"));
            g.widen();
            g.wait();
            assert_eq!(g.stats().other_disks, 0);
            assert!(!g.can_widen());
        } else {
            assert!(!g.commands().contains(&GrepCommand::Wider));
        }
        if pts {
            assert!(g.stats().system >= 1);
        }
    }

    #[test]
    fn japanese_text_and_encodings() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        fs::write(d.join("u8.txt"), "ファイルの検索\n").unwrap();
        // "ファイル" in Shift_JIS.
        fs::write(d.join("sjis.txt"), b"\x83t\x83@\x83C\x83\x8b\r\n").unwrap();
        let mut utf16 = vec![0xFF, 0xFE];
        for u in "ﾌｧｲﾙ".encode_utf16() {
            utf16.extend(u.to_le_bytes());
        }
        fs::write(d.join("u16.txt"), utf16).unwrap();
        let g = run(d, "ふぁいる", false, GrepSettings::default());
        let mut names: Vec<_> = found(&g).into_iter().map(|(n, _)| n).collect();
        names.sort();
        assert_eq!(names, ["sjis.txt", "u16.txt", "u8.txt"]);
    }

    #[test]
    fn skips_binary_large_and_hidden() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        fs::write(d.join("bin"), b"key\0\x01\x02").unwrap();
        fs::write(d.join("big.txt"), "key\n".repeat(400)).unwrap();
        fs::write(d.join(".hidden"), "key").unwrap();
        fs::create_dir(d.join(".git")).unwrap();
        fs::write(d.join(".git/config"), "key").unwrap();
        fs::write(d.join("ok.txt"), "key").unwrap();
        let small = GrepSettings {
            max_file_bytes: 1000,
            ..GrepSettings::default()
        };
        let g = run(d, "key", false, small);
        assert_eq!(found(&g), [("ok.txt".into(), 1)]);
        let s = g.stats();
        assert_eq!((s.binary, s.large), (1, 1));
        let g = run(d, "key", true, small);
        let mut names: Vec<_> = found(&g).into_iter().map(|(n, _)| n).collect();
        names.sort();
        assert_eq!(names, [".git/config", ".hidden", "ok.txt"]);
    }

    #[test]
    fn stops_at_the_hit_limit() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("a"), "x\n".repeat(50)).unwrap();
        fs::write(tmp.path().join("b"), "x\n").unwrap();
        let g = run(
            tmp.path(),
            "x",
            false,
            GrepSettings {
                max_hits: 10,
                ..GrepSettings::default()
            },
        );
        assert_eq!(g.total_count(), 10);
        assert!(g.stats().truncated);
        assert!(g.summary(Lang::En).contains("stopped at 10"));
    }

    #[cfg(unix)]
    #[test]
    fn links_and_fifos_are_not_followed() {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("secret"), "key").unwrap();
        let d = tmp.path();
        std::os::unix::fs::symlink(outside.path(), d.join("dirlink")).unwrap();
        std::os::unix::fs::symlink(outside.path().join("secret"), d.join("filelink")).unwrap();
        // A loop.
        std::os::unix::fs::symlink(d, d.join("self")).unwrap();
        let fifo = std::process::Command::new("mkfifo")
            .arg(d.join("fifo"))
            .status()
            .is_ok_and(|s| s.success());
        fs::write(d.join("ok"), "key").unwrap();
        let g = run(d, "key", false, GrepSettings::default());
        assert_eq!(found(&g), [("ok".into(), 1)]);
        assert_eq!(g.stats().skipped, 3 + u64::from(fifo));
    }

    /// A junction is how a folder leads to another volume on Windows (a
    /// mount folder is one too): never followed, so the search stays on
    /// its drive.
    #[cfg(windows)]
    #[test]
    fn junctions_are_not_followed() {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        fs::write(outside.path().join("secret"), "key").unwrap();
        let d = tmp.path();
        let made = std::process::Command::new("cmd")
            .arg("/C")
            .arg("mklink")
            .arg("/J")
            .arg(d.join("junction"))
            .arg(outside.path())
            .output()
            .is_ok_and(|o| o.status.success());
        assert!(made);
        assert!(d.join("junction").join("secret").exists());
        fs::write(d.join("ok"), "key").unwrap();
        let g = run(d, "key", false, GrepSettings::default());
        assert_eq!(found(&g), [("ok".into(), 1)]);
        assert_eq!(g.stats().skipped, 1);
        assert_eq!(g.stats().other_disks, 0);
    }

    #[test]
    fn narrowing_and_cursor() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        fs::write(d.join("a.rs"), "fn main\nfn other\n").unwrap();
        fs::write(d.join("b.txt"), "fn text\n").unwrap();
        let mut g = run(d, "fn", false, GrepSettings::default());
        assert_eq!(g.shown_count(), 3);
        g.move_cursor(1);
        assert_eq!(g.current().unwrap().text, "fn other");
        g.edit(|i| {
            for c in ".rs".chars() {
                i.insert(c)
            }
        });
        assert_eq!(g.shown_count(), 2);
        // The cursor stays on the same hit.
        assert_eq!(g.current().unwrap().text, "fn other");
        g.edit(LineInput::clear_to_start);
        assert_eq!(g.shown_count(), 3);
        g.edit(|i| i.insert('m'));
        assert_eq!(g.current().unwrap().text, "fn main");
        g.restart();
        g.wait();
        assert_eq!(g.shown_count(), 1);
        assert_eq!(g.total_count(), 3);
    }

    #[test]
    fn fast_path_agrees_with_the_matcher() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        fs::write(d.join("a"), "plain todo\nＴＯＤＯ wide\nnone\nTodo\tx\n").unwrap();
        fs::write(d.join("b"), "only ascii TODO\n").unwrap();
        fs::write(d.join("c"), "nothing here\n").unwrap();
        fs::write(d.join("ctl"), "\x01\x02\x03\x04todo").unwrap();
        let g = run(d, "todo", false, GrepSettings::default());
        assert_eq!(
            found(&g),
            [
                ("a".into(), 1),
                ("a".into(), 2),
                ("a".into(), 4),
                ("b".into(), 1)
            ]
        );
        assert_eq!(g.stats().binary, 1);
        let g = run(d, "TODO", false, GrepSettings::default());
        assert_eq!(found(&g), [("a".into(), 2), ("b".into(), 1)]);
    }

    #[test]
    fn long_lines_are_cut() {
        let line = "あ".repeat(LINE_KEEP + 10);
        let kept = keep_start(&line);
        assert_eq!(kept.chars().count(), LINE_KEEP + 1);
        assert!(kept.ends_with('…'));
        assert_eq!(keep_start("short"), "short");
    }

    #[test]
    fn marked_files_and_folders_as_roots() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        fs::create_dir(d.join("in")).unwrap();
        fs::create_dir(d.join("out")).unwrap();
        fs::write(d.join("in/x"), "key").unwrap();
        fs::write(d.join("out/x"), "key").unwrap();
        fs::write(d.join("f"), "key").unwrap();
        let mut g = Grep::start(
            "key",
            vec![d.join("f"), d.join("in")],
            d.to_path_buf(),
            false,
            GrepSettings::default(),
        )
        .unwrap();
        g.wait();
        assert_eq!(found(&g), [("f".into(), 1), ("in/x".into(), 1)]);
    }
}
