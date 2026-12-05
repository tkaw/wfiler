//! The detail columns of a listing (size, modification time) and how they
//! are laid out next to the name.
//!
//! The text of each cell is fixed width, so a front end only has to pad the
//! name. [`fit`] decides which columns are shown when the pane is narrow:
//! the name always keeps at least [`MIN_NAME_WIDTH`] columns, and the
//! columns listed last are dropped first.

use std::fmt;
use std::str::FromStr;
use std::time::SystemTime;

use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::Timestamp;

use crate::entry::{Entry, EntryKind};

/// A detail column shown to the right of the name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Column {
    /// `12.3K`, `<DIR>`.
    Size,
    /// Modification time in local time: `12/04 21:05` this year,
    /// `2024/03/01` before.
    Time,
}

impl Column {
    pub const ALL: [Column; 2] = [Column::Size, Column::Time];

    /// The default columns, in screen order.
    pub const DEFAULT: [Column; 2] = [Column::Size, Column::Time];

    /// Display width of the column's cells (without the separating space).
    pub fn width(self) -> usize {
        match self {
            Column::Size => 5,
            Column::Time => 11,
        }
    }

    /// The name used in the config file.
    pub fn as_str(self) -> &'static str {
        match self {
            Column::Size => "size",
            Column::Time => "time",
        }
    }

    /// The cell for `entry`, exactly [`Column::width`] columns wide.
    pub fn cell(self, entry: &Entry, clock: &Clock) -> String {
        let w = self.width();
        match self {
            Column::Size => format!("{:>w$}", size_text(entry)),
            Column::Time => {
                let t = match entry.kind {
                    EntryKind::Parent => String::new(),
                    _ => entry.modified.map(|t| clock.format(t)).unwrap_or_default(),
                };
                format!("{t:<w$}")
            }
        }
    }
}

impl fmt::Display for Column {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Column {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s.to_ascii_lowercase().as_str() {
            "size" => Ok(Column::Size),
            "time" | "date" | "mtime" | "modified" => Ok(Column::Time),
            _ => Err(format!("unknown column {s:?} (available: size, time)")),
        }
    }
}

/// The name never gets narrower than this while a column is shown.
pub const MIN_NAME_WIDTH: usize = 16;

/// The columns that fit in a row `width` cells wide, keeping their order.
///
/// A row is: mark (1), name (at least [`MIN_NAME_WIDTH`]), then a space
/// and the cell for each column. Columns are dropped from the end of
/// `wanted` until the rest fits.
pub fn fit(wanted: &[Column], width: usize) -> Vec<Column> {
    let mut cols = wanted.to_vec();
    while !cols.is_empty() && 1 + MIN_NAME_WIDTH + columns_width(&cols) > width {
        cols.pop();
    }
    cols
}

/// Width taken by `cols`, each with its separating space.
pub fn columns_width(cols: &[Column]) -> usize {
    cols.iter().map(|c| c.width() + 1).sum()
}

/// `1023`, `1.5K`, `20M`: at most 5 characters (up to 1023 bytes as is,
/// then K / M / G / T / P / E with one decimal below 10).
pub fn human_size(n: u64) -> String {
    const UNITS: [&str; 6] = ["K", "M", "G", "T", "P", "E"];
    if n < 1024 {
        return n.to_string();
    }
    let mut v = n as f64 / 1024.0;
    let mut unit = 0;
    // Move up a unit when the number would round to 1024 or more, so
    // 1023.9K shows as 1.0M rather than 1024K.
    while v.round() >= 1024.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    if v < 9.95 {
        format!("{v:.1}{}", UNITS[unit])
    } else {
        format!("{v:.0}{}", UNITS[unit])
    }
}

fn size_text(e: &Entry) -> String {
    match e.kind {
        EntryKind::Parent => String::new(),
        EntryKind::Dir => "<DIR>".into(),
        EntryKind::Symlink if e.points_to_dir => "<DIR>".into(),
        EntryKind::Symlink => "<LNK>".into(),
        _ => human_size(e.size),
    }
}

/// Formats times relative to "now" in the local time zone. Make one per
/// screen update, not per row.
#[derive(Debug, Clone)]
pub struct Clock {
    year: i16,
    tz: TimeZone,
}

impl Clock {
    pub fn now() -> Self {
        let tz = TimeZone::system();
        Clock {
            year: tz.to_datetime(Timestamp::now()).year(),
            tz,
        }
    }

    /// A clock whose current year is `year`, in UTC (for tests).
    pub fn with_year(year: i16) -> Self {
        Clock {
            year,
            tz: TimeZone::UTC,
        }
    }

