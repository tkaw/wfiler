//! Rendering. Pure function of the core state.

use ratatui::layout::Position;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Gauge, Paragraph};
use ratatui::Frame;
use wfiler_core::{
    Action, Dialog, Entry, EntryKind, Filer, HelpLine, HelpView, Keymap, LineInput, Progress,
    Prompt, PromptKind, Side,
};

/// Draw the whole screen. Returns the number of list rows per pane, which the
/// caller uses as the page size.
pub fn draw(
    frame: &mut Frame,
    filer: &mut Filer,
    keymap: &Keymap,
    help: Option<&mut HelpView>,
) -> usize {
    let progress = filer.job_progress();
    let progress_h = if progress.is_some() { 2 } else { 0 };
    let [main, progress_area, status] = Layout::vertical([
        Constraint::Min(3),
        Constraint::Length(progress_h),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    let [left, right] =
        Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)]).areas(main);

    let rows = main.height.saturating_sub(2) as usize;
    let active = filer.active();
    for (side, area) in [(Side::Left, left), (Side::Right, right)] {
        filer.pane_mut(side).scroll_into_view(rows);
        draw_pane(frame, filer, side, side == active, area);
    }
    if let Some(p) = &progress {
        draw_progress(frame, p, keymap, progress_area);
    }
    match filer.prompt() {
        Some(prompt) => draw_prompt(frame, prompt, status),
        None => draw_status(frame, filer, keymap, status),
    }
    if let Some(help) = help {
        draw_help(frame, help, main);
    }
    if let Some(dialog) = filer.dialog() {
        draw_dialog(frame, dialog, frame.area());
    }
    rows
}

