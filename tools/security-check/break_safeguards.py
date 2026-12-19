#!/usr/bin/env python3
"""Break each safeguard on purpose and check that the tests notice.

A test that passes does not prove that it checks its safeguard. For each
entry below, this copies the repository to a temporary folder, makes one
small change that removes a safeguard, runs `cargo test --workspace`, and
expects at least one test to fail. It complements cargo-mutants, which only
runs the core crate's tests and does not know which changes matter most.

Exit status: 0 when every change was caught; 1 when a change survived
(a test is missing) or no longer applies (the code moved: update the entry).

Usage: break_safeguards.py [ID ...]   (default: all; IDs such as S1 S7)
Run it on Linux or macOS: several safeguards are Unix-only code.
"""
import os
import shutil
import subprocess
import sys
import tempfile

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", ".."))
C = "crates/wfiler-core/src/"
T = "crates/wfiler-tui/src/"

# (id, what is broken, file, exact text, replacement)
BREAKS = [
    ("S1", "list names not made safe", C + "entry.rs",
     "(_, Some(n)) => crate::sanitize::os_str(n),",
     "(_, Some(n)) => n.to_string_lossy().into_owned(),"),
    ("S2", "dialog lines not made safe in the front end", T + "ui.rs",
     "            let l = sanitize(l);",
     "            let l = std::borrow::Cow::<str>::Borrowed(l.as_str());"),
    ("S3", "dialog title not made safe in the front end", T + "ui.rs",
     "let title = sanitize(&dialog.title);",
     "let title = std::borrow::Cow::<str>::Borrowed(dialog.title.as_str());"),
    ("S4", "pane title path not made safe", T + "ui.rs",
     'let mut title = format!(" {} ", sanitize::path(pane.cwd()));',
     'let mut title = format!(" {} ", pane.cwd().display());'),
    ("S5", "grep lines not made safe", T + "ui.rs",
     "let text = sanitize(text.trim_start()).into_owned();",
     "let text = text.trim_start().to_string();"),
    ("S6", "error messages not made safe", C + "filer.rs",
     "self.status = Some(crate::sanitize::sanitize(&msg.into()).into_owned());\n        self.status_is_error = true;",
     "self.status = Some(msg.into());\n        self.status_is_error = true;"),
    ("S7", "other messages not made safe", C + "filer.rs",
     "self.status = Some(crate::sanitize::sanitize(&msg.into()).into_owned());\n        self.status_is_error = false;",
     "self.status = Some(msg.into());\n        self.status_is_error = false;"),
    ("S8", "dialog text not made safe in the core", C + "dialog.rs",
     "fn clean(s: String) -> String {\n    match",
     "fn clean(s: String) -> String {\n    return s;\n    #[allow(unreachable_code)]\n    match"),
    ("S9", "preview shows control characters raw", C + "preview.rs",
     "let escapes = sanitize::escapes(&chars);",
     "let escapes: Vec<Option<String>> = vec![None; chars.len()];"),
    ("S10", "no question for invisible characters in a name", C + "safety.rs",
     "if !has_bidi_controls(&name) && crate::sanitize::os_str_is_suspicious(raw_name) {",
     "if false && crate::sanitize::os_str_is_suspicious(raw_name) {"),
    ("S11", "a link is judged by its own name, not its target", C + "safety.rs",
     "let is_link = fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());",
     "let is_link = false;"),
    ("S12", "dangerous questions default to Yes", C + "dialog.rs",
     "DialogKind::Confirm if self.danger => Choice::No,",
     "DialogKind::Confirm if self.danger => Choice::Yes,"),
    ("S13", "typed names may hold control characters", C + "names.rs",
     "if name.chars().any(char::is_control) {", "if false {"),
    ("S14", "typed names may hold C1 controls", C + "names.rs",
     "if name.chars().any(char::is_control) {", "if name.chars().any(|c| c.is_ascii_control()) {"),
    ("S15", "typed names may hold invisible characters", C + "names.rs",
     "if crate::sanitize::is_suspicious(name) {", "if false {"),
    ("S16", "rename replaces an existing file", C + "ops.rs",
     "if exists(&dst) && !case_change {", "if false {"),
    ("S17", "copies keep set-user-ID", C + "fsat.rs",
     "let keep = if meta.is_dir() { 0o1777 } else { 0o777 };", "let keep = 0o7777;"),
    ("S18", "file opens follow links", C + "fsat.rs",
     "let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;",
     "let flags = OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC;"),
    ("S19", "folder opens follow links", C + "fsat.rs",
     "let flags = DIR_FLAGS | OFlags::NOFOLLOW;", "let flags = DIR_FLAGS;"),
    ("S20", "created files may write through a link or over a file", C + "fsat.rs",
     "OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;",
     "OFlags::WRONLY | OFlags::CREATE | OFlags::TRUNC | OFlags::CLOEXEC;"),
    ("S21", "reading a file can block on a pipe", C + "content.rs",
     "let nonblock = rustix::fs::OFlags::NONBLOCK.bits() as i32;", "let nonblock = 0;"),
    ("S22", "pipes in a copy are not reported", C + "ops.rs",
     "            m.special_skipped(&sd.child(sn));\n", ""),
    ("S23", "config used whoever can change it", C + "config.rs",
     "if let Some(problem) = trust::check(&file, path).map_err(ReadError::Io)? {",
     "if let Some(problem) = None::<trust::Problem> {"),
    ("S24", "editor found through a relative PATH entry", C + "launch.rs",
     "    std::env::split_paths(path)\n        .filter(|d| d.is_absolute())",
     "    std::env::split_paths(path)\n        .filter(|_| true)"),
    ("S25", "relative PATH entries kept for the process", C + "launch.rs",
     "    if kept.len() == all.len() {\n        return None;",
     "    if true {\n        return None;"),
    ("S26", "missing editor handed to the OS to search", C + "launch.rs",
     "        None => {\n            return Err(io::Error::new(\n                io::ErrorKind::NotFound,",
     "        None if true => PathBuf::from(program),\n        None => {\n            return Err(io::Error::new(\n                io::ErrorKind::NotFound,"),
    ("S27", "a disk trash that is a link or someone else's is used", C + "ops.rs",
     "Ok(m) if m.file_type().is_dir() && m.uid() == uid => {}",
     "Ok(_) => {}"),
    ("S28", "copy, move and delete recurse without a depth limit", C + "ops.rs",
     "if depth >= MAX_DEPTH {",
     "if depth >= usize::MAX {"),
    ("S29", "the list reads files through links", C + "scan.rs",
     "                EntryKind::File => e.size > 0,",
     "                EntryKind::File => e.size > 0,\n                EntryKind::Symlink => !e.points_to_dir,"),
    ("S30", "network link targets not recognised", C + "entry.rs",
     "    t.starts_with(r\"\\\\\") && !t.starts_with",
     "    false && !t.starts_with"),
    ("S31", "long names lose their extension in the list", T + "ui.rs",
     "let name = truncate_name(&name, name_w);",
     "let name = truncate(&name, name_w);"),
    ("S32", "attack formats left out of the confirm list", C + "safety.rs",
     "    \"appinstaller\", // App Installer",
     "    // App Installer"),
    ("S33", "undo sends copies changed since to the trash", "crates/wfiler-core/src/job.rs",
     "Some(Some(fp)) => undo::fingerprint(src).as_ref() != Some(fp),",
     "Some(Some(_)) => false,"),
    ("S34", "undoing a move overwrites", "crates/wfiler-core/src/job.rs",
     "policy: matches!(undo, Some(UndoCheck::MoveBack)).then_some(false),",
     "policy: matches!(undo, Some(UndoCheck::MoveBack)).then_some(true),"),
    ("S35", "undo removes folders that are not empty", C + "undo.rs",
     "Ok(true) => fs::remove_dir(dir),\n                Ok(false) => Err(io::Error::other(\"it is not empty any more\")),",
     "Ok(_) => fs::remove_dir_all(dir),"),
    ("S36", "undo restores a trash entry that holds another file", C + "undo.rs",
     ".filter(|i| t.id.is_none() || stored_id(i) == t.id)",
     ".filter(|i| t.id.is_none() || stored_id(i).is_some())"),
    ("S37", "copies that replaced a file are undone", "crates/wfiler-core/src/job.rs",
     "            if overwrite {\n                s.replaced += 1;\n            } else {",
     "            if overwrite {\n                s.replaced += 1;\n            }\n            {"),
]


