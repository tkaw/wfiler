//! Rough timings for large directories.
//!
//! ```text
//! cargo run --release -p wfiler-core --example bench -- DIR [DIR...]
//! ```
//!
//! For each directory: opening it in both panes (as `wfiler DIR` does),
//! typing a filter one character at a time, switching the sort order and
//! re-reading both panes. On Linux the resident memory after opening is
//! shown too. Run it twice: the first run mostly measures the disk cache.

use std::path::Path;
use std::time::{Duration, Instant};

use wfiler_core::sort::{SortKey, SortOrder};
use wfiler_core::{Action, Filer, Side};

fn main() {
    let dirs: Vec<String> = std::env::args().skip(1).collect();
    if dirs.is_empty() {
        eprintln!("usage: bench DIR [DIR...]");
        std::process::exit(2);
    }
    for dir in &dirs {
        bench(Path::new(dir));
    }
}

fn ms(d: Duration) -> String {
    format!("{:.1}ms", d.as_secs_f64() * 1000.0)
}

fn time<T>(f: impl FnOnce() -> T) -> (T, Duration) {
    let t = Instant::now();
    let v = f();
    (v, t.elapsed())
}

fn bench(dir: &Path) {
    let (filer, open) = time(|| Filer::new(dir, dir, false).expect("open"));
    let mut filer = filer;
    let n = filer.pane(Side::Left).total_count();
    println!("{} ({n} entries)", dir.display());
    println!("  open (both panes)      {}", ms(open));
    if let Some(rss) = rss() {
        println!("  memory after open      {rss}");
    }

    for query in ["file1", "ふぁいる", "*.jpg"] {
        let mut times = Vec::new();
        let mut typed = String::new();
        for c in query.chars() {
            typed.push(c);
            let (_, t) = time(|| filer.pane_mut(Side::Left).set_filter(Some(&typed)));
            times.push(ms(t));
        }
        let shown = filer.pane(Side::Left).shown_count();
        let (_, clear) = time(|| filer.pane_mut(Side::Left).set_filter(None));
        println!(
            "  filter {query:<10}      {} (shown {shown}), clear {}",
            times.join(" "),
            ms(clear)
        );
    }

    for key in [SortKey::Size, SortKey::Ext, SortKey::Name] {
        let mut order = SortOrder::default();
        order.pick(key);
        let (_, t) = time(|| filer.pane_mut(Side::Left).set_sort(order));
        println!("  sort by {:<14} {}", key.name(), ms(t));
    }
    // Back to the default so the panes match again.
    let (_, t) = time(|| filer.pane_mut(Side::Left).set_sort(SortOrder::default()));
    println!("  sort back to default   {}", ms(t));

    let (_, t) = time(|| filer.apply(Action::Refresh, 20));
    println!("  refresh both panes     {}", ms(t));
}

#[cfg(target_os = "linux")]
fn rss() -> Option<String> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = s.lines().find(|l| l.starts_with("VmRSS:"))?;
    let kb: f64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(format!("{:.0}MB", kb / 1024.0))
}

#[cfg(not(target_os = "linux"))]
fn rss() -> Option<String> {
    None
}
