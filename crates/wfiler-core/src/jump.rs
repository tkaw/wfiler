//! Frequently used directories, ranked by how often and how recently
//! they were visited ("frecency", the way `zoxide` and `z` rank them), so a
//! few typed letters are enough to go back to one.
//!
//! Each time a pane shows a directory its visit count goes up by one and
//! its last visit time is set. A directory's score is its count weighted
//! by how long ago the last visit was: four times within the hour, twice
//! within the day, half within the week, a quarter after that. When the
//! counts add up to more than [`AGING_TOTAL`], all of them shrink by a
//! tenth and directories left under one visit are dropped, so old habits
//! fade. The list also keeps at most [`FrequentDirs::max`] directories,
//! dropping the lowest scores.
//!
//! The list is saved like the recent directories ([`crate::recent`]): a
//! small text file in the user's data directory, private to the owner on
//! Unix (0600, directory 0700), replaced atomically, read defensively
//! (size-capped, not read or written when someone else could change it,
//! lines that do not parse are skipped). Only the paths are
//! stored: the directories themselves are not opened or read to rank them.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::recent::{is_untrusted, read_capped, recordable, write_private};

/// The default number of directories kept.
pub const DEFAULT_MAX: usize = 200;
/// The largest number allowed in the config file.
pub const MAX_LIMIT: usize = 1000;
/// When the visit counts add up to more than this, they all age.
pub const AGING_TOTAL: f64 = 10_000.0;
/// A count saved in the file above this is not ours.
const MAX_RANK: f64 = 1e9;
const HEADER: &str = "# wfiler frequent directories v1";

const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;
const WEEK: u64 = 7 * DAY;

/// One directory with its visit count and last visit (seconds since
/// 1970).
#[derive(Debug, Clone, PartialEq)]
pub struct FrequentDir {
    pub path: PathBuf,
    pub rank: f64,
    pub last: u64,
}

impl FrequentDir {
    /// The count weighted by how recent the last visit is (at `now`).
    pub fn score(&self, now: u64) -> f64 {
        let age = now.saturating_sub(self.last);
        let weight = if age < HOUR {
            4.0
        } else if age < DAY {
            2.0
        } else if age < WEEK {
            0.5
        } else {
            0.25
        };
        self.rank * weight
    }
}

/// The frequently used directories.
#[derive(Debug, Clone, Default)]
pub struct FrequentDirs {
    dirs: Vec<FrequentDir>,
    max: usize,
    /// Where the list is saved; `None` keeps it for this session only.
    file: Option<PathBuf>,
}

