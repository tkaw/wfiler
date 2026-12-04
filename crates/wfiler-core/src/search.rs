//! Matching file names for incremental search and the filter.
//!
//! A query matches a name when:
//!
//! - it appears anywhere in the name (`rep` matches `report.txt`), or, when
//!   the query contains `*` or `?`, the whole name matches it as a wildcard
//!   pattern (`*.txt`, `IMG_????.jpg`);
//! - case is ignored unless the query contains an upper-case letter
//!   ("smart case": `readme` matches `README.md`, `README` does not match
//!   `readme.md`);
//! - full-width and half-width forms are the same (`ＡＢＣ` = `ABC`,
//!   `ｶﾅ` = `カナ`), and so are composed and decomposed characters (a `が`
//!   from macOS, stored as `か` + `゛`, matches a typed `が`);
//! - when case is ignored, hiragana and katakana are the same too
//!   (`ふぁいる` matches `ファイル`), and so are small and large kana, the
//!   way lower and upper case are (`く`, `ク`, `ｸ` and the small `ㇰ` all
//!   find each other; `ㇷ゚` finds `プ`).

use unicode_normalization::UnicodeNormalization;

use crate::dialog::LineInput;

/// A compiled query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Matcher {
    query: String,
    pattern: Vec<char>,
    case_sensitive: bool,
    wildcard: bool,
}

impl Matcher {
    /// Compile `query`. Returns `None` for an empty query.
    pub fn new(query: &str) -> Option<Self> {
        if query.is_empty() {
            return None;
        }
        let nfkc: String = query.nfkc().collect();
        let case_sensitive = nfkc.chars().any(char::is_uppercase);
        let pattern = fold(&nfkc, case_sensitive);
        let wildcard = pattern.iter().any(|c| matches!(c, '*' | '?'));
        Some(Matcher {
            query: query.to_string(),
            pattern,
            case_sensitive,
            wildcard,
        })
    }

    /// The query as typed.
    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn is_case_sensitive(&self) -> bool {
        self.case_sensitive
    }

    pub fn is_match(&self, name: &str) -> bool {
        let nfkc: String = name.nfkc().collect();
        let name = fold(&nfkc, self.case_sensitive);
        if self.wildcard {
            wildcard_match(&self.pattern, &name)
        } else {
            contains(&name, &self.pattern)
        }
    }
}

/// Unless `case_sensitive`: lower-case, fold katakana to hiragana and
/// small kana to large ones. `s` is already NFKC, so half-width kana have
/// become full-width.
fn fold(s: &str, case_sensitive: bool) -> Vec<char> {
    if case_sensitive {
        return s.chars().collect();
    }
    let folded: String = s
        .chars()
        .flat_map(char::to_lowercase)
        .map(|c| large_kana(hiragana(c)))
        .collect();
    // A small kana with a separate sound mark (ㇷ + ゜) now reads ふ + ゜:
    // compose it so it equals ぷ.
    folded.nfc().collect()
}

/// Katakana → hiragana (ァ..ヶ → ぁ..ゖ, ヽヾ → ゝゞ, the small katakana
/// of the Katakana Phonetic Extensions and Small Kana Extension → the
/// large hiragana). Anything else is returned as is.
fn hiragana(c: char) -> char {
    match c {
        '\u{30A1}'..='\u{30F6}' | '\u{30FD}'..='\u{30FE}' => {
            char::from_u32(c as u32 - 0x60).unwrap_or(c)
        }
        // Katakana Phonetic Extensions: ㇰ ㇱ ㇲ ㇳ ㇴ ㇵ ㇶ ㇷ ㇸ ㇹ ㇺ ㇻ ㇼ ㇽ ㇾ ㇿ
        '\u{31F0}'..='\u{31FF}' => [
            'く', 'し', 'す', 'と', 'ぬ', 'は', 'ひ', 'ふ', 'へ', 'ほ', 'む', 'ら', 'り', 'る',
            'れ', 'ろ',
        ][(c as u32 - 0x31F0) as usize],
        // Small Kana Extension and Kana Extended-A.
        '\u{1B132}' | '\u{1B155}' => 'こ',
        '\u{1B150}' | '\u{1B164}' => 'ゐ',
        '\u{1B151}' | '\u{1B165}' => 'ゑ',
        '\u{1B152}' | '\u{1B166}' => 'を',
        '\u{1B167}' => 'ん',
        _ => c,
    }
}

/// Small hiragana → large (ぁ → あ, っ → つ, ゕ → か, ...).
fn large_kana(c: char) -> char {
    match c {
        'ぁ' | 'ぃ' | 'ぅ' | 'ぇ' | 'ぉ' | 'っ' | 'ゃ' | 'ゅ' | 'ょ' | 'ゎ' => {
            char::from_u32(c as u32 + 1).unwrap_or(c)
        }
        'ゕ' => 'か',
        'ゖ' => 'け',
        _ => c,
    }
}

fn contains(hay: &[char], needle: &[char]) -> bool {
    needle.is_empty() || hay.windows(needle.len()).any(|w| w == needle)
}

/// `*` matches any run of characters, `?` exactly one.
fn wildcard_match(pat: &[char], s: &[char]) -> bool {
    let (mut p, mut i) = (0, 0);
    // Position after the last `*` and the input index it was tried at.
    let mut star: Option<(usize, usize)> = None;
    while i < s.len() {
        if p < pat.len() && (pat[p] == '?' || (pat[p] != '*' && pat[p] == s[i])) {
            p += 1;
            i += 1;
        } else if p < pat.len() && pat[p] == '*' {
            p += 1;
            star = Some((p, i));
        } else if let Some((sp, si)) = star {
            p = sp;
            i = si + 1;
            star = Some((sp, si + 1));
        } else {
            return false;
        }
    }
    pat[p..].iter().all(|&c| c == '*')
}

