//! Front-end independent key notation and key → action mapping.
//!
//! Keys are written as strings such as `"c"`, `"C"`, `"Enter"`, `"Ctrl+q"`,
//! `"Alt+Left"`, `"F5"` or `"Space"`. Letters are case-sensitive: `"C"` means
//! Shift+c. Modifier names (`Ctrl`, `Alt`, `Shift`) are case-insensitive.

use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;

use crate::action::Action;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Char(char),
    Enter,
    Backspace,
    Tab,
    BackTab,
    Esc,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    F(u8),
}

/// A key plus modifiers.
///
/// For [`Key::Char`] the Shift state is carried by the character itself
/// (`'C'` vs `'c'`), so `shift` is always `false` for character keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyChord {
    pub key: Key,
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
}

impl KeyChord {
    pub const fn plain(key: Key) -> Self {
        KeyChord {
            key,
            ctrl: false,
            alt: false,
            shift: false,
        }
    }

    /// Build a chord, normalizing Shift for character keys.
    pub fn new(key: Key, ctrl: bool, alt: bool, shift: bool) -> Self {
        let (key, shift) = match key {
            Key::Char(c) if shift => (Key::Char(c.to_uppercase().next().unwrap_or(c)), false),
            Key::Char(_) => (key, false),
            _ => (key, shift),
        };
        KeyChord {
            key,
            ctrl,
            alt,
            shift,
        }
    }
}

const NAMED: &[(&str, Key)] = &[
    ("enter", Key::Enter),
    ("return", Key::Enter),
    ("backspace", Key::Backspace),
    ("bs", Key::Backspace),
    ("tab", Key::Tab),
    ("backtab", Key::BackTab),
    ("esc", Key::Esc),
    ("escape", Key::Esc),
    ("up", Key::Up),
    ("down", Key::Down),
    ("left", Key::Left),
    ("right", Key::Right),
    ("home", Key::Home),
    ("end", Key::End),
    ("pageup", Key::PageUp),
    ("pgup", Key::PageUp),
    ("pagedown", Key::PageDown),
    ("pgdn", Key::PageDown),
    ("insert", Key::Insert),
    ("ins", Key::Insert),
    ("delete", Key::Delete),
    ("del", Key::Delete),
    ("space", Key::Char(' ')),
];

impl FromStr for KeyChord {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let (mut ctrl, mut alt, mut shift) = (false, false, false);
        let mut rest = s;
        // Peel off "Mod+" prefixes; a trailing "+" (as in "Ctrl++") is the key.
        while let Some(idx) = rest.find('+') {
            if idx == 0 {
                break;
            }
            let (m, tail) = (&rest[..idx], &rest[idx + 1..]);
            match m.to_ascii_lowercase().as_str() {
                "ctrl" | "control" if !tail.is_empty() => ctrl = true,
                "alt" | "meta" if !tail.is_empty() => alt = true,
                "shift" if !tail.is_empty() => shift = true,
                _ => return Err(format!("unknown modifier {m:?} in key {s:?}")),
            }
            rest = tail;
        }
        if rest.is_empty() {
            return Err(format!("empty key in {s:?}"));
        }
        let mut chars = rest.chars();
        let key = match (chars.next(), chars.next()) {
            (Some(c), None) => Key::Char(c),
            _ => {
                let lower = rest.to_ascii_lowercase();
                if let Some((_, k)) = NAMED.iter().find(|(n, _)| *n == lower) {
                    *k
                } else if let Some(n) = lower.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
                    if (1..=24).contains(&n) {
                        Key::F(n)
                    } else {
                        return Err(format!("function key out of range in {s:?}"));
                    }
                } else {
                    return Err(format!("unknown key {rest:?} in {s:?}"));
                }
            }
        };
        Ok(KeyChord::new(key, ctrl, alt, shift))
    }
}

impl fmt::Display for KeyChord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.alt {
            f.write_str("Alt+")?;
        }
        if self.shift {
            f.write_str("Shift+")?;
        }
        match self.key {
            Key::Char(' ') => f.write_str("Space"),
            Key::Char(c) => write!(f, "{c}"),
            Key::F(n) => write!(f, "F{n}"),
            k => write!(f, "{k:?}"),
        }
    }
}

