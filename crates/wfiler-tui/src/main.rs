//! Terminal front end for wfiler.

mod input;
mod mouse;
mod ui;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use ratatui::crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind,
};
use ratatui::crossterm::{cursor, execute, terminal};
use ratatui::DefaultTerminal;
use wfiler_core::{
    config::{self, ReadError},
    launch, sanitize, tr, Action, Bookmarks, Config, Filer, FrequentDirs, HelpOutcome, HelpView,
    Lang, Outcome, RecentDirs,
};

const USAGE: &str = "\
Usage: wfiler [LEFT_DIR] [RIGHT_DIR]

Two-pane TUI file manager.

Options:
  -h, --help       Show this help
  -V, --version    Show version

Config file: $WFILER_CONFIG, or <config dir>/wfiler/config.toml";

fn main() -> Result<()> {
    // Programs wfiler starts by name (the default-app opener, an editor)
    // must never be found in the current folder through a relative PATH
    // entry such as ".". Done first, before any thread starts.
    if let Some(clean) = std::env::var_os("PATH").and_then(|p| launch::absolute_path_var(&p)) {
        std::env::set_var("PATH", clean);
    }
    let mut dirs: Vec<PathBuf> = Vec::new();
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("-h" | "--help") => {
                println!("{USAGE}");
                return Ok(());
            }
            Some("-V" | "--version") => {
                println!("wfiler {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => dirs.push(PathBuf::from(arg)),
        }
    }
    if dirs.len() > 2 {
        anyhow::bail!("too many arguments\n\n{USAGE}");
    }

    let (config, config_error) = load_config();
    let cwd = std::env::current_dir().context("cannot read current directory")?;
    let left = dirs.first().cloned().unwrap_or_else(|| cwd.clone());
    let right = dirs.get(1).cloned().unwrap_or_else(|| left.clone());
    let mut filer = Filer::with_sort(&left, &right, config.show_hidden, config.sort)
        .with_context(|| format!("cannot open {} / {}", left.display(), right.display()))?;
    filer.set_lang(config.lang());
    filer.set_delete_to_trash(config.delete_to_trash);
    filer.set_sort(config.sort);
    filer.set_columns(config.columns.clone());
    filer.set_open_policy(config.open_policy.clone());
    filer.set_preview_settings(config.preview);
    filer.set_mark_ai_files(config.mark_ai_files);
    filer.set_grep_settings(config.grep);
    filer.set_colors(config.colors);
    // Before the recent list, so the directories shown at start count.
    let jump_error = load_frequent(&mut filer, &config);
    let recent_error = load_recent(&mut filer, &config);
    let bookmarks_error = load_bookmarks(&mut filer);
    if let Some(err) = config_error
        .or(recent_error)
        .or(jump_error)
        .or(bookmarks_error)
    {
        filer.set_status(err);
    }

    if config.mouse {
        // Runs after ratatui's own hook has restored the screen.
        let hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            set_mouse(false);
            hook(info);
        }));
    }
    let mut terminal = ratatui::init();
    if config.mouse {
        set_mouse(true);
    }
    let result = run(&mut terminal, &mut filer, &config);
    if config.mouse {
        set_mouse(false);
    }
    ratatui::restore();
    result
}

/// Turn mouse reporting on or off. While on, the terminal sends clicks and
/// the wheel to us; most terminals still select text with Shift+drag.
fn set_mouse(on: bool) {
    let mut out = std::io::stdout();
    let _ = if on {
        execute!(out, EnableMouseCapture)
    } else {
        execute!(out, DisableMouseCapture)
    };
}

fn run(terminal: &mut DefaultTerminal, filer: &mut Filer, config: &Config) -> Result<()> {
    let mut hits = ui::HitMap::default();
    let mut help: Option<HelpView> = None;
    let mut clicks = mouse::Clicks::default();
    loop {
        // Pick up questions and results from a background job.
        filer.tick();
        terminal.draw(|frame| hits = ui::draw(frame, filer, &config.keymap, help.as_mut()))?;
        let page = hits.rows;
        // Redraw often while a job runs so its progress moves, and while
        // files on screen are being checked so their marks show up.
        let timeout = if filer.is_busy()
            || filer.is_checking_content()
            || filer.preview().is_loading()
            || filer.is_grepping()
            || filer.is_syncing()
        {
            100
        } else {
            500
        };
        if !event::poll(Duration::from_millis(timeout))? {
            continue;
        }
        let outcome = match event::read()? {
            // Windows reports key releases too; act on presses only.
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                if filer.dialog().is_some() {
                    input::dialog_key(filer, key)
                } else if filer.picker().is_some() {
                    input::picker_key(filer, key)
                } else if filer.grep().is_some() {
                    input::grep_key(filer, key)
                } else if filer.folder_sync().is_some() {
                    input::sync_key(filer, key)
                } else if filer.properties().is_some() {
                    if let Some(chord) = input::to_chord(key) {
                        filer.properties_key(chord, &config.keymap);
                    }
                    Outcome::Continue
                } else if filer.prompt().is_some() {
                    input::prompt_key(filer, key);
                    Outcome::Continue
                } else if let Some(chord) = input::to_chord(key) {
                    if let Some(view) = help.as_mut() {
                        if view.handle_key(chord, &config.keymap) == HelpOutcome::Close {
                            help = None;
                        }
                        Outcome::Continue
                    } else if let Some(action) = config.keymap.get(&chord) {
                        filer.apply(action, page)
                    } else {
                        Outcome::Continue
                    }
                } else {
                    Outcome::Continue
                }
            }
            Event::Mouse(ev) if config.mouse => {
                mouse::handle(filer, ev, &hits, &mut help, &mut clicks, Instant::now())
            }
            _ => Outcome::Continue,
        };
        match outcome {
            Outcome::Quit => return Ok(()),
            Outcome::ShowHelp => {
                help = Some(HelpView::with_mouse(
                    &config.keymap,
                    filer.lang(),
                    config.mouse,
                ))
            }
            Outcome::Edit(path) => edit(terminal, filer, config, &path, page),
            Outcome::Continue => {}
        }
    }
}

