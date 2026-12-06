//! Compare the folders open in the two panes.
//!
//! Entries are matched by name (ignoring case on Windows and macOS, like
//! their file systems do) and each side gets a [`Diff`] per entry that is
//! not the same as on the other side. Only the folders themselves are
//! compared, not what is inside their sub-folders.
//!
//! The entries worth copying to the other side (those only on this side,
//! newer here, or different) are what [`crate::Filer`] marks, so a
//! comparison followed by copy brings the other side up to date.
//!
//! Comparing contents reads files in a background thread, never through
//! a link, and never reads files that are only in the cloud (OneDrive,
//! iCloud): those are counted as not checked rather than downloaded.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime};

use unicode_normalization::UnicodeNormalization;

use crate::content;
use crate::entry::{Entry, EntryKind};
use crate::fsat::Dir;
use crate::lang::Lang;
use crate::tr;

/// What to look at when two entries have the same name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareMode {
    /// Only whether a name is on both sides.
    Name,
    /// Also which side was modified later.
    Time,
    /// Also whether the sizes differ.
    Size,
    /// Also whether the contents differ (files of the same size are read).
    Content,
}

impl CompareMode {
    /// The mode for a compare menu key.
    pub fn from_key(key: char) -> Option<Self> {
        match key {
            'n' => Some(CompareMode::Name),
            't' => Some(CompareMode::Time),
            's' => Some(CompareMode::Size),
            'c' => Some(CompareMode::Content),
            _ => None,
        }
    }

    pub fn describe(self, lang: Lang) -> &'static str {
        match self {
            CompareMode::Name => lang.pick("name", "名前"),
            CompareMode::Time => lang.pick("time", "日時"),
            CompareMode::Size => lang.pick("size", "サイズ"),
            CompareMode::Content => lang.pick("content", "内容"),
        }
    }
}

/// How an entry on one side differs from the other side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Diff {
    /// No entry of this name on the other side.
    OnlyHere,
    /// Modified later than the one on the other side.
    Newer,
    /// Modified earlier than the one on the other side.
    Older,
    /// Different size or contents.
    Differs,
    /// A file on one side, a folder (or a link) on the other.
    KindDiffers,
    /// The contents could not be compared (only in the cloud, unreadable,
    /// or the comparison was stopped).
    Unchecked,
}

impl Diff {
    /// Whether the entry gets marked: it is worth copying to the other
    /// side.
    pub fn is_marked(self) -> bool {
        matches!(self, Diff::OnlyHere | Diff::Newer | Diff::Differs)
    }

    /// One character for the list, before the name.
    pub fn symbol(self) -> &'static str {
        match self {
            Diff::OnlyHere => "+",
            Diff::Newer => ">",
            Diff::Older => "<",
            Diff::Differs | Diff::KindDiffers => "~",
            Diff::Unchecked => "?",
        }
    }
}

/// Modification times this close count as the same: FAT and exFAT drives
/// (USB sticks, SD cards) keep times in 2-second steps.
const TIME_SLACK: Duration = Duration::from_secs(2);

/// Whether names that differ only in case (and, on macOS, in Unicode
/// composition) are the same file on this system.
pub(crate) const FOLD_NAMES: bool = cfg!(any(windows, target_os = "macos"));

/// The name used to match entries across the panes.
pub(crate) fn name_key(name: &str, fold: bool) -> Cow<'_, str> {
    if fold {
        Cow::Owned(name.nfc().collect::<String>().to_lowercase())
    } else {
        Cow::Borrowed(name)
    }
}

/// Counts of what a comparison found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CompareStats {
    /// Entries only on the left / right side.
    pub only: [usize; 2],
    /// Entries newer on the left / right side.
    pub newer: [usize; 2],
    /// Pairs of entries with different size, contents or kind.
    pub differ: usize,
    /// Pairs whose contents could not be compared.
    pub unchecked: usize,
}

impl CompareStats {
    pub fn is_same(&self) -> bool {
        *self == CompareStats::default()
    }
}

/// A pair of same-size files whose contents still have to be read.
#[derive(Debug, Clone)]
struct Pair {
    paths: [PathBuf; 2],
    size: u64,
}

