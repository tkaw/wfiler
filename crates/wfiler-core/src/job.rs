//! Copy, move and delete in a background thread.
//!
//! A [`Job`] runs on its own thread so the front end stays responsive. It
//! publishes a [`Progress`] snapshot, stops when asked to, and, when a
//! destination already exists, sends a question back and waits for the
//! answer. [`crate::Filer`] owns the job and turns those questions into
//! dialogs.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crate::dialog::Choice;
use crate::lang::{Lang, Text};
use crate::ops::{self, Monitor, Transfer};
use crate::tr;
use crate::undo::{self, Fingerprint, Made, Trashed};

/// Stack of the thread that copies, moves and deletes: they recurse once
/// per folder level, up to [`crate::ops::MAX_DEPTH`] levels.
pub(crate) const JOB_STACK: usize = 16 << 20;

/// What a background job does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobKind {
    Copy,
    Move,
    /// Send to the trash (Recycle Bin on Windows).
    Trash,
    /// Delete for good.
    Delete,
}

impl JobKind {
    /// "Copying", "Moving", ... for progress displays.
    pub fn present(self, lang: Lang) -> &'static str {
        let t = match self {
            JobKind::Copy => Text::new("Copying", "コピー中"),
            JobKind::Move => Text::new("Moving", "移動中"),
            JobKind::Trash => Text::new("Moving to trash", "ごみ箱へ移動中"),
            JobKind::Delete => Text::new("Deleting", "削除中"),
        };
        t.get(lang)
    }

    /// The operation as a noun phrase, e.g. "copying" / "コピー".
    pub fn noun(self, lang: Lang) -> &'static str {
        let t = match self {
            JobKind::Copy => Text::new("copying", "コピー"),
            JobKind::Move => Text::new("moving", "移動"),
            JobKind::Trash => Text::new("moving to trash", "ごみ箱への移動"),
            JobKind::Delete => Text::new("deleting", "削除"),
        };
        t.get(lang)
    }

    fn transfer(self) -> Option<Transfer> {
        match self {
            JobKind::Copy => Some(Transfer::Copy),
            JobKind::Move => Some(Transfer::Move),
            JobKind::Trash | JobKind::Delete => None,
        }
    }
}

/// A snapshot of a running job, for display.
///
/// Files are everything but directories. For [`JobKind::Trash`] each
/// selected item counts as one file, since the trash moves whole trees.
#[derive(Debug, Clone)]
pub struct Progress {
    pub kind: JobKind,
    /// Still counting files to work out the totals.
    pub scanning: bool,
    pub files_done: u64,
    pub files_total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    /// The file being processed (or asked about).
    pub current: Option<PathBuf>,
    /// The job waits for an answer to a question.
    pub waiting: bool,
    /// Cancellation was requested; the job stops at the next chance.
    pub cancelling: bool,
    pub started: Instant,
}

impl Progress {
    fn new(kind: JobKind) -> Self {
        Progress {
            kind,
            scanning: true,
            files_done: 0,
            files_total: 0,
            bytes_done: 0,
            bytes_total: 0,
            current: None,
            waiting: false,
            cancelling: false,
            started: Instant::now(),
        }
    }

