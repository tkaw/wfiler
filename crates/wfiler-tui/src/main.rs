//! Terminal front end for wfiler.

mod input;
mod ui;

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use ratatui::DefaultTerminal;
use wfiler_core::{Config, Filer, HelpOutcome, HelpView, Outcome};

const USAGE: &str = "\
Usage: wfiler [LEFT_DIR] [RIGHT_DIR]

Two-pane TUI file manager.

Options:
  -h, --help       Show this help
  -V, --version    Show version

Config file: $WFILER_CONFIG, or <config dir>/wfiler/config.toml";

fn main() -> Result<()> {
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
    let mut filer = Filer::new(&left, &right, config.show_hidden)
        .with_context(|| format!("cannot open {} / {}", left.display(), right.display()))?;
    filer.set_delete_to_trash(config.delete_to_trash);
    if let Some(err) = config_error {
        filer.set_status(err);
    }

    let mut terminal = ratatui::init();
    let result = run(&mut terminal, &mut filer, &config);
    ratatui::restore();
    result
}

fn run(terminal: &mut DefaultTerminal, filer: &mut Filer, config: &Config) -> Result<()> {
    let mut page = 1;
    let mut help: Option<HelpView> = None;
    loop {
        // Pick up questions and results from a background job.
        filer.tick();
        terminal.draw(|frame| page = ui::draw(frame, filer, &config.keymap, help.as_mut()))?;
        // Redraw often while a job runs so its progress moves.
        let timeout = if filer.is_busy() { 100 } else { 500 };
        if !event::poll(Duration::from_millis(timeout))? {
            continue;
        }
        match event::read()? {
            // Windows reports key releases too; act on presses only.
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                if filer.dialog().is_some() {
                    if input::dialog_key(filer, key) == Outcome::Quit {
                        return Ok(());
                    }
                    continue;
                }
                let Some(chord) = input::to_chord(key) else {
                    continue;
                };
                if let Some(view) = help.as_mut() {
                    if view.handle_key(chord, &config.keymap) == HelpOutcome::Close {
                        help = None;
                    }
                    continue;
                }
                if let Some(action) = config.keymap.get(&chord) {
                    match filer.apply(action, page) {
                        Outcome::Quit => return Ok(()),
                        Outcome::ShowHelp => help = Some(HelpView::new(&config.keymap)),
                        Outcome::Continue => {}
                    }
                }
            }
            _ => {}
        }
    }
}

/// Load the user config. Errors are not fatal: we fall back to defaults and
/// return a message to show in the status bar.
fn load_config() -> (Config, Option<String>) {
    let path = std::env::var_os("WFILER_CONFIG")
        .map(PathBuf::from)
        .or_else(|| dirs::config_dir().map(|d| d.join("wfiler").join("config.toml")));
    let Some(path) = path else {
        return (Config::default(), None);
    };
    match std::fs::read_to_string(&path) {
        Ok(src) => match Config::from_toml(&src) {
            Ok(cfg) => (cfg, None),
            Err(e) => (
                Config::default(),
                Some(format!(
                    "config error in {}: {}",
                    path.display(),
                    e.lines().next().unwrap_or(&e)
                )),
            ),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Config::default(), None),
        Err(e) => (
            Config::default(),
            Some(format!("cannot read {}: {e}", path.display())),
        ),
    }
}