/// Built-in key binding sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Preset {
    /// FD / AFX style: one-letter commands that run immediately.
    #[default]
    Fd,
    /// Vim-like movement (hjkl, gg/G as g/G) on top of the same commands.
    Vim,
}

impl FromStr for Preset {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "fd" | "default" => Ok(Preset::Fd),
            "vim" => Ok(Preset::Vim),
            _ => Err(format!("unknown preset {s:?} (available: fd, vim)")),
        }
    }
}

impl Preset {
    fn bindings(self) -> &'static [(&'static str, Action)] {
        use Action::*;
        match self {
            Preset::Fd => &[
                ("Up", CursorUp),
                ("Down", CursorDown),
                ("PageUp", PageUp),
                ("PageDown", PageDown),
                ("Home", CursorTop),
                ("End", CursorBottom),
                ("Enter", Open),
                ("Right", Enter),
                ("e", Edit),
                ("F4", Edit),
                ("Backspace", Parent),
                ("Left", Parent),
                ("Alt+Left", HistoryBack),
                ("[", HistoryBack),
                ("Alt+Right", HistoryForward),
                ("]", HistoryForward),
                ("h", RecentDirs),
                ("z", JumpDirs),
                ("b", Bookmarks),
                ("B", AddBookmark),
                ("1", GoBookmark(1)),
                ("2", GoBookmark(2)),
                ("3", GoBookmark(3)),
                ("4", GoBookmark(4)),
                ("5", GoBookmark(5)),
                ("6", GoBookmark(6)),
                ("7", GoBookmark(7)),
                ("8", GoBookmark(8)),
                ("9", GoBookmark(9)),
                ("Tab", SwitchPane),
                ("o", SyncOtherPane),
                ("O", SyncFromOtherPane),
                ("w", SwapPanes),
                ("C", Compare),
                ("Space", ToggleMark),
                ("a", MarkAll),
                (".", ToggleHidden),
                ("Ctrl+r", Refresh),
                ("F5", Refresh),
                ("/", Search),
                ("n", SearchNext),
                ("N", SearchPrev),
                ("f", Filter),
                ("g", Grep),
                ("s", Sort),
                ("c", Copy),
                ("m", Move),
                ("d", Delete),
                ("Delete", Delete),
                ("D", DeletePermanently),
                ("Shift+Delete", DeletePermanently),
                ("r", Rename),
                ("k", MakeDir),
                ("u", Undo),
                ("Ctrl+z", Undo),
                ("Esc", CancelJob),
                ("v", TogglePreview),
                ("F3", TogglePreview),
                ("J", PreviewDown),
                ("Shift+Down", PreviewDown),
                ("K", PreviewUp),
                ("Shift+Up", PreviewUp),
                ("Shift+PageDown", PreviewPageDown),
                ("Shift+PageUp", PreviewPageUp),
                ("}", PreviewNextFinding),
                ("{", PreviewPrevFinding),
                ("i", Properties),
                ("?", Help),
                ("F1", Help),
                ("q", Quit),
            ],
            Preset::Vim => &[
                ("k", CursorUp),
                ("Up", CursorUp),
                ("j", CursorDown),
                ("Down", CursorDown),
                ("Ctrl+b", PageUp),
                ("PageUp", PageUp),
                ("Ctrl+f", PageDown),
                ("PageDown", PageDown),
                ("g", CursorTop),
                ("G", CursorBottom),
                ("l", Enter),
                ("Enter", Open),
                ("Right", Enter),
                ("e", Edit),
                ("F4", Edit),
                ("h", Parent),
                ("Left", Parent),
                ("Backspace", Parent),
                ("Ctrl+o", HistoryBack),
                ("Alt+Left", HistoryBack),
                ("[", HistoryBack),
                ("Alt+Right", HistoryForward),
                ("]", HistoryForward),
                ("H", RecentDirs),
                ("Z", JumpDirs),
                ("b", Bookmarks),
                ("B", AddBookmark),
                ("1", GoBookmark(1)),
                ("2", GoBookmark(2)),
                ("3", GoBookmark(3)),
                ("4", GoBookmark(4)),
                ("5", GoBookmark(5)),
                ("6", GoBookmark(6)),
                ("7", GoBookmark(7)),
                ("8", GoBookmark(8)),
                ("9", GoBookmark(9)),
                ("Tab", SwitchPane),
                ("=", SyncOtherPane),
                ("O", SyncFromOtherPane),
                ("w", SwapPanes),
                ("C", Compare),
                ("Space", ToggleMark),
                ("v", ToggleMark),
                ("V", MarkAll),
                ("z", ToggleHidden),
                ("Ctrl+r", Refresh),
                ("/", Search),
                ("n", SearchNext),
                ("N", SearchPrev),
                ("f", Filter),
                ("Ctrl+g", Grep),
                ("s", Sort),
                ("y", Copy),
                ("p", Move),
                ("D", Delete),
                ("Delete", Delete),
                ("X", DeletePermanently),
                ("Shift+Delete", DeletePermanently),
                ("r", Rename),
                ("K", MakeDir),
                ("u", Undo),
                ("Esc", CancelJob),
                ("P", TogglePreview),
                ("F3", TogglePreview),
                ("Ctrl+e", PreviewDown),
                ("Shift+Down", PreviewDown),
                ("Ctrl+y", PreviewUp),
                ("Shift+Up", PreviewUp),
                ("Ctrl+d", PreviewPageDown),
                ("Shift+PageDown", PreviewPageDown),
                ("Ctrl+u", PreviewPageUp),
                ("Shift+PageUp", PreviewPageUp),
                ("}", PreviewNextFinding),
                ("{", PreviewPrevFinding),
                ("i", Properties),
                ("?", Help),
                ("F1", Help),
                ("q", Quit),
            ],
        }
    }
}

