//! A list of directories to pick from, narrowed as you type.
//!
//! Used for the recently used directories, the frequently used ones and
//! the bookmarks: the list
//! only knows paths (with optional names) and what kind of list it is; the
//! [`Filer`](crate::Filer) decides what picking, removing or clearing does
//! for each [`PickerKind`].
//!
//! Typing narrows the list with the same rules as the search and filter
//! ([`Matcher`]: substring or wildcards, smart case, full / half width,
//! hiragana / katakana), applied to the whole path and to the name.
//!
//! The frequent directories list ([`PickerKind::Frequent`]) works like
//! `zoxide`: the words typed (separated by spaces) must each be found in
//! the path, and the directories whose own name holds the last word come
//! first, so `proj` puts `~/src/proj` above `~/proj/old/docs`. Within
//! that, the order stays the ranking (often and recently visited first),
//! and directories that cannot be found come last. The cursor always
//! goes back to the top as you type, so Enter takes the best match.

use std::path::{Path, PathBuf};

use crate::dialog::LineInput;
use crate::lang::{Lang, Text};
use crate::search::Matcher;

/// What the list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickerKind {
    /// Recently used directories, most recent first.
    Recent,
    /// Bookmarked directories, in the user's order.
    Bookmarks,
    /// Frequently used directories, best ranked first.
    Frequent,
}

impl PickerKind {
    pub fn title(self, lang: Lang) -> &'static str {
        match self {
            PickerKind::Recent => lang.pick("Recent directories", "最近使ったフォルダ"),
            PickerKind::Bookmarks => lang.pick("Bookmarks", "ブックマーク"),
            PickerKind::Frequent => lang.pick(
                "Jump: type part of a frequent directory",
                "よく行くフォルダ: 名前の一部を入力",
            ),
        }
    }

    /// Shown when the list has nothing at all.
    pub fn empty_message(self, lang: Lang) -> &'static str {
        match self {
            PickerKind::Recent => lang.pick("(no directories yet)", "（まだありません）"),
            PickerKind::Bookmarks => lang.pick(
                "(no bookmarks yet: Insert adds the current directory)",
                "（まだありません。Insert で現在のフォルダを追加）",
            ),
            PickerKind::Frequent => lang.pick(
                "(none yet: the directories you visit are added)",
                "（まだありません。移動したフォルダが加わっていきます）",
            ),
        }
    }

    /// Whether the first nine items show their number (the keys 1 to 9).
    pub fn numbered(self) -> bool {
        self == PickerKind::Bookmarks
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
            PickerKind::Bookmarks => &[
                PickerCommand::Open,
                PickerCommand::Add,
                PickerCommand::Rename,
                PickerCommand::MoveUp,
                PickerCommand::MoveDown,
                PickerCommand::Remove,
                PickerCommand::Close,
            ],
            PickerKind::Frequent => &[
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
    /// Add the active pane's directory (bookmarks; asks for a name).
    Add,
    /// Change the selected item's name (bookmarks).
    Rename,
    /// Move the selected item one place up / down (bookmarks).
    MoveUp,
    MoveDown,
    Close,
}

impl PickerCommand {
    /// The key shown in the hint row. The front end binds these keys.
    pub fn key(self) -> &'static str {
        match self {
            PickerCommand::Open => "Enter",
            PickerCommand::Remove => "Delete",
            PickerCommand::ClearAll => "Shift+Delete",
            PickerCommand::Add => "Insert",
            PickerCommand::Rename => "F2",
            PickerCommand::MoveUp => "Ctrl+Up",
            PickerCommand::MoveDown => "Ctrl+Down",
            PickerCommand::Close => "Esc",
        }
    }

    pub fn label(self, lang: Lang) -> &'static str {
        let t = match self {
            PickerCommand::Open => Text::new("go", "移動"),
            PickerCommand::Remove => Text::new("remove", "一覧から削除"),
            PickerCommand::ClearAll => Text::new("clear all", "すべて消去"),
            PickerCommand::Add => Text::new("add", "追加"),
            PickerCommand::Rename => Text::new("name", "名前変更"),
            PickerCommand::MoveUp => Text::new("up", "上へ"),
            PickerCommand::MoveDown => Text::new("down", "下へ"),
            PickerCommand::Close => Text::new("close", "閉じる"),
        };
        t.get(lang)
    }
}

