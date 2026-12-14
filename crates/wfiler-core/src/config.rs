//! User configuration (TOML).
//!
//! ```toml
//! preset = "fd"          # or "vim"
//! language = "ja"        # en | ja | auto (default: auto = the OS language)
//! show_hidden = false
//! delete_to_trash = true # false: "delete" removes files for good
//! editor = "code --wait" # default: $VISUAL, $EDITOR, then the OS default
//! mouse = true           # false: leave the mouse to the terminal (text selection)
//!
//! [sort]                 # how panes are sorted at start
//! by = "time"            # name | ext | size | time
//! order = "desc"         # asc | desc (default: asc for name / ext,
//!                        #   desc = largest / newest first for size / time)
//! dirs_first = true
//!
//! [view]
//! columns = ["size", "time"]  # detail columns after the name, in order;
//!                        #   narrow panes drop them from the end
//!
//! [recent]               # recently used directories (h)
//! max = 50               # how many to keep; 0 turns the list off
//! save = true            # false: keep them for this session only
//!
//! [jump]                 # frequently used directories (z)
//! max = 200              # how many to keep; 0 turns the list off
//! save = true            # false: keep them for this session only
//!
//! # Bookmarks live in their own file, bookmarks.toml (see bookmark.rs).
//!
//! [open]                 # checks before opening a file with its app
//! confirm_extensions = ["exe", "bat", "sh"]  # replaces the built-in list
//! confirm_executable_bit = true
//! check_content = true   # look at the first bytes for disguised programs
//! check_autorun = true   # point out files that run when their folder is opened
//! autorun_ignore = ["direnv"]  # kinds not to point out (see autorun.rs)
//!
//! [preview]              # the text preview (v / F3)
//! max_kib = 256          # how much of a file is read, 1 to 16384
//! check_text = true      # point out hidden text aimed at AI
//! check_ignore = ["comment"]  # kinds not to point out (see textcheck.rs)
//! mark_ai_files = true   # mark CLAUDE.md, AGENTS.md, .cursorrules, ...
//!
//! [grep]                 # the file content search (g)
//! max_file_mib = 10      # larger files are skipped, 1 to 1024
//! max_hits = 10000       # stop after this many lines, 1 to 1000000
//! cross_filesystems = false  # also search other disks, network shares
//!
//! [colors]               # colors of names in the lists
//! directory = "lightblue"  # a name (blue, lightblue, cyan, yellow, default, ...),
//! symlink = "cyan"         #   a 256-color index ("75") or "#rrggbb"
//! hidden = "darkgray"
//!
//! [keys]                 # override bindings per action
//! quit = ["q", "Ctrl+q"]
//! copy = "F5"            # a single string is fine too
//! make_dir = []          # unbind
//! ```

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use serde::Deserialize;

use crate::action::Action;
use crate::colors::{Color, Colors};
use crate::columns::Column;
use crate::grep::{GrepSettings, MAX_FILE_MIB_LIMIT, MAX_HITS_LIMIT};
use crate::keymap::{KeyChord, Keymap, Preset};
use crate::lang::Lang;
use crate::preview::{PreviewSettings, MAX_KIB_LIMIT};
use crate::safety::OpenPolicy;
use crate::sort::{SortKey, SortOrder};
use crate::textcheck::{Kind, TextCheckPolicy};
use crate::trust;

