use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::action::Action;
use crate::aifiles::{self, AiFile};
use crate::autorun::Finding;
use crate::bookmark::Bookmarks;
use crate::colors::Colors;
use crate::columns::Column;
use crate::compare::{CompareMode, Comparison, Diff};
use crate::content::Disguise;
use crate::dialog::{Choice, Dialog, LineInput};
use crate::entry::{Entry, EntryKind};
use crate::foldersync::{FolderSync, SyncCommand};
use crate::grep::{Grep, GrepCommand, GrepSettings};
use crate::job::{file_name, items, Event, Job, JobKind, Progress, Summary, SyncCopy, UndoCheck};
use crate::jump::{self, FrequentDirs};
use crate::keymap::{KeyChord, Keymap};
use crate::lang::Lang;
use crate::launch;
use crate::names;
use crate::ops;
use crate::pane::Pane;
use crate::picker::{Picker, PickerCommand, PickerKind};
use crate::preview::{PreviewPanel, PreviewSettings};
use crate::properties::{Properties, PropertiesOutcome};
use crate::recent::RecentDirs;
use crate::safety::{self, OpenPolicy};
use crate::scan::{Checks, Scanner};
use crate::search::{Matcher, Prompt, PromptKind};
use crate::sort::{SortKey, SortOrder};
use crate::tr;
use crate::undo::{self, Irreversible, Record};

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Continue,
    Quit,
    /// The user asked for the key list; the front end shows a
    /// [`HelpView`](crate::HelpView) built from its keymap.
    ShowHelp,
    /// Edit this file: the front end hands the terminal (or a window) to
    /// the editor from [`launch::resolve_editor`], then refreshes.
    Edit(PathBuf),
}

/// Opens a file with its default app; replaceable for tests.
pub type Opener = fn(&Path) -> io::Result<()>;

/// What a dialog's answer will act on.
#[derive(Debug)]
enum Pending {
    Delete {
        paths: Vec<PathBuf>,
        to_trash: bool,
    },
    /// The running job asks whether to overwrite.
    Conflict,
    /// "Stop the running job?"
    CancelJob,
    /// "Quit and stop the running job?"
    Quit,
    Rename {
        path: PathBuf,
        /// The text the field started with. Submitting it unchanged is a
        /// no-op, even when it is a lossy spelling of a name that is not
        /// valid UTF-8 / UTF-16.
        original: String,
    },
    MakeDir,
    /// "Open this program?"
    Open {
        path: PathBuf,
    },
    /// The sort menu of the active pane.
    Sort,
    /// The folder compare menu.
    Compare,
    /// "Clear the list of recent directories?"
    ClearRecent,
    /// "Clear the list of frequent directories?"
    ClearFrequent,
    /// The name for a new bookmark of `path`.
    AddBookmark {
        path: PathBuf,
    },
    /// A new name for the bookmark of `path`.
    RenameBookmark {
        path: PathBuf,
    },
    /// "Copy the selected files of the sub-folder comparison?"
    SyncCopy {
        copies: Vec<SyncCopy>,
        dest_root: PathBuf,
    },
    /// "Undo the last operation?"
    Undo,
    /// The text to search the contents of `roots` for.
    Grep {
        roots: Vec<PathBuf>,
        base: PathBuf,
        show_hidden: bool,
    },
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
    /// The copy, move or delete running in the background, if any.
    job: Option<Job>,
    /// A question from the job not shown yet (another dialog was open).
    ask: Option<(PathBuf, PathBuf)>,
    open_policy: OpenPolicy,
    /// Looks at the files on screen, in the background, for programs
    /// behind harmless-looking names and for files that run something
    /// when their folder is opened.
    scanner: Scanner,
    /// The pane listings the scanner last saw (see [`Pane::generation`]).
    scanned: [Option<u64>; 2],
    opener: Opener,
    /// The search or filter line being typed.
    prompt: Option<Prompt>,
    /// The last finished search, for next / previous.
    last_search: Option<Matcher>,
    /// The language of messages and dialogs.
    lang: Lang,
    /// Detail columns shown after the name, in screen order.
    columns: Vec<Column>,
    /// Recently used directories (empty and off until
    /// [`Filer::set_recent`]).
    recent: RecentDirs,
    /// The directory of each pane when it was last recorded in `recent`.
    recorded: [Option<PathBuf>; 2],
    /// A failure to save `recent` was reported; do not repeat it on every
    /// directory change.
    recent_error_shown: bool,
    /// Frequently used directories, ranked (empty and off until
    /// [`Filer::set_frequent`]). Recorded along with `recent`.
    frequent: FrequentDirs,
    /// A failure to save `frequent` was reported.
    frequent_error_shown: bool,
    /// The open directory list (recent directories or bookmarks), if any.
    picker: Option<Picker>,
    /// The open properties screen, if any.
    properties: Option<Properties>,
    /// Bookmarked directories (kept in memory until
    /// [`Filer::set_bookmarks`]).
    bookmarks: Bookmarks,
    /// The text preview of the entry under the cursor.
    preview: PreviewPanel,
    /// Whether files that AI assistants obey (`CLAUDE.md`, ...) are
    /// marked in the list.
    mark_ai_files: bool,
    /// Colors of names in the lists.
    colors: Colors,
    /// The last content search (it may still run while its list is
    /// closed).
    grep: Option<Grep>,
    /// Whether the content search results list is open.
    grep_shown: bool,
    grep_settings: GrepSettings,
    /// The last comparison of the two panes' folders, while both still
    /// show what was compared.
    compare: Option<Comparison>,
    /// The last comparison with sub-folders (it may still run while its
    /// list is closed).
    sync: Option<FolderSync>,
    /// Whether its list is open.
    sync_shown: bool,
    /// The last file operation, for undo.
    last_op: Option<Record>,
}

/// How many target names a confirmation dialog lists.
const LIST_MAX: usize = 8;

impl Filer {
    pub fn new(
        left: impl Into<PathBuf>,
        right: impl Into<PathBuf>,
        show_hidden: bool,
    ) -> io::Result<Self> {
        Self::with_sort(left, right, show_hidden, SortOrder::default())
    }

    /// Like [`Filer::new`], listing both panes in `sort` order from the
    /// start. When both panes show the same directory (as when started
    /// with one or no argument) it is read only once.
    pub fn with_sort(
        left: impl Into<PathBuf>,
        right: impl Into<PathBuf>,
        show_hidden: bool,
        sort: SortOrder,
    ) -> io::Result<Self> {
        let left = Pane::with_sort(left, show_hidden, sort)?;
        let right = Pane::beside(&left, right)?;
        Ok(Filer {
            panes: [left, right],
            active: Side::Left,
            status: None,
            status_is_error: false,
            dialog: None,
            pending: None,
            delete_to_trash: true,
            job: None,
            ask: None,
            open_policy: OpenPolicy::default(),
            scanner: Scanner::new(checks(&OpenPolicy::default(), true)),
            scanned: [None, None],
            opener: launch::open_with_default_app,
            prompt: None,
            last_search: None,
            lang: Lang::default(),
            columns: Column::DEFAULT.to_vec(),
            recent: RecentDirs::in_memory(0),
            recorded: [None, None],
            recent_error_shown: false,
            frequent: FrequentDirs::in_memory(0),
            frequent_error_shown: false,
            picker: None,
            properties: None,
            bookmarks: Bookmarks::in_memory(),
            preview: PreviewPanel::default(),
            mark_ai_files: true,
            colors: Colors::default(),
            grep: None,
            grep_shown: false,
            compare: None,
            sync: None,
            sync_shown: false,
            last_op: None,
            grep_settings: GrepSettings::default(),
        })
    }

    /// Use `recent` for the recently used directories and record the
    /// directories shown now (the active pane's first).
    pub fn set_recent(&mut self, recent: RecentDirs) {
        self.recent = recent;
        self.recorded = [None, None];
        self.recent_error_shown = false;
        self.track_dirs();
    }

    pub fn recent(&self) -> &RecentDirs {
        &self.recent
    }

    /// Use `frequent` for the frequently used directories. Visits are
    /// counted from the next directory change; call this before
    /// [`Filer::set_recent`] so the directories shown at start count too.
    pub fn set_frequent(&mut self, frequent: FrequentDirs) {
        self.frequent = frequent;
        self.frequent_error_shown = false;
    }

    pub fn frequent(&self) -> &FrequentDirs {
        &self.frequent
    }

    /// Record the panes' directories in the recent list when they changed
    /// since last time. Called after everything that can change a
    /// directory.
    fn track_dirs(&mut self) {
        let order = [self.active.other(), self.active];
        for side in order {
            let i = side.index();
            let cwd = self.panes[i].cwd();
            if self.recorded[i].as_deref() == Some(cwd) {
                continue;
            }
            let cwd = cwd.to_path_buf();
            let r = self.recent.touch(&cwd);
            let f = self.frequent.visit(&cwd);
            self.recorded[i] = Some(cwd);
            self.report_recent_error(r.map(|_| ()));
            self.report_frequent_error(f.map(|_| ()));
        }
    }

    fn report_frequent_error(&mut self, r: io::Result<()>) {
        if let Err(e) = r {
            if !self.frequent_error_shown {
                self.frequent_error_shown = true;
                let file = self
                    .frequent
                    .file()
                    .map(|f| f.display().to_string())
                    .unwrap_or_default();
                self.set_status(tr!(
                    self.lang,
                    "cannot save frequent directories to {file}: {e}",
                    "よく行くフォルダを {file} に保存できません: {e}"
                ));
            }
        }
    }

    fn report_recent_error(&mut self, r: io::Result<()>) {
        match r {
            Err(e) if !self.recent_error_shown => {
                self.recent_error_shown = true;
                let file = self
                    .recent
                    .file()
                    .map(|f| f.display().to_string())
                    .unwrap_or_default();
                self.set_status(tr!(
                    self.lang,
                    "cannot save recent directories to {file}: {e}",
                    "最近使ったフォルダを {file} に保存できません: {e}"
                ));
            }
            _ => {}
        }
    }

    /// The open directory list, if any. While it is open,
    /// [`Filer::apply`] does nothing; move in it and type with
    /// [`Filer::picker_mut`], and act with [`Filer::picker_command`].
    pub fn picker(&self) -> Option<&Picker> {
        self.picker.as_ref()
    }

    pub fn picker_mut(&mut self) -> Option<&mut Picker> {
        self.picker.as_mut()
    }

    /// The open properties screen, if any. While it is open,
    /// [`Filer::apply`] does nothing; pass keys to
    /// [`Filer::properties_key`].
    pub fn properties(&self) -> Option<&Properties> {
        self.properties.as_ref()
    }

    pub fn properties_mut(&mut self) -> Option<&mut Properties> {
        self.properties.as_mut()
    }

    /// A key on the properties screen: scrolls, or closes it.
    pub fn properties_key(&mut self, chord: KeyChord, keymap: &Keymap) {
        if let Some(p) = self.properties.as_mut() {
            if p.handle_key(chord, keymap) == PropertiesOutcome::Close {
                self.properties = None;
            }
        }
    }

    pub fn close_properties(&mut self) {
        self.properties = None;
    }

    /// Open the properties of the entry under the cursor (of the
    /// directory itself on `..`).
    fn show_properties(&mut self) {
        let pane = self.active_pane();
        let path = match pane.current() {
            Some(e) if e.kind == EntryKind::Parent => pane.cwd().to_path_buf(),
            Some(e) => e.path.clone(),
            None => pane.cwd().to_path_buf(),
        };
        self.properties = Some(Properties::inspect(
            &path,
            &self.open_policy,
            self.mark_ai_files,
            self.lang,
        ));
    }

    fn open_recent(&mut self) {
        if !self.recent.is_enabled() {
            self.info(self.lang.pick(
                "Recent directories are turned off ([recent] max = 0 in the config)",
                "最近使ったフォルダは無効です（設定の [recent] max = 0）",
            ));
            return;
        }
        self.track_dirs();
        let current = self.active_pane().cwd().to_path_buf();
        self.picker = Some(Picker::new(
            PickerKind::Recent,
            self.recent.dirs(),
            Some(&current),
        ));
    }

    /// Open the frequent directories list, best ranked first, leaving out
    /// the directory the active pane shows.
    fn open_frequent(&mut self) {
        if !self.frequent.is_enabled() {
            self.info(self.lang.pick(
                "Frequent directories are turned off ([jump] max = 0 in the config)",
                "よく行くフォルダは無効です（設定の [jump] max = 0）",
            ));
            return;
        }
        self.track_dirs();
        let current = self.active_pane().cwd().to_path_buf();
        let dirs: Vec<PathBuf> = self
            .frequent
            .ranked(jump::now_secs())
            .into_iter()
            .filter(|d| *d != current)
            .collect();
        self.picker = Some(Picker::new(PickerKind::Frequent, &dirs, None));
    }

    /// Use `bookmarks` (loaded by the front end, which knows where the
    /// file lives).
    pub fn set_bookmarks(&mut self, bookmarks: Bookmarks) {
        self.bookmarks = bookmarks;
    }

    pub fn bookmarks(&self) -> &Bookmarks {
        &self.bookmarks
    }

    /// The bookmarks as the list shows them.
    fn bookmark_items(&self) -> Vec<(PathBuf, Option<String>)> {
        self.bookmarks
            .items()
            .iter()
            .map(|b| (b.path.clone(), b.name.clone()))
            .collect()
    }

    /// Read the bookmarks file again if it changed, telling the user when
    /// it cannot be read.
    fn reload_bookmarks(&mut self) {
        if self.bookmarks.reload_if_changed() {
            self.report_bookmark_problem();
        }
    }

    fn report_bookmark_problem(&mut self) {
        if let Some(p) = self.bookmarks.problem(self.lang) {
            let file = self
                .bookmarks
                .file()
                .map(|f| f.display().to_string())
                .unwrap_or_default();
            let msg = tr!(
                self.lang,
                "{file}: {p} (fix the file; bookmarks are not saved until then)",
                "{file}: {p}（ファイルを直すまでブックマークの変更は保存されません）"
            );
            self.set_status(msg);
        }
    }

    /// Report a failed change to the bookmarks.
    fn bookmark_error(&mut self, e: io::Error) {
        if e.kind() == io::ErrorKind::InvalidData && self.bookmarks.has_problem() {
            self.report_bookmark_problem();
        } else {
            let file = self
                .bookmarks
                .file()
                .map(|f| f.display().to_string())
                .unwrap_or_default();
            self.set_status(tr!(
                self.lang,
                "bookmarks: {e} ({file})",
                "ブックマーク: {e}（{file}）"
            ));
        }
    }

    /// Show the bookmarks again in the open list (after a change), with
    /// the cursor on `focus`.
    fn refresh_bookmark_picker(&mut self, focus: Option<&Path>) {
        let items = self.bookmark_items();
        if let Some(p) = self
            .picker
            .as_mut()
            .filter(|p| p.kind() == PickerKind::Bookmarks)
        {
            p.replace(&items, focus);
        }
    }

    fn open_bookmarks(&mut self) {
        self.reload_bookmarks();
        let items = self.bookmark_items();
        self.picker = Some(Picker::with_names(PickerKind::Bookmarks, &items, None));
    }

    /// Ask for a name, then bookmark the active pane's directory.
    fn ask_add_bookmark(&mut self) {
        self.reload_bookmarks();
        let dir = self.active_pane().cwd().to_path_buf();
        let lang = self.lang;
        if let Some(n) = self.bookmarks.number_of(&dir) {
            let d = dir.display();
            self.info(tr!(
                lang,
                "Already bookmarked as number {n}: {d}",
                "すでに {n} 番に登録されています: {d}"
            ));
            return;
        }
        let mut dialog = Dialog::text_input(
            lang.pick("Add bookmark", "ブックマークに追加"),
            LineInput::default(),
        );
        dialog.lines = vec![
            dir.display().to_string(),
            lang.pick(
                "Name (optional; leave empty to show the path):",
                "名前（任意。空欄ならパスを表示）:",
            )
            .to_string(),
        ];
        self.dialog = Some(dialog);
        self.pending = Some(Pending::AddBookmark { path: dir });
    }

    fn add_bookmark(&mut self, dir: &Path, name: &str) {
        let lang = self.lang;
        match self.bookmarks.add(dir, Some(name)) {
            Ok(added) => {
                let n = self.bookmarks.number_of(dir).unwrap_or(0);
                let d = dir.display();
                if added {
                    self.info(tr!(
                        lang,
                        "Bookmarked as number {n}: {d}",
                        "{n} 番にブックマークしました: {d}"
                    ));
                } else {
                    self.info(tr!(
                        lang,
                        "Already bookmarked as number {n}: {d}",
                        "すでに {n} 番に登録されています: {d}"
                    ));
                }
            }
            Err(e) => self.bookmark_error(e),
        }
        self.refresh_bookmark_picker(Some(dir));
    }

    fn ask_rename_bookmark(&mut self, dir: PathBuf) {
        let lang = self.lang;
        let current = self
            .bookmarks
            .items()
            .iter()
            .find(|b| b.path == dir)
            .and_then(|b| b.name.clone())
            .unwrap_or_default();
        let mut dialog = Dialog::text_input(
            lang.pick("Bookmark name", "ブックマークの名前"),
            LineInput::new(&current),
        );
        dialog.lines = vec![
            dir.display().to_string(),
            lang.pick(
                "Name (leave empty to show the path):",
                "名前（空欄ならパスを表示）:",
            )
            .to_string(),
        ];
        self.dialog = Some(dialog);
        self.pending = Some(Pending::RenameBookmark { path: dir });
    }

    fn rename_bookmark(&mut self, dir: &Path, name: &str) {
        match self.bookmarks.rename(dir, Some(name)) {
            Ok(true) => {}
            Ok(false) => {
                let d = dir.display();
                self.set_status(tr!(
                    self.lang,
                    "Not bookmarked any more: {d}",
                    "ブックマークにありません: {d}"
                ));
            }
            Err(e) => self.bookmark_error(e),
        }
        self.refresh_bookmark_picker(Some(dir));
    }

    /// Go to bookmark `n` (from 1) in the active pane.
    fn go_bookmark(&mut self, n: usize) {
        self.reload_bookmarks();
        let lang = self.lang;
        let Some(dir) = self.bookmarks.nth(n).map(|b| b.path.clone()) else {
            self.info(tr!(
                lang,
                "No bookmark {n}",
                "ブックマーク {n} はありません"
            ));
            return;
        };
        if let Err(e) = self.active_pane_mut().chdir(&dir, None) {
            let d = dir.display();
            self.set_status(tr!(
                lang,
                "bookmark {n}: {d}: {e}",
                "ブックマーク {n}: {d}: {e}"
            ));
        }
    }

    /// Act on the open directory list: go to the selected directory,
    /// remove it from the list, clear the list (asks first), close, and
    /// for bookmarks also add, rename and reorder.
    /// Content search settings (file size and hit limits).
    pub fn set_grep_settings(&mut self, settings: GrepSettings) {
        self.grep_settings = settings;
    }

    /// The content search results list, while it is open. While it is
    /// open, [`Filer::apply`] does nothing; move in it and type with
    /// [`Filer::grep_mut`], and act with [`Filer::grep_command`].
    pub fn grep(&self) -> Option<&Grep> {
        self.grep.as_ref().filter(|_| self.grep_shown)
    }

    pub fn grep_mut(&mut self) -> Option<&mut Grep> {
        self.grep.as_mut().filter(|_| self.grep_shown)
    }

    /// Whether a content search is running (its list may be closed).
    pub fn is_grepping(&self) -> bool {
        self.grep.as_ref().is_some_and(Grep::is_running)
    }

