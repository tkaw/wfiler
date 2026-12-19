use std::fmt;
use std::str::FromStr;

use crate::lang::{Lang, Text};

/// Every command a user can trigger. Key bindings map keys to these.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    CursorUp,
    CursorDown,
    PageUp,
    PageDown,
    CursorTop,
    CursorBottom,
    /// Enter the directory under the cursor.
    Enter,
    /// Enter a directory, or open a file with the app the OS associates
    /// with it.
    Open,
    /// Edit the file under the cursor in a text editor.
    Edit,
    /// Go to the parent directory.
    Parent,
    /// Go back to the directory visited before (per pane).
    HistoryBack,
    /// Go forward again after [`Action::HistoryBack`].
    HistoryForward,
    /// Pick a recently used directory from a list.
    RecentDirs,
    /// Go to a frequently used directory: type a few letters of it and
    /// pick from the list, best ranked (often and recently visited) first.
    JumpDirs,
    /// Bookmark the active pane's directory (asks for an optional name).
    AddBookmark,
    /// Pick a bookmarked directory from a list (also rename, reorder,
    /// remove).
    Bookmarks,
    /// Go to bookmark number 1 to 9 (in list order).
    GoBookmark(u8),
    /// Switch focus between the left and right pane.
    SwitchPane,
    /// Make the inactive pane show the same directory as the active one.
    SyncOtherPane,
    /// Go to the directory the inactive pane shows (the reverse of
    /// [`Action::SyncOtherPane`]).
    SyncFromOtherPane,
    /// Swap the left and right panes with everything they hold (directory,
    /// cursor, marks, sort, filter, history). The focus moves with the
    /// pane it was on.
    SwapPanes,
    /// Compare the two panes' folders (by name, time, size or contents)
    /// and mark what differs on each side.
    Compare,
    /// Toggle the mark on the entry under the cursor and move down.
    ToggleMark,
    MarkAll,
    ToggleHidden,
    Refresh,
    /// Incremental search: type to jump to the first matching name.
    Search,
    /// Jump to the next / previous match of the last search.
    SearchNext,
    SearchPrev,
    /// Type to show only matching names (wildcards allowed).
    Filter,
    /// Search the contents of the files under the current directory (or
    /// the marked items) and list the matching lines.
    Grep,
    /// Choose how the active pane is sorted (name, extension, size, time).
    Sort,
    Copy,
    Move,
    /// Delete the targets (to the trash by default; see config).
    Delete,
    /// Delete the targets for good, bypassing the trash.
    DeletePermanently,
    Rename,
    MakeDir,
    /// Undo the last copy, move, move to the trash, rename or new folder.
    Undo,
    /// Stop the copy, move or delete running in the background.
    CancelJob,
    /// Show the file under the cursor as text in the other pane (on /
    /// off), with hidden text for AI pointed out.
    TogglePreview,
    /// Scroll the preview by a line or a page.
    PreviewDown,
    PreviewUp,
    PreviewPageDown,
    PreviewPageUp,
    /// Jump to the next / previous finding in the preview.
    PreviewNextFinding,
    PreviewPrevFinding,
    /// Show the properties of the entry under the cursor: size, times,
    /// permissions or attributes, and what the safety checks say.
    Properties,
    /// Show the list of key bindings.
    Help,
    Quit,
}