def main():
    only = set(sys.argv[1:])
    unknown = only - {b[0] for b in BREAKS}
    if unknown:
        sys.exit(f"unknown IDs: {' '.join(sorted(unknown))}")
    work = tempfile.mkdtemp(prefix="wfiler-break-")
    tree = os.path.join(work, "src")
    shutil.copytree(ROOT, tree, ignore=shutil.ignore_patterns("target", ".git"))
    env = dict(os.environ, CARGO_TARGET_DIR=os.path.join(work, "target"),
               CARGO_PROFILE_DEV_DEBUG="0", CARGO_PROFILE_TEST_DEBUG="0")
    bad = 0
    try:
        for bid, what, rel, old, new in BREAKS:
            if only and bid not in only:
                continue
            path = os.path.join(tree, rel)
            text = open(path, encoding="utf-8").read()
            if text.count(old) != 1:
                print(f"{bid} {what}: NO LONGER APPLIES (found {text.count(old)} times)", flush=True)
                bad += 1
                continue
            open(path, "w", encoding="utf-8").write(text.replace(old, new))
            try:
                r = subprocess.run(["cargo", "test", "--workspace", "-q"], cwd=tree, env=env,
                                   capture_output=True, text=True)
            finally:
                open(path, "w", encoding="utf-8").write(text)
            out = r.stdout + r.stderr
            if r.returncode == 0:
                print(f"{bid} {what}: SURVIVED (every test passed)", flush=True)
                bad += 1
            elif "could not compile" in out:
                print(f"{bid} {what}: DOES NOT BUILD (update the entry)", flush=True)
                bad += 1
            else:
                failed = [l.split()[1] for l in out.splitlines()
                          if l.startswith("---- ") and l.endswith(" stdout ----")]
                print(f"{bid} {what}: caught by {', '.join(failed[:3]) or 'a failing test'}", flush=True)
    finally:
        shutil.rmtree(work, ignore_errors=True)
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