/// The result of comparing the two panes' folders.
#[derive(Debug)]
pub struct Comparison {
    mode: CompareMode,
    dirs: [PathBuf; 2],
    /// [`crate::Pane::generation`] of each side when compared: a listing
    /// read again makes the result stale.
    pub(crate) generations: [u64; 2],
    diffs: [HashMap<PathBuf, Diff>; 2],
    stats: CompareStats,
    worker: Option<Worker>,
    /// Bytes of file contents compared so far, and in all.
    done_bytes: u64,
    total_bytes: u64,
    /// Content pairs not compared yet.
    pending: usize,
    stopped: bool,
}

#[derive(Debug)]
struct Worker {
    rx: Receiver<Message>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Debug)]
enum Message {
    /// Bytes of one file read (on each side) since the last message.
    Progress(u64),
    Result {
        paths: [PathBuf; 2],
        same: Option<bool>,
    },
}

impl Comparison {
    /// Compare the entries `left` and `right` (the `..` entry is ignored)
    /// of the folders `dirs`. In [`CompareMode::Content`] files of the
    /// same size are read in a background thread; see [`Comparison::poll`].
    pub fn start<'a>(
        mode: CompareMode,
        dirs: [PathBuf; 2],
        generations: [u64; 2],
        left: impl IntoIterator<Item = &'a Entry>,
        right: impl IntoIterator<Item = &'a Entry>,
    ) -> Self {
        Self::start_with(mode, dirs, generations, left, right, FOLD_NAMES)
    }

    pub(crate) fn start_with<'a>(
        mode: CompareMode,
        dirs: [PathBuf; 2],
        generations: [u64; 2],
        left: impl IntoIterator<Item = &'a Entry>,
        right: impl IntoIterator<Item = &'a Entry>,
        fold: bool,
    ) -> Self {
        let left: Vec<&Entry> = left
            .into_iter()
            .filter(|e| e.kind != EntryKind::Parent)
            .collect();
        let mut right_by_name: HashMap<Cow<str>, &Entry> = HashMap::new();
        for e in right {
            if e.kind != EntryKind::Parent {
                right_by_name.entry(name_key(&e.name, fold)).or_insert(e);
            }
        }
        let mut c = Comparison {
            mode,
            dirs,
            generations,
            diffs: [HashMap::new(), HashMap::new()],
            stats: CompareStats::default(),
            worker: None,
            done_bytes: 0,
            total_bytes: 0,
            pending: 0,
            stopped: false,
        };
        let mut pairs = Vec::new();
        for l in left {
            match right_by_name.remove(&name_key(&l.name, fold)) {
                None => c.set(0, &l.path, Diff::OnlyHere),
                Some(r) => {
                    if let Some(p) = c.compare_pair(l, r) {
                        pairs.push(p);
                    }
                }
            }
        }
        for r in right_by_name.into_values() {
            c.set(1, &r.path, Diff::OnlyHere);
        }
        if !pairs.is_empty() {
            c.pending = pairs.len();
            c.total_bytes = pairs.iter().map(|p| p.size).sum();
            c.spawn(pairs);
        }
        c
    }

    fn set(&mut self, side: usize, path: &Path, diff: Diff) {
        match diff {
            Diff::OnlyHere => self.stats.only[side] += 1,
            Diff::Newer => self.stats.newer[side] += 1,
            _ => {}
        }
        self.diffs[side].insert(path.to_path_buf(), diff);
    }

    fn set_both(&mut self, paths: [&Path; 2], diff: Diff) {
        match diff {
            Diff::Differs | Diff::KindDiffers => self.stats.differ += 1,
            Diff::Unchecked => self.stats.unchecked += 1,
            _ => {}
        }
        self.set(0, paths[0], diff);
        self.set(1, paths[1], diff);
    }

    /// Compare two entries of the same name; a pair of files whose
    /// contents must be read is returned instead.
    fn compare_pair(&mut self, l: &Entry, r: &Entry) -> Option<Pair> {
        let paths = [l.path.as_path(), r.path.as_path()];
        if self.mode == CompareMode::Name {
            return None;
        }
        if l.kind != r.kind {
            self.set_both(paths, Diff::KindDiffers);
            return None;
        }
        // Folders are only compared by name; links are compared by their
        // own time, never followed or read.
        if l.kind == EntryKind::Dir {
            return None;
        }
        match self.mode {
            CompareMode::Name => None,
            CompareMode::Time => {
                if let (Some(a), Some(b)) = (l.modified, r.modified) {
                    if later(a, b) {
                        self.set(0, paths[0], Diff::Newer);
                        self.set(1, paths[1], Diff::Older);
                    } else if later(b, a) {
                        self.set(0, paths[0], Diff::Older);
                        self.set(1, paths[1], Diff::Newer);
                    }
                }
                None
            }
            CompareMode::Size | CompareMode::Content => {
                if l.kind != EntryKind::File {
                    return None;
                }
                if l.size != r.size {
                    self.set_both(paths, Diff::Differs);
                    None
                } else if self.mode == CompareMode::Content && l.size > 0 {
                    Some(Pair {
                        paths: [l.path.clone(), r.path.clone()],
                        size: l.size,
                    })
                } else {
                    None
                }
            }
        }
    }

    fn spawn(&mut self, pairs: Vec<Pair>) {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let dirs = self.dirs.clone();
        let spawned = thread::Builder::new()
            .name("wfiler-compare".into())
            .spawn(move || {
                content::never_download_on_this_thread();
                let dirs = [Dir::open(&dirs[0]).ok(), Dir::open(&dirs[1]).ok()];
                let mut buf = vec![0u8; 2 * CHUNK];
                for p in pairs {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    let same = match &dirs {
                        [Some(a), Some(b)] => same_contents(&p, [a, b], &stop, &tx, &mut buf),
                        _ => None,
                    };
                    if tx
                        .send(Message::Result {
                            paths: p.paths,
                            same,
                        })
                        .is_err()
                    {
                        return;
                    }
                }
            });
        if spawned.is_ok() {
            self.worker = Some(Worker { rx, cancel });
        } else {
            self.stop();
        }
    }

    /// Collect results from the background thread. Returns the entries
    /// found different since the last call (left and right paths), to
    /// mark them.
    pub fn poll(&mut self) -> Vec<[PathBuf; 2]> {
        let mut found = Vec::new();
        let Some(w) = &self.worker else {
            return found;
        };
        let mut results = Vec::new();
        let mut finished = false;
        loop {
            match w.rx.try_recv() {
                Ok(Message::Progress(n)) => self.done_bytes += n,
                Ok(Message::Result { paths, same }) => results.push((paths, same)),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    finished = true;
                    break;
                }
            }
        }
        for (paths, same) in results {
            self.pending = self.pending.saturating_sub(1);
            match same {
                Some(true) => {}
                Some(false) => {
                    self.set_both([&paths[0], &paths[1]], Diff::Differs);
                    found.push(paths);
                }
                None => self.set_both([&paths[0], &paths[1]], Diff::Unchecked),
            }
        }
        if finished {
            self.worker = None;
            if self.pending > 0 {
                // Stopped half way (or the folders could not be opened).
                self.stats.unchecked += self.pending;
                self.pending = 0;
                self.stopped = true;
            }
        }
        found
    }

    /// Stop reading contents; pairs not compared yet count as unchecked.
    pub fn stop(&mut self) {
        self.worker = None;
        if self.pending > 0 {
            self.stats.unchecked += self.pending;
            self.pending = 0;
            self.stopped = true;
        }
    }

    /// Wait for the background thread to finish. Mainly for tests.
    pub fn wait(&mut self) -> Vec<[PathBuf; 2]> {
        let mut found = Vec::new();
        while self.is_running() {
            found.extend(self.poll());
            thread::sleep(Duration::from_millis(5));
        }
        found
    }

    pub fn is_running(&self) -> bool {
        self.worker.is_some()
    }

    pub fn mode(&self) -> CompareMode {
        self.mode
    }

    pub fn dirs(&self) -> &[PathBuf; 2] {
        &self.dirs
    }

    pub fn stats(&self) -> CompareStats {
        self.stats
    }

    /// How `path`, on side `side` (0 = left, 1 = right), differs from the
    /// other side. `None` when it is the same.
    pub fn diff(&self, side: usize, path: &Path) -> Option<Diff> {
        self.diffs.get(side)?.get(path).copied()
    }

    /// The paths to mark on side `side`.
    pub fn marked(&self, side: usize) -> impl Iterator<Item = &PathBuf> {
        self.diffs[side]
            .iter()
            .filter(|(_, d)| d.is_marked())
            .map(|(p, _)| p)
    }

    /// Exchange the sides (the panes were swapped).
    pub(crate) fn swap(&mut self) {
        self.dirs.swap(0, 1);
        self.generations.swap(0, 1);
        self.diffs.swap(0, 1);
        self.stats.only.swap(0, 1);
        self.stats.newer.swap(0, 1);
    }

    /// Percent of the contents read, while reading.
    pub fn percent(&self) -> Option<u64> {
        self.is_running().then(|| {
            (self.done_bytes * 100)
                .checked_div(self.total_bytes)
                .unwrap_or(0)
        })
    }

    /// One line for the status bar.
    pub fn summary(&self, lang: Lang) -> String {
        let how = self.mode.describe(lang);
        let s = self.stats;
        if let Some(p) = self.percent() {
            return tr!(
                lang,
                "Comparing by {how}... {p}% (Esc to stop)",
                "{how}で比較中… {p}%（Esc で中止）"
            );
        }
        if s.is_same() {
            return tr!(
                lang,
                "Compared by {how}: no differences",
                "{how}で比較: 違いはありません"
            );
        }
        let mut parts = Vec::new();
        let [ol, or] = s.only;
        if ol > 0 {
            parts.push(tr!(lang, "left only {ol}", "左だけ {ol}"));
        }
        if or > 0 {
            parts.push(tr!(lang, "right only {or}", "右だけ {or}"));
        }
        let [nl, nr] = s.newer;
        if nl > 0 {
            parts.push(tr!(lang, "newer on left {nl}", "左が新しい {nl}"));
        }
        if nr > 0 {
            parts.push(tr!(lang, "newer on right {nr}", "右が新しい {nr}"));
        }
        if s.differ > 0 {
            let d = s.differ;
            parts.push(tr!(lang, "different {d}", "違う {d}"));
        }
        if s.unchecked > 0 {
            let u = s.unchecked;
            parts.push(tr!(lang, "not checked {u}", "未確認 {u}"));
        }
        let parts = parts.join(lang.pick(", ", "、"));
        let stopped = if self.stopped {
            lang.pick(" (stopped)", "（中止）")
        } else {
            ""
        };
        tr!(
            lang,
            "Compared by {how}: {parts}{stopped}. Marked what to copy",
            "{how}で比較: {parts}{stopped}。コピーすべき項目をマークしました"
        )
    }
}