impl Action {
    /// All actions with their configuration names, in display order.
    pub const ALL: &'static [(Action, &'static str)] = &[
        (Action::CursorUp, "cursor_up"),
        (Action::CursorDown, "cursor_down"),
        (Action::PageUp, "page_up"),
        (Action::PageDown, "page_down"),
        (Action::CursorTop, "cursor_top"),
        (Action::CursorBottom, "cursor_bottom"),
        (Action::Enter, "enter"),
        (Action::Open, "open"),
        (Action::Edit, "edit"),
        (Action::Parent, "parent"),
        (Action::HistoryBack, "history_back"),
        (Action::HistoryForward, "history_forward"),
        (Action::RecentDirs, "recent_dirs"),
        (Action::JumpDirs, "jump"),
        (Action::AddBookmark, "add_bookmark"),
        (Action::Bookmarks, "bookmarks"),
        (Action::GoBookmark(1), "bookmark_1"),
        (Action::GoBookmark(2), "bookmark_2"),
        (Action::GoBookmark(3), "bookmark_3"),
        (Action::GoBookmark(4), "bookmark_4"),
        (Action::GoBookmark(5), "bookmark_5"),
        (Action::GoBookmark(6), "bookmark_6"),
        (Action::GoBookmark(7), "bookmark_7"),
        (Action::GoBookmark(8), "bookmark_8"),
        (Action::GoBookmark(9), "bookmark_9"),
        (Action::SwitchPane, "switch_pane"),
        (Action::SyncOtherPane, "sync_other_pane"),
        (Action::SyncFromOtherPane, "sync_from_other_pane"),
        (Action::SwapPanes, "swap_panes"),
        (Action::Compare, "compare"),
        (Action::ToggleMark, "toggle_mark"),
        (Action::MarkAll, "mark_all"),
        (Action::ToggleHidden, "toggle_hidden"),
        (Action::Refresh, "refresh"),
        (Action::Search, "search"),
        (Action::SearchNext, "search_next"),
        (Action::SearchPrev, "search_prev"),
        (Action::Filter, "filter"),
        (Action::Grep, "grep"),
        (Action::Sort, "sort"),
        (Action::Copy, "copy"),
        (Action::Move, "move"),
        (Action::Delete, "delete"),
        (Action::DeletePermanently, "delete_permanently"),
        (Action::Rename, "rename"),
        (Action::MakeDir, "make_dir"),
        (Action::Undo, "undo"),
        (Action::CancelJob, "cancel_job"),
        (Action::TogglePreview, "preview"),
        (Action::PreviewDown, "preview_down"),
        (Action::PreviewUp, "preview_up"),
        (Action::PreviewPageDown, "preview_page_down"),
        (Action::PreviewPageUp, "preview_page_up"),
        (Action::PreviewNextFinding, "preview_next_finding"),
        (Action::PreviewPrevFinding, "preview_prev_finding"),
        (Action::Properties, "properties"),
        (Action::Help, "help"),
        (Action::Quit, "quit"),
    ];

    /// The name used in configuration files, e.g. `"cursor_up"`.
    pub fn name(self) -> &'static str {
        Self::ALL
            .iter()
            .find(|(a, _)| *a == self)
            .map(|(_, n)| *n)
            .expect("every action has a name")
    }
}

