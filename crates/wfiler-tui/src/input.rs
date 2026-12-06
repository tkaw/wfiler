//! crossterm key events → front-end independent [`KeyChord`]s.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use wfiler_core::{
    Choice, Filer, GrepCommand, Key, KeyChord, LineInput, Outcome, PickerCommand, SyncCommand,
};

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

/// Handle a key while a directory list (recent directories, bookmarks)
/// is open. Like the search line, letters always go into the text that
/// narrows the list; moving and the commands use fixed keys. A command the
/// list does not offer does nothing.
pub fn picker_key(filer: &mut Filer, ev: KeyEvent) -> Outcome {
    let ctrl = ev.modifiers.contains(KeyModifiers::CONTROL);
    let alt = ev.modifiers.contains(KeyModifiers::ALT);
    let shift = ev.modifiers.contains(KeyModifiers::SHIFT);
    let cmd = match ev.code {
        KeyCode::Esc => Some(PickerCommand::Close),
        KeyCode::Char('c' | 'g') if ctrl => Some(PickerCommand::Close),
        KeyCode::Enter => Some(PickerCommand::Open),
        KeyCode::Delete if shift => Some(PickerCommand::ClearAll),
        KeyCode::Delete => Some(PickerCommand::Remove),
        KeyCode::Insert => Some(PickerCommand::Add),
        KeyCode::F(2) => Some(PickerCommand::Rename),
        // Alt as well: some terminals keep Ctrl+Up / Ctrl+Down.
        KeyCode::Up if ctrl || alt => Some(PickerCommand::MoveUp),
        KeyCode::Down if ctrl || alt => Some(PickerCommand::MoveDown),
        _ => None,
    };
    if let Some(cmd) = cmd {
        return filer.picker_command(cmd);
    }
    let Some(picker) = filer.picker_mut() else {
        return Outcome::Continue;
    };
    match ev.code {
        KeyCode::Up | KeyCode::BackTab => picker.move_cursor(-1),
        KeyCode::Down | KeyCode::Tab => picker.move_cursor(1),
        KeyCode::Char('p') if ctrl => picker.move_cursor(-1),
        KeyCode::Char('n') if ctrl => picker.move_cursor(1),
        KeyCode::PageUp => picker.page(false),
        KeyCode::PageDown => picker.page(true),
        _ => picker.edit(|input| edit_line(input, ev)),
    }
    Outcome::Continue
}

/// Handle a key while the content search results are open. Letters go
/// into the text that narrows the results; moving and the commands use
/// fixed keys.
pub fn grep_key(filer: &mut Filer, ev: KeyEvent) -> Outcome {
    let ctrl = ev.modifiers.contains(KeyModifiers::CONTROL);
    let cmd = match ev.code {
        KeyCode::Esc => Some(GrepCommand::Close),
        KeyCode::Char('c' | 'g') if ctrl => Some(GrepCommand::Close),
        KeyCode::Enter => Some(GrepCommand::Open),
        KeyCode::F(4) => Some(GrepCommand::Edit),
        KeyCode::F(5) => Some(GrepCommand::Again),
        KeyCode::F(6) => Some(GrepCommand::Wider),
        KeyCode::Char('r') if ctrl => Some(GrepCommand::Again),
        _ => None,
    };
    if let Some(cmd) = cmd {
        return filer.grep_command(cmd);
    }
    let Some(grep) = filer.grep_mut() else {
        return Outcome::Continue;
    };
    match ev.code {
        KeyCode::Up | KeyCode::BackTab => grep.move_cursor(-1),
        KeyCode::Down | KeyCode::Tab => grep.move_cursor(1),
        KeyCode::Char('p') if ctrl => grep.move_cursor(-1),
        KeyCode::Char('n') if ctrl => grep.move_cursor(1),
        KeyCode::PageUp => grep.page(false),
        KeyCode::PageDown => grep.page(true),
        KeyCode::Home if ctrl => grep.cursor_top(),
        KeyCode::End if ctrl => grep.cursor_bottom(),
        _ => grep.edit(|input| edit_line(input, ev)),
    }
    Outcome::Continue
}

