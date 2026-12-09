//! crossterm mouse events → actions, using where things were drawn.

use std::time::Instant;

use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;
use wfiler_core::mouse::WHEEL_STEP;
use wfiler_core::{
    Action, ClickTracker, Filer, GrepCommand, HelpView, Outcome, PickerCommand, Side, SyncCommand,
};

use crate::ui::HitMap;

/// What a press landed on, for telling double clicks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// An entry (by index) of a pane.
    Entry(Side, usize),
    /// A directory (by row among the shown ones) of the directory list.
    Picked(usize),
    /// A hit (by row among the shown ones) of the content search results.
    Hit(usize),
}

/// A double click is two presses on the same target.
pub type Clicks = ClickTracker<Target>;

/// Handle one mouse event. `hits` is the last drawn screen.
pub fn handle(
    filer: &mut Filer,
    ev: MouseEvent,
    hits: &HitMap,
    help: &mut Option<HelpView>,
    clicks: &mut Clicks,
    now: Instant,
) -> Outcome {
    let pos = Position::new(ev.column, ev.row);
    let press = match ev.kind {
        MouseEventKind::Down(b) => Some(b),
        _ => None,
    };
    let wheel = match ev.kind {
        MouseEventKind::ScrollUp => -WHEEL_STEP,
        MouseEventKind::ScrollDown => WHEEL_STEP,
        _ => 0,
    };
    if press.is_some() {
        // Anything but a click on a list entry breaks a double click.
        clicks_hold(clicks, filer, hits, pos, press);
    }

    // A dialog takes every click: only its answers do something, so a
    // stray click never confirms anything.
    if filer.dialog().is_some() {
        if press == Some(MouseButton::Left) {
            if let Some(choice) = hits.button_at(pos) {
                return filer.choose(choice);
            }
        }
        return Outcome::Continue;
    }

    if filer.picker().is_some() {
        return picker_mouse(filer, hits, pos, press, wheel, clicks, now);
    }

    if filer.grep().is_some() {
        return grep_mouse(filer, hits, pos, press, wheel, clicks, now);
    }

    if filer.folder_sync().is_some() {
        return sync_mouse(filer, hits, pos, press, wheel, clicks, now);
    }

    // The properties: the wheel scrolls, a click outside closes them.
    if let Some(props) = filer.properties_mut() {
        if wheel != 0 {
            props.scroll_by(wheel);
        } else if press.is_some() && !hits.properties.is_some_and(|r| r.contains(pos)) {
            filer.close_properties();
        }
        return Outcome::Continue;
    }

    if let Some(view) = help.as_mut() {
        if wheel != 0 {
            view.scroll_by(wheel);
        } else if press.is_some() && !hits.help.is_some_and(|r| r.contains(pos)) {
            *help = None;
        }
        return Outcome::Continue;
    }

    // The wheel scrolls the preview; clicks there do nothing.
    if hits.preview.is_some_and(|r| r.contains(pos)) {
        if wheel != 0 {
            filer.scroll_preview(wheel);
        }
        return Outcome::Continue;
    }

    let Some((side, row)) = hits.pane_at(pos) else {
        return Outcome::Continue;
    };
    if wheel != 0 {
        filer.scroll(side, wheel);
        return Outcome::Continue;
    }
    match press {
        Some(MouseButton::Left) => {
            if !filer.click(side, row) {
                clicks.reset();
                return Outcome::Continue;
            }
            let at = filer.pane(side).cursor();
            if clicks.press(Target::Entry(side, at), now) {
                // Same as Enter: directories are entered, files go through
                // the usual safety questions before they are opened.
                return filer.apply(Action::Open, hits.rows);
            }
        }
        Some(MouseButton::Right) => {
            filer.click_mark(side, row);
        }
        _ => {}
    }
    Outcome::Continue
}

