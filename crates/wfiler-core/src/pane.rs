use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use crate::entry::{self, Entry, EntryKind};
use crate::search::Matcher;
use crate::sort::SortOrder;

/// One side of the two-pane view: a directory, its listing, a cursor and marks.
#[derive(Debug)]
pub struct Pane {
    cwd: PathBuf,
    /// Everything in the directory (after the hidden-file setting).
    all: Vec<Entry>,
    /// What is shown: `all` narrowed by `filter`. The cursor indexes this.
    entries: Vec<Entry>,
    /// Show only names matching this. Cleared when the directory changes.
    filter: Option<Matcher>,
    cursor: usize,
    /// Index of the first visible row. Kept here so every front end scrolls
    /// the same way; call [`Pane::scroll_into_view`] before drawing.
    offset: usize,
    /// Rows shown, as last given to [`Pane::scroll_into_view`].
    height: usize,
    marked: HashSet<PathBuf>,
    show_hidden: bool,
    /// How entries are ordered. Kept when the directory changes.
    sort: SortOrder,
    /// Directories left behind, newest last ("back").
    back: Vec<Visit>,
    /// Directories gone back from, newest last ("forward").
    forward: Vec<Visit>,
    /// Counts directory reads, so watchers can tell the listing changed.
    generation: u64,
}

/// A directory in the history and the name the cursor was on there.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Visit {
    dir: PathBuf,
    name: Option<String>,
}

/// How many directories each history direction keeps.
const HISTORY_MAX: usize = 100;

fn push_capped(stack: &mut Vec<Visit>, v: Visit) {
    if stack.len() >= HISTORY_MAX {
        stack.remove(0);
    }
    stack.push(v);
}

impl Pane {
    pub fn new(dir: impl Into<PathBuf>, show_hidden: bool) -> io::Result<Self> {
        let cwd = normalize(dir.into())?;
        let sort = SortOrder::default();
        let entries = entry::read_dir(&cwd, show_hidden, &sort)?;
        Ok(Pane {
            cwd,
            all: entries.clone(),
            entries,
            filter: None,
            cursor: 0,
            offset: 0,
            height: 0,
            marked: HashSet::new(),
            show_hidden,
            sort,
            back: Vec::new(),
            forward: Vec::new(),
            generation: 0,
        })
    }

    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn offset(&self) -> usize {
        self.offset
    }

    /// The entries on screen: from the scroll offset, as many as the last
    /// [`Pane::scroll_into_view`] showed (only the cursor's before that).
    pub fn visible(&self) -> &[Entry] {
        if self.height == 0 {
            let c = self.cursor.min(self.entries.len());
            return &self.entries[c..(c + 1).min(self.entries.len())];
        }
        let start = self.offset.min(self.entries.len());
        let end = (start + self.height).min(self.entries.len());
        &self.entries[start..end]
    }

    pub fn current(&self) -> Option<&Entry> {
        self.entries.get(self.cursor)
    }

    pub fn is_marked(&self, entry: &Entry) -> bool {
        self.marked.contains(&entry.path)
    }

    pub fn marked_count(&self) -> usize {
        self.marked.len()
    }

