//! The help screen: a scrollable list of the key bindings in effect.
//!
//! The list is built from the live [`Keymap`], so it reflects the chosen
//! preset and every override from the config file. Only the keys that are
//! fixed by design (dialog answers and scrolling inside this screen) are
//! written here by hand.

use crate::action::Action;
use crate::keymap::{Key, KeyChord, Keymap};
use crate::lang::{Lang, Text};

/// One row of the help screen: the keys and what they do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelpEntry {
    /// Keys as shown to the user, e.g. `["d", "Delete"]`. Empty when the
    /// action has no key.
    pub keys: Vec<String>,
    pub description: String,
}

impl HelpEntry {
    /// The keys joined for display, or `"(none)"` when unbound.
    pub fn keys_text(&self) -> String {
        if self.keys.is_empty() {
            "(none)".to_string()
        } else {
            self.keys.join(" ")
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelpSection {
    pub title: String,
    pub entries: Vec<HelpEntry>,
}

/// Actions grouped for display. Every [`Action`] appears exactly once.
const GROUPS: &[(Text, &[Action])] = &[
    (
        Text::new("Move", "移動"),
        &[
            Action::CursorUp,
            Action::CursorDown,
            Action::PageUp,
            Action::PageDown,
            Action::CursorTop,
            Action::CursorBottom,
            Action::Enter,
            Action::Parent,
            Action::HistoryBack,
            Action::HistoryForward,
            Action::RecentDirs,
            Action::JumpDirs,
            Action::SwitchPane,
            Action::SyncOtherPane,
            Action::SyncFromOtherPane,
            Action::SwapPanes,
        ],
    ),
    (
        Text::new("Compare folders", "フォルダ比較"),
        &[Action::Compare],
    ),
    (
        Text::new("Bookmarks", "ブックマーク"),
        &[
            Action::Bookmarks,
            Action::AddBookmark,
            Action::GoBookmark(1),
            Action::GoBookmark(2),
            Action::GoBookmark(3),
            Action::GoBookmark(4),
            Action::GoBookmark(5),
            Action::GoBookmark(6),
            Action::GoBookmark(7),
            Action::GoBookmark(8),
            Action::GoBookmark(9),
        ],
    ),
    (
        Text::new("Open and edit", "開く・編集"),
        &[Action::Open, Action::Edit, Action::Properties],
    ),
    (
        Text::new("Preview", "プレビュー"),
        &[
            Action::TogglePreview,
            Action::PreviewDown,
            Action::PreviewUp,
            Action::PreviewPageDown,
            Action::PreviewPageUp,
            Action::PreviewNextFinding,
            Action::PreviewPrevFinding,
        ],
    ),
    (
        Text::new("Search and filter", "検索・絞り込み"),
        &[
            Action::Search,
            Action::SearchNext,
            Action::SearchPrev,
            Action::Filter,
            Action::Grep,
        ],
    ),
    (
        Text::new("Select and view", "選択・表示"),
        &[
            Action::ToggleMark,
            Action::MarkAll,
            Action::ToggleHidden,
            Action::Sort,
            Action::Refresh,
        ],
    ),
    (
        Text::new("File operations", "ファイル操作"),
        &[
            Action::Copy,
            Action::Move,
            Action::Delete,
            Action::DeletePermanently,
            Action::Rename,
            Action::MakeDir,
            Action::Undo,
            Action::CancelJob,
        ],
    ),
    (Text::new("Other", "その他"), &[Action::Help, Action::Quit]),
];

fn fixed(lang: Lang, keys: &[&str], en: &str, ja: &str) -> HelpEntry {
    HelpEntry {
        keys: keys.iter().map(|k| k.to_string()).collect(),
        description: lang.pick(en, ja).to_string(),
    }
}

/// What the mouse does (when it is turned on).
pub fn mouse_section(lang: Lang) -> HelpSection {
    let l = lang;
    HelpSection {
        title: l.pick("Mouse", "マウス").into(),
        entries: vec![
            fixed(
                l,
                &["Click"],
                "Select the pane and the item",
                "ペインと項目を選ぶ",
            ),
            fixed(
                l,
                &["Double-click"],
                "Open (same as Enter; .. goes up)",
                "開く（Enter と同じ。.. で上の階層へ）",
            ),
            fixed(l, &["Right-click"], "Mark / unmark", "マークする / 外す"),
            fixed(
                l,
                &["Wheel"],
                "Move in the pane under the pointer",
                "ポインタの下のペインでカーソル移動",
            ),
            fixed(
                l,
                &["Click"],
                "Dialog: pick that answer / outside this help: close it",
                "ダイアログ: その答えを選ぶ / このヘルプの外側: 閉じる",
            ),
            fixed(
                l,
                &["Double-click"],
                "Directory lists, search results, sub-folder comparison: go there",
                "フォルダの一覧・内容検索の結果・サブフォルダ比較: そこへ移動",
            ),
            fixed(
                l,
                &["Shift+drag"],
                "Select text (in most terminals)",
                "文字列の選択（多くの端末で）",
            ),
        ],
    }
}

/// The help rows of `actions`. With the default keys, bookmarks 1 to 9
/// are one row ("1-9") instead of nine.
fn entries_for(actions: &[Action], keymap: &Keymap, lang: Lang) -> Vec<HelpEntry> {
    let keys =
        |a: Action| -> Vec<String> { keymap.keys_for(a).iter().map(|k| k.to_string()).collect() };
    let digits_only = (1..=9u8).all(|n| keys(Action::GoBookmark(n)) == [n.to_string()]);
    let mut out = Vec::new();
    for a in actions {
        if let Action::GoBookmark(n) = a {
            if digits_only {
                if *n == 1 {
                    out.push(HelpEntry {
                        keys: vec!["1-9".into()],
                        description: lang
                            .pick(
                                "Go to bookmark 1 to 9 (in list order)",
                                "ブックマーク 1〜9 へ移動（一覧の順）",
                            )
                            .into(),
                    });
                }
                continue;
            }
        }
        out.push(HelpEntry {
            keys: keys(*a),
            description: a.description(lang).to_string(),
        });
    }
    out
}

/// Build the help sections from the keymap in effect.
pub fn sections(keymap: &Keymap, lang: Lang) -> Vec<HelpSection> {
    let mut out: Vec<HelpSection> = GROUPS
        .iter()
        .map(|(title, actions)| HelpSection {
            title: title.get(lang).to_string(),
            entries: entries_for(actions, keymap, lang),
        })
        .collect();
    let l = lang;
    out.push(HelpSection {
        title: l
            .pick("While typing a search or filter", "検索・絞り込みの入力中")
            .into(),
        entries: vec![
            fixed(
                l,
                &["Down", "Up"],
                "Next / previous match",
                "次 / 前の一致へ",
            ),
            fixed(
                l,
                &["Ctrl+n", "Ctrl+p"],
                "Next / previous match",
                "次 / 前の一致へ",
            ),
            fixed(
                l,
                &["Enter"],
                "Done (keep the cursor / the filter)",
                "確定（カーソル位置 / 絞り込みを保つ）",
            ),
            fixed(
                l,
                &["Esc", "Ctrl+c"],
                "Cancel (back to where you were)",
                "取り消し（元の位置に戻る）",
            ),
            fixed(
                l,
                &["Ctrl+u"],
                "Clear the text (empty filter + Enter: show all)",
                "入力を消去（空のまま Enter ですべて表示）",
            ),
        ],
    });
    out.push(HelpSection {
        title: l
            .pick("In the recent directories list", "最近使ったフォルダの一覧")
            .into(),
        entries: vec![
            fixed(
                l,
                &["[text]"],
                "Narrow the list (same rules as search)",
                "入力で絞り込み（検索と同じ規則）",
            ),
            fixed(
                l,
                &["Up", "Down", "Ctrl+p", "Ctrl+n"],
                "Previous / next directory",
                "前 / 次のフォルダ",
            ),
            fixed(l, &["PageUp", "PageDown"], "Move a page", "1 ページ移動"),
            fixed(
                l,
                &["Enter"],
                "Go there in the active pane",
                "選んだフォルダへ移動（アクティブなペイン）",
            ),
            fixed(
                l,
                &["Delete"],
                "Remove it from the list",
                "選んだフォルダを一覧から削除",
            ),
            fixed(
                l,
                &["Shift+Delete"],
                "Clear the whole list (asks first)",
                "一覧をすべて消去（確認あり）",
            ),
            fixed(l, &["Esc", "Ctrl+c"], "Close", "閉じる"),
        ],
    });
    out.push(HelpSection {
        title: l.pick("In the bookmarks list", "ブックマークの一覧").into(),
        entries: vec![
            fixed(
                l,
                &["[text]", "Up", "Down"],
                "Narrow / move, as in the recent directories list",
                "絞り込み・移動は最近使ったフォルダの一覧と同じ",
            ),
            fixed(l, &["Enter"], "Go there", "選んだフォルダへ移動"),
            fixed(
                l,
                &["Insert"],
                "Bookmark the current directory",
                "現在のフォルダを追加",
            ),
            fixed(l, &["F2"], "Change the name", "名前を変更"),
            fixed(
                l,
                &["Ctrl+Up", "Ctrl+Down"],
                "Move it up / down (also Alt+Up / Alt+Down)",
                "上へ / 下へ移動（Alt+Up / Alt+Down も可）",
            ),
            fixed(
                l,
                &["Delete"],
                "Remove the bookmark (the directory stays)",
                "ブックマークを削除（フォルダ自体は消えません）",
            ),
            fixed(l, &["Esc", "Ctrl+c"], "Close", "閉じる"),
        ],
    });
    out.push(HelpSection {
        title: l
            .pick("In the content search results", "内容検索の結果一覧")
            .into(),
        entries: vec![
            fixed(
                l,
                &["[text]"],
                "Narrow the results (path or line)",
                "入力で結果を絞り込み（パスか行の内容）",
            ),
            fixed(
                l,
                &["Up", "Down", "PageUp", "PageDown"],
                "Move (also Ctrl+p / Ctrl+n, Ctrl+Home / Ctrl+End)",
                "移動（Ctrl+p / Ctrl+n、Ctrl+Home / Ctrl+End も可）",
            ),
            fixed(
                l,
                &["Enter"],
                "Go to the file (the preview shows the line)",
                "そのファイルへ移動（プレビューは該当行を表示）",
            ),
            fixed(l, &["F4"], "Edit the file", "ファイルを編集"),
            fixed(l, &["F5", "Ctrl+r"], "Search again", "同じ条件で再検索"),
            fixed(
                l,
                &["Esc", "Ctrl+c"],
                "Stop the search; when stopped: close",
                "検索を中止。止まっていれば閉じる",
            ),
        ],
    });
    out.push(HelpSection {
        title: l.pick("In the compare menu", "フォルダ比較メニュー").into(),
        entries: vec![
            fixed(
                l,
                &["n", "t", "s", "c"],
                "These folders only, by name / time / size / content: mark what to copy",
                "このフォルダだけを名前 / 日時 / サイズ / 内容で比較し、コピーすべき項目をマーク",
            ),
            fixed(
                l,
                &["T", "S", "C"],
                "Sub-folders too, by time / size / content: list the files that differ",
                "サブフォルダも日時 / サイズ / 内容で比較し、違うファイルを一覧に",
            ),
            fixed(
                l,
                &["r"],
                "Show the last sub-folder list again",
                "前回のサブフォルダ比較の一覧をもう一度表示",
            ),
        ],
    });
    out.push(HelpSection {
        title: l
            .pick("In the sub-folder comparison list", "サブフォルダ比較の一覧")
            .into(),
        entries: vec![
            fixed(
                l,
                &["Up", "Down", "PageUp", "PageDown"],
                "Move (also j / k, Home / End)",
                "移動（j / k、Home / End も可）",
            ),
            fixed(
                l,
                &["Space"],
                "Select / unselect the file to copy",
                "コピーするファイルを選ぶ / 外す",
            ),
            fixed(
                l,
                &["a"],
                "Unselect all / select all (except files newer on the other side)",
                "全解除 / 全選択（コピー先の方が新しいものは除く）",
            ),
            fixed(
                l,
                &["Tab"],
                "Copy the other way (the selection starts over)",
                "コピーの向きを反対に（選択は最初の状態に戻る）",
            ),
            fixed(
                l,
                &["c"],
                "Copy the selected files into the same sub-folders (asks first; nothing is deleted)",
                "選んだファイルを同じサブフォルダへコピー（確認あり。削除はしない）",
            ),
            fixed(l, &["Enter"], "Go to the file", "そのファイルへ移動"),
            fixed(l, &["F5", "Ctrl+r"], "Compare again", "比べ直す"),
            fixed(
                l,
                &["+", "-"],
                "Only on the source side / only on the other side (never deleted)",
                "コピー元にだけある / コピー先にだけある（削除はしない）",
            ),
            fixed(
                l,
                &[">", "<"],
                "Newer on the source side / newer on the other side (not selected)",
                "コピー元の方が新しい / コピー先の方が新しい（選択しない）",
            ),
            fixed(
                l,
                &["~", "!", "?"],
                "Same time but different / a file against a folder or link / contents not checked",
                "日時は同じだが中身が違う / ファイルとフォルダやリンク / 内容を確認できず",
            ),
            fixed(
                l,
                &["Esc", "Ctrl+c"],
                "Stop the comparison; when stopped: close",
                "比較を中止。止まっていれば閉じる",
            ),
        ],
    });
    out.push(HelpSection {
        title: l.pick("In the sort menu", "並べ替えメニュー").into(),
        entries: vec![
            fixed(
                l,
                &["n", "e", "s", "t"],
                "Name / extension / size / time (same key again: reverse)",
                "名前 / 拡張子 / サイズ / 日時（同じキーをもう一度で逆順）",
            ),
            fixed(l, &["r"], "Reverse the order", "逆順にする"),
            fixed(
                l,
                &["d"],
                "Directories first on / off",
                "フォルダを先に表示する / しない",
            ),
        ],
    });
    out.push(HelpSection {
        title: l.pick("In dialogs", "確認ダイアログ").into(),
        entries: vec![
            fixed(
                l,
                &["Enter"],
                "Highlighted answer / OK",
                "反転表示の答えを選ぶ / 決定",
            ),
            fixed(l, &["Esc", "Ctrl+c"], "Cancel", "キャンセル"),
            fixed(
                l,
                &["[letter]"],
                "Pick the answer shown with that letter",
                "その文字が付いた答えを選ぶ",
            ),
        ],
    });
    out.push(HelpSection {
        title: l.pick("In the properties", "プロパティ画面").into(),
        entries: vec![
            fixed(l, &["Up", "Down", "j", "k"], "Scroll", "スクロール"),
            fixed(
                l,
                &["PageUp", "PageDown", "Space"],
                "Scroll a page",
                "1 ページスクロール",
            ),
            fixed(l, &["Home", "End", "g", "G"], "Top / bottom", "先頭 / 末尾"),
            fixed(l, &["Esc", "q", "i", "Enter"], "Close", "閉じる"),
        ],
    });
    out.push(HelpSection {
        title: l.pick("In this help", "このヘルプ").into(),
        entries: vec![
            fixed(l, &["Up", "Down", "j", "k"], "Scroll", "スクロール"),
            fixed(
                l,
                &["PageUp", "PageDown", "Space"],
                "Scroll a page",
                "1 ページスクロール",
            ),
            fixed(l, &["Home", "End", "g", "G"], "Top / bottom", "先頭 / 末尾"),
            fixed(l, &["Esc", "q", "?", "F1"], "Close", "閉じる"),
        ],
    });
    out.push(HelpSection {
        title: l.pick("Marks in the list", "一覧の印").into(),
        entries: vec![
            fixed(l, &["*"], "Marked", "マーク済み"),
            fixed(
                l,
                &["!"],
                "The name has control or invisible characters, or bytes that are not text",
                "名前に制御文字・見えない文字・文字として読めないバイトがある",
            ),
            fixed(
                l,
                &["!"],
                "Or: the content is a program, script or shortcut behind a picture, document or text name (cat.jpg that is an .exe)",
                "または: 画像・文書・テキストの名前なのに中身がプログラム・スクリプト・ショートカット（中身が .exe の cat.jpg など）",
            ),
            fixed(
                l,
                &["␛", "<U+202E>", "<xFF>"],
                "How such characters are shown (the real name is unchanged)",
                "そうした文字の表示（実際の名前は変えません）",
            ),
            fixed(
                l,
                &["+"],
                "After comparing folders: only on this side",
                "フォルダ比較の後: こちら側にだけある",
            ),
            fixed(
                l,
                &[">", "<"],
                "After comparing folders: newer / older than on the other side",
                "フォルダ比較の後: 反対側より新しい / 古い",
            ),
            fixed(
                l,
                &["~"],
                "After comparing folders: different size or contents, or a file against a folder",
                "フォルダ比較の後: サイズや内容が違う、またはファイルとフォルダ",
            ),
            fixed(
                l,
                &["?"],
                "After comparing folders: contents not checked (only in the cloud, unreadable, or stopped)",
                "フォルダ比較の後: 内容を確認できなかった（クラウド上だけ・読めない・中止）",
            ),
        ],
    });
    out
}

/// One line of the rendered help.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelpLine {
    Heading(String),
    Entry(HelpEntry),
    Blank,
}

/// What the front end should do after a key in the help screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpOutcome {
    Continue,
    Close,
}

/// State of an open help screen: its lines and the scroll position.
#[derive(Debug, Clone)]
pub struct HelpView {
    lines: Vec<HelpLine>,
    offset: usize,
    /// Visible rows, as last reported by the front end.
    height: usize,
}

impl HelpView {
    pub fn new(keymap: &Keymap, lang: Lang) -> Self {
        Self::with_mouse(keymap, lang, false)
    }

