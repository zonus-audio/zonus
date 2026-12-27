//! A long job's progress window (C++ `ProgressRunner`'s `runWithDeferredProgress`): its title, the
//! line under the bar, how far it has got, and whether the person pressed Cancel. The window does
//! not appear at once: only once the job has run for `SHOW_AFTER` AND still has more than half of
//! itself left, so a quick job, or one nearly done by then, never flashes a dialog. Once shown it
//! stays until the job ends.

use std::time::Duration;

/// How long a job runs before its window may show.
pub const SHOW_AFTER: Duration = Duration::from_millis(500);
/// How far along it may be at most, by then, for its window to show.
pub const SHOW_BELOW: f64 = 0.5;

#[derive(Clone, Debug, PartialEq)]
pub struct ProgressJob {
    title: String,
    status: String,
    progress: f64,
    can_cancel: bool,
    cancelled: bool,
    shown: bool,
}

impl ProgressJob {
    pub fn new(title: impl Into<String>, can_cancel: bool) -> Self {
        Self {
            title: title.into(),
            status: String::new(),
            progress: 0.0,
            can_cancel,
            cancelled: false,
            shown: false,
        }
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn status(&self) -> &str {
        &self.status
    }

    pub fn set_status(&mut self, status: impl Into<String>) {
        self.status = status.into();
    }

    /// How far it has got, 0 to 1.
    pub fn progress(&self) -> f64 {
        self.progress
    }

    pub fn set_progress(&mut self, p: f64) {
        self.progress = p.clamp(0.0, 1.0);
    }

    pub fn can_cancel(&self) -> bool {
        self.can_cancel
    }

    /// Cancel pressed: the job stops at its next step. Nothing for a job that cannot be cancelled.
    pub fn cancel(&mut self) {
        self.cancelled |= self.can_cancel;
    }

    pub fn cancelled(&self) -> bool {
        self.cancelled
    }

    /// Whether its window is up, `elapsed` after the job started.
    pub fn should_show(&mut self, elapsed: Duration) -> bool {
        self.shown |= elapsed >= SHOW_AFTER && self.progress < SHOW_BELOW;
        self.shown
    }
}
