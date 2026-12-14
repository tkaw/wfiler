use std::collections::{HashSet, VecDeque};
use std::io;
use std::ops::{Index, Range};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::entry::{self, Entry, EntryKind};
use crate::search::Matcher;
use crate::sort::SortOrder;

/// One side of the two-pane view: a directory, its listing, a cursor and marks.
#[derive(Debug)]
pub struct Pane {
    cwd: PathBuf,
    /// Everything in the directory (after the hidden-file setting), in
    /// `sort` order. When both panes show the same directory they share
    /// one listing, read once.
    all: Arc<Vec<Entry>>,
    /// What is shown: positions in `all` of the entries matching `filter`,
    /// ascending; `None` when everything is shown. Indices rather than
    /// copies, so a filter over a huge directory costs little memory.
    shown: Option<Vec<u32>>,
    /// Show only names matching this. Cleared when the directory changes.
    filter: Option<Matcher>,
    /// Index into [`Pane::entries`].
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
    /// Where the cursor was in directories left before, oldest first, so
    /// coming back to one (by any route) puts the cursor where it was.
    places: VecDeque<Place>,
    /// Counts directory reads, so watchers can tell the listing changed.
    generation: u64,
}

/// The entries a pane shows, in order: a cheap view that indexes and
/// iterates like a slice.
#[derive(Debug, Clone, Copy)]
pub struct Entries<'a> {
    all: &'a [Entry],
    shown: Option<&'a [u32]>,
}

impl<'a> Entries<'a> {
    pub fn len(&self) -> usize {
        self.shown.map_or(self.all.len(), <[u32]>::len)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, i: usize) -> Option<&'a Entry> {
        match self.shown {
            Some(s) => s.get(i).map(|&k| &self.all[k as usize]),
            None => self.all.get(i),
        }
    }

    pub fn iter(&self) -> Iter<'a> {
        Iter {
            entries: *self,
            range: 0..self.len(),
        }
    }

    /// The entries in `range` (clamped).
    fn slice(&self, range: Range<usize>) -> Entries<'a> {
        let end = range.end.min(self.len());
        let start = range.start.min(end);
        match self.shown {
            Some(s) => Entries {
                all: self.all,
                shown: Some(&s[start..end]),
            },
            None => Entries {
                all: &self.all[start..end],
                shown: None,
            },
        }
    }
}

impl Index<usize> for Entries<'_> {
    type Output = Entry;

    fn index(&self, i: usize) -> &Entry {
        match self.get(i) {
            Some(e) => e,
            None => panic!("entry {i} out of range ({} shown)", self.len()),
        }
    }
}

impl<'a> IntoIterator for Entries<'a> {
    type Item = &'a Entry;
    type IntoIter = Iter<'a>;

    fn into_iter(self) -> Iter<'a> {
        self.iter()
    }
}

/// Iterator over [`Entries`].
#[derive(Debug, Clone)]
pub struct Iter<'a> {
    entries: Entries<'a>,
    range: Range<usize>,
}

impl<'a> Iterator for Iter<'a> {
    type Item = &'a Entry;

    fn next(&mut self) -> Option<&'a Entry> {
        self.range.next().and_then(|i| self.entries.get(i))
    }

    fn nth(&mut self, n: usize) -> Option<&'a Entry> {
        self.range.nth(n).and_then(|i| self.entries.get(i))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.range.size_hint()
    }
}

impl DoubleEndedIterator for Iter<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        self.range.next_back().and_then(|i| self.entries.get(i))
    }
}

impl ExactSizeIterator for Iter<'_> {}

/// A directory in the history and the name the cursor was on there.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Visit {
    dir: PathBuf,
    name: Option<String>,
}

/// Where the cursor was when a directory was left.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Place {
    dir: PathBuf,
    name: String,
    offset: usize,
}