    /// Like [`HelpView::new`], with a section on the mouse when `mouse`
    /// is on.
    pub fn with_mouse(keymap: &Keymap, lang: Lang, mouse: bool) -> Self {
        let mut all = sections(keymap, lang);
        if mouse {
            // Before the per-mode sections (search line, dialogs, ...).
            all.insert(GROUPS.len(), mouse_section(lang));
        }
        let mut lines = Vec::new();
        for (i, section) in all.into_iter().enumerate() {
            if i > 0 {
                lines.push(HelpLine::Blank);
            }
            lines.push(HelpLine::Heading(section.title));
            lines.extend(section.entries.into_iter().map(HelpLine::Entry));
        }
        HelpView {
            lines,
            offset: 0,
            height: 1,
        }
    }

    pub fn lines(&self) -> &[HelpLine] {
        &self.lines
    }

    /// Index of the first visible line.
    pub fn offset(&self) -> usize {
        self.offset
    }

    /// Display width (in characters) of the widest key column.
    pub fn keys_width(&self) -> usize {
        self.lines
            .iter()
            .filter_map(|l| match l {
                HelpLine::Entry(e) => Some(e.keys_text().chars().count()),
                _ => None,
            })
            .max()
            .unwrap_or(0)
    }

    /// Tell the view how many rows it has; keeps the offset in range.
    pub fn set_height(&mut self, rows: usize) {
        self.height = rows.max(1);
        self.offset = self.offset.min(self.max_offset());
    }

