//! Safe display of file names and paths.
//!
//! A file name can hold characters that are dangerous or misleading on
//! screen: terminal escape sequences (`ESC [ 2 J` clears the screen,
//! others retitle the window or fake a prompt), C1 controls that some
//! terminals obey too, right-to-left overrides that make `fdp.exe` read as
//! `exe.pdf`, and invisible characters (zero-width spaces, "tag"
//! characters that only software reads) that hide text in a name.
//!
//! The functions here turn such characters into short visible stand-ins,
//! for display only. The real names on disk, and every file operation, are
//! left alone.
//!
//! - C0 controls and DEL become their Unicode "control pictures"
//!   (`ESC` → `␛`, newline → `␊`), one column wide.
//! - Other invisible or reordering characters become `<U+202E>`.
//! - Bytes that are not valid UTF-8 (Linux) become `<xFF>`, and lone
//!   UTF-16 surrogates (Windows) become `<U+D800>`.
//!
//! Characters that ordinary text needs are kept: a zero-width joiner
//! inside an emoji sequence or between letters of scripts that use it
//! (Devanagari, Arabic, ...), one variation selector after an emoji or a
//! kanji, and the tag letters of a subdivision flag. Japanese and other
//! wide text passes through unchanged.
//!
//! The output is never escaped again (`sanitize(sanitize(s)) ==
//! sanitize(s)`), so layers may apply it twice without harm.

use std::borrow::Cow;
use std::ffi::OsStr;
use std::path::Path;

/// `s` with every dangerous or invisible character replaced by a visible
/// stand-in. Borrowed when nothing needed replacing.
pub fn sanitize(s: &str) -> Cow<'_, str> {
    let chars: Vec<char> = s.chars().collect();
    let escapes = escapes(&chars);
    if escapes.iter().all(Option::is_none) {
        return Cow::Borrowed(s);
    }
    let mut out = String::with_capacity(s.len() + 8);
    for (c, e) in chars.iter().zip(&escapes) {
        match e {
            Some(e) => out.push_str(e),
            None => out.push(*c),
        }
    }
    Cow::Owned(out)
}

/// Whether [`sanitize`] would change `s`.
pub fn is_suspicious(s: &str) -> bool {
    let chars: Vec<char> = s.chars().collect();
    escapes(&chars).iter().any(Option::is_some)
}

/// For each character of `chars`, the text shown in its place, or `None`
/// when it is shown as is. For front ends that need to keep track of
/// positions, such as a text field with a cursor.
pub fn escapes(chars: &[char]) -> Vec<Option<String>> {
    let tags_ok = allowed_tags(chars);
    (0..chars.len())
        .map(|i| {
            let c = chars[i];
            if !is_hidden(c) || tags_ok[i] || allowed_in_context(chars, i) {
                None
            } else {
                Some(stand_in(c))
            }
        })
        .collect()
}

/// A file name (or any OS string) for display: invalid encoding is shown
/// byte by byte, then [`sanitize`]d.
pub fn os_str(s: &OsStr) -> String {
    let (text, _) = decode(s);
    sanitize(&text).into_owned()
}

/// A path for display, like [`os_str`].
pub fn path(p: &Path) -> String {
    os_str(p.as_os_str())
}

/// The last component of `p` for display, or the whole path when it has
/// none (a root such as `/` or `C:\`).
pub fn file_name(p: &Path) -> String {
    match p.file_name() {
        Some(n) => os_str(n),
        None => path(p),
    }
}

/// Whether a file name holds anything that [`os_str`] would change:
/// invalid encoding, controls or hidden characters.
pub fn os_str_is_suspicious(s: &OsStr) -> bool {
    let (text, invalid) = decode(s);
    invalid || is_suspicious(&text)
}

/// `s` as text, with invalid sequences spelled out (`<xFF>` or
/// `<U+D800>`), and whether there were any.
fn decode(s: &OsStr) -> (Cow<'_, str>, bool) {
    if let Some(t) = s.to_str() {
        return (composed(t), false);
    }
    (Cow::Owned(decode_invalid(s)), true)
}

