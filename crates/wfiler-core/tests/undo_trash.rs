//! Undoing a move to the trash, and undoing a copy (which sends the copies
//! to the trash), with the real trash.
//!
//! On Linux the trash is put in a temporary folder through
//! `XDG_DATA_HOME`; this file holds a single test so that setting it
//! cannot race with other tests. On Windows the real Recycle Bin is used
//! (with temporary files). macOS cannot take items back out of the trash.

use std::fs;

use wfiler_core::{Action, Choice, Filer};

fn undo(f: &mut Filer) {
    f.apply(Action::Undo, 10);
    if f.dialog().is_some() {
        f.choose(Choice::Yes);
    }
    f.wait_for_job();
}

fn select(f: &mut Filer, name: &str) {
    let i = f
        .active_pane()
        .entries()
        .iter()
        .position(|e| e.name == name)
        .unwrap();
    f.active_pane_mut().cursor_top();
    f.active_pane_mut().move_cursor(i as isize);
}

#[test]
fn trash_and_copies_can_be_undone() {
    let root = tempfile::tempdir().unwrap();
    #[cfg(all(unix, not(target_os = "macos")))]
    std::env::set_var("XDG_DATA_HOME", root.path().join("data"));
    let a = root.path().join("a");
    let b = root.path().join("b");
    fs::create_dir_all(a.join("folder")).unwrap();
    fs::create_dir_all(&b).unwrap();
    fs::write(a.join("note.txt"), "keep me").unwrap();
    fs::write(a.join("folder/inner.txt"), "inner").unwrap();
    fs::write(a.join("taken.txt"), "first").unwrap();
    let mut f = Filer::new(&a, &b, false).unwrap();

    // Move three items to the trash, then take something else's place.
    f.apply(Action::MarkAll, 10);
    f.apply(Action::Delete, 10);
    f.choose(Choice::Yes);
    f.wait_for_job();
    assert!(!a.join("note.txt").exists(), "{:?}", f.status());
    fs::write(a.join("taken.txt"), "second").unwrap();

    f.apply(Action::Undo, 10);
    if cfg!(target_os = "macos") {
        assert!(f.dialog().is_none());
        assert!(f.status().unwrap().contains("Put Back"));
        return;
    }
    assert_eq!(f.dialog().unwrap().title, "Restore from the trash?");
    f.choose(Choice::Yes);
    let msg = f.status().unwrap().to_string();
    assert!(msg.contains("restored 2 items"), "{msg}");
    assert!(msg.contains("1 left where"), "{msg}");
    assert_eq!(fs::read_to_string(a.join("note.txt")).unwrap(), "keep me");
    assert_eq!(
        fs::read_to_string(a.join("folder/inner.txt")).unwrap(),
        "inner"
    );
    assert_eq!(fs::read_to_string(a.join("taken.txt")).unwrap(), "second");

    // Copy, then undo: the copy goes to the trash, the original stays.
    select(&mut f, "note.txt");
    f.apply(Action::Copy, 10);
    f.wait_for_job();
    assert!(b.join("note.txt").exists());
    undo(&mut f);
    let msg = f.status().unwrap().to_string();
    assert!(msg.contains("1 item of the copies to the trash"), "{msg}");
    assert!(!b.join("note.txt").exists());
    assert!(a.join("note.txt").exists());

    // Undone: nothing more to undo.
    f.apply(Action::Undo, 10);
    assert!(f.dialog().is_none());

    // An entry in the trash that claims the old place but holds another
    // file (planted, or the item replaced in the trash) is not restored.
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        select(&mut f, "note.txt");
        f.apply(Action::Delete, 10);
        f.choose(Choice::Yes);
        f.wait_for_job();
        assert!(!a.join("note.txt").exists());
        let trash = root.path().join("data/Trash");
        let files = trash.join("files");
        // The entry whose recorded place is a/note.txt (the copy from b
        // is in the trash too, with the same name and content).
        let info = fs::read_dir(trash.join("info"))
            .unwrap()
            .flatten()
            .map(|e| e.path())
            .find(|p| fs::read_to_string(p).is_ok_and(|s| s.contains("/a/note.txt")))
            .expect("the trashed note");
        let stored = files.join(info.file_stem().unwrap());
        // Made while the real one is there, so it cannot get its inode.
        let planted = files.join("planted");
        fs::write(&planted, "planted").unwrap();
        fs::rename(&planted, &stored).unwrap();
        undo(&mut f);
        let msg = f.status().unwrap().to_string();
        assert!(msg.contains("1 not found"), "{msg}");
        assert!(!a.join("note.txt").exists());
    }
}
