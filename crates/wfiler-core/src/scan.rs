//! Background checks of the files on screen.
//!
//! Two checks read a little of each file: the disguised-program check
//! ([`crate::content`]) and the auto-run check ([`crate::autorun`]). The
//! [`Scanner`] runs both on one background thread, so a slow network
//! drive never stalls the screen, and remembers the answers.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::SystemTime;

use crate::autorun::{self, AutoRunPolicy, Finding};
use crate::content::{self, Disguise};
use crate::entry::{Entry, EntryKind};

/// What the checks found about one entry.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Findings {
    /// A program behind a harmless-looking name.
    pub disguise: Option<Disguise>,
    /// Something that runs just by opening the folder.
    pub autorun: Option<Finding>,
}

/// Which checks to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Checks {
    pub content: bool,
    pub autorun: AutoRunPolicy,
    /// Also list hidden AI assistant files (`.claude`, `.cursorrules`) of
    /// a directory (see [`crate::aifiles`]).
    pub ai_files: bool,
}

impl Checks {
    fn any(&self) -> bool {
        self.content || self.autorun.enabled
    }

    fn wants_hidden(&self) -> bool {
        self.autorun.enabled || self.ai_files
    }

    fn wants_content(&self, e: &Entry) -> bool {
        self.content
            && match e.kind {
                EntryKind::File => e.size > 0,
                // Looking never reads through a link: its target may be on
                // another computer or disk. Opening a link still checks the
                // target (`safety`), since then it is read anyway.
                _ => false,
            }
    }

    fn wants_autorun(&self, e: &Entry) -> bool {
        self.autorun.enabled
            && !matches!(e.kind, EntryKind::Parent | EntryKind::Symlink)
            && autorun::candidate(&e.path, e.is_dir_like())
    }
}

/// Identifies a version of a file: when it changes, look again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    size: u64,
    modified: Option<SystemTime>,
}

impl Stamp {
    fn of(e: &Entry) -> Self {
        Stamp {
            size: e.size,
            modified: e.modified,
        }
    }
}

struct Request {
    path: PathBuf,
    name: String,
    content: bool,
    autorun: Option<AutoRunPolicy>,
}

enum Job {
    Entries(Vec<Request>),
    /// Look for hidden auto-run entries in a directory, for a slot.
    Hidden {
        slot: usize,
        token: u64,
        dir: PathBuf,
        policy: AutoRunPolicy,
        ai_files: bool,
    },
}

enum Answer {
    Entry(PathBuf, Findings),
    Hidden {
        slot: usize,
        token: u64,
        found: Vec<(String, Finding)>,
        ai: Vec<String>,
    },
}

/// Cache above which old results are dropped.
const CACHE_MAX: usize = 20_000;

/// Slots for hidden-entry results (one per pane).
const SLOTS: usize = 2;

#[derive(Debug, Default)]
struct HiddenSlot {
    /// The token of the newest request, and whether it was answered.
    token: Option<u64>,
    answered: bool,
    found: Vec<(String, Finding)>,
    ai: Vec<String>,
}

/// Inspects files on a background thread and remembers the answers.
///
/// The front end asks for the rows it shows ([`Scanner::request`]),
/// collects answers with [`Scanner::poll`] and reads them with
/// [`Scanner::lookup`]. The thread starts on the first request.
pub struct Scanner {
    checks: Checks,
    worker: Option<(Sender<Job>, Receiver<Answer>)>,
    /// Requested, not answered yet, with the stamp at request time and
    /// whether it is a directory.
    pending: HashMap<PathBuf, (Stamp, bool)>,
    /// Answers, with whether the entry was a directory (whose contents
    /// can change without its stamp changing).
    done: HashMap<PathBuf, (Stamp, bool, Findings)>,
    hidden: [HiddenSlot; SLOTS],
}

impl std::fmt::Debug for Scanner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Scanner")
            .field("checks", &self.checks)
            .field("pending", &self.pending.len())
            .field("done", &self.done.len())
            .finish()
    }
}

impl Scanner {
    pub fn new(checks: Checks) -> Self {
        Scanner {
            checks,
            worker: None,
            pending: HashMap::new(),
            done: HashMap::new(),
            hidden: Default::default(),
        }
    }

    /// Change the checks; earlier answers are forgotten.
    pub fn set_checks(&mut self, checks: Checks) {
        if checks != self.checks {
            self.checks = checks;
            self.done.clear();
            self.pending.clear();
            self.hidden = Default::default();
        }
    }

    pub fn checks(&self) -> Checks {
        self.checks
    }

    /// What was found about `entry`, if it was inspected in its current
    /// state.
    pub fn lookup(&self, entry: &Entry) -> Option<&Findings> {
        let (stamp, _, found) = self.done.get(&entry.path)?;
        (*stamp == Stamp::of(entry)).then_some(found)
    }