/// Seconds since 1970 now (0 if the clock is before that).
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl FrequentDirs {
    /// A list that lives only as long as the program. `max` = 0 turns
    /// recording off.
    pub fn in_memory(max: usize) -> Self {
        FrequentDirs {
            dirs: Vec::new(),
            max: max.min(MAX_LIMIT),
            file: None,
        }
    }

    /// Load the list saved in `file` (a missing file is an empty list) and
    /// keep saving to it. On a read error the list starts empty and the
    /// error is returned with it; saving still goes to `file`.
    pub fn load(file: impl Into<PathBuf>, max: usize) -> (Self, Option<io::Error>) {
        let file = file.into();
        let mut list = FrequentDirs::in_memory(max);
        let err = match read_list(&file) {
            Ok(dirs) => {
                list.dirs = dirs;
                list.trim(now_secs());
                None
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => None,
            Err(e) => Some(e),
        };
        if !err.as_ref().is_some_and(is_untrusted) {
            list.file = Some(file);
        }
        (list, err)
    }

    /// Every directory, in no particular order.
    pub fn entries(&self) -> &[FrequentDir] {
        &self.dirs
    }

    /// The directories, best score at `now` first (ties: most recent
    /// first).
    pub fn ranked(&self, now: u64) -> Vec<PathBuf> {
        let mut order: Vec<&FrequentDir> = self.dirs.iter().collect();
        order.sort_by(|a, b| {
            b.score(now)
                .total_cmp(&a.score(now))
                .then(b.last.cmp(&a.last))
        });
        order.into_iter().map(|d| d.path.clone()).collect()
    }

    pub fn max(&self) -> usize {
        self.max
    }

    /// Whether directories are recorded at all (`max` > 0).
    pub fn is_enabled(&self) -> bool {
        self.max > 0
    }

    /// The file the list is saved to, if any.
    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// Count a visit to `dir` now and save.
    pub fn visit(&mut self, dir: &Path) -> io::Result<bool> {
        self.visit_at(dir, now_secs())
    }

    /// Count a visit to `dir` at `now` and save. Returns whether it was
    /// recorded.
    pub fn visit_at(&mut self, dir: &Path, now: u64) -> io::Result<bool> {
        if !self.is_enabled() || !recordable(dir) {
            return Ok(false);
        }
        match self.dirs.iter_mut().find(|d| d.path == dir) {
            Some(d) => {
                d.rank += 1.0;
                d.last = now;
            }
            None => self.dirs.push(FrequentDir {
                path: dir.to_path_buf(),
                rank: 1.0,
                last: now,
            }),
        }
        self.trim(now);
        self.save().map(|_| true)
    }

    /// Age the counts when they add up to too much, and keep at most
    /// `max` directories (the best scores at `now`).
    fn trim(&mut self, now: u64) {
        let total: f64 = self.dirs.iter().map(|d| d.rank).sum();
        if total > AGING_TOTAL {
            for d in &mut self.dirs {
                d.rank *= 0.9;
            }
            self.dirs.retain(|d| d.rank >= 1.0);
        }
        if self.dirs.len() > self.max {
            self.dirs.sort_by(|a, b| {
                b.score(now)
                    .total_cmp(&a.score(now))
                    .then(b.last.cmp(&a.last))
            });
            self.dirs.truncate(self.max);
        }
    }

    /// Take `dir` off the list and save. Returns whether it was there.
    pub fn remove(&mut self, dir: &Path) -> io::Result<bool> {
        let before = self.dirs.len();
        self.dirs.retain(|d| d.path != dir);
        if self.dirs.len() == before {
            return Ok(false);
        }
        self.save().map(|_| true)
    }

    /// Forget every directory and delete the saved file.
    pub fn clear(&mut self) -> io::Result<()> {
        self.dirs.clear();
        match &self.file {
            Some(f) => match fs::remove_file(f) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
            None => Ok(()),
        }
    }

    /// Write the list to its file (nothing when it is kept in memory).
    pub fn save(&self) -> io::Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let mut text = String::from(HEADER);
        text.push('\n');
        for d in &self.dirs {
            if let Some(s) = d.path.to_str() {
                // Counts keep two decimals: enough for aging.
                text.push_str(&format!("{:.2}\t{}\t{s}\n", d.rank, d.last));
            }
        }
        write_private(file, text.as_bytes())
    }
}