/// Key → action table.
#[derive(Debug, Clone, Default)]
pub struct Keymap {
    map: HashMap<KeyChord, Action>,
}

impl Keymap {
    pub fn from_preset(preset: Preset) -> Self {
        let mut km = Keymap::default();
        for (key, action) in preset.bindings() {
            let chord = key.parse().expect("preset keys are valid");
            km.map.insert(chord, *action);
        }
        km
    }

    pub fn get(&self, chord: &KeyChord) -> Option<Action> {
        self.map.get(chord).copied()
    }

    /// Replace every binding of `action` with `keys` (an empty slice unbinds it).
    pub fn rebind(&mut self, action: Action, keys: &[KeyChord]) {
        self.map.retain(|_, a| *a != action);
        for k in keys {
            self.map.insert(*k, action);
        }
    }

    /// Keys bound to `action`, sorted for stable display.
    pub fn keys_for(&self, action: Action) -> Vec<KeyChord> {
        let mut keys: Vec<_> = self
            .map
            .iter()
            .filter(|(_, a)| **a == action)
            .map(|(k, _)| *k)
            .collect();
        keys.sort_by_key(|k| {
            let s = k.to_string();
            (s.chars().count(), s)
        });
        keys
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chord(s: &str) -> KeyChord {
        s.parse().unwrap()
    }

    #[test]
    fn parses_keys() {
        assert_eq!(chord("c"), KeyChord::plain(Key::Char('c')));
        assert_eq!(chord("Shift+c"), KeyChord::plain(Key::Char('C')));
        assert_eq!(chord("Space"), KeyChord::plain(Key::Char(' ')));
        assert_eq!(chord("F5"), KeyChord::plain(Key::F(5)));
        assert_eq!(chord("+"), KeyChord::plain(Key::Char('+')));
        let c = chord("ctrl+Alt+Left");
        assert!(c.ctrl && c.alt && !c.shift);
        assert_eq!(c.key, Key::Left);
        let c = chord("Ctrl++");
        assert!(c.ctrl);
        assert_eq!(c.key, Key::Char('+'));
        assert!("Hyper+x".parse::<KeyChord>().is_err());
        assert!("Nope".parse::<KeyChord>().is_err());
        assert!("F99".parse::<KeyChord>().is_err());
    }

    #[test]
    fn display_round_trips() {
        for s in ["c", "C", "Space", "Ctrl+q", "Alt+Enter", "Shift+Tab", "F12"] {
            let c = chord(s);
            assert_eq!(c.to_string().parse::<KeyChord>().unwrap(), c, "{s}");
        }
    }

    #[test]
    fn presets_are_valid_and_complete() {
        for preset in [Preset::Fd, Preset::Vim] {
            let km = Keymap::from_preset(preset);
            for (action, name) in Action::ALL {
                assert!(!km.keys_for(*action).is_empty(), "{preset:?} misses {name}");
            }
        }
    }

    #[test]
    fn fd_defaults() {
        let km = Keymap::from_preset(Preset::Fd);
        assert_eq!(km.get(&chord("c")), Some(Action::Copy));
        assert_eq!(km.get(&chord("m")), Some(Action::Move));
        assert_eq!(km.get(&chord("d")), Some(Action::Delete));
        assert_eq!(km.get(&chord("q")), Some(Action::Quit));
        assert_eq!(km.get(&chord("Enter")), Some(Action::Open));
        assert_eq!(km.get(&chord("Right")), Some(Action::Enter));
        assert_eq!(km.get(&chord("e")), Some(Action::Edit));
        assert_eq!(km.get(&chord("Backspace")), Some(Action::Parent));
        assert_eq!(km.get(&chord("Tab")), Some(Action::SwitchPane));
        assert_eq!(km.get(&chord("/")), Some(Action::Search));
        assert_eq!(km.get(&chord("n")), Some(Action::SearchNext));
        assert_eq!(km.get(&chord("N")), Some(Action::SearchPrev));
        assert_eq!(km.get(&chord("f")), Some(Action::Filter));
        assert_eq!(km.get(&chord("s")), Some(Action::Sort));
        assert_eq!(km.get(&chord("b")), Some(Action::Bookmarks));
        assert_eq!(km.get(&chord("B")), Some(Action::AddBookmark));
        assert_eq!(km.get(&chord("1")), Some(Action::GoBookmark(1)));
        assert_eq!(km.get(&chord("9")), Some(Action::GoBookmark(9)));
        assert_eq!(km.get(&chord("0")), None);
    }

    #[test]
    fn presets_have_no_duplicate_keys() {
        for preset in [Preset::Fd, Preset::Vim] {
            let mut seen = std::collections::HashSet::new();
            for (key, _) in preset.bindings() {
                let c: KeyChord = key.parse().unwrap();
                assert!(seen.insert(c), "{preset:?}: {key} bound twice");
            }
        }
    }

    /// The command tables in KEY-2 of the specification list every
    /// command once, with exactly the keys each preset gives it.
    #[test]
    fn spec_lists_every_command_with_its_keys() {
        const SPECS: [(&str, &str); 2] = [
            ("SPEC.md", include_str!("../../../docs/SPEC.md")),
            ("SPEC.ja.md", include_str!("../../../docs/SPEC.ja.md")),
        ];
        let presets = [
            Keymap::from_preset(Preset::Fd),
            Keymap::from_preset(Preset::Vim),
        ];
        for (file, spec) in SPECS {
            let section = spec
                .split("\n### ")
                .find(|s| s.starts_with("KEY-2 "))
                .unwrap_or_else(|| panic!("{file}: no KEY-2 section"));
            let mut listed = Vec::new();
            for line in section.lines().filter(|l| l.starts_with("| `")) {
                let cells: Vec<&str> = line.split(" | ").collect();
                let name = cells[0].trim_start_matches("| ").trim_matches('`');
                let action: Action = name.parse().unwrap_or_else(|e| panic!("{file}: {e}"));
                for (keymap, cell) in presets.iter().zip(&cells[1..3]) {
                    let mut written: Vec<String> = cell
                        .split(", ")
                        .filter(|k| *k != "\u{2014}")
                        .map(|k| k.trim_matches('`').to_string())
                        .collect();
                    let mut actual: Vec<String> = keymap
                        .keys_for(action)
                        .iter()
                        .map(|k| k.to_string())
                        .collect();
                    written.sort();
                    actual.sort();
                    assert_eq!(written, actual, "{file}: keys of {name}");
                }
                listed.push(action);
            }
            for (action, name) in Action::ALL {
                let n = listed.iter().filter(|a| *a == action).count();
                assert_eq!(n, 1, "{file}: {name} is listed {n} times");
            }
        }
    }

    #[test]
    fn rebind_replaces_old_keys() {
        let mut km = Keymap::from_preset(Preset::Fd);
        km.rebind(Action::Quit, &[chord("Ctrl+q")]);
        assert_eq!(km.get(&chord("q")), None);
        assert_eq!(km.get(&chord("Ctrl+q")), Some(Action::Quit));
    }
}