    /// Completed share from 0.0 to 1.0, by bytes when there are any,
    /// otherwise by files.
    pub fn fraction(&self) -> f64 {
        let (done, total) = if self.scanning {
            (0, 1)
        } else if self.bytes_total > 0 {
            (self.bytes_done, self.bytes_total)
        } else {
            (self.files_done, self.files_total.max(1))
        };
        (done as f64 / total as f64).clamp(0.0, 1.0)
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// Average speed so far, once there is enough to measure.
    pub fn bytes_per_sec(&self) -> Option<f64> {
        let secs = self.elapsed().as_secs_f64();
        (secs >= 1.0 && self.bytes_done > 0).then_some(self.bytes_done as f64 / secs)
    }
}

/// How a job ended.
#[derive(Debug, Default)]
pub(crate) struct Summary {
    pub total: usize,
    pub done: usize,
    pub skipped: usize,
    /// Links left out of a copy because links may not be created here.
    pub links_skipped: usize,
    /// Pipes, devices and sockets left out of a copy.
    pub specials_skipped: usize,
    /// Copies that lost the mark saying the original was downloaded.
    pub origins_lost: usize,
    pub errors: Vec<String>,
    pub cancelled: bool,
    /// The worker thread went away without reporting.
    pub lost: bool,
    /// What was copied or moved, for undo (not for folder syncs).
    pub made: Vec<Made>,
    /// Copies and moves that replaced an existing item.
    pub replaced: usize,
    /// What went to the trash, for undo.
    pub trashed: Vec<Trashed>,
    /// Undo: items left alone because they changed since.
    pub changed: usize,
    /// Undo: items not there any more.
    pub gone: usize,
    /// Undo: items not moved back because their old name is taken.
    pub in_the_way: usize,
}

impl Summary {
    /// The status-bar message, and whether it reports a failure.
    #[cfg(test)]
    pub fn message(&self, kind: JobKind, dest_dir: Option<&Path>, lang: Lang) -> (String, bool) {
        self.message_for(kind, dest_dir, false, lang)
    }

