//! How a pane orders its entries: by name, extension, size or modification
//! time, ascending or descending, with directories first or mixed in.
//!
//! Names compare in natural order: runs of digits compare as numbers, so
//! `file2` comes before `file10`, and letters ignore case.

use std::borrow::Cow;
use std::cmp::Ordering;
use std::fmt;
use std::str::FromStr;

use crate::entry::{Entry, EntryKind};
use crate::lang::{Lang, Text};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SortKey {
    #[default]
    Name,
    /// The extension, then the name. Directories have no extension.
    Ext,
    Size,
    /// Last modification time.
    Time,
}

impl SortKey {
    pub const ALL: [SortKey; 4] = [SortKey::Name, SortKey::Ext, SortKey::Size, SortKey::Time];

    /// The name used in the config file.
    pub fn name(self) -> &'static str {
        match self {
            SortKey::Name => "name",
            SortKey::Ext => "ext",
            SortKey::Size => "size",
            SortKey::Time => "time",
        }
    }

    /// A short label for display.
    pub fn label(self) -> &'static str {
        match self {
            SortKey::Name => "Name",
            SortKey::Ext => "Ext",
            SortKey::Size => "Size",
            SortKey::Time => "Time",
        }
    }

    /// The direction picked when switching to this key: A to Z for names,
    /// largest and newest first for size and time.
    pub fn default_descending(self) -> bool {
        matches!(self, SortKey::Size | SortKey::Time)
    }

    /// The key in words, e.g. "Time" or "日時".
    pub fn text(self, lang: Lang) -> &'static str {
        match self {
            SortKey::Name => lang.pick("Name", "名前"),
            SortKey::Ext => lang.pick("Extension", "拡張子"),
            SortKey::Size => lang.pick("Size", "サイズ"),
            SortKey::Time => lang.pick("Time", "日時"),
        }
    }

    /// The direction in words, e.g. "newest first".
    pub fn direction_text(self, descending: bool, lang: Lang) -> &'static str {
        let t = match (self, descending) {
            (SortKey::Name | SortKey::Ext, false) => Text::new("A to Z", "昇順"),
            (SortKey::Name | SortKey::Ext, true) => Text::new("Z to A", "降順"),
            (SortKey::Size, false) => Text::new("smallest first", "小さい順"),
            (SortKey::Size, true) => Text::new("largest first", "大きい順"),
            (SortKey::Time, false) => Text::new("oldest first", "古い順"),
            (SortKey::Time, true) => Text::new("newest first", "新しい順"),
        };
        t.get(lang)
    }
}

impl fmt::Display for SortKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for SortKey {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "name" => Ok(SortKey::Name),
            "ext" | "extension" => Ok(SortKey::Ext),
            "size" => Ok(SortKey::Size),
            "time" | "date" | "mtime" | "modified" => Ok(SortKey::Time),
            _ => Err(format!(
                "unknown sort key {s:?} (available: name, ext, size, time)"
            )),
        }
    }
}

/// A complete sort setting for one pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SortOrder {
    pub key: SortKey,
    pub descending: bool,
    /// List directories (and links to directories) before files, whatever
    /// the key and direction.
    pub dirs_first: bool,
}

impl Default for SortOrder {
    fn default() -> Self {
        SortOrder {
            key: SortKey::Name,
            descending: false,
            dirs_first: true,
        }
    }
}

impl SortOrder {
    /// Switch to `key`. Picking the key already in use reverses the
    /// direction; another key starts in its default direction.
    pub fn pick(&mut self, key: SortKey) {
        if self.key == key {
            self.descending = !self.descending;
        } else {
            self.key = key;
            self.descending = key.default_descending();
        }
    }

    /// Short form for a pane border, e.g. `"Name ↑"` or `"Time ↓ mixed"`.
    pub fn short_label(&self) -> String {
        let arrow = if self.descending { '↓' } else { '↑' };
        let mut s = format!("{} {arrow}", self.key.label());
        if !self.dirs_first {
            s.push_str(" mixed");
        }
        s
    }

