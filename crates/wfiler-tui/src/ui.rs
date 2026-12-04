//! Rendering. Pure function of the core state.

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;
use wfiler_core::{Action, Entry, EntryKind, Filer, Keymap, Side};

/// Draw the whole screen. Returns the number of list rows per pane, which the
/// caller uses as the page size.
pub fn draw(frame: &mut Frame, filer: &mut Filer, keymap: &Keymap) -> usize {
    let [main, status] =
        Layout::vertical([Constraint::Min(3), Constraint::Length(1)]).areas(frame.area());
    let [left, right] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(main);

    let rows = main.height.saturating_sub(2) as usize;
    let active = filer.active();
    for (side, area) in [(Side::Left, left), (Side::Right, right)] {
        filer.pane_mut(side).scroll_into_view(rows);
        draw_pane(frame, filer, side, side == active, area);
    }
    draw_status(frame, filer, keymap, status);
    rows
}

fn draw_pane(frame: &mut Frame, filer: &Filer, side: Side, focused: bool, area: Rect) {
    let pane = filer.pane(side);
    let border = if focused {
        Style::new().fg(Color::Cyan)
    } else {
        Style::new().fg(Color::DarkGray)
    };
    let mut title = format!(" {} ", pane.cwd().display());
    if pane.marked_count() > 0 {
        title.push_str(&format!("[{} marked] ", pane.marked_count()));
    }
    let block = Block::new()
        .borders(Borders::ALL)
        .border_style(border)
        .title(Span::styled(title, border.add_modifier(Modifier::BOLD)));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let width = inner.width as usize;
    let lines: Vec<Line> = pane
        .entries()
        .iter()
        .enumerate()
        .skip(pane.offset())
        .take(inner.height as usize)
        .map(|(i, e)| {
            let mut style = entry_style(e);
            if pane.is_marked(e) {
                style = style.fg(Color::Yellow).add_modifier(Modifier::BOLD);
            }
            if i == pane.cursor() && focused {
                style = style.add_modifier(Modifier::REVERSED);
            } else if i == pane.cursor() {
                style = style.add_modifier(Modifier::UNDERLINED);
            }
            Line::styled(format_row(e, pane.is_marked(e), width), style)
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}

fn entry_style(e: &Entry) -> Style {
    let s = Style::new();
    match e.kind {
        EntryKind::Parent | EntryKind::Dir => s.fg(Color::Blue).add_modifier(Modifier::BOLD),
        EntryKind::Symlink => s.fg(Color::Cyan),
        EntryKind::Other => s.fg(Color::Magenta),
        EntryKind::File if e.hidden => s.fg(Color::DarkGray),
        EntryKind::File => s,
    }
}

/// `*name/            12.3K` padded to exactly `width` columns.
fn format_row(e: &Entry, marked: bool, width: usize) -> String {
    let mark = if marked { '*' } else { ' ' };
    let mut name = e.name.clone();
    if e.is_dir_like() && e.kind != EntryKind::Parent {
        name.push(std::path::MAIN_SEPARATOR);
    }
    let size = match e.kind {
        EntryKind::Parent => String::new(),
        EntryKind::Dir => "<DIR>".into(),
        EntryKind::Symlink if e.points_to_dir => "<DIR>".into(),
        EntryKind::Symlink => "<LNK>".into(),
        _ => human_size(e.size),
    };
    let size_w = 7;
    let name_w = width.saturating_sub(1 + 1 + size_w);
    let name = truncate(&name, name_w);
    let pad = name_w.saturating_sub(display_width(&name));
    let row = format!("{mark}{name}{} {size:>size_w$}", " ".repeat(pad));
    truncate(&row, width)
}

fn human_size(n: u64) -> String {
    const UNITS: [&str; 5] = ["K", "M", "G", "T", "P"];
    if n < 1024 {
        return n.to_string();
    }
    let mut v = n as f64 / 1024.0;
    let mut unit = 0;
    while v >= 1024.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    if v < 10.0 {
        format!("{v:.1}{}", UNITS[unit])
    } else {
        format!("{v:.0}{}", UNITS[unit])
    }
}

/// Rough terminal width: CJK and other wide characters take two columns.
fn char_width(c: char) -> usize {
    let cp = c as u32;
    let wide = matches!(cp,
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF |
        0x4E00..=0x9FFF | 0xA000..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF |
        0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1F64F |
        0x1F900..=0x1F9FF | 0x20000..=0x3FFFD);
    if wide {
        2
    } else {
        1
    }
}

fn display_width(s: &str) -> usize {
    s.chars().map(char_width).sum()
}

fn truncate(s: &str, max: usize) -> String {
    if display_width(s) <= max {
        return s.to_string();
    }
    let mut out = String::new();
    let mut w = 0;
    for c in s.chars() {
        let cw = char_width(c);
        if w + cw + 1 > max {
            break;
        }
        out.push(c);
        w += cw;
    }
    if max > 0 {
        out.push('~');
    }
    out
}

fn draw_status(frame: &mut Frame, filer: &Filer, keymap: &Keymap, area: Rect) {
    let line = match filer.status() {
        Some(msg) => Line::styled(msg.to_string(), Style::new().fg(Color::Red)),
        None => {
            let hints = [
                (Action::SwitchPane, "pane"),
                (Action::ToggleMark, "mark"),
                (Action::Copy, "copy"),
                (Action::Move, "move"),
                (Action::Delete, "del"),
                (Action::ToggleHidden, "hidden"),
                (Action::Quit, "quit"),
            ];
            let spans: Vec<Span> = hints
                .iter()
                .filter_map(|(a, label)| {
                    keymap
                        .keys_for(*a)
                        .first()
                        .map(|k| Span::raw(format!(" {k}:{label} ")))
                })
                .collect();
            Line::from(spans).style(Style::new().fg(Color::DarkGray))
        }
    };
    frame.render_widget(Paragraph::new(line), area);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes() {
        assert_eq!(human_size(0), "0");
        assert_eq!(human_size(1023), "1023");
        assert_eq!(human_size(1536), "1.5K");
        assert_eq!(human_size(20 * 1024 * 1024), "20M");
    }

    #[test]
    fn truncation_respects_wide_chars() {
        assert_eq!(truncate("abc", 5), "abc");
        assert_eq!(truncate("abcdef", 4), "abc~");
        assert_eq!(display_width(&truncate("日本語ファイル", 6)), 5);
    }
}