/// macOS often stores names decomposed (`が` as `か` + U+3099), which
/// many terminals draw as two characters; show them composed. Elsewhere,
/// and for anything else, names are shown as stored.
fn composed(t: &str) -> Cow<'_, str> {
    use unicode_normalization::{is_nfc_quick, IsNormalized, UnicodeNormalization};
    if !cfg!(target_os = "macos") || is_nfc_quick(t.chars()) == IsNormalized::Yes {
        return Cow::Borrowed(t);
    }
    Cow::Owned(t.nfc().collect())
}

#[cfg(unix)]
fn decode_invalid(s: &OsStr) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut out = String::new();
    for chunk in s.as_bytes().utf8_chunks() {
        out.push_str(chunk.valid());
        for b in chunk.invalid() {
            out.push_str(&format!("<x{b:02X}>"));
        }
    }
    out
}

#[cfg(windows)]
fn decode_invalid(s: &OsStr) -> String {
    use std::os::windows::ffi::OsStrExt;
    char::decode_utf16(s.encode_wide())
        .map(|r| match r {
            Ok(c) => c.to_string(),
            Err(e) => format!("<U+{:04X}>", e.unpaired_surrogate()),
        })
        .collect()
}

#[cfg(not(any(unix, windows)))]
fn decode_invalid(s: &OsStr) -> String {
    s.to_string_lossy().into_owned()
}

/// Characters that are never shown as is, unless the context allows them
/// (see [`allowed_in_context`] and [`allowed_tags`]).
fn is_hidden(c: char) -> bool {
    matches!(c,
        // C0 controls, DEL, C1 controls (U+009B is CSI on some terminals)
        '\u{0}'..='\u{1F}' | '\u{7F}'..='\u{9F}'
        // soft hyphen, combining grapheme joiner, Arabic letter mark
        | '\u{AD}' | '\u{34F}' | '\u{61C}'
        // Hangul fillers, Khmer inherent vowels, Mongolian selectors
        | '\u{115F}' | '\u{1160}' | '\u{17B4}' | '\u{17B5}' | '\u{180B}'..='\u{180F}'
        // zero-width space / non-joiner / joiner, LRM, RLM
        | '\u{200B}'..='\u{200F}'
        // line / paragraph separators, LRE RLE PDF LRO RLO
        | '\u{2028}'..='\u{202E}'
        // word joiner, invisible operators, LRI RLI FSI PDI, deprecated
        | '\u{2060}'..='\u{206F}'
        | '\u{3164}' | '\u{FFA0}'
        // variation selectors, byte order mark / zero-width no-break space
        | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}'
        // interlinear annotations, specials, non-characters
        | '\u{FFF0}'..='\u{FFFB}' | '\u{FFFE}' | '\u{FFFF}'
        // shorthand format controls, musical formatting
        | '\u{1BCA0}'..='\u{1BCA3}' | '\u{1D173}'..='\u{1D17A}'
        // tag characters and variation selectors supplement
        | '\u{E0000}'..='\u{E0FFF}'
    )
}

fn stand_in(c: char) -> String {
    match c {
        '\u{0}'..='\u{1F}' => char::from_u32(0x2400 + c as u32).unwrap_or('?').to_string(),
        '\u{7F}' => '\u{2421}'.to_string(),
        _ => format!("<U+{:04X}>", c as u32),
    }
}

/// A joiner or a single variation selector where real text uses one.
fn allowed_in_context(chars: &[char], i: usize) -> bool {
    let c = chars[i];
    let prev = i.checked_sub(1).map(|p| chars[p]);
    let next = chars.get(i + 1).copied();
    match c {
        // ZWNJ / ZWJ between letters of scripts that shape with them
        '\u{200C}' | '\u{200D}'
            if prev.is_some_and(is_joining_script) && next.is_some_and(is_joining_script) =>
        {
            true
        }
        // ZWJ inside an emoji sequence: 👨‍👩‍👧, ❤️‍🔥, 🏳️‍🌈
        '\u{200D}' => {
            let before = match prev {
                Some('\u{FE0F}') => i.checked_sub(2).map(|p| chars[p]),
                p => p,
            };
            before.is_some_and(is_emoji_like) && next.is_some_and(is_emoji_like)
        }
        // text / emoji presentation selector after a symbol
        '\u{FE0E}' | '\u{FE0F}' => prev.is_some_and(|p| is_emoji_like(p) || is_keycap_base(p)),
        // one ideographic variation selector after a kanji (葛󠄀)
        '\u{FE00}'..='\u{FE0D}' | '\u{E0100}'..='\u{E01EF}' => prev.is_some_and(is_ideograph),
        _ => false,
    }
}