/// Parse `count<TAB>last<TAB>path` lines; anything else is skipped.
fn read_list(file: &Path) -> io::Result<Vec<FrequentDir>> {
    let text = read_capped(file)?;
    let mut out: Vec<FrequentDir> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(3, '\t');
        let (Some(rank), Some(last), Some(path)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let (Ok(rank), Ok(last)) = (rank.parse::<f64>(), last.parse::<u64>()) else {
            continue;
        };
        if !(rank.is_finite() && rank > 0.0 && rank <= MAX_RANK) {
            continue;
        }
        let path = PathBuf::from(path);
        if recordable(&path) && !out.iter().any(|d| d.path == path) {
            out.push(FrequentDir { path, rank, last });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn abs(name: &str) -> PathBuf {
        std::env::temp_dir().join(name)
    }

    const T: u64 = 1_800_000_000;

    #[test]
    fn often_and_recent_rank_first() {
        let mut j = FrequentDirs::in_memory(10);
        // "old" is visited often, but more than a week ago.
        for _ in 0..5 {
            j.visit_at(&abs("old"), T - 2 * WEEK).unwrap();
        }
        // "often" three times today, "once" once just now.
        for _ in 0..3 {
            j.visit_at(&abs("often"), T - 2 * HOUR).unwrap();
        }
        j.visit_at(&abs("once"), T).unwrap();
        // Scores: often 3 x 2 = 6, once 1 x 4 = 4, old 5 x 0.25 = 1.25.
        assert_eq!(j.ranked(T), [abs("often"), abs("once"), abs("old")]);
        // A day later "once" (1 x 2) still beats "old"; "often" 3 x 2.
        assert_eq!(
            j.ranked(T + 2 * HOUR),
            [abs("often"), abs("once"), abs("old")]
        );
        // Two more visits now put "once" first (3 x 4 = 12).
        j.visit_at(&abs("once"), T).unwrap();
        j.visit_at(&abs("once"), T).unwrap();
        assert_eq!(j.ranked(T)[0], abs("once"));
    }

    #[test]
    fn caps_ages_and_skips_bad_paths() {
        let mut j = FrequentDirs::in_memory(2);
        j.visit_at(&abs("a"), T).unwrap();
        j.visit_at(&abs("a"), T).unwrap();
        j.visit_at(&abs("b"), T - 2 * WEEK).unwrap();
        j.visit_at(&abs("c"), T).unwrap();
        // "b" has the lowest score and goes.
        assert_eq!(j.ranked(T), [abs("a"), abs("c")]);
        assert!(!j.visit_at(Path::new("relative"), T).unwrap());
        assert!(!j.visit_at(&abs("x\ny"), T).unwrap());
        assert_eq!(j.entries().len(), 2);
        // Aging: counts shrink by a tenth, those under one go.
        let mut j = FrequentDirs::in_memory(10);
        j.dirs.push(FrequentDir {
            path: abs("big"),
            rank: AGING_TOTAL,
            last: T,
        });
        j.visit_at(&abs("small"), T).unwrap();
        assert_eq!(j.entries().len(), 1);
        assert_eq!(j.entries()[0].rank, AGING_TOTAL * 0.9);
        assert!(j.remove(&abs("big")).unwrap());
        assert!(!j.remove(&abs("big")).unwrap());
    }

    #[test]
    fn zero_turns_recording_off() {
        let mut j = FrequentDirs::in_memory(0);
        assert!(!j.is_enabled());
        assert!(!j.visit_at(&abs("a"), T).unwrap());
        assert!(j.entries().is_empty());
    }

    #[test]
    fn saves_loads_and_clears() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("sub").join("jump.txt");
        let (mut j, err) = FrequentDirs::load(&file, 10);
        assert!(err.is_none(), "missing file is fine");
        let now = now_secs();
        j.visit_at(&abs("one"), now).unwrap();
        j.visit_at(&abs("二"), now).unwrap();
        j.visit_at(&abs("二"), now).unwrap();
        let (j2, err) = FrequentDirs::load(&file, 10);
        assert!(err.is_none());
        assert_eq!(j2.ranked(now), [abs("二"), abs("one")]);
        assert_eq!(j2.entries()[1].rank, 2.0);
        assert_eq!(j2.entries()[1].last, now);
        let names: Vec<_> = fs::read_dir(file.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["jump.txt"]);
        j.clear().unwrap();
        assert!(j.entries().is_empty());
        assert!(!file.exists());
        j.clear().unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("wfiler");
        let file = dir.join("jump.txt");
        let (mut j, _) = FrequentDirs::load(&file, 10);
        j.visit(&abs("a")).unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&file), 0o600);
        assert_eq!(mode(&dir), 0o700);
    }

    #[test]
    fn reading_skips_junk_and_duplicates() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("jump.txt");
        let a = abs("a");
        let a = a.display();
        let text = format!(
            "{HEADER}\r\n3\t{T}\t{a}\r\n1\t{T}\trelative\n\
             NaN\t{T}\t/x\n-1\t{T}\t/y\n1e99\t{T}\t/z\n2\tsoon\t/w\n\
             no tabs here\n\n# comment\n5\t{T}\t{a}\n"
        );
        fs::write(&file, text).unwrap();
        let (j, err) = FrequentDirs::load(&file, 10);
        assert!(err.is_none());
        assert_eq!(j.entries().len(), 1);
        assert_eq!(j.entries()[0].rank, 3.0);
    }

    #[cfg(unix)]
    #[test]
    fn file_others_can_change_is_not_read_or_written() {
        use std::os::unix::fs::PermissionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("jump.txt");
        fs::write(&file, format!("{HEADER}\n9\t{T}\t{}\n", abs("a").display())).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o666)).unwrap();
        let (mut j, err) = FrequentDirs::load(&file, 10);
        assert!(is_untrusted(&err.unwrap()));
        assert!(j.entries().is_empty());
        assert!(j.file().is_none());
        j.visit_at(&abs("b"), T).unwrap();
        assert!(fs::read_to_string(&file).unwrap().contains("/a"));
    }

    #[test]
    fn huge_file_is_not_read() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("jump.txt");
        fs::write(&file, vec![b'x'; (1 << 20) + 1]).unwrap();
        let (j, err) = FrequentDirs::load(&file, 10);
        assert!(err.is_some());
        assert!(j.entries().is_empty());
    }
}