    /// Long form, e.g. `"Time, newest first, directories first"`.
    pub fn describe(&self, lang: Lang) -> String {
        let dirs = match (self.dirs_first, lang) {
            (true, Lang::En) => "directories first",
            (false, Lang::En) => "directories mixed in",
            (true, Lang::Ja) => "フォルダが先",
            (false, Lang::Ja) => "フォルダも混ぜる",
        };
        let sep = lang.pick(", ", "、");
        format!(
            "{}{sep}{}{sep}{dirs}",
            self.key.text(lang),
            self.key.direction_text(self.descending, lang),
        )
    }

    /// Compare two entries. `..` always comes first.
    pub fn compare(&self, a: &Entry, b: &Entry) -> Ordering {
        let not_parent = |e: &Entry| e.kind != EntryKind::Parent;
        not_parent(a)
            .cmp(&not_parent(b))
            .then_with(|| {
                if self.dirs_first {
                    b.is_dir_like().cmp(&a.is_dir_like())
                } else {
                    Ordering::Equal
                }
            })
            .then_with(|| {
                let by_key = self.compare_key(a, b);
                if self.descending {
                    by_key.reverse()
                } else {
                    by_key
                }
            })
            // Equal size or time: keep a stable, readable A to Z order.
            .then_with(|| natural_cmp(&a.name, &b.name))
    }

    fn compare_key(&self, a: &Entry, b: &Entry) -> Ordering {
        match self.key {
            SortKey::Name => natural_cmp(&a.name, &b.name),
            SortKey::Ext => natural_cmp(&extension(a), &extension(b))
                .then_with(|| natural_cmp(&a.name, &b.name)),
            SortKey::Size => a.size.cmp(&b.size),
            SortKey::Time => a.modified.cmp(&b.modified),
        }
    }

    pub fn sort(&self, entries: &mut [Entry]) {
        // A stable sort finds runs already in order, so re-sorting a
        // listing (by size after by name, say) is fast.
        entries.sort_by(|a, b| self.compare(a, b));
    }
}

/// The extension used for sorting: the part after the last dot, lower case.
/// Directories and names like `.bashrc` or `Makefile` have none. Borrowed
/// unless it has upper-case letters, so sorting rarely allocates.
fn extension(e: &Entry) -> Cow<'_, str> {
    if e.is_dir_like() {
        return Cow::Borrowed("");
    }
    match e.name.rfind('.') {
        Some(i) if i > 0 => {
            let ext = &e.name[i + 1..];
            if ext.chars().any(char::is_uppercase) {
                Cow::Owned(ext.to_lowercase())
            } else {
                Cow::Borrowed(ext)
            }
        }
        _ => Cow::Borrowed(""),
    }
}

/// Natural order: digit runs compare by value (`2` < `10`), other characters
/// compare ignoring case. Names that are still equal (`a01` / `a1`, `A` /
/// `a`) fall back to fewer leading zeros first, then plain code points, so
/// the order is total and stable.
///
/// Called for every comparison while sorting, so it does not allocate.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (x, y) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    let mut zeros = Ordering::Equal;
    loop {
        match (x.get(i), y.get(j)) {
            (None, None) => break,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                // UTF-8 never uses ASCII bytes inside a multi-byte
                // character, so byte-wise digit runs are safe.
                let p = digit_run(x, i);
                let q = digit_run(y, j);
                let (pt, qt) = (trim_zeros(&x[i..p]), trim_zeros(&y[j..q]));
                let ord = pt.len().cmp(&qt.len()).then_with(|| pt.cmp(qt));
                if ord != Ordering::Equal {
                    return ord;
                }
                if zeros == Ordering::Equal {
                    zeros = (p - i).cmp(&(q - j));
                }
                i = p;
                j = q;
            }
            (Some(&c), Some(&d)) if c.is_ascii() && d.is_ascii() => {
                i += 1;
                j += 1;
                if c != d {
                    let ord = c.to_ascii_lowercase().cmp(&d.to_ascii_lowercase());
                    if ord != Ordering::Equal {
                        return ord;
                    }
                }
            }
            _ => {
                // Both indices are on character boundaries: digit runs and
                // ASCII bytes are single characters.
                let c = a[i..].chars().next().unwrap_or_default();
                let d = b[j..].chars().next().unwrap_or_default();
                i += c.len_utf8();
                j += d.len_utf8();
                if c != d {
                    let ord = c.to_lowercase().cmp(d.to_lowercase());
                    if ord != Ordering::Equal {
                        return ord;
                    }
                }
            }
        }
    }
    zeros.then_with(|| a.cmp(b))
}