    /// Like [`Summary::message`], for a job that undoes the last
    /// operation when `undo` is set.
    pub fn message_for(
        &self,
        kind: JobKind,
        dest_dir: Option<&Path>,
        undo: bool,
        lang: Lang,
    ) -> (String, bool) {
        if undo {
            return self.undo_message(kind, dest_dir, lang);
        }
        if self.lost {
            let msg = tr!(
                lang,
                "{}: the operation stopped unexpectedly",
                "{}: 処理が途中で止まりました",
                kind.noun(lang)
            );
            return (msg, true);
        }
        let mut msg = String::new();
        if self.cancelled {
            msg.push_str(lang.pick("Cancelled. ", "中止しました。"));
        }
        let (done, total) = (self.done, self.total);
        let n = items(done, lang);
        msg.push_str(&match (kind, lang) {
            (JobKind::Delete, Lang::En) if !self.errors.is_empty() => {
                format!("Deleted {done} of {total}")
            }
            (JobKind::Delete, Lang::Ja) if !self.errors.is_empty() => {
                format!("{total} 個中 {done} 個を削除しました")
            }
            (JobKind::Copy, _) => match dest_dir {
                Some(d) => tr!(
                    lang,
                    "Copied {n} to {}",
                    "{n}を {} へコピーしました",
                    d.display()
                ),
                None => tr!(lang, "Copied {n}", "{n}をコピーしました"),
            },
            (JobKind::Move, _) => match dest_dir {
                Some(d) => tr!(
                    lang,
                    "Moved {n} to {}",
                    "{n}を {} へ移動しました",
                    d.display()
                ),
                None => tr!(lang, "Moved {n}", "{n}を移動しました"),
            },
            (JobKind::Trash, _) => tr!(lang, "Moved to trash: {n}", "{n}をごみ箱へ移動しました"),
            (JobKind::Delete, _) => tr!(lang, "Deleted {n}", "{n}を削除しました"),
        });
        if self.skipped > 0 {
            let k = self.skipped;
            msg.push_str(&tr!(lang, ", {k} skipped", "（{k} 個スキップ）"));
        }
        if self.links_skipped > 0 {
            let k = self.links_skipped;
            msg.push_str(&tr!(
                lang,
                "; {k} link(s) not copied: creating links on Windows needs Developer Mode or administrator rights",
                "。リンク {k} 個はコピーしませんでした（Windows でリンクを作るには開発者モードか管理者権限が必要です）"
            ));
        }
        if self.specials_skipped > 0 {
            let k = self.specials_skipped;
            msg.push_str(&tr!(
                lang,
                "; {k} pipe(s), device(s) or socket(s) not copied (they have no content to copy)",
                "。パイプ・デバイス・ソケット {k} 個はコピーしませんでした（コピーできる中身がありません）"
            ));
        }
        if self.origins_lost > 0 {
            let k = self.origins_lost;
            msg.push_str(&tr!(
                lang,
                "; {k} copy(ies) lost the \"downloaded from the internet\" mark (the destination drive cannot store it), so opening them gives no download warning",
                "。{k} 個のコピーは「インターネットから入手」の印を失いました（コピー先のドライブが保存できません）。開くときの警告が出なくなります"
            ));
        }
        let warn = self.links_skipped > 0 || self.specials_skipped > 0 || self.origins_lost > 0;
        let Some(first) = self.errors.first() else {
            return (msg, warn);
        };
        let more = match self.errors.len() {
            1 => String::new(),
            n => tr!(lang, " (+{} more errors)", "（ほか {} 件のエラー）", n - 1),
        };
        msg.push_str(&tr!(
            lang,
            "; failed: {first}{more}",
            "。失敗: {first}{more}"
        ));
        if kind == JobKind::Trash {
            msg.push_str(lang.pick(
                " (delete_permanently deletes without the trash)",
                "（delete_permanently ならごみ箱を使わずに削除できます）",
            ));
        }
        (msg, true)
    }
}

impl Summary {
    fn undo_message(&self, kind: JobKind, dest_dir: Option<&Path>, lang: Lang) -> (String, bool) {
        if self.lost {
            let msg = lang.pick(
                "Undo: the operation stopped unexpectedly",
                "元に戻す: 処理が途中で止まりました",
            );
            return (msg.into(), true);
        }
        let mut msg = String::new();
        if self.cancelled {
            msg.push_str(lang.pick("Cancelled. ", "中止しました。"));
        }
        let n = items(self.done, lang);
        msg.push_str(&match (kind, dest_dir) {
            (JobKind::Move, Some(d)) => tr!(
                lang,
                "Undo: moved {n} back to {}",
                "元に戻す: {n}を {} へ戻しました",
                d.display()
            ),
            (JobKind::Move, None) => tr!(lang, "Undo: moved {n} back", "元に戻す: {n}を戻しました"),
            _ => tr!(
                lang,
                "Undo: moved {n} of the copies to the trash",
                "元に戻す: コピー {n}をごみ箱へ移動しました"
            ),
        });
        undo::push_kept(&mut msg, self.changed, self.gone, self.in_the_way, lang);
        let left = self.changed + self.gone + self.in_the_way;
        let Some(first) = self.errors.first() else {
            return (msg, left > 0);
        };
        let more = match self.errors.len() {
            1 => String::new(),
            n => tr!(lang, " (+{} more errors)", "（ほか {} 件のエラー）", n - 1),
        };
        msg.push_str(&tr!(
            lang,
            "; failed: {first}{more}",
            "。失敗: {first}{more}"
        ));
        (msg, true)
    }
}

/// "1 item", "3 items", "3 個".
pub(crate) fn items(n: usize, lang: Lang) -> String {
    match lang {
        Lang::En if n == 1 => "1 item".into(),
        Lang::En => format!("{n} items"),
        Lang::Ja => format!("{n} 個"),
    }
}

/// One file of a folder sync: copy `src` to `dst`, a path below the
/// job's destination folder (folders on the way are made).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SyncCopy {
    pub src: PathBuf,
    pub dst: PathBuf,
    /// `dst` was there and older when compared, and the user agreed to
    /// replace it: no question, unless it is newer than `src` by now.
    pub replace: bool,
}

/// A message from the worker thread.
#[derive(Debug)]
pub(crate) enum Event {
    /// `dst` exists: overwrite it? Answer with [`Job::answer`].
    Ask {
        src: PathBuf,
        dst: PathBuf,
    },
    Done(Summary),
}

/// What a job that undoes the last operation checks before each item.
#[derive(Debug)]
pub(crate) enum UndoCheck {
    /// Moving copies to the trash: each must still be as it was made.
    Copies(Vec<Option<Fingerprint>>),
    /// Moving back: never over an item that has the name now.
    MoveBack,
}

type Shared = Arc<Mutex<Progress>>;

fn lock(p: &Shared) -> MutexGuard<'_, Progress> {
    p.lock().unwrap_or_else(|e| e.into_inner())
}