    /// Block until the content search ends. For tests.
    pub fn wait_for_grep(&mut self) {
        if let Some(g) = self.grep.as_mut() {
            g.wait();
        }
        self.poll_grep();
    }

    fn poll_grep(&mut self) {
        let Some(g) = self.grep.as_mut() else {
            return;
        };
        let was_running = g.is_running();
        g.poll();
        // Finished while its list was closed: say so.
        if was_running && !g.is_running() && !self.grep_shown {
            let msg = g.summary(self.lang);
            self.info(msg);
        }
    }

    /// Ask what to search the contents of the files for: under the active
    /// pane's directory, or in the marked items.
    fn ask_grep(&mut self) {
        let lang = self.lang;
        let pane = self.active_pane();
        let base = pane.cwd().to_path_buf();
        let show_hidden = pane.show_hidden();
        let marked = pane.marked_count();
        let roots = if marked > 0 {
            pane.targets()
        } else {
            vec![base.clone()]
        };
        let place = if marked > 0 {
            tr!(
                lang,
                "In the {marked} marked items",
                "印を付けた {marked} 個の中"
            )
        } else {
            let d = base.display();
            tr!(lang, "In {d} and below", "{d} 以下")
        };
        let mut lines = vec![place];
        let last = self.grep.as_ref().map(|g| g.query().to_string());
        if self
            .grep
            .as_ref()
            .is_some_and(|g| g.is_same(g.query(), &roots, show_hidden))
        {
            lines.push(
                lang.pick(
                    "Enter with the same text shows the last results (F5 there searches again).",
                    "同じ語のまま Enter で前回の結果を表示（結果一覧で F5 を押すと再検索）。",
                )
                .into(),
            );
        }
        self.dialog = Some(
            Dialog::text_input(
                lang.pick("Search file contents", "ファイルの内容を検索"),
                LineInput::new(last.as_deref().unwrap_or("")),
            )
            .with_lines(lines),
        );
        self.pending = Some(Pending::Grep {
            roots,
            base,
            show_hidden,
        });
    }

    fn start_grep(&mut self, query: &str, roots: Vec<PathBuf>, base: PathBuf, show_hidden: bool) {
        if query.is_empty() {
            return;
        }
        if self
            .grep
            .as_ref()
            .is_some_and(|g| g.is_same(query, &roots, show_hidden))
        {
            self.grep_shown = true;
            return;
        }
        // Dropping the last search stops it.
        self.grep = Grep::start(query, roots, base, show_hidden, self.grep_settings);
        self.grep_shown = self.grep.is_some();
    }

    /// Act in the content search results list.
    pub fn grep_command(&mut self, cmd: GrepCommand) -> Outcome {
        if self.dialog.is_some() || !self.grep_shown {
            return Outcome::Continue;
        }
        let Some(g) = self.grep.as_mut() else {
            self.grep_shown = false;
            return Outcome::Continue;
        };
        self.status = None;
        let hit = g.current().cloned();
        match cmd {
            GrepCommand::Close => {
                if g.is_running() {
                    g.stop();
                } else {
                    self.grep_shown = false;
                }
            }
            GrepCommand::Again => g.restart(),
            GrepCommand::Wider => {
                if g.can_widen() {
                    g.widen();
                }
            }
            GrepCommand::Edit => {
                if let Some(hit) = hit {
                    return Outcome::Edit(hit.path);
                }
            }
            GrepCommand::Open => {
                let Some(hit) = hit else {
                    return Outcome::Continue;
                };
                self.go_to_hit(&hit.path, hit.line);
            }
        }
        Outcome::Continue
    }

    /// Show `path` in the active pane with the cursor on it, and line
    /// `line` (from 1) in the preview.
    fn go_to_hit(&mut self, path: &Path, line: usize) {
        if !self.go_to_path(path) {
            return;
        }
        self.grep_shown = false;
        if self.preview.is_on() {
            self.preview.show_line(path, line.saturating_sub(1));
            let current = self.active_pane().current().cloned();
            self.preview.follow(current.as_ref());
        }
        self.track_dirs();
    }