/// The end of the run of ASCII digits starting at `start`.
fn digit_run(s: &[u8], start: usize) -> usize {
    start + s[start..].iter().take_while(|b| b.is_ascii_digit()).count()
}

fn trim_zeros(s: &[u8]) -> &[u8] {
    let n = s.iter().take_while(|&&b| b == b'0').count();
    &s[n..]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{Duration, SystemTime};

    fn file(name: &str, size: u64, age_secs: u64) -> Entry {
        Entry {
            name: name.into(),
            path: PathBuf::from(name),
            kind: EntryKind::File,
            points_to_dir: false,
            size,
            modified: Some(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000 - age_secs)),
            hidden: false,
        }
    }

    fn dir(name: &str) -> Entry {
        Entry {
            kind: EntryKind::Dir,
            points_to_dir: true,
            size: 0,
            ..file(name, 0, 0)
        }
    }

    fn parent() -> Entry {
        Entry {
            kind: EntryKind::Parent,
            ..dir("..")
        }
    }

    fn sorted(order: SortOrder, mut v: Vec<Entry>) -> Vec<String> {
        order.sort(&mut v);
        v.into_iter().map(|e| e.name).collect()
    }

    fn sample() -> Vec<Entry> {
        vec![
            file("b.txt", 300, 50),
            file("file10.md", 10, 10),
            dir("zdir"),
            file("A.TXT", 20, 30),
            parent(),
            file("file2.md", 5000, 99),
            dir("adir"),
            file("Makefile", 20, 1),
        ]
    }

    #[test]
    fn natural_order() {
        let mut v = vec![
            "file10", "file2", "File1", "a01", "a1", "b", "B", "a", "x9y", "x10",
        ];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(
            v,
            ["a", "a1", "a01", "B", "b", "File1", "file2", "file10", "x9y", "x10"]
        );
        assert_eq!(natural_cmp("img_0010", "img_9"), Ordering::Greater);
        assert_eq!(
            natural_cmp("99999999999999999999999", "100000000000000000000000"),
            Ordering::Less
        );
        assert_eq!(natural_cmp("あ2", "あ10"), Ordering::Less);
    }

    /// The earlier, allocating version of `natural_cmp`, kept to check
    /// that the faster one orders names exactly the same way.
    fn reference_cmp(a: &str, b: &str) -> Ordering {
        fn run(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
            let mut s = String::new();
            while let Some(c) = it.next_if(char::is_ascii_digit) {
                s.push(c);
            }
            s
        }
        let mut x = a.chars().peekable();
        let mut y = b.chars().peekable();
        let mut zeros = Ordering::Equal;
        loop {
            match (x.peek().copied(), y.peek().copied()) {
                (None, None) => break,
                (None, Some(_)) => return Ordering::Less,
                (Some(_), None) => return Ordering::Greater,
                (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                    let p = run(&mut x);
                    let q = run(&mut y);
                    let (pt, qt) = (p.trim_start_matches('0'), q.trim_start_matches('0'));
                    let ord = pt.len().cmp(&qt.len()).then_with(|| pt.cmp(qt));
                    if ord != Ordering::Equal {
                        return ord;
                    }
                    if zeros == Ordering::Equal {
                        zeros = p.len().cmp(&q.len());
                    }
                }
                (Some(c), Some(d)) => {
                    x.next();
                    y.next();
                    if c != d {
                        let ord = c.to_lowercase().cmp(d.to_lowercase());
                        if ord != Ordering::Equal {
                            return ord;
                        }
                    }
                }
            }
        }
        zeros.then_with(|| a.cmp(b))
    }

    #[test]
    fn natural_cmp_matches_reference() {
        let alphabet: Vec<char> = "aAbZ_.-0019あア漢ÄäİßΣσ１".chars().collect();
        let mut seed: u64 = 12345;
        let mut next = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize
        };
        let mut names = Vec::new();
        for _ in 0..400 {
            let len = next() % 7;
            names.push(
                (0..len)
                    .map(|_| alphabet[next() % alphabet.len()])
                    .collect::<String>(),
            );
        }
        for a in &names {
            for b in &names {
                assert_eq!(natural_cmp(a, b), reference_cmp(a, b), "{a:?} vs {b:?}");
            }
        }
    }

    #[test]
    fn by_name_dirs_first() {
        let order = SortOrder::default();
        assert_eq!(
            sorted(order, sample()),
            [
                "..",
                "adir",
                "zdir",
                "A.TXT",
                "b.txt",
                "file2.md",
                "file10.md",
                "Makefile"
            ]
        );
        let rev = SortOrder {
            descending: true,
            ..order
        };
        // Directories stay first; `..` stays on top.
        assert_eq!(
            sorted(rev, sample()),
            [
                "..",
                "zdir",
                "adir",
                "Makefile",
                "file10.md",
                "file2.md",
                "b.txt",
                "A.TXT"
            ]
        );
        let mixed = SortOrder {
            dirs_first: false,
            ..order
        };
        assert_eq!(
            sorted(mixed, sample()),
            [
                "..",
                "A.TXT",
                "adir",
                "b.txt",
                "file2.md",
                "file10.md",
                "Makefile",
                "zdir"
            ]
        );
    }

    #[test]
    fn by_ext_size_time() {
        let mut order = SortOrder::default();
        order.pick(SortKey::Ext);
        assert_eq!(
            sorted(order, sample()),
            [
                "..",
                "adir",
                "zdir",
                "Makefile",
                "file2.md",
                "file10.md",
                "A.TXT",
                "b.txt"
            ]
        );
        order.pick(SortKey::Size); // largest first; ties by name
        assert!(order.descending);
        assert_eq!(
            sorted(order, sample()),
            [
                "..",
                "adir",
                "zdir",
                "file2.md",
                "b.txt",
                "A.TXT",
                "Makefile",
                "file10.md"
            ]
        );
        order.pick(SortKey::Time); // newest first
        assert_eq!(
            sorted(order, sample()),
            [
                "..",
                "adir",
                "zdir",
                "Makefile",
                "file10.md",
                "A.TXT",
                "b.txt",
                "file2.md"
            ]
        );
        order.pick(SortKey::Time); // same key again: oldest first
        assert!(!order.descending);
        assert_eq!(
            sorted(order, sample()),
            [
                "..",
                "adir",
                "zdir",
                "file2.md",
                "b.txt",
                "A.TXT",
                "file10.md",
                "Makefile"
            ]
        );
    }

    #[test]
    fn labels_and_parsing() {
        let mut o = SortOrder::default();
        assert_eq!(o.short_label(), "Name ↑");
        o.pick(SortKey::Time);
        o.dirs_first = false;
        assert_eq!(o.short_label(), "Time ↓ mixed");
        assert_eq!(
            o.describe(Lang::En),
            "Time, newest first, directories mixed in"
        );
        assert_eq!(o.describe(Lang::Ja), "日時、新しい順、フォルダも混ぜる");
        for k in SortKey::ALL {
            assert_eq!(k.name().parse::<SortKey>().unwrap(), k);
        }
        assert_eq!("Date".parse::<SortKey>().unwrap(), SortKey::Time);
        assert!("colour".parse::<SortKey>().is_err());
    }
}