/// Tag letters of a subdivision flag (🏴 + tags + cancel tag, such as the
/// flag of England). Any other tag character is hidden text.
fn allowed_tags(chars: &[char]) -> Vec<bool> {
    let mut ok = vec![false; chars.len()];
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\u{1F3F4}' {
            let start = i + 1;
            let mut j = start;
            while j < chars.len()
                && matches!(chars[j], '\u{E0030}'..='\u{E0039}' | '\u{E0061}'..='\u{E007A}')
            {
                j += 1;
            }
            let len = j - start;
            if (2..=6).contains(&len) && chars.get(j) == Some(&'\u{E007F}') {
                ok[start..=j].iter_mut().for_each(|b| *b = true);
                i = j;
            }
        }
        i += 1;
    }
    ok
}

/// Scripts whose spelling uses ZWJ / ZWNJ: Arabic and Persian, Syriac,
/// and the Indic scripts.
fn is_joining_script(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{08FF}' | '\u{0900}'..='\u{0DFF}' | '\u{0F00}'..='\u{109F}')
        && !is_hidden(c)
}

/// Pictographs and symbols that have emoji forms, skin tones included.
fn is_emoji_like(c: char) -> bool {
    matches!(c,
        '\u{00A9}' | '\u{00AE}' | '\u{203C}' | '\u{2049}' | '\u{2122}' | '\u{2139}'
        | '\u{2194}'..='\u{21AA}' | '\u{2300}'..='\u{23FF}' | '\u{24C2}'
        | '\u{25AA}'..='\u{27BF}' | '\u{2934}' | '\u{2935}' | '\u{2B00}'..='\u{2BFF}'
        | '\u{3030}' | '\u{303D}' | '\u{3297}' | '\u{3299}'
        | '\u{1F000}'..='\u{1FAFF}'
    )
}

/// Keycap emoji start with a digit, `#` or `*` (1️⃣).
fn is_keycap_base(c: char) -> bool {
    c.is_ascii_digit() || c == '#' || c == '*'
}