    /// Show `path` in the active pane with the cursor on it. False when
    /// its folder could not be opened.
    fn go_to_path(&mut self, path: &Path) -> bool {
        let lang = self.lang;
        let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
            return false;
        };
        let name = name.to_string_lossy().into_owned();
        let pane = self.active_pane_mut();
        let r = if pane.cwd() == dir {
            // A filter may hide it.
            if pane.position_of(&name).is_none() {
                pane.set_filter(None);
            }
            if !pane.select(&name) {
                // Created since the listing was read.
                pane.refresh().map(|_| {
                    pane.select(&name);
                })
            } else {
                Ok(())
            }
        } else {
            pane.chdir(dir, Some(&name))
        };
        if let Err(e) = r {
            let d = dir.display();
            self.set_status(format!("{d}: {e}"));
            return false;
        }
        if self.active_pane().current().map(|e| e.path.as_path()) != Some(path) {
            let shown = crate::sanitize::path(path);
            self.set_status(tr!(lang, "Not found: {shown}", "見つかりません: {shown}"));
        }
        true
    }

    pub fn picker_command(&mut self, cmd: PickerCommand) -> Outcome {
        if self.dialog.is_some() {
            return Outcome::Continue;
        }
        let Some(picker) = self.picker.as_ref() else {
            return Outcome::Continue;
        };
        let kind = picker.kind();
        if !kind.commands().contains(&cmd) {
            return Outcome::Continue;
        }
        let selected = picker.current().map(|it| it.path.clone());
        let narrowed = picker.is_narrowed();
        let lang = self.lang;
        self.status = None;
        match cmd {
            PickerCommand::Close => self.picker = None,
            PickerCommand::Open => {
                let Some(dir) = selected else {
                    return Outcome::Continue;
                };
                match self.active_pane_mut().chdir(&dir, None) {
                    Ok(()) => {
                        self.picker = None;
                        self.track_dirs();
                    }
                    Err(e) => {
                        let d = dir.display();
                        self.set_status(tr!(
                            lang,
                            "{d}: {e} (Delete removes it from the list)",
                            "{d}: {e}（Delete で一覧から削除できます）"
                        ));
                    }
                }
            }
            PickerCommand::Remove => {
                let Some(dir) = selected else {
                    return Outcome::Continue;
                };
                let r = match kind {
                    PickerKind::Recent => self.recent.remove(&dir),
                    PickerKind::Frequent => self.frequent.remove(&dir),
                    PickerKind::Bookmarks => self.bookmarks.remove(&dir),
                };
                match kind {
                    PickerKind::Recent | PickerKind::Frequent => {
                        if let Some(p) = self.picker.as_mut() {
                            p.remove(&dir);
                        }
                    }
                    PickerKind::Bookmarks => self.refresh_bookmark_picker(None),
                }
                // A pane showing it now does not add it back to the recent
                // list until it leaves and comes back.
                match r {
                    Ok(_) => {
                        let d = dir.display();
                        self.info(tr!(
                            lang,
                            "Removed from the list: {d}",
                            "一覧から削除しました: {d}"
                        ));
                    }
                    Err(e) => match kind {
                        PickerKind::Recent => self.set_status(format!("recent: {e}")),
                        PickerKind::Frequent => self.set_status(format!("jump: {e}")),
                        PickerKind::Bookmarks => self.bookmark_error(e),
                    },
                }
            }
            PickerCommand::ClearAll if kind == PickerKind::Frequent => {
                let n = self.frequent.entries().len();
                if n == 0 {
                    return Outcome::Continue;
                }
                let mut lines = vec![lang
                    .pick(
                        "The list and its visit counts are emptied, and its saved file deleted.",
                        "一覧と訪問回数を空にし、保存ファイルも削除します。",
                    )
                    .to_string()];
                if let Some(f) = self.frequent.file() {
                    lines.push(f.display().to_string());
                }
                self.dialog = Some(Dialog::confirm(
                    tr!(
                        lang,
                        "Clear all {n} frequent directories?",
                        "よく行くフォルダ {n} 件をすべて消去しますか？"
                    ),
                    lines,
                    true,
                ));
                self.pending = Some(Pending::ClearFrequent);
            }
            PickerCommand::ClearAll => {
                let n = self.recent.dirs().len();
                if n == 0 {
                    return Outcome::Continue;
                }
                let mut lines = vec![lang
                    .pick(
                        "The list is emptied and its saved file deleted.",
                        "一覧を空にし、保存ファイルも削除します。",
                    )
                    .to_string()];
                if let Some(f) = self.recent.file() {
                    lines.push(f.display().to_string());
                }
                self.dialog = Some(Dialog::confirm(
                    tr!(
                        lang,
                        "Clear all {n} recent directories?",
                        "最近使ったフォルダ {n} 件をすべて消去しますか？"
                    ),
                    lines,
                    true,
                ));
                self.pending = Some(Pending::ClearRecent);
            }
            PickerCommand::Add => self.ask_add_bookmark(),
            PickerCommand::Rename => {
                if let Some(dir) = selected {
                    self.ask_rename_bookmark(dir);
                }
            }
            PickerCommand::MoveUp | PickerCommand::MoveDown => {
                let Some(dir) = selected else {
                    return Outcome::Continue;
                };
                if narrowed {
                    self.set_status(lang.pick(
                        "Clear the typed text first (Ctrl+u) to reorder",
                        "並べ替えるには先に入力を消してください（Ctrl+u）",
                    ));
                    return Outcome::Continue;
                }
                let up = cmd == PickerCommand::MoveUp;
                if let Err(e) = self.bookmarks.move_one(&dir, up) {
                    self.bookmark_error(e);
                }
                self.refresh_bookmark_picker(Some(&dir));
            }
        }
        Outcome::Continue
    }

    fn clear_recent(&mut self) {
        let r = self.recent.clear();
        if let Some(p) = self.picker.as_mut() {
            p.clear();
        }
        match r {
            Ok(()) => self.info(self.lang.pick(
                "Recent directories cleared",
                "最近使ったフォルダを消去しました",
            )),
            Err(e) => self.set_status(format!("recent: {e}")),
        }
    }

    fn clear_frequent(&mut self) {
        let r = self.frequent.clear();
        if let Some(p) = self.picker.as_mut() {
            p.clear();
        }
        match r {
            Ok(()) => self.info(self.lang.pick(
                "Frequent directories cleared",
                "よく行くフォルダを消去しました",
            )),
            Err(e) => self.set_status(format!("jump: {e}")),
        }
    }

    /// Set the sort order of both panes (the configured default).
    pub fn set_sort(&mut self, order: SortOrder) {
        let [a, b] = &mut self.panes;
        crate::pane::sort_pair(a, b, order);
    }

    /// The language of status messages and dialogs (English by default).
    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
    }

    pub fn lang(&self) -> Lang {
        self.lang
    }

    /// The detail columns to show after the name (size and time by
    /// default). Narrow panes drop them from the end; see
    /// [`crate::columns::fit`].
    pub fn set_columns(&mut self, columns: Vec<Column>) {
        self.columns = columns;
    }

    pub fn columns(&self) -> &[Column] {
        &self.columns
    }

    /// Whether [`Action::Delete`] sends files to the trash (the default)
    /// or deletes them for good.
    pub fn set_delete_to_trash(&mut self, on: bool) {
        self.delete_to_trash = on;
    }

    /// What to ask about before opening a file with its app.
    pub fn set_open_policy(&mut self, policy: OpenPolicy) {
        self.scanner.set_checks(checks(&policy, self.mark_ai_files));
        self.scanned = [None, None];
        self.open_policy = policy;
    }

    /// How much the preview reads and which hidden-text checks it runs.
    pub fn set_preview_settings(&mut self, settings: PreviewSettings) {
        self.preview.set_settings(settings);
    }

    /// Colors of names in the lists (`[colors]` in the config file).
    pub fn set_colors(&mut self, colors: Colors) {
        self.colors = colors;
    }

    /// Colors of names in the lists.
    pub fn colors(&self) -> Colors {
        self.colors
    }

    /// Whether files that AI assistants read and obey (`CLAUDE.md`,
    /// `.cursorrules`, MCP settings, ...) are marked (on by default).
    pub fn set_mark_ai_files(&mut self, on: bool) {
        self.mark_ai_files = on;
        self.scanner
            .set_checks(checks(&self.open_policy, self.mark_ai_files));
        self.scanned = [None, None];
    }

    /// The preview pane's state: whether it is on, what it shows, where it
    /// is scrolled to. It shows the entry under the active pane's cursor,
    /// in the other pane.
    pub fn preview(&self) -> &PreviewPanel {
        &self.preview
    }

    /// Scroll the preview by `delta` lines (the mouse wheel).
    pub fn scroll_preview(&mut self, delta: isize) {
        self.preview.scroll(delta);
    }

    /// Wait until the preview has read its file. For tests.
    pub fn wait_for_preview(&mut self) {
        self.tick();
        self.preview.wait();
    }

    /// What `entry` is for AI assistants (instructions they obey, settings
    /// that start programs), when such files are marked.
    pub fn ai_file(&self, entry: &Entry) -> Option<AiFile> {
        if !self.mark_ai_files || entry.kind == EntryKind::Parent {
            return None;
        }
        aifiles::classify(&entry.path, entry.is_dir_like())
    }

    /// Hidden AI assistant files of the pane's directory (`.claude`,
    /// `.cursorrules`), while hidden files are not shown.
    pub fn hidden_ai_files(&self, side: Side) -> &[String] {
        self.scanner.hidden_ai(side.index())
    }

    /// What `entry` really is when its name hides a program, a script or
    /// a shortcut (`photo.jpg` that is an `.exe`). Known only once the
    /// background check of the rows on screen has reached it (see
    /// [`Filer::tick`]); `None` until then.
    pub fn content_warning(&self, entry: &Entry) -> Option<&Disguise> {
        self.scanner.lookup(entry)?.disguise.as_ref()
    }

    /// What `entry` runs just by opening its folder (a VS Code task, an
    /// Explorer command file, ...; see [`crate::autorun`]). Known once the
    /// background check has reached it, like [`Filer::content_warning`].
    pub fn autorun_warning(&self, entry: &Entry) -> Option<&Finding> {
        self.scanner.lookup(entry)?.autorun.as_ref()
    }

    /// Hidden entries of the pane's directory that run something when it
    /// is opened (`.vscode`, `.git`, `.envrc`), while hidden files are
    /// not shown. Empty when they are shown (they get their own mark).
    pub fn hidden_autorun(&self, side: Side) -> &[(String, Finding)] {
        self.scanner.hidden(side.index())
    }

    /// Why `entry` is marked in the list, in one line: what runs when its
    /// folder is opened, the program behind its name, or the invisible
    /// characters in its name. `None` for ordinary entries.
    pub fn entry_warning(&self, entry: &Entry) -> Option<String> {
        if let Some(f) = self.autorun_warning(entry) {
            return Some(f.reason(self.lang));
        }
        if let Some(d) = self.content_warning(entry) {
            return Some(d.reason(self.lang));
        }
        if entry.name_is_suspicious() {
            return Some(self.lang
                .pick(
                    "The name contains control or invisible characters (shown as <U+...>, <x..> or symbols like ␛).",
                    "名前に制御文字や見えない文字が含まれています（<U+...>・<x..>・␛ などで表示しています）。",
                )
                .to_string());
        }
        self.ai_file(entry)
            .map(|k| k.reason(&entry.display_name(), self.lang))
    }

    /// Whether the content check is still reading files on screen, so a
    /// front end can redraw soon to show the result.
    pub fn is_checking_content(&self) -> bool {
        self.scanner.is_busy()
    }

    /// Replace how files are opened (the OS default app). For tests and
    /// front ends with their own launcher.
    pub fn set_opener(&mut self, opener: Opener) {
        self.opener = opener;
    }

    /// Make the `to` pane show the directory of the `from` pane, with the
    /// cursor on the same entry. The move is recorded in `to`'s history
    /// (and in the recent directories, like any other move).
    fn sync_panes(&mut self, from: Side, to: Side) -> io::Result<()> {
        let src = self.pane(from);
        let dir = src.cwd().to_path_buf();
        let name = src.current().map(|e| e.name.clone());
        if self.pane(to).cwd() == dir {
            self.info(self.lang.pick(
                "Both panes already show this directory",
                "両方のペインはすでに同じフォルダです",
            ));
            return Ok(());
        }
        let [a, b] = &mut self.panes;
        let (src, dst) = match from {
            Side::Left => (&*a, b),
            Side::Right => (&*b, a),
        };
        dst.chdir_like(src, name.as_deref())
    }

    /// Refresh the inactive pane after the active one was reloaded,
    /// reusing its listing when both show the same directory.
    fn refresh_other(&mut self) -> io::Result<()> {
        let [a, b] = &mut self.panes;
        match self.active {
            Side::Left => b.refresh_like(a),
            Side::Right => a.refresh_like(b),
        }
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
        self.status = Some(crate::sanitize::sanitize(&msg.into()).into_owned());
        self.status_is_error = true;
    }

    fn info(&mut self, msg: impl Into<String>) {
        self.status = Some(crate::sanitize::sanitize(&msg.into()).into_owned());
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

    /// Progress of the background job, if one is running.
    pub fn job_progress(&self) -> Option<Progress> {
        self.job.as_ref().map(Job::progress)
    }

    pub fn is_busy(&self) -> bool {
        self.job.is_some()
    }

    /// Collect news from the background job: open a dialog when it has a
    /// question, and report the result when it is done. Front ends call
    /// this regularly (every redraw); it never blocks.
    pub fn tick(&mut self) {
        self.pump(None);
        self.scanner.poll();
        let gens = [self.panes[0].generation(), self.panes[1].generation()];
        if gens.iter().zip(&self.scanned).any(|(g, s)| Some(*g) != *s) {
            // A listing was read again: folders may hold new files.
            self.scanner.forget_dirs();
        }
        for (i, pane) in self.panes.iter().enumerate() {
            if pane.show_hidden() {
                self.scanner.clear_hidden(i);
            } else {
                self.scanner.request_hidden(i, pane.cwd(), gens[i]);
            }
        }
        self.scanned = gens.map(Some);
        let [left, right] = &self.panes;
        self.scanner
            .request(left.visible().iter().chain(right.visible()));
        self.preview.poll();
        let current = self.active_pane().current().cloned();
        self.preview.follow(current.as_ref());
        self.poll_grep();
        self.poll_compare();
        self.poll_sync();
        // A refresh after the job may have moved a pane whose directory
        // was removed.
        self.track_dirs();
    }

    /// Block until the background job finishes or needs an answer. Mainly
    /// for tests and scripted use.
    pub fn wait_for_job(&mut self) {
        while self.job.is_some() && self.dialog.is_none() {
            self.pump(Some(Duration::from_millis(50)));
        }
    }

    fn pump(&mut self, mut wait: Option<Duration>) {
        while let Some(event) = self.job.as_ref().and_then(|j| j.poll(wait.take())) {
            match event {
                Event::Ask { src, dst } => self.ask = Some((src, dst)),
                Event::Done(summary) => {
                    let Some(job) = self.job.take() else {
                        break;
                    };
                    let (msg, failed) =
                        summary.message_for(job.kind, job.dest_dir.as_deref(), job.undo, self.lang);
                    self.record_job(&job, summary);
                    drop(job);
                    self.ask = None;
                    if matches!(self.pending, Some(Pending::CancelJob | Pending::Conflict)) {
                        self.dialog = None;
                        self.pending = None;
                    }
                    let refresh = self.refresh_all();
                    if failed {
                        self.set_status(msg);
                    } else if let Err(e) = refresh {
                        self.set_status(format!("refresh: {e}"));
                    } else {
                        self.info(msg);
                    }
                }
            }
        }
        if self.dialog.is_none() {
            if let Some((src, dst)) = self.ask.take() {
                let dest_dir = dst.parent().unwrap_or(&dst).to_path_buf();
                self.dialog = Some(conflict_dialog(&src, &dst, &dest_dir, self.lang));
                self.pending = Some(Pending::Conflict);
            }
        }
    }

    /// The search or filter line being typed, if any. While it is open,
    /// [`Filer::apply`] does nothing; send keys with [`Filer::edit_prompt`],
    /// [`Filer::prompt_next`], [`Filer::prompt_accept`] and
    /// [`Filer::prompt_cancel`].
    pub fn prompt(&self) -> Option<&Prompt> {
        self.prompt.as_ref()
    }

    fn open_prompt(&mut self, kind: PromptKind) {
        let pane = self.active_pane();
        let prev_filter = pane.filter().map(str::to_string);
        let text = match kind {
            // Start from the filter in effect so it can be edited.
            PromptKind::Filter => prev_filter.clone().unwrap_or_default(),
            PromptKind::Search => String::new(),
        };
        let mut prompt = Prompt {
            kind,
            input: LineInput::new(&text),
            start: pane.cursor(),
            origin: pane.cursor(),
            prev_filter,
            prev_name: pane.current().map(|e| e.name.clone()),
            matches: 0,
            position: 0,
        };
        let matcher = Matcher::new(&text);
        if let Some(m) = &matcher {
            (prompt.matches, prompt.position) = pane.match_stats(m);
        }
        self.prompt = Some(prompt);
    }

    /// Edit the prompt's text; the cursor (search) or the listing (filter)
    /// follows right away.
    pub fn edit_prompt(&mut self, f: impl FnOnce(&mut LineInput)) {
        let Some(prompt) = self.prompt.as_mut() else {
            return;
        };
        let before = prompt.input.text();
        f(&mut prompt.input);
        if prompt.input.text() != before {
            self.update_prompt();
        }
    }

    fn update_prompt(&mut self) {
        let Some(mut prompt) = self.prompt.take() else {
            return;
        };
        let text = prompt.input.text();
        let matcher = Matcher::new(&text);
        let pane = self.active_pane_mut();
        match prompt.kind {
            PromptKind::Search => match &matcher {
                None => pane.set_cursor(prompt.origin),
                Some(m) => {
                    if let Some(i) = pane.find(m, prompt.origin, true, true) {
                        pane.set_cursor(i);
                    }
                }
            },
            PromptKind::Filter => pane.set_filter(Some(&text)),
        }
        (prompt.matches, prompt.position) = match &matcher {
            Some(m) => pane.match_stats(m),
            None => (0, 0),
        };
        self.prompt = Some(prompt);
    }

    /// Move to the next (or previous) match of the text being typed.
    pub fn prompt_next(&mut self, forward: bool) {
        let Some(prompt) = self.prompt.as_mut() else {
            return;
        };
        let Some(m) = Matcher::new(&prompt.input.text()) else {
            return;
        };
        let pane = &mut self.panes[self.active.index()];
        if let Some(i) = pane.find(&m, pane.cursor(), forward, false) {
            pane.set_cursor(i);
            prompt.origin = i;
        }
        (prompt.matches, prompt.position) = pane.match_stats(&m);
    }

    /// Finish typing: keep the cursor where it is (search) or keep the
    /// filter (an empty filter shows everything again).
    pub fn prompt_accept(&mut self) {
        let Some(prompt) = self.prompt.take() else {
            return;
        };
        let text = prompt.input.text();
        match prompt.kind {
            PromptKind::Search => {
                if let Some(m) = Matcher::new(&text) {
                    if prompt.matches == 0 {
                        self.set_status(tr!(
                            self.lang,
                            "Not found: {text}",
                            "見つかりません: {text}"
                        ));
                    }
                    self.last_search = Some(m);
                }
            }
            PromptKind::Filter => {
                let pane = self.active_pane();
                let (shown, total) = (pane.shown_count(), pane.total_count());
                let msg = if pane.filter().is_some() {
                    tr!(
                        self.lang,
                        "Filter {text}: {shown} of {total} shown",
                        "絞り込み {text}: {total} 個中 {shown} 個を表示"
                    )
                } else if prompt.prev_filter.is_some() {
                    self.lang
                        .pick("Filter cleared", "絞り込みを解除しました")
                        .to_string()
                } else {
                    return;
                };
                self.info(msg);
            }
        }
    }

    /// Close the prompt and go back to where the cursor (and the filter)
    /// was before it opened.
    pub fn prompt_cancel(&mut self) {
        let Some(prompt) = self.prompt.take() else {
            return;
        };
        let pane = self.active_pane_mut();
        if prompt.kind == PromptKind::Filter {
            pane.set_filter(prompt.prev_filter.as_deref());
        }
        let back = prompt.prev_name.as_deref().is_some_and(|n| pane.select(n));
        if !back {
            pane.set_cursor(prompt.start);
        }
    }

    /// Mouse: a press on `side`'s list at `row` (0 = the top visible row;
    /// `None` = on the pane but not on its list, e.g. the border). Makes
    /// the pane active and, on an entry, puts the cursor there. Returns
    /// whether it hit an entry.
    ///
    /// Ignored while a dialog is open. An open search or filter line is
    /// finished first, as if Enter was pressed.
    pub fn click(&mut self, side: Side, row: Option<usize>) -> bool {
        if self.dialog.is_some()
            || self.picker.is_some()
            || self.grep_shown
            || self.properties.is_some()
        {
            return false;
        }
        if self.prompt.is_some() {
            self.prompt_accept();
        }
        self.active = side;
        let pane = self.pane_mut(side);
        match row
            .map(|r| pane.offset() + r)
            .filter(|&i| i < pane.entries().len())
        {
            Some(i) => {
                pane.set_cursor(i);
                true
            }
            None => false,
        }
    }

    /// Mouse: like [`Filer::click`], then mark or unmark the entry (the
    /// cursor stays on it).
    pub fn click_mark(&mut self, side: Side, row: Option<usize>) -> bool {
        if !self.click(side, row) {
            return false;
        }
        let pane = self.pane_mut(side);
        let at = pane.cursor();
        pane.toggle_mark();
        pane.set_cursor(at);
        true
    }

    /// Mouse wheel: move the cursor of `side` by `delta` rows without
    /// changing the active pane. Ignored while a dialog or the search /
    /// filter line is open.
    pub fn scroll(&mut self, side: Side, delta: isize) {
        if self.dialog.is_some()
            || self.prompt.is_some()
            || self.picker.is_some()
            || self.grep_shown
            || self.properties.is_some()
        {
            return;
        }
        self.pane_mut(side).move_cursor(delta);
    }

    /// Jump to the next / previous match of the last search.
    fn search_again(&mut self, forward: bool) {
        let Some(m) = self.last_search.clone() else {
            self.set_status(self.lang.pick(
                "No search yet: press the search key first",
                "まだ検索していません。先に検索キーを押してください",
            ));
            return;
        };
        let pane = self.active_pane_mut();
        match pane.find(&m, pane.cursor(), forward, false) {
            Some(i) => {
                pane.set_cursor(i);
                let (count, pos) = pane.match_stats(&m);
                self.info(format!("/{}  {pos}/{count}", m.query()));
            }
            None => {
                let q = m.query();
                self.set_status(tr!(self.lang, "Not found: {q}", "見つかりません: {q}"));
            }
        }
    }

    /// Run one action. `page` is the number of visible rows, used for paging.
    pub fn apply(&mut self, action: Action, page: usize) -> Outcome {
        if self.dialog.is_some()
            || self.prompt.is_some()
            || self.picker.is_some()
            || self.grep_shown
            || self.sync_shown
            || self.properties.is_some()
        {
            return Outcome::Continue;
        }
        let outcome = self.run_action(action, page);
        self.track_dirs();
        outcome
    }

    fn run_action(&mut self, action: Action, page: usize) -> Outcome {
        self.status = None;
        if let Some(job) = &self.job {
            match action {
                Action::Quit => {
                    let what = job.kind.noun(self.lang);
                    self.dialog = Some(Dialog::confirm(
                        tr!(
                            self.lang,
                            "Quit while {what}?",
                            "{what}の途中ですが終了しますか？"
                        ),
                        vec![self
                            .lang
                            .pick(
                                "The operation will be cancelled.",
                                "実行中の処理は中止されます。",
                            )
                            .into()],
                        true,
                    ));
                    self.pending = Some(Pending::Quit);
                    return Outcome::Continue;
                }
                Action::CancelJob => {
                    if !job.is_cancelling() {
                        self.ask_cancel_job();
                    }
                    return Outcome::Continue;
                }
                Action::Copy
                | Action::Move
                | Action::Delete
                | Action::DeletePermanently
                | Action::Rename
                | Action::MakeDir
                | Action::Undo => {
                    self.set_status(tr!(
                        self.lang,
                        "{action}: busy, wait for the current operation or cancel it",
                        "{action}: 別の処理を実行中です。終わるまで待つか中止してください"
                    ));
                    return Outcome::Continue;
                }
                _ => {}
            }
        }
        let page = page.max(1) as isize;
        let lang = self.lang;
        let pane = self.active_pane_mut();
        let result: io::Result<()> = match action {
            Action::Quit => return Outcome::Quit,
            Action::Help => return Outcome::ShowHelp,
            Action::Properties => {
                self.show_properties();
                Ok(())
            }
            Action::TogglePreview => {
                let on = !self.preview.is_on();
                self.preview.set_on(on);
                let current = self.active_pane().current().cloned();
                self.preview.follow(current.as_ref());
                Ok(())
            }
            Action::PreviewDown
            | Action::PreviewUp
            | Action::PreviewPageDown
            | Action::PreviewPageUp
            | Action::PreviewNextFinding
            | Action::PreviewPrevFinding => {
                self.preview_action(action, page);
                Ok(())
            }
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
            Action::Open => {
                if pane
                    .current()
                    .is_some_and(|e| e.is_dir_like() || e.kind == EntryKind::Parent)
                {
                    pane.enter().map(|_| ())
                } else {
                    self.open_current();
                    Ok(())
                }
            }
            Action::Edit => match self.current_file("edit") {
                Some(path) => return Outcome::Edit(path),
                None => Ok(()),
            },
            Action::Parent => pane.go_parent(),
            Action::HistoryBack | Action::HistoryForward => {
                let back = action == Action::HistoryBack;
                let moved = if back { pane.back() } else { pane.forward() };
                if let Ok(false) = moved {
                    self.info(if back {
                        lang.pick("No earlier directory", "これより前の履歴はありません")
                    } else {
                        lang.pick("No later directory", "これより先の履歴はありません")
                    });
                }
                moved.map(|_| ())
            }
            Action::SwitchPane => {
                self.active = self.active.other();
                Ok(())
            }
            Action::SyncOtherPane => self.sync_panes(self.active, self.active.other()),
            Action::SyncFromOtherPane => self.sync_panes(self.active.other(), self.active),
            Action::SwapPanes => {
                self.panes.swap(0, 1);
                self.recorded.swap(0, 1);
                if let Some(c) = &mut self.compare {
                    c.swap();
                }
                if let Some(s) = &mut self.sync {
                    s.swap();
                }
                self.active = self.active.other();
                Ok(())
            }
            Action::ToggleHidden => {
                let show = !self.active_pane().show_hidden();
                let [a, b] = &mut self.panes;
                a.set_show_hidden(show)
                    .and_then(|()| b.set_show_hidden_like(show, a))
            }
            Action::Refresh => self.refresh_all(),
            Action::Compare => {
                self.ask_compare();
                Ok(())
            }
            Action::Sort => {
                let now = pane.sort().describe(lang);
                self.dialog = Some(Dialog::sort_menu(
                    lang.pick("Sort", "並べ替え"),
                    vec![
                        tr!(lang, "Now: {now}", "現在: {now}"),
                        lang.pick(
                            "Pick the same key again to reverse.",
                            "同じキーをもう一度選ぶと逆順になります。",
                        )
                        .into(),
                    ],
                ));
                self.pending = Some(Pending::Sort);
                Ok(())
            }
            Action::RecentDirs => {
                self.open_recent();
                Ok(())
            }
            Action::JumpDirs => {
                self.open_frequent();
                Ok(())
            }
            Action::Bookmarks => {
                self.open_bookmarks();
                Ok(())
            }
            Action::AddBookmark => {
                self.ask_add_bookmark();
                Ok(())
            }
            Action::GoBookmark(n) => {
                self.go_bookmark(usize::from(n));
                Ok(())
            }
            Action::Search => {
                self.open_prompt(PromptKind::Search);
                Ok(())
            }
            Action::Filter => {
                self.open_prompt(PromptKind::Filter);
                Ok(())
            }
            Action::Grep => {
                self.ask_grep();
                Ok(())
            }
            Action::SearchNext => {
                self.search_again(true);
                Ok(())
            }
            Action::SearchPrev => {
                self.search_again(false);
                Ok(())
            }
            Action::Copy => {
                self.start_transfer(JobKind::Copy);
                Ok(())
            }
            Action::Move => {
                self.start_transfer(JobKind::Move);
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
            Action::Undo => {
                self.ask_undo();
                Ok(())
            }
            Action::MakeDir => {
                self.dialog = Some(Dialog::text_input(
                    lang.pick("Make directory", "フォルダを作成"),
                    LineInput::default(),
                ));
                self.pending = Some(Pending::MakeDir);
                Ok(())
            }
            // No job: stop comparing, or clear the filter, if any.
            Action::CancelJob => {
                if let Some(c) = self.compare.as_mut().filter(|c| c.is_running()) {
                    c.stop();
                    let msg = c.summary(lang);
                    self.info(msg);
                } else if self.active_pane().filter().is_some() {
                    self.active_pane_mut().set_filter(None);
                    self.info(lang.pick("Filter cleared", "絞り込みを解除しました"));
                }
                Ok(())
            }
        };
        if let Err(e) = result {
            self.set_status(format!("{action}: {e}"));
        }
        Outcome::Continue
    }

    fn preview_action(&mut self, action: Action, page: isize) {
        let lang = self.lang;
        if !self.preview.is_on() {
            self.info(lang.pick("The preview is off", "プレビューは表示されていません"));
            return;
        }
        match action {
            Action::PreviewDown => self.preview.scroll(1),
            Action::PreviewUp => self.preview.scroll(-1),
            Action::PreviewPageDown => self.preview.scroll(page),
            Action::PreviewPageUp => self.preview.scroll(-page),
            _ => {
                let forward = action == Action::PreviewNextFinding;
                if !self.preview.select_hit(forward) {
                    self.info(lang.pick(
                        "Nothing was found in this preview",
                        "このプレビューに検出箇所はありません",
                    ));
                }
            }
        }
    }

    /// Answer the open dialog. For an input dialog, [`Choice::Yes`] submits
    /// the text and anything else cancels.
    pub fn choose(&mut self, choice: Choice) -> Outcome {
        let outcome = self.answer(choice);
        // Show a question the job asked meanwhile, or the job's result.
        self.tick();
        self.track_dirs();
        outcome
    }

    fn answer(&mut self, choice: Choice) -> Outcome {
        let (Some(dialog), Some(pending)) = (self.dialog.take(), self.pending.take()) else {
            self.dialog = None;
            self.pending = None;
            return Outcome::Continue;
        };
        let text = dialog.input().map(LineInput::text);
        match pending {
            Pending::Delete { paths, to_trash } => {
                if choice == Choice::Yes {
                    let kind = if to_trash {
                        JobKind::Trash
                    } else {
                        JobKind::Delete
                    };
                    self.start_job(kind, paths, None);
                }
            }
            Pending::Conflict => {
                if let Some(job) = &self.job {
                    job.answer(choice);
                }
            }
            Pending::CancelJob => {
                if choice == Choice::Yes {
                    self.cancel_job();
                }
            }
            Pending::Quit => {
                if choice == Choice::Yes {
                    // Dropping the job cancels it and waits for its thread.
                    self.cancel_job();
                    self.job = None;
                    return Outcome::Quit;
                }
            }
            Pending::Rename { path, original } => {
                if let (Choice::Yes, Some(name)) = (choice, text) {
                    if name != original {
                        match names::check(&name, false) {
                            Ok(()) => self.rename(&path, &name),
                            Err(p) => {
                                let shown = file_name(&path);
                                let title = tr!(self.lang, "Rename {shown}", "名前の変更: {shown}");
                                self.retry_name(title, &name, p);
                                self.pending = Some(Pending::Rename { path, original });
                            }
                        }
                    }
                }
            }
            Pending::MakeDir => {
                if let (Choice::Yes, Some(name)) = (choice, text) {
                    match names::check(&name, true) {
                        Ok(()) => self.make_dir(&name),
                        Err(p) => {
                            let title = self.lang.pick("Make directory", "フォルダを作成");
                            self.retry_name(title.to_string(), &name, p);
                            self.pending = Some(Pending::MakeDir);
                        }
                    }
                }
            }
            Pending::Open { path } => {
                if choice == Choice::Yes {
                    self.launch(&path);
                }
            }
            Pending::Sort => {
                if let Choice::Pick(key) = choice {
                    self.pick_sort(key);
                }
            }
            Pending::Compare => match choice {
                Choice::Pick('r') => {
                    if self.sync.is_some() {
                        self.sync_shown = true;
                    }
                }
                Choice::Pick(key) if key.is_ascii_uppercase() => {
                    if let Some(mode) = CompareMode::from_key(key.to_ascii_lowercase()) {
                        self.start_folder_sync(mode);
                    }
                }
                Choice::Pick(key) => {
                    if let Some(mode) = CompareMode::from_key(key) {
                        self.compare(mode);
                    }
                }
                _ => {}
            },
            Pending::SyncCopy { copies, dest_root } => {
                if choice == Choice::Yes {
                    self.start_sync_copy(copies, dest_root);
                } else {
                    self.sync_shown = self.sync.is_some();
                }
            }
            Pending::ClearRecent => {
                if choice == Choice::Yes {
                    self.clear_recent();
                }
            }
            Pending::ClearFrequent => {
                if choice == Choice::Yes {
                    self.clear_frequent();
                }
            }
            Pending::AddBookmark { path } => {
                if let (Choice::Yes, Some(name)) = (choice, text) {
                    self.add_bookmark(&path, &name);
                }
            }
            Pending::RenameBookmark { path } => {
                if let (Choice::Yes, Some(name)) = (choice, text) {
                    self.rename_bookmark(&path, &name);
                }
            }
            Pending::Undo => {
                if choice == Choice::Yes {
                    self.undo();
                }
            }
            Pending::Grep {
                roots,
                base,
                show_hidden,
            } => {
                if let (Choice::Yes, Some(query)) = (choice, text) {
                    self.start_grep(&query, roots, base, show_hidden);
                }
            }
        }
        Outcome::Continue
    }

    /// Apply a sort menu answer to the active pane.
    fn pick_sort(&mut self, key: char) {
        let mut order = self.active_pane().sort();
        match key {
            'n' => order.pick(SortKey::Name),
            'e' => order.pick(SortKey::Ext),
            's' => order.pick(SortKey::Size),
            't' => order.pick(SortKey::Time),
            'r' => order.descending = !order.descending,
            'd' => order.dirs_first = !order.dirs_first,
            _ => return,
        }
        self.active_pane_mut().set_sort(order);
        let now = order.describe(self.lang);
        self.info(tr!(self.lang, "Sort: {now}", "並べ替え: {now}"));
    }

    /// Open the folder compare menu.
    fn ask_compare(&mut self) {
        let lang = self.lang;
        let last = self.sync.is_some();
        if self.panes[0].cwd() == self.panes[1].cwd() && !last {
            self.info(lang.pick(
                "Both panes show the same folder; open another one to compare",
                "左右が同じフォルダです。比べるには片側で別のフォルダを開いてください",
            ));
            return;
        }
        self.dialog = Some(Dialog::compare_menu(
            lang.pick("Compare folders", "フォルダ比較"),
            vec![
                lang.pick(
                    "n t s c: these folders only; marks what is only on one side, newer, or different, ready to copy.",
                    "n t s c: このフォルダだけ。片側だけ・新しい・違う項目をマークします（そのままコピーできます）。",
                )
                .into(),
                lang.pick(
                    "T S C: sub-folders too; lists the files that differ, to pick and copy. Enter: time.",
                    "T S C: サブフォルダも。違うファイルを一覧にし、選んでコピーできます。Enter: 日時",
                )
                .into(),
            ],
            last,
        ));
        self.pending = Some(Pending::Compare);
    }

    /// Compare the panes' folders by `mode` and mark what differs (marks
    /// made before are replaced).
    pub fn compare(&mut self, mode: CompareMode) {
        let [l, r] = &self.panes;
        let comparison = Comparison::start(
            mode,
            [l.cwd().to_path_buf(), r.cwd().to_path_buf()],
            [l.generation(), r.generation()],
            l.entries(),
            r.entries(),
        );
        for (i, pane) in self.panes.iter_mut().enumerate() {
            pane.clear_marks();
            pane.add_marks(comparison.marked(i));
        }
        let msg = comparison.summary(self.lang);
        self.compare = Some(comparison);
        self.info(msg);
    }

    /// The last comparison, while both panes still show what it compared.
    pub fn comparison(&self) -> Option<&Comparison> {
        self.compare.as_ref()
    }

    /// How `entry`, shown on `side`, differs from the other side in the
    /// last comparison.
    pub fn diff(&self, side: Side, entry: &Entry) -> Option<Diff> {
        self.compare.as_ref()?.diff(side.index(), &entry.path)
    }

    /// Wait for the contents comparison to finish. Mainly for tests.
    pub fn wait_for_compare(&mut self) {
        while self.compare.as_ref().is_some_and(Comparison::is_running) {
            self.poll_compare();
            std::thread::sleep(Duration::from_millis(5));
        }
        self.poll_compare();
    }

    /// Mark what the contents comparison found, and drop a comparison
    /// whose folders were left or read again.
    fn poll_compare(&mut self) {
        let Some(c) = self.compare.as_mut() else {
            return;
        };
        let gens = [self.panes[0].generation(), self.panes[1].generation()];
        if gens != c.generations {
            self.compare = None;
            return;
        }
        let was_running = c.is_running();
        let found = c.poll();
        for [a, b] in &found {
            self.panes[0].add_marks([a]);
            self.panes[1].add_marks([b]);
        }
        if was_running {
            let msg = c.summary(self.lang);
            self.info(msg);
        }
    }

    /// Compare the panes' folders with their sub-folders by `mode` and
    /// open the list of files that differ (copying from the active pane).
    pub fn start_folder_sync(&mut self, mode: CompareMode) {
        let [l, r] = &self.panes;
        if l.cwd() == r.cwd() {
            self.info(self.lang.pick(
                "Both panes show the same folder; open another one to compare",
                "左右が同じフォルダです。比べるには片側で別のフォルダを開いてください",
            ));
            return;
        }
        let roots = [l.cwd().to_path_buf(), r.cwd().to_path_buf()];
        let show_hidden = l.show_hidden() && r.show_hidden();
        // Dropping the last comparison stops it.
        self.sync = Some(FolderSync::start(
            mode,
            roots,
            show_hidden,
            self.active.index(),
        ));
        self.sync_shown = true;
    }

    /// The list of the comparison with sub-folders, while it is open.
    /// While it is open, [`Filer::apply`] does nothing; move in it with
    /// [`Filer::folder_sync_mut`] and act with [`Filer::sync_command`].
    pub fn folder_sync(&self) -> Option<&FolderSync> {
        self.sync.as_ref().filter(|_| self.sync_shown)
    }

    pub fn folder_sync_mut(&mut self) -> Option<&mut FolderSync> {
        self.sync.as_mut().filter(|_| self.sync_shown)
    }

    /// Whether a comparison with sub-folders is running (its list may be
    /// closed).
    pub fn is_syncing(&self) -> bool {
        self.sync.as_ref().is_some_and(FolderSync::is_running)
    }

    /// Block until the comparison with sub-folders ends. For tests.
    pub fn wait_for_folder_sync(&mut self) {
        if let Some(s) = self.sync.as_mut() {
            s.wait();
        }
        self.poll_sync();
    }

    fn poll_sync(&mut self) {
        let Some(s) = self.sync.as_mut() else {
            return;
        };
        let was_running = s.is_running();
        s.poll();
        if was_running && !s.is_running() && !self.sync_shown {
            let msg = s.summary(self.lang);
            self.info(msg);
        }
    }

    /// Act in the list of the comparison with sub-folders.
    pub fn sync_command(&mut self, cmd: SyncCommand) -> Outcome {
        if self.dialog.is_some() || !self.sync_shown {
            return Outcome::Continue;
        }
        let lang = self.lang;
        let Some(s) = self.sync.as_mut() else {
            self.sync_shown = false;
            return Outcome::Continue;
        };
        self.status = None;
        match cmd {
            SyncCommand::Close => {
                if s.is_running() {
                    s.stop();
                } else {
                    self.sync_shown = false;
                }
            }
            SyncCommand::Again => s.restart(),
            SyncCommand::Direction => s.flip(),
            SyncCommand::Toggle => {
                if s.toggle() {
                    s.move_cursor(1);
                } else if s.current().is_some() {
                    self.set_status(lang.pick(
                        "This one cannot be copied: it is not a file on the source side, or a folder or link is in its place",
                        "これはコピーできません（コピー元にファイルがないか、反対側の同じ場所がフォルダやリンクです）",
                    ));
                }
            }
            SyncCommand::ToggleAll => s.toggle_all(),
            SyncCommand::Open => {
                let Some(item) = s.current() else {
                    return Outcome::Continue;
                };
                let from = s.from();
                let side = if item.info[from].is_some() {
                    from
                } else {
                    1 - from
                };
                let path = item.paths[side].clone();
                if self.go_to_path(&path) {
                    self.sync_shown = false;
                }
                self.track_dirs();
            }
            SyncCommand::Copy => self.ask_sync_copy(),
        }
        Outcome::Continue
    }

    /// Ask before copying the selected files of the sub-folder
    /// comparison.
    fn ask_sync_copy(&mut self) {
        let lang = self.lang;
        let Some(s) = self.sync.as_ref() else {
            return;
        };
        if s.is_running() {
            self.set_status(lang.pick(
                "Still comparing; wait for it to finish or stop it (Esc)",
                "比較中です。終わるまで待つか、Esc で止めてください",
            ));
            return;
        }
        if self.job.is_some() {
            self.set_status(lang.pick(
                "copy: busy, wait for the current operation or cancel it",
                "コピー: 別の処理を実行中です。終わるまで待つか中止してください",
            ));
            return;
        }
        let copies = s.copies();
        if copies.is_empty() {
            self.set_status(lang.pick(
                "Nothing selected (Space selects a file)",
                "何も選んでいません（Space でファイルを選びます）",
            ));
            return;
        }
        let sel = s.selection();
        let (from, to) = (s.from(), 1 - s.from());
        let src = crate::sanitize::path(&s.roots()[from]);
        let dest_root = s.roots()[to].clone();
        let dst = crate::sanitize::path(&dest_root);
        let n = sel.files;
        let size = crate::columns::human_size(sel.bytes);
        let mut lines = vec![
            tr!(lang, "From: {src}", "コピー元: {src}"),
            tr!(lang, "To:   {dst}", "コピー先: {dst}"),
            tr!(
                lang,
                "{n} files, {size}, into the same sub-folders (made as needed).",
                "{n} 個のファイル（{size}）を同じサブフォルダへ（なければ作ります）。"
            ),
        ];
        if sel.replace > 0 {
            let k = sel.replace;
            lines.push(tr!(
                lang,
                "{k} of them replace an older file there.",
                "うち {k} 個はコピー先の古いファイルを上書きします。"
            ));
        }
        if sel.replace_newer > 0 {
            let k = sel.replace_newer;
            lines.push(tr!(
                lang,
                "Caution: {k} replace a NEWER file there.",
                "注意: {k} 個はコピー先の新しいファイルを上書きします。"
            ));
        }
        lines.push(
            lang.pick(
                "Nothing is deleted. A file that changed since the comparison is asked about.",
                "削除はしません。比較の後で変わったファイルは、その時に確認します。",
            )
            .into(),
        );
        let danger = sel.replace > 0;
        self.dialog = Some(Dialog::confirm(
            tr!(
                lang,
                "Copy {n} files?",
                "{n} 個のファイルをコピーしますか？"
            ),
            lines,
            danger,
        ));
        self.pending = Some(Pending::SyncCopy { copies, dest_root });
        self.sync_shown = false;
    }

    /// Copy the files of a folder sync in the background; the list is
    /// done with (compare again to see what is left).
    fn start_sync_copy(&mut self, copies: Vec<SyncCopy>, dest_root: PathBuf) {
        self.sync = None;
        self.sync_shown = false;
        self.job = Some(Job::start_sync(copies, dest_root));
        self.last_op = Some(Record::Irreversible(Irreversible::FolderSync));
        self.tick();
    }

    fn ask_cancel_job(&mut self) {
        let Some(job) = &self.job else {
            return;
        };
        let lang = self.lang;
        let what = job.kind.noun(lang);
        let note = match job.kind {
            JobKind::Copy => lang.pick(
                "A file copied half way is removed.",
                "コピー途中のファイルは削除されます。",
            ),
            JobKind::Move => lang.pick(
                "Files moved so far stay in the destination.",
                "移動済みのファイルは移動先に残ります。",
            ),
            JobKind::Trash | JobKind::Delete => lang.pick(
                "Files deleted so far stay deleted.",
                "削除済みのファイルは元に戻りません。",
            ),
        };
        self.dialog = Some(Dialog::confirm(
            tr!(lang, "Stop {what}?", "{what}を中止しますか？"),
            vec![note.into()],
            false,
        ));
        self.pending = Some(Pending::CancelJob);
    }

    /// Request the running job to stop; it reports back through
    /// [`Filer::tick`].
    pub fn cancel_job(&mut self) {
        if let Some(job) = &self.job {
            job.cancel();
        }
        self.ask = None;
    }

    fn start_job(&mut self, kind: JobKind, paths: Vec<PathBuf>, dest_dir: Option<PathBuf>) {
        // The targets are captured; clear the marks now so the pane shows
        // that they were taken.
        self.active_pane_mut().clear_marks();
        self.job = Some(Job::start(kind, paths, dest_dir));
        self.tick();
    }

    fn start_transfer(&mut self, kind: JobKind) {
        let verb = match kind {
            JobKind::Move => "move",
            _ => "copy",
        };
        let items = self.active_pane().targets();
        if items.is_empty() {
            self.set_status(nothing_selected(verb, self.lang));
            return;
        }
        let dest_dir = self.pane(self.active.other()).cwd().to_path_buf();
        if dest_dir == self.active_pane().cwd() {
            self.set_status(tr!(
                self.lang,
                "{verb}: both panes show the same directory",
                "{verb}: 両方のペインが同じフォルダです"
            ));
            return;
        }
        self.start_job(kind, items, Some(dest_dir));
    }

    fn refresh_all(&mut self) -> io::Result<()> {
        let [a, b] = &mut self.panes;
        match a.refresh() {
            Ok(()) => b.refresh_like(a),
            Err(e) => {
                let _ = b.refresh();
                Err(e)
            }
        }
    }

    fn ask_delete(&mut self, to_trash: bool) {
        let paths = self.active_pane().targets();
        if paths.is_empty() {
            self.set_status(nothing_selected("delete", self.lang));
            return;
        }
        let lang = self.lang;
        let n = items(paths.len(), lang);
        let title = if to_trash {
            tr!(
                lang,
                "Move {n} to the trash?",
                "{n}をごみ箱へ移動しますか？"
            )
        } else {
            tr!(lang, "Delete {n} permanently?", "{n}を完全に削除しますか？")
        };
        let mut lines: Vec<String> = paths
            .iter()
            .take(LIST_MAX)
            .map(|p| entry_label(p))
            .collect();
        if paths.len() > LIST_MAX {
            let more = paths.len() - LIST_MAX;
            lines.push(tr!(lang, "... and {more} more", "ほか {more} 個"));
        }
        if let Some(note) = links_note(&paths, lang) {
            lines.push(note);
        }
        if !to_trash {
            lines.push(
                lang.pick("This cannot be undone.", "元に戻せません。")
                    .into(),
            );
        }
        self.dialog = Some(Dialog::confirm(title, lines, !to_trash));
        self.pending = Some(Pending::Delete { paths, to_trash });
    }

    /// The file (not directory) under the cursor, or a status message.
    fn current_file(&mut self, what: &str) -> Option<PathBuf> {
        match self.active_pane().current() {
            Some(e) if e.kind != EntryKind::Parent && !e.is_dir_like() => Some(e.path.clone()),
            Some(e) if e.kind != EntryKind::Parent => {
                let name = e.display_name();
                self.set_status(tr!(
                    self.lang,
                    "{what}: {name} is a directory",
                    "{what}: {name} はフォルダです"
                ));
                None
            }
            _ => {
                self.set_status(nothing_selected(what, self.lang));
                None
            }
        }
    }

    /// Open the file under the cursor with its app, asking first when it
    /// would run a program or looks disguised.
    fn open_current(&mut self) {
        let Some(path) = self.current_file("open") else {
            return;
        };
        let lang = self.lang;
        let check = safety::assess(&path, &self.open_policy, lang);
        if !check.needs_confirmation() {
            self.launch(&path);
            return;
        }
        let mut lines = vec![entry_label(&path), String::new()];
        lines.extend(check.reasons);
        lines.push(String::new());
        lines.push(
            lang.pick(
                "Open it only if you trust where it came from.",
                "入手元が信頼できる場合だけ開いてください。",
            )
            .into(),
        );
        self.dialog = Some(Dialog::confirm(
            lang.pick(
                "Run or open this file?",
                "このファイルを実行 / 開きますか？",
            ),
            lines,
            true,
        ));
        self.pending = Some(Pending::Open { path });
    }

    fn launch(&mut self, path: &Path) {
        match (self.opener)(path) {
            Ok(()) => {
                let name = file_name(path);
                self.info(tr!(self.lang, "Opened {name}", "{name} を開きました"));
            }
            Err(e) => self.set_status(format!("open {}: {e}", file_name(path))),
        }
    }

    fn ask_rename(&mut self) {
        let Some(entry) = self
            .active_pane()
            .current()
            .filter(|e| e.kind != EntryKind::Parent)
        else {
            self.set_status(nothing_selected("rename", self.lang));
            return;
        };
        let input = LineInput::for_file_name(&entry.name, entry.is_dir_like());
        let name = entry.display_name();
        let title = tr!(self.lang, "Rename {name}", "名前の変更: {name}");
        self.pending = Some(Pending::Rename {
            path: entry.path.clone(),
            original: entry.name.clone(),
        });
        self.dialog = Some(Dialog::text_input(title, input));
    }

    /// Ask for a name again, keeping what was typed and saying why it
    /// was refused, so the user can fix it instead of starting over.
    fn retry_name(&mut self, title: String, typed: &str, problem: names::NameProblem) {
        let mut dialog = Dialog::text_input(title, LineInput::new(typed))
            .with_lines(vec![problem.message(self.lang)]);
        dialog.danger = true;
        self.dialog = Some(dialog);
    }

    fn rename(&mut self, path: &Path, name: &str) {
        if path.file_name().is_some_and(|n| n == name) {
            return;
        }
        match ops::rename(path, name) {
            Ok(new) => {
                if let Some(old) = path.file_name() {
                    self.last_op = Some(Record::Rename {
                        path: new,
                        old: old.to_os_string(),
                    });
                }
                let r = self.active_pane_mut().reload(Some(name));
                let other = self.refresh_other();
                match r.and(other) {
                    Ok(()) => self.info(tr!(
                        self.lang,
                        "Renamed to {name}",
                        "名前を {name} に変更しました"
                    )),
                    Err(e) => self.set_status(format!("refresh: {e}")),
                }
            }
            Err(e) => self.set_status(format!("rename: {e}")),
        }
    }

    fn make_dir(&mut self, name: &str) {
        let parent = self.active_pane().cwd().to_path_buf();
        // The folders on the way that do not exist yet: those are made.
        let mut created = Vec::new();
        let mut at = parent.clone();
        for c in Path::new(name).components() {
            at.push(c);
            if fs::symlink_metadata(&at).is_err() {
                created.push(at.clone());
            }
        }
        match ops::make_dir(&parent, name) {
            Ok(made) => {
                self.last_op = Some(Record::MakeDir { created });
                let select = made.file_name().map(|n| n.to_string_lossy().into_owned());
                let r = self.active_pane_mut().reload(select.as_deref());
                let other = self.refresh_other();
                match r.and(other) {
                    Ok(()) => self.info(tr!(self.lang, "Created {name}", "{name} を作成しました")),
                    Err(e) => self.set_status(format!("refresh: {e}")),
                }
            }
            Err(e) => self.set_status(format!("make_dir: {e}")),
        }
    }

    /// Remember what a finished job did, for undo.
    fn record_job(&mut self, job: &Job, summary: Summary) {
        if job.undo {
            // Undone: there is nothing left to undo (no redo).
            self.last_op = None;
            return;
        }
        if job.sync {
            return;
        }
        let Summary {
            made,
            replaced,
            trashed,
            done,
            ..
        } = summary;
        let record = match job.kind {
            JobKind::Delete if done > 0 => Record::Irreversible(Irreversible::DeletedPermanently),
            JobKind::Trash if !trashed.is_empty() && !undo::CAN_RESTORE => {
                Record::Irreversible(Irreversible::TrashUnsupported)
            }
            JobKind::Trash if !trashed.is_empty() => Record::Trash { items: trashed },
            JobKind::Copy | JobKind::Move if made.is_empty() && replaced > 0 => {
                Record::Irreversible(Irreversible::AllReplaced)
            }
            JobKind::Copy | JobKind::Move if !made.is_empty() => {
                let dest_dir = job.dest_dir.clone().unwrap_or_default();
                if job.kind == JobKind::Copy {
                    Record::Copy {
                        dest_dir,
                        items: made,
                        replaced,
                    }
                } else {
                    let src_dir = made[0].src.parent().unwrap_or(Path::new("")).to_path_buf();
                    Record::Move {
                        src_dir,
                        dest_dir,
                        items: made,
                        replaced,
                    }
                }
            }
            // Nothing was changed: the operation before stays the last one.
            _ => return,
        };
        self.last_op = Some(record);
    }

    /// Show what undoing the last operation would do, and ask.
    fn ask_undo(&mut self) {
        let lang = self.lang;
        let Some(record) = &self.last_op else {
            self.set_status(lang.pick(
                "undo: there is no operation to undo",
                "元に戻す: 元に戻せる操作はありません",
            ));
            return;
        };
        let list = |paths: &mut dyn Iterator<Item = &Path>, n: usize| {
            let mut lines: Vec<String> = paths.take(LIST_MAX).map(entry_label).collect();
            if n > LIST_MAX {
                let more = n - LIST_MAX;
                lines.push(tr!(lang, "... and {more} more", "ほか {more} 個"));
            }
            lines
        };
        let replaced_note = |k: usize| {
            tr!(
                lang,
                "{k} item(s) replaced one that was there: those stay as they are (what they replaced is gone).",
                "{k} 個は既存の項目を上書きしたので、そのままにします（上書きされた元の中身は戻せません）。"
            )
        };
        let (title, lines) = match record {
            Record::Irreversible(k) => {
                let msg = k.message(lang);
                self.set_status(msg);
                return;
            }
            Record::Copy {
                dest_dir,
                items: made,
                replaced,
            } => {
                let n = items(made.len(), lang);
                let mut lines = vec![tr!(
                    lang,
                    "Moves the {n} copied to {} to the trash:",
                    "{} にコピーした {n}をごみ箱へ移動します:",
                    dest_dir.display()
                )];
                lines.extend(list(&mut made.iter().map(|m| m.dst.as_path()), made.len()));
                lines.push(String::new());
                lines.push(
                    lang.pick(
                        "Copies changed since are kept.",
                        "その後変更されたコピーは残します。",
                    )
                    .into(),
                );
                if *replaced > 0 {
                    lines.push(replaced_note(*replaced));
                }
                (
                    lang.pick("Undo the copy?", "コピーを取り消しますか？"),
                    lines,
                )
            }
            Record::Move {
                src_dir,
                dest_dir,
                items: made,
                replaced,
            } => {
                let n = items(made.len(), lang);
                let mut lines = vec![tr!(
                    lang,
                    "Moves {n} from {} back to {}:",
                    "{n}を {} から {} へ戻します:",
                    dest_dir.display(),
                    src_dir.display()
                )];
                lines.extend(list(&mut made.iter().map(|m| m.dst.as_path()), made.len()));
                lines.push(String::new());
                lines.push(
                    lang.pick(
                        "Nothing is overwritten: an item whose name is taken there stays where it is.",
                        "上書きはしません。戻し先に同じ名前があるものは、そのままにします。",
                    )
                    .into(),
                );
                if *replaced > 0 {
                    lines.push(replaced_note(*replaced));
                }
                (lang.pick("Undo the move?", "移動を取り消しますか？"), lines)
            }
            Record::Trash { items: trashed } => {
                let n = items(trashed.len(), lang);
                let mut lines = vec![tr!(
                    lang,
                    "Puts {n} back where they were:",
                    "{n}を元の場所へ戻します:"
                )];
                lines.extend(list(
                    &mut trashed.iter().map(|t| t.path.as_path()),
                    trashed.len(),
                ));
                lines.push(String::new());
                lines.push(
                    lang.pick(
                        "Nothing is overwritten: an item whose name is taken now stays in the trash.",
                        "上書きはしません。同じ名前が今あるものは、ごみ箱に残します。",
                    )
                    .into(),
                );
                (
                    lang.pick("Restore from the trash?", "ごみ箱から元に戻しますか？"),
                    lines,
                )
            }
            Record::Rename { path, old } => {
                let now = file_name(path);
                let before = crate::sanitize::file_name(Path::new(old));
                (
                    lang.pick("Undo the rename?", "名前の変更を取り消しますか？"),
                    vec![tr!(lang, "{now} → {before}", "{now} → {before}")],
                )
            }
            Record::MakeDir { created } => {
                let mut lines = vec![lang
                    .pick(
                        "Removes the folder(s) made, if they are still empty:",
                        "作成したフォルダを、空のままなら削除します:",
                    )
                    .to_string()];
                lines.extend(list(
                    &mut created.iter().map(PathBuf::as_path),
                    created.len(),
                ));
                (
                    lang.pick(
                        "Undo making the folder?",
                        "フォルダの作成を取り消しますか？",
                    ),
                    lines,
                )
            }
        };
        self.dialog = Some(Dialog::confirm(title, lines, false));
        self.pending = Some(Pending::Undo);
    }

    /// Undo the last operation (the user agreed).
    fn undo(&mut self) {
        let Some(record) = self.last_op.take() else {
            return;
        };
        let lang = self.lang;
        match record {
            Record::Irreversible(_) => {}
            Record::Copy { items: made, .. } => {
                let (paths, fps) = made.into_iter().map(|m| (m.dst, m.fingerprint)).unzip();
                self.job = Some(Job::start_undo(
                    JobKind::Trash,
                    paths,
                    None,
                    UndoCheck::Copies(fps),
                ));
                self.tick();
            }
            Record::Move {
                src_dir,
                items: made,
                ..
            } => {
                let paths = made.into_iter().map(|m| m.dst).collect();
                self.job = Some(Job::start_undo(
                    JobKind::Move,
                    paths,
                    Some(src_dir),
                    UndoCheck::MoveBack,
                ));
                self.tick();
            }
            Record::Trash { items: trashed } => {
                let r = undo::restore(&trashed);
                let (msg, failed) = r.message(lang);
                self.after_undo(msg, failed);
            }
            Record::Rename { path, old } => match undo::undo_rename(&path, &old) {
                Ok(back) => {
                    let name = file_name(&back);
                    let r = self.refresh_all();
                    let _ = self.go_to_path(&back);
                    self.after_undo(
                        tr!(
                            lang,
                            "Undo: renamed back to {name}",
                            "元に戻す: 名前を {name} に戻しました"
                        ),
                        r.is_err(),
                    );
                }
                Err(e) => self.set_status(tr!(lang, "undo: {e}", "元に戻す: {e}")),
            },
            Record::MakeDir { created } => {
                let (n, err) = undo::undo_make_dir(&created);
                let mut msg = tr!(
                    lang,
                    "Undo: removed {n} folder(s)",
                    "元に戻す: フォルダ {n} 個を削除しました"
                );
                if let Some(e) = &err {
                    let first = created
                        .iter()
                        .rev()
                        .nth(n)
                        .map(|p| file_name(p))
                        .unwrap_or_default();
                    msg.push_str(&tr!(
                        lang,
                        "; kept {first}: {e}",
                        "。{first} は残しました: {e}"
                    ));
                }
                self.after_undo(msg, err.is_some());
            }
        }
    }

    fn after_undo(&mut self, msg: String, failed: bool) {
        let refresh = self.refresh_all();
        if failed {
            self.set_status(msg);
        } else if let Err(e) = refresh {
            self.set_status(format!("refresh: {e}"));
        } else {
            self.info(msg);
        }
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

/// "copy: nothing selected".
/// Entries looked at when counting links for the delete dialog, so the
/// dialog opens quickly even for a huge tree.
const LINK_SCAN_MAX: usize = 20_000;

/// The delete dialog's note on links among (or inside) `paths`, if any.
fn links_note(paths: &[PathBuf], lang: Lang) -> Option<String> {
    let (n, complete) = ops::count_links(paths, LINK_SCAN_MAX);
    if n == 0 {
        return None;
    }
    let n = if complete {
        n.to_string()
    } else {
        format!("{n}+")
    };
    Some(tr!(
        lang,
        "Includes {n} link(s). Only the links are removed; the files and folders they point to are kept.",
        "リンクを {n} 個含みます。消えるのはリンク自体だけで、リンク先の実体は消しません。"
    ))
}

fn nothing_selected(what: &str, lang: Lang) -> String {
    tr!(
        lang,
        "{what}: nothing selected",
        "{what}: 対象が選ばれていません"
    )
}

fn describe(p: &Path, lang: Lang) -> String {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => lang.pick("directory", "フォルダ").into(),
        Ok(m) if m.file_type().is_symlink() => {
            lang.pick("symbolic link", "シンボリックリンク").into()
        }
        Ok(m) => tr!(lang, "{} bytes", "{} バイト", m.len()),
        Err(e) => e.to_string(),
    }
}

fn conflict_dialog(src: &Path, dst: &Path, dest_dir: &Path, lang: Lang) -> Dialog {
    let mtime = |p: &Path| fs::symlink_metadata(p).and_then(|m| m.modified()).ok();
    let age = match (mtime(src), mtime(dst)) {
        (Some(s), Some(d)) if s > d => lang.pick(" (newer)", "（新しい）"),
        (Some(s), Some(d)) if s < d => lang.pick(" (older)", "（古い）"),
        (Some(_), Some(_)) => lang.pick(" (same time)", "（同じ日時）"),
        _ => "",
    };
    // The destination as it is, not what a link there points to: the copy
    // never writes through a link (see `ops::copy_with`).
    let src_dir = fs::metadata(src).is_ok_and(|m| m.is_dir());
    let dst_meta = fs::symlink_metadata(dst).ok();
    let dst_link = dst_meta
        .as_ref()
        .is_some_and(|m| m.file_type().is_symlink());
    let both_dirs = src_dir && dst_meta.as_ref().is_some_and(|m| m.is_dir());
    let label = entry_label(src);
    let (src_desc, dst_desc) = (describe(src, lang), describe(dst, lang));
    let mut lines = vec![
        tr!(
            lang,
            "{label} already exists in",
            "{label} は次の場所に既にあります"
        ),
        format!("{}", dest_dir.display()),
        String::new(),
        tr!(
            lang,
            "Source:      {src_desc}{age}",
            "転送元: {src_desc}{age}"
        ),
        tr!(lang, "Destination: {dst_desc}", "転送先: {dst_desc}"),
    ];
    if both_dirs {
        lines.push(
            lang.pick(
                "Overwriting merges the directories.",
                "上書きするとフォルダの中身が統合されます。",
            )
            .into(),
        );
    } else if dst_link && src_dir {
        lines.push(
            lang.pick(
                "A folder cannot replace a link: overwriting fails for this item.",
                "リンクをフォルダで置き換えることはできません。上書きを選ぶとこの項目は失敗します。",
            )
            .into(),
        );
    } else if dst_link {
        lines.push(
            lang.pick(
                "Overwriting replaces the link itself; what it points to is not changed.",
                "上書きするとリンクそのものを置き換えます。リンク先は変わりません。",
            )
            .into(),
        );
    }
    Dialog::conflict(lang.pick("Destination exists", "同じ名前があります"), lines)
}

/// The background checks `policy` asks for.
fn checks(policy: &OpenPolicy, ai_files: bool) -> Checks {
    Checks {
        content: policy.check_content,
        autorun: policy.autorun,
        ai_files,
    }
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
        f.wait_for_job();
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
    fn messages_in_japanese() {
        let (_a, _b, mut f) = setup();
        f.set_lang(Lang::Ja);
        f.apply(Action::MarkAll, 10);
        f.apply(Action::Delete, 10);
        let d = f.dialog().unwrap();
        assert_eq!(d.title, "3 個をごみ箱へ移動しますか？");
        assert_eq!(d.options()[0].label(f.lang()), "はい");
        f.choose(Choice::No);
        f.apply(Action::Copy, 10);
        f.wait_for_job();
        let msg = f.status().unwrap();
        assert!(
            msg.starts_with("3 個を ") && msg.ends_with(" へコピーしました"),
            "{msg}"
        );
        f.apply(Action::SearchNext, 10);
        assert!(f.status().unwrap().starts_with("まだ検索していません"));
    }

    #[test]
    fn move_takes_cursor_item_when_nothing_marked() {
        let (a, b, mut f) = setup();
        select(&mut f, "two.txt");
        f.apply(Action::Move, 10);
        f.wait_for_job();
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
        f.wait_for_job();
        // "dir" goes through, then one.txt conflicts.
        let d = f.dialog().expect("conflict dialog");
        assert_eq!(d.kind, crate::dialog::DialogKind::Conflict);
        assert!(d.lines[0].starts_with("one.txt"));
        // Movement keys are ignored while a dialog is open.
        f.apply(Action::Quit, 10);
        assert!(f.dialog().is_some());
        f.choose(Choice::No); // skip one.txt
        f.wait_for_job();
        assert!(f.dialog().is_some(), "two.txt conflicts next");
        f.choose(Choice::Yes); // overwrite two.txt
        f.wait_for_job();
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
        f.wait_for_job();
        f.choose(Choice::YesToAll);
        f.wait_for_job();
        assert!(f.dialog().is_none());
        assert_eq!(fs::read_to_string(b.path().join("one.txt")).unwrap(), "1");
        assert_eq!(fs::read_to_string(b.path().join("two.txt")).unwrap(), "2");

        fs::write(b.path().join("one.txt"), "old1").unwrap();
        f.apply(Action::MarkAll, 10);
        f.apply(Action::Move, 10);
        f.wait_for_job();
        f.choose(Choice::Cancel);
        f.wait_for_job();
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
        f.wait_for_job();
        assert!(f.status_is_error());
        assert!(f.dialog().is_none());
    }

    #[cfg(unix)]
    #[test]
    fn delete_dialog_mentions_links() {
        let (a, b, mut f) = setup();
        select(&mut f, "dir");
        f.apply(Action::DeletePermanently, 10);
        assert!(!f.dialog().unwrap().lines.iter().any(|l| l.contains("link")));
        f.choose(Choice::No);
        std::os::unix::fs::symlink(b.path(), a.path().join("dir/out")).unwrap();
        f.apply(Action::DeletePermanently, 10);
        let lines = &f.dialog().unwrap().lines;
        assert!(
            lines.iter().any(|l| l.contains("Includes 1 link")),
            "{lines:?}"
        );
        f.choose(Choice::Yes);
        f.wait_for_job();
        assert!(!a.path().join("dir").exists());
        assert!(b.path().exists(), "link target kept");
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
        f.wait_for_job();
        assert!(a.path().join("one.txt").exists());

        f.apply(Action::DeletePermanently, 10);
        f.choose(Choice::Yes);
        f.wait_for_job();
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
        f.wait_for_job();
        f.set_delete_to_trash(false);
        f.apply(Action::Delete, 10);
        assert!(f.dialog().unwrap().title.contains("permanently"));
    }

    fn marked_names(f: &Filer, side: Side) -> Vec<String> {
        let p = f.pane(side);
        p.entries()
            .iter()
            .filter(|e| p.is_marked(e))
            .map(|e| e.name.clone())
            .collect()
    }

    #[test]
    fn compare_marks_what_to_copy_and_copy_syncs() {
        let (a, b, mut f) = setup();
        fs::write(b.path().join("two.txt"), "2").unwrap();
        fs::write(b.path().join("only-b.txt"), "b").unwrap();
        // one.txt: newer on the left.
        fs::write(b.path().join("one.txt"), "old").unwrap();
        let old = fs::File::options()
            .write(true)
            .open(b.path().join("one.txt"))
            .unwrap();
        old.set_modified(std::time::SystemTime::now() - Duration::from_secs(3600))
            .unwrap();
        drop(old);
        f.apply(Action::Refresh, 10);
        select(&mut f, "one.txt");
        f.apply(Action::ToggleMark, 10); // a mark made before is replaced
        f.apply(Action::Compare, 10);
        let d = f.dialog().unwrap();
        assert_eq!(d.default_choice(), Choice::Pick('t'));
        f.choose(Choice::Pick('t'));
        assert_eq!(marked_names(&f, Side::Left), ["dir", "one.txt"]);
        assert_eq!(marked_names(&f, Side::Right), ["only-b.txt"]);
        let one = f
            .pane(Side::Left)
            .entries()
            .iter()
            .find(|e| e.name == "one.txt")
            .cloned();
        assert_eq!(f.diff(Side::Left, &one.unwrap()), Some(Diff::Newer));
        let status = f.status().unwrap().to_string();
        assert!(status.contains("left only 1"), "{status}");
        assert!(status.contains("newer on left 1"), "{status}");

        // Swapping keeps the result with its pane.
        f.apply(Action::SwapPanes, 10);
        assert_eq!(f.comparison().unwrap().stats().only, [1, 1]);
        assert_eq!(f.comparison().unwrap().dirs()[1], f.pane(Side::Right).cwd());
        f.apply(Action::SwapPanes, 10);

        // Copy brings the right side up to date; the listings are read
        // again, so the old result goes away.
        f.apply(Action::Copy, 10);
        f.wait_for_job();
        if f.dialog().is_some() {
            f.choose(Choice::YesToAll);
            f.wait_for_job();
        }
        f.tick();
        assert!(f.comparison().is_none());
        assert_eq!(fs::read_to_string(b.path().join("one.txt")).unwrap(), "1");
        f.apply(Action::Compare, 10);
        f.choose(Choice::Pick('c'));
        f.wait_for_compare();
        assert_eq!(marked_names(&f, Side::Left), Vec::<String>::new());
        assert_eq!(marked_names(&f, Side::Right), ["only-b.txt"]);
        drop(a);
    }

    fn sync_rows(f: &Filer) -> Vec<(String, &'static str, bool)> {
        let s = f.folder_sync().unwrap();
        s.shown()
            .map(|i| (i.rel.clone(), i.symbol(s.from()), i.selected))
            .collect()
    }

    fn set_time(path: &Path, ago: u64) {
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(std::time::SystemTime::now() - Duration::from_secs(ago))
            .unwrap();
    }

    #[test]
    fn folder_sync_lists_sub_folders_and_copies_the_selection() {
        let (a, b, mut f) = setup();
        let (l, r) = (a.path(), b.path());
        fs::create_dir_all(r.join("dir")).unwrap();
        fs::write(r.join("dir/in.txt"), "old in").unwrap();
        set_time(&r.join("dir/in.txt"), 3600);
        fs::create_dir_all(l.join("dir/deep")).unwrap();
        fs::write(l.join("dir/deep/new.txt"), "new").unwrap();
        fs::write(r.join("two.txt"), "right is newer").unwrap();
        set_time(&l.join("two.txt"), 3600);
        fs::write(r.join("only-right.txt"), "r").unwrap();
        f.apply(Action::Refresh, 10);

        f.apply(Action::Compare, 10);
        assert_eq!(
            f.dialog().unwrap().choice_for_key('T'),
            Some(Choice::Pick('T'))
        );
        f.choose(Choice::Pick('T'));
        // The list takes the keys now.
        f.apply(Action::Quit, 10);
        f.wait_for_folder_sync();
        assert_eq!(
            sync_rows(&f),
            vec![
                ("one.txt".into(), "+", true),
                ("only-right.txt".into(), "-", false),
                ("two.txt".into(), "<", false),
                ("dir/in.txt".into(), ">", true),
                ("dir/deep/new.txt".into(), "+", true),
            ]
        );

        // Enter goes to the file and closes the list; the menu shows it
        // again.
        f.folder_sync_mut().unwrap().cursor_bottom();
        f.sync_command(SyncCommand::Open);
        assert!(f.folder_sync().is_none());
        // Compare the end only: the pane may show the canonical path
        // (/private/var on macOS for /var).
        assert!(f.active_pane().cwd().ends_with("dir/deep"));
        assert_eq!(f.active_pane().current().unwrap().name, "new.txt");
        f.apply(Action::Compare, 10);
        f.choose(Choice::Pick('r'));
        assert!(f.folder_sync().is_some());

        // Copy asks first; Esc goes back to the list.
        f.sync_command(SyncCommand::Copy);
        let d = f.dialog().unwrap();
        assert!(d.title.contains("3 files"), "{}", d.title);
        assert!(
            d.lines.iter().any(|l| l.contains("1 of them replace")),
            "{:?}",
            d.lines
        );
        f.choose(Choice::Cancel);
        assert!(f.folder_sync().is_some());
        f.sync_command(SyncCommand::Copy);
        f.choose(Choice::Yes);
        f.wait_for_job();
        assert!(f.dialog().is_none(), "{:?}", f.dialog());
        assert_eq!(fs::read_to_string(r.join("dir/in.txt")).unwrap(), "in");
        assert_eq!(
            fs::read_to_string(r.join("dir/deep/new.txt")).unwrap(),
            "new"
        );
        assert_eq!(fs::read_to_string(r.join("one.txt")).unwrap(), "1");
        // Newer on the right: left alone; nothing deleted.
        assert_eq!(
            fs::read_to_string(r.join("two.txt")).unwrap(),
            "right is newer"
        );
        assert!(r.join("only-right.txt").exists());
        assert!(f.folder_sync().is_none());

        // Compared again, only what was left out is listed.
        f.pane_mut(Side::Left).chdir(l, None).unwrap();
        f.apply(Action::Compare, 10);
        f.choose(Choice::Pick('T'));
        f.wait_for_folder_sync();
        assert_eq!(
            sync_rows(&f),
            vec![
                ("only-right.txt".into(), "-", false),
                ("two.txt".into(), "<", false),
            ]
        );
        f.sync_command(SyncCommand::Close);
        assert!(f.folder_sync().is_none());
    }

    #[test]
    fn folder_sync_asks_when_the_destination_changed() {
        let (a, b, mut f) = setup();
        let (l, r) = (a.path(), b.path());
        fs::write(r.join("one.txt"), "old").unwrap();
        set_time(&r.join("one.txt"), 3600);
        f.apply(Action::Refresh, 10);
        f.start_folder_sync(CompareMode::Time);
        f.wait_for_folder_sync();
        // The left pane is active, so the left is the source.
        assert_eq!(f.folder_sync().unwrap().from(), 0);
        // Someone changes the destination after the comparison.
        fs::write(r.join("one.txt"), "edited later").unwrap();
        set_time(&l.join("one.txt"), 7200);
        f.sync_command(SyncCommand::Copy);
        f.choose(Choice::Yes);
        f.wait_for_job();
        // Asked about one.txt, which is newer now.
        assert!(f.dialog().is_some());
        f.choose(Choice::No);
        f.wait_for_job();
        assert_eq!(
            fs::read_to_string(r.join("one.txt")).unwrap(),
            "edited later"
        );
        assert_eq!(fs::read_to_string(r.join("dir/in.txt")).unwrap(), "in");
    }

    #[cfg(unix)]
    #[test]
    fn folder_sync_never_writes_through_a_link() {
        let (a, b, mut f) = setup();
        let r = b.path();
        let outside = tempfile::tempdir().unwrap();
        f.start_folder_sync(CompareMode::Time);
        f.wait_for_folder_sync();
        // After the comparison, "dir" on the right appears as a link to
        // somewhere else.
        std::os::unix::fs::symlink(outside.path(), r.join("dir")).unwrap();
        f.sync_command(SyncCommand::Copy);
        f.choose(Choice::Yes);
        f.wait_for_job();
        assert!(!outside.path().join("in.txt").exists());
        assert!(f.status_is_error(), "{:?}", f.status());
        drop(a);
    }

    #[test]
    fn compare_contents_marks_both_sides_and_esc_stops() {
        let (a, b, mut f) = setup();
        fs::write(a.path().join("one.txt"), "x").unwrap();
        fs::write(b.path().join("one.txt"), "y").unwrap();
        fs::write(b.path().join("two.txt"), "2").unwrap();
        fs::create_dir(b.path().join("dir")).unwrap();
        f.apply(Action::Refresh, 10);
        f.apply(Action::Compare, 10);
        f.choose(Choice::Pick('c'));
        f.wait_for_compare();
        assert_eq!(marked_names(&f, Side::Left), ["one.txt"]);
        assert_eq!(marked_names(&f, Side::Right), ["one.txt"]);
        assert!(f.status().unwrap().contains("different 1"));
        // Nothing running: Esc does not touch the result.
        f.apply(Action::CancelJob, 10);
        assert!(f.comparison().is_some());
        // Leaving the folder drops the result.
        select(&mut f, "dir");
        f.apply(Action::Enter, 10);
        f.tick();
        assert!(f.comparison().is_none());
    }

    #[test]
    fn compare_same_folder_is_refused() {
        let (_a, _b, mut f) = setup();
        f.apply(Action::SyncOtherPane, 10);
        f.apply(Action::Compare, 10);
        assert!(f.dialog().is_none());
        assert!(f.status().unwrap().contains("same folder"));
    }

    #[test]
    fn compare_menu_cancel_does_nothing() {
        let (_a, _b, mut f) = setup();
        f.apply(Action::Compare, 10);
        f.choose(Choice::Cancel);
        assert!(f.comparison().is_none());
    }

    #[test]
    fn sort_menu_changes_active_pane_only() {
        let (_a, _b, mut f) = setup();
        fs::write(f.active_pane().cwd().join("big.bin"), vec![0u8; 4096]).unwrap();
        f.apply(Action::Refresh, 10);
        select(&mut f, "one.txt");
        f.apply(Action::Sort, 10);
        let d = f.dialog().unwrap();
        assert_eq!(d.default_choice(), Choice::Cancel);
        assert_eq!(d.choice_for_key('s'), Some(Choice::Pick('s')));
        f.choose(Choice::Pick('s'));
        assert!(f.dialog().is_none());
        let order = f.active_pane().sort();
        assert_eq!((order.key, order.descending), (SortKey::Size, true));
        assert_eq!(names(&f, Side::Left)[1], "big.bin");
        // The cursor followed its entry.
        assert_eq!(f.active_pane().current().unwrap().name, "one.txt");
        assert_eq!(f.pane(Side::Right).sort(), SortOrder::default());
        assert!(f.status().unwrap().contains("largest first"));

        // Same key again reverses; r reverses too; d toggles dirs first.
        f.apply(Action::Sort, 10);
        f.choose(Choice::Pick('s'));
        assert!(!f.active_pane().sort().descending);
        f.apply(Action::Sort, 10);
        f.choose(Choice::Pick('r'));
        assert!(f.active_pane().sort().descending);
        f.apply(Action::Sort, 10);
        f.choose(Choice::Pick('d'));
        assert!(!f.active_pane().sort().dirs_first);
        // Esc / Enter close the menu without a change.
        f.apply(Action::Sort, 10);
        f.choose(Choice::Cancel);
        assert!(f.dialog().is_none());
        assert!(!f.active_pane().sort().dirs_first);
    }

    #[test]
    fn names_with_controls_are_shown_safely_but_kept_on_disk() {
        let tmp = tempfile::tempdir().unwrap();
        // Windows forbids control characters in names; a zero-width space
        // and a right-to-left override are allowed everywhere.
        let name = if cfg!(windows) {
            "pay\u{200B}ment\u{202E}txt.exe"
        } else {
            "evil\u{1b}]0;pwned\u{7}\u{1b}[2J.txt"
        };
        std::fs::write(tmp.path().join(name), "x").unwrap();
        let mut f = Filer::new(tmp.path(), tmp.path(), false).unwrap();
        select(&mut f, name);
        let e = f.active_pane().current().unwrap();
        assert_eq!(e.name, name);
        assert!(e.name_is_suspicious());
        let shown = e.display_name();
        assert!(
            !shown.contains(|c: char| c.is_control() || c == '\u{202E}'),
            "{shown}"
        );

        // The rename dialog: a clean title, the real name to edit.
        f.apply(Action::Rename, 10);
        let d = f.dialog().unwrap();
        assert!(d.title.contains(&shown), "{}", d.title);
        assert!(!has_hidden(&d.title));
        assert_eq!(f.dialog_input_mut().unwrap().text(), name);
        // Submitting it unchanged leaves the file alone.
        f.choose(Choice::Yes);
        assert!(tmp.path().join(name).exists());

        // Status messages that quote the name are clean too.
        f.set_status(format!("x: {name}"));
        assert!(!has_hidden(f.status().unwrap()));
    }

    fn has_hidden(s: &str) -> bool {
        crate::sanitize::is_suspicious(s)
    }

    /// A name that is not valid UTF-8 is shown byte by byte, and renaming
    /// it without editing does not replace the bad bytes with U+FFFD.
    #[cfg(unix)]
    #[test]
    fn invalid_utf8_names() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let tmp = tempfile::tempdir().unwrap();
        let raw = OsStr::from_bytes(b"bad\xffname");
        if std::fs::write(tmp.path().join(raw), "x").is_err() {
            return; // a file system that insists on UTF-8 (e.g. on macOS)
        }
        let mut f = Filer::new(tmp.path(), tmp.path(), false).unwrap();
        select(&mut f, "bad\u{FFFD}name");
        let e = f.active_pane().current().unwrap();
        assert_eq!(e.display_name(), "bad<xFF>name");
        assert!(e.name_is_suspicious());
        f.apply(Action::Rename, 10);
        assert!(f.dialog().unwrap().title.contains("bad<xFF>name"));
        f.choose(Choice::Yes);
        assert!(tmp.path().join(raw).exists());
        assert!(!tmp.path().join("bad\u{FFFD}name").exists());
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
        f.wait_for_job();
        assert!(a.path().join("uno.txt").exists());
        assert_eq!(f.active_pane().current().unwrap().name, "uno.txt");

        f.apply(Action::MakeDir, 10);
        for c in "nuevo".chars() {
            f.dialog_input_mut().unwrap().insert(c);
        }
        f.choose(Choice::Yes);
        f.wait_for_job();
        assert!(a.path().join("nuevo").is_dir());
        assert_eq!(f.active_pane().current().unwrap().name, "nuevo");

        f.apply(Action::MakeDir, 10);
        f.dialog_input_mut().unwrap().insert('z');
        f.choose(Choice::Cancel);
        f.wait_for_job();
        assert!(!a.path().join("z").exists());
    }

    fn undo(f: &mut Filer) -> String {
        f.apply(Action::Undo, 10);
        let title = f.dialog().map(|d| d.title.clone()).unwrap_or_default();
        if f.dialog().is_some() {
            f.choose(Choice::Yes);
        }
        f.wait_for_job();
        title
    }

    #[test]
    fn undo_with_nothing_done_says_so() {
        let (_a, _b, mut f) = setup();
        f.apply(Action::Undo, 10);
        assert!(f.dialog().is_none());
        assert!(f.status().unwrap().contains("no operation to undo"));
    }

    #[test]
    fn undo_move_moves_back_without_overwriting() {
        let (a, b, mut f) = setup();
        f.apply(Action::MarkAll, 10);
        f.apply(Action::Move, 10);
        f.wait_for_job();
        assert!(b.path().join("one.txt").exists());
        // Something new took one of the old names meanwhile.
        fs::write(a.path().join("two.txt"), "new").unwrap();

        f.apply(Action::Undo, 10);
        let d = f.dialog().expect("asks first");
        assert_eq!(d.title, "Undo the move?");
        assert!(!d.danger);
        f.choose(Choice::Yes);
        f.wait_for_job();
        assert_eq!(fs::read_to_string(a.path().join("one.txt")).unwrap(), "1");
        assert!(a.path().join("dir/in.txt").exists());
        assert_eq!(fs::read_to_string(a.path().join("two.txt")).unwrap(), "new");
        assert_eq!(fs::read_to_string(b.path().join("two.txt")).unwrap(), "2");
        let msg = f.status().unwrap();
        assert!(
            msg.contains("moved 2 items back") && msg.contains("1 left where"),
            "{msg}"
        );
        // Undone: nothing more to undo.
        f.apply(Action::Undo, 10);
        assert!(f.dialog().is_none());
    }

    #[test]
    fn undo_copy_keeps_copies_changed_since() {
        let (_a, b, mut f) = setup();
        select(&mut f, "one.txt");
        f.apply(Action::Copy, 10);
        f.wait_for_job();
        fs::write(b.path().join("one.txt"), "edited").unwrap();
        assert_eq!(undo(&mut f), "Undo the copy?");
        assert_eq!(
            fs::read_to_string(b.path().join("one.txt")).unwrap(),
            "edited"
        );
        let msg = f.status().unwrap();
        assert!(msg.contains("1 kept because they changed"), "{msg}");
        assert!(f.status_is_error());
    }

    #[test]
    fn copies_that_replaced_files_are_not_undone() {
        let (_a, b, mut f) = setup();
        fs::write(b.path().join("one.txt"), "old").unwrap();
        select(&mut f, "one.txt");
        f.apply(Action::Copy, 10);
        f.wait_for_job();
        f.choose(Choice::Yes);
        f.wait_for_job();
        assert_eq!(fs::read_to_string(b.path().join("one.txt")).unwrap(), "1");
        f.apply(Action::Undo, 10);
        assert!(f.dialog().is_none());
        assert!(f.status().unwrap().contains("replaced an existing one"));
        assert!(b.path().join("one.txt").exists());
    }

    #[test]
    fn undo_rename_and_make_dir() {
        let (a, _b, mut f) = setup();
        f.set_lang(Lang::Ja);
        select(&mut f, "one.txt");
        f.apply(Action::Rename, 10);
        let input = f.dialog_input_mut().unwrap();
        input.clear_to_start();
        input.insert('x');
        f.choose(Choice::Yes);
        assert!(a.path().join("x.txt").exists());
        assert_eq!(undo(&mut f), "名前の変更を取り消しますか？");
        assert!(a.path().join("one.txt").exists());
        assert!(!a.path().join("x.txt").exists());
        assert!(f.status().unwrap().contains("one.txt に戻しました"));

        // A nested new folder under one that was already there.
        f.apply(Action::MakeDir, 10);
        for c in "dir/new/deep".chars() {
            f.dialog_input_mut().unwrap().insert(c);
        }
        f.choose(Choice::Yes);
        assert!(a.path().join("dir/new/deep").is_dir());
        fs::write(a.path().join("dir/new/deep/work.txt"), "w").unwrap();
        undo(&mut f);
        assert!(a.path().join("dir/new/deep/work.txt").exists());
        assert!(f.status_is_error());

        f.apply(Action::MakeDir, 10);
        for c in "empty/inner".chars() {
            f.dialog_input_mut().unwrap().insert(c);
        }
        f.choose(Choice::Yes);
        undo(&mut f);
        assert!(!a.path().join("empty").exists());
        assert!(a.path().join("dir/in.txt").exists());
        assert!(f.status().unwrap().contains("フォルダ 2 個を削除しました"));
    }

    #[test]
    fn permanent_delete_cannot_be_undone() {
        let (_a, _b, mut f) = setup();
        select(&mut f, "one.txt");
        f.apply(Action::DeletePermanently, 10);
        f.choose(Choice::Yes);
        f.wait_for_job();
        f.apply(Action::Undo, 10);
        assert!(f.dialog().is_none());
        assert!(f.status().unwrap().contains("cannot be undone"));
    }

    #[test]
    fn messages_show_names_safely() {
        let (a, _b, mut f) = setup();
        f.set_opener(record_open);
        fs::write(a.path().join("x\u{202E}fdp.exe"), "").unwrap();
        f.apply(Action::Refresh, 10);
        select(&mut f, "x\u{202E}fdp.exe");
        f.apply(Action::Open, 10);
        f.choose(Choice::Yes);
        assert_eq!(opened().len(), 1);
        // The success message names the file with its hidden character
        // spelled out, never the character itself.
        let status = f.status().unwrap();
        assert!(status.contains("x<U+202E>fdp.exe"), "{status}");
        assert!(!status.contains('\u{202E}'), "{status}");
        assert!(!f.status_is_error());
        // Every message is made safe where it is set, whoever built it.
        f.info("a\u{1b}[2Jb\u{202E}c");
        assert_eq!(f.status(), Some("a␛[2Jb<U+202E>c"));
        f.set_status("d\u{9b}31m");
        assert_eq!(f.status(), Some("d<U+009B>31m"));
    }

    #[test]
    fn refused_name_asks_again_with_the_reason() {
        let (a, _b, mut f) = setup();
        // Refused on every OS: going up out of the folder.
        f.apply(Action::MakeDir, 10);
        for c in "../out".chars() {
            f.dialog_input_mut().unwrap().insert(c);
        }
        f.choose(Choice::Yes);
        let d = f.dialog().expect("asked again");
        assert_eq!(d.input().unwrap().text(), "../out");
        assert_eq!(d.lines.len(), 1);
        assert!(d.danger);
        // Fix it and try again.
        let input = f.dialog_input_mut().unwrap();
        input.clear_to_start();
        for c in "ok".chars() {
            input.insert(c);
        }
        f.choose(Choice::Yes);
        assert!(f.dialog().is_none());
        assert!(a.path().join("ok").is_dir());

        // Rename keeps the target after a refused name.
        select(&mut f, "one.txt");
        f.apply(Action::Rename, 10);
        let input = f.dialog_input_mut().unwrap();
        input.clear_to_start();
        for c in "a/b".chars() {
            input.insert(c);
        }
        f.choose(Choice::Yes);
        assert!(f.dialog().unwrap().lines[0].contains('/'));
        let input = f.dialog_input_mut().unwrap();
        input.clear_to_start();
        for c in "dos.txt".chars() {
            input.insert(c);
        }
        f.choose(Choice::Yes);
        assert!(a.path().join("dos.txt").exists());
        assert!(!a.path().join("one.txt").exists());

        // A name that would hide its real extension is refused too, and the
        // reason shows the character as a stand-in.
        select(&mut f, "dos.txt");
        f.apply(Action::Rename, 10);
        let input = f.dialog_input_mut().unwrap();
        input.end();
        input.clear_to_start();
        for c in "x\u{202E}fdp.exe".chars() {
            input.insert(c);
        }
        f.choose(Choice::Yes);
        let d = f.dialog().expect("asked again");
        assert!(d.lines[0].contains("<U+202E>"), "{:?}", d.lines);
        assert!(!a.path().join("x\u{202E}fdp.exe").exists());
        f.choose(Choice::Cancel);

        // Windows-only problems are refused there, allowed elsewhere.
        f.apply(Action::MakeDir, 10);
        for c in "NUL".chars() {
            f.dialog_input_mut().unwrap().insert(c);
        }
        f.choose(Choice::Yes);
        if cfg!(windows) {
            assert!(f.dialog().unwrap().lines[0].contains("NUL"));
            f.choose(Choice::Cancel);
        } else {
            assert!(f.dialog().is_none());
            assert!(a.path().join("NUL").is_dir());
        }
    }

    /// Start a copy that stops at a conflict, then hide the question as if
    /// it had not been shown yet: the job is running and waiting, and the
    /// panes are free to use.
    fn busy_filer() -> (tempfile::TempDir, tempfile::TempDir, Filer) {
        let (a, b, mut f) = setup();
        fs::write(b.path().join("one.txt"), "old").unwrap();
        f.apply(Action::MarkAll, 10);
        f.apply(Action::Copy, 10);
        f.wait_for_job();
        assert!(f.dialog().is_some());
        f.dialog = None;
        f.pending = None;
        (a, b, f)
    }

    #[test]
    fn panes_work_while_a_job_runs() {
        let (_a, _b, mut f) = busy_filer();
        assert!(f.is_busy());
        let p = f.job_progress().unwrap();
        assert_eq!(p.kind, JobKind::Copy);
        assert!(p.waiting);
        assert!(!p.scanning);
        assert_eq!(p.files_total, 3);

        f.apply(Action::CursorDown, 10);
        f.apply(Action::SwitchPane, 10);
        assert_eq!(f.active(), Side::Right);
        f.apply(Action::Delete, 10);
        assert!(f.dialog().is_none(), "file operations wait");
        assert!(f.status().unwrap().contains("busy"));
    }

    #[test]
    fn cancel_running_job() {
        let (_a, b, mut f) = busy_filer();
        f.apply(Action::CancelJob, 10);
        assert!(f.dialog().unwrap().title.starts_with("Stop copying"));
        f.choose(Choice::No);
        assert!(f.is_busy(), "still running");
        f.apply(Action::CancelJob, 10);
        f.choose(Choice::Yes);
        f.wait_for_job();
        assert!(!f.is_busy());
        assert!(f.dialog().is_none());
        assert!(
            f.status().unwrap().starts_with("Cancelled."),
            "{:?}",
            f.status()
        );
        assert_eq!(fs::read_to_string(b.path().join("one.txt")).unwrap(), "old");
        assert!(!b.path().join("two.txt").exists());
    }

    #[test]
    fn quit_while_busy_asks_and_stops_the_job() {
        let (_a, b, mut f) = busy_filer();
        assert_eq!(f.apply(Action::Quit, 10), Outcome::Continue);
        assert!(f.dialog().unwrap().danger);
        assert_eq!(f.choose(Choice::No), Outcome::Continue);
        f.apply(Action::Quit, 10);
        assert_eq!(f.choose(Choice::Yes), Outcome::Quit);
        assert!(!f.is_busy());
        assert!(!b.path().join("two.txt").exists());
    }

    #[test]
    fn cancel_in_conflict_dialog_stops_the_job() {
        let (_a, b, mut f) = setup();
        fs::write(b.path().join("one.txt"), "old").unwrap();
        f.apply(Action::MarkAll, 10);
        f.apply(Action::Copy, 10);
        f.wait_for_job();
        f.choose(Choice::Cancel);
        f.wait_for_job();
        assert!(!f.is_busy());
        let status = f.status().unwrap();
        assert!(status.starts_with("Cancelled. Copied 1 item"), "{status}");
        assert!(status.contains("2 skipped"), "{status}");
    }

    thread_local! {
        static OPENED: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
    }

    fn record_open(p: &Path) -> io::Result<()> {
        OPENED.with(|o| o.borrow_mut().push(p.to_path_buf()));
        Ok(())
    }

    fn opened() -> Vec<String> {
        OPENED.with(|o| o.borrow_mut().drain(..).map(|p| file_name(&p)).collect())
    }

    #[test]
    fn open_enters_dirs_and_opens_documents() {
        let (_a, _b, mut f) = setup();
        f.set_opener(record_open);
        select(&mut f, "one.txt");
        f.apply(Action::Open, 10);
        assert_eq!(opened(), ["one.txt"]);
        assert!(!f.status_is_error());
        assert_eq!(f.status(), Some("Opened one.txt"));
        // Enter (dir only) never opens a file.
        f.apply(Action::Enter, 10);
        assert!(opened().is_empty());
        select(&mut f, "dir");
        f.apply(Action::Open, 10);
        // Compare names only: Windows may expand the temp dir's 8.3 short name.
        assert!(f.active_pane().cwd().ends_with("dir"));
        assert!(opened().is_empty());
    }

    #[test]
    fn open_asks_before_running_programs() {
        let (a, _b, mut f) = setup();
        f.set_opener(record_open);
        fs::write(a.path().join("invoice.pdf.exe"), "MZ").unwrap();
        f.apply(Action::Refresh, 10);
        select(&mut f, "invoice.pdf.exe");
        f.apply(Action::Open, 10);
        let d = f.dialog().expect("asks first");
        assert!(d.lines.iter().any(|l| l.contains("double extension")));
        assert_eq!(d.default_choice(), Choice::No);
        f.choose(d.default_choice());
        assert!(opened().is_empty());
        f.apply(Action::Open, 10);
        f.choose(Choice::Yes);
        assert_eq!(opened(), ["invoice.pdf.exe"]);
        // With an empty list it opens right away.
        f.set_open_policy(OpenPolicy::default().with_extensions::<&str>(&[]));
        f.apply(Action::Open, 10);
        assert!(f.dialog().is_none());
        assert_eq!(opened(), ["invoice.pdf.exe"]);
    }

    fn settle(f: &mut Filer) {
        f.active_pane_mut().scroll_into_view(10);
        f.tick();
        while f.is_checking_content() {
            std::thread::sleep(Duration::from_millis(5));
            f.tick();
        }
    }

    #[test]
    fn autorun_files_are_pointed_out() {
        let (a, _b, mut f) = setup();
        f.set_opener(record_open);
        fs::create_dir(a.path().join(".vscode")).unwrap();
        let tasks = a.path().join(".vscode").join("tasks.json");
        fs::write(
            &tasks,
            r#"{"tasks":[{"runOptions":{"runOn":"folderOpen"}}]}"#,
        )
        .unwrap();
        fs::write(a.path().join("Show.scf"), "[Shell]\nCommand=2\n").unwrap();
        f.apply(Action::Refresh, 10);
        settle(&mut f);
        let entry = |f: &Filer, n: &str| {
            f.active_pane()
                .entries()
                .iter()
                .find(|e| e.name == n)
                .unwrap()
                .clone()
        };

        // Hidden: named at the bottom of the pane.
        let hidden = f.hidden_autorun(Side::Left);
        assert_eq!(hidden.len(), 1, "{hidden:?}");
        assert_eq!(hidden[0].0, ".vscode");
        assert!(f.hidden_autorun(Side::Right).is_empty());

        // Visible: marked, with the reason for the status bar.
        let scf = entry(&f, "Show.scf");
        assert!(f.autorun_warning(&scf).is_some());
        assert!(f.entry_warning(&scf).unwrap().contains(".scf"));
        assert!(f.entry_warning(&entry(&f, "one.txt")).is_none());

        // Shown hidden files: the folder is marked itself.
        f.apply(Action::ToggleHidden, 10);
        settle(&mut f);
        assert!(f.hidden_autorun(Side::Left).is_empty());
        let vscode = entry(&f, ".vscode");
        let reason = f.entry_warning(&vscode).unwrap();
        assert!(reason.contains("folderOpen"), "{reason}");

        // A changed task file is seen after a refresh.
        fs::write(&tasks, r#"{"tasks":[]}"#).unwrap();
        f.apply(Action::Refresh, 10);
        settle(&mut f);
        assert!(f.autorun_warning(&entry(&f, ".vscode")).is_none());

        // Opening an Explorer command file asks, with the reason.
        select(&mut f, "Show.scf");
        f.apply(Action::Open, 10);
        let d = f.dialog().expect("asks first");
        assert!(
            d.lines.iter().any(|l| l.contains("Explorer command file")),
            "{:?}",
            d.lines
        );
        f.choose(Choice::No);
        assert!(opened().is_empty());

        // Turned off: no marks.
        f.set_open_policy(OpenPolicy {
            autorun: crate::autorun::AutoRunPolicy::off(),
            ..OpenPolicy::default()
        });
        settle(&mut f);
        assert!(f.autorun_warning(&entry(&f, "Show.scf")).is_none());
        f.apply(Action::ToggleHidden, 10);
        settle(&mut f);
        assert!(f.hidden_autorun(Side::Left).is_empty());
    }

    #[test]
    fn disguised_programs_are_flagged_on_screen() {
        let (a, _b, mut f) = setup();
        f.set_opener(record_open);
        let mut pe = vec![0u8; 0x100];
        pe[..2].copy_from_slice(b"MZ");
        pe[0x3C] = 0x80;
        pe[0x80..0x84].copy_from_slice(b"PE\0\0");
        fs::write(a.path().join("cat.jpg"), &pe).unwrap();
        f.apply(Action::Refresh, 10);
        let entry = |f: &Filer, n: &str| {
            f.active_pane()
                .entries()
                .iter()
                .find(|e| e.name == n)
                .unwrap()
                .clone()
        };
        // Nothing is read before the rows are on screen.
        f.tick();
        assert!(f.content_warning(&entry(&f, "cat.jpg")).is_none());
        f.active_pane_mut().scroll_into_view(10);
        f.tick();
        while f.is_checking_content() {
            std::thread::sleep(Duration::from_millis(5));
            f.tick();
        }
        let d = f.content_warning(&entry(&f, "cat.jpg")).expect("flagged");
        assert_eq!(d.content, crate::content::Executable::WindowsProgram);
        assert!(f.content_warning(&entry(&f, "one.txt")).is_none());

        // Opening asks, with the reason.
        select(&mut f, "cat.jpg");
        f.apply(Action::Open, 10);
        let d = f.dialog().expect("asks first");
        assert!(
            d.lines.iter().any(|l| l.contains("Windows program")),
            "{:?}",
            d.lines
        );
        f.choose(Choice::No);
        assert!(opened().is_empty());

        // Turned off: no mark, no question.
        f.set_open_policy(OpenPolicy {
            check_content: false,
            ..OpenPolicy::default()
        });
        assert!(f.content_warning(&entry(&f, "cat.jpg")).is_none());
        f.apply(Action::Open, 10);
        assert!(f.dialog().is_none());
        assert_eq!(opened(), ["cat.jpg"]);
    }

    #[test]
    fn open_failure_is_reported() {
        let (_a, _b, mut f) = setup();
        f.set_opener(|_| Err(io::Error::other("no app")));
        select(&mut f, "one.txt");
        f.apply(Action::Open, 10);
        assert!(f.status_is_error());
        assert!(f.status().unwrap().contains("no app"));
    }

    #[test]
    fn edit_returns_the_file() {
        let (_a, _b, mut f) = setup();
        select(&mut f, "two.txt");
        match f.apply(Action::Edit, 10) {
            Outcome::Edit(p) => assert_eq!(p, f.active_pane().cwd().join("two.txt")),
            other => panic!("{other:?}"),
        }
        select(&mut f, "dir");
        assert_eq!(f.apply(Action::Edit, 10), Outcome::Continue);
        assert!(f.status().unwrap().contains("is a directory"));
        f.active_pane_mut().cursor_top(); // ".."
        assert_eq!(f.apply(Action::Edit, 10), Outcome::Continue);
    }

    fn cur(f: &Filer) -> String {
        f.active_pane().current().unwrap().name.clone()
    }

    fn type_text(f: &mut Filer, s: &str) {
        for c in s.chars() {
            f.edit_prompt(|i| i.insert(c));
        }
    }

    /// [.., dir, alpha.txt, alpha2.md, beta.md, 報告書.txt]
    fn search_setup() -> (tempfile::TempDir, Filer) {
        let a = tempfile::tempdir().unwrap();
        fs::create_dir(a.path().join("dir")).unwrap();
        for n in ["alpha.txt", "beta.md", "報告書.txt", "alpha2.md"] {
            fs::write(a.path().join(n), "").unwrap();
        }
        let f = Filer::new(a.path(), a.path(), false).unwrap();
        (a, f)
    }

    #[test]
    fn incremental_search_jumps_and_cycles() {
        let (_a, mut f) = search_setup();
        f.apply(Action::Search, 10);
        assert!(f.prompt().is_some());
        // Other actions wait while typing.
        f.apply(Action::CursorBottom, 10);
        assert_eq!(cur(&f), "..");
        type_text(&mut f, "al");
        assert_eq!(cur(&f), "alpha.txt");
        let p = f.prompt().unwrap();
        assert_eq!((p.match_count(), p.match_position()), (2, 1));
        f.prompt_next(true);
        assert_eq!(cur(&f), "alpha2.md");
        f.prompt_next(true); // wraps
        assert_eq!(cur(&f), "alpha.txt");
        f.prompt_next(false);
        assert_eq!(cur(&f), "alpha2.md");
        // Typing more searches on from the current match.
        type_text(&mut f, "pha2");
        assert_eq!(cur(&f), "alpha2.md");
        f.edit_prompt(|i| i.clear_to_start());
        type_text(&mut f, "報告");
        assert_eq!(cur(&f), "報告書.txt");
        f.prompt_accept();
        assert!(f.prompt().is_none());
        assert_eq!(cur(&f), "報告書.txt");

        // n / N repeat the last search.
        f.apply(Action::CursorTop, 10);
        f.apply(Action::SearchNext, 10);
        assert_eq!(cur(&f), "報告書.txt");
        f.apply(Action::SearchPrev, 10);
        assert_eq!(cur(&f), "報告書.txt");
        assert!(!f.status_is_error());
    }

    #[test]
    fn search_cancel_returns_and_no_match_reports() {
        let (_a, mut f) = search_setup();
        f.apply(Action::CursorDown, 10); // dir
        f.apply(Action::Search, 10);
        type_text(&mut f, "beta");
        assert_eq!(cur(&f), "beta.md");
        f.prompt_cancel();
        assert_eq!(cur(&f), "dir");

        f.apply(Action::SearchNext, 10);
        assert!(f.status_is_error(), "no search yet");

        f.apply(Action::Search, 10);
        type_text(&mut f, "zzz");
        assert!(f.prompt().unwrap().no_match());
        assert_eq!(cur(&f), "dir");
        f.prompt_accept();
        assert!(f.status().unwrap().contains("Not found"));
    }

    #[test]
    fn filter_live_accept_cancel_and_clear() {
        let (_a, mut f) = search_setup();
        let shown = |f: &Filer| f.active_pane().shown_count();
        f.apply(Action::Filter, 10);
        type_text(&mut f, "*.md");
        assert_eq!(shown(&f), 2);
        assert_eq!(cur(&f), "alpha2.md");
        f.prompt_accept();
        assert_eq!(f.active_pane().filter(), Some("*.md"));
        assert!(f.status().unwrap().contains("2 of 5"));

        // Mark all only marks what is shown.
        f.apply(Action::MarkAll, 10);
        assert_eq!(f.active_pane().targets().len(), 2);
        f.apply(Action::MarkAll, 10);

        // Editing the filter then cancelling restores the previous one.
        f.apply(Action::Filter, 10);
        assert_eq!(f.prompt().unwrap().input().text(), "*.md");
        f.edit_prompt(|i| i.clear_to_start());
        type_text(&mut f, "alpha");
        assert_eq!(shown(&f), 2);
        f.prompt_cancel();
        assert_eq!(f.active_pane().filter(), Some("*.md"));
        assert_eq!(cur(&f), "alpha2.md");

        // The other pane is not affected.
        assert_eq!(f.pane(Side::Right).shown_count(), 5);

        // Esc (cancel_job) with no job running clears the filter.
        f.apply(Action::CancelJob, 10);
        assert_eq!(f.active_pane().filter(), None);
        assert_eq!(shown(&f), 5);
        assert_eq!(cur(&f), "alpha2.md");

        // An empty filter + Enter also shows everything.
        f.apply(Action::Filter, 10);
        type_text(&mut f, "beta");
        f.prompt_accept();
        f.apply(Action::Filter, 10);
        f.edit_prompt(|i| i.clear_to_start());
        f.prompt_accept();
        assert_eq!(f.active_pane().filter(), None);
        assert_eq!(f.status(), Some("Filter cleared"));
    }

    #[test]
    fn filter_survives_operations_but_not_chdir() {
        let (a, mut f) = search_setup();
        f.apply(Action::Filter, 10);
        type_text(&mut f, "alpha");
        f.prompt_accept();
        f.apply(Action::Copy, 10); // alpha.txt to the same dir: conflict
        if f.dialog().is_some() {
            f.choose(Choice::Cancel);
        }
        f.wait_for_job();
        fs::write(a.path().join("alpha3"), "").unwrap();
        f.apply(Action::Refresh, 10);
        assert_eq!(f.active_pane().shown_count(), 3);
        f.apply(Action::Parent, 10);
        assert_eq!(f.active_pane().filter(), None);
    }

    #[test]
    fn mouse_click_selects_marks_and_scrolls() {
        let (_a, _b, mut f) = setup();
        let row_of = |f: &Filer, name: &str| {
            f.active_pane()
                .entries()
                .iter()
                .position(|e| e.name == name)
                .unwrap()
        };
        let one = row_of(&f, "one.txt");
        // A click on the other pane's border only activates it.
        assert!(!f.click(Side::Right, None));
        assert_eq!(f.active(), Side::Right);
        // Below the last entry: active, cursor unchanged.
        assert!(!f.click(Side::Left, Some(99)));
        assert_eq!(f.active(), Side::Left);
        assert!(f.click(Side::Left, Some(one)));
        assert_eq!(f.active_pane().current().unwrap().name, "one.txt");

        assert!(f.click_mark(Side::Left, Some(one)));
        assert_eq!(f.active_pane().current().unwrap().name, "one.txt");
        assert_eq!(f.active_pane().marked_count(), 1);
        f.click_mark(Side::Left, Some(one));
        assert_eq!(f.active_pane().marked_count(), 0);

        // The wheel moves the cursor of the pane under the pointer only.
        f.scroll(Side::Left, 1);
        assert_eq!(f.active_pane().current().unwrap().name, "two.txt");
        f.scroll(Side::Left, -99);
        assert_eq!(f.active_pane().cursor(), 0);
        f.scroll(Side::Right, 3);
        assert_eq!(f.active(), Side::Left);

        // With a dialog open, clicks do nothing.
        f.apply(Action::MakeDir, 10);
        assert!(!f.click(Side::Right, Some(0)));
        assert_eq!(f.active(), Side::Left);
        f.choose(Choice::Cancel);

        // An open search line is finished first.
        f.apply(Action::Search, 10);
        assert!(f.click(Side::Right, Some(0)));
        assert!(f.prompt().is_none());
        assert_eq!(f.active(), Side::Right);
    }

    #[test]
    fn mouse_open_goes_through_safety_checks() {
        let (a, _b, mut f) = setup();
        f.set_opener(record_open);
        fs::write(a.path().join("setup.exe"), "MZ").unwrap();
        f.apply(Action::Refresh, 10);
        // What a double click does: select, then Open.
        let i = |f: &Filer, n: &str| f.active_pane().entries().iter().position(|e| e.name == n);
        let row = i(&f, "setup.exe");
        f.click(Side::Left, row);
        f.apply(Action::Open, 10);
        assert!(f.dialog().is_some(), "asks before running a program");
        f.choose(Choice::No);
        assert!(opened().is_empty());
        // `..` goes up.
        let dir = i(&f, "dir");
        f.click(Side::Left, dir);
        f.apply(Action::Open, 10);
        assert!(f.active_pane().cwd().ends_with("dir"));
        let up = i(&f, "..");
        f.click(Side::Left, up);
        f.apply(Action::Open, 10);
        assert_eq!(f.active_pane().current().unwrap().name, "dir");
    }

    #[test]
    fn history_actions_per_pane() {
        let (_a, b, mut f) = setup();
        fs::create_dir(b.path().join("other")).unwrap();
        f.apply(Action::Refresh, 10);
        select(&mut f, "dir");
        f.apply(Action::Open, 10);
        // The right pane has its own history.
        f.apply(Action::SwitchPane, 10);
        f.apply(Action::HistoryBack, 10);
        assert_eq!(f.status(), Some("No earlier directory"));
        assert!(!f.status_is_error());
        f.apply(Action::SwitchPane, 10);
        f.apply(Action::HistoryBack, 10);
        assert_eq!(f.active_pane().current().unwrap().name, "dir");
        f.apply(Action::HistoryForward, 10);
        assert!(f.active_pane().cwd().ends_with("dir"));
        f.apply(Action::HistoryForward, 10);
        assert_eq!(f.status(), Some("No later directory"));
    }

    #[test]
    fn sync_from_other_pane_goes_there_and_keeps_history() {
        let (_a, b, mut f) = setup();
        fs::write(b.path().join("x.txt"), "x").unwrap();
        fs::write(b.path().join("y.txt"), "y").unwrap();
        f.apply(Action::Refresh, 10);
        let left = f.pane(Side::Left).cwd().to_path_buf();
        // Put the right pane's cursor on y.txt.
        f.apply(Action::SwitchPane, 10);
        select(&mut f, "y.txt");
        f.apply(Action::SwitchPane, 10);
        f.apply(Action::SyncFromOtherPane, 10);
        let right = f.pane(Side::Right).cwd().to_path_buf();
        assert_eq!(f.active(), Side::Left);
        assert_eq!(f.active_pane().cwd(), right);
        // The cursor lands on the entry the other pane is on.
        assert_eq!(f.active_pane().current().unwrap().name, "y.txt");
        // Once there, doing it again only says so.
        f.apply(Action::SyncFromOtherPane, 10);
        assert_eq!(f.status(), Some("Both panes already show this directory"));
        // Back returns to where the pane was.
        f.apply(Action::HistoryBack, 10);
        assert_eq!(f.active_pane().cwd(), left);
        // The other direction: the right pane follows the left one.
        f.apply(Action::SyncOtherPane, 10);
        assert_eq!(f.pane(Side::Right).cwd(), f.pane(Side::Left).cwd());
        f.apply(Action::SwitchPane, 10);
        f.apply(Action::HistoryBack, 10);
        assert_eq!(f.active_pane().cwd(), right);
    }

    #[test]
    fn sync_records_recent_dirs() {
        let (_a, _b, mut f) = setup();
        let store = tempfile::tempdir().unwrap();
        let (recent, _) = RecentDirs::load(store.path().join("recent.txt"), 10);
        f.set_recent(recent);
        select(&mut f, "dir");
        f.apply(Action::Open, 10);
        let sub = f.active_pane().cwd().to_path_buf();
        f.apply(Action::SwitchPane, 10);
        f.apply(Action::SyncFromOtherPane, 10);
        assert_eq!(f.recent().dirs()[0], sub);
    }

    #[test]
    fn swap_panes_swaps_whole_state() {
        let (_a, b, mut f) = setup();
        fs::write(b.path().join("x.txt"), "x").unwrap();
        f.apply(Action::Refresh, 10);
        let (ca, cb) = (
            f.pane(Side::Left).cwd().to_path_buf(),
            f.pane(Side::Right).cwd().to_path_buf(),
        );
        // Left: into dir and back (history), a mark, a filter, a sort.
        select(&mut f, "dir");
        f.apply(Action::Open, 10);
        f.apply(Action::HistoryBack, 10);
        select(&mut f, "two.txt");
        f.apply(Action::ToggleMark, 10);
        f.active_pane_mut().set_filter(Some("*.txt"));
        let sort = SortOrder {
            key: SortKey::Size,
            ..f.active_pane().sort()
        };
        f.active_pane_mut().set_sort(sort);
        let cursor_name = f.active_pane().current().unwrap().name.clone();

        f.apply(Action::SwapPanes, 10);
        // The focus follows the pane it was on.
        assert_eq!(f.active(), Side::Right);
        let r = f.pane(Side::Right);
        assert_eq!(r.cwd(), ca);
        assert_eq!(r.marked_count(), 1);
        assert_eq!(r.filter(), Some("*.txt"));
        assert_eq!(r.sort(), sort);
        assert_eq!(r.current().unwrap().name, cursor_name);
        assert!(r.can_go_forward());
        let l = f.pane(Side::Left);
        assert_eq!(l.cwd(), cb);
        assert_eq!(l.marked_count(), 0);
        assert_eq!(l.filter(), None);
        // Swapping back restores the layout.
        f.apply(Action::SwapPanes, 10);
        assert_eq!(f.active(), Side::Left);
        assert_eq!(f.pane(Side::Left).cwd(), ca);
    }

    #[test]
    fn grep_lists_lines_and_goes_to_the_file() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        fs::create_dir(d.join("src")).unwrap();
        fs::write(d.join("src/main.rs"), "fn main() {}\n// TODO later\n").unwrap();
        fs::write(d.join("notes.txt"), "todo: buy milk\n").unwrap();
        fs::write(d.join(".secret"), "todo hidden\n").unwrap();
        let mut f = Filer::new(d, d, false).unwrap();
        let root = f.active_pane().cwd().to_path_buf();
        f.apply(Action::TogglePreview, 10);
        f.apply(Action::Grep, 10);
        let dialog = f.dialog().unwrap();
        assert!(dialog.lines.iter().any(|l| l.contains("and below")));
        for c in "todo".chars() {
            f.dialog_input_mut().unwrap().insert(c);
        }
        f.choose(Choice::Yes);
        assert!(f.grep().is_some());
        // The list takes the keys: actions do nothing meanwhile.
        f.apply(Action::Parent, 10);
        assert_eq!(f.active_pane().cwd(), root);
        f.wait_for_grep();
        let g = f.grep().unwrap();
        let rels: Vec<String> = g.shown().map(|h| h.rel.replace('\\', "/")).collect();
        assert_eq!(rels, ["notes.txt", "src/main.rs"]);
        f.grep_mut().unwrap().move_cursor(1);
        f.grep_command(GrepCommand::Open);
        assert!(f.grep().is_none());
        assert_eq!(f.active_pane().cwd(), root.join("src"));
        assert_eq!(f.active_pane().current().unwrap().name, "main.rs");
        f.tick();
        f.wait_for_preview();
        assert_eq!(f.preview().marked_line(), Some(1));

        // The same text again shows the last results, cursor kept.
        f.apply(Action::Parent, 10);
        f.apply(Action::Grep, 10);
        assert_eq!(f.dialog().unwrap().input().unwrap().text(), "todo");
        f.choose(Choice::Yes);
        assert_eq!(f.grep().unwrap().cursor(), 1);
        assert!(!f.grep().unwrap().is_running());
        // Esc closes a finished search; F4 edits the file.
        assert_eq!(
            f.grep_command(GrepCommand::Edit),
            Outcome::Edit(root.join("src/main.rs"))
        );
        f.grep_command(GrepCommand::Close);
        assert!(f.grep().is_none());

        // Marked items only.
        f.apply(Action::CursorTop, 10);
        assert!(f.active_pane_mut().select("notes.txt"));
        f.apply(Action::ToggleMark, 10);
        f.apply(Action::Grep, 10);
        assert!(f.dialog().unwrap().lines[0].contains("1 marked"));
        f.choose(Choice::Yes);
        f.wait_for_grep();
        assert_eq!(f.grep().unwrap().total_count(), 1);
        f.grep_command(GrepCommand::Close);

        // Hidden files count when shown.
        f.apply(Action::ToggleHidden, 10);
        f.active_pane_mut().clear_marks();
        f.apply(Action::Grep, 10);
        f.choose(Choice::Yes);
        f.wait_for_grep();
        assert_eq!(f.grep().unwrap().total_count(), 3);
    }

    fn picker_names(f: &Filer) -> Vec<String> {
        f.picker()
            .unwrap()
            .shown()
            .map(|it| it.path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn recent_dirs_record_pick_remove_and_clear() {
        let (a, _b, mut f) = setup();
        let store = tempfile::tempdir().unwrap();
        let file = store.path().join("recent.txt");
        let (recent, err) = RecentDirs::load(&file, 10);
        assert!(err.is_none());
        f.set_recent(recent);
        // Both start directories are recorded, the active pane's first.
        // The panes' own (normalized) paths, as recorded.
        let ca = f.pane(Side::Left).cwd().to_path_buf();
        let cb = f.pane(Side::Right).cwd().to_path_buf();
        assert_eq!(f.recent().dirs(), [ca.clone(), cb.clone()]);

        select(&mut f, "dir");
        f.apply(Action::Open, 10);
        assert_eq!(f.recent().dirs(), [ca.join("dir"), ca.clone(), cb.clone()]);
        // Saved across runs.
        let (again, _) = RecentDirs::load(&file, 10);
        assert_eq!(again.dirs(), f.recent().dirs());

        // The list opens on the directory before this one; keys are
        // blocked meanwhile.
        f.apply(Action::RecentDirs, 10);
        let p = f.picker().unwrap();
        assert_eq!(p.current().unwrap().path, ca);
        f.apply(Action::Quit, 10);
        assert!(f.picker().is_some());
        f.picker_command(PickerCommand::Open);
        assert!(f.picker().is_none());
        assert_eq!(f.active_pane().cwd(), ca);
        assert_eq!(f.recent().dirs()[0], ca);

        // A directory that is gone is marked and cannot be entered.
        fs::remove_dir_all(a.path().join("dir")).unwrap();
        f.apply(Action::RecentDirs, 10);
        // A wildcard matches the whole path: only ".../dir".
        f.picker_mut()
            .unwrap()
            .edit(|i| "*dir".chars().for_each(|c| i.insert(c)));
        assert_eq!(picker_names(&f), ["dir"]);
        assert!(f.picker().unwrap().current().unwrap().missing);
        f.picker_command(PickerCommand::Open);
        assert!(f.picker().is_some());
        assert!(f.status_is_error());
        f.picker_command(PickerCommand::Remove);
        assert!(f.picker().unwrap().current().is_none());
        assert_eq!(f.recent().dirs(), [ca.clone(), cb.clone()]);

        // Clear all asks first, then empties the list and deletes the file.
        f.picker_command(PickerCommand::ClearAll);
        assert!(f.dialog().unwrap().danger);
        f.choose(Choice::No);
        assert_eq!(f.recent().dirs().len(), 2);
        f.picker_command(PickerCommand::ClearAll);
        f.choose(Choice::Yes);
        assert!(f.recent().dirs().is_empty());
        assert!(!file.exists());
        assert!(f.picker().is_some());
        f.picker_command(PickerCommand::Close);
        assert!(f.picker().is_none());
        // Directories shown while clearing are not added straight back.
        f.apply(Action::Refresh, 10);
        assert!(f.recent().dirs().is_empty());
        f.apply(Action::SwitchPane, 10);
        f.apply(Action::SyncOtherPane, 10);
        // The left pane now shows the right one's directory.
        assert_eq!(f.recent().dirs(), std::slice::from_ref(&cb));
    }

    #[test]
    fn frequent_dirs_count_rank_jump_remove_and_clear() {
        let (a, _b, mut f) = setup();
        // Off by default (max = 0) until the front end sets a list.
        f.apply(Action::JumpDirs, 10);
        assert!(f.picker().is_none());
        assert!(f.status().unwrap().contains("turned off"));
        let store = tempfile::tempdir().unwrap();
        let file = store.path().join("jump.txt");
        let (frequent, err) = FrequentDirs::load(&file, 10);
        assert!(err.is_none());
        f.set_frequent(frequent);
        f.set_recent(RecentDirs::in_memory(0));
        let ca = f.pane(Side::Left).cwd().to_path_buf();
        let cb = f.pane(Side::Right).cwd().to_path_buf();
        assert_eq!(f.frequent().entries().len(), 2, "start dirs count");
        // Into "dir" three times.
        for _ in 0..3 {
            select(&mut f, "dir");
            f.apply(Action::Open, 10);
            f.apply(Action::Parent, 10);
        }
        let rank = |f: &Filer, p: &Path| {
            f.frequent()
                .entries()
                .iter()
                .find(|d| d.path == p)
                .unwrap()
                .rank
        };
        assert_eq!(rank(&f, &ca.join("dir")), 3.0);
        assert_eq!(rank(&f, &ca), 4.0);
        // Saved across runs.
        let (again, _) = FrequentDirs::load(&file, 10);
        assert_eq!(again.entries(), f.frequent().entries());

        // The list leaves out where you are, best ranked first; keys
        // are blocked meanwhile.
        f.apply(Action::JumpDirs, 10);
        let dir_name = ca
            .join("dir")
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        let cb_name = cb.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(picker_names(&f), [dir_name.clone(), cb_name]);
        f.apply(Action::Quit, 10);
        assert!(f.picker().is_some());
        // The other pane's directory, typed by part of its name, goes
        // to the top and Enter goes there.
        let part: String = cb
            .file_name()
            .unwrap()
            .to_string_lossy()
            .chars()
            .skip(3)
            .collect();
        f.picker_mut()
            .unwrap()
            .edit(|i| part.chars().for_each(|c| i.insert(c)));
        assert_eq!(f.picker().unwrap().current().unwrap().path, cb);
        f.picker_command(PickerCommand::Open);
        assert!(f.picker().is_none());
        assert_eq!(f.active_pane().cwd(), cb);
        assert_eq!(rank(&f, &cb), 2.0);

        // A directory that is gone is listed last, marked, and can be
        // removed from the list.
        fs::remove_dir_all(a.path().join("dir")).unwrap();
        f.apply(Action::JumpDirs, 10);
        assert_eq!(picker_names(&f).last(), Some(&dir_name));
        f.picker_mut().unwrap().cursor_bottom();
        assert!(f.picker().unwrap().current().unwrap().missing);
        f.picker_command(PickerCommand::Remove);
        assert_eq!(f.frequent().entries().len(), 2);
        assert_eq!(FrequentDirs::load(&file, 10).0.entries().len(), 2);

        // Clear all asks first, then empties the list and deletes the file.
        f.picker_command(PickerCommand::ClearAll);
        assert!(f.dialog().unwrap().danger);
        f.choose(Choice::No);
        assert_eq!(f.frequent().entries().len(), 2);
        f.picker_command(PickerCommand::ClearAll);
        f.choose(Choice::Yes);
        assert!(f.frequent().entries().is_empty());
        assert!(!file.exists());
        f.picker_command(PickerCommand::Close);
        assert!(f.picker().is_none());
    }

    #[test]
    fn recent_dirs_off_or_in_memory() {
        let (_a, _b, mut f) = setup();
        // Off by default (max = 0) until the front end sets a list.
        f.apply(Action::RecentDirs, 10);
        assert!(f.picker().is_none());
        assert!(f.status().unwrap().contains("turned off"));
        f.set_recent(RecentDirs::in_memory(5));
        assert_eq!(f.recent().dirs().len(), 2);
        assert!(f.recent().file().is_none());
        f.apply(Action::RecentDirs, 10);
        assert!(f.picker().is_some());
    }

    #[test]
    fn recent_save_error_is_reported_once() {
        let (_a, _b, mut f) = setup();
        let store = tempfile::tempdir().unwrap();
        // A file where the directory should be: saving fails.
        let blocker = store.path().join("blocker");
        fs::write(&blocker, "").unwrap();
        let (recent, _) = RecentDirs::load(blocker.join("recent.txt"), 10);
        f.set_recent(recent);
        assert!(f.status_is_error());
        assert!(f.status().unwrap().contains("cannot save"));
        select(&mut f, "dir");
        f.apply(Action::Open, 10);
        assert!(f.status().is_none());
        // Still recorded for this session.
        assert_eq!(f.recent().dirs().len(), 3);
    }

    fn type_in_dialog(f: &mut Filer, text: &str) {
        let input = f.dialog_input_mut().unwrap();
        text.chars().for_each(|c| input.insert(c));
    }

    #[test]
    fn bookmarks_add_go_rename_reorder_remove() {
        let (a, _b, mut f) = setup();
        let store = tempfile::tempdir().unwrap();
        let file = store.path().join("bookmarks.toml");
        let (bm, err) = Bookmarks::load(&file, None);
        assert!(err.is_none());
        f.set_bookmarks(bm);
        let root = f.active_pane().cwd().to_path_buf();
        let dir = root.join("dir");

        // Nothing yet.
        f.apply(Action::GoBookmark(1), 10);
        assert_eq!(f.status(), Some("No bookmark 1"));
        // Add the current directory with a name, then "dir" without one.
        f.apply(Action::AddBookmark, 10);
        assert!(f.dialog().unwrap().lines[0].contains(&*root.to_string_lossy()));
        type_in_dialog(&mut f, "ホーム");
        f.choose(Choice::Yes);
        assert_eq!(
            f.status(),
            Some("Bookmarked as number 1: ".to_string() + &root.display().to_string()).as_deref()
        );
        f.apply(Action::AddBookmark, 10);
        assert!(f.dialog().is_none(), "already bookmarked: no question");
        assert!(f
            .status()
            .unwrap()
            .contains("Already bookmarked as number 1"));
        select(&mut f, "dir");
        f.apply(Action::Open, 10);
        f.apply(Action::AddBookmark, 10);
        f.choose(Choice::Yes);
        assert_eq!(f.bookmarks().items().len(), 2);
        assert_eq!(f.bookmarks().nth(2).unwrap().name, None);
        // Saved for the next run.
        let (again, _) = Bookmarks::load(&file, None);
        assert_eq!(again.items(), f.bookmarks().items());

        // Number keys go there.
        f.apply(Action::GoBookmark(1), 10);
        assert_eq!(f.active_pane().cwd(), root);
        f.apply(Action::GoBookmark(2), 10);
        assert_eq!(f.active_pane().cwd(), dir);

        // The list: starts at the top; the name narrows it.
        f.apply(Action::Bookmarks, 10);
        assert_eq!(f.picker().unwrap().kind(), PickerKind::Bookmarks);
        assert_eq!(f.picker().unwrap().current().unwrap().path, root);
        f.picker_mut().unwrap().move_cursor(1);
        // Rename "dir".
        f.picker_command(PickerCommand::Rename);
        assert_eq!(f.dialog().unwrap().input().unwrap().text(), "");
        type_in_dialog(&mut f, "作業");
        f.choose(Choice::Yes);
        assert_eq!(f.bookmarks().nth(2).unwrap().name.as_deref(), Some("作業"));
        assert_eq!(picker_names(&f).len(), 2);
        // Reorder: refused while narrowed, then moves with the cursor.
        f.picker_mut().unwrap().edit(|i| i.insert('作'));
        f.picker_command(PickerCommand::MoveUp);
        assert!(f.status().unwrap().contains("Clear the typed text"));
        f.picker_mut().unwrap().edit(LineInput::clear_to_start);
        f.picker_command(PickerCommand::MoveUp);
        assert_eq!(f.bookmarks().nth(1).unwrap().path, dir);
        assert_eq!(f.picker().unwrap().current().unwrap().path, dir);
        assert_eq!(f.picker().unwrap().cursor(), 0);
        // Remove: the directory itself stays.
        f.picker_command(PickerCommand::Remove);
        assert_eq!(f.bookmarks().items().len(), 1);
        assert!(dir.is_dir());
        assert_eq!(picker_names(&f).len(), 1);
        // Add from inside the list (the active pane shows "dir").
        f.picker_command(PickerCommand::Add);
        f.choose(Choice::Yes);
        assert_eq!(f.bookmarks().items().len(), 2);
        assert_eq!(f.picker().unwrap().current().unwrap().path, dir);
        // Clear all is only for the recent list.
        f.picker_command(PickerCommand::ClearAll);
        assert!(f.dialog().is_none());
        f.picker_command(PickerCommand::Close);

        // A missing directory: an error, it stays bookmarked.
        fs::remove_dir_all(a.path().join("dir")).unwrap();
        f.apply(Action::GoBookmark(1), 10);
        f.apply(Action::GoBookmark(2), 10);
        assert!(f.status_is_error());
        assert_eq!(f.bookmarks().items().len(), 2);
        f.apply(Action::Bookmarks, 10);
        assert!(f.picker().unwrap().shown().nth(1).unwrap().missing);
    }

    #[test]
    fn broken_bookmarks_file_is_reported_and_kept() {
        let (_a, _b, mut f) = setup();
        let store = tempfile::tempdir().unwrap();
        let file = store.path().join("bookmarks.toml");
        fs::write(&file, "[[bookmark]]\npath = 'relative'\n").unwrap();
        let (bm, err) = Bookmarks::load(&file, None);
        assert!(err.unwrap().contains("not absolute"));
        f.set_bookmarks(bm);
        f.apply(Action::Bookmarks, 10);
        f.picker_command(PickerCommand::Add);
        f.choose(Choice::Yes);
        assert!(f.status_is_error());
        assert!(f.status().unwrap().contains("not saved until then"));
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "[[bookmark]]\npath = 'relative'\n"
        );
    }
}