    fn max_offset(&self) -> usize {
        self.lines.len().saturating_sub(self.height)
    }

    pub fn scroll_by(&mut self, delta: isize) {
        let target = self.offset as isize + delta;
        self.offset = target.clamp(0, self.max_offset() as isize) as usize;
    }

    pub fn scroll_to_top(&mut self) {
        self.offset = 0;
    }

    pub fn scroll_to_bottom(&mut self) {
        self.offset = self.max_offset();
    }

    /// Handle a key. The user's own bindings for movement, help and quit
    /// work here too, so a remapped cursor key scrolls and the help key
    /// closes the screen; common scrolling keys work regardless.
    pub fn handle_key(&mut self, chord: KeyChord, keymap: &Keymap) -> HelpOutcome {
        let page = self.height.saturating_sub(1).max(1) as isize;
        if let Some(action) = keymap.get(&chord) {
            match action {
                Action::CursorUp => return self.scrolled(-1),
                Action::CursorDown => return self.scrolled(1),
                Action::PageUp => return self.scrolled(-page),
                Action::PageDown => return self.scrolled(page),
                Action::CursorTop => {
                    self.scroll_to_top();
                    return HelpOutcome::Continue;
                }
                Action::CursorBottom => {
                    self.scroll_to_bottom();
                    return HelpOutcome::Continue;
                }
                Action::Help | Action::Quit | Action::CancelJob => return HelpOutcome::Close,
                _ => {}
            }
        }
        if chord.ctrl || chord.alt {
            return HelpOutcome::Continue;
        }
        match chord.key {
            Key::Up | Key::Char('k') => self.scroll_by(-1),
            Key::Down | Key::Char('j') => self.scroll_by(1),
            Key::PageUp | Key::Char('b') => self.scroll_by(-page),
            Key::PageDown | Key::Char(' ') => self.scroll_by(page),
            Key::Home | Key::Char('g') => self.scroll_to_top(),
            Key::End | Key::Char('G') => self.scroll_to_bottom(),
            Key::Esc | Key::Char('q' | '?') | Key::F(1) | Key::Enter => return HelpOutcome::Close,
            _ => {}
        }
        HelpOutcome::Continue
    }

