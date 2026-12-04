//! A list of directories to pick from, narrowed as you type.
//!
//! Used for the recently used directories, and meant to be reused for
//! bookmarks: the list only knows paths and what kind of list it is; the
//! [`Filer`](crate::Filer) decides what picking, removing or clearing does
//! for each [`PickerKind`].
//!
//! Typing narrows the list with the same rules as the search and filter
//! ([`Matcher`]: substring or wildcards, smart case, full / half width,
//! hiragana / katakana), applied to the whole path.

use std::path::{Path, PathBuf};

use crate::dialog::LineInput;
use crate::lang::{Lang, Text};
use crate::search::Matcher;

/// What the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerKind {
    /// Recently used directories, most recent first.
    Recent,
}

impl PickerKind {
    pub fn title(self, lang: Lang) -> &'static str {
        match self {
            PickerKind::Recent => lang.pick("Recent directories", "最近使ったフォルダ"),
        }
    }

    /// The commands offered in this list, in display order.
    pub fn commands(self) -> &'static [PickerCommand] {
        match self {
            PickerKind::Recent => &[
                PickerCommand::Open,
                PickerCommand::Remove,
                PickerCommand::ClearAll,
                PickerCommand::Close,
            ],
        }
    }
}

/// Something the user can do in the list, by key or by clicking its hint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerCommand {
    /// Go to the selected directory in the active pane.
    Open,
    /// Take the selected directory off the list.
    Remove,
    /// Empty the whole list (asks first).
    ClearAll,
    Close,
}

impl PickerCommand {
    /// The key shown in the hint row. The front end binds these keys.
    pub fn key(self) -> &'static str {
        match self {
            PickerCommand::Open => "Enter",
            PickerCommand::Remove => "Delete",
            PickerCommand::ClearAll => "Shift+Delete",
            PickerCommand::Close => "Esc",
        }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        let t = match self {
            PickerCommand::Open => Text::new("go", "移動"),
            PickerCommand::Remove => Text::new("remove", "一覧から削除"),
            PickerCommand::ClearAll => Text::new("clear all", "すべて消去"),
            PickerCommand::Close => Text::new("close", "閉じる"),
        };
        t.get(lang)
    }
}

/// One directory in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerItem {
    pub path: PathBuf,
    /// The directory could not be found when the list was opened (e.g. it
    /// was deleted, or a drive is not connected). It stays listed, shown
    /// differently, so it can be removed or picked again later.
    pub missing: bool,
}

/// The open list: items, the text typed, the matching items and the
/// cursor among them.
#[derive(Debug, Clone)]
pub struct Picker {
    kind: PickerKind,
    items: Vec<PickerItem>,
    input: LineInput,
    /// Indexes into `items` of the entries that match the text, in order.
    shown: Vec<usize>,
    /// Position in `shown`.
    cursor: usize,
    /// First visible row of `shown`.
    offset: usize,
    height: usize,
}

impl Picker {
    /// A list of `paths`, checking which ones still exist. The cursor
    /// starts on the first one that is not `current` (the directory shown
    /// now), so Enter goes back to where you were before.
    pub fn new(kind: PickerKind, paths: &[PathBuf], current: Option<&Path>) -> Self {
        let items = paths
            .iter()
            .map(|p| PickerItem {
                path: p.clone(),
                missing: !probably_exists(p),
            })
            .collect();
        let mut picker = Picker {
            kind,
            items,
            input: LineInput::default(),
            shown: Vec::new(),
            cursor: 0,
            offset: 0,
            height: 1,
        };
        picker.refilter();
        if let Some(cur) = current {
            if let Some(i) = picker
                .shown
                .iter()
                .position(|&i| picker.items[i].path != cur)
            {
                picker.cursor = i;
            }
        }
        picker
    }

    pub fn kind(&self) -> PickerKind {
        self.kind
    }

    pub fn input(&self) -> &LineInput {
        &self.input
    }

    /// Every item, matching or not.
    pub fn total_count(&self) -> usize {
        self.items.len()
    }

    /// The items that match the typed text, in list order.
    pub fn shown(&self) -> impl Iterator<Item = &PickerItem> {
        self.shown.iter().map(|&i| &self.items[i])
    }

    pub fn shown_count(&self) -> usize {
        self.shown.len()
    }

    /// The cursor's row among the shown items.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// The first visible row.
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// The item under the cursor.
    pub fn current(&self) -> Option<&PickerItem> {
        self.shown.get(self.cursor).map(|&i| &self.items[i])
    }

    /// Edit the typed text; the list narrows right away. The cursor stays
    /// on the same item when it still matches, else goes to the top.
    pub fn edit(&mut self, f: impl FnOnce(&mut LineInput)) {
        let before = self.input.text();
        f(&mut self.input);
        if self.input.text() != before {
            let keep = self.shown.get(self.cursor).copied();
            self.refilter();
            self.cursor = keep
                .and_then(|k| self.shown.iter().position(|&i| i == k))
                .unwrap_or(0);
            self.scroll_into_view();
        }
    }