    /// `12/04 21:05` in the current year, `2024/03/01` otherwise
    /// (including times in the future of another year).
    pub fn format(&self, t: SystemTime) -> String {
        match Timestamp::try_from(t) {
            Ok(ts) => self.format_civil(self.tz.to_datetime(ts)),
            // Outside the range jiff can represent (years -9999..=9999).
            Err(_) => "????/??/??".to_string(),
        }
    }

    fn format_civil(&self, t: DateTime) -> String {
        if t.year() == self.year {
            t.strftime("%m/%d %H:%M").to_string()
        } else {
            t.strftime("%Y/%m/%d").to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(y: i16, mo: i8, d: i8, h: i8, mi: i8) -> DateTime {
        jiff::civil::date(y, mo, d).at(h, mi, 0, 0)
    }

    #[test]
    fn sizes() {
        assert_eq!(human_size(0), "0");
        assert_eq!(human_size(1023), "1023");
        assert_eq!(human_size(1024), "1.0K");
        assert_eq!(human_size(1536), "1.5K");
        assert_eq!(human_size(10 * 1024 - 1), "10K");
        assert_eq!(human_size(1023 * 1024), "1023K");
        assert_eq!(human_size(1024 * 1024 - 1), "1.0M");
        assert_eq!(human_size(20 * 1024 * 1024), "20M");
        assert_eq!(human_size(3 * 1024 * 1024 * 1024), "3.0G");
        assert_eq!(human_size(u64::MAX), "16E");
        for n in [
            0,
            999,
            1023,
            1024,
            10_239,
            1_048_575,
            1 << 40,
            1 << 50,
            u64::MAX,
        ] {
            assert!(human_size(n).len() <= 5, "{n} -> {}", human_size(n));
        }
    }

    #[test]
    fn times() {
        let c = Clock::with_year(2026);
        assert_eq!(c.format_civil(at(2026, 12, 4, 21, 5)), "12/04 21:05");
        assert_eq!(c.format_civil(at(2026, 1, 1, 0, 0)), "01/01 00:00");
        assert_eq!(c.format_civil(at(2024, 3, 1, 9, 30)), "2024/03/01");
        assert_eq!(c.format_civil(at(2027, 1, 2, 0, 0)), "2027/01/02");
        assert_eq!(c.format_civil(at(1999, 12, 31, 23, 59)), "1999/12/31");

        let t = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_796_418_300);
        assert_eq!(c.format(t), "12/04 21:05"); // 2026-12-04T21:05:00Z
        assert_eq!(Clock::with_year(2025).format(t), "2026/12/04");
    }

    #[test]
    fn cells_have_fixed_width() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("f"), "hello").unwrap();
        std::fs::create_dir(tmp.path().join("d")).unwrap();
        let entries =
            crate::entry::read_dir(tmp.path(), false, &crate::sort::SortOrder::default()).unwrap();
        let clock = Clock::now();
        for e in &entries {
            for c in Column::ALL {
                assert_eq!(c.cell(e, &clock).chars().count(), c.width(), "{c} {e:?}");
            }
        }
        let f = entries.iter().find(|e| e.name == "f").unwrap();
        assert_eq!(Column::Size.cell(f, &clock), "    5");
        let d = entries.iter().find(|e| e.name == "d").unwrap();
        assert_eq!(Column::Size.cell(d, &clock), "<DIR>");
        assert!(Column::Time.cell(d, &clock).trim().len() >= 10);
        let parent = &entries[0];
        assert_eq!(Column::Time.cell(parent, &clock).trim(), "");
    }

    #[test]
    fn narrow_rows_drop_columns_from_the_end() {
        let all = [Column::Size, Column::Time];
        let full = 1 + MIN_NAME_WIDTH + 6 + 12;
        assert_eq!(fit(&all, 80), all);
        assert_eq!(fit(&all, full), all);
        assert_eq!(fit(&all, full - 1), [Column::Size]);
        assert_eq!(fit(&all, 1 + MIN_NAME_WIDTH + 6), [Column::Size]);
        assert_eq!(fit(&all, 1 + MIN_NAME_WIDTH + 5), []);
        assert_eq!(fit(&[Column::Time, Column::Size], full - 1), [Column::Time]);
        assert_eq!(fit(&[], 10), []);
    }

    #[test]
    fn parse_names() {
        assert_eq!("size".parse::<Column>(), Ok(Column::Size));
        assert_eq!("Time".parse::<Column>(), Ok(Column::Time));
        assert_eq!("date".parse::<Column>(), Ok(Column::Time));
        assert!("owner".parse::<Column>().is_err());
    }
}