    fn scrolled(&mut self, delta: isize) -> HelpOutcome {
        self.scroll_by(delta);
        HelpOutcome::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::keymap::Preset;

    fn chord(s: &str) -> KeyChord {
        s.parse().unwrap()
    }

    fn entry_for<'a>(sections: &'a [HelpSection], description: &str) -> &'a HelpEntry {
        sections
            .iter()
            .flat_map(|s| &s.entries)
            .find(|e| e.description == description)
            .unwrap()
    }

    #[test]
    fn every_action_listed_once() {
        for (action, name) in Action::ALL {
            let n = GROUPS
                .iter()
                .flat_map(|(_, a)| a.iter())
                .filter(|a| **a == *action)
                .count();
            assert_eq!(n, 1, "{name}");
        }
    }

    #[test]
    fn bookmark_keys_in_one_row_unless_changed() {
        let fd = sections(&Keymap::from_preset(Preset::Fd), Lang::En);
        let e = entry_for(&fd, "Go to bookmark 1 to 9 (in list order)");
        assert_eq!(e.keys, ["1-9"]);
        let mut km = Keymap::from_preset(Preset::Fd);
        km.rebind(Action::GoBookmark(3), &[chord("F3")]);
        let s = sections(&km, Lang::En);
        assert_eq!(entry_for(&s, "Go to bookmark 3").keys, ["F3"]);
        assert_eq!(entry_for(&s, "Go to bookmark 9").keys, ["9"]);
    }