/// Handle to a job running on its own thread. Dropping it cancels the job
/// and waits for the thread to stop.
#[derive(Debug)]
pub(crate) struct Job {
    pub kind: JobKind,
    pub dest_dir: Option<PathBuf>,
    /// This job undoes the last operation.
    pub undo: bool,
    /// A folder sync (not recorded for undo).
    pub sync: bool,
    progress: Shared,
    cancel: Arc<AtomicBool>,
    events: Receiver<Event>,
    answers: Sender<Choice>,
    thread: Option<JoinHandle<()>>,
}

impl Job {
    /// Start processing `items`. `dest_dir` is required for copy and move.
    pub fn start(kind: JobKind, items: Vec<PathBuf>, dest_dir: Option<PathBuf>) -> Job {
        Self::spawn(kind, items, dest_dir, None, None)
    }

    /// Undo a copy (`kind` [`JobKind::Trash`], the copies as `items`) or
    /// a move ([`JobKind::Move`] back to `dest_dir`).
    pub fn start_undo(
        kind: JobKind,
        items: Vec<PathBuf>,
        dest_dir: Option<PathBuf>,
        check: UndoCheck,
    ) -> Job {
        Self::spawn(kind, items, dest_dir, None, Some(check))
    }

    /// Copy single files into the same places below `dest_root` (see
    /// [`SyncCopy`]).
    pub fn start_sync(copies: Vec<SyncCopy>, dest_root: PathBuf) -> Job {
        let items = copies.iter().map(|c| c.src.clone()).collect();
        Self::spawn(JobKind::Copy, items, Some(dest_root), Some(copies), None)
    }

    fn spawn(
        kind: JobKind,
        items: Vec<PathBuf>,
        dest_dir: Option<PathBuf>,
        sync: Option<Vec<SyncCopy>>,
        undo: Option<UndoCheck>,
    ) -> Job {
        let is_sync = sync.is_some();
        let is_undo = undo.is_some();
        let progress = Arc::new(Mutex::new(Progress::new(kind)));
        let cancel = Arc::new(AtomicBool::new(false));
        let (event_tx, events) = mpsc::channel();
        let (answers, answer_rx) = mpsc::channel();
        let worker = Worker {
            kind,
            dest_dir: dest_dir.clone(),
            mon: Mon {
                progress: progress.clone(),
                cancel: cancel.clone(),
                links_skipped: 0,
                specials_skipped: 0,
                origins_lost: 0,
            },
            events: event_tx,
            answers: answer_rx,
            // Undoing a move never replaces anything.
            policy: matches!(undo, Some(UndoCheck::MoveBack)).then_some(false),
            sync,
            undo,
        };
        let thread = thread::Builder::new()
            .name("wfiler-job".into())
            .stack_size(JOB_STACK)
            .spawn(move || worker.run(items))
            .ok();
        let job = Job {
            kind,
            dest_dir,
            undo: is_undo,
            sync: is_sync,
            progress,
            cancel,
            events,
            answers,
            thread,
        };
        if job.thread.is_none() {
            // Could not spawn; the dropped worker closes the channel and
            // poll() reports the failure.
            lock(&job.progress).scanning = false;
        }
        job
    }

    pub fn progress(&self) -> Progress {
        lock(&self.progress).clone()
    }

