//! Front-end independent helpers for mouse input.
//!
//! The front end works out *where* a click landed (which pane and which
//! row, or which dialog button) and calls [`crate::Filer::click`],
//! [`crate::Filer::scroll`] and friends. Opening on a double click goes
//! through [`crate::Action::Open`], so it asks the same safety questions as
//! the keyboard.

use std::time::{Duration, Instant};

/// Rows moved by one notch of the mouse wheel.
pub const WHEEL_STEP: isize = 3;

/// Tells a double click from two single clicks.
///
/// Terminals report each press separately, so a second press on the same
/// target within [`ClickTracker::DEFAULT_INTERVAL`] counts as a double
/// click. A GUI front end can use its toolkit's own double-click event
/// instead.
#[derive(Debug, Clone)]
pub struct ClickTracker<T> {
    last: Option<(T, Instant)>,
    interval: Duration,
}

impl<T> ClickTracker<T> {
    pub const DEFAULT_INTERVAL: Duration = Duration::from_millis(500);

    pub fn new(interval: Duration) -> Self {
        ClickTracker {
            last: None,
            interval,
        }
    }

    /// Forget the last press, e.g. after a click that hit nothing.
    pub fn reset(&mut self) {
        self.last = None;
    }
}

impl<T> Default for ClickTracker<T> {
    fn default() -> Self {
        Self::new(Self::DEFAULT_INTERVAL)
    }
}

impl<T: PartialEq> ClickTracker<T> {
    /// Record a press on `target` at `now`. Returns `true` when it
    /// completes a double click. A third quick press starts over, so a
    /// triple click is a double click and then a single one.
    pub fn press(&mut self, target: T, now: Instant) -> bool {
        if let Some((prev, at)) = self.last.take() {
            if prev == target && now.saturating_duration_since(at) <= self.interval {
                return true;
            }
        }
        self.last = Some((target, now));
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_click_needs_same_target_and_short_gap() {
        let t0 = Instant::now();
        let ms = Duration::from_millis;
        let mut c = ClickTracker::default();
        assert!(!c.press(1, t0));
        assert!(c.press(1, t0 + ms(200)));
        // A third press starts a new pair.
        assert!(!c.press(1, t0 + ms(300)));
        assert!(c.press(1, t0 + ms(400)));

        // Too slow.
        assert!(!c.press(2, t0 + ms(1000)));
        assert!(!c.press(2, t0 + ms(1600)));
        // Another target.
        assert!(!c.press(3, t0 + ms(1700)));
        // Reset forgets the press.
        c.reset();
        assert!(!c.press(3, t0 + ms(1800)));
        assert!(c.press(3, t0 + ms(1900)));
    }
}