/// How many directories [`Pane`] remembers the cursor position of. Kept in
/// memory only, for this session; never written to disk.
const PLACES_MAX: usize = 200;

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
        Self::with_sort(dir, show_hidden, SortOrder::default())
    }

    /// A pane on `dir` listed in `sort` order from the start.
    pub fn with_sort(
        dir: impl Into<PathBuf>,
        show_hidden: bool,
        sort: SortOrder,
    ) -> io::Result<Self> {
        let cwd = normalize(dir.into())?;
        let all = Arc::new(entry::read_dir(&cwd, show_hidden, &sort)?);
        Ok(Self::from_listing(cwd, all, show_hidden, sort))
    }

    /// A pane on `dir` next to `other`: when it is the same directory,
    /// `other`'s listing is used instead of reading it a second time.
    pub fn beside(other: &Pane, dir: impl Into<PathBuf>) -> io::Result<Self> {
        let cwd = normalize(dir.into())?;
        if cwd != other.cwd {
            return Self::with_sort(cwd, other.show_hidden, other.sort);
        }
        Ok(Self::from_listing(
            cwd,
            other.all.clone(),
            other.show_hidden,
            other.sort,
        ))
    }

    fn from_listing(
        cwd: PathBuf,
        all: Arc<Vec<Entry>>,
        show_hidden: bool,
        sort: SortOrder,
    ) -> Self {
        Pane {
            cwd,
            all,
            shown: None,
            filter: None,
            cursor: 0,
            offset: 0,
            height: 0,
            marked: HashSet::new(),
            show_hidden,
            sort,
            back: Vec::new(),
            forward: Vec::new(),
            places: VecDeque::new(),
            generation: 0,
        }
    }

    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    /// The entries shown, in order. The cursor indexes this.
    pub fn entries(&self) -> Entries<'_> {
        Entries {
            all: &self.all,
            shown: self.shown.as_deref(),
        }
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn offset(&self) -> usize {
        self.offset
    }

    /// The entries on screen: from the scroll offset, as many as the last
    /// [`Pane::scroll_into_view`] showed (only the cursor's before that).
    pub fn visible(&self) -> Entries<'_> {
        let entries = self.entries();
        if self.height == 0 {
            let c = self.cursor;
            return entries.slice(c..c + 1);
        }
        entries.slice(self.offset..self.offset + self.height)
    }

    pub fn current(&self) -> Option<&Entry> {
        self.entries().get(self.cursor)
    }

    /// Position in `all` of the entry under the cursor.
    fn current_index(&self) -> Option<usize> {
        match &self.shown {
            Some(s) => s.get(self.cursor).map(|&k| k as usize),
            None => (self.cursor < self.all.len()).then_some(self.cursor),
        }
    }

    /// Where the entry at `all[index]` is in the shown list, if shown.
    fn shown_position(&self, index: usize) -> Option<usize> {
        match &self.shown {
            Some(s) => s.binary_search(&(index as u32)).ok(),
            None => (index < self.all.len()).then_some(index),
        }
    }

    pub fn is_marked(&self, entry: &Entry) -> bool {
        !self.marked.is_empty() && self.marked.contains(&entry.path)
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
        let keep = self.current_index();
        // Sort positions rather than the entries themselves, so the shown
        // list and the cursor can follow each entry to its new place.
        // A listing shared with the other pane is copied first.
        let all = Arc::make_mut(&mut self.all);
        let mut order_of: Vec<u32> = (0..all.len() as u32).collect();
        order_of.sort_by(|&i, &j| order.compare(&all[i as usize], &all[j as usize]));
        // new_place[old position] = new position.
        let mut new_place = vec![0u32; order_of.len()];
        for (new, &old) in order_of.iter().enumerate() {
            new_place[old as usize] = new as u32;
        }
        permute(all, &new_place);
        if let Some(shown) = &mut self.shown {
            for k in shown.iter_mut() {
                *k = new_place[*k as usize];
            }
            shown.sort_unstable();
        }
        if let Some(i) = keep.and_then(|k| self.shown_position(new_place[k] as usize)) {
            self.cursor = i;
        }
    }

    /// The filter in effect, as typed.
    pub fn filter(&self) -> Option<&str> {
        self.filter.as_ref().map(Matcher::query)
    }

    /// Number of entries in the directory, shown or not (without `..`).
    pub fn total_count(&self) -> usize {
        count_real(self.all.len(), self.all.first())
    }

    /// Number of entries shown (without `..`).
    pub fn shown_count(&self) -> usize {
        let e = self.entries();
        count_real(e.len(), e.get(0))
    }

    /// Show only entries whose name matches `query` (`..` always stays);
    /// `None` or an empty query shows everything. The cursor stays on the
    /// same entry if it is still shown, else goes to the first match. Marks
    /// on entries that get hidden are dropped, so an operation never acts
    /// on files you cannot see.
    pub fn set_filter(&mut self, query: Option<&str>) {
        let new = query.and_then(Matcher::new);
        // Off `..` when filtering, so the cursor lands on the first match.
        let keep = self
            .current_index()
            .filter(|&k| new.is_none() || self.all[k].kind != EntryKind::Parent);
        let prev = std::mem::replace(&mut self.filter, new);
        self.apply_filter(prev.as_ref());
        let pos = keep.and_then(|k| self.shown_position(k)).or_else(|| {
            self.entries()
                .iter()
                .position(|e| e.kind != EntryKind::Parent)
        });
        self.cursor = pos.unwrap_or(0);
        self.offset = 0;
    }

    /// Work out `shown` from `filter`. `prev` is the filter `shown` was
    /// made with, if it is still valid for `all`: when the new filter only
    /// narrows it (one more character typed), only the entries already
    /// shown are looked at again.
    fn apply_filter(&mut self, prev: Option<&Matcher>) {
        let old = self.shown.take();
        self.shown = self.filter.as_ref().map(|m| {
            let all = &self.all;
            let keep = |&i: &u32| {
                let e = &all[i as usize];
                e.kind == EntryKind::Parent || m.is_match(&e.name)
            };
            match (prev, old) {
                (Some(p), Some(old)) if m.narrows(p) => old.into_iter().filter(keep).collect(),
                _ => (0..all.len() as u32).filter(keep).collect(),
            }
        });
        self.retain_shown_marks();
    }

    /// Drop marks on entries that are not shown.
    fn retain_shown_marks(&mut self) {
        if self.marked.is_empty() {
            return;
        }
        let marked = std::mem::take(&mut self.marked);
        self.marked = self
            .entries()
            .iter()
            .filter(|e| marked.contains(&e.path))
            .map(|e| e.path.clone())
            .collect();
    }

    /// Index of the next entry (not `..`) matching `m`, searching from
    /// `from` in the given direction and wrapping around. `from` itself is
    /// checked first only when `inclusive`.
    pub fn find(&self, m: &Matcher, from: usize, forward: bool, inclusive: bool) -> Option<usize> {
        let entries = self.entries();
        let n = entries.len();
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
                let e = &entries[i];
                e.kind != EntryKind::Parent && m.is_match(&e.name)
            })
    }

    /// How many shown entries match `m`, and the 1-based position of the
    /// cursor among them (0 if the cursor is not on a match).
    pub fn match_stats(&self, m: &Matcher) -> (usize, usize) {
        let mut count = 0;
        let mut position = 0;
        for (i, e) in self.entries().iter().enumerate() {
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
        self.cursor = index.min(self.entries().len().saturating_sub(1));
    }

    /// Position of the shown entry called `name`.
    pub(crate) fn position_of(&self, name: &str) -> Option<usize> {
        self.entries().iter().position(|e| e.name == name)
    }

    /// Put the cursor on the entry called `name`, if shown.
    pub fn select(&mut self, name: &str) -> bool {
        match self.position_of(name) {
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
            self.entries()
                .iter()
                .filter(|e| self.marked.contains(&e.path))
                .map(|e| e.path.clone())
                .collect()
        }
    }

    pub fn move_cursor(&mut self, delta: isize) {
        let len = self.entries().len();
        if len == 0 {
            self.cursor = 0;
            return;
        }
        self.cursor = self.cursor.saturating_add_signed(delta).min(len - 1);
    }

    pub fn cursor_top(&mut self) {
        self.cursor = 0;
    }

    pub fn cursor_bottom(&mut self) {
        self.cursor = self.entries().len().saturating_sub(1);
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
        let max_offset = self.entries().len().saturating_sub(height);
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

    /// Like [`Pane::chdir`] to the directory `other` shows, using its
    /// listing instead of reading the directory again.
    pub fn chdir_like(&mut self, other: &Pane, select: Option<&str>) -> io::Result<()> {
        match self.listing_from(other) {
            Some(all) => {
                self.install(other.cwd.clone(), all, select, true);
                Ok(())
            }
            None => self.chdir(other.cwd.clone(), select),
        }
    }

    /// `other`'s listing, for showing the same directory here: shared when
    /// sorted the same way, else a sorted copy. `None` when the
    /// hidden-file settings differ, so the directory must be read.
    fn listing_from(&self, other: &Pane) -> Option<Arc<Vec<Entry>>> {
        if other.show_hidden != self.show_hidden {
            return None;
        }
        if other.sort == self.sort {
            return Some(other.all.clone());
        }
        let mut all = (*other.all).clone();
        self.sort.sort(&mut all);
        Some(Arc::new(all))
    }

    fn change_dir(&mut self, dir: PathBuf, select: Option<&str>, record: bool) -> io::Result<()> {
        let dir = normalize(dir)?;
        let all = Arc::new(entry::read_dir(&dir, self.show_hidden, &self.sort)?);
        self.install(dir, all, select, record);
        Ok(())
    }

    /// Show `all` as the listing of `dir`.
    fn install(&mut self, dir: PathBuf, all: Arc<Vec<Entry>>, select: Option<&str>, record: bool) {
        let moved = dir != self.cwd;
        if moved {
            self.filter = None;
            if record {
                let here = self.visit();
                push_capped(&mut self.back, here);
                self.forward.clear();
            }
            self.remember_place();
        }
        self.cwd = dir;
        self.all = all;
        self.generation += 1;
        self.marked.clear();
        self.shown = None;
        self.apply_filter(None);
        self.offset = 0;
        if !moved {
            self.cursor = select.and_then(|n| self.position_of(n)).unwrap_or(0);
            return;
        }
        // Coming back to a directory: unless told where to go, put the
        // cursor where it was when we left, and the view scrolled as it was
        // when the cursor ends up on that same entry.
        let place = self.take_place();
        let name = select.or(place.as_ref().map(|p| p.name.as_str()));
        self.cursor = name.and_then(|n| self.position_of(n)).unwrap_or(0);
        if let Some(p) = place {
            if self.current().is_some_and(|e| e.name == p.name) {
                self.offset = p.offset.min(self.cursor);
            }
        }
    }

    /// Note where the cursor is in the current directory, for
    /// [`Pane::take_place`] when we come back.
    fn remember_place(&mut self) {
        let Some(name) = self.current().map(|e| e.name.clone()) else {
            return;
        };
        let cwd = self.cwd.clone();
        self.places.retain(|p| p.dir != cwd);
        if self.places.len() >= PLACES_MAX {
            self.places.pop_front();
        }
        self.places.push_back(Place {
            dir: cwd,
            name,
            offset: self.offset,
        });
    }

    /// The remembered place in the current directory, if any. Taken out of
    /// the memory: it is noted again when we leave.
    fn take_place(&mut self) -> Option<Place> {
        let i = self.places.iter().position(|p| p.dir == self.cwd)?;
        self.places.remove(i)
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

    /// Like [`Pane::refresh`], taking the listing from `other` when it
    /// shows the same directory (and has just been refreshed), instead of
    /// reading the directory a second time.
    pub fn refresh_like(&mut self, other: &Pane) -> io::Result<()> {
        if other.cwd != self.cwd {
            return self.refresh();
        }
        let Some(all) = self.listing_from(other) else {
            return self.refresh();
        };
        let keep = self.current().map(|e| e.name.clone());
        self.keeping_place(keep.as_deref(), |p, select| {
            p.install(other.cwd.clone(), all, select, true);
            Ok(())
        })
    }

    /// Re-read the current directory and put the cursor on `select` if it is
    /// listed, otherwise keep the cursor position.
    pub fn reload(&mut self, select: Option<&str>) -> io::Result<()> {
        self.keeping_place(select, |p, select| {
            let cwd = p.cwd.clone();
            p.chdir(cwd, select)
        })
    }

    /// Run `load` (which installs a new listing of the same directory),
    /// then restore the scroll position, the cursor position unless
    /// `select` was found, and the marks on entries still shown.
    fn keeping_place(
        &mut self,
        select: Option<&str>,
        load: impl FnOnce(&mut Self, Option<&str>) -> io::Result<()>,
    ) -> io::Result<()> {
        let marked = std::mem::take(&mut self.marked);
        let (offset, cursor) = (self.offset, self.cursor);
        load(self, select)?;
        if !select.is_some_and(|n| self.position_of(n).is_some()) {
            self.cursor = cursor.min(self.entries().len().saturating_sub(1));
        }
        self.marked = marked;
        self.retain_shown_marks();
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

    /// Mark the shown entries whose path is in `paths` (other marks stay).
    pub(crate) fn add_marks<'a>(&mut self, paths: impl IntoIterator<Item = &'a PathBuf>) {
        let paths: HashSet<&PathBuf> = paths.into_iter().collect();
        if paths.is_empty() {
            return;
        }
        let add: Vec<PathBuf> = self
            .entries()
            .iter()
            .filter(|e| e.kind != EntryKind::Parent && paths.contains(&e.path))
            .map(|e| e.path.clone())
            .collect();
        self.marked.extend(add);
    }

    /// Mark every entry, or clear all marks if everything is already marked.
    pub fn mark_all(&mut self) {
        let all: HashSet<PathBuf> = self
            .entries()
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

    /// [`Pane::set_show_hidden`] after `other` did the same, taking its
    /// listing when both show the same directory.
    pub fn set_show_hidden_like(&mut self, show: bool, other: &Pane) -> io::Result<()> {
        self.show_hidden = show;
        self.refresh_like(other)
    }
}

/// Set both panes' sort order. When they share a listing it is sorted
/// once, in place, and shared again.
pub(crate) fn sort_pair(a: &mut Pane, b: &mut Pane, order: SortOrder) {
    let shared = Arc::ptr_eq(&a.all, &b.all) && a.sort == b.sort;
    if !shared || order == a.sort {
        a.set_sort(order);
        b.set_sort(order);
        return;
    }
    // Let go of `b`'s reference so `a` can sort without copying, then
    // give `b` the result; `b` keeps its cursor, filter and marks.
    let keep = b.current().map(|e| e.name.clone());
    let marked = std::mem::take(&mut b.marked);
    b.all = Arc::default();
    b.shown = None;
    a.set_sort(order);
    b.sort = order;
    b.all = a.all.clone();
    b.apply_filter(None);
    b.marked = marked;
    b.retain_shown_marks();
    let pos = keep.and_then(|n| b.position_of(&n)).unwrap_or(0);
    b.set_cursor(pos);
}

/// Move each `items[i]` to `items[new_place[i]]`.
fn permute<T>(items: &mut [T], new_place: &[u32]) {
    let mut place = new_place.to_vec();
    for i in 0..items.len() {
        // Swap the item at `i` to where it belongs until the one that
        // belongs at `i` arrives.
        while place[i] as usize != i {
            let j = place[i] as usize;
            items.swap(i, j);
            place.swap(i, j);
        }
    }
}

/// Entries not counting `..`, which is always first when present.
fn count_real(len: usize, first: Option<&Entry>) -> usize {
    len - usize::from(first.is_some_and(|e| e.kind == EntryKind::Parent))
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
    fn filter_narrows_and_widens_while_typing() {
        let tmp = tempfile::tempdir().unwrap();
        for n in ["abc", "abd", "xab", "b", "ABx"] {
            fs::write(tmp.path().join(n), "").unwrap();
        }
        let mut pane = Pane::new(tmp.path(), false).unwrap();
        let mut typed = |q: &str| {
            pane.set_filter(Some(q));
            names(&pane)
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        };
        assert_eq!(typed("a"), ["..", "abc", "abd", "ABx", "xab"]);
        assert_eq!(typed("ab"), ["..", "abc", "abd", "ABx", "xab"]);
        assert_eq!(typed("abc"), ["..", "abc"]);
        // Deleting a character widens again.
        assert_eq!(typed("ab"), ["..", "abc", "abd", "ABx", "xab"]);
        // Upper case switches to exact case: not a narrowing.
        assert_eq!(typed("AB"), ["..", "ABx"]);
        assert_eq!(typed("A"), ["..", "ABx"]);
        assert_eq!(typed("*b"), ["..", "b", "xab"]);
    }

    #[test]
    fn sort_with_filter_keeps_the_same_entries_shown() {
        use crate::sort::SortKey;
        let tmp = tempfile::tempdir().unwrap();
        for (i, n) in ["c.txt", "a.md", "b.txt", "d.txt", "e.md"]
            .iter()
            .enumerate()
        {
            fs::write(tmp.path().join(n), vec![0u8; 10 * (5 - i)]).unwrap();
        }
        let mut pane = Pane::new(tmp.path(), false).unwrap();
        pane.set_filter(Some("txt"));
        pane.select("d.txt");
        let mut order = pane.sort();
        order.pick(SortKey::Size);
        pane.set_sort(order);
        assert_eq!(names(&pane), ["..", "c.txt", "b.txt", "d.txt"]);
        assert_eq!(pane.current().unwrap().name, "d.txt");
        pane.set_filter(None);
        assert_eq!(
            names(&pane),
            ["..", "c.txt", "a.md", "b.txt", "d.txt", "e.md"]
        );
        assert_eq!(pane.current().unwrap().name, "d.txt");
    }

    #[test]
    fn panes_on_one_directory_share_the_listing() {
        use crate::sort::SortKey;
        let tmp = setup();
        fs::write(tmp.path().join("big"), vec![0u8; 100]).unwrap();
        let mut a = Pane::new(tmp.path(), false).unwrap();
        let mut b = Pane::beside(&a, tmp.path()).unwrap();
        assert!(Arc::ptr_eq(&a.all, &b.all));
        b.select("file.txt");
        b.toggle_mark();

        // Sorting both keeps them shared and keeps b's place and marks.
        let mut order = a.sort();
        order.pick(SortKey::Size);
        sort_pair(&mut a, &mut b, order);
        assert!(Arc::ptr_eq(&a.all, &b.all));
        assert_eq!(names(&b), ["..", "sub", "big", "file.txt"]);
        assert_eq!(b.marked_count(), 1);
        assert_eq!(b.current().unwrap().name, "file.txt");

        // Sorting one pane copies the listing; the other is untouched.
        a.set_sort(SortOrder::default());
        assert!(!Arc::ptr_eq(&a.all, &b.all));
        assert_eq!(names(&a), ["..", "sub", "big", "file.txt"]);
        assert_eq!(b.sort().key, SortKey::Size);

        // A refresh takes the other's listing, sorted the pane's own way.
        fs::write(tmp.path().join("new"), "").unwrap();
        a.refresh().unwrap();
        b.refresh_like(&a).unwrap();
        assert_eq!(names(&b), ["..", "sub", "big", "file.txt", "new"]);
        assert_eq!(b.current().unwrap().name, "file.txt");
        assert_eq!(b.marked_count(), 1);
        b.set_sort(a.sort());
        b.refresh_like(&a).unwrap();
        assert!(Arc::ptr_eq(&a.all, &b.all));

        // Another directory is read on its own.
        let c = Pane::beside(&a, tmp.path().join("sub")).unwrap();
        assert_eq!(names(&c), ["..", "inner.txt"]);
        let mut d = Pane::new(tmp.path().join("sub"), false).unwrap();
        d.chdir_like(&a, Some("file.txt")).unwrap();
        assert!(Arc::ptr_eq(&a.all, &d.all));
        assert_eq!(d.current().unwrap().name, "file.txt");
        assert!(d.can_go_back());
    }

    #[test]
    fn permute_moves_items() {
        let mut v = vec!['a', 'b', 'c', 'd'];
        permute(&mut v, &[2, 0, 3, 1]);
        assert_eq!(v, ['b', 'd', 'a', 'c']);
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
    fn revisiting_a_dir_restores_its_cursor() {
        let tmp = setup();
        fs::create_dir(tmp.path().join("other")).unwrap();
        fs::write(tmp.path().join("sub").join("a.txt"), "x").unwrap();
        fs::write(tmp.path().join("sub").join("z.txt"), "x").unwrap();
        let sub = tmp.path().join("sub");
        let other = tmp.path().join("other");
        let mut p = Pane::new(&sub, false).unwrap();
        p.select("z.txt");
        // Leave by a jump (not up or back), wander, and come back the same way.
        p.chdir(&other, None).unwrap();
        assert_eq!(name(&p), "..", "a new directory starts at the top");
        p.chdir(tmp.path(), None).unwrap();
        p.chdir(&sub, None).unwrap();
        assert_eq!(name(&p), "z.txt");
        // Entering from the parent also restores it.
        p.go_parent().unwrap();
        assert_eq!(name(&p), "sub");
        p.enter().unwrap();
        assert_eq!(name(&p), "z.txt");
        // An explicit choice wins over the remembered place.
        p.chdir(&other, None).unwrap();
        p.chdir(&sub, Some("a.txt")).unwrap();
        assert_eq!(name(&p), "a.txt");
    }

    #[test]
    fn revisiting_a_dir_whose_entry_is_gone_starts_at_top() {
        let tmp = setup();
        let sub = tmp.path().join("sub");
        let mut p = Pane::new(&sub, false).unwrap();
        p.select("inner.txt");
        p.go_parent().unwrap();
        fs::remove_file(sub.join("inner.txt")).unwrap();
        p.enter().unwrap();
        assert_eq!(p.cursor(), 0);
    }

    #[test]
    fn revisiting_a_dir_restores_its_scroll() {
        let tmp = setup();
        let big = tmp.path().join("big");
        fs::create_dir(&big).unwrap();
        for i in 0..50 {
            fs::write(big.join(format!("f{i:02}")), "x").unwrap();
        }
        let mut p = Pane::new(&big, false).unwrap();
        p.select("f40");
        p.scroll_into_view(10);
        // Scroll so the cursor sits mid-screen, as a user paging would.
        p.offset = p.cursor() - 5;
        let (offset, cursor) = (p.offset(), p.cursor());
        p.go_parent().unwrap();
        p.select("big");
        p.enter().unwrap();
        assert_eq!((p.offset(), p.cursor()), (offset, cursor));
        // When the cursor lands elsewhere, the view is not restored.
        p.go_parent().unwrap();
        p.chdir(&big, Some("f45")).unwrap();
        assert_eq!(p.offset(), 0);
    }

    #[test]
    fn remembered_places_are_capped() {
        let tmp = setup();
        let mut p = Pane::new(tmp.path(), false).unwrap();
        for i in 0..(PLACES_MAX + 20) {
            let d = tmp.path().join(format!("d{i}"));
            fs::create_dir(&d).unwrap();
            p.chdir(&d, None).unwrap();
        }
        assert_eq!(p.places.len(), PLACES_MAX);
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
