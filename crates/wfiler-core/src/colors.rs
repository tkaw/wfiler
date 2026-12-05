//! Colors of names in the lists, set in the `[colors]` table of the config
//! file.
//!
//! The core knows nothing about terminals, so a color here is only a name
//! (one of the 16 standard terminal colors), a 256-color index, or an RGB
//! value; the front end turns it into its own color type.
//!
//! The 16 standard colors are drawn by the terminal's own scheme, so they
//! follow a light or dark background. The defaults use only those. Plain
//! blue is dark in many schemes (the Windows console's Campbell: `#0037DA`),
//! so folders default to the bright blue instead.

use std::fmt;
use std::str::FromStr;

/// One color.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    /// The terminal's default text color.
    Default,
    /// One of the 16 standard terminal colors.
    Named(Named),
    /// An entry of the 256-color palette (`0` to `255`).
    Indexed(u8),
    /// A 24-bit color (`#rrggbb`). Terminals without true color show the
    /// nearest color they have, or none.
    Rgb(u8, u8, u8),
}

/// The 16 standard terminal colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Named {
    Black,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    Gray,
    DarkGray,
    LightRed,
    LightGreen,
    LightYellow,
    LightBlue,
    LightMagenta,
    LightCyan,
    White,
}

const NAMES: [(&str, Named); 16] = [
    ("black", Named::Black),
    ("red", Named::Red),
    ("green", Named::Green),
    ("yellow", Named::Yellow),
    ("blue", Named::Blue),
    ("magenta", Named::Magenta),
    ("cyan", Named::Cyan),
    ("gray", Named::Gray),
    ("darkgray", Named::DarkGray),
    ("lightred", Named::LightRed),
    ("lightgreen", Named::LightGreen),
    ("lightyellow", Named::LightYellow),
    ("lightblue", Named::LightBlue),
    ("lightmagenta", Named::LightMagenta),
    ("lightcyan", Named::LightCyan),
    ("white", Named::White),
];

impl FromStr for Color {
    type Err = String;

    /// `"lightblue"`, `"light-blue"`, `"Light Blue"`, `"bright_blue"`,
    /// `"default"`, `"75"` (256-color index) or `"#5fafff"`.
    fn from_str(s: &str) -> Result<Self, String> {
        let t = s.trim();
        if let Some(hex) = t.strip_prefix('#') {
            let ok = hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit());
            if !ok {
                return Err(format!("color \"{s}\": write RGB as #rrggbb"));
            }
            let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap();
            return Ok(Color::Rgb(byte(0), byte(2), byte(4)));
        }
        if !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()) {
            return t
                .parse::<u8>()
                .map(Color::Indexed)
                .map_err(|_| format!("color \"{s}\": an index is 0 to 255"));
        }
        let key: String = t
            .chars()
            .filter(|c| !matches!(c, ' ' | '-' | '_'))
            .flat_map(char::to_lowercase)
            .collect();
        let key = match key.strip_prefix("bright") {
            Some(rest) => format!("light{rest}"),
            None => key,
        };
        let key = match key.as_str() {
            "grey" => "gray",
            "darkgrey" => "darkgray",
            k => k,
        };
        if key == "default" || key == "reset" {
            return Ok(Color::Default);
        }
        NAMES
            .iter()
            .find(|(n, _)| *n == key)
            .map(|(_, c)| Color::Named(*c))
            .ok_or_else(|| {
                format!(
                    "unknown color \"{s}\" (a name such as lightblue, default, \
                     a 256-color index or #rrggbb)"
                )
            })
    }
}

impl fmt::Display for Color {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Color::Default => f.write_str("default"),
            Color::Named(n) => {
                let name = NAMES.iter().find(|(_, c)| c == n).unwrap().0;
                f.write_str(name)
            }
            Color::Indexed(i) => write!(f, "{i}"),
            Color::Rgb(r, g, b) => write!(f, "#{r:02x}{g:02x}{b:02x}"),
        }
    }
}

/// The colors of names in the file lists (and of folders in the recent,
/// bookmark and search result lists).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colors {
    /// Folders, also drawn bold.
    pub directory: Color,
    /// Symbolic links and junctions.
    pub symlink: Color,
    /// Hidden files.
    pub hidden: Color,
}

impl Default for Colors {
    fn default() -> Self {
        Colors {
            directory: Color::Named(Named::LightBlue),
            symlink: Color::Named(Named::Cyan),
            hidden: Color::Named(Named::DarkGray),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_names() {
        let blue = Color::Named(Named::LightBlue);
        for s in [
            "lightblue",
            "LightBlue",
            "light-blue",
            "Light Blue",
            "bright_blue",
        ] {
            assert_eq!(s.parse::<Color>(), Ok(blue), "{s}");
        }
        assert_eq!("grey".parse(), Ok(Color::Named(Named::Gray)));
        assert_eq!("dark-grey".parse(), Ok(Color::Named(Named::DarkGray)));
        assert_eq!("default".parse(), Ok(Color::Default));
        assert!("purple".parse::<Color>().is_err());
        assert!("".parse::<Color>().is_err());
    }

    #[test]
    fn parses_index_and_rgb() {
        assert_eq!("75".parse(), Ok(Color::Indexed(75)));
        assert!("256".parse::<Color>().is_err());
        assert_eq!("#5fAFff".parse(), Ok(Color::Rgb(0x5f, 0xaf, 0xff)));
        assert!("#5faff".parse::<Color>().is_err());
        assert!("#gggggg".parse::<Color>().is_err());
    }

    #[test]
    fn display_round_trips() {
        for s in ["lightblue", "default", "75", "#5fafff", "darkgray"] {
            assert_eq!(s.parse::<Color>().unwrap().to_string(), s);
        }
    }

    #[test]
    fn folders_default_to_bright_blue() {
        assert_eq!(Colors::default().directory, Color::Named(Named::LightBlue));
    }
}