    /// Changes every time the directory is read again (a move, a
    /// refresh, showing hidden files), so a front end or a background
    /// check can tell the listing may have changed.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn show_hidden(&self) -> bool {
        self.show_hidden
    }

    pub fn sort(&self) -> SortOrder {
        self.sort
    }

    /// Re-order the listing. The cursor stays on the same entry, marks and
    /// the filter stay, and the view scrolls only as far as needed to keep
    /// the cursor visible.
    pub fn set_sort(&mut self, order: SortOrder) {
        if order == self.sort {
            return;
        }
        self.sort = order;
        let keep = self.current().map(|e| e.path.clone());
        order.sort(&mut self.all);
        order.sort(&mut self.entries);
        if let Some(i) = keep.and_then(|p| self.entries.iter().position(|e| e.path == p)) {
            self.cursor = i;
        }
    }

    /// The filter in effect, as typed.
    pub fn filter(&self) -> Option<&str> {
        self.filter.as_ref().map(Matcher::query)
    }

    /// Number of entries in the directory, shown or not (without `..`).
    pub fn total_count(&self) -> usize {
        count_real(&self.all)
    }

    /// Number of entries shown (without `..`).
    pub fn shown_count(&self) -> usize {
        count_real(&self.entries)
    }

    /// Show only entries whose name matches `query` (`..` always stays);
    /// `None` or an empty query shows everything. The cursor stays on the
    /// same entry if it is still shown, else goes to the first match. Marks
    /// on entries that get hidden are dropped, so an operation never acts
    /// on files you cannot see.
    pub fn set_filter(&mut self, query: Option<&str>) {
        self.filter = query.and_then(Matcher::new);
        // Off `..` when filtering, so the cursor lands on the first match.
        let keep = self
            .current()
            .filter(|e| self.filter.is_none() || e.kind != EntryKind::Parent)
            .map(|e| e.name.clone());
        self.apply_filter();
        let pos = keep
            .and_then(|n| self.entries.iter().position(|e| e.name == n))
            .or_else(|| {
                self.entries
                    .iter()
                    .position(|e| e.kind != EntryKind::Parent)
            });
        self.cursor = pos.unwrap_or(0);
        self.offset = 0;
    }

    fn apply_filter(&mut self) {
        self.entries = match &self.filter {
            None => self.all.clone(),
            Some(m) => self
                .all
                .iter()
                .filter(|e| e.kind == EntryKind::Parent || m.is_match(&e.name))
                .cloned()
                .collect(),
        };
        let shown: HashSet<&PathBuf> = self.entries.iter().map(|e| &e.path).collect();
        self.marked.retain(|p| shown.contains(p));
    }

    /// Index of the next entry (not `..`) matching `m`, searching from
    /// `from` in the given direction and wrapping around. `from` itself is
    /// checked first only when `inclusive`.
    pub fn find(&self, m: &Matcher, from: usize, forward: bool, inclusive: bool) -> Option<usize> {
        let n = self.entries.len();
        if n == 0 {
            return None;
        }
        let from = from.min(n - 1);
        let start = if inclusive { 0 } else { 1 };
        (start..start + n)
            .map(|k| {
                if forward {
                    (from + k) % n
                } else {
                    (from + n * 2 - k) % n
                }
            })
            .find(|&i| {
                let e = &self.entries[i];
                e.kind != EntryKind::Parent && m.is_match(&e.name)
            })
    }

    /// How many shown entries match `m`, and the 1-based position of the
    /// cursor among them (0 if the cursor is not on a match).
    pub fn match_stats(&self, m: &Matcher) -> (usize, usize) {
        let mut count = 0;
        let mut position = 0;
        for (i, e) in self.entries.iter().enumerate() {
            if e.kind != EntryKind::Parent && m.is_match(&e.name) {
                count += 1;
                if i == self.cursor {
                    position = count;
                }
            }
        }
        (count, position)
    }

    /// Put the cursor on entry `index` (clamped).
    pub fn set_cursor(&mut self, index: usize) {
        self.cursor = index.min(self.entries.len().saturating_sub(1));
    }

    /// Put the cursor on the entry called `name`, if shown.
    pub fn select(&mut self, name: &str) -> bool {
        match self.entries.iter().position(|e| e.name == name) {
            Some(i) => {
                self.cursor = i;
                true
            }
            None => false,
        }
    }

    /// Paths an operation should act on: the marked entries, or the entry
    /// under the cursor when nothing is marked. Never includes `..`.
    pub fn targets(&self) -> Vec<PathBuf> {
        if self.marked.is_empty() {
            self.current()
                .filter(|e| e.kind != EntryKind::Parent)
                .map(|e| vec![e.path.clone()])
                .unwrap_or_default()
        } else {
            self.entries
                .iter()
                .filter(|e| self.marked.contains(&e.path))
                .map(|e| e.path.clone())
                .collect()
        }
    }

    pub fn move_cursor(&mut self, delta: isize) {
        if self.entries.is_empty() {
            self.cursor = 0;
            return;
        }
        let last = self.entries.len() - 1;
        self.cursor = self.cursor.saturating_add_signed(delta).min(last);
    }

    pub fn cursor_top(&mut self) {
        self.cursor = 0;
    }

    pub fn cursor_bottom(&mut self) {
        self.cursor = self.entries.len().saturating_sub(1);
    }

    /// Adjust the scroll offset so the cursor is visible in `height` rows.
    pub fn scroll_into_view(&mut self, height: usize) {
        let height = height.max(1);
        self.height = height;
        if self.cursor < self.offset {
            self.offset = self.cursor;
        } else if self.cursor >= self.offset + height {
            self.offset = self.cursor + 1 - height;
        }
        let max_offset = self.entries.len().saturating_sub(height);
        self.offset = self.offset.min(max_offset);
    }

    /// Change to `dir`, placing the cursor on `select` if it is listed.
    /// Moving to another directory clears the filter.
    ///
    /// Moving to another directory records the one left in the history
    /// (see [`Pane::back`]) and forgets the "forward" directories.
    pub fn chdir(&mut self, dir: impl Into<PathBuf>, select: Option<&str>) -> io::Result<()> {
        self.change_dir(dir.into(), select, true)
    }

    fn change_dir(&mut self, dir: PathBuf, select: Option<&str>, record: bool) -> io::Result<()> {
        let dir = normalize(dir)?;
        let entries = entry::read_dir(&dir, self.show_hidden, &self.sort)?;
        if dir != self.cwd {
            self.filter = None;
            if record {
                let here = self.visit();
                push_capped(&mut self.back, here);
                self.forward.clear();
            }
        }
        self.cwd = dir;
        self.all = entries;
        self.generation += 1;
        self.marked.clear();
        self.apply_filter();
        self.offset = 0;
        self.cursor = select
            .and_then(|name| self.entries.iter().position(|e| e.name == name))
            .unwrap_or(0);
        Ok(())
    }

    fn visit(&self) -> Visit {
        Visit {
            dir: self.cwd.clone(),
            name: self.current().map(|e| e.name.clone()),
        }
    }

    /// Go back to the directory visited before this one, with the cursor
    /// on the entry it was on. Returns `Ok(false)` when there is none.
    /// A directory that can no longer be opened is dropped from the
    /// history and its error returned.
    pub fn back(&mut self) -> io::Result<bool> {
        self.step(true)
    }

    /// Undo a [`Pane::back`]. Returns `Ok(false)` when there is nothing
    /// to go forward to.
    pub fn forward(&mut self) -> io::Result<bool> {
        self.step(false)
    }

    pub fn can_go_back(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_go_forward(&self) -> bool {
        !self.forward.is_empty()
    }

    fn step(&mut self, back: bool) -> io::Result<bool> {
        let target = if back {
            self.back.pop()
        } else {
            self.forward.pop()
        };
        let Some(target) = target else {
            return Ok(false);
        };
        let here = self.visit();
        self.change_dir(target.dir, target.name.as_deref(), false)?;
        let other = if back {
            &mut self.forward
        } else {
            &mut self.back
        };
        push_capped(other, here);
        Ok(true)
    }

    /// Enter the directory under the cursor. Returns `Ok(false)` if the
    /// entry is not a directory.
    pub fn enter(&mut self) -> io::Result<bool> {
        let Some(entry) = self.current() else {
            return Ok(false);
        };
        if entry.kind == EntryKind::Parent {
            self.go_parent()?;
            return Ok(true);
        }
        if !entry.is_dir_like() {
            return Ok(false);
        }
        let path = entry.path.clone();
        self.chdir(path, None)?;
        Ok(true)
    }

    /// Go to the parent directory, keeping the cursor on the directory we
    /// came from. Does nothing at a file-system root.
    pub fn go_parent(&mut self) -> io::Result<()> {
        let Some(parent) = self.cwd.parent().map(Path::to_path_buf) else {
            return Ok(());
        };
        let came_from = self
            .cwd
            .file_name()
            .map(|n| n.to_string_lossy().into_owned());
        self.chdir(parent, came_from.as_deref())
    }

    /// Re-read the current directory, keeping the cursor on the same name
    /// (or at the same position if that entry is gone) and keeping marks
    /// that still exist.
    pub fn refresh(&mut self) -> io::Result<()> {
        let keep = self.current().map(|e| e.name.clone());
        self.reload(keep.as_deref())
    }

    /// Re-read the current directory and put the cursor on `select` if it is
    /// listed, otherwise keep the cursor position.
    pub fn reload(&mut self, select: Option<&str>) -> io::Result<()> {
        let marked = std::mem::take(&mut self.marked);
        let (offset, cursor) = (self.offset, self.cursor);
        let cwd = self.cwd.clone();
        self.chdir(cwd, select)?;
        if !select.is_some_and(|n| self.entries.iter().any(|e| e.name == n)) {
            self.cursor = cursor.min(self.entries.len().saturating_sub(1));
        }
        self.marked = marked
            .into_iter()
            .filter(|p| self.entries.iter().any(|e| &e.path == p))
            .collect();
        self.offset = offset;
        Ok(())
    }

    pub fn clear_marks(&mut self) {
        self.marked.clear();
    }

    pub fn toggle_mark(&mut self) {
        if let Some(e) = self.current() {
            if e.kind != EntryKind::Parent {
                let path = e.path.clone();
                if !self.marked.remove(&path) {
                    self.marked.insert(path);
                }
            }
        }
        self.move_cursor(1);
    }

    /// Mark every entry, or clear all marks if everything is already marked.
    pub fn mark_all(&mut self) {
        let all: HashSet<PathBuf> = self
            .entries
            .iter()
            .filter(|e| e.kind != EntryKind::Parent)
            .map(|e| e.path.clone())
            .collect();
        if self.marked == all {
            self.marked.clear();
        } else {
            self.marked = all;
        }
    }

    pub fn set_show_hidden(&mut self, show: bool) -> io::Result<()> {
        self.show_hidden = show;
        self.refresh()
    }
}

