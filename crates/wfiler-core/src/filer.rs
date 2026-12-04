use std::io;
use std::path::PathBuf;

use crate::action::Action;
use crate::pane::Pane;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

impl Side {
    pub fn other(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
        }
    }

    fn index(self) -> usize {
        match self {
            Side::Left => 0,
            Side::Right => 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Continue,
    Quit,
}

/// The whole two-pane file manager state.
#[derive(Debug)]
pub struct Filer {
    panes: [Pane; 2],
    active: Side,
    /// One-line message for the status bar (errors, notices).
    status: Option<String>,
}

impl Filer {
    pub fn new(
        left: impl Into<PathBuf>,
        right: impl Into<PathBuf>,
        show_hidden: bool,
    ) -> io::Result<Self> {
        Ok(Filer {
            panes: [
                Pane::new(left, show_hidden)?,
                Pane::new(right, show_hidden)?,
            ],
            active: Side::Left,
            status: None,
        })
    }

    pub fn active(&self) -> Side {
        self.active
    }

    pub fn pane(&self, side: Side) -> &Pane {
        &self.panes[side.index()]
    }

    pub fn pane_mut(&mut self, side: Side) -> &mut Pane {
        &mut self.panes[side.index()]
    }

    pub fn active_pane(&self) -> &Pane {
        self.pane(self.active)
    }

    pub fn active_pane_mut(&mut self) -> &mut Pane {
        self.pane_mut(self.active)
    }

    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }

    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status = Some(msg.into());
    }

    /// Run one action. `page` is the number of visible rows, used for paging.
    pub fn apply(&mut self, action: Action, page: usize) -> Outcome {
        self.status = None;
        let page = page.max(1) as isize;
        let pane = self.active_pane_mut();
        let result: io::Result<()> = match action {
            Action::Quit => return Outcome::Quit,
            Action::CursorUp => {
                pane.move_cursor(-1);
                Ok(())
            }
            Action::CursorDown => {
                pane.move_cursor(1);
                Ok(())
            }
            Action::PageUp => {
                pane.move_cursor(-page);
                Ok(())
            }
            Action::PageDown => {
                pane.move_cursor(page);
                Ok(())
            }
            Action::CursorTop => {
                pane.cursor_top();
                Ok(())
            }
            Action::CursorBottom => {
                pane.cursor_bottom();
                Ok(())
            }
            Action::ToggleMark => {
                pane.toggle_mark();
                Ok(())
            }
            Action::MarkAll => {
                pane.mark_all();
                Ok(())
            }
            Action::Enter => pane.enter().map(|_| ()),
            Action::Parent => pane.go_parent(),
            Action::SwitchPane => {
                self.active = self.active.other();
                Ok(())
            }
            Action::SyncOtherPane => {
                let dir = self.active_pane().cwd().to_path_buf();
                self.pane_mut(self.active.other()).chdir(dir, None)
            }
            Action::ToggleHidden => {
                let show = !self.active_pane().show_hidden();
                self.panes
                    .iter_mut()
                    .try_for_each(|p| p.set_show_hidden(show))
            }
            Action::Refresh => self.panes.iter_mut().try_for_each(Pane::refresh),
            Action::Copy | Action::Move | Action::Delete | Action::Rename | Action::MakeDir => {
                self.status = Some(format!("{action}: not implemented yet"));
                Ok(())
            }
        };
        if let Err(e) = result {
            self.status = Some(format!("{action}: {e}"));
        }
        Outcome::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn switch_and_sync_panes() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        fs::create_dir(a.path().join("x")).unwrap();
        let mut f = Filer::new(a.path(), b.path(), false).unwrap();
        assert_eq!(f.active(), Side::Left);
        f.apply(Action::SwitchPane, 10);
        assert_eq!(f.active(), Side::Right);
        f.apply(Action::SwitchPane, 10);
        f.apply(Action::SyncOtherPane, 10);
        assert_eq!(f.pane(Side::Left).cwd(), f.pane(Side::Right).cwd());
        assert_eq!(f.apply(Action::Quit, 10), Outcome::Quit);
    }

    #[test]
    fn unimplemented_ops_report_status() {
        let a = tempfile::tempdir().unwrap();
        let mut f = Filer::new(a.path(), a.path(), false).unwrap();
        f.apply(Action::Copy, 10);
        assert!(f.status().unwrap().contains("not implemented"));
        f.apply(Action::CursorDown, 10);
        assert!(f.status().is_none());
    }
}
