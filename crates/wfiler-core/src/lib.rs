//! UI-independent core of wfiler.
//!
//! This crate knows nothing about terminals. It owns the file-system model
//! (directory listings, cursor, marks), the set of user [`Action`]s, and the
//! key-binding configuration. A front end (the TUI today, possibly a GUI
//! later) translates its own input events into [`KeyChord`]s, looks them up in
//! a [`Keymap`], and feeds the resulting [`Action`]s to [`Filer::apply`].

pub mod action;
pub mod aifiles;
pub mod autorun;
pub mod bookmark;
pub mod colors;
pub mod columns;
pub mod compare;
pub mod config;
pub mod content;
pub mod dialog;
pub mod entry;
pub mod filer;
pub mod foldersync;
mod fsat;
pub mod grep;
pub mod help;
pub mod job;
pub mod jump;
pub mod keymap;
pub mod lang;
pub mod launch;
pub mod mouse;
pub mod names;
pub mod ops;
pub mod origin;
pub mod pane;
pub mod picker;
pub mod preview;
pub mod properties;
pub mod recent;
pub mod safety;
pub mod sanitize;
pub mod scan;
pub mod search;
pub mod sort;
pub mod textcheck;
pub mod trust;
mod undo;
mod volume;

pub use action::Action;
pub use autorun::{AutoRunPolicy, Finding};
pub use bookmark::{Bookmark, Bookmarks};
pub use colors::Colors;
pub use columns::{Clock, Column};
pub use compare::{CompareMode, CompareStats, Comparison, Diff};
pub use config::Config;
pub use content::{Disguise, Executable};
pub use dialog::{Choice, Dialog, DialogKind, DialogOption, LineInput};
pub use entry::{Entry, EntryKind};
pub use filer::{Filer, Outcome, Side};
pub use foldersync::{
    FileInfo, FolderSync, Selection, SyncCommand, SyncItem, SyncState, SyncStats,
};
pub use grep::{Grep, GrepCommand, GrepHit, GrepSettings};
pub use help::{HelpEntry, HelpLine, HelpOutcome, HelpSection, HelpView};
pub use job::{JobKind, Progress};
pub use jump::FrequentDirs;
pub use keymap::{Key, KeyChord, Keymap, Preset};
pub use lang::{Lang, Text};
pub use mouse::ClickTracker;
pub use pane::Pane;
pub use picker::{Picker, PickerCommand, PickerItem, PickerKind};
pub use properties::{PropLine, Properties, PropertiesOutcome};
pub use recent::RecentDirs;
pub use search::{Matcher, Prompt, PromptKind};
pub use sort::{SortKey, SortOrder};
