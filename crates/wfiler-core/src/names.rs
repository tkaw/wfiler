//! Checks for names the user types (rename, make directory).
//!
//! Besides staying inside the current directory, names must not do
//! something other than what they look like. On Windows that rules out:
//!
//! - `C:foo`: a drive-relative path, which lands in whatever the current
//!   directory of drive C: happens to be.
//! - `name:stream`: an alternate data stream, hidden from most tools.
//! - Reserved device names (`CON`, `NUL`, `COM1`, `LPT1`, ... also with an
//!   extension, like `nul.txt`), which open a device instead of a file.
//! - A trailing dot or space, which Windows silently drops, so the file
//!   gets a different name than the one typed (and some tools then cannot
//!   open or delete it).
//! - `< > " | ? *`, which Windows does not allow.
//!
//! Control characters (C0, DEL and C1) are refused everywhere: they make
//! names that are hard to see, type, or handle safely in scripts. So are
//! the invisible and text-direction characters that wfiler itself warns
//! about in names (see [`crate::sanitize`]): a right-to-left override makes
//! `xfdp.exe` look like `xexe.pdf`. Characters that ordinary text needs
//! (an emoji's zero-width joiner, a variation selector after a kanji) are
//! allowed, as they are shown as is.

use std::fmt;
use std::io;

use crate::lang::Lang;
use crate::tr;

/// Why a typed name was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameProblem {
    Empty,
    /// A path separator in a name that must be a single component.
    Separator(char),
    /// Absolute, rooted, or going up with `..`.
    Outside,
    /// Starts with a drive letter, like `C:foo` (Windows).
    Drive(String),
    /// Contains `:`, which names an alternate data stream (Windows).
    Stream,
    /// A character Windows does not allow in names.
    BadChar(char),
    /// A control character (C0 U+0000-U+001F, DEL U+007F, C1 U+0080-U+009F).
    Control,
    /// An invisible or text-direction character, which would make the
    /// name look different from what it is. Holds the name as shown.
    Hidden(String),
    /// A reserved device name such as `CON` or `nul.txt` (Windows). Holds
    /// the reserved part.
    Reserved(String),
    /// A component ending in a dot or space (Windows). Holds the component.
    Trailing(String),
}

impl NameProblem {
    /// A short explanation for the user.
    pub fn message(&self, lang: Lang) -> String {
        match self {
            NameProblem::Empty => lang.pick("The name is empty", "名前が空です").into(),
            NameProblem::Separator(c) => tr!(
                lang,
                "A name cannot contain the path separator \"{c}\"",
                "名前にパス区切り「{c}」は使えません"
            ),
            NameProblem::Outside => lang
                .pick(
                    "The name must stay inside the current folder",
                    "今のフォルダの外を指す名前は使えません",
                )
                .into(),
            NameProblem::Drive(d) => tr!(
                lang,
                "\"{d}\" at the start is a drive on Windows and would put it somewhere else",
                "先頭の「{d}」は Windows ではドライブ指定になり、別の場所に作られてしまいます"
            ),
            NameProblem::Stream => lang
                .pick(
                    "\":\" would make a hidden data stream on Windows, not a normal file",
                    "「:」は Windows では隠れたデータ（代替データストリーム）になるため使えません",
                )
                .into(),
            NameProblem::BadChar(c) => tr!(
                lang,
                "\"{c}\" cannot be used in names on Windows",
                "「{c}」は Windows の名前に使えません"
            ),
            NameProblem::Control => lang
                .pick(
                    "The name contains a control character",
                    "名前に制御文字が含まれています",
                )
                .into(),
            NameProblem::Hidden(shown) => tr!(
                lang,
                "The name contains invisible or text-direction characters ({shown}), so it would not look like what it is",
                "名前に見えない文字や文字方向の制御文字があり（{shown}）、見た目と実際の名前が違ってしまいます"
            ),
            NameProblem::Reserved(r) => tr!(
                lang,
                "\"{r}\" is a reserved device name on Windows, also with an extension",
                "「{r}」は Windows の予約デバイス名です（拡張子を付けても使えません）"
            ),
            NameProblem::Trailing(p) => tr!(
                lang,
                "Windows drops a trailing dot or space, so \"{p}\" would get another name",
                "末尾のドット・空白は Windows で消されるため、「{p}」は別の名前になってしまいます"
            ),
        }
    }
}

impl fmt::Display for NameProblem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message(Lang::En))
    }
}

impl std::error::Error for NameProblem {}

impl From<NameProblem> for io::Error {
    fn from(p: NameProblem) -> Self {
        io::Error::new(io::ErrorKind::InvalidInput, p)
    }
}