#[derive(Debug, Clone)]
pub struct Config {
    pub keymap: Keymap,
    pub show_hidden: bool,
    pub delete_to_trash: bool,
    /// Editor command line (program and arguments), if set in the file.
    pub editor: Option<Vec<String>>,
    pub open_policy: OpenPolicy,
    /// The sort order both panes start with.
    pub sort: SortOrder,
    /// The language of messages; `None` follows the OS (see [`Config::lang`]).
    pub language: Option<Lang>,
    /// Detail columns after the name, in screen order.
    pub columns: Vec<Column>,
    /// Whether the front end takes mouse input (click, double click,
    /// wheel). Off leaves the mouse to the terminal, e.g. for selecting text.
    pub mouse: bool,
    /// How many recently used directories to keep (0 = off).
    pub recent_max: usize,
    /// Whether the recent directories are saved across runs.
    pub recent_save: bool,
    /// How many frequently used directories to keep (0 = off).
    pub jump_max: usize,
    /// Whether the frequent directories are saved across runs.
    pub jump_save: bool,
    /// How much the preview reads, and which hidden-text checks it runs.
    pub preview: PreviewSettings,
    /// Whether files that AI assistants obey are marked in the list.
    pub mark_ai_files: bool,
    /// Limits of the file content search.
    pub grep: GrepSettings,
    /// Colors of names in the lists.
    pub colors: Colors,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            keymap: Keymap::from_preset(Preset::default()),
            show_hidden: false,
            delete_to_trash: true,
            editor: None,
            open_policy: OpenPolicy::default(),
            sort: SortOrder::default(),
            language: None,
            columns: Column::DEFAULT.to_vec(),
            mouse: true,
            recent_max: crate::recent::DEFAULT_MAX,
            recent_save: true,
            jump_max: crate::jump::DEFAULT_MAX,
            jump_save: true,
            preview: PreviewSettings::default(),
            mark_ai_files: true,
            grep: GrepSettings::default(),
            colors: Colors::default(),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    preset: Option<String>,
    language: Option<String>,
    show_hidden: Option<bool>,
    delete_to_trash: Option<bool>,
    editor: Option<OneOrMany>,
    mouse: Option<bool>,
    #[serde(default)]
    open: RawOpen,
    #[serde(default)]
    sort: RawSort,
    #[serde(default)]
    view: RawView,
    #[serde(default)]
    recent: RawRecent,
    #[serde(default)]
    jump: RawJump,
    #[serde(default)]
    preview: RawPreview,
    #[serde(default)]
    grep: RawGrep,
    #[serde(default)]
    colors: RawColors,
    #[serde(default)]
    keys: BTreeMap<String, OneOrMany>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawOpen {
    confirm_extensions: Option<Vec<String>>,
    confirm_executable_bit: Option<bool>,
    check_content: Option<bool>,
    check_autorun: Option<bool>,
    autorun_ignore: Option<Vec<String>>,
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawSort {
    by: Option<String>,
    order: Option<String>,
    dirs_first: Option<bool>,
}

impl RawSort {
    fn resolve(self) -> Result<SortOrder, String> {
        let key = match self.by {
            Some(k) => k.parse::<SortKey>()?,
            None => SortKey::default(),
        };
        let descending = match self.order.as_deref().map(str::to_ascii_lowercase) {
            None => key.default_descending(),
            Some(o) if o == "asc" || o == "ascending" => false,
            Some(o) if o == "desc" || o == "descending" => true,
            Some(o) => return Err(format!("unknown sort order {o:?} (available: asc, desc)")),
        };
        Ok(SortOrder {
            key,
            descending,
            dirs_first: self.dirs_first.unwrap_or(true),
        })
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawRecent {
    max: Option<i64>,
    save: Option<bool>,
}

impl RawRecent {
    fn max(&self) -> Result<usize, String> {
        use crate::recent::{DEFAULT_MAX, MAX_LIMIT};
        match self.max {
            None => Ok(DEFAULT_MAX),
            Some(n) if (0..=MAX_LIMIT as i64).contains(&n) => Ok(n as usize),
            Some(n) => Err(format!(
                "[recent] max = {n} is out of range (0 to {MAX_LIMIT})"
            )),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawJump {
    max: Option<i64>,
    save: Option<bool>,
}

impl RawJump {
    fn max(&self) -> Result<usize, String> {
        use crate::jump::{DEFAULT_MAX, MAX_LIMIT};
        match self.max {
            None => Ok(DEFAULT_MAX),
            Some(n) if (0..=MAX_LIMIT as i64).contains(&n) => Ok(n as usize),
            Some(n) => Err(format!(
                "[jump] max = {n} is out of range (0 to {MAX_LIMIT})"
            )),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawPreview {
    max_kib: Option<i64>,
    check_text: Option<bool>,
    check_ignore: Option<Vec<String>>,
    mark_ai_files: Option<bool>,
}

impl RawPreview {
    fn settings(&self) -> Result<PreviewSettings, String> {
        let mut out = PreviewSettings::default();
        if let Some(n) = self.max_kib {
            if !(1..=MAX_KIB_LIMIT as i64).contains(&n) {
                return Err(format!(
                    "[preview] max_kib = {n} is out of range (1 to {MAX_KIB_LIMIT})"
                ));
            }
            out.max_bytes = n as usize * 1024;
        }
        if self.check_text == Some(false) {
            out.text_check = TextCheckPolicy::off();
        }
        if let Some(ids) = &self.check_ignore {
            let kinds = ids
                .iter()
                .map(|id| id.parse::<Kind>())
                .collect::<Result<Vec<_>, _>>()?;
            out.text_check = out.text_check.ignoring(&kinds);
        }
        Ok(out)
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawGrep {
    max_file_mib: Option<i64>,
    max_hits: Option<i64>,
    cross_filesystems: Option<bool>,
}

impl RawGrep {
    fn settings(&self) -> Result<GrepSettings, String> {
        let mut out = GrepSettings::default();
        if let Some(n) = self.max_file_mib {
            if !(1..=MAX_FILE_MIB_LIMIT as i64).contains(&n) {
                return Err(format!(
                    "[grep] max_file_mib = {n} is out of range (1 to {MAX_FILE_MIB_LIMIT})"
                ));
            }
            out.max_file_bytes = n as u64 * 1024 * 1024;
        }
        if let Some(n) = self.max_hits {
            if !(1..=MAX_HITS_LIMIT as i64).contains(&n) {
                return Err(format!(
                    "[grep] max_hits = {n} is out of range (1 to {MAX_HITS_LIMIT})"
                ));
            }
            out.max_hits = n as usize;
        }
        if let Some(b) = self.cross_filesystems {
            out.cross_filesystems = b;
        }
        Ok(out)
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawColors {
    directory: Option<String>,
    symlink: Option<String>,
    hidden: Option<String>,
}

impl RawColors {
    fn colors(&self) -> Result<Colors, String> {
        let pick = |name: &str, value: &Option<String>, default: Color| match value {
            Some(v) => v
                .parse::<Color>()
                .map_err(|e| format!("[colors] {name}: {e}")),
            None => Ok(default),
        };
        let d = Colors::default();
        Ok(Colors {
            directory: pick("directory", &self.directory, d.directory)?,
            symlink: pick("symlink", &self.symlink, d.symlink)?,
            hidden: pick("hidden", &self.hidden, d.hidden)?,
        })
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct RawView {
    columns: Option<Vec<String>>,
}

impl RawView {
    fn columns(self) -> Result<Vec<Column>, String> {
        let Some(names) = self.columns else {
            return Ok(Column::DEFAULT.to_vec());
        };
        let mut out: Vec<Column> = Vec::new();
        for n in names {
            let c: Column = n.parse()?;
            if out.contains(&c) {
                return Err(format!("column {n:?} is listed twice"));
            }
            out.push(c);
        }
        Ok(out)
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

/// Why the config file was not used.
#[derive(Debug)]
pub enum ReadError {
    Io(io::Error),
    /// Someone else could have changed it (see [`trust`]).
    Untrusted(trust::Problem),
}

/// The largest settings file read (config, bookmarks).
pub const MAX_FILE_BYTES: u64 = 1 << 20;

/// Read the settings file at `path`, but only if no one but its owner (or
/// the administrators) can change it: the config can name a program to run
/// and turn safety checks off. `Ok(None)` when there is no file. Files over
/// [`MAX_FILE_BYTES`] are refused.
pub fn read_file(path: &Path) -> Result<Option<String>, ReadError> {
    let file = match File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(ReadError::Io(e)),
    };
    if let Some(problem) = trust::check(&file, path).map_err(ReadError::Io)? {
        return Err(ReadError::Untrusted(problem));
    }
    if file.metadata().map_err(ReadError::Io)?.len() > MAX_FILE_BYTES {
        return Err(ReadError::Io(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{} is too large (over 1 MiB)", path.display()),
        )));
    }
    let mut src = String::new();
    // The cap holds even if the file grows meanwhile.
    file.take(MAX_FILE_BYTES)
        .read_to_string(&mut src)
        .map_err(ReadError::Io)?;
    Ok(Some(src))
}

impl Config {
    /// Parse a configuration file's contents.
    pub fn from_toml(src: &str) -> Result<Self, String> {
        let raw: RawConfig = toml::from_str(src).map_err(|e| e.to_string())?;
        let preset = match raw.preset {
            Some(p) => p.parse()?,
            None => Preset::default(),
        };
        let mut keymap = Keymap::from_preset(preset);
        for (name, keys) in raw.keys {
            let action: Action = name.parse()?;
            let keys = match keys {
                OneOrMany::One(k) => vec![k],
                OneOrMany::Many(ks) => ks,
            };
            let chords = keys
                .iter()
                .map(|k| k.parse::<KeyChord>())
                .collect::<Result<Vec<_>, _>>()?;
            keymap.rebind(action, &chords);
        }
        let editor = match raw.editor {
            // A string is a command line: "code --wait".
            Some(OneOrMany::One(s)) => Some(crate::launch::split_command(&s)),
            Some(OneOrMany::Many(words)) => Some(words),
            None => None,
        }
        .filter(|w| !w.is_empty());
        let mut open_policy = OpenPolicy::default();
        if let Some(exts) = raw.open.confirm_extensions {
            open_policy = open_policy.with_extensions(&exts);
        }
        if let Some(on) = raw.open.confirm_executable_bit {
            open_policy.confirm_executable_bit = on;
        }
        if let Some(on) = raw.open.check_content {
            open_policy.check_content = on;
        }
        if raw.open.check_autorun == Some(false) {
            open_policy.autorun = crate::autorun::AutoRunPolicy::off();
        }
        if let Some(ids) = raw.open.autorun_ignore {
            let kinds = ids
                .iter()
                .map(|id| id.parse::<crate::autorun::Kind>())
                .collect::<Result<Vec<_>, _>>()?;
            open_policy.autorun = open_policy.autorun.ignoring(&kinds);
        }
        let sort = raw.sort.resolve()?;
        let columns = raw.view.columns()?;
        let recent_max = raw.recent.max()?;
        let jump_max = raw.jump.max()?;
        let preview = raw.preview.settings()?;
        let grep = raw.grep.settings()?;
        let colors = raw.colors.colors()?;
        let language = match raw.language.as_deref() {
            None => None,
            Some(l) if l.eq_ignore_ascii_case("auto") => None,
            Some(l) => Some(l.parse::<Lang>()?),
        };
        Ok(Config {
            keymap,
            show_hidden: raw.show_hidden.unwrap_or(false),
            delete_to_trash: raw.delete_to_trash.unwrap_or(true),
            editor,
            open_policy,
            sort,
            language,
            columns,
            mouse: raw.mouse.unwrap_or(true),
            recent_max,
            recent_save: raw.recent.save.unwrap_or(true),
            jump_max,
            jump_save: raw.jump.save.unwrap_or(true),
            preview,
            mark_ai_files: raw.preview.mark_ai_files.unwrap_or(true),
            grep,
            colors,
        })
    }

    /// The language to show messages in: the configured one, otherwise
    /// the OS language (Japanese or English).
    pub fn lang(&self) -> Lang {
        self.language.unwrap_or_else(Lang::detect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_config_is_fd() {
        let cfg = Config::from_toml("").unwrap();
        assert_eq!(cfg.keymap.get(&"c".parse().unwrap()), Some(Action::Copy));
        assert!(!cfg.show_hidden);
        assert!(cfg.delete_to_trash);
        let cfg = Config::from_toml("delete_to_trash = false").unwrap();
        assert!(!cfg.delete_to_trash);
    }

    #[test]
    fn example_config_parses() {
        let src = include_str!("../../../docs/config.example.toml");
        let cfg = Config::from_toml(src).unwrap();
        assert!(cfg.mouse);
    }

    const EXAMPLE_EN: &str = include_str!("../../../docs/config.example.toml");
    const EXAMPLE_JA: &str = include_str!("../../../docs/config.example.ja.toml");

    /// The settings an example file shows, in order, with the prose left out:
    /// active lines without their trailing comment, the key and table names
    /// of commented-out settings, and the lines of commented-out lists.
    fn example_settings(src: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut in_list = false;
        for line in src.lines() {
            let line = line.trim();
            let Some(body) = line.strip_prefix('#') else {
                if !line.is_empty() {
                    let code = line.split(" #").next().unwrap_or(line).trim_end();
                    out.push(format!("active: {code}"));
                }
                continue;
            };
            let body = body.trim();
            let is_key = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
            if in_list {
                out.push(format!("value: {body}"));
                in_list = body != "]";
            } else if body.starts_with('[') && body.ends_with(']') {
                out.push(format!("table: {body}"));
            } else if let Some((key, value)) = body.split_once(" = ") {
                let key = key.trim_end();
                if !key.is_empty() && key.chars().all(is_key) {
                    out.push(format!("key: {key}"));
                    in_list = value.trim_end() == "[";
                }
            }
        }
        out
    }

    #[test]
    fn japanese_example_config_matches_english() {
        let cfg = Config::from_toml(EXAMPLE_JA).unwrap();
        assert!(cfg.mouse);
        let en = example_settings(EXAMPLE_EN);
        let ja = example_settings(EXAMPLE_JA);
        assert!(en.len() > 50, "{en:?}");
        assert_eq!(
            en, ja,
            "docs/config.example.ja.toml differs from the English one"
        );
    }

    #[test]
    fn huge_config_file_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "# x\n").unwrap();
        assert_eq!(read_file(&path).unwrap().as_deref(), Some("# x\n"));
        std::fs::write(&path, vec![b'#'; MAX_FILE_BYTES as usize + 1]).unwrap();
        let Err(ReadError::Io(e)) = read_file(&path) else {
            panic!("a file over the cap was read");
        };
        assert!(e.to_string().contains("too large"), "{e}");
    }

    #[test]
    fn mouse_is_on_unless_turned_off() {
        assert!(Config::default().mouse);
        assert!(Config::from_toml("").unwrap().mouse);
        assert!(!Config::from_toml("mouse = false").unwrap().mouse);
        assert!(Config::from_toml("mouse = \"no\"").is_err());
    }

    #[test]
    fn color_settings() {
        use crate::colors::Named;
        let cfg = Config::from_toml("").unwrap();
        assert_eq!(cfg.colors, Colors::default());
        let cfg =
            Config::from_toml("[colors]\ndirectory = \"yellow\"\nhidden = \"#808080\"").unwrap();
        assert_eq!(cfg.colors.directory, Color::Named(Named::Yellow));
        assert_eq!(cfg.colors.symlink, Colors::default().symlink);
        assert_eq!(cfg.colors.hidden, Color::Rgb(0x80, 0x80, 0x80));
        let err = Config::from_toml("[colors]\ndirectory = \"purple\"").unwrap_err();
        assert!(err.contains("[colors] directory"), "{err}");
        assert!(Config::from_toml("[colors]\nfile = \"red\"").is_err());
    }

    #[test]
    fn grep_settings() {
        let cfg = Config::from_toml("").unwrap();
        assert_eq!(cfg.grep, GrepSettings::default());
        assert_eq!(cfg.keymap.get(&"g".parse().unwrap()), Some(Action::Grep));
        let cfg = Config::from_toml("[grep]\nmax_file_mib = 2\nmax_hits = 50").unwrap();
        assert_eq!(cfg.grep.max_file_bytes, 2 * 1024 * 1024);
        assert_eq!(cfg.grep.max_hits, 50);
        assert!(Config::from_toml("[grep]\nmax_file_mib = 0").is_err());
        assert!(Config::from_toml("[grep]\nmax_hits = 0").is_err());
        assert!(!cfg.grep.cross_filesystems);
        let cfg = Config::from_toml("[grep]\ncross_filesystems = true").unwrap();
        assert!(cfg.grep.cross_filesystems);
        assert!(Config::from_toml("[grep]\nnope = 1").is_err());
        let cfg = Config::from_toml("preset = 'vim'").unwrap();
        assert_eq!(
            cfg.keymap.get(&"Ctrl+g".parse().unwrap()),
            Some(Action::Grep)
        );
    }

    #[test]
    fn preview_settings() {
        let cfg = Config::from_toml("").unwrap();
        assert_eq!(cfg.preview, PreviewSettings::default());
        assert!(cfg.mark_ai_files);
        assert_eq!(
            cfg.keymap.get(&"v".parse().unwrap()),
            Some(Action::TogglePreview)
        );
        let cfg = Config::from_toml(
            "[preview]\nmax_kib = 64\ncheck_ignore = ['comment', 'base64']\nmark_ai_files = false",
        )
        .unwrap();
        assert_eq!(cfg.preview.max_bytes, 64 * 1024);
        assert!(cfg.preview.text_check.allows(Kind::Phrase));
        assert!(!cfg.preview.text_check.allows(Kind::Comment));
        assert!(!cfg.preview.text_check.allows(Kind::Base64));
        assert!(!cfg.mark_ai_files);
        let cfg = Config::from_toml("[preview]\ncheck_text = false").unwrap();
        assert!(!cfg.preview.text_check.allows(Kind::Phrase));
        assert!(Config::from_toml("[preview]\nmax_kib = 0").is_err());
        assert!(Config::from_toml("[preview]\nmax_kib = 99999").is_err());
        assert!(Config::from_toml("[preview]\ncheck_ignore = ['nope']").is_err());
        assert!(Config::from_toml("[preview]\nnope = 1").is_err());
    }

    #[test]
    fn bookmark_keys() {
        let cfg = Config::from_toml("[keys]\nbookmark_1 = 'F3'\nbookmarks = []").unwrap();
        assert_eq!(
            cfg.keymap.get(&"F3".parse().unwrap()),
            Some(Action::GoBookmark(1))
        );
        assert_eq!(cfg.keymap.get(&"1".parse().unwrap()), None);
        assert!(cfg.keymap.keys_for(Action::Bookmarks).is_empty());
        assert!(Config::from_toml("[keys]\nbookmark_0 = 'x'").is_err());
    }

    #[test]
    fn recent_settings() {
        let cfg = Config::from_toml("").unwrap();
        assert_eq!((cfg.recent_max, cfg.recent_save), (50, true));
        let cfg = Config::from_toml("[recent]\nmax = 0\nsave = false").unwrap();
        assert_eq!((cfg.recent_max, cfg.recent_save), (0, false));
        assert_eq!(
            Config::from_toml("[recent]\nmax = 1000")
                .unwrap()
                .recent_max,
            1000
        );
        assert!(Config::from_toml("[recent]\nmax = 1001").is_err());
        assert!(Config::from_toml("[recent]\nmax = -1").is_err());
        assert!(Config::from_toml("[recent]\nfile = \"x\"").is_err());
    }

    #[test]
    fn jump_settings() {
        let cfg = Config::from_toml("").unwrap();
        assert_eq!((cfg.jump_max, cfg.jump_save), (200, true));
        let cfg = Config::from_toml("[jump]\nmax = 0\nsave = false").unwrap();
        assert_eq!((cfg.jump_max, cfg.jump_save), (0, false));
        assert_eq!(
            Config::from_toml("[jump]\nmax = 1000").unwrap().jump_max,
            1000
        );
        assert!(Config::from_toml("[jump]\nmax = 1001").is_err());
        assert!(Config::from_toml("[jump]\nmax = -1").is_err());
        assert!(Config::from_toml("[jump]\nfile = \"x\"").is_err());
    }

    #[test]
    fn editor_and_open_policy() {
        let cfg = Config::from_toml("").unwrap();
        assert_eq!(cfg.editor, None);
        assert_eq!(cfg.open_policy, OpenPolicy::default());
        let cfg = Config::from_toml(r#"editor = '"C:\Program Files\ed.exe" -n'"#).unwrap();
        assert_eq!(cfg.editor.unwrap(), [r"C:\Program Files\ed.exe", "-n"]);
        let cfg = Config::from_toml(
            r#"
            editor = ["code", "--wait"]
            [open]
            confirm_extensions = [".EXE", "docm"]
            confirm_executable_bit = false
            check_content = false
            "#,
        )
        .unwrap();
        assert_eq!(cfg.editor.unwrap(), ["code", "--wait"]);
        assert_eq!(cfg.open_policy.confirm_extensions, ["exe", "docm"]);
        assert!(!cfg.open_policy.confirm_executable_bit);
        assert!(!cfg.open_policy.check_content);
        assert!(Config::from_toml("[open]\nbogus = 1").is_err());

        use crate::autorun::{AutoRunPolicy, Kind};
        let cfg =
            Config::from_toml("[open]\nautorun_ignore = [\"direnv\", \"Shell_Startup\"]").unwrap();
        assert!(cfg.open_policy.autorun.allows(Kind::VsCodeTasks));
        assert!(!cfg.open_policy.autorun.allows(Kind::Direnv));
        assert!(!cfg.open_policy.autorun.allows(Kind::ShellStartup));
        let cfg = Config::from_toml("[open]\ncheck_autorun = false").unwrap();
        assert_eq!(cfg.open_policy.autorun, AutoRunPolicy::off());
        let err = Config::from_toml("[open]\nautorun_ignore = [\"vscode\"]").unwrap_err();
        assert!(err.contains("vscode_tasks"), "{err}");
    }

    #[test]
    fn sort_settings() {
        assert_eq!(Config::from_toml("").unwrap().sort, SortOrder::default());
        let cfg = Config::from_toml("[sort]\nby = \"time\"").unwrap();
        assert_eq!(cfg.sort.key, SortKey::Time);
        assert!(cfg.sort.descending); // newest first by default
        let cfg = Config::from_toml(
            r#"
            [sort]
            by = "size"
            order = "asc"
            dirs_first = false
            "#,
        )
        .unwrap();
        assert_eq!(
            cfg.sort,
            SortOrder {
                key: SortKey::Size,
                descending: false,
                dirs_first: false
            }
        );
        assert!(Config::from_toml("[sort]\nby = \"colour\"").is_err());
        assert!(Config::from_toml("[sort]\norder = \"up\"").is_err());
        assert!(Config::from_toml("[sort]\nreverse = true").is_err());
    }

    #[test]
    fn view_columns() {
        let cfg = Config::from_toml("").unwrap();
        assert_eq!(cfg.columns, [Column::Size, Column::Time]);
        let cfg = Config::from_toml("[view]\ncolumns = [\"time\", \"size\"]").unwrap();
        assert_eq!(cfg.columns, [Column::Time, Column::Size]);
        let cfg = Config::from_toml("[view]\ncolumns = [\"time\"]").unwrap();
        assert_eq!(cfg.columns, [Column::Time]);
        let cfg = Config::from_toml("[view]\ncolumns = []").unwrap();
        assert!(cfg.columns.is_empty());
        assert!(Config::from_toml("[view]\ncolumns = [\"owner\"]").is_err());
        assert!(Config::from_toml("[view]\ncolumns = [\"size\", \"size\"]").is_err());
        assert!(Config::from_toml("[view]\nheader = true").is_err());
    }

    #[test]
    fn language() {
        assert_eq!(Config::from_toml("").unwrap().language, None);
        assert_eq!(
            Config::from_toml("language = \"auto\"").unwrap().language,
            None
        );
        let cfg = Config::from_toml("language = \"ja\"").unwrap();
        assert_eq!((cfg.language, cfg.lang()), (Some(Lang::Ja), Lang::Ja));
        let cfg = Config::from_toml("language = \"EN\"").unwrap();
        assert_eq!(cfg.lang(), Lang::En);
        assert!(Config::from_toml("language = \"fr\"").is_err());
    }

    #[test]
    fn preset_and_overrides() {
        let cfg = Config::from_toml(
            r#"
            preset = "vim"
            show_hidden = true
            [keys]
            quit = ["Ctrl+q"]
            copy = "F5"
            make_dir = []
            "#,
        )
        .unwrap();
        let km = &cfg.keymap;
        assert_eq!(km.get(&"j".parse().unwrap()), Some(Action::CursorDown));
        assert_eq!(km.get(&"q".parse().unwrap()), None);
        assert_eq!(km.get(&"Ctrl+q".parse().unwrap()), Some(Action::Quit));
        assert_eq!(km.get(&"F5".parse().unwrap()), Some(Action::Copy));
        assert!(km.keys_for(Action::MakeDir).is_empty());
        assert!(cfg.show_hidden);
    }

    #[test]
    fn reports_errors() {
        assert!(Config::from_toml(r#"preset = "emacs-ish""#).is_err());
        assert!(Config::from_toml("[keys]\nfly = \"f\"").is_err());
        assert!(Config::from_toml("[keys]\nquit = \"Hyper+q\"").is_err());
        assert!(Config::from_toml("colour = 1").is_err());
    }
}