    /// Forget the answers about directories: their contents may have
    /// changed (call when a listing is read again).
    pub fn forget_dirs(&mut self) {
        self.done.retain(|_, (_, is_dir, _)| !*is_dir);
    }

    /// Queue the entries not inspected yet (in their current state).
    pub fn request<'a>(&mut self, entries: impl IntoIterator<Item = &'a Entry>) {
        if !self.checks.any() {
            return;
        }
        let mut batch = Vec::new();
        for e in entries {
            let content = self.checks.wants_content(e);
            let autorun = self.checks.wants_autorun(e);
            if !(content || autorun) || self.pending.contains_key(&e.path) {
                continue;
            }
            let stamp = Stamp::of(e);
            if self.done.get(&e.path).is_some_and(|(s, _, _)| *s == stamp) {
                continue;
            }
            self.pending
                .insert(e.path.clone(), (stamp, e.is_dir_like()));
            batch.push(Request {
                path: e.path.clone(),
                name: e.name.clone(),
                content,
                autorun: autorun.then_some(self.checks.autorun),
            });
        }
        if !batch.is_empty() {
            self.send(Job::Entries(batch));
        }
    }

    /// Look for hidden auto-run entries in `dir` for `slot` (a pane),
    /// unless the same `token` was already asked for. Read them with
    /// [`Scanner::hidden`].
    pub fn request_hidden(&mut self, slot: usize, dir: &Path, token: u64) {
        let Some(s) = self.hidden.get_mut(slot) else {
            return;
        };
        if !self.checks.wants_hidden() {
            *s = HiddenSlot::default();
            return;
        }
        if s.token == Some(token) {
            return;
        }
        s.token = Some(token);
        s.answered = false;
        let policy = self.checks.autorun;
        let ai_files = self.checks.ai_files;
        self.send(Job::Hidden {
            slot,
            token,
            dir: dir.to_path_buf(),
            policy,
            ai_files,
        });
    }

    /// Stop showing hidden findings for `slot` (hidden files are shown).
    pub fn clear_hidden(&mut self, slot: usize) {
        if let Some(s) = self.hidden.get_mut(slot) {
            *s = HiddenSlot::default();
        }
    }

    /// Hidden auto-run entries found for `slot` by the newest request.
    pub fn hidden(&self, slot: usize) -> &[(String, Finding)] {
        self.hidden.get(slot).map_or(&[], |s| &s.found)
    }

    /// Hidden AI assistant files found for `slot` by the newest request.
    pub fn hidden_ai(&self, slot: usize) -> &[String] {
        self.hidden.get(slot).map_or(&[], |s| &s.ai)
    }

    fn send(&mut self, job: Job) {
        let (tx, _) = self.worker.get_or_insert_with(spawn);
        if tx.send(job).is_err() {
            // The thread is gone (it panicked); stop asking.
            self.checks.content = false;
            self.checks.autorun = AutoRunPolicy::off();
            self.checks.ai_files = false;
            self.pending.clear();
            self.hidden = Default::default();
        }
    }

    /// Collect finished answers. True if any arrived.
    pub fn poll(&mut self) -> bool {
        let Some((_, rx)) = &self.worker else {
            return false;
        };
        let mut got = false;
        loop {
            match rx.try_recv() {
                Ok(Answer::Entry(path, found)) => {
                    got = true;
                    if let Some((stamp, is_dir)) = self.pending.remove(&path) {
                        if self.done.len() >= CACHE_MAX {
                            self.done.clear();
                        }
                        self.done.insert(path, (stamp, is_dir, found));
                    }
                }
                Ok(Answer::Hidden {
                    slot,
                    token,
                    found,
                    ai,
                }) => {
                    got = true;
                    if let Some(s) = self.hidden.get_mut(slot) {
                        if s.token == Some(token) {
                            s.found = found;
                            s.ai = ai;
                            s.answered = true;
                        }
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.pending.clear();
                    self.hidden = Default::default();
                    break;
                }
            }
        }
        got
    }

    /// Whether answers are still awaited.
    pub fn is_busy(&self) -> bool {
        !self.pending.is_empty() || self.hidden.iter().any(|s| s.token.is_some() && !s.answered)
    }

    /// Block until every request is answered. For tests.
    pub fn wait(&mut self) {
        while self.is_busy() {
            self.poll();
            thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}

fn inspect(r: &Request) -> Findings {
    Findings {
        disguise: if r.content {
            content::inspect(&r.path, &r.name).ok().flatten()
        } else {
            None
        },
        autorun: r.autorun.and_then(|p| autorun::inspect(&r.path, &p)),
    }
}

fn spawn() -> (Sender<Job>, Receiver<Answer>) {
    let (req_tx, req_rx) = mpsc::channel::<Job>();
    let (ans_tx, ans_rx) = mpsc::channel::<Answer>();
    thread::Builder::new()
        .name("wfiler-scan".into())
        .spawn(move || {
            content::never_download_on_this_thread();
            while let Ok(first) = req_rx.recv() {
                // The newest batch is what is on screen now: do it first.
                let mut jobs = vec![first];
                jobs.extend(req_rx.try_iter());
                for job in jobs.into_iter().rev() {
                    let answers = match job {
                        Job::Entries(batch) => batch
                            .into_iter()
                            .map(|r| {
                                let found = inspect(&r);
                                Answer::Entry(r.path, found)
                            })
                            .collect::<Vec<_>>(),
                        Job::Hidden {
                            slot,
                            token,
                            dir,
                            policy,
                            ai_files,
                        } => vec![Answer::Hidden {
                            slot,
                            token,
                            found: autorun::hidden_findings(&dir, &policy),
                            ai: if ai_files {
                                crate::aifiles::hidden_names(&dir)
                            } else {
                                Vec::new()
                            },
                        }],
                    };
                    for a in answers {
                        if ans_tx.send(a).is_err() {
                            return;
                        }
                    }
                }
            }
        })
        .expect("spawn scanner");
    (req_tx, ans_rx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn pe() -> Vec<u8> {
        let mut b = vec![0u8; 0x100];
        b[..2].copy_from_slice(b"MZ");
        b[0x3C] = 0x80;
        b[0x80..0x84].copy_from_slice(b"PE\0\0");
        b
    }

    fn all_on() -> Checks {
        Checks {
            content: true,
            autorun: AutoRunPolicy::default(),
            ai_files: true,
        }
    }

    #[test]
    fn scanner_inspects_in_the_background() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("cat.jpg"), pe()).unwrap();
        fs::write(tmp.path().join("dog.jpg"), b"\xFF\xD8\xFF").unwrap();
        fs::write(tmp.path().join("x.scf"), b"[Shell]").unwrap();
        let entries =
            crate::entry::read_dir(tmp.path(), false, &crate::sort::SortOrder::default()).unwrap();
        let mut s = Scanner::new(all_on());
        s.request(&entries);
        assert!(s.is_busy());
        s.wait();
        let find = |n: &str| entries.iter().find(|e| e.name == n).unwrap();
        assert!(s.lookup(find("cat.jpg")).unwrap().disguise.is_some());
        assert_eq!(s.lookup(find("dog.jpg")), Some(&Findings::default()));
        let scf = s.lookup(find("x.scf")).unwrap();
        assert_eq!(
            scf.autorun.as_ref().map(|f| f.kind),
            Some(autorun::Kind::ExplorerCommand)
        );

        // A changed file is looked at again.
        let mut changed = find("cat.jpg").clone();
        changed.size += 1;
        assert!(s.lookup(&changed).is_none());
        s.request([&changed]);
        assert!(s.is_busy());
        s.wait();
        assert!(s.lookup(&changed).is_some());

        // Nothing is read when turned off.
        let mut off = Scanner::new(Checks {
            content: false,
            autorun: AutoRunPolicy::off(),
            ai_files: false,
        });
        off.request(&entries);
        assert!(!off.is_busy());
    }

    #[test]
    #[cfg(unix)]
    fn links_are_not_read_while_looking() {
        // A link's target may be on another computer (Windows connects and
        // sends the sign-in hash) or another disk: the list never reads it.
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("real.exe"), pe()).unwrap();
        std::os::unix::fs::symlink(tmp.path().join("real.exe"), tmp.path().join("cat.jpg"))
            .unwrap();
        fs::write(tmp.path().join("t.scf"), b"[Shell]").unwrap();
        std::os::unix::fs::symlink(tmp.path().join("t.scf"), tmp.path().join("x.scf")).unwrap();
        let entries =
            crate::entry::read_dir(tmp.path(), false, &crate::sort::SortOrder::default()).unwrap();
        let links: Vec<_> = entries
            .iter()
            .filter(|e| e.kind == EntryKind::Symlink)
            .collect();
        assert_eq!(links.len(), 2);
        let mut s = Scanner::new(all_on());
        s.request(links.iter().copied());
        assert!(!s.is_busy());
    }

    #[test]
    fn hidden_entries_per_slot() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join(".envrc"), b"x").unwrap();
        fs::write(tmp.path().join(".cursorrules"), b"x").unwrap();
        let mut s = Scanner::new(all_on());
        s.request_hidden(0, tmp.path(), 1);
        assert!(s.is_busy());
        s.wait();
        assert_eq!(s.hidden(0).len(), 1);
        assert_eq!(s.hidden_ai(0), [".cursorrules"]);
        assert!(s.hidden(1).is_empty());
        // The same token is not asked again; a new one is.
        s.request_hidden(0, tmp.path(), 1);
        assert!(!s.is_busy());
        fs::remove_file(tmp.path().join(".envrc")).unwrap();
        s.request_hidden(0, tmp.path(), 2);
        s.wait();
        assert!(s.hidden(0).is_empty());
        s.clear_hidden(0);
        assert!(!s.is_busy());
    }
}