/// Check a name typed by the user, with the rules of this OS.
/// `allow_nested` permits `a/b` (make directory).
pub fn check(name: &str, allow_nested: bool) -> Result<(), NameProblem> {
    check_for(name, allow_nested, cfg!(windows))
}

/// [`check`] with the Windows rules turned on or off, for tests.
pub fn check_for(name: &str, allow_nested: bool, windows: bool) -> Result<(), NameProblem> {
    if name.trim().is_empty() {
        return Err(NameProblem::Empty);
    }
    // C1 controls too: some terminals obey them (U+009B is CSI).
    if name.chars().any(char::is_control) {
        return Err(NameProblem::Control);
    }
    if crate::sanitize::is_suspicious(name) {
        return Err(NameProblem::Hidden(
            crate::sanitize::sanitize(name).into_owned(),
        ));
    }
    let is_sep = |c: char| c == '/' || (windows && c == '\\');
    if windows {
        let mut chars = name.chars();
        if let (Some(d), Some(':')) = (chars.next(), chars.next()) {
            if d.is_ascii_alphabetic() {
                return Err(NameProblem::Drive(format!("{d}:")));
            }
        }
    }
    if name.starts_with(is_sep) || name.split(is_sep).any(|p| p == "..") {
        return Err(NameProblem::Outside);
    }
    if let Some(c) = name.chars().find(|&c| is_sep(c)) {
        if !allow_nested {
            return Err(NameProblem::Separator(c));
        }
    }
    if !windows {
        return Ok(());
    }
    if name.contains(':') {
        return Err(NameProblem::Stream);
    }
    if let Some(c) = name
        .chars()
        .find(|c| matches!(c, '<' | '>' | '"' | '|' | '?' | '*'))
    {
        return Err(NameProblem::BadChar(c));
    }
    for part in name.split(is_sep).filter(|p| !p.is_empty() && *p != ".") {
        if let Some(r) = reserved(part) {
            return Err(NameProblem::Reserved(r.to_string()));
        }
        if part.ends_with(['.', ' ']) {
            return Err(NameProblem::Trailing(part.to_string()));
        }
    }
    Ok(())
}

