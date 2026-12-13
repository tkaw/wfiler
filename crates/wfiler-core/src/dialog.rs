//! Questions the core asks the user, independent of how they are shown.
//!
//! When [`crate::Filer::dialog`] returns `Some`, the front end shows it and
//! sends back either a [`Choice`] (via [`crate::Filer::choose`]) or, for a
//! text prompt, edits the [`LineInput`] and then submits it.

use crate::lang::{Lang, Text};

/// What the user can answer to a question dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Yes,
    No,
    /// Overwrite this and every later conflict of the same operation.
    YesToAll,
    /// Skip this and every later conflict of the same operation.
    NoToAll,
    Cancel,
    /// A menu item, named by its key (see [`DialogKind::Sort`]).
    Pick(char),
}

/// One button of a dialog: the key that picks it and its label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DialogOption {
    pub key: char,
    label: Text,
    pub choice: Choice,
    /// Start a new row of answers with this one.
    pub new_row: bool,
}

impl DialogOption {
    pub fn label(&self, lang: Lang) -> &'static str {
        self.label.get(lang)
    }
}

const fn opt(key: char, en: &'static str, ja: &'static str, choice: Choice) -> DialogOption {
    DialogOption {
        key,
        label: Text::new(en, ja),
        choice,
        new_row: false,
    }
}

/// [`opt`] at the start of a new row.
const fn row(key: char, en: &'static str, ja: &'static str, choice: Choice) -> DialogOption {
    DialogOption {
        new_row: true,
        ..opt(key, en, ja, choice)
    }
}

const CONFIRM: &[DialogOption] = &[
    opt('y', "Yes", "はい", Choice::Yes),
    opt('n', "No", "いいえ", Choice::No),
];

const CONFLICT: &[DialogOption] = &[
    opt('o', "Overwrite", "上書き", Choice::Yes),
    opt('s', "Skip", "スキップ", Choice::No),
    opt('a', "Overwrite all", "すべて上書き", Choice::YesToAll),
    opt('k', "Skip all", "すべてスキップ", Choice::NoToAll),
    opt('c', "Cancel", "中止", Choice::Cancel),
];

const SORT: &[DialogOption] = &[
    opt('n', "Name", "名前", Choice::Pick('n')),
    opt('e', "Extension", "拡張子", Choice::Pick('e')),
    opt('s', "Size", "サイズ", Choice::Pick('s')),
    opt('t', "Time", "日時", Choice::Pick('t')),
    opt('r', "Reverse", "逆順", Choice::Pick('r')),
    opt('d', "Dirs first", "フォルダを先に", Choice::Pick('d')),
];

const COMPARE: &[DialogOption] = &[
    opt('n', "Name", "名前", Choice::Pick('n')),
    opt('t', "Time", "日時", Choice::Pick('t')),
    opt('s', "Size", "サイズ", Choice::Pick('s')),
    opt('c', "Content", "内容", Choice::Pick('c')),
    row(
        'T',
        "Time, sub-folders too",
        "日時・サブフォルダも",
        Choice::Pick('T'),
    ),
    opt(
        'S',
        "Size, sub-folders too",
        "サイズ・サブフォルダも",
        Choice::Pick('S'),
    ),
    opt(
        'C',
        "Content, sub-folders too",
        "内容・サブフォルダも",
        Choice::Pick('C'),
    ),
];

