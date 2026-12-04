use std::collections::VecDeque;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::action::Action;
use crate::dialog::{Choice, Dialog, LineInput};
use crate::entry::EntryKind;
use crate::ops::{self, Transfer};
use crate::pane::Pane;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }

    fn index(self) -> usize {
        match self {
            Side::Left => 0,
            Side::Right => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Continue,
    Quit,
}

/// A copy or move in progress. Items are processed front to back; when the
/// front item's destination exists and no policy is set, the job waits for
/// the user's answer.
#[derive(Debug)]
struct Job {
    kind: Transfer,
    source: Side,
    items: VecDeque<PathBuf>,
    dest_dir: PathBuf,
    /// `Some(true)`: overwrite all, `Some(false)`: skip all.
    policy: Option<bool>,
    done: usize,
    skipped: usize,
    errors: Vec<String>,
}

/// What a dialog's answer will act on.
#[derive(Debug)]
enum Pending {
    Delete { paths: Vec<PathBuf>, to_trash: bool },
    Transfer(Job),
    Rename { path: PathBuf },
    MakeDir,
}

/// The whole two-pane file manager state.
#[derive(Debug)]
pub struct Filer {
    panes: [Pane; 2],
    active: Side,
    /// One-line message for the status bar.
    status: Option<String>,
    status_is_error: bool,
    dialog: Option<Dialog>,
    pending: Option<Pending>,
    delete_to_trash: bool,
}

/// How many target names a confirmation dialog lists.
const LIST_MAX: usize = 8;

impl Filer {
    pub fn new(
        left: impl Into<PathBuf>,
        right: impl Into<PathBuf>,
        show_hidden: bool,
    ) -> io::Result<Self> {
        Ok(Filer {
            panes: [
                Pane::new(left, show_hidden)?,
                Pane::new(right, show_hidden)?,
            ],
            active: Side::Left,
            status: None,
            status_is_error: false,
            dialog: None,
            pending: None,
            delete_to_trash: true,
        })
    }

    /// Whether [`Action::Delete`] sends files to the trash (the default)
    /// or deletes them for good.
    pub fn set_delete_to_trash(&mut self, on: bool) {
        self.delete_to_trash = on;
    }

    pub fn active(&self) -> Side {
        self.active
    }

    pub fn pane(&self, side: Side) -> &Pane {
        &self.panes[side.index()]
    }

    pub fn pane_mut(&mut self, side: Side) -> &mut Pane {
        &mut self.panes[side.index()]
    }

    pub fn active_pane(&self) -> &Pane {
        self.pane(self.active)
    }

    pub fn active_pane_mut(&mut self) -> &mut Pane {
        self.pane_mut(self.active)
    }

    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    /// Whether the status message reports a failure.
    pub fn status_is_error(&self) -> bool {
        self.status.is_some() && self.status_is_error
    }

    /// Show an error message in the status bar.
    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status = Some(msg.into());
        self.status_is_error = true;
    }

    fn info(&mut self, msg: impl Into<String>) {
        self.status = Some(msg.into());
        self.status_is_error = false;
    }

    /// The open dialog, if any. While a dialog is open, [`Filer::apply`]
    /// does nothing; answer it with [`Filer::choose`].
    pub fn dialog(&self) -> Option<&Dialog> {
        self.dialog.as_ref()
    }

    /// The text field of an open input dialog, for editing.
    pub fn dialog_input_mut(&mut self) -> Option<&mut LineInput> {
        self.dialog.as_mut().and_then(Dialog::input_mut)
    }

    /// Run one action. `page` is the number of visible rows, used for paging.
    pub fn apply(&mut self, action: Action, page: usize) -> Outcome {
        if self.dialog.is_some() {
            return Outcome::Continue;
        }
        self.status = None;
        let page = page.max(1) as isize;
        let pane = self.active_pane_mut();
        let result: io::Result<()> = match action {
            Action::Quit => return Outcome::Quit,
            Action::CursorUp => {
                pane.move_cursor(-1);
                Ok(())
            }
            Action::CursorDown => {
                pane.move_cursor(1);
                Ok(())
            }
            Action::PageUp => {
                pane.move_cursor(-page);
                Ok(())
            }
            Action::PageDown => {
                pane.move_cursor(page);
                Ok(())
            }
            Action::CursorTop => {
                pane.cursor_top();
                Ok(())
            }
            Action::CursorBottom => {
                pane.cursor_bottom();
                Ok(())
            }
            Action::ToggleMark => {
                pane.toggle_mark();
                Ok(())
            }
            Action::MarkAll => {
                pane.mark_all();
                Ok(())
            }
            Action::Enter => pane.enter().map(|_| ()),
            Action::Parent => pane.go_parent(),
            Action::SwitchPane => {
                self.active = self.active.other();
                Ok(())
            }
            Action::SyncOtherPane => {
                let dir = self.active_pane().cwd().to_path_buf();
                self.pane_mut(self.active.other()).chdir(dir, None)
            }
            Action::ToggleHidden => {
                let show = !self.active_pane().show_hidden();
                self.panes
                    .iter_mut()
                    .try_for_each(|p| p.set_show_hidden(show))
            }
            Action::Refresh => self.panes.iter_mut().try_for_each(Pane::refresh),
            Action::Copy => {
                self.start_transfer(Transfer::Copy);
                Ok(())
            }
            Action::Move => {
                self.start_transfer(Transfer::Move);
                Ok(())
            }
            Action::Delete => {
                self.ask_delete(self.delete_to_trash);
                Ok(())
            }
            Action::DeletePermanently => {
                self.ask_delete(false);
                Ok(())
            }
            Action::Rename => {
                self.ask_rename();
                Ok(())
            }
            Action::MakeDir => {
                self.dialog = Some(Dialog::text_input("Make directory", LineInput::default()));
                self.pending = Some(Pending::MakeDir);
                Ok(())
            }
        };
        if let Err(e) = result {
            self.set_status(format!("{action}: {e}"));
        }
        Outcome::Continue
    }

    /// Answer the open dialog. For an input dialog, [`Choice::Yes`] submits
    /// the text and anything else cancels.
    pub fn choose(&mut self, choice: Choice) {
        let (Some(dialog), Some(pending)) = (self.dialog.take(), self.pending.take()) else {
            self.dialog = None;
            self.pending = None;
            return;
        };
        let text = dialog.input().map(LineInput::text);
        match pending {
            Pending::Delete { paths, to_trash } => {
                if choice == Choice::Yes {
                    self.delete(paths, to_trash);
                }
            }
            Pending::Transfer(mut job) => {
                match choice {
                    Choice::Yes => self.transfer_front(&mut job, true),
                    Choice::No => {
                        job.items.pop_front();
                        job.skipped += 1;
                    }
                    Choice::YesToAll => job.policy = Some(true),
                    Choice::NoToAll => job.policy = Some(false),
                    Choice::Cancel => {
                        job.skipped += job.items.len();
                        job.items.clear();
                    }
                }
                self.run_job(job);
            }
            Pending::Rename { path } => {
                if let (Choice::Yes, Some(name)) = (choice, text) {
                    self.rename(&path, &name);
                }
            }
            Pending::MakeDir => {
                if let (Choice::Yes, Some(name)) = (choice, text) {
                    self.make_dir(&name);
                }
            }
        }
    }

    fn start_transfer(&mut self, kind: Transfer) {
        let items: VecDeque<PathBuf> = self.active_pane().targets().into();
        if items.is_empty() {
            self.set_status(format!("{}: nothing selected", kind.verb()));
            return;
        }
        let dest_dir = self.pane(self.active.other()).cwd().to_path_buf();
        if dest_dir == self.active_pane().cwd() {
            self.set_status(format!(
                "{}: both panes show the same directory",
                kind.verb()
            ));
            return;
        }
        self.run_job(Job {
            kind,
            source: self.active,
            items,
            dest_dir,
            policy: None,
            done: 0,
            skipped: 0,
            errors: Vec::new(),
        });
    }

    /// Process items until one needs an answer, then finish the job.
    fn run_job(&mut self, mut job: Job) {
        while let Some(src) = job.items.front().cloned() {
            let dst = match ops::destination(&src, &job.dest_dir) {
                Ok(dst) => dst,
                Err(e) => {
                    job.errors.push(format!("{}: {e}", file_name(&src)));
                    job.items.pop_front();
                    continue;
                }
            };
            if !ops::exists(&dst) {
                self.transfer_front(&mut job, false);
                continue;
            }
            match job.policy {
                Some(true) => self.transfer_front(&mut job, true),
                Some(false) => {
                    job.items.pop_front();
                    job.skipped += 1;
                }
                None => {
                    self.dialog = Some(conflict_dialog(&src, &dst, &job.dest_dir));
                    self.pending = Some(Pending::Transfer(job));
                    return;
                }
            }
        }
        self.finish_job(job);
    }

    fn transfer_front(&mut self, job: &mut Job, overwrite: bool) {
        let Some(src) = job.items.pop_front() else {
            return;
        };
        let result = ops::destination(&src, &job.dest_dir)
            .and_then(|dst| ops::transfer(job.kind, &src, &dst, overwrite));
        match result {
            Ok(()) => job.done += 1,
            Err(e) => job.errors.push(format!("{}: {e}", file_name(&src))),
        }
    }

    fn finish_job(&mut self, job: Job) {
        self.pane_mut(job.source).clear_marks();
        let refresh = self.refresh_all();
        let mut msg = format!(
            "{} {} to {}",
            job.kind.past(),
            items(job.done),
            job.dest_dir.display()
        );
        if job.skipped > 0 {
            msg.push_str(&format!(", {} skipped", job.skipped));
        }
        if let Some(first) = job.errors.first() {
            let more = match job.errors.len() {
                1 => String::new(),
                n => format!(" (+{} more errors)", n - 1),
            };
            self.set_status(format!("{msg}; failed: {first}{more}"));
        } else {
            self.info(msg);
            if let Err(e) = refresh {
                self.set_status(format!("refresh: {e}"));
            }
        }
    }

    fn refresh_all(&mut self) -> io::Result<()> {
        let a = self.panes[0].refresh();
        let b = self.panes[1].refresh();
        a.and(b)
    }

    fn ask_delete(&mut self, to_trash: bool) {
        let paths = self.active_pane().targets();
        if paths.is_empty() {
            self.set_status("delete: nothing selected");
            return;
        }
        let title = if to_trash {
            format!("Move {} to the trash?", items(paths.len()))
        } else {
            format!("Delete {} permanently?", items(paths.len()))
        };
        let mut lines: Vec<String> = paths
            .iter()
            .take(LIST_MAX)
            .map(|p| entry_label(p))
            .collect();
        if paths.len() > LIST_MAX {
            lines.push(format!("... and {} more", paths.len() - LIST_MAX));
        }
        if !to_trash {
            lines.push("This cannot be undone.".into());
        }
        self.dialog = Some(Dialog::confirm(title, lines, !to_trash));
        self.pending = Some(Pending::Delete { paths, to_trash });
    }

    fn delete(&mut self, paths: Vec<PathBuf>, to_trash: bool) {
        let (done, errors) = if to_trash {
            match ops::move_to_trash(&paths) {
                Ok(()) => (paths.len(), Vec::new()),
                Err(e) => (0, vec![format!("{e}")]),
            }
        } else {
            let mut done = 0;
            let mut errors = Vec::new();
            for p in &paths {
                match ops::remove_permanently(p) {
                    Ok(()) => done += 1,
                    Err(e) => errors.push(format!("{}: {e}", file_name(p))),
                }
            }
            (done, errors)
        };
        self.active_pane_mut().clear_marks();
        let refresh = self.refresh_all();
        let verb = if to_trash {
            "Moved to trash:"
        } else {
            "Deleted"
        };
        match errors.first() {
            Some(first) if to_trash => self.set_status(format!(
                "trash failed: {first} (use delete_permanently to delete without the trash)"
            )),
            Some(first) => self.set_status(format!(
                "Deleted {} of {}; failed: {first}",
                done,
                paths.len()
            )),
            None => {
                self.info(format!("{verb} {}", items(done)));
                if let Err(e) = refresh {
                    self.set_status(format!("refresh: {e}"));
                }
            }
        }
    }

    fn ask_rename(&mut self) {
        let Some(entry) = self
            .active_pane()
            .current()
            .filter(|e| e.kind != EntryKind::Parent)
        else {
            self.set_status("rename: nothing selected");
            return;
        };
        let input = LineInput::for_file_name(&entry.name, entry.is_dir_like());
        let title = format!("Rename {}", entry.name);
        self.pending = Some(Pending::Rename {
            path: entry.path.clone(),
        });
        self.dialog = Some(Dialog::text_input(title, input));
    }

    fn rename(&mut self, path: &Path, name: &str) {
        if path.file_name().is_some_and(|n| n == name) {
            return;
        }
        match ops::rename(path, name) {
            Ok(_) => {
                let r = self.active_pane_mut().reload(Some(name));
                let other = self.pane_mut(self.active.other()).refresh();
                match r.and(other) {
                    Ok(()) => self.info(format!("Renamed to {name}")),
                    Err(e) => self.set_status(format!("refresh: {e}")),
                }
            }
            Err(e) => self.set_status(format!("rename: {e}")),
        }
    }

    fn make_dir(&mut self, name: &str) {
        let parent = self.active_pane().cwd().to_path_buf();
        match ops::make_dir(&parent, name) {
            Ok(made) => {
                let select = made.file_name().map(|n| n.to_string_lossy().into_owned());
                let r = self.active_pane_mut().reload(select.as_deref());
                let other = self.pane_mut(self.active.other()).refresh();
                match r.and(other) {
                    Ok(()) => self.info(format!("Created {name}")),
                    Err(e) => self.set_status(format!("refresh: {e}")),
                }
            }
            Err(e) => self.set_status(format!("make_dir: {e}")),
        }
    }
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.display().to_string())
}