    #[test]
    fn reflects_preset() {
        let fd = sections(&Keymap::from_preset(Preset::Fd), Lang::En);
        assert_eq!(entry_for(&fd, "Cursor down").keys, ["Down"]);
        assert_eq!(entry_for(&fd, "Show this help").keys, ["?", "F1"]);
        let vim = sections(&Keymap::from_preset(Preset::Vim), Lang::En);
        assert_eq!(entry_for(&vim, "Cursor down").keys, ["j", "Down"]);
    }

    #[test]
    fn japanese() {
        let ja = sections(&Keymap::from_preset(Preset::Fd), Lang::Ja);
        assert_eq!(ja[0].title, "移動");
        assert_eq!(entry_for(&ja, "このヘルプを表示").keys, ["?", "F1"]);
        let en = sections(&Keymap::from_preset(Preset::Fd), Lang::En);
        assert_eq!(ja.len(), en.len());
        for (j, e) in ja.iter().zip(&en) {
            assert_eq!(j.entries.len(), e.entries.len());
            for (j, e) in j.entries.iter().zip(&e.entries) {
                assert_eq!(j.keys, e.keys);
            }
        }
    }

    #[test]
    fn mouse_section_only_when_on() {
        let km = Keymap::from_preset(Preset::Fd);
        let has_mouse = |v: &HelpView| {
            v.lines()
                .iter()
                .any(|l| *l == HelpLine::Heading("Mouse".into()))
        };
        assert!(!has_mouse(&HelpView::new(&km, Lang::En)));
        assert!(has_mouse(&HelpView::with_mouse(&km, Lang::En, true)));
        let (en, ja) = (mouse_section(Lang::En), mouse_section(Lang::Ja));
        assert_eq!(en.entries.len(), ja.entries.len());
    }