fn count_real(entries: &[Entry]) -> usize {
    entries
        .iter()
        .filter(|e| e.kind != EntryKind::Parent)
        .count()
}

/// Make `dir` absolute and canonical without the `\\?\` prefix on Windows.
fn normalize(dir: PathBuf) -> io::Result<PathBuf> {
    let abs = if dir.is_absolute() {
        dir
    } else {
        std::env::current_dir()?.join(dir)
    };
    let canon = abs.canonicalize()?;
    Ok(strip_verbatim(canon))
}

#[cfg(windows)]
fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p
    }
}

#[cfg(not(windows))]
fn strip_verbatim(p: PathBuf) -> PathBuf {
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn setup() -> tempfile::TempDir {
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("sub")).unwrap();
        fs::write(tmp.path().join("sub").join("inner.txt"), "x").unwrap();
        fs::write(tmp.path().join("file.txt"), "x").unwrap();
        tmp
    }

    #[test]
    fn enter_and_return_keeps_cursor_on_dir() {
        let tmp = setup();
        let mut pane = Pane::new(tmp.path(), false).unwrap();
        // [.., sub, file.txt]
        pane.move_cursor(1);
        assert_eq!(pane.current().unwrap().name, "sub");
        assert!(pane.enter().unwrap());
        assert!(pane.cwd().ends_with("sub"));
        assert!(pane.entries().iter().any(|e| e.name == "inner.txt"));

        pane.go_parent().unwrap();
        assert_eq!(pane.current().unwrap().name, "sub");
    }

    #[test]
    fn enter_on_file_does_nothing() {
        let tmp = setup();
        let mut pane = Pane::new(tmp.path(), false).unwrap();
        pane.cursor_bottom();
        let before = pane.cwd().to_path_buf();
        assert!(!pane.enter().unwrap());
        assert_eq!(pane.cwd(), before);
    }

    #[test]
    fn cursor_is_clamped() {
        let tmp = setup();
        let mut pane = Pane::new(tmp.path(), false).unwrap();
        pane.move_cursor(-5);
        assert_eq!(pane.cursor(), 0);
        pane.move_cursor(100);
        assert_eq!(pane.cursor(), pane.entries().len() - 1);
    }

    #[test]
    fn marks_and_targets() {
        let tmp = setup();
        let mut pane = Pane::new(tmp.path(), false).unwrap();
        // Cursor on "..": no targets.
        assert!(pane.targets().is_empty());
        pane.toggle_mark(); // ".." is never marked; cursor moves to "sub"
        assert_eq!(pane.marked_count(), 0);
        pane.toggle_mark(); // marks "sub"
        assert_eq!(pane.marked_count(), 1);
        assert_eq!(pane.targets().len(), 1);
        pane.mark_all();
        assert_eq!(pane.marked_count(), 2);
        pane.mark_all();
        assert_eq!(pane.marked_count(), 0);
    }

    #[test]
    fn refresh_keeps_position_when_entry_vanishes() {
        let tmp = setup();
        let mut pane = Pane::new(tmp.path(), false).unwrap();
        pane.cursor_bottom(); // file.txt
        fs::remove_file(tmp.path().join("file.txt")).unwrap();
        pane.refresh().unwrap();
        assert_eq!(pane.current().unwrap().name, "sub");
    }

    fn names(pane: &Pane) -> Vec<&str> {
        pane.entries().iter().map(|e| e.name.as_str()).collect()
    }

    #[test]
    fn filter_narrows_and_keeps_parent() {
        let tmp = tempfile::tempdir().unwrap();
        for n in ["a.txt", "b.TXT", "c.md", "報告書.txt"] {
            fs::write(tmp.path().join(n), "").unwrap();
        }
        let mut pane = Pane::new(tmp.path(), false).unwrap();
        pane.select("c.md");
        pane.toggle_mark(); // marks c.md
        pane.select("a.txt");
        pane.toggle_mark(); // marks a.txt
        assert_eq!(pane.marked_count(), 2);

        pane.set_filter(Some("*.txt"));
        assert_eq!(names(&pane), ["..", "a.txt", "b.TXT", "報告書.txt"]);
        assert_eq!((pane.shown_count(), pane.total_count()), (3, 4));
        assert_eq!(pane.filter(), Some("*.txt"));
        // The hidden c.md lost its mark; a.txt kept its.
        assert_eq!(pane.marked_count(), 1);
        let targets = pane.targets();
        assert_eq!(targets.len(), 1);
        assert!(targets[0].ends_with("a.txt"));

        // Refresh keeps the filter; a new matching file shows up.
        fs::write(tmp.path().join("d.txt"), "").unwrap();
        pane.refresh().unwrap();
        assert!(names(&pane).contains(&"d.txt"));

        pane.set_filter(Some("報告"));
        assert_eq!(names(&pane), ["..", "報告書.txt"]);
        assert_eq!(pane.current().unwrap().name, "報告書.txt");

        pane.set_filter(None);
        assert_eq!(pane.shown_count(), 5);
        assert_eq!(pane.current().unwrap().name, "報告書.txt");
    }

    #[test]
    fn changing_directory_clears_filter() {
        let tmp = setup();
        let mut pane = Pane::new(tmp.path(), false).unwrap();
        pane.set_filter(Some("sub"));
        assert_eq!(names(&pane), ["..", "sub"]);
        assert!(pane.enter().unwrap());
        assert_eq!(pane.filter(), None);
        pane.go_parent().unwrap();
        assert_eq!(names(&pane), ["..", "sub", "file.txt"]);
    }

    #[test]
    fn find_wraps_and_skips_parent() {
        let tmp = tempfile::tempdir().unwrap();
        for n in ["a1", "b", "a2"] {
            fs::write(tmp.path().join(n), "").unwrap();
        }
        // [.., a1, a2, b]
        let pane = Pane::new(tmp.path(), false).unwrap();
        let m = Matcher::new("a").unwrap();
        assert_eq!(pane.find(&m, 0, true, true), Some(1));
        assert_eq!(pane.find(&m, 1, true, true), Some(1));
        assert_eq!(pane.find(&m, 1, true, false), Some(2));
        assert_eq!(pane.find(&m, 2, true, false), Some(1));
        assert_eq!(pane.find(&m, 1, false, false), Some(2));
        assert_eq!(pane.find(&m, 3, false, false), Some(2));
        assert_eq!(pane.find(&Matcher::new("zz").unwrap(), 0, true, true), None);
        assert_eq!(pane.match_stats(&m), (2, 0));
    }

    #[test]
    fn sort_keeps_cursor_marks_and_filter() {
        use crate::sort::SortKey;
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir(tmp.path().join("dir")).unwrap();
        for (n, size) in [
            ("f10.txt", 1),
            ("f2.txt", 300),
            ("big.log", 5000),
            ("x.txt", 20),
        ] {
            fs::write(tmp.path().join(n), vec![0u8; size]).unwrap();
        }
        let mut pane = Pane::new(tmp.path(), false).unwrap();
        assert_eq!(
            names(&pane),
            ["..", "dir", "big.log", "f2.txt", "f10.txt", "x.txt"]
        );
        pane.select("x.txt");
        pane.toggle_mark();
        pane.set_filter(Some("*.txt"));
        pane.select("f2.txt");

        let mut order = pane.sort();
        order.pick(SortKey::Size);
        pane.set_sort(order);
        assert_eq!(names(&pane), ["..", "f2.txt", "x.txt", "f10.txt"]);
        assert_eq!(pane.current().unwrap().name, "f2.txt");
        assert_eq!(pane.marked_count(), 1);
        assert_eq!(pane.filter(), Some("*.txt"));

        // Clearing the filter and changing directory keep the order.
        pane.set_filter(None);
        assert_eq!(
            names(&pane),
            ["..", "dir", "big.log", "f2.txt", "x.txt", "f10.txt"]
        );
        pane.select("dir");
        pane.enter().unwrap();
        pane.go_parent().unwrap();
        assert_eq!(pane.sort().key, SortKey::Size);
        assert_eq!(names(&pane)[2], "big.log");
    }

    #[test]
    fn scroll_follows_cursor() {
        let tmp = tempfile::tempdir().unwrap();
        for i in 0..20 {
            fs::write(tmp.path().join(format!("f{i:02}")), "").unwrap();
        }
        let mut pane = Pane::new(tmp.path(), false).unwrap();
        pane.move_cursor(10);
        pane.scroll_into_view(5);
        assert_eq!(pane.offset(), 6);
        pane.cursor_top();
        pane.scroll_into_view(5);
        assert_eq!(pane.offset(), 0);
    }

    fn name(p: &Pane) -> String {
        p.current().unwrap().name.clone()
    }

    #[test]
    fn history_goes_back_and_forward() {
        let tmp = setup();
        fs::create_dir(tmp.path().join("sub").join("deep")).unwrap();
        let mut p = Pane::new(tmp.path(), false).unwrap();
        let root = p.cwd().to_path_buf();
        assert!(!p.can_go_back());
        assert!(!p.back().unwrap());

        p.select("sub");
        p.enter().unwrap(); // root -> sub
        p.select("deep");
        p.enter().unwrap(); // sub -> deep
        assert!(p.cwd().ends_with("deep"));
        // Refreshing is not a move.
        p.refresh().unwrap();

        assert!(p.back().unwrap());
        assert!(p.cwd().ends_with("sub"));
        assert_eq!(name(&p), "deep", "cursor back where it was");
        assert!(p.back().unwrap());
        assert_eq!(p.cwd(), root);
        assert_eq!(name(&p), "sub");
        assert!(!p.back().unwrap());

        assert!(p.forward().unwrap());
        assert!(p.forward().unwrap());
        assert!(p.cwd().ends_with("deep"));
        assert!(!p.forward().unwrap());

        // A new move forgets the forward list; going up counts as a move.
        p.back().unwrap();
        p.go_parent().unwrap();
        assert_eq!(p.cwd(), root);
        assert!(!p.can_go_forward());
        p.back().unwrap();
        assert!(p.cwd().ends_with("sub"));
    }

    #[test]
    fn history_skips_removed_dirs() {
        let tmp = setup();
        let mut p = Pane::new(tmp.path().join("sub"), false).unwrap();
        p.chdir(tmp.path(), None).unwrap();
        fs::remove_dir_all(tmp.path().join("sub")).unwrap();
        assert!(p.back().is_err());
        assert_eq!(p.cwd(), normalize(tmp.path().to_path_buf()).unwrap());
        // The dead entry is gone.
        assert!(!p.can_go_back());
    }

    #[test]
    fn history_is_capped() {
        let tmp = setup();
        let mut p = Pane::new(tmp.path(), false).unwrap();
        let sub = tmp.path().join("sub");
        for _ in 0..(HISTORY_MAX + 20) {
            p.chdir(&sub, None).unwrap();
            p.chdir(tmp.path(), None).unwrap();
        }
        assert_eq!(p.back.len(), HISTORY_MAX);
    }
}