/// The reserved device name `part` stands for, if any. Windows ignores
/// the extension and spaces before it: `nul.txt` and `CON .log` are
/// devices too.
fn reserved(part: &str) -> Option<&str> {
    let stem = part.split('.').next().unwrap_or(part).trim_end_matches(' ');
    let upper = stem.to_uppercase();
    let device = match upper.as_str() {
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" => true,
        _ => ["COM", "LPT"].iter().any(|p| {
            upper.strip_prefix(p).is_some_and(|n| {
                let mut c = n.chars();
                matches!(
                    (c.next(), c.next()),
                    (Some('0'..='9' | '¹' | '²' | '³'), None)
                )
            })
        }),
    };
    device.then_some(stem)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(name: &str) -> Result<(), NameProblem> {
        check_for(name, false, true)
    }

    fn unix(name: &str) -> Result<(), NameProblem> {
        check_for(name, false, false)
    }

    #[test]
    fn ordinary_names_pass_everywhere() {
        for n in [
            "a.txt",
            "report 2026.pdf",
            ".gitignore",
            "日本語.md",
            "console.log",
            "nullable",
            "COM10",
            "LPTX",
            "con-fig",
            " leading space",
            "a..b",
            "x.y.z",
        ] {
            assert_eq!(win(n), Ok(()), "{n}");
            assert_eq!(unix(n), Ok(()), "{n}");
        }
    }

    #[test]
    fn empty_control_and_escapes() {
        assert_eq!(win(""), Err(NameProblem::Empty));
        assert_eq!(unix("   "), Err(NameProblem::Empty));
        assert_eq!(unix("a\nb"), Err(NameProblem::Control));
        assert_eq!(win("a\u{7f}"), Err(NameProblem::Control));
        // C1 controls: NEL, and CSI that some terminals obey like ESC [.
        assert_eq!(unix("a\u{85}b"), Err(NameProblem::Control));
        assert_eq!(win("a\u{9b}31m"), Err(NameProblem::Control));
        // Invisible and text-direction characters, shown as stand-ins.
        assert_eq!(
            unix("x\u{202E}fdp.exe"),
            Err(NameProblem::Hidden("x<U+202E>fdp.exe".into()))
        );
        for n in [
            "a\u{200B}b",
            "\u{FEFF}a",
            "a\u{2066}b\u{2069}",
            "a\u{E0041}",
            "a\u{AD}b",
        ] {
            assert!(matches!(win(n), Err(NameProblem::Hidden(_))), "{n:?}");
        }
        // What ordinary text needs is still fine.
        for n in [
            "家族👨\u{200D}👩\u{200D}👧.txt",
            "葛\u{E0100}城.md",
            "❤\u{FE0F}.txt",
            "報告書.txt",
        ] {
            assert_eq!(unix(n), Ok(()), "{n:?}");
        }
        // Neighbours of the C1 range are ordinary letters.
        assert_eq!(unix("caf\u{e9}\u{a0}x"), Ok(()));
        assert_eq!(unix("../x"), Err(NameProblem::Outside));
        assert_eq!(unix("/etc"), Err(NameProblem::Outside));
        assert_eq!(win("\\Windows"), Err(NameProblem::Outside));
        assert_eq!(win("a\\..\\..\\x"), Err(NameProblem::Outside));
        assert_eq!(unix("a/b"), Err(NameProblem::Separator('/')));
        assert_eq!(win("a\\b"), Err(NameProblem::Separator('\\')));
        // A backslash is an ordinary character on Unix.
        assert_eq!(unix("a\\b"), Ok(()));
        assert_eq!(check_for("a/b", true, false), Ok(()));
        assert_eq!(check_for("a\\b", true, true), Ok(()));
        assert_eq!(
            check_for("a/../../b", true, true),
            Err(NameProblem::Outside)
        );
    }

    #[test]
    fn windows_drives_and_streams() {
        assert_eq!(win("C:foo"), Err(NameProblem::Drive("C:".into())));
        assert_eq!(win("z:"), Err(NameProblem::Drive("z:".into())));
        assert_eq!(
            check_for("C:\\x", true, true),
            Err(NameProblem::Drive("C:".into()))
        );
        assert_eq!(win("file.txt:hidden"), Err(NameProblem::Stream));
        assert_eq!(win("ab::$DATA"), Err(NameProblem::Stream));
        // Colons are fine on Unix ("12:30 notes.txt").
        assert_eq!(unix("C:foo"), Ok(()));
        assert_eq!(unix("12:30 notes.txt"), Ok(()));
    }

    #[test]
    fn windows_bad_chars() {
        for c in ['<', '>', '"', '|', '?', '*'] {
            assert_eq!(win(&format!("a{c}b")), Err(NameProblem::BadChar(c)));
            assert_eq!(unix(&format!("a{c}b")), Ok(()));
        }
    }

    #[test]
    fn windows_reserved_names() {
        for (n, r) in [
            ("CON", "CON"),
            ("con", "con"),
            ("Nul", "Nul"),
            ("nul.txt", "nul"),
            ("aux.tar.gz", "aux"),
            ("PRN", "PRN"),
            ("COM1", "COM1"),
            ("com9.log", "com9"),
            ("COM0", "COM0"),
            ("LPT3", "LPT3"),
            ("lpt¹", "lpt¹"),
            ("CON .txt", "CON"),
            ("conin$", "conin$"),
            ("CONOUT$.x", "CONOUT$"),
        ] {
            assert_eq!(win(n), Err(NameProblem::Reserved(r.into())), "{n}");
            assert_eq!(unix(n), Ok(()), "{n}");
        }
        assert_eq!(
            check_for("ok/NUL/x", true, true),
            Err(NameProblem::Reserved("NUL".into()))
        );
    }

    #[test]
    fn windows_trailing_dot_or_space() {
        assert_eq!(win("a."), Err(NameProblem::Trailing("a.".into())));
        assert_eq!(win("a "), Err(NameProblem::Trailing("a ".into())));
        assert_eq!(
            win("a.txt. ."),
            Err(NameProblem::Trailing("a.txt. .".into()))
        );
        assert_eq!(
            check_for("dir./b", true, true),
            Err(NameProblem::Trailing("dir.".into()))
        );
        assert_eq!(check_for("a/./b", true, true), Ok(()));
        assert_eq!(check_for("a//b", true, true), Ok(()));
        assert_eq!(unix("a."), Ok(()));
        assert_eq!(unix("a "), Ok(()));
    }

    #[test]
    fn messages_in_both_languages() {
        let all = [
            NameProblem::Empty,
            NameProblem::Separator('/'),
            NameProblem::Outside,
            NameProblem::Drive("C:".into()),
            NameProblem::Stream,
            NameProblem::BadChar('?'),
            NameProblem::Control,
            NameProblem::Reserved("CON".into()),
            NameProblem::Trailing("a.".into()),
        ];
        for p in all {
            let en = p.message(Lang::En);
            let ja = p.message(Lang::Ja);
            assert!(!en.is_empty() && en != ja, "{p:?}");
            assert!(en.is_ascii(), "{p:?}");
        }
        let e: io::Error = NameProblem::Stream.into();
        assert_eq!(e.kind(), io::ErrorKind::InvalidInput);
    }
}
