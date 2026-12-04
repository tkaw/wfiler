//! crossterm mouse events → actions, using where things were drawn.

use std::time::Instant;

use ratatui::crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Position;
use wfiler_core::mouse::WHEEL_STEP;
use wfiler_core::{Action, ClickTracker, Filer, HelpView, Outcome, Side};

use crate::ui::HitMap;

/// A double click is two presses on the same entry of the same pane.
pub type Clicks = ClickTracker<(Side, usize)>;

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

    if let Some(view) = help.as_mut() {
        if wheel != 0 {
            view.scroll_by(wheel);
        } else if press.is_some() && !hits.help.is_some_and(|r| r.contains(pos)) {
            *help = None;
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
            if clicks.press((side, at), now) {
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

/// Forget the last click unless this is a left press on a list row of
/// a pane with nothing in front of it.
fn clicks_hold(
    clicks: &mut Clicks,
    filer: &Filer,
    hits: &HitMap,
    pos: Position,
    press: Option<MouseButton>,
) {
    let on_list = matches!(hits.pane_at(pos), Some((_, Some(_))));
    if press != Some(MouseButton::Left)
        || !on_list
        || filer.dialog().is_some()
        || hits.help.is_some()
    {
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
}