/// Handle a key while the sub-folder comparison list is open. Its keys
/// are fixed, like those of the other lists.
pub fn sync_key(filer: &mut Filer, ev: KeyEvent) -> Outcome {
    let ctrl = ev.modifiers.contains(KeyModifiers::CONTROL);
    let alt = ev.modifiers.contains(KeyModifiers::ALT);
    let cmd = match ev.code {
        KeyCode::Esc => Some(SyncCommand::Close),
        KeyCode::Char('c' | 'g') if ctrl => Some(SyncCommand::Close),
        KeyCode::Char('r') if ctrl => Some(SyncCommand::Again),
        KeyCode::F(5) => Some(SyncCommand::Again),
        KeyCode::Enter => Some(SyncCommand::Open),
        KeyCode::Tab | KeyCode::BackTab => Some(SyncCommand::Direction),
        _ if ctrl || alt => None,
        KeyCode::Char(' ') => Some(SyncCommand::Toggle),
        KeyCode::Char('a') => Some(SyncCommand::ToggleAll),
        KeyCode::Char('c') => Some(SyncCommand::Copy),
        _ => None,
    };
    if let Some(cmd) = cmd {
        return filer.sync_command(cmd);
    }
    let Some(sync) = filer.folder_sync_mut() else {
        return Outcome::Continue;
    };
    match ev.code {
        KeyCode::Up => sync.move_cursor(-1),
        KeyCode::Down => sync.move_cursor(1),
        KeyCode::Char('p') if ctrl => sync.move_cursor(-1),
        KeyCode::Char('n') if ctrl => sync.move_cursor(1),
        KeyCode::Char('k') if !ctrl => sync.move_cursor(-1),
        KeyCode::Char('j') if !ctrl => sync.move_cursor(1),
        KeyCode::PageUp => sync.page(false),
        KeyCode::PageDown => sync.page(true),
        KeyCode::Home => sync.cursor_top(),
        KeyCode::End => sync.cursor_bottom(),
        KeyCode::Char('g') if !ctrl => sync.cursor_top(),
        KeyCode::Char('G') => sync.cursor_bottom(),
        _ => {}
    }
    Outcome::Continue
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
    fn picker_keys_type_move_and_act() {
        let tmp = tempfile::tempdir().unwrap();
        for n in ["alpha", "beta", "gamma"] {
            std::fs::create_dir(tmp.path().join(n)).unwrap();
        }
        let mut f = Filer::new(tmp.path(), tmp.path(), false).unwrap();
        // As the pane shows it (normalized, like what is recorded).
        let root = f.active_pane().cwd().to_path_buf();
        let mut recent = wfiler_core::RecentDirs::in_memory(10);
        for n in ["gamma", "beta", "alpha"] {
            recent.touch(&root.join(n)).unwrap();
        }
        f.set_recent(recent);
        let key = |f: &mut Filer, code, m| picker_key(f, KeyEvent::new(code, m));
        let cur = |f: &Filer| f.picker().unwrap().current().unwrap().path.clone();
        f.apply(wfiler_core::Action::RecentDirs, 10);
        // Most recent first is the root itself; the cursor skips it.
        assert_eq!(cur(&f), root.join("alpha"));
        key(&mut f, KeyCode::Down, KeyModifiers::NONE);
        assert_eq!(cur(&f), root.join("beta"));
        key(&mut f, KeyCode::Char('p'), KeyModifiers::CONTROL);
        assert_eq!(cur(&f), root.join("alpha"));
        // Letters bound to actions ("q") are typed, not run.
        for c in "q#".chars() {
            key(&mut f, KeyCode::Char(c), KeyModifiers::NONE);
        }
        assert_eq!(f.picker().unwrap().input().text(), "q#");
        assert_eq!(f.picker().unwrap().shown_count(), 0);
        key(&mut f, KeyCode::Char('u'), KeyModifiers::CONTROL);
        for c in "gam".chars() {
            key(&mut f, KeyCode::Char(c), KeyModifiers::NONE);
        }
        assert_eq!(cur(&f), root.join("gamma"));
        key(&mut f, KeyCode::Delete, KeyModifiers::NONE);
        assert!(!f.recent().dirs().contains(&root.join("gamma")));
        key(&mut f, KeyCode::Char('u'), KeyModifiers::CONTROL);
        key(&mut f, KeyCode::Delete, KeyModifiers::SHIFT);
        assert!(f.dialog().is_some(), "clearing asks first");
        dialog_key(&mut f, KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(cur(&f), root);
        key(&mut f, KeyCode::Down, KeyModifiers::NONE);
        key(&mut f, KeyCode::Enter, KeyModifiers::NONE);
        assert!(f.picker().is_none());
        assert_eq!(f.active_pane().cwd(), root.join("alpha"));
        f.apply(wfiler_core::Action::RecentDirs, 10);
        key(&mut f, KeyCode::Esc, KeyModifiers::NONE);
        assert!(f.picker().is_none());
        assert_eq!(f.active_pane().cwd(), root.join("alpha"));
    }

    #[test]
    fn grep_keys_type_move_and_act() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("a.txt"), "needle one\nneedle two\n").unwrap();
        std::fs::write(tmp.path().join("b.txt"), "needle three\n").unwrap();
        let mut f = Filer::new(tmp.path(), tmp.path(), false).unwrap();
        let key = |f: &mut Filer, code, m| grep_key(f, KeyEvent::new(code, m));
        f.apply(wfiler_core::Action::Grep, 10);
        for c in "needle".chars() {
            dialog_key(&mut f, KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
        dialog_key(&mut f, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        f.wait_for_grep();
        assert_eq!(f.grep().unwrap().shown_count(), 3);
        // Letters bound to actions ("q") narrow the list.
        key(&mut f, KeyCode::Char('q'), KeyModifiers::NONE);
        assert_eq!(f.grep().unwrap().shown_count(), 0);
        key(&mut f, KeyCode::Backspace, KeyModifiers::NONE);
        key(&mut f, KeyCode::Char('o'), KeyModifiers::NONE);
        assert_eq!(f.grep().unwrap().shown_count(), 2);
        key(&mut f, KeyCode::Down, KeyModifiers::NONE);
        assert_eq!(f.grep().unwrap().current().unwrap().text, "needle two");
        key(&mut f, KeyCode::F(5), KeyModifiers::NONE);
        f.wait_for_grep();
        assert_eq!(f.grep().unwrap().shown_count(), 2);
        key(&mut f, KeyCode::Enter, KeyModifiers::NONE);
        assert!(f.grep().is_none());
        assert_eq!(f.active_pane().current().unwrap().name, "a.txt");
        f.apply(wfiler_core::Action::Grep, 10);
        dialog_key(&mut f, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        key(&mut f, KeyCode::Esc, KeyModifiers::NONE);
        assert!(f.grep().is_none());
    }

    #[test]
    fn bookmark_list_keys() {
        let tmp = tempfile::tempdir().unwrap();
        for n in ["alpha", "beta"] {
            std::fs::create_dir(tmp.path().join(n)).unwrap();
        }
        let mut f = Filer::new(tmp.path(), tmp.path(), false).unwrap();
        let root = f.active_pane().cwd().to_path_buf();
        let mut bm = wfiler_core::Bookmarks::in_memory();
        for n in ["alpha", "beta"] {
            bm.add(&root.join(n), None).unwrap();
        }
        f.set_bookmarks(bm);
        let key = |f: &mut Filer, code, m| picker_key(f, KeyEvent::new(code, m));
        let paths = |f: &Filer| -> Vec<_> {
            f.bookmarks()
                .items()
                .iter()
                .map(|b| b.path.clone())
                .collect()
        };
        f.apply(wfiler_core::Action::Bookmarks, 10);
        // Digits and letters are typed into the filter, not run.
        key(&mut f, KeyCode::Char('2'), KeyModifiers::NONE);
        assert_eq!(f.picker().unwrap().input().text(), "2");
        key(&mut f, KeyCode::Char('u'), KeyModifiers::CONTROL);
        key(&mut f, KeyCode::Down, KeyModifiers::CONTROL);
        assert_eq!(paths(&f), [root.join("beta"), root.join("alpha")]);
        key(&mut f, KeyCode::Up, KeyModifiers::ALT);
        assert_eq!(paths(&f), [root.join("alpha"), root.join("beta")]);
        key(&mut f, KeyCode::F(2), KeyModifiers::NONE);
        assert!(f.dialog().is_some());
        for c in "Ａ".chars() {
            dialog_key(&mut f, KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
        }
        dialog_key(&mut f, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(f.bookmarks().nth(1).unwrap().name.as_deref(), Some("Ａ"));
        key(&mut f, KeyCode::Insert, KeyModifiers::NONE);
        dialog_key(&mut f, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(f.bookmarks().items().len(), 3);
        key(&mut f, KeyCode::Delete, KeyModifiers::NONE);
        assert_eq!(f.bookmarks().items().len(), 2);
        key(&mut f, KeyCode::Down, KeyModifiers::NONE);
        key(&mut f, KeyCode::Enter, KeyModifiers::NONE);
        assert!(f.picker().is_none());
        assert_eq!(f.active_pane().cwd(), root.join("beta"));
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

    #[test]
    fn sync_list_keys() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        std::fs::create_dir(a.path().join("sub")).unwrap();
        std::fs::write(a.path().join("sub/x.txt"), "x").unwrap();
        std::fs::write(b.path().join("y.txt"), "y").unwrap();
        let mut f = Filer::new(a.path(), b.path(), false).unwrap();
        f.apply(wfiler_core::Action::Compare, 10);
        // Shift+t picks the sub-folder comparison.
        dialog_key(
            &mut f,
            KeyEvent::new(KeyCode::Char('T'), KeyModifiers::SHIFT),
        );
        f.wait_for_folder_sync();
        let key = |f: &mut Filer, code| sync_key(f, KeyEvent::new(code, KeyModifiers::NONE));
        let selected = |f: &Filer| f.folder_sync().unwrap().selection().files;
        assert_eq!(selected(&f), 1);
        key(&mut f, KeyCode::Char('a'));
        assert_eq!(selected(&f), 0);
        key(&mut f, KeyCode::Tab);
        assert_eq!(f.folder_sync().unwrap().from(), 1);
        assert_eq!(selected(&f), 1);
        key(&mut f, KeyCode::Char('G'));
        key(&mut f, KeyCode::Char(' ')); // sub/x.txt is not on the right: stays
        assert_eq!(selected(&f), 1);
        key(&mut f, KeyCode::Char('g'));
        key(&mut f, KeyCode::Char(' '));
        assert_eq!(selected(&f), 0);
        key(&mut f, KeyCode::Char('c'));
        assert!(f.dialog().is_none(), "nothing selected: no question");
        key(&mut f, KeyCode::Esc);
        assert!(f.folder_sync().is_none());
    }
}