/// Which kind of prompt is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PromptKind {
    /// Incremental search: the cursor jumps to matches as you type.
    Search,
    /// Narrow the listing to matching names as you type.
    Filter,
}

/// The search or filter line being typed. See [`crate::Filer::prompt`].
#[derive(Debug, Clone)]
pub struct Prompt {
    pub kind: PromptKind,
    pub(crate) input: LineInput,
    /// Cursor before the prompt opened, restored on cancel.
    pub(crate) start: usize,
    /// Where the next keystroke searches from (moves with next / previous).
    pub(crate) origin: usize,
    /// The filter before the prompt opened, restored on cancel.
    pub(crate) prev_filter: Option<String>,
    pub(crate) prev_name: Option<String>,
    /// Number of matching entries, and the 1-based position of the cursor
    /// among them (0 when the cursor is not on a match).
    pub(crate) matches: usize,
    pub(crate) position: usize,
}

impl Prompt {
    pub fn input(&self) -> &LineInput {
        &self.input
    }

    /// How many entries match the current text.
    pub fn match_count(&self) -> usize {
        self.matches
    }

    /// The cursor's position among the matches (1-based), 0 if not on one.
    pub fn match_position(&self) -> usize {
        self.position
    }

    /// True when text is typed but nothing matches.
    pub fn no_match(&self) -> bool {
        !self.input.text().is_empty() && self.matches == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(q: &str, name: &str) -> bool {
        Matcher::new(q).unwrap().is_match(name)
    }

    #[test]
    fn substring_and_smart_case() {
        assert!(m("rep", "Report.txt"));
        assert!(m("readme", "README.md"));
        assert!(!m("README", "readme.md"));
        assert!(m("README", "README.md"));
        assert!(!m("xyz", "report.txt"));
        assert!(Matcher::new("").is_none());
    }

    #[test]
    fn wildcards() {
        assert!(m("*.txt", "a.txt"));
        assert!(m("*.TXT", "A.TXT"));
        assert!(!m("*.txt", "a.txt.bak"));
        assert!(m("img_????.jpg", "IMG_0001.jpg"));
        assert!(!m("img_????.jpg", "IMG_001.jpg"));
        assert!(m("a*b*c", "aXXbYYc"));
        assert!(!m("a*b*c", "aXXbYY"));
        assert!(m("*", "anything"));
        assert!(m("*報告*", "2026年_報告書.pdf"));
    }

    #[test]
    fn japanese_names() {
        assert!(m("報告", "2026年_報告書.pdf"));
        // Full-width / half-width.
        assert!(m("abc", "ＡＢＣ.txt"));
        assert!(m("ｶﾅ", "カナ.txt"));
        assert!(m("カナ", "ｶﾅ.txt"));
        // Decomposed (NFD, as macOS writes) vs composed.
        assert!(m("が", "か\u{3099}いど.md"));
        assert!(m("か\u{3099}", "がいど.md"));
        // Hiragana and katakana are the same when case is ignored.
        assert!(m("ふぁいる", "ファイル一覧.txt"));
        assert!(m("ファイル", "ふぁいる.txt"));
        // An upper-case letter makes the search exact.
        assert!(!m("Aファイル", "aふぁいる"));
    }

    #[test]
    fn small_kana_match_large_ones() {
        // Katakana Phonetic Extensions (Ainu): ㇰ = small ク.
        for q in ["ㇰ", "ク", "く", "ｸ"] {
            assert!(m(q, "ㇰ.txt"), "{q}");
            assert!(m(q, "ク.txt"), "{q}");
        }
        for (small, large) in [
            ("ㇱ", "シ"),
            ("ㇲ", "ス"),
            ("ㇳ", "ト"),
            ("ㇴ", "ヌ"),
            ("ㇵ", "ハ"),
            ("ㇶ", "ヒ"),
            ("ㇷ", "フ"),
            ("ㇸ", "ヘ"),
            ("ㇹ", "ホ"),
            ("ㇺ", "ム"),
            ("ㇻ", "ラ"),
            ("ㇼ", "リ"),
            ("ㇽ", "ル"),
            ("ㇾ", "レ"),
            ("ㇿ", "ロ"),
            ("ぁ", "あ"),
            ("ァ", "ア"),
            ("ｧ", "あ"),
            ("っ", "つ"),
            ("ッ", "ツ"),
            ("ｯ", "つ"),
            ("ゃ", "や"),
            ("ュ", "ゆ"),
            ("ょ", "ヨ"),
            ("ゎ", "わ"),
            ("ヮ", "ワ"),
            ("ヵ", "か"),
            ("ゖ", "ケ"),
            ("ヽ", "ゝ"),
            ("\u{1B155}", "コ"),
            ("\u{1B132}", "こ"),
            ("\u{1B167}", "ん"),
            ("\u{1B164}", "ヰ"),
            ("\u{1B166}", "を"),
        ] {
            assert!(m(small, large), "{small} -> {large}");
            assert!(m(large, small), "{large} -> {small}");
        }
        // A small kana with a separate sound mark equals the composed one.
        assert!(m("ㇷ゚", "プ.txt"));
        assert!(m("ぷ", "ㇷ゚.txt"));
        assert!(!m("ぷ", "ㇷ.txt"));
        // Wildcards count a small kana as one character.
        assert!(m("?.txt", "ㇰ.txt"));
        // Exact search (an upper-case letter in the query) keeps them apart.
        assert!(!m("Aㇰ", "Aク"));
        assert!(m("Aㇰ", "Aㇰ"));
    }
}