    #[test]
    fn reflects_overrides() {
        let cfg = Config::from_toml("[keys]\nquit = [\"Ctrl+q\"]\nmake_dir = []").unwrap();
        let s = sections(&cfg.keymap, Lang::En);
        assert_eq!(entry_for(&s, "Quit").keys, ["Ctrl+q"]);
        let mkdir = entry_for(&s, "Make directory");
        assert!(mkdir.keys.is_empty());
        assert_eq!(mkdir.keys_text(), "(none)");
    }

    #[test]
    fn scrolls_and_closes() {
        let km = Keymap::from_preset(Preset::Fd);
        let mut v = HelpView::new(&km, Lang::En);
        v.set_height(5);
        let max = v.lines().len() - 5;
        assert_eq!(v.handle_key(chord("Up"), &km), HelpOutcome::Continue);
        assert_eq!(v.offset(), 0);
        v.handle_key(chord("j"), &km);
        v.handle_key(chord("Down"), &km);
        assert_eq!(v.offset(), 2);
        v.handle_key(chord("End"), &km);
        assert_eq!(v.offset(), max);
        v.handle_key(chord("PageDown"), &km);
        assert_eq!(v.offset(), max);
        v.handle_key(chord("g"), &km);
        assert_eq!(v.offset(), 0);
        // A taller window pulls the offset back into range.
        v.scroll_to_bottom();
        v.set_height(1000);
        assert_eq!(v.offset(), 0);
        for k in ["Esc", "q", "?", "F1"] {
            assert_eq!(v.handle_key(chord(k), &km), HelpOutcome::Close, "{k}");
        }
    }

    #[test]
    fn user_bindings_work_inside_help() {
        let cfg = Config::from_toml("[keys]\nhelp = \"Ctrl+h\"\ncursor_down = \"Ctrl+n\"").unwrap();
        let mut v = HelpView::new(&cfg.keymap, Lang::En);
        v.set_height(3);
        v.handle_key(chord("Ctrl+n"), &cfg.keymap);
        assert_eq!(v.offset(), 1);
        assert_eq!(
            v.handle_key(chord("Ctrl+h"), &cfg.keymap),
            HelpOutcome::Close
        );
    }
}
