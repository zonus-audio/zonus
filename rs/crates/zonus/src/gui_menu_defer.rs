//! A menu's choice carried out once the menu is gone from the screen. Carried out at once, a command that opens a
//! native dialog -- File > Import Audio's chooser, Open's, a save question -- runs that dialog's
//! modal loop while the menu's popup window is still up, so the menu stayed on screen over the
//! dialog until it closed (the person's report, 2026-10-25).
//!
//! The run loop closes a popup window after the app's idle turn, then draws. So a chosen item waits
//! for one idle turn (the popup goes after it), then for a frame presented after that (the window
//! drawn without the menu), and is carried out at the next idle turn; a short timeout stands in for
//! a frame that never comes. Only the running app defers: the tests deliver a choice at once.

use std::time::{Duration, Instant};

use zonus_ui::{Action, MenuAction};

use super::{Host, ZonusApp};

/// How long a choice waits for its frame at most.
const TIMEOUT: Duration = Duration::from_millis(150);
/// How soon the loop looks again while a choice waits.
const POLL: Duration = Duration::from_millis(5);

#[derive(Default)]
pub(crate) struct MenuDefer {
    /// Whether choices wait at all (the running app only).
    pub(crate) on: bool,
    waiting: Vec<Action>,
    since: Option<Instant>,
    /// An idle turn passed since the choice: the popup window is closed after it.
    idled: bool,
    /// A frame was presented after that turn.
    presented: bool,
}

impl ZonusApp {
    /// `action`, a menu's choice, held back until the menu is off the screen; given back when it
    /// is something else or the app does not defer.
    pub(crate) fn defer_menu_choice(&mut self, action: Action) -> Option<Action> {
        let d = &mut self.menu_defer;
        if !d.on || action.get::<MenuAction>().is_none() {
            return Some(action);
        }
        d.waiting.push(action);
        d.since.get_or_insert_with(Instant::now);
        (d.idled, d.presented) = (false, false);
        None
    }

    /// A window's frame was presented.
    pub(crate) fn menu_frame_presented(&mut self) {
        let d = &mut self.menu_defer;
        if d.idled {
            d.presented = true;
        }
    }

    /// The idle turn: a held choice carried out once the menu is gone. When to look again.
    pub(crate) fn run_deferred_menu_choices(
        &mut self,
        host: &mut dyn Host,
        now: Instant,
    ) -> Option<Instant> {
        let d = &mut self.menu_defer;
        if d.waiting.is_empty() {
            return None;
        }
        let late = d.since.is_some_and(|s| now.duration_since(s) >= TIMEOUT);
        if !(d.presented || late) {
            d.idled = true;
            return Some(now + POLL);
        }
        let actions = std::mem::take(&mut d.waiting);
        (d.since, d.idled, d.presented) = (None, false, false);
        let on = std::mem::replace(&mut self.menu_defer.on, false);
        self.actions(host, actions);
        self.menu_defer.on = on;
        None
    }
}