const COMPARE_WITH_LAST: &[DialogOption] = &[
    opt('n', "Name", "名前", Choice::Pick('n')),
    opt('t', "Time", "日時", Choice::Pick('t')),
    opt('s', "Size", "サイズ", Choice::Pick('s')),
    opt('c', "Content", "内容", Choice::Pick('c')),
    row(
        'T',
        "Time, sub-folders too",
        "日時・サブフォルダも",
        Choice::Pick('T'),
    ),
    opt(
        'S',
        "Size, sub-folders too",
        "サイズ・サブフォルダも",
        Choice::Pick('S'),
    ),
    opt(
        'C',
        "Content, sub-folders too",
        "内容・サブフォルダも",
        Choice::Pick('C'),
    ),
    row(
        'r',
        "Last sub-folder list",
        "前回のサブフォルダ比較の一覧",
        Choice::Pick('r'),
    ),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogKind {
    /// A yes / no question, e.g. "Delete 3 items?".
    Confirm,
    /// The destination already exists.
    Conflict,
    /// A line of text, e.g. a new name.
    Input(LineInput),
    /// The sort menu: pick a key, reverse, or toggle directories first.
    Sort,
    /// The folder compare menu: pick what to compare (and whether to
    /// look into sub-folders). `last`: the list of the last sub-folder
    /// comparison can be shown again.
    Compare { last: bool },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dialog {
    pub title: String,
    /// Body lines (file names, sizes, ...).
    pub lines: Vec<String>,
    pub kind: DialogKind,
    /// Whether this is about something that cannot be undone; front ends
    /// may show it in a warning color.
    pub danger: bool,
}

/// Dialog text is shown as is by front ends, so names in it must not
/// carry terminal controls or invisible characters.
fn clean(s: String) -> String {
    match crate::sanitize::sanitize(&s) {
        std::borrow::Cow::Borrowed(_) => s,
        std::borrow::Cow::Owned(o) => o,
    }
}

impl Dialog {
    pub fn confirm(title: impl Into<String>, lines: Vec<String>, danger: bool) -> Self {
        Dialog {
            title: clean(title.into()),
            lines: lines.into_iter().map(clean).collect(),
            kind: DialogKind::Confirm,
            danger,
        }
    }

    pub fn conflict(title: impl Into<String>, lines: Vec<String>) -> Self {
        Dialog {
            title: clean(title.into()),
            lines: lines.into_iter().map(clean).collect(),
            kind: DialogKind::Conflict,
            danger: true,
        }
    }

    pub fn sort_menu(title: impl Into<String>, lines: Vec<String>) -> Self {
        Dialog {
            title: clean(title.into()),
            lines: lines.into_iter().map(clean).collect(),
            kind: DialogKind::Sort,
            danger: false,
        }
    }

    pub fn compare_menu(title: impl Into<String>, lines: Vec<String>, last: bool) -> Self {
        Dialog {
            title: clean(title.into()),
            lines: lines.into_iter().map(clean).collect(),
            kind: DialogKind::Compare { last },
            danger: false,
        }
    }

    pub fn text_input(title: impl Into<String>, input: LineInput) -> Self {
        Dialog {
            title: clean(title.into()),
            lines: Vec::new(),
            kind: DialogKind::Input(input),
            danger: false,
        }
    }

    /// Replace the body lines (cleaned like the constructors do).
    pub fn with_lines(mut self, lines: Vec<String>) -> Self {
        self.lines = lines.into_iter().map(clean).collect();
        self
    }

    /// The buttons of a question dialog. Empty for text input, which is
    /// answered by submitting (Enter) or cancelling (Esc).
    pub fn options(&self) -> &'static [DialogOption] {
        match self.kind {
            DialogKind::Confirm => CONFIRM,
            DialogKind::Conflict => CONFLICT,
            DialogKind::Sort => SORT,
            DialogKind::Compare { last: false } => COMPARE,
            DialogKind::Compare { last: true } => COMPARE_WITH_LAST,
            DialogKind::Input(_) => &[],
        }
    }

    /// The answer when the user just presses Enter. Destructive questions
    /// default to the safe answer.
    pub fn default_choice(&self) -> Choice {
        match self.kind {
            DialogKind::Confirm if self.danger => Choice::No,
            DialogKind::Confirm => Choice::Yes,
            DialogKind::Conflict => Choice::No,
            // Enter just closes the menu.
            DialogKind::Sort => Choice::Cancel,
            // Enter compares by time, the usual way to sync folders.
            DialogKind::Compare { .. } => Choice::Pick('t'),
            DialogKind::Input(_) => Choice::Yes,
        }
    }

    /// The choice bound to `key`, if any: the option with exactly that
    /// key, else (case-insensitive) the one with its lower case.
    pub fn choice_for_key(&self, key: char) -> Option<Choice> {
        let options = self.options();
        options
            .iter()
            .find(|o| o.key == key)
            .or_else(|| {
                let lower = key.to_ascii_lowercase();
                options.iter().find(|o| o.key == lower)
            })
            .map(|o| o.choice)
    }

    pub fn input(&self) -> Option<&LineInput> {
        match &self.kind {
            DialogKind::Input(i) => Some(i),
            _ => None,
        }
    }

    pub fn input_mut(&mut self) -> Option<&mut LineInput> {
        match &mut self.kind {
            DialogKind::Input(i) => Some(i),
            _ => None,
        }
    }
}

/// A single-line text field with a cursor (counted in characters).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineInput {
    chars: Vec<char>,
    cursor: usize,
}