fn items(n: usize) -> String {
    if n == 1 {
        "1 item".into()
    } else {
        format!("{n} items")
    }
}

/// `name` or `name/` for directories.
fn entry_label(p: &Path) -> String {
    let mut s = file_name(p);
    if fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()) {
        s.push(std::path::MAIN_SEPARATOR);
    }
    s
}

fn describe(p: &Path) -> String {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => "directory".into(),
        Ok(m) if m.file_type().is_symlink() => "symbolic link".into(),
        Ok(m) => format!("{} bytes", m.len()),
        Err(e) => e.to_string(),
    }
}

fn conflict_dialog(src: &Path, dst: &Path, dest_dir: &Path) -> Dialog {
    let mtime = |p: &Path| fs::symlink_metadata(p).and_then(|m| m.modified()).ok();
    let age = match (mtime(src), mtime(dst)) {
        (Some(s), Some(d)) if s > d => " (newer)",
        (Some(s), Some(d)) if s < d => " (older)",
        (Some(_), Some(_)) => " (same time)",
        _ => "",
    };
    let both_dirs =
        fs::metadata(src).is_ok_and(|m| m.is_dir()) && fs::metadata(dst).is_ok_and(|m| m.is_dir());
    let mut lines = vec![
        format!("{} already exists in", entry_label(src)),
        format!("{}", dest_dir.display()),
        String::new(),
        format!("Source:      {}{age}", describe(src)),
        format!("Destination: {}", describe(dst)),
    ];
    if both_dirs {
        lines.push("Overwriting merges the directories.".into());
    }
    Dialog::conflict("Destination exists", lines)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn switch_and_sync_panes() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        fs::create_dir(a.path().join("x")).unwrap();
        let mut f = Filer::new(a.path(), b.path(), false).unwrap();
        assert_eq!(f.active(), Side::Left);
        f.apply(Action::SwitchPane, 10);
        assert_eq!(f.active(), Side::Right);
        f.apply(Action::SwitchPane, 10);
        f.apply(Action::SyncOtherPane, 10);
        assert_eq!(f.pane(Side::Left).cwd(), f.pane(Side::Right).cwd());
        assert_eq!(f.apply(Action::Quit, 10), Outcome::Quit);
    }

    /// Two temp dirs with a filer whose left pane (active) is `a`.
    fn setup() -> (tempfile::TempDir, tempfile::TempDir, Filer) {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        fs::write(a.path().join("one.txt"), "1").unwrap();
        fs::write(a.path().join("two.txt"), "2").unwrap();
        fs::create_dir(a.path().join("dir")).unwrap();
        fs::write(a.path().join("dir").join("in.txt"), "in").unwrap();
        let f = Filer::new(a.path(), b.path(), false).unwrap();
        (a, b, f)
    }

    fn select(f: &mut Filer, name: &str) {
        let i = f
            .active_pane()
            .entries()
            .iter()
            .position(|e| e.name == name)
            .unwrap();
        f.active_pane_mut().cursor_top();
        f.active_pane_mut().move_cursor(i as isize);
    }

    fn names(f: &Filer, side: Side) -> Vec<String> {
        f.pane(side)
            .entries()
            .iter()
            .map(|e| e.name.clone())
            .filter(|n| n != "..")
            .collect()
    }

    #[test]
    fn copies_marked_items_to_other_pane() {
        let (_a, b, mut f) = setup();
        select(&mut f, "dir");
        f.apply(Action::ToggleMark, 10);
        f.apply(Action::ToggleMark, 10); // one.txt
        f.apply(Action::Copy, 10);
        assert!(f.dialog().is_none());
        assert_eq!(names(&f, Side::Right), ["dir", "one.txt"]);
        assert_eq!(
            fs::read_to_string(b.path().join("dir/in.txt")).unwrap(),
            "in"
        );
        assert_eq!(f.active_pane().marked_count(), 0);
        assert!(f.status().unwrap().starts_with("Copied 2 items"));
        assert!(!f.status_is_error());
    }

    #[test]
    fn move_takes_cursor_item_when_nothing_marked() {
        let (a, b, mut f) = setup();
        select(&mut f, "two.txt");
        f.apply(Action::Move, 10);
        assert!(!a.path().join("two.txt").exists());
        assert!(b.path().join("two.txt").exists());
        assert_eq!(names(&f, Side::Left), ["dir", "one.txt"]);
    }

    #[test]
    fn conflicts_ask_and_respect_answers() {
        let (_a, b, mut f) = setup();
        fs::write(b.path().join("one.txt"), "old1").unwrap();
        fs::write(b.path().join("two.txt"), "old2").unwrap();
        f.apply(Action::MarkAll, 10);
        f.apply(Action::Copy, 10);
        // "dir" goes through, then one.txt conflicts.
        let d = f.dialog().expect("conflict dialog");
        assert_eq!(d.kind, crate::dialog::DialogKind::Conflict);
        assert!(d.lines[0].starts_with("one.txt"));
        // Movement keys are ignored while a dialog is open.
        f.apply(Action::Quit, 10);
        assert!(f.dialog().is_some());
        f.choose(Choice::No); // skip one.txt
        assert!(f.dialog().is_some(), "two.txt conflicts next");
        f.choose(Choice::Yes); // overwrite two.txt
        assert!(f.dialog().is_none());
        assert_eq!(
            fs::read_to_string(b.path().join("one.txt")).unwrap(),
            "old1"
        );
        assert_eq!(fs::read_to_string(b.path().join("two.txt")).unwrap(), "2");
        assert!(b.path().join("dir/in.txt").exists());
        assert!(f.status().unwrap().contains("1 skipped"));
    }

    #[test]
    fn overwrite_all_and_cancel() {
        let (_a, b, mut f) = setup();
        fs::write(b.path().join("one.txt"), "old1").unwrap();
        fs::write(b.path().join("two.txt"), "old2").unwrap();
        f.apply(Action::MarkAll, 10);
        f.apply(Action::Copy, 10);
        f.choose(Choice::YesToAll);
        assert!(f.dialog().is_none());
        assert_eq!(fs::read_to_string(b.path().join("one.txt")).unwrap(), "1");
        assert_eq!(fs::read_to_string(b.path().join("two.txt")).unwrap(), "2");

        fs::write(b.path().join("one.txt"), "old1").unwrap();
        f.apply(Action::MarkAll, 10);
        f.apply(Action::Move, 10);
        f.choose(Choice::Cancel);
        assert!(f.dialog().is_none());
        assert_eq!(
            fs::read_to_string(b.path().join("one.txt")).unwrap(),
            "old1"
        );
        assert!(_a.path().join("one.txt").exists(), "cancelled item stays");
    }

    #[test]
    fn same_directory_is_rejected() {
        let a = tempfile::tempdir().unwrap();
        fs::write(a.path().join("x"), "").unwrap();
        let mut f = Filer::new(a.path(), a.path(), false).unwrap();
        f.apply(Action::CursorBottom, 10);
        f.apply(Action::Copy, 10);
        assert!(f.status_is_error());
        assert!(f.dialog().is_none());
    }

    #[test]
    fn delete_asks_first() {
        let (a, _b, mut f) = setup();
        select(&mut f, "one.txt");
        f.apply(Action::DeletePermanently, 10);
        let d = f.dialog().expect("confirm");
        assert!(d.danger);
        assert_eq!(d.default_choice(), Choice::No);
        f.choose(Choice::No);
        assert!(a.path().join("one.txt").exists());

        f.apply(Action::DeletePermanently, 10);
        f.choose(Choice::Yes);
        assert!(!a.path().join("one.txt").exists());
        // Cursor stays in place, on the next entry.
        assert_eq!(f.active_pane().current().unwrap().name, "two.txt");
    }

    #[test]
    fn delete_uses_trash_setting() {
        let (_a, _b, mut f) = setup();
        select(&mut f, "one.txt");
        f.apply(Action::Delete, 10);
        assert!(f.dialog().unwrap().title.contains("trash"));
        f.choose(Choice::Cancel);
        f.set_delete_to_trash(false);
        f.apply(Action::Delete, 10);
        assert!(f.dialog().unwrap().title.contains("permanently"));
    }

    #[test]
    fn rename_and_make_dir() {
        let (a, _b, mut f) = setup();
        select(&mut f, "one.txt");
        f.apply(Action::Rename, 10);
        let input = f.dialog_input_mut().unwrap();
        assert_eq!(input.text(), "one.txt");
        input.clear_to_start();
        for c in "uno".chars() {
            input.insert(c);
        }
        f.choose(Choice::Yes);
        assert!(a.path().join("uno.txt").exists());
        assert_eq!(f.active_pane().current().unwrap().name, "uno.txt");

        f.apply(Action::MakeDir, 10);
        for c in "nuevo".chars() {
            f.dialog_input_mut().unwrap().insert(c);
        }
        f.choose(Choice::Yes);
        assert!(a.path().join("nuevo").is_dir());
        assert_eq!(f.active_pane().current().unwrap().name, "nuevo");

        f.apply(Action::MakeDir, 10);
        f.dialog_input_mut().unwrap().insert('z');
        f.choose(Choice::Cancel);
        assert!(!a.path().join("z").exists());
    }
}