/// One directory in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickerItem {
    pub path: PathBuf,
    /// Shown before the path, if set (bookmarks).
    pub name: Option<String>,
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
        let named: Vec<(PathBuf, Option<String>)> =
            paths.iter().map(|p| (p.clone(), None)).collect();
        Self::with_names(kind, &named, current)
    }

    /// Like [`Picker::new`], with a name for each path.
    pub fn with_names(
        kind: PickerKind,
        paths: &[(PathBuf, Option<String>)],
        current: Option<&Path>,
    ) -> Self {
        let items = make_items(paths);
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

    /// Like [`Picker::shown`], with each item's place in the whole list
    /// (from 0), which is what the number keys use.
    pub fn shown_indexed(&self) -> impl Iterator<Item = (usize, &PickerItem)> {
        self.shown.iter().map(|&i| (i, &self.items[i]))
    }

    /// Whether text is typed (the list may be narrowed).
    pub fn is_narrowed(&self) -> bool {
        !self.input.text().is_empty()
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
                .filter(|_| self.kind != PickerKind::Frequent)
                .and_then(|k| self.shown.iter().position(|&i| i == k))
                .unwrap_or(0);
            self.scroll_into_view();
        }
    }

    fn refilter(&mut self) {
        if self.kind == PickerKind::Frequent {
            self.refilter_words();
            return;
        }
        let m = Matcher::new(&self.input.text());
        self.shown = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| {
                m.as_ref().is_none_or(|m| {
                    m.is_match(&it.path.to_string_lossy())
                        || it.name.as_deref().is_some_and(|n| m.is_match(n))
                })
            })
            .map(|(i, _)| i)
            .collect();
        self.cursor = self.cursor.min(self.shown.len().saturating_sub(1));
    }

    /// [`PickerKind::Frequent`]: every word must be in the path; those
    /// whose last part holds the last word come first, missing ones last.
    fn refilter_words(&mut self) {
        let text = self.input.text();
        let words: Vec<Matcher> = text.split_whitespace().filter_map(Matcher::new).collect();
        let mut first = Vec::new();
        let mut rest = Vec::new();
        let mut missing = Vec::new();
        for (i, it) in self.items.iter().enumerate() {
            let path = it.path.to_string_lossy();
            if !words.iter().all(|m| m.is_match(&path)) {
                continue;
            }
            let leaf = it
                .path
                .file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_else(|| path.clone());
            if it.missing {
                missing.push(i);
            } else if words.last().is_none_or(|m| m.is_match(&leaf)) {
                first.push(i);
            } else {
                rest.push(i);
            }
        }
        first.extend(rest);
        first.extend(missing);
        self.shown = first;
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

    /// Show `paths` instead (after the owner changed its list), keeping
    /// the typed text. The cursor goes to `focus` when it is shown, else
    /// stays at the same row.
    pub(crate) fn replace(&mut self, paths: &[(PathBuf, Option<String>)], focus: Option<&Path>) {
        self.items = make_items(paths);
        let cursor = self.cursor;
        self.refilter();
        self.cursor = focus
            .and_then(|f| self.shown.iter().position(|&i| self.items[i].path == f))
            .unwrap_or(cursor.min(self.shown.len().saturating_sub(1)));
        self.scroll_into_view();
    }

    pub(crate) fn clear(&mut self) {
        self.items.clear();
        self.refilter();
        self.cursor = 0;
        self.offset = 0;
    }
}

fn make_items(paths: &[(PathBuf, Option<String>)]) -> Vec<PickerItem> {
    paths
        .iter()
        .map(|(p, name)| PickerItem {
            path: p.clone(),
            name: name.clone(),
            missing: !probably_exists(p),
        })
        .collect()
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

    #[test]
    fn frequent_puts_name_matches_first_and_missing_last() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        // Ranked order as given: best first.
        let paths: Vec<PathBuf> = [
            "proj/old/docs",
            "gone/proj",
            "work/proj",
            "work/projects/web",
            "home",
        ]
        .iter()
        .map(|p| root.join(p))
        .collect();
        for p in &paths {
            if !p.starts_with(root.join("gone")) {
                std::fs::create_dir_all(p).unwrap();
            }
        }
        let mut p = Picker::new(PickerKind::Frequent, &paths, None);
        let rel = |p: &Picker| -> Vec<String> {
            p.shown()
                .map(|it| {
                    let r = it.path.strip_prefix(root).unwrap();
                    r.to_string_lossy().replace('\\', "/")
                })
                .collect()
        };
        // Nothing typed: the ranking, but missing ones last.
        assert_eq!(
            rel(&p),
            [
                "proj/old/docs",
                "work/proj",
                "work/projects/web",
                "home",
                "gone/proj"
            ]
        );
        // "proj": its own name first, then the rest that hold it.
        p.move_cursor(2);
        p.edit(|i| "proj".chars().for_each(|c| i.insert(c)));
        assert_eq!(
            rel(&p),
            [
                "work/proj",
                "proj/old/docs",
                "work/projects/web",
                "gone/proj"
            ]
        );
        assert_eq!(p.cursor(), 0, "back to the best match");
        // Several words: each must be in the path; the last one decides
        // what comes first.
        p.edit(LineInput::clear_to_start);
        p.edit(|i| "wo pro".chars().for_each(|c| i.insert(c)));
        assert_eq!(rel(&p), ["work/proj", "work/projects/web"]);
        p.edit(|i| " web".chars().for_each(|c| i.insert(c)));
        assert_eq!(rel(&p), ["work/projects/web"]);
    }

    #[test]
    fn names_narrow_and_replace_keeps_text() {
        let tmp = tempfile::tempdir().unwrap();
        let a = tmp.path().join("a");
        let b = tmp.path().join("b");
        let items = vec![(a.clone(), Some("仕事".to_string())), (b.clone(), None)];
        let mut p = Picker::with_names(PickerKind::Bookmarks, &items, None);
        assert!(!p.is_narrowed());
        p.edit(|i| i.insert('仕'));
        assert!(p.is_narrowed());
        assert_eq!(p.shown_count(), 1);
        let shown: Vec<_> = p.shown_indexed().map(|(i, it)| (i, it.missing)).collect();
        assert_eq!(shown, [(0, true)]);
        // Swapped and renamed by the owner: the text stays, the cursor follows.
        let items = vec![(b.clone(), Some("仕事2".into())), (a.clone(), None)];
        p.replace(&items, Some(&b));
        assert_eq!(p.current().unwrap().path, b);
        assert_eq!(p.shown_count(), 1);
    }
}