impl Action {
    /// A short description for the help screen.
    pub fn description(self, lang: Lang) -> &'static str {
        let t = match self {
            Action::CursorUp => Text::new("Cursor up", "カーソルを上へ"),
            Action::CursorDown => Text::new("Cursor down", "カーソルを下へ"),
            Action::PageUp => Text::new("Page up", "1 ページ上へ"),
            Action::PageDown => Text::new("Page down", "1 ページ下へ"),
            Action::CursorTop => Text::new("Jump to the top", "先頭へ"),
            Action::CursorBottom => Text::new("Jump to the bottom", "末尾へ"),
            Action::Enter => Text::new("Enter directory", "フォルダに入る"),
            Action::Open => Text::new(
                "Enter directory / open file with its app",
                "フォルダに入る / ファイルを関連アプリで開く",
            ),
            Action::Edit => Text::new("Edit file in the text editor", "テキストエディタで編集"),
            Action::Parent => Text::new("Parent directory", "親フォルダへ"),
            Action::HistoryBack => {
                Text::new("Back to the previous directory", "前に居たフォルダへ戻る")
            }
            Action::HistoryForward => Text::new("Forward again", "戻る前のフォルダへ進む"),
            Action::RecentDirs => Text::new(
                "Recent directories: pick one to go there",
                "最近使ったフォルダの一覧から選んで移動",
            ),
            Action::JumpDirs => Text::new(
                "Jump to a frequent directory: type a few letters",
                "よく行くフォルダへ数文字で移動",
            ),
            Action::AddBookmark => Text::new(
                "Bookmark this directory (name optional)",
                "このフォルダをブックマークに追加（名前は任意）",
            ),
            Action::Bookmarks => Text::new(
                "Bookmarks: pick one to go there, rename, reorder",
                "ブックマークの一覧から選んで移動（名前変更・並べ替え）",
            ),
            Action::GoBookmark(n) => GO_BOOKMARK
                .get(usize::from(n).wrapping_sub(1))
                .copied()
                .unwrap_or(Text::new("Go to a bookmark", "ブックマークへ移動")),
            Action::SwitchPane => Text::new("Switch pane", "左右のペインを切り替え"),
            Action::SyncOtherPane => Text::new(
                "Show this directory in the other pane",
                "反対側のペインにも同じフォルダを表示",
            ),
            Action::SyncFromOtherPane => Text::new(
                "Go to the other pane's directory",
                "反対側のペインと同じフォルダへ移動",
            ),
            Action::SwapPanes => {
                Text::new("Swap the left and right panes", "左右のペインを入れ替え")
            }
            Action::ToggleMark => Text::new(
                "Mark / unmark and move down",
                "マークを付ける / 外す（カーソルは下へ）",
            ),
            Action::MarkAll => Text::new("Mark all / clear marks", "すべてマーク / マークを解除"),
            Action::ToggleHidden => {
                Text::new("Show / hide hidden files", "隠しファイルの表示 / 非表示")
            }
            Action::Refresh => Text::new("Refresh both panes", "両ペインを再読み込み"),
            Action::Search => Text::new(
                "Search: jump to names as you type",
                "検索: 入力に合う名前へ移動",
            ),
            Action::SearchNext => Text::new("Next match of the last search", "前回の検索で次へ"),
            Action::SearchPrev => {
                Text::new("Previous match of the last search", "前回の検索で前へ")
            }
            Action::Filter => Text::new(
                "Filter: show only matching names (*.txt)",
                "絞り込み: 合う名前だけ表示（*.txt など）",
            ),
            Action::Grep => Text::new(
                "Search file contents below here (or in the marked items)",
                "ファイルの内容を検索（このフォルダ以下、または印を付けた項目）",
            ),
            Action::Sort => Text::new(
                "Sort by name / extension / size / time",
                "並べ替え（名前 / 拡張子 / サイズ / 日時）",
            ),
            Action::Copy => Text::new("Copy to the other pane", "反対側のペインへコピー"),
            Action::Move => Text::new("Move to the other pane", "反対側のペインへ移動"),
            Action::Delete => Text::new(
                "Delete (to the trash by default)",
                "削除（既定ではごみ箱へ）",
            ),
            Action::DeletePermanently => Text::new("Delete permanently", "完全に削除"),
            Action::Rename => Text::new("Rename", "名前の変更"),
            Action::MakeDir => Text::new("Make directory", "フォルダを作成"),
            Action::Undo => Text::new(
                "Undo the last copy / move / move to trash / rename / new folder",
                "直前のコピー / 移動 / ごみ箱への削除 / 名前の変更 / フォルダ作成を元に戻す",
            ),
            Action::CancelJob => Text::new(
                "Cancel the running copy / move / delete or comparison, or clear the filter",
                "実行中のコピー / 移動 / 削除 / 比較を中止、または絞り込みを解除",
            ),
            Action::Compare => Text::new(
                "Compare the two folders (name / time / size / content): mark the differences, or with sub-folders list them to copy",
                "左右のフォルダを比較（名前 / 日時 / サイズ / 内容）。違う項目をマーク、サブフォルダ込みなら一覧にしてコピー",
            ),
            Action::TogglePreview => Text::new(
                "Preview the file in the other pane, pointing out hidden text (on / off)",
                "反対側のペインにファイルの中身を表示し、隠れた文を指摘（オン / オフ）",
            ),
            Action::PreviewDown => Text::new("Scroll the preview down", "プレビューを下へ"),
            Action::PreviewUp => Text::new("Scroll the preview up", "プレビューを上へ"),
            Action::PreviewPageDown => Text::new(
                "Scroll the preview a page down",
                "プレビューを 1 ページ下へ",
            ),
            Action::PreviewPageUp => {
                Text::new("Scroll the preview a page up", "プレビューを 1 ページ上へ")
            }
            Action::PreviewNextFinding => {
                Text::new("Next finding in the preview", "プレビューで次の検出箇所へ")
            }
            Action::PreviewPrevFinding => Text::new(
                "Previous finding in the preview",
                "プレビューで前の検出箇所へ",
            ),
            Action::Properties => Text::new(
                "Properties: size, times, permissions / attributes, safety checks",
                "プロパティ（サイズ・日時・アクセス権 / 属性・安全確認の結果）",
            ),
            Action::Help => Text::new("Show this help", "このヘルプを表示"),
            Action::Quit => Text::new("Quit", "終了"),
        };
        t.get(lang)
    }
}

const GO_BOOKMARK: [Text; 9] = [
    Text::new("Go to bookmark 1", "ブックマーク 1 へ移動"),
    Text::new("Go to bookmark 2", "ブックマーク 2 へ移動"),
    Text::new("Go to bookmark 3", "ブックマーク 3 へ移動"),
    Text::new("Go to bookmark 4", "ブックマーク 4 へ移動"),
    Text::new("Go to bookmark 5", "ブックマーク 5 へ移動"),
    Text::new("Go to bookmark 6", "ブックマーク 6 へ移動"),
    Text::new("Go to bookmark 7", "ブックマーク 7 へ移動"),
    Text::new("Go to bookmark 8", "ブックマーク 8 へ移動"),
    Text::new("Go to bookmark 9", "ブックマーク 9 へ移動"),
];

impl fmt::Display for Action {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for Action {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .iter()
            .find(|(_, n)| *n == s)
            .map(|(a, _)| *a)
            .ok_or_else(|| format!("unknown action: {s:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for (action, name) in Action::ALL {
            assert_eq!(action.name(), *name);
            assert_eq!(name.parse::<Action>().unwrap(), *action);
            for lang in Lang::ALL {
                assert!(!action.description(lang).is_empty());
            }
        }
    }
}