/// CJK ideographs, which may carry an ideographic variation selector.
fn is_ideograph(c: char) -> bool {
    matches!(c,
        '\u{3400}'..='\u{4DBF}' | '\u{4E00}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}'
        | '\u{20000}'..='\u{3FFFF}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decomposed_names_are_composed_on_macos() {
        let shown = os_str(OsStr::new("か\u{3099}いしゃ.txt"));
        if cfg!(target_os = "macos") {
            assert_eq!(shown, "がいしゃ.txt");
        } else {
            assert_eq!(shown, "か\u{3099}いしゃ.txt");
        }
        assert!(!os_str_is_suspicious(OsStr::new("か\u{3099}")));
    }

    #[test]
    fn plain_names_are_untouched() {
        for s in [
            "report.pdf",
            "報告書 2024年度（最終版）.xlsx",
            "ｶﾀｶﾅ　全角スペース.txt",
            "naïve café.md",
            "한국어 파일",
            "Ελληνικά",
            "emoji 😀👍🏽.png",
            "",
        ] {
            assert!(matches!(sanitize(s), Cow::Borrowed(_)), "{s}");
            assert!(!is_suspicious(s), "{s}");
        }
    }

    #[test]
    fn terminal_escapes_become_control_pictures() {
        assert_eq!(sanitize("a\u{1b}[2Jb"), "a␛[2Jb");
        assert_eq!(sanitize("line1\nline2\r\t"), "line1␊line2␍␉");
        assert_eq!(sanitize("bell\u{7}\u{7f}"), "bell␇␡");
        assert_eq!(sanitize("\u{0}"), "␀");
        // C1 CSI and OSC
        assert_eq!(sanitize("x\u{9b}31m\u{9d}"), "x<U+009B>31m<U+009D>");
        assert!(is_suspicious("a\u{1b}b"));
    }

    #[test]
    fn reordering_and_invisible_characters_are_spelled_out() {
        assert_eq!(sanitize("invoice\u{202E}fdp.exe"), "invoice<U+202E>fdp.exe");
        assert_eq!(sanitize("\u{2066}a\u{2069}"), "<U+2066>a<U+2069>");
        assert_eq!(sanitize("pay\u{200B}pal"), "pay<U+200B>pal");
        assert_eq!(sanitize("\u{FEFF}bom"), "<U+FEFF>bom");
        assert_eq!(sanitize("soft\u{AD}hyphen"), "soft<U+00AD>hyphen");
        assert_eq!(sanitize("a\u{2028}b"), "a<U+2028>b");
        // "ignore" hidden in tag characters
        let hidden: String = "ignore"
            .chars()
            .map(|c| char::from_u32(0xE0000 + c as u32).unwrap())
            .collect();
        assert_eq!(
            sanitize(&format!("x{hidden}")),
            "x<U+E0069><U+E0067><U+E006E><U+E006F><U+E0072><U+E0065>"
        );
    }

    #[test]
    fn emoji_sequences_and_variation_selectors_stay() {
        for s in [
            "family 👨\u{200D}👩\u{200D}👧.jpg",
            "fire ❤\u{FE0F}\u{200D}🔥",
            "rainbow 🏳\u{FE0F}\u{200D}🌈",
            "keycap 1\u{FE0F}\u{20E3}",
            "葛\u{E0100}城市",
            "England 🏴\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}",
            "हिन्\u{200D}दी",
            "می\u{200C}خواهم",
        ] {
            assert_eq!(sanitize(s), s, "{s}");
        }
        // ...but not where no text needs them
        assert_eq!(sanitize("a\u{200D}b"), "a<U+200D>b");
        assert_eq!(sanitize("a\u{FE0F}"), "a<U+FE0F>");
        // a second selector smuggles data
        assert_eq!(sanitize("😀\u{FE0F}\u{FE0F}"), "😀\u{FE0F}<U+FE0F>");
        assert_eq!(sanitize("葛\u{E0100}\u{E0101}"), "葛\u{E0100}<U+E0101>");
        // tags without the black flag, or never closed
        assert_eq!(sanitize("\u{E0067}\u{E007F}"), "<U+E0067><U+E007F>");
        assert_eq!(sanitize("🏴\u{E0067}\u{E0062}"), "🏴<U+E0067><U+E0062>");
    }

    #[test]
    fn sanitizing_twice_changes_nothing() {
        for s in [
            "a\u{1b}[31mred\u{7f}",
            "x\u{202E}y\u{200B}z\u{9b}",
            "😀\u{FE0F}\u{FE0F}",
            "<U+202E> literally",
        ] {
            let once = sanitize(s).into_owned();
            assert_eq!(sanitize(&once), once);
            assert!(!is_suspicious(&once));
        }
    }

    #[test]
    fn escapes_line_up_with_characters() {
        let chars: Vec<char> = "a\u{1b}b\u{202E}".chars().collect();
        assert_eq!(
            escapes(&chars),
            vec![
                None,
                Some("␛".to_string()),
                None,
                Some("<U+202E>".to_string())
            ]
        );
    }

    #[test]
    fn valid_os_strings_are_sanitized() {
        assert_eq!(os_str(OsStr::new("a\u{1b}b")), "a␛b");
        assert!(os_str_is_suspicious(OsStr::new("a\u{1b}b")));
        assert!(!os_str_is_suspicious(OsStr::new("日本語.txt")));
        assert_eq!(file_name(Path::new("dir/x\u{202E}y")), "x<U+202E>y");
    }

    #[cfg(unix)]
    #[test]
    fn invalid_utf8_is_shown_byte_by_byte() {
        use std::os::unix::ffi::OsStrExt;
        let s = OsStr::from_bytes(b"bad\xff\xfe name\x1b.txt");
        assert_eq!(os_str(s), "bad<xFF><xFE> name␛.txt");
        assert!(os_str_is_suspicious(s));
        // half of a multi-byte character
        assert_eq!(os_str(OsStr::from_bytes(b"\xe6\x97")), "<xE6><x97>");
    }

    #[cfg(windows)]
    #[test]
    fn lone_surrogates_are_shown() {
        use std::ffi::OsString;
        use std::os::windows::ffi::OsStringExt;
        let s = OsString::from_wide(&[0x61, 0xD800, 0x62, 0x65E5]);
        assert_eq!(os_str(&s), "a<U+D800>b日");
        assert!(os_str_is_suspicious(&s));
    }
}