/// The key list in a large centered box over the panes.
fn draw_help(frame: &mut Frame, help: &mut HelpView, area: Rect) {
    let keys_w = help.keys_width().max(8);
    let desc_w = help
        .lines()
        .iter()
        .map(|l| match l {
            HelpLine::Entry(e) => display_width(&e.description),
            HelpLine::Heading(t) => display_width(t).saturating_sub(keys_w + 2),
            HelpLine::Blank => 0,
        })
        .max()
        .unwrap_or(0);
    let w = (keys_w + 2 + desc_w + 4).max(40).min(area.width as usize) as u16;
    let h = (help.lines().len() as u16 + 2).min(area.height);
    let rect = Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    };
    let accent = Style::new().fg(Color::Cyan);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_style(accent)
        .title(Span::styled(" Keys ", accent.add_modifier(Modifier::BOLD)));
    let inner = block.inner(rect).inner(ratatui::layout::Margin::new(1, 0));
    help.set_height(inner.height as usize);
    let total = help.lines().len();
    let block = if total > inner.height as usize {
        let first = help.offset() + 1;
        let last = (help.offset() + inner.height as usize).min(total);
        block
            .title_bottom(Line::styled(format!(" {first}-{last}/{total} "), accent).right_aligned())
    } else {
        block
    };
    frame.render_widget(Clear, rect);
    frame.render_widget(block, rect);

    let desc_room = (inner.width as usize).saturating_sub(keys_w + 2);
    let lines: Vec<Line> = help
        .lines()
        .iter()
        .skip(help.offset())
        .take(inner.height as usize)
        .map(|l| match l {
            HelpLine::Heading(t) => Line::styled(t.clone(), accent.add_modifier(Modifier::BOLD)),
            HelpLine::Blank => Line::raw(""),
            HelpLine::Entry(e) => {
                let keys = e.keys_text();
                let key_style = if e.keys.is_empty() {
                    Style::new().fg(Color::DarkGray)
                } else {
                    Style::new().fg(Color::Yellow)
                };
                let pad = keys_w.saturating_sub(display_width(&keys));
                Line::from(vec![
                    Span::styled(format!("{keys}{}", " ".repeat(pad)), key_style),
                    Span::raw("  "),
                    Span::raw(truncate(&e.description, desc_room)),
                ])
            }
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
}

/// A centered box with the dialog's title, body and options (or text field).
fn draw_dialog(frame: &mut Frame, dialog: &Dialog, area: Rect) {
    let accent = if dialog.danger {
        Color::Red
    } else {
        Color::Cyan
    };
    let mut lines: Vec<Line> = dialog.lines.iter().map(|l| Line::raw(l.clone())).collect();
    let input = dialog.input();
    if input.is_some() {
        lines.push(Line::raw(""));
        lines.push(Line::styled(
            "Enter: OK   Esc: cancel",
            Style::new().fg(Color::DarkGray),
        ));
    } else {
        let default = dialog.default_choice();
        let spans: Vec<Span> = dialog
            .options()
            .iter()
            .flat_map(|o| {
                let mut style = Style::new().fg(accent);
                if o.choice == default {
                    style = style.add_modifier(Modifier::REVERSED);
                }
                [
                    Span::styled(format!("[{}] {}", o.key, o.label), style),
                    Span::raw("  "),
                ]
            })
            .collect();
        lines.push(Line::raw(""));
        lines.push(Line::from(spans));
    }

    let content_w = lines
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| display_width(&s.content))
                .sum::<usize>()
        })
        .chain([display_width(&dialog.title) + 2, 40])
        .max()
        .unwrap_or(40);
    let w = (content_w as u16 + 4).min(area.width);
    // Input dialogs get one extra row for the text field.
    let h = (lines.len() as u16 + 2 + u16::from(input.is_some())).min(area.height);
    let rect = Rect {
        x: area.x + (area.width - w) / 2,
        y: area.y + (area.height - h) / 2,
        width: w,
        height: h,
    };
    frame.render_widget(Clear, rect);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_style(Style::new().fg(accent))
        .title(Span::styled(
            format!(" {} ", dialog.title),
            Style::new().fg(accent).add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(rect).inner(ratatui::layout::Margin::new(1, 0));
    frame.render_widget(block, rect);

    let mut body = inner;
    if let Some(input) = input {
        let field = Rect { height: 1, ..inner };
        draw_input(frame, input, field);
        body.y += 1;
        body.height = body.height.saturating_sub(1);
    }
    frame.render_widget(Paragraph::new(lines), body);
}

/// A one-line text field that scrolls horizontally to keep the cursor visible.
fn draw_input(frame: &mut Frame, input: &LineInput, area: Rect) {
    let width = area.width as usize;
    let chars: Vec<char> = input.text().chars().collect();
    let before: usize = chars[..input.cursor()].iter().map(|c| char_width(*c)).sum();
    // Skip leading characters until the cursor fits.
    let mut skip = 0;
    let mut skipped_w = 0;
    while before - skipped_w + 1 > width && skip < chars.len() {
        skipped_w += char_width(chars[skip]);
        skip += 1;
    }
    let visible: String = chars[skip..].iter().collect();
    frame.render_widget(
        Paragraph::new(truncate(&visible, width))
            .style(Style::new().bg(Color::DarkGray).fg(Color::White)),
        area,
    );
    let x = area.x + (before - skipped_w).min(width.saturating_sub(1)) as u16;
    frame.set_cursor_position(Position::new(x, area.y));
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
    let mut block = Block::new()
        .borders(Borders::ALL)
        .border_style(border)
        .title(Span::styled(title, border.add_modifier(Modifier::BOLD)));
    block = block.title_bottom(Line::styled(
        format!(" {} ", pane.sort().short_label()),
        border,
    ));
    if let Some(filter) = pane.filter() {
        let text = format!(
            " Filter: {filter}  {}/{} ",
            pane.shown_count(),
            pane.total_count()
        );
        block = block.title_bottom(
            Line::styled(
                text,
                Style::new().fg(Color::Yellow).add_modifier(Modifier::BOLD),
            )
            .right_aligned(),
        );
    }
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

/// Two rows: a bar with counts, then the current file and the cancel key.
fn draw_progress(frame: &mut Frame, p: &Progress, keymap: &Keymap, area: Rect) {
    let [bar, info] = Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(area);
    frame.render_widget(
        Gauge::default()
            .ratio(p.fraction())
            .label(progress_label(p))
            .use_unicode(true)
            .gauge_style(Style::new().fg(Color::Cyan).bg(Color::Black)),
        bar,
    );

    let state = if p.cancelling {
        "Cancelling"
    } else if p.waiting {
        "Waiting for answer"
    } else {
        p.kind.present()
    };
    let hint = match keymap.keys_for(Action::CancelJob).first() {
        Some(k) if !p.cancelling => format!(" {k}:cancel "),
        _ => String::new(),
    };
    let current = p
        .current
        .as_ref()
        .map(|c| c.display().to_string())
        .unwrap_or_default();
    let width = info.width as usize;
    let head = format!(" {state}: ");
    let room = width.saturating_sub(display_width(&head) + display_width(&hint));
    let current = truncate_start(&current, room);
    let pad = room.saturating_sub(display_width(&current));
    let line = Line::from(vec![
        Span::styled(head, Style::new().fg(Color::Cyan)),
        Span::raw(current),
        Span::raw(" ".repeat(pad)),
        Span::styled(hint, Style::new().fg(Color::DarkGray)),
    ]);
    frame.render_widget(Paragraph::new(line), info);
}

/// "42%  12/340 files  1.2G/4.5G  35M/s"
fn progress_label(p: &Progress) -> String {
    if p.scanning {
        return format!(
            "Counting... {} files  {}",
            p.files_total,
            human_size(p.bytes_total)
        );
    }
    let mut s = format!(
        "{:.0}%  {}/{} files",
        p.fraction() * 100.0,
        p.files_done.min(p.files_total),
        p.files_total
    );
    if p.bytes_total > 0 {
        s.push_str(&format!(
            "  {}/{}",
            human_size(p.bytes_done.min(p.bytes_total)),
            human_size(p.bytes_total)
        ));
    }
    if let Some(rate) = p.bytes_per_sec() {
        s.push_str(&format!("  {}/s", human_size(rate as u64)));
    }
    s
}

/// Keep the end of `s` (the file name) when it is too long: "~ir/file.txt".
fn truncate_start(s: &str, max: usize) -> String {
    if display_width(s) <= max {
        return s.to_string();
    }
    if max == 0 {
        return String::new();
    }
    let mut kept: Vec<char> = Vec::new();
    let mut w = 0;
    for c in s.chars().rev() {
        let cw = char_width(c);
        if w + cw + 1 > max {
            break;
        }
        kept.push(c);
        w += cw;
    }
    std::iter::once('~').chain(kept.into_iter().rev()).collect()
}

/// The search / filter line in place of the status bar:
/// `/ query          3/12  Enter:ok Esc:cancel Up/Down:prev/next`.
fn draw_prompt(frame: &mut Frame, prompt: &Prompt, area: Rect) {
    let label = match prompt.kind {
        PromptKind::Search => " / ",
        PromptKind::Filter => " Filter: ",
    };
    let (info, info_style) = if prompt.no_match() {
        (" no match ".to_string(), Style::new().fg(Color::Red))
    } else if prompt.input().text().is_empty() {
        (String::new(), Style::new())
    } else if prompt.kind == PromptKind::Search {
        (
            format!(" {}/{} ", prompt.match_position(), prompt.match_count()),
            Style::new().fg(Color::Green),
        )
    } else {
        (
            format!(" {} ", prompt.match_count()),
            Style::new().fg(Color::Green),
        )
    };
    let hint = " Enter:ok Esc:cancel Up/Down:prev/next ";
    let width = area.width as usize;
    let label_w = display_width(label);
    // Drop the hint first, then the match info, on narrow terminals.
    let mut right = vec![Span::styled(info.clone(), info_style)];
    if width >= label_w + 12 + display_width(&info) + display_width(hint) {
        right.push(Span::styled(hint, Style::new().fg(Color::DarkGray)));
    } else if width < label_w + 12 + display_width(&info) {
        right.clear();
    }
    let right_w: usize = right.iter().map(|s| display_width(&s.content)).sum();
    let field_w = width.saturating_sub(label_w + right_w) as u16;
    let [label_area, field, right_area] = Layout::horizontal([
        Constraint::Length(label_w as u16),
        Constraint::Length(field_w),
        Constraint::Length(right_w as u16),
    ])
    .areas(area);
    let accent = if prompt.no_match() {
        Color::Red
    } else {
        Color::Cyan
    };
    frame.render_widget(
        Paragraph::new(Span::styled(
            label,
            Style::new().fg(accent).add_modifier(Modifier::BOLD),
        )),
        label_area,
    );
    draw_input(frame, prompt.input(), field);
    frame.render_widget(Paragraph::new(Line::from(right)), right_area);
}

fn draw_status(frame: &mut Frame, filer: &Filer, keymap: &Keymap, area: Rect) {
    let line = match filer.status() {
        Some(msg) if filer.status_is_error() => {
            Line::styled(msg.to_string(), Style::new().fg(Color::Red))
        }
        Some(msg) => Line::styled(msg.to_string(), Style::new().fg(Color::Green)),
        None => {
            // Help comes first so it stays visible on narrow terminals.
            let hints = [
                (Action::Help, "help"),
                (Action::SwitchPane, "pane"),
                (Action::ToggleMark, "mark"),
                (Action::Search, "search"),
                (Action::Filter, "filter"),
                (Action::Sort, "sort"),
                (Action::Copy, "copy"),
                (Action::Move, "move"),
                (Action::Delete, "del"),
                (Action::Rename, "rename"),
                (Action::MakeDir, "mkdir"),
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
        assert_eq!(truncate_start("abcdef", 4), "~def");
        assert_eq!(truncate_start("abc", 4), "abc");
        assert_eq!(display_width(&truncate_start("ファイル", 5)), 5);
    }
}

#[cfg(test)]
mod help_tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    use wfiler_core::{Config, HelpOutcome};

    fn screen(term: &Terminal<TestBackend>) -> String {
        let buf = term.backend().buffer();
        (0..buf.area.height)
            .map(|y| {
                (0..buf.area.width)
                    .map(|x| buf[(x, y)].symbol())
                    .collect::<String>()
                    + "\n"
            })
            .collect()
    }

    #[test]
    fn help_shows_configured_keys_and_scrolls() {
        let tmp = tempfile::tempdir().unwrap();
        let mut filer = Filer::new(tmp.path(), tmp.path(), false).unwrap();
        let cfg = Config::from_toml("[keys]\ncursor_up = [\"Up\", \"Ctrl+p\"]").unwrap();
        let mut help = HelpView::new(&cfg.keymap);
        let mut term = Terminal::new(TestBackend::new(80, 20)).unwrap();
        term.draw(|f| {
            draw(f, &mut filer, &cfg.keymap, Some(&mut help));
        })
        .unwrap();
        let s = screen(&term);
        if std::env::var_os("WFILER_PRINT_HELP").is_some() {
            println!("{s}");
        }
        assert!(s.contains(" Keys "));
        assert!(s.contains("Up Ctrl+p"));
        assert!(s.contains("Cursor up"));
        assert!(s.contains("/"), "scroll position shown when it overflows");

        assert_eq!(
            help.handle_key("End".parse().unwrap(), &cfg.keymap),
            HelpOutcome::Continue
        );
        term.draw(|f| {
            draw(f, &mut filer, &cfg.keymap, Some(&mut help));
        })
        .unwrap();
        let s = screen(&term);
        if std::env::var_os("WFILER_PRINT_HELP").is_some() {
            println!("{s}");
        }
        assert!(s.contains("In this help"));
    }

    #[test]
    fn search_line_and_filter_title() {
        let tmp = tempfile::tempdir().unwrap();
        for n in ["報告書.txt", "memo.txt", "photo.jpg"] {
            std::fs::write(tmp.path().join(n), "").unwrap();
        }
        let mut filer = Filer::new(tmp.path(), tmp.path(), false).unwrap();
        let cfg = Config::default();
        let mut term = Terminal::new(TestBackend::new(100, 12)).unwrap();
        let mut render = |filer: &mut Filer| {
            term.draw(|f| {
                draw(f, filer, &cfg.keymap, None);
            })
            .unwrap();
            let s = screen(&term);
            if std::env::var_os("WFILER_PRINT_HELP").is_some() {
                println!("{s}");
            }
            s
        };

        filer.apply(Action::Search, 10);
        for c in "報告".chars() {
            filer.edit_prompt(|i| i.insert(c));
        }
        let s = render(&mut filer);
        let last = s.lines().last().unwrap();
        assert!(last.starts_with(" / 報"), "{last}");
        assert!(last.contains("1/1"), "{last}");
        filer.prompt_accept();

        filer.apply(Action::Filter, 10);
        for c in "*.txt".chars() {
            filer.edit_prompt(|i| i.insert(c));
        }
        let s = render(&mut filer);
        assert!(s.lines().last().unwrap().starts_with(" Filter: *.txt"));
        assert!(
            s.contains("Filter: *.txt  2/3"),
            "pane title shows the filter"
        );
        assert!(!s.contains("photo.jpg") || s.matches("photo.jpg").count() == 1);

        filer.edit_prompt(|i| i.insert('x'));
        let s = render(&mut filer);
        assert!(s.contains("no match"));
    }

    #[test]
    fn sort_label_and_menu() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("a.txt"), "").unwrap();
        let mut filer = Filer::new(tmp.path(), tmp.path(), false).unwrap();
        let cfg = Config::default();
        let mut term = Terminal::new(TestBackend::new(100, 14)).unwrap();
        let mut render = |filer: &mut Filer| {
            term.draw(|f| {
                draw(f, filer, &cfg.keymap, None);
            })
            .unwrap();
            let s = screen(&term);
            if std::env::var_os("WFILER_PRINT_HELP").is_some() {
                println!("{s}");
            }
            s
        };
        assert_eq!(render(&mut filer).matches(" Name ↑ ").count(), 2);

        filer.apply(Action::Sort, 10);
        let s = render(&mut filer);
        assert!(s.contains("Now: Name, A to Z, directories first"));
        assert!(s.contains("[t] Time"));
        filer.choose(wfiler_core::Choice::Pick('t'));
        let s = render(&mut filer);
        assert!(s.contains(" Time ↓ "), "{s}");
        assert!(s.contains(" Name ↑ "), "the other pane keeps its order");
        assert!(s.contains("Sort: Time, newest first"));
    }
}