/// The directory list is open: the wheel moves in it, a click picks a
/// row (a double click goes there), a click on a command hint runs it, and
/// a click outside the list closes it.
fn picker_mouse(
    filer: &mut Filer,
    hits: &HitMap,
    pos: Position,
    press: Option<MouseButton>,
    wheel: isize,
    clicks: &mut Clicks,
    now: Instant,
) -> Outcome {
    if wheel != 0 {
        if let Some(p) = filer.picker_mut() {
            p.scroll(wheel);
        }
        return Outcome::Continue;
    }
    if press != Some(MouseButton::Left) {
        return Outcome::Continue;
    }
    if let Some(cmd) = hits.picker_command_at(pos) {
        return filer.picker_command(cmd);
    }
    let inside = hits.picker.as_ref().is_some_and(|p| p.area.contains(pos));
    if !inside {
        return filer.picker_command(PickerCommand::Close);
    }
    let Some(row) = hits.picker_row_at(pos) else {
        return Outcome::Continue;
    };
    let Some(picker) = filer.picker_mut() else {
        return Outcome::Continue;
    };
    if !picker.click_row(row) {
        clicks.reset();
        return Outcome::Continue;
    }
    if clicks.press(Target::Picked(picker.cursor()), now) {
        return filer.picker_command(PickerCommand::Open);
    }
    Outcome::Continue
}

/// The content search results are open: the wheel moves in them, a
/// click picks a hit (a double click goes to its file), and a click on a
/// command hint runs it. Clicks outside do nothing, so a stray click
/// neither stops the search nor loses the results.
fn grep_mouse(
    filer: &mut Filer,
    hits: &HitMap,
    pos: Position,
    press: Option<MouseButton>,
    wheel: isize,
    clicks: &mut Clicks,
    now: Instant,
) -> Outcome {
    if wheel != 0 {
        if let Some(g) = filer.grep_mut() {
            g.scroll(wheel);
        }
        return Outcome::Continue;
    }
    if press != Some(MouseButton::Left) {
        return Outcome::Continue;
    }
    if let Some(cmd) = hits.grep_command_at(pos) {
        return filer.grep_command(cmd);
    }
    let Some(row) = hits.grep_row_at(pos) else {
        return Outcome::Continue;
    };
    let Some(grep) = filer.grep_mut() else {
        return Outcome::Continue;
    };
    if !grep.click_row(row) {
        clicks.reset();
        return Outcome::Continue;
    }
    if clicks.press(Target::Hit(grep.cursor()), now) {
        return filer.grep_command(GrepCommand::Open);
    }
    Outcome::Continue
}

/// The sub-folder comparison list is open: the wheel moves in it, a
/// click picks a file (a double click goes to it), and a click on a
/// command hint runs it. Clicks outside do nothing.
fn sync_mouse(
    filer: &mut Filer,
    hits: &HitMap,
    pos: Position,
    press: Option<MouseButton>,
    wheel: isize,
    clicks: &mut Clicks,
    now: Instant,
) -> Outcome {
    if wheel != 0 {
        if let Some(s) = filer.folder_sync_mut() {
            s.scroll(wheel);
        }
        return Outcome::Continue;
    }
    if press != Some(MouseButton::Left) {
        return Outcome::Continue;
    }
    if let Some(cmd) = hits.sync_command_at(pos) {
        return filer.sync_command(cmd);
    }
    let Some(row) = hits.sync_row_at(pos) else {
        return Outcome::Continue;
    };
    let Some(sync) = filer.folder_sync_mut() else {
        return Outcome::Continue;
    };
    if !sync.click_row(row) {
        clicks.reset();
        return Outcome::Continue;
    }
    if clicks.press(Target::Hit(sync.cursor()), now) {
        return filer.sync_command(SyncCommand::Open);
    }
    Outcome::Continue
}

