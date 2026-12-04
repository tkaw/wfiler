//! Display language of the messages (English or Japanese).
//!
//! Deliberately small: no message catalogs or runtime files. Each text is
//! written in both languages where it is used, either as a [`Text`]
//! constant or with the [`tr!`](crate::tr) macro for messages that take
//! values. Key names and short labels may stay in English; what matters is
//! that the explanations are readable.
//!
//! Every function that produces text takes the [`Lang`] explicitly, so the
//! core has no global state and a GUI front end can use the same texts.

use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Lang {
    #[default]
    En,
    Ja,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::En, Lang::Ja];

    /// The name used in the config file.
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Ja => "ja",
        }
    }

    /// The language of a locale name such as `ja_JP.UTF-8` (POSIX) or
    /// `ja-JP` (BCP 47, Windows). Anything but Japanese is English.
    pub fn from_locale(locale: &str) -> Lang {
        let lang = locale
            .split(['_', '-', '.', '@'])
            .next()
            .unwrap_or_default();
        if lang.eq_ignore_ascii_case("ja") {
            Lang::Ja
        } else {
            Lang::En
        }
    }

    /// The user's language as the OS reports it: `LANGUAGE`, `LC_ALL`,
    /// `LC_MESSAGES` or `LANG` on Linux, the display language on Windows.
    /// English when it cannot be told.
    pub fn detect() -> Lang {
        sys_locale::get_locale()
            .map(|l| Lang::from_locale(&l))
            .unwrap_or_default()
    }

    /// `en` or `ja`, whichever is this language.
    pub fn pick<'a>(self, en: &'a str, ja: &'a str) -> &'a str {
        match self {
            Lang::En => en,
            Lang::Ja => ja,
        }
    }
}

impl fmt::Display for Lang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl FromStr for Lang {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "en" | "english" => Ok(Lang::En),
            "ja" | "japanese" => Ok(Lang::Ja),
            _ => Err(format!("unknown language {s:?} (available: auto, en, ja)")),
        }
    }
}

/// A fixed text in every language, for tables of labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Text {
    pub en: &'static str,
    pub ja: &'static str,
}

impl Text {
    pub const fn new(en: &'static str, ja: &'static str) -> Self {
        Text { en, ja }
    }

    pub fn get(self, lang: Lang) -> &'static str {
        lang.pick(self.en, self.ja)
    }
}

/// A formatted message in the given language:
/// `tr!(lang, "Copied {n} items", "{n} 個コピーしました")`.
///
/// Both strings take the same `format!` arguments (named captures or
/// trailing arguments).
#[macro_export]
macro_rules! tr {
    ($lang:expr, $en:literal, $ja:literal $(, $arg:expr)* $(,)?) => {
        match $lang {
            $crate::Lang::En => format!($en $(, $arg)*),
            $crate::Lang::Ja => format!($ja $(, $arg)*),
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locales() {
        for l in ["ja_JP.UTF-8", "ja-JP", "ja", "JA_jp", "ja_JP.eucJP@x"] {
            assert_eq!(Lang::from_locale(l), Lang::Ja, "{l}");
        }
        for l in ["en_US.UTF-8", "C", "POSIX", "C.UTF-8", "de-DE", "", "jav"] {
            assert_eq!(Lang::from_locale(l), Lang::En, "{l}");
        }
    }

    #[test]
    fn names_and_macro() {
        for l in Lang::ALL {
            assert_eq!(l.code().parse::<Lang>().unwrap(), l);
        }
        assert!("fr".parse::<Lang>().is_err());
        let n = 3;
        assert_eq!(tr!(Lang::En, "{n} items", "{n} 個"), "3 items");
        assert_eq!(tr!(Lang::Ja, "{} items", "{} 個", n + 1), "4 個");
        assert_eq!(Text::new("Yes", "はい").get(Lang::Ja), "はい");
    }
}