/// Hand the terminal to the editor for `path`, then take it back.
///
/// The program and its arguments are passed directly (no shell), so file
/// names are never interpreted.
fn edit(
    terminal: &mut DefaultTerminal,
    filer: &mut Filer,
    config: &Config,
    path: &Path,
    page: usize,
) {
    let editor = launch::resolve_editor(config.editor.as_deref());
    let mut cmd = match launch::edit_command(&editor, path) {
        Ok(cmd) => cmd,
        Err(e) => {
            filer.set_status(format!("edit: {e}"));
            return;
        }
    };
    let lang = filer.lang();
    // Printed straight to the terminal, so control characters in a file
    // name must not get through.
    let (file, program) = (sanitize::path(path), sanitize::sanitize(&editor[0]));
    let result = suspend(terminal, config.mouse, || {
        // Shown while a GUI editor (e.g. notepad) keeps the terminal idle.
        println!(
            "{}",
            tr!(
                lang,
                "wfiler: editing {file} with {program}",
                "wfiler: {program} で {file} を編集中"
            )
        );
        cmd.status()
    });
    filer.apply(Action::Refresh, page);
    match result {
        Ok(status) if status.success() => {}
        Ok(status) => filer.set_status(tr!(
            lang,
            "edit: {program} exited with {status}",
            "edit: {program} が {status} で終了しました"
        )),
        Err(e) => filer.set_status(tr!(
            lang,
            "edit: cannot run {program:?}: {e} (set `editor` in the config or $EDITOR)",
            "edit: {program:?} を起動できません: {e}（設定の editor か $EDITOR で指定してください）"
        )),
    }
}

/// Leave the TUI (main screen, cooked mode), run `f`, and come back.
fn suspend<T>(
    terminal: &mut DefaultTerminal,
    mouse: bool,
    f: impl FnOnce() -> std::io::Result<T>,
) -> std::io::Result<T> {
    let mut out = std::io::stdout();
    if mouse {
        set_mouse(false);
    }
    let _ = terminal::disable_raw_mode();
    let _ = execute!(out, terminal::LeaveAlternateScreen, cursor::Show);
    let _ = out.flush();
    let result = f();
    let _ = terminal::enable_raw_mode();
    let _ = execute!(out, terminal::EnterAlternateScreen, cursor::Hide);
    if mouse {
        set_mouse(true);
    }
    let _ = terminal.clear();
    result
}

/// Where the recent directories are saved: `wfiler/recent.txt` in the
/// per-user local data directory (`~/.local/share` or `$XDG_DATA_HOME` on
/// Linux and macOS, `%LOCALAPPDATA%` on Windows: they are paths on this
/// machine).
fn recent_file() -> Option<PathBuf> {
    data_dir().map(|d| d.join("wfiler").join("recent.txt"))
}

/// The per-user config directory: `$XDG_CONFIG_HOME` or `~/.config` on
/// Linux, `%APPDATA%` on Windows. macOS uses the Linux layout too rather
/// than `~/Library/Application Support`, as terminal tools there usually
/// do, so one dotfiles setup serves both.
fn config_dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        xdg_dir("XDG_CONFIG_HOME", ".config")
    } else {
        dirs::config_dir()
    }
}

/// The per-user local data directory, like [`config_dir`]: on macOS
/// `$XDG_DATA_HOME` or `~/.local/share`.
fn data_dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        xdg_dir("XDG_DATA_HOME", ".local/share")
    } else {
        dirs::data_local_dir()
    }
}

/// `$var` when it holds an absolute path (the XDG rule), else `~/default`.
fn xdg_dir(var: &str, default: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| dirs::home_dir().map(|h| h.join(default)))
}