/// Forget the last click unless this is a left press on a list row of
/// a pane (or of the directory list) with nothing in front of it.
fn clicks_hold(
    clicks: &mut Clicks,
    filer: &Filer,
    hits: &HitMap,
    pos: Position,
    press: Option<MouseButton>,
) {
    let on_list = if filer.picker().is_some() {
        hits.picker_row_at(pos).is_some()
    } else if filer.grep().is_some() {
        hits.grep_row_at(pos).is_some()
    } else if filer.folder_sync().is_some() {
        hits.sync_row_at(pos).is_some()
    } else {
        matches!(hits.pane_at(pos), Some((_, Some(_)))) && hits.help.is_none()
    };
    if press != Some(MouseButton::Left) || !on_list || filer.dialog().is_some() {
        clicks.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::crossterm::event::KeyModifiers;
    use std::time::Duration;
    use wfiler_core::Config;

    fn mouse(kind: MouseEventKind, x: u16, y: u16) -> MouseEvent {
        MouseEvent {
            kind,
            column: x,
            row: y,
            modifiers: KeyModifiers::NONE,
        }
    }

    /// Draw `filer` on an 80x20 test screen and return the hit map.
    fn draw(filer: &mut Filer, help: Option<&mut HelpView>) -> HitMap {
        let cfg = Config::default();
        let mut term = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 20)).unwrap();
        let mut hits = HitMap::default();
        term.draw(|f| hits = crate::ui::draw(f, filer, &cfg.keymap, help))
            .unwrap();
        hits
    }

    /// Screen position of `name` in the list of `side`.
    fn spot(filer: &Filer, hits: &HitMap, side: Side, name: &str) -> (u16, u16) {
        let pane = filer.pane(side);
        let i = pane.entries().iter().position(|e| e.name == name).unwrap();
        let list = hits.panes.iter().find(|p| p.0 == side).unwrap().2;
        (list.x + 2, list.y + (i - pane.offset()) as u16)
    }

    #[test]
    fn click_double_click_wheel_and_dialog_buttons() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        std::fs::create_dir(a.path().join("sub")).unwrap();
        for n in 0..30 {
            std::fs::write(b.path().join(format!("f{n:02}")), "").unwrap();
        }
        let mut f = Filer::new(a.path(), b.path(), false).unwrap();
        let mut help = None;
        let mut clicks = Clicks::default();
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let left = MouseEventKind::Down(MouseButton::Left);

        // Click on the right pane: it becomes active, cursor on f03.
        let hits = draw(&mut f, None);
        let (x, y) = spot(&f, &hits, Side::Right, "f03");
        handle(&mut f, mouse(left, x, y), &hits, &mut help, &mut clicks, t0);
        assert_eq!(f.active(), Side::Right);
        assert_eq!(f.active_pane().current().unwrap().name, "f03");

        // The wheel over the left pane moves it, not the active one.
        let (lx, ly) = spot(&f, &hits, Side::Left, "sub");
        let down = mouse(MouseEventKind::ScrollDown, lx, ly);
        handle(&mut f, down, &hits, &mut help, &mut clicks, t0);
        assert_eq!(f.active(), Side::Right);
        let down = mouse(MouseEventKind::ScrollDown, x, y);
        handle(&mut f, down, &hits, &mut help, &mut clicks, t0);
        assert_eq!(f.active_pane().current().unwrap().name, "f06");

        // Double click on a directory enters it; slow clicks do not.
        let hits = draw(&mut f, None);
        let (x, y) = spot(&f, &hits, Side::Left, "sub");
        handle(&mut f, mouse(left, x, y), &hits, &mut help, &mut clicks, t0);
        let late = t0 + ms(2000);
        handle(
            &mut f,
            mouse(left, x, y),
            &hits,
            &mut help,
            &mut clicks,
            late,
        );
        assert!(!f.active_pane().cwd().ends_with("sub"));
        let soon = late + ms(150);
        handle(
            &mut f,
            mouse(left, x, y),
            &hits,
            &mut help,
            &mut clicks,
            soon,
        );
        assert!(f.active_pane().cwd().ends_with("sub"));
        // Double click on .. goes back up, onto "sub".
        let hits = draw(&mut f, None);
        let (x, y) = spot(&f, &hits, Side::Left, "..");
        handle(
            &mut f,
            mouse(left, x, y),
            &hits,
            &mut help,
            &mut clicks,
            soon,
        );
        handle(
            &mut f,
            mouse(left, x, y),
            &hits,
            &mut help,
            &mut clicks,
            soon,
        );
        assert_eq!(f.active_pane().current().unwrap().name, "sub");

        // Dialog: clicks outside the buttons do nothing, a button answers.
        f.apply(Action::MakeDir, 10);
        let hits = draw(&mut f, None);
        handle(&mut f, mouse(left, 0, 0), &hits, &mut help, &mut clicks, t0);
        assert!(f.dialog().is_some());
        let (cancel, choice) = hits.buttons[1];
        assert_eq!(choice, wfiler_core::Choice::Cancel);
        handle(
            &mut f,
            mouse(left, cancel.x, cancel.y),
            &hits,
            &mut help,
            &mut clicks,
            t0,
        );
        assert!(f.dialog().is_none());

        // Right click marks without moving the cursor.
        let hits = draw(&mut f, None);
        let (x, y) = spot(&f, &hits, Side::Right, "f10");
        let right = MouseEventKind::Down(MouseButton::Right);
        handle(
            &mut f,
            mouse(right, x, y),
            &hits,
            &mut help,
            &mut clicks,
            t0,
        );
        assert_eq!(f.active_pane().marked_count(), 1);
        assert_eq!(f.active_pane().current().unwrap().name, "f10");
    }

    #[test]
    fn dialog_buttons_pick_answers() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("x"), "").unwrap();
        let mut f = Filer::new(tmp.path(), tmp.path(), false).unwrap();
        f.apply(Action::CursorBottom, 10);
        f.apply(Action::DeletePermanently, 10);
        let hits = draw(&mut f, None);
        let (yes, choice) = hits.buttons[0];
        assert_eq!(choice, wfiler_core::Choice::Yes);
        let ev = mouse(MouseEventKind::Down(MouseButton::Left), yes.x, yes.y);
        let mut clicks = Clicks::default();
        handle(&mut f, ev, &hits, &mut None, &mut clicks, Instant::now());
        f.wait_for_job();
        assert!(!tmp.path().join("x").exists());
    }

    #[test]
    fn help_scrolls_and_closes_on_outside_click() {
        let tmp = tempfile::tempdir().unwrap();
        let mut f = Filer::new(tmp.path(), tmp.path(), false).unwrap();
        let cfg = Config::default();
        let mut help = Some(HelpView::with_mouse(&cfg.keymap, f.lang(), true));
        let hits = draw(&mut f, help.as_mut());
        let r = hits.help.unwrap();
        let mut clicks = Clicks::default();
        let now = Instant::now();
        let down = mouse(MouseEventKind::ScrollDown, r.x + 1, r.y + 1);
        handle(&mut f, down, &hits, &mut help, &mut clicks, now);
        assert_eq!(help.as_ref().unwrap().offset(), WHEEL_STEP as usize);
        let inside = mouse(MouseEventKind::Down(MouseButton::Left), r.x + 1, r.y + 1);
        handle(&mut f, inside, &hits, &mut help, &mut clicks, now);
        assert!(help.is_some());
        let outside = mouse(MouseEventKind::Down(MouseButton::Left), 0, 19);
        handle(&mut f, outside, &hits, &mut help, &mut clicks, now);
        assert!(help.is_none());
    }

    #[test]
    fn properties_scroll_and_close_on_outside_click() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("a.txt"), "x").unwrap();
        let mut f = Filer::new(tmp.path(), tmp.path(), false).unwrap();
        f.apply(Action::CursorBottom, 10);
        f.apply(Action::Properties, 10);
        let hits = draw(&mut f, None);
        let r = hits.properties.unwrap();
        let mut clicks = Clicks::default();
        let now = Instant::now();
        // The list does not move under the box.
        let cursor = f.active_pane().cursor();
        let down = mouse(MouseEventKind::ScrollDown, r.x + 1, r.y + 1);
        handle(&mut f, down, &hits, &mut None, &mut clicks, now);
        assert_eq!(f.active_pane().cursor(), cursor);
        assert!(f.properties().is_some());
        let inside = mouse(MouseEventKind::Down(MouseButton::Left), r.x + 1, r.y + 1);
        handle(&mut f, inside, &hits, &mut None, &mut clicks, now);
        assert!(f.properties().is_some());
        // The status line: the box can be as wide as the screen (a long
        // temporary path on macOS), but never covers it.
        assert!(!r.contains(Position::new(0, 19)));
        let outside = mouse(MouseEventKind::Down(MouseButton::Left), 0, 19);
        handle(&mut f, outside, &hits, &mut None, &mut clicks, now);
        assert!(f.properties().is_none());
    }

    #[test]
    fn recent_list_click_double_click_wheel_and_close() {
        let tmp = tempfile::tempdir().unwrap();
        for n in 0..12 {
            std::fs::create_dir(tmp.path().join(format!("d{n:02}"))).unwrap();
        }
        let mut f = Filer::new(tmp.path(), tmp.path(), false).unwrap();
        // As the pane shows it (normalized, like what is recorded).
        let root = f.active_pane().cwd().to_path_buf();
        let mut recent = wfiler_core::RecentDirs::in_memory(50);
        for n in 0..12 {
            recent.touch(&root.join(format!("d{n:02}"))).unwrap();
        }
        f.set_recent(recent);
        let mut clicks = Clicks::default();
        let mut help = None;
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let left = MouseEventKind::Down(MouseButton::Left);
        let cur = |f: &Filer| f.picker().unwrap().current().unwrap().path.clone();

        f.apply(Action::RecentDirs, 10);
        let hits = draw(&mut f, None);
        let p = hits.picker.clone().unwrap();
        // Rows: root (now), d11, d10, ...; click the third row.
        let (x, y) = (p.list.x + 2, p.list.y + 2);
        handle(&mut f, mouse(left, x, y), &hits, &mut help, &mut clicks, t0);
        assert_eq!(cur(&f), root.join("d10"));
        // Clicks on panes behind it do nothing to them.
        assert_eq!(f.active_pane().cwd(), root);
        // The wheel moves in the list.
        let down = mouse(MouseEventKind::ScrollDown, x, y);
        handle(&mut f, down, &hits, &mut help, &mut clicks, t0);
        assert_eq!(cur(&f), root.join("d07"));
        // A double click goes there.
        let hits = draw(&mut f, None);
        let row = (f.picker().unwrap().cursor() - f.picker().unwrap().offset()) as u16;
        let (x, y) = (p.list.x + 2, hits.picker.as_ref().unwrap().list.y + row);
        handle(&mut f, mouse(left, x, y), &hits, &mut help, &mut clicks, t0);
        handle(
            &mut f,
            mouse(left, x, y),
            &hits,
            &mut help,
            &mut clicks,
            t0 + ms(100),
        );
        assert!(f.picker().is_none());
        assert_eq!(f.active_pane().cwd(), root.join("d07"));

        // Command hints are clickable; a click outside closes the list.
        f.apply(Action::RecentDirs, 10);
        let hits = draw(&mut f, None);
        let p = hits.picker.clone().unwrap();
        let (r, cmd) = p.commands[1];
        assert_eq!(cmd, PickerCommand::Remove);
        let removed = cur(&f);
        handle(
            &mut f,
            mouse(left, r.x, r.y),
            &hits,
            &mut help,
            &mut clicks,
            t0,
        );
        assert!(!f.recent().dirs().contains(&removed));
        handle(&mut f, mouse(left, 0, 0), &hits, &mut help, &mut clicks, t0);
        assert!(f.picker().is_none());
    }
}
