//! crossterm key events → front-end independent [`KeyChord`]s.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use wfiler_core::{Choice, Filer, Key, KeyChord, LineInput, Outcome};

pub fn to_chord(ev: KeyEvent) -> Option<KeyChord> {
    let key = match ev.code {
        KeyCode::Char(c) => Key::Char(c),
        KeyCode::Enter => Key::Enter,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Tab => Key::Tab,
        KeyCode::BackTab => Key::BackTab,
        KeyCode::Esc => Key::Esc,
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::Insert => Key::Insert,
        KeyCode::Delete => Key::Delete,
        KeyCode::F(n) => Key::F(n),
        _ => return None,
    };
    let m = ev.modifiers;
    // BackTab already implies Shift.
    let shift = m.contains(KeyModifiers::SHIFT) && key != Key::BackTab;
    Some(KeyChord::new(
        key,
        m.contains(KeyModifiers::CONTROL),
        m.contains(KeyModifiers::ALT),
        shift,
    ))
}

/// Handle a key while a dialog is open. Dialog keys are fixed: Enter picks
/// the default answer (or submits text), Esc cancels, and a letter picks the
/// option shown with it.
pub fn dialog_key(filer: &mut Filer, ev: KeyEvent) -> Outcome {
    let Some(dialog) = filer.dialog() else {
        return Outcome::Continue;
    };
    let ctrl = ev.modifiers.contains(KeyModifiers::CONTROL);
    let alt = ev.modifiers.contains(KeyModifiers::ALT);
    match ev.code {
        KeyCode::Esc => return filer.choose(Choice::Cancel),
        KeyCode::Char('c' | 'g') if ctrl => return filer.choose(Choice::Cancel),
        KeyCode::Enter => {
            let choice = dialog.default_choice();
            return filer.choose(choice);
        }
        _ => {}
    }
    if dialog.input().is_none() {
        if let KeyCode::Char(c) = ev.code {
            if let Some(choice) = dialog.choice_for_key(c).filter(|_| !ctrl && !alt) {
                return filer.choose(choice);
            }
        }
        return Outcome::Continue;
    }
    if let Some(input) = filer.dialog_input_mut() {
        edit_line(input, ev);
    }
    Outcome::Continue
}

/// Handle a key while the search or filter line is open. These keys are
/// fixed: letters always go into the text, so the field works the same
/// whatever the key bindings are.
pub fn prompt_key(filer: &mut Filer, ev: KeyEvent) {
    let ctrl = ev.modifiers.contains(KeyModifiers::CONTROL);
    match ev.code {
        KeyCode::Esc => filer.prompt_cancel(),
        KeyCode::Char('c' | 'g') if ctrl => filer.prompt_cancel(),
        KeyCode::Enter => filer.prompt_accept(),
        KeyCode::Down | KeyCode::Tab => filer.prompt_next(true),
        KeyCode::Up | KeyCode::BackTab => filer.prompt_next(false),
        KeyCode::Char('n') if ctrl => filer.prompt_next(true),
        KeyCode::Char('p') if ctrl => filer.prompt_next(false),
        _ => filer.edit_prompt(|input| edit_line(input, ev)),
    }
}