impl LineInput {
    pub fn new(text: &str) -> Self {
        let chars: Vec<char> = text.chars().collect();
        let cursor = chars.len();
        LineInput { chars, cursor }
    }

    /// Text with the cursor placed before the extension, so that typing
    /// replaces the stem ("report|.txt"). Hidden dot-files keep the cursor
    /// at the end.
    pub fn for_file_name(name: &str, is_dir: bool) -> Self {
        let mut input = LineInput::new(name);
        if !is_dir {
            if let Some(dot) = name.rfind('.').filter(|&i| i > 0) {
                input.cursor = name[..dot].chars().count();
            }
        }
        input
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn insert(&mut self, c: char) {
        self.chars.insert(self.cursor, c);
        self.cursor += 1;
    }

    pub fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            self.chars.remove(self.cursor);
        }
    }

    pub fn delete(&mut self) {
        if self.cursor < self.chars.len() {
            self.chars.remove(self.cursor);
        }
    }

    pub fn left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn right(&mut self) {
        self.cursor = (self.cursor + 1).min(self.chars.len());
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.chars.len();
    }

    /// Delete everything before the cursor (Ctrl+U in shells).
    pub fn clear_to_start(&mut self) {
        self.chars.drain(..self.cursor);
        self.cursor = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_text_is_made_safe() {
        let d = Dialog::confirm(
            "Open a\u{1b}]0;x\u{7}b".to_string(),
            vec!["c\u{202E}fdp.exe".to_string(), "plain".to_string()],
            true,
        );
        assert_eq!(d.title, "Open a␛]0;x␇b");
        assert_eq!(d.lines, ["c<U+202E>fdp.exe", "plain"]);
    }

    #[test]
    fn line_editing() {
        let mut i = LineInput::new("ab");
        i.left();
        i.insert('X');
        assert_eq!(i.text(), "aXb");
        i.backspace();
        i.delete();
        assert_eq!(i.text(), "a");
        i.home();
        i.insert('日');
        i.end();
        i.insert('本');
        assert_eq!(i.text(), "日a本");
        i.left();
        i.clear_to_start();
        assert_eq!((i.text().as_str(), i.cursor()), ("本", 0));
    }

    #[test]
    fn cursor_before_extension() {
        assert_eq!(LineInput::for_file_name("report.txt", false).cursor(), 6);
        assert_eq!(LineInput::for_file_name(".bashrc", false).cursor(), 7);
        assert_eq!(LineInput::for_file_name("v1.2", true).cursor(), 4);
        assert_eq!(LineInput::for_file_name("日本.md", false).cursor(), 2);
    }

    #[test]
    fn dangerous_confirm_defaults_to_no() {
        let d = Dialog::confirm("Delete?", vec![], true);
        assert_eq!(d.default_choice(), Choice::No);
        assert_eq!(d.choice_for_key('Y'), Some(Choice::Yes));
        assert_eq!(d.choice_for_key('x'), None);
        let c = Dialog::conflict("Exists", vec![]);
        assert_eq!(c.choice_for_key('a'), Some(Choice::YesToAll));
    }

    #[test]
    fn compare_menu_tells_cases_apart() {
        let d = Dialog::compare_menu("Compare", vec![], false);
        assert_eq!(d.choice_for_key('t'), Some(Choice::Pick('t')));
        assert_eq!(d.choice_for_key('T'), Some(Choice::Pick('T')));
        assert_eq!(d.choice_for_key('N'), Some(Choice::Pick('n')));
        assert_eq!(d.choice_for_key('r'), None);
        let d = Dialog::compare_menu("Compare", vec![], true);
        assert_eq!(d.choice_for_key('r'), Some(Choice::Pick('r')));
        assert!(d.options().iter().filter(|o| o.new_row).count() == 2);
    }
}
