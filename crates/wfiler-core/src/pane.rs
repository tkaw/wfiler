use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use crate::entry::{self, Entry, EntryKind};

/// One side of the two-pane view: a directory, its listing, a cursor and marks.
#[derive(Debug)]
pub struct Pane {
    cwd: PathBuf,
    entries: Vec<Entry>,
    cursor: usize,
    /// Index of the first visible row. Kept here so every front end scrolls
    /// the same way; call [`Pane::scroll_into_view`] before drawing.
    offset: usize,
    marked: HashSet<PathBuf>,
    show_hidden: bool,
}

impl Pane {
    pub fn new(dir: impl Into<PathBuf>, show_hidden: bool) -> io::Result<Self> {
        let cwd = normalize(dir.into())?;
        let entries = entry::read_dir(&cwd, show_hidden)?;
        Ok(Pane {
            cwd,
            entries,
            cursor: 0,
            offset: 0,
            marked: HashSet::new(),
            show_hidden,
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

    pub fn current(&self) -> Option<&Entry> {
        self.entries.get(self.cursor)
    }

    pub fn is_marked(&self, entry: &Entry) -> bool {
        self.marked.contains(&entry.path)
    }

    pub fn marked_count(&self) -> usize {
        self.marked.len()
    }

    pub fn show_hidden(&self) -> bool {
        self.show_hidden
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
        if self.cursor < self.offset {
            self.offset = self.cursor;
        } else if self.cursor >= self.offset + height {
            self.offset = self.cursor + 1 - height;
        }
        let max_offset = self.entries.len().saturating_sub(height);
        self.offset = self.offset.min(max_offset);
    }

    /// Change to `dir`, placing the cursor on `select` if it is listed.
    pub fn chdir(&mut self, dir: impl Into<PathBuf>, select: Option<&str>) -> io::Result<()> {
        let dir = normalize(dir.into())?;
        let entries = entry::read_dir(&dir, self.show_hidden)?;
        self.cwd = dir;
        self.entries = entries;
        self.marked.clear();
        self.offset = 0;
        self.cursor = select
            .and_then(|name| self.entries.iter().position(|e| e.name == name))
            .unwrap_or(0);
        Ok(())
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
}