    fn refilter(&mut self) {
        let m = Matcher::new(&self.input.text());
        self.shown = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| {
                m.as_ref()
                    .is_none_or(|m| m.is_match(&it.path.to_string_lossy()))
            })
            .map(|(i, _)| i)
            .collect();
        self.cursor = self.cursor.min(self.shown.len().saturating_sub(1));
    }

    /// Move the cursor by `delta` rows (clamped, no wrap).
    pub fn move_cursor(&mut self, delta: isize) {
        let last = self.shown.len().saturating_sub(1) as isize;
        self.cursor = (self.cursor as isize + delta).clamp(0, last.max(0)) as usize;
        self.scroll_into_view();
    }

    pub fn cursor_top(&mut self) {
        self.move_cursor(isize::MIN / 2);
    }

    pub fn cursor_bottom(&mut self) {
        self.move_cursor(isize::MAX / 2);
    }

    /// Move a page (the visible rows) up or down.
    pub fn page(&mut self, down: bool) {
        let n = self.height.saturating_sub(1).max(1) as isize;
        self.move_cursor(if down { n } else { -n });
    }

    /// Mouse: put the cursor on visible row `row` (0 = top). Returns
    /// whether there is an item there.
    pub fn click_row(&mut self, row: usize) -> bool {
        let i = self.offset + row;
        if i < self.shown.len() {
            self.cursor = i;
            true
        } else {
            false
        }
    }

    /// Mouse wheel: move by `delta` rows.
    pub fn scroll(&mut self, delta: isize) {
        self.move_cursor(delta);
    }

    /// Tell the list how many rows it has; keeps the cursor visible.
    pub fn set_height(&mut self, rows: usize) {
        self.height = rows.max(1);
        self.scroll_into_view();
    }

    fn scroll_into_view(&mut self) {
        if self.cursor < self.offset {
            self.offset = self.cursor;
        } else if self.cursor >= self.offset + self.height {
            self.offset = self.cursor + 1 - self.height;
        }
        let max = self.shown.len().saturating_sub(self.height);
        self.offset = self.offset.min(max);
    }

    /// Take `path` off the list (after the owner removed it).
    pub(crate) fn remove(&mut self, path: &Path) {
        let Some(at) = self.items.iter().position(|it| it.path == path) else {
            return;
        };
        self.items.remove(at);
        let cursor = self.cursor;
        self.refilter();
        self.cursor = cursor.min(self.shown.len().saturating_sub(1));
        self.scroll_into_view();
    }

    pub(crate) fn clear(&mut self) {
        self.items.clear();
        self.refilter();
        self.cursor = 0;
        self.offset = 0;
    }
}

/// Whether `p` is an existing directory. Network paths (`\\server\share`
/// on Windows) are not checked, since an unreachable server can stall
/// for a long time; they are assumed to exist.
fn probably_exists(p: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        if let Some(Component::Prefix(pre)) = p.components().next() {
            if matches!(pre.kind(), Prefix::UNC(..) | Prefix::VerbatimUNC(..)) {
                return true;
            }
        }
    }
    p.is_dir()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picker(names: &[&str], current: Option<&str>) -> (tempfile::TempDir, Picker) {
        let tmp = tempfile::tempdir().unwrap();
        let paths: Vec<PathBuf> = names.iter().map(|n| tmp.path().join(n)).collect();
        for p in &paths {
            if !p.ends_with("gone") {
                std::fs::create_dir_all(p).unwrap();
            }
        }
        let cur = current.map(|c| tmp.path().join(c));
        let p = Picker::new(PickerKind::Recent, &paths, cur.as_deref());
        (tmp, p)
    }

    fn cur(p: &Picker) -> String {
        p.current()
            .unwrap()
            .path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    }

    #[test]
    fn starts_after_the_current_dir_and_marks_missing() {
        let (_t, p) = picker(&["here", "work", "gone"], Some("here"));
        assert_eq!(cur(&p), "work");
        let missing: Vec<bool> = p.shown().map(|i| i.missing).collect();
        assert_eq!(missing, [false, false, true]);
        let (_t, p) = picker(&["a", "b"], Some("elsewhere"));
        assert_eq!(cur(&p), "a");
    }

    #[test]
    fn typing_narrows_with_search_rules() {
        let (_t, mut p) = picker(&["Projects", "ファイル置き場", "photos", "proj2"], None);
        // (Names are chosen so the random temp path does not match.)
        p.edit(|i| "proj".chars().for_each(|c| i.insert(c)));
        // Smart case: "proj" matches both, ignoring case.
        assert_eq!(p.shown_count(), 2);
        p.move_cursor(1);
        assert_eq!(cur(&p), "proj2");
        // The cursor stays on its item while it matches.
        p.edit(|i| i.insert('2'));
        assert_eq!(cur(&p), "proj2");
        p.edit(LineInput::clear_to_start);
        assert_eq!(p.shown_count(), 4);
        // Hiragana finds katakana, as in the search.
        p.edit(|i| "ふぁいる".chars().for_each(|c| i.insert(c)));
        assert_eq!(p.shown_count(), 1);
        assert_eq!(cur(&p), "ファイル置き場");
        p.edit(LineInput::clear_to_start);
        p.edit(|i| i.insert('#'));
        assert!(p.current().is_none());
    }

    #[test]
    fn cursor_scroll_click_and_remove() {
        let names: Vec<String> = (0..10).map(|n| format!("d{n}")).collect();
        let refs: Vec<&str> = names.iter().map(String::as_str).collect();
        let (t, mut p) = picker(&refs, None);
        p.set_height(4);
        p.cursor_bottom();
        assert_eq!((cur(&p).as_str(), p.offset()), ("d9", 6));
        p.page(false);
        assert_eq!(cur(&p), "d6");
        assert!(p.click_row(0));
        assert_eq!(cur(&p), "d6");
        assert!(!p.click_row(9));
        p.cursor_top();
        assert_eq!(p.offset(), 0);
        p.remove(&t.path().join("d0"));
        assert_eq!(cur(&p), "d1");
        assert_eq!(p.total_count(), 9);
        p.clear();
        assert!(p.current().is_none());
    }
}
