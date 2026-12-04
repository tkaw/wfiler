//! User configuration (TOML).
//!
//! ```toml
//! preset = "fd"          # or "vim"
//! show_hidden = false
//! delete_to_trash = true # false: "delete" removes files for good
//!
//! [keys]                 # override bindings per action
//! quit = ["q", "Ctrl+q"]
//! copy = "F5"            # a single string is fine too
//! make_dir = []          # unbind
//! ```

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::action::Action;
use crate::keymap::{KeyChord, Keymap, Preset};

#[derive(Debug, Clone)]
pub struct Config {
    pub keymap: Keymap,
    pub show_hidden: bool,
    pub delete_to_trash: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            keymap: Keymap::from_preset(Preset::default()),
            show_hidden: false,
            delete_to_trash: true,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    preset: Option<String>,
    show_hidden: Option<bool>,
    delete_to_trash: Option<bool>,
    #[serde(default)]
    keys: BTreeMap<String, OneOrMany>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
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
        Ok(Config {
            keymap,
            show_hidden: raw.show_hidden.unwrap_or(false),
            delete_to_trash: raw.delete_to_trash.unwrap_or(true),
        })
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