/// Whether `a` is later than `b` by more than [`TIME_SLACK`].
pub(crate) fn later(a: SystemTime, b: SystemTime) -> bool {
    a.duration_since(b).is_ok_and(|d| d > TIME_SLACK)
}

/// Bytes read from each file at a time.
pub(crate) const CHUNK: usize = 64 * 1024;

/// Whether the two files of `pair` hold the same bytes. `None` when one
/// could not be read: it is only in the cloud, it is not a regular file
/// (any more), reading failed, or the comparison was stopped.
fn same_contents(
    pair: &Pair,
    dirs: [&Dir; 2],
    stop: &AtomicBool,
    tx: &mpsc::Sender<Message>,
    buf: &mut [u8],
) -> Option<bool> {
    let mut a = open_to_compare(dirs[0], &pair.paths[0]).ok()?;
    let mut b = open_to_compare(dirs[1], &pair.paths[1]).ok()?;
    same_streams(
        &mut a,
        &mut b,
        stop,
        &mut |n| {
            let _ = tx.send(Message::Progress(n));
        },
        buf,
    )
}

/// Open the file `path`, which is in `dir`, to read its contents: never
/// through a link, and never a file that is only in the cloud (asked
/// before opening, since opening may download it, and again after).
pub(crate) fn open_to_compare(dir: &Dir, path: &Path) -> io::Result<File> {
    let meta = std::fs::symlink_metadata(path)?;
    if !meta.is_file() || content::is_cloud_placeholder(&meta) {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let name = path.file_name().unwrap_or(OsStr::new(""));
    let f = dir.open_file(name)?;
    let meta = f.metadata()?;
    if content::is_cloud_placeholder(&meta) {
        return Err(io::ErrorKind::Unsupported.into());
    }
    Ok(f)
}

/// Whether `a` and `b` hold the same bytes, reading both in chunks of
/// [`CHUNK`] (`buf` holds two). `on_bytes` hears how far it got. `None`
/// when reading failed or `stop` was set.
pub(crate) fn same_streams(
    a: &mut File,
    b: &mut File,
    stop: &AtomicBool,
    on_bytes: &mut dyn FnMut(u64),
    buf: &mut [u8],
) -> Option<bool> {
    let (x, y) = buf.split_at_mut(CHUNK);
    loop {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let n = read_full(a, x).ok()?;
        let m = read_full(b, &mut y[..CHUNK]).ok()?;
        on_bytes(n.min(m) as u64);
        if n != m || x[..n] != y[..m] {
            return Some(false);
        }
        if n < CHUNK {
            return Some(true);
        }
    }
}

/// Fill `buf` as far as the file goes.
fn read_full(f: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::UNIX_EPOCH;

    fn entry(dir: &Path, name: &str, kind: EntryKind, size: u64, secs: u64) -> Entry {
        Entry {
            name: name.into(),
            path: dir.join(name),
            kind,
            points_to_dir: kind == EntryKind::Dir,
            size,
            modified: Some(UNIX_EPOCH + Duration::from_secs(secs)),
            hidden: false,
        }
    }

    fn file(dir: &Path, name: &str, size: u64, secs: u64) -> Entry {
        entry(dir, name, EntryKind::File, size, secs)
    }

    fn run(mode: CompareMode, l: &[Entry], r: &[Entry], fold: bool) -> Comparison {
        let dirs = [PathBuf::from("/l"), PathBuf::from("/r")];
        Comparison::start_with(mode, dirs, [0, 0], l, r, fold)
    }

    #[test]
    fn name_only_finds_one_sided_entries() {
        let (l, r) = (Path::new("/l"), Path::new("/r"));
        let left = [
            file(l, "a", 1, 0),
            file(l, "b", 1, 0),
            entry(l, "d", EntryKind::Dir, 0, 0),
        ];
        let right = [file(r, "b", 9, 99), file(r, "c", 1, 0)];
        let c = run(CompareMode::Name, &left, &right, false);
        assert_eq!(c.diff(0, &l.join("a")), Some(Diff::OnlyHere));
        assert_eq!(c.diff(0, &l.join("d")), Some(Diff::OnlyHere));
        assert_eq!(c.diff(0, &l.join("b")), None);
        assert_eq!(c.diff(1, &r.join("b")), None);
        assert_eq!(c.diff(1, &r.join("c")), Some(Diff::OnlyHere));
        assert_eq!(c.stats().only, [2, 1]);
        assert!(!c.is_running());
    }

    #[test]
    fn parent_entry_is_ignored() {
        let left = [entry(Path::new("/"), "..", EntryKind::Parent, 0, 0)];
        let c = run(CompareMode::Name, &left, &[], false);
        assert!(c.stats().is_same());
    }

    #[test]
    fn time_marks_the_newer_side_with_slack() {
        let (l, r) = (Path::new("/l"), Path::new("/r"));
        let left = [
            file(l, "new", 1, 100),
            file(l, "old", 1, 100),
            file(l, "fat", 1, 100),
        ];
        let right = [
            file(r, "new", 1, 50),
            file(r, "old", 1, 200),
            file(r, "fat", 1, 102),
        ];
        let c = run(CompareMode::Time, &left, &right, false);
        assert_eq!(c.diff(0, &l.join("new")), Some(Diff::Newer));
        assert_eq!(c.diff(1, &r.join("new")), Some(Diff::Older));
        assert_eq!(c.diff(0, &l.join("old")), Some(Diff::Older));
        assert_eq!(c.diff(1, &r.join("old")), Some(Diff::Newer));
        // Two seconds apart: a FAT drive's rounding, the same.
        assert_eq!(c.diff(0, &l.join("fat")), None);
        assert_eq!(c.stats().newer, [1, 1]);
        let left_marked: Vec<_> = c.marked(0).collect();
        assert_eq!(left_marked, vec![&l.join("new")]);
    }

    #[test]
    fn size_marks_both_sides() {
        let (l, r) = (Path::new("/l"), Path::new("/r"));
        let left = [file(l, "x", 1, 0), file(l, "y", 5, 0)];
        let right = [file(r, "x", 2, 0), file(r, "y", 5, 9)];
        let c = run(CompareMode::Size, &left, &right, false);
        assert_eq!(c.diff(0, &l.join("x")), Some(Diff::Differs));
        assert_eq!(c.diff(1, &r.join("x")), Some(Diff::Differs));
        assert_eq!(c.diff(0, &l.join("y")), None);
        assert_eq!(c.stats().differ, 1);
    }

    #[test]
    fn file_against_folder_differs_but_is_not_marked() {
        let (l, r) = (Path::new("/l"), Path::new("/r"));
        let left = [file(l, "x", 1, 0)];
        let right = [entry(r, "x", EntryKind::Dir, 0, 0)];
        let c = run(CompareMode::Time, &left, &right, false);
        assert_eq!(c.diff(0, &l.join("x")), Some(Diff::KindDiffers));
        assert_eq!(c.marked(0).count(), 0);
        assert_eq!(c.marked(1).count(), 0);
    }

    #[test]
    fn folding_names() {
        let (l, r) = (Path::new("/l"), Path::new("/r"));
        // "é" composed on one side, decomposed on the other.
        let left = [file(l, "Read Me.TXT", 1, 0), file(l, "caf\u{e9}", 1, 0)];
        let right = [file(r, "read me.txt", 1, 0), file(r, "cafe\u{301}", 1, 0)];
        let c = run(CompareMode::Name, &left, &right, true);
        assert!(c.stats().is_same());
        let c = run(CompareMode::Name, &left, &right, false);
        assert_eq!(c.stats().only, [2, 2]);
    }

    fn tempdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "wfiler-compare-{tag}-{}-{:?}",
            std::process::id(),
            thread::current().id()
        ));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("l")).unwrap();
        fs::create_dir_all(d.join("r")).unwrap();
        d
    }

    fn list(dir: &Path) -> Vec<Entry> {
        crate::entry::read_dir(dir, true, &Default::default()).unwrap()
    }

    #[test]
    fn content_reads_same_size_files() {
        let d = tempdir("content");
        let (l, r) = (d.join("l"), d.join("r"));
        let big_a = vec![7u8; 3 * CHUNK + 5];
        let mut big_b = big_a.clone();
        *big_b.last_mut().unwrap() = 8;
        for (name, a, b) in [
            ("same", b"hello".to_vec(), b"hello".to_vec()),
            ("diff", b"hello".to_vec(), b"hellp".to_vec()),
            ("big", big_a, big_b),
            ("empty", Vec::new(), Vec::new()),
            ("size", b"a".to_vec(), b"ab".to_vec()),
        ] {
            fs::write(l.join(name), a).unwrap();
            fs::write(r.join(name), b).unwrap();
        }
        let (le, re) = (list(&l), list(&r));
        let mut c = Comparison::start(
            CompareMode::Content,
            [l.clone(), r.clone()],
            [0, 0],
            &le,
            &re,
        );
        assert!(c.percent().is_some());
        let mut found = c.wait();
        found.sort();
        assert_eq!(
            found,
            vec![
                [l.join("big"), r.join("big")],
                [l.join("diff"), r.join("diff")]
            ]
        );
        assert_eq!(c.diff(0, &l.join("same")), None);
        assert_eq!(c.diff(1, &r.join("diff")), Some(Diff::Differs));
        assert_eq!(c.diff(0, &l.join("size")), Some(Diff::Differs));
        assert_eq!(c.diff(0, &l.join("empty")), None);
        assert_eq!(c.stats().differ, 3);
        assert_eq!(c.stats().unchecked, 0);
        assert!(c.summary(Lang::En).contains("different 3"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn content_of_a_vanished_file_is_unchecked() {
        let d = tempdir("vanish");
        let (l, r) = (d.join("l"), d.join("r"));
        fs::write(l.join("f"), b"x").unwrap();
        fs::write(r.join("f"), b"x").unwrap();
        let (le, re) = (list(&l), list(&r));
        fs::remove_file(r.join("f")).unwrap();
        let mut c = Comparison::start(CompareMode::Content, [l, r], [0, 0], &le, &re);
        c.wait();
        assert_eq!(c.stats().unchecked, 1);
        assert!(c.summary(Lang::Ja).contains("未確認 1"));
        let _ = fs::remove_dir_all(&d);
    }

    #[cfg(unix)]
    #[test]
    fn content_does_not_follow_a_swapped_in_link() {
        let d = tempdir("link");
        let (l, r) = (d.join("l"), d.join("r"));
        fs::write(l.join("f"), b"x").unwrap();
        fs::write(r.join("f"), b"x").unwrap();
        let (le, re) = (list(&l), list(&r));
        fs::remove_file(r.join("f")).unwrap();
        fs::write(d.join("secret"), b"x").unwrap();
        std::os::unix::fs::symlink(d.join("secret"), r.join("f")).unwrap();
        let mut c = Comparison::start(CompareMode::Content, [l, r], [0, 0], &le, &re);
        c.wait();
        assert_eq!(c.stats().unchecked, 1);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn swap_exchanges_sides() {
        let l = Path::new("/l");
        let left = [file(l, "a", 1, 0)];
        let mut c = run(CompareMode::Name, &left, &[], false);
        c.swap();
        assert_eq!(c.diff(1, &l.join("a")), Some(Diff::OnlyHere));
        assert_eq!(c.stats().only, [0, 1]);
        assert_eq!(c.dirs()[1], l);
    }
}
