use std::fmt;
use std::str::FromStr;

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
    /// Switch focus between the left and right pane.
    SwitchPane,
    /// Make the inactive pane show the same directory as the active one.
    SyncOtherPane,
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
    /// Stop the copy, move or delete running in the background.
    CancelJob,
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
        (Action::SwitchPane, "switch_pane"),
        (Action::SyncOtherPane, "sync_other_pane"),
        (Action::ToggleMark, "toggle_mark"),
        (Action::MarkAll, "mark_all"),
        (Action::ToggleHidden, "toggle_hidden"),
        (Action::Refresh, "refresh"),
        (Action::Search, "search"),
        (Action::SearchNext, "search_next"),
        (Action::SearchPrev, "search_prev"),
        (Action::Filter, "filter"),
        (Action::Sort, "sort"),
        (Action::Copy, "copy"),
        (Action::Move, "move"),
        (Action::Delete, "delete"),
        (Action::DeletePermanently, "delete_permanently"),
        (Action::Rename, "rename"),
        (Action::MakeDir, "make_dir"),
        (Action::CancelJob, "cancel_job"),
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
    pub fn description(self) -> &'static str {
        match self {
            Action::CursorUp => "Cursor up",
            Action::CursorDown => "Cursor down",
            Action::PageUp => "Page up",
            Action::PageDown => "Page down",
            Action::CursorTop => "Jump to the top",
            Action::CursorBottom => "Jump to the bottom",
            Action::Enter => "Enter directory",
            Action::Open => "Enter directory / open file with its app",
            Action::Edit => "Edit file in the text editor",
            Action::Parent => "Parent directory",
            Action::SwitchPane => "Switch pane",
            Action::SyncOtherPane => "Show this directory in the other pane",
            Action::ToggleMark => "Mark / unmark and move down",
            Action::MarkAll => "Mark all / clear marks",
            Action::ToggleHidden => "Show / hide hidden files",
            Action::Refresh => "Refresh both panes",
            Action::Search => "Search: jump to names as you type",
            Action::SearchNext => "Next match of the last search",
            Action::SearchPrev => "Previous match of the last search",
            Action::Filter => "Filter: show only matching names (*.txt)",
            Action::Sort => "Sort by name / extension / size / time",
            Action::Copy => "Copy to the other pane",
            Action::Move => "Move to the other pane",
            Action::Delete => "Delete (to the trash by default)",
            Action::DeletePermanently => "Delete permanently",
            Action::Rename => "Rename",
            Action::MakeDir => "Make directory",
            Action::CancelJob => "Cancel the running copy / move / delete, or clear the filter",
            Action::Help => "Show this help",
            Action::Quit => "Quit",
        }
    }
}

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
        }
    }
}