/// Give the filer its recent directories, as configured. Returns a
/// message when the saved list cannot be read (or deleted).
fn load_recent(filer: &mut Filer, config: &Config) -> Option<String> {
    let lang = filer.lang();
    let Some(file) = recent_file() else {
        // No data directory: keep the list for this session.
        filer.set_recent(RecentDirs::in_memory(config.recent_max));
        return None;
    };
    if !config.recent_save || config.recent_max == 0 {
        // Not saved (or turned off): keep nothing on disk, not even a
        // list an earlier run left behind.
        filer.set_recent(RecentDirs::in_memory(config.recent_max));
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                let file = file.display();
                Some(tr!(
                    lang,
                    "cannot delete {file}: {e}",
                    "{file} を削除できません: {e}"
                ))
            }
            _ => None,
        };
    }
    let (recent, err) = RecentDirs::load(&file, config.recent_max);
    filer.set_recent(recent);
    err.map(|e| {
        let file = file.display();
        let e = wfiler_core::recent::error_message(&e, lang);
        tr!(
            lang,
            "cannot read recent directories from {file}: {e}",
            "最近使ったフォルダを {file} から読めません: {e}"
        )
    })
}

/// Where the frequent directories are saved: `wfiler/jump.txt` next to
/// `recent.txt`.
fn jump_file() -> Option<PathBuf> {
    data_dir().map(|d| d.join("wfiler").join("jump.txt"))
}

/// Give the filer its frequent directories, as configured, like
/// [`load_recent`].
fn load_frequent(filer: &mut Filer, config: &Config) -> Option<String> {
    let lang = filer.lang();
    let Some(file) = jump_file() else {
        filer.set_frequent(FrequentDirs::in_memory(config.jump_max));
        return None;
    };
    if !config.jump_save || config.jump_max == 0 {
        filer.set_frequent(FrequentDirs::in_memory(config.jump_max));
        return match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                let file = file.display();
                Some(tr!(
                    lang,
                    "cannot delete {file}: {e}",
                    "{file} を削除できません: {e}"
                ))
            }
            _ => None,
        };
    }
    let (frequent, err) = FrequentDirs::load(&file, config.jump_max);
    filer.set_frequent(frequent);
    err.map(|e| {
        let file = file.display();
        let e = wfiler_core::recent::error_message(&e, lang);
        tr!(
            lang,
            "cannot read frequent directories from {file}: {e}",
            "よく行くフォルダを {file} から読めません: {e}"
        )
    })
}

/// Where the bookmarks are saved: `bookmarks.toml` next to the default
/// config file (`~/.config/wfiler/` on Linux and macOS, `%APPDATA%\wfiler\`
/// on Windows). It is a settings-like file the user may edit, back up or
/// carry to another machine, so it lives with the config, not the data.
fn bookmarks_file() -> Option<PathBuf> {
    config_dir().map(|d| d.join("wfiler").join("bookmarks.toml"))
}

/// Give the filer its bookmarks. Returns a message when the file cannot
/// be read (the bookmarks are then not saved until it is fixed).
fn load_bookmarks(filer: &mut Filer) -> Option<String> {
    let Some(file) = bookmarks_file() else {
        filer.set_bookmarks(Bookmarks::in_memory());
        return None;
    };
    let lang = filer.lang();
    let (bookmarks, _) = Bookmarks::load(&file, dirs::home_dir());
    let err = bookmarks.problem(lang);
    filer.set_bookmarks(bookmarks);
    err.map(|e| {
        let file = file.display();
        tr!(
            lang,
            "{file}: {e} (fix the file; bookmarks are not saved until then)",
            "{file}: {e}（ファイルを直すまでブックマークの変更は保存されません）"
        )
    })
}

/// Load the user config. Errors are not fatal: we fall back to defaults and
/// return a message to show in the status bar.
fn load_config() -> (Config, Option<String>) {
    let path = std::env::var_os("WFILER_CONFIG")
        .map(PathBuf::from)
        .or_else(|| config_dir().map(|d| d.join("wfiler").join("config.toml")));
    let Some(path) = path else {
        return (Config::default(), None);
    };
    // The language setting is lost with the rest; use the OS language.
    let lang = Lang::detect();
    let file = path.display();
    match config::read_file(&path) {
        Ok(Some(src)) => match Config::from_toml(&src) {
            Ok(cfg) => (cfg, None),
            Err(e) => {
                let first = e.lines().next().unwrap_or(&e);
                let msg = tr!(
                    lang,
                    "config error in {file}: {first}",
                    "設定ファイル {file} のエラー: {first}"
                );
                (Config::default(), Some(msg))
            }
        },
        Ok(None) => (Config::default(), None),
        Err(ReadError::Untrusted(problem)) => {
            let why = problem.message(lang);
            let hint = problem.hint(lang);
            let msg = tr!(
                lang,
                "config not used: {why}; {hint}",
                "設定ファイルを使いませんでした: {why}。{hint}"
            );
            (Config::default(), Some(msg))
        }
        Err(ReadError::Io(e)) => {
            let msg = tr!(lang, "cannot read {file}: {e}", "{file} を読めません: {e}");
            (Config::default(), Some(msg))
        }
    }
}