/// Shared line editing for dialog text fields and the search line.
fn edit_line(input: &mut LineInput, ev: KeyEvent) {
    let ctrl = ev.modifiers.contains(KeyModifiers::CONTROL);
    let alt = ev.modifiers.contains(KeyModifiers::ALT);
    match ev.code {
        KeyCode::Char('a') if ctrl => input.home(),
        KeyCode::Char('e') if ctrl => input.end(),
        KeyCode::Char('u') if ctrl => input.clear_to_start(),
        KeyCode::Char('b') if ctrl => input.left(),
        KeyCode::Char('f') if ctrl => input.right(),
        KeyCode::Char('h') if ctrl => input.backspace(),
        KeyCode::Char('d') if ctrl => input.delete(),
        KeyCode::Char(c) if !ctrl && !alt => input.insert(c),
        KeyCode::Backspace => input.backspace(),
        KeyCode::Delete => input.delete(),
        KeyCode::Left => input.left(),
        KeyCode::Right => input.right(),
        KeyCode::Home => input.home(),
        KeyCode::End => input.end(),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shifted_letter_matches_uppercase_binding() {
        let ev = KeyEvent::new(KeyCode::Char('C'), KeyModifiers::SHIFT);
        assert_eq!(to_chord(ev), Some("C".parse().unwrap()));
        let ev = KeyEvent::new(KeyCode::Char('q'), KeyModifiers::CONTROL);
        assert_eq!(to_chord(ev), Some("Ctrl+q".parse().unwrap()));
        let ev = KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT);
        assert_eq!(to_chord(ev), Some("BackTab".parse().unwrap()));
    }

    fn press(f: &mut Filer, code: KeyCode) {
        dialog_key(f, KeyEvent::new(code, KeyModifiers::NONE));
        f.wait_for_job();
    }

    #[test]
    fn dialog_keys_edit_and_submit() {
        let tmp = tempfile::tempdir().unwrap();
        let mut f = Filer::new(tmp.path(), tmp.path(), false).unwrap();
        f.apply(wfiler_core::Action::MakeDir, 10);
        for c in "new dir".chars() {
            press(&mut f, KeyCode::Char(c));
        }
        press(&mut f, KeyCode::Backspace);
        press(&mut f, KeyCode::Enter);
        assert!(f.dialog().is_none());
        assert!(tmp.path().join("new di").is_dir());

        f.apply(wfiler_core::Action::MakeDir, 10);
        press(&mut f, KeyCode::Char('x'));
        press(&mut f, KeyCode::Esc);
        assert!(f.dialog().is_none());
        assert!(!tmp.path().join("x").exists());
    }

    #[test]
    fn prompt_keys_type_move_and_finish() {
        let tmp = tempfile::tempdir().unwrap();
        for n in ["nn1", "qq", "nn2"] {
            std::fs::write(tmp.path().join(n), "").unwrap();
        }
        let mut f = Filer::new(tmp.path(), tmp.path(), false).unwrap();
        let key = |f: &mut Filer, code, m| prompt_key(f, KeyEvent::new(code, m));
        let cur = |f: &Filer| f.active_pane().current().unwrap().name.clone();
        f.apply(wfiler_core::Action::Search, 10);
        // Letters bound to actions ("n", "q") are typed, not run.
        key(&mut f, KeyCode::Char('n'), KeyModifiers::NONE);
        key(&mut f, KeyCode::Char('N'), KeyModifiers::SHIFT);
        assert_eq!(f.prompt().unwrap().input().text(), "nN");
        key(&mut f, KeyCode::Backspace, KeyModifiers::NONE);
        assert_eq!(cur(&f), "nn1");
        key(&mut f, KeyCode::Down, KeyModifiers::NONE);
        assert_eq!(cur(&f), "nn2");
        key(&mut f, KeyCode::Char('p'), KeyModifiers::CONTROL);
        assert_eq!(cur(&f), "nn1");
        key(&mut f, KeyCode::Enter, KeyModifiers::NONE);
        assert!(f.prompt().is_none());
        assert_eq!(cur(&f), "nn1");

        f.apply(wfiler_core::Action::Filter, 10);
        key(&mut f, KeyCode::Char('q'), KeyModifiers::NONE);
        assert_eq!(f.active_pane().shown_count(), 1);
        key(&mut f, KeyCode::Esc, KeyModifiers::NONE);
        assert!(f.prompt().is_none());
        assert_eq!(f.active_pane().shown_count(), 3);
    }

    #[test]
    fn dialog_letters_pick_options() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("f"), "").unwrap();
        let mut f = Filer::new(tmp.path(), tmp.path(), false).unwrap();
        f.apply(wfiler_core::Action::CursorBottom, 10);
        f.apply(wfiler_core::Action::DeletePermanently, 10);
        press(&mut f, KeyCode::Char('q')); // not an option: stays open
        assert!(f.dialog().is_some());
        press(&mut f, KeyCode::Enter); // default is No for permanent delete
        assert!(tmp.path().join("f").exists());
        f.apply(wfiler_core::Action::DeletePermanently, 10);
        press(&mut f, KeyCode::Char('y'));
        assert!(!tmp.path().join("f").exists());
    }
}