    /// Ask the job to stop. Files already processed stay as they are; a
    /// file copied half way is removed.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        lock(&self.progress).cancelling = true;
        // Wake the worker if it waits for an answer.
        let _ = self.answers.send(Choice::Cancel);
    }

    pub fn is_cancelling(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Answer the last [`Event::Ask`].
    pub fn answer(&self, choice: Choice) {
        if choice == Choice::Cancel {
            self.cancel();
        } else {
            let _ = self.answers.send(choice);
        }
    }

    /// The next event, waiting up to `wait` for one (or not at all).
    pub fn poll(&self, wait: Option<Duration>) -> Option<Event> {
        let lost = || {
            Event::Done(Summary {
                lost: true,
                ..Summary::default()
            })
        };
        match wait {
            None => match self.events.try_recv() {
                Ok(ev) => Some(ev),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(lost()),
            },
            Some(d) => match self.events.recv_timeout(d) {
                Ok(ev) => Some(ev),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => Some(lost()),
            },
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        if let Some(t) = self.thread.take() {
            if !t.is_finished() {
                self.cancel();
            }
            let _ = t.join();
        }
    }
}

/// The worker's view of the shared state, passed to [`ops`] functions.
struct Mon {
    progress: Shared,
    cancel: Arc<AtomicBool>,
    links_skipped: usize,
    specials_skipped: usize,
    origins_lost: usize,
}

impl Monitor for Mon {
    fn begin(&mut self, path: &Path) {
        lock(&self.progress).current = Some(path.to_path_buf());
    }

    fn bytes(&mut self, n: u64) {
        lock(&self.progress).bytes_done += n;
    }

    fn file_done(&mut self) {
        lock(&self.progress).files_done += 1;
    }

    fn link_skipped(&mut self, _path: &Path) {
        self.links_skipped += 1;
    }

    fn special_skipped(&mut self, _path: &Path) {
        self.specials_skipped += 1;
    }

    fn origin_lost(&mut self, _path: &Path) {
        self.origins_lost += 1;
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

enum ItemResult {
    Done,
    Skipped,
    /// Undo: left alone (see [`Summary::changed`] and the others).
    Changed,
    Gone,
    Failed(String),
    Cancelled,
}

struct Worker {
    kind: JobKind,
    dest_dir: Option<PathBuf>,
    mon: Mon,
    events: Sender<Event>,
    answers: Receiver<Choice>,
    /// `Some(true)`: overwrite all, `Some(false)`: skip all.
    policy: Option<bool>,
    /// A folder sync: where each item goes.
    sync: Option<Vec<SyncCopy>>,
    /// This job undoes the last operation.
    undo: Option<UndoCheck>,
}

impl Worker {
    fn run(mut self, items: Vec<PathBuf>) {
        let summary = self.process(&items);
        let _ = self.events.send(Event::Done(summary));
    }

    /// Per-item (files, bytes), filling in the totals as it goes.
    fn measure(&self, items: &[PathBuf]) -> Vec<(u64, u64)> {
        if self.kind == JobKind::Trash {
            lock(&self.mon.progress).files_total = items.len() as u64;
            return vec![(1, 0); items.len()];
        }
        let mut sizes = Vec::with_capacity(items.len());
        let (mut files, mut bytes) = (0, 0);
        for p in items {
            let progress = &self.mon.progress;
            let size = ops::measure(p, &self.mon, &mut |f, b| {
                let mut g = lock(progress);
                g.files_total = files + f;
                g.bytes_total = bytes + b;
            });
            files += size.0;
            bytes += size.1;
            sizes.push(size);
        }
        let mut g = lock(&self.mon.progress);
        g.files_total = files;
        g.bytes_total = bytes;
        sizes
    }

    fn process(&mut self, items: &[PathBuf]) -> Summary {
        let mut s = Summary {
            total: items.len(),
            ..Summary::default()
        };
        let sizes = self.measure(items);
        lock(&self.mon.progress).scanning = false;
        let mut base = (0, 0);
        for (i, src) in items.iter().enumerate() {
            if self.mon.cancelled() {
                s.cancelled = true;
                s.skipped += items.len() - i;
                break;
            }
            let sync = self.sync.as_ref().and_then(|c| c.get(i)).cloned();
            let result = match (self.kind, self.kind.transfer(), sync) {
                _ if self.undo.is_some() && fs_missing(src) => ItemResult::Gone,
                _ if self.changed_since(i, src) => ItemResult::Changed,
                (_, _, Some(c)) => self.sync_copy(&c),
                (_, Some(t), None) => self.transfer(t, src, &mut s),
                (JobKind::Trash, _, _) => {
                    self.mon.begin(src);
                    let path = undo::trash_path(src);
                    let id = undo::file_id(src);
                    let from = undo::unix_now() - 2;
                    let r = to_result(ops::move_to_trash(std::slice::from_ref(src)));
                    if matches!(r, ItemResult::Done) && self.undo.is_none() {
                        let to = undo::unix_now() + 2;
                        s.trashed.push(Trashed { path, id, from, to });
                    }
                    r
                }
                _ => match ops::remove_with(src, &mut self.mon) {
                    Err(_) if self.mon.cancelled() => ItemResult::Cancelled,
                    r => to_result(r),
                },
            };
            match result {
                ItemResult::Done => s.done += 1,
                ItemResult::Skipped if self.undo.is_some() => s.in_the_way += 1,
                ItemResult::Skipped => s.skipped += 1,
                ItemResult::Changed => s.changed += 1,
                ItemResult::Gone => s.gone += 1,
                ItemResult::Failed(e) => s.errors.push(format!("{}: {e}", file_name(src))),
                ItemResult::Cancelled => {
                    s.cancelled = true;
                    s.skipped += items.len() - i;
                    break;
                }
            }
            // Snap to the measured totals, whatever the item really did
            // (a rename moves a whole tree at once, a skip moves nothing).
            base.0 += sizes[i].0;
            base.1 += sizes[i].1;
            let mut g = lock(&self.mon.progress);
            g.files_done = base.0;
            g.bytes_done = base.1;
        }
        s.links_skipped = self.mon.links_skipped;
        s.specials_skipped = self.mon.specials_skipped;
        s.origins_lost = self.mon.origins_lost;
        s
    }

    /// Undoing a copy: the copy at `src` is not as it was made.
    fn changed_since(&self, i: usize, src: &Path) -> bool {
        match &self.undo {
            Some(UndoCheck::Copies(fps)) => match fps.get(i) {
                Some(Some(fp)) => undo::fingerprint(src).as_ref() != Some(fp),
                _ => true,
            },
            _ => false,
        }
    }

    fn transfer(&mut self, kind: Transfer, src: &Path, s: &mut Summary) -> ItemResult {
        let dest_dir = self.dest_dir.as_deref().unwrap_or(Path::new("."));
        let dst = match ops::destination(src, dest_dir) {
            Ok(dst) => dst,
            Err(e) => return ItemResult::Failed(e.to_string()),
        };
        let mut overwrite = false;
        if ops::exists(&dst) {
            match self.may_overwrite(src, &dst) {
                Ok(true) => overwrite = true,
                Ok(false) => return ItemResult::Skipped,
                Err(r) => return r,
            }
        }
        let r = match ops::transfer(kind, src, &dst, overwrite, &mut self.mon) {
            Err(_) if self.mon.cancelled() => ItemResult::Cancelled,
            r => to_result(r),
        };
        if matches!(r, ItemResult::Done) && self.undo.is_none() {
            if overwrite {
                s.replaced += 1;
            } else {
                let fingerprint = match kind {
                    Transfer::Copy => undo::fingerprint(&dst),
                    Transfer::Move => None,
                };
                s.made.push(Made {
                    src: src.to_path_buf(),
                    dst,
                    fingerprint,
                });
            }
        }
        r
    }

    /// Whether `dst`, which exists, may be replaced by `src`: the answer
    /// to all, or the user's answer now.
    fn may_overwrite(&mut self, src: &Path, dst: &Path) -> Result<bool, ItemResult> {
        if let Some(p) = self.policy {
            return Ok(p);
        }
        match self.ask(src, dst) {
            Choice::Yes => Ok(true),
            // Not asked here; treat like the safe answer.
            Choice::No | Choice::Pick(_) => Ok(false),
            Choice::YesToAll => {
                self.policy = Some(true);
                Ok(true)
            }
            Choice::NoToAll => {
                self.policy = Some(false);
                Ok(false)
            }
            Choice::Cancel => {
                self.mon.cancel.store(true, Ordering::Relaxed);
                Err(ItemResult::Cancelled)
            }
        }
    }

    /// Copy one file of a folder sync. A file that is in the way asks
    /// first, unless the user already agreed to replace it and it did not
    /// become newer than the source since.
    fn sync_copy(&mut self, c: &SyncCopy) -> ItemResult {
        let root = self.dest_dir.as_deref().unwrap_or(Path::new("."));
        let (dir, name) = match ops::prepare_dest(root, &c.dst, &c.src) {
            Ok(x) => x,
            Err(e) => return ItemResult::Failed(e.to_string()),
        };
        let mut overwrite = false;
        if dir.stat(&name).is_ok() {
            let newer = |p: &Path| std::fs::symlink_metadata(p).and_then(|m| m.modified()).ok();
            let dst_newer = match (newer(&c.dst), newer(&c.src)) {
                (Some(d), Some(s)) => crate::compare::later(d, s),
                _ => true,
            };
            overwrite = if c.replace && !dst_newer {
                true
            } else {
                match self.may_overwrite(&c.src, &c.dst) {
                    Ok(yes) => yes,
                    Err(r) => return r,
                }
            };
            if !overwrite {
                return ItemResult::Skipped;
            }
        }
        match ops::copy_file_into(&c.src, &dir, &name, overwrite, &mut self.mon) {
            Err(_) if self.mon.cancelled() => ItemResult::Cancelled,
            r => to_result(r),
        }
    }

    /// Send a question and wait for the answer. A cancelled job or a
    /// vanished front end counts as Cancel.
    fn ask(&mut self, src: &Path, dst: &Path) -> Choice {
        if self.mon.cancelled() {
            return Choice::Cancel;
        }
        // Drop answers left over from a cancel request sent while no
        // question was open.
        while self.answers.try_recv().is_ok() {}
        if self.mon.cancelled() {
            return Choice::Cancel;
        }
        {
            let mut g = lock(&self.mon.progress);
            g.current = Some(src.to_path_buf());
            g.waiting = true;
        }
        let sent = self.events.send(Event::Ask {
            src: src.to_path_buf(),
            dst: dst.to_path_buf(),
        });
        let choice = match sent {
            Ok(()) => self.answers.recv().unwrap_or(Choice::Cancel),
            Err(_) => Choice::Cancel,
        };
        lock(&self.mon.progress).waiting = false;
        choice
    }
}

fn fs_missing(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_err()
}

fn to_result(r: std::io::Result<()>) -> ItemResult {
    match r {
        Ok(()) => ItemResult::Done,
        Err(e) => ItemResult::Failed(e.to_string()),
    }
}

/// The last component of `p`, safe to show (see [`crate::sanitize`]).
pub(crate) fn file_name(p: &Path) -> String {
    crate::sanitize::file_name(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skipped_links_are_reported() {
        let s = Summary {
            total: 1,
            done: 1,
            links_skipped: 2,
            ..Summary::default()
        };
        let (msg, warn) = s.message(JobKind::Copy, None, Lang::En);
        assert!(warn);
        assert!(msg.contains("2 link(s) not copied"), "{msg}");
        let (msg, _) = s.message(JobKind::Copy, None, Lang::Ja);
        assert!(msg.contains("リンク 2 個"), "{msg}");
        let (_, warn) = Summary {
            total: 1,
            done: 1,
            ..Summary::default()
        }
        .message(JobKind::Copy, None, Lang::En);
        assert!(!warn);
    }

    #[test]
    fn skipped_pipes_are_reported() {
        let s = Summary {
            total: 1,
            done: 1,
            specials_skipped: 3,
            ..Summary::default()
        };
        let (msg, warn) = s.message(JobKind::Copy, None, Lang::En);
        assert!(warn);
        assert!(
            msg.contains("3 pipe(s), device(s) or socket(s) not copied"),
            "{msg}"
        );
        let (msg, _) = s.message(JobKind::Copy, None, Lang::Ja);
        assert!(msg.contains("パイプ・デバイス・ソケット 3 個"), "{msg}");
    }

    #[test]
    fn lost_download_marks_are_reported() {
        let s = Summary {
            total: 3,
            done: 3,
            origins_lost: 2,
            ..Summary::default()
        };
        let (msg, warn) = s.message(JobKind::Copy, None, Lang::En);
        assert!(warn);
        assert!(msg.contains("2 copy(ies) lost"), "{msg}");
        let (msg, _) = s.message(JobKind::Move, None, Lang::Ja);
        assert!(
            msg.contains("2 個のコピーは「インターネットから入手」の印"),
            "{msg}"
        );
    }
}
