//! Following the playhead while the transport rolls (the C++ `ArrangementPanel::followPlayhead`,
//! `scrollToPlayhead`). Smooth mode keeps the playhead at a line 40 % into the view; page mode jumps
//! the view when the playhead leaves it, putting it a tenth in. Manual horizontal scrolling keeps
//! the chosen view until the playhead reaches the follow line or returns from off-screen. A
//! playhead already past the line eases back to it as it approaches the right edge.

use std::time::{Duration, Instant};

use crate::arrangement::Arrangement;
use crate::view_state::ViewState;

const RETURN_THRESHOLD: f64 = 0.85;
const RETURN_DURATION: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayheadFollow {
    state: FollowState,
    last_x: Option<f64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum FollowState {
    #[default]
    Following,
    WaitingForRightEdge,
    WaitingForEntry,
    Returning {
        started: Instant,
        offset: f64,
    },
}

impl PlayheadFollow {
    /// Let the user keep the horizontal view they just chose during playback.
    pub fn suspend_for_scroll(&mut self, a: &Arrangement, px: f64, page: bool) {
        let (x, w) = (a.scroll_x, a.width);
        self.last_x = Some(x);
        self.state = if !(x..x + w).contains(&px) {
            FollowState::WaitingForEntry
        } else if !page && px <= x + smooth_margin(w) {
            FollowState::Following
        } else {
            FollowState::WaitingForRightEdge
        };
    }

    /// One tick while rolling: the playhead at content x `px`; `page` is the page-jump mode.
    pub fn step(
        &mut self,
        a: &mut Arrangement,
        view: &ViewState,
        px: f64,
        page: bool,
        now: Instant,
    ) {
        let (x, w) = (a.scroll_x, a.width);
        if w <= 0.0 {
            return;
        }
        let visible = (x..x + w).contains(&px);
        let margin = smooth_margin(w);
        // Keep viewport changes such as zooming in place when they move the playhead off-screen.
        if self.state == FollowState::Following
            && !visible
            && self.last_x.is_some_and(|last| (last - x).abs() > 0.5)
        {
            self.state = FollowState::WaitingForEntry;
        }
        self.last_x = Some(x);
        match self.state {
            FollowState::WaitingForRightEdge if px < x => {
                self.state = FollowState::WaitingForEntry;
                return;
            }
            FollowState::WaitingForRightEdge if page && visible => return,
            FollowState::WaitingForRightEdge if !page && px > x + margin => {
                if px < x + w * RETURN_THRESHOLD {
                    return;
                }
                self.state = FollowState::Returning {
                    started: now,
                    offset: px - x,
                };
            }
            FollowState::WaitingForEntry if !visible => return,
            FollowState::Returning { .. } if !page && px >= x + margin => {}
            _ => self.state = FollowState::Following,
        }
        let y = a.scroll_y;
        if page {
            if px < x || px > x + w - 4.0 {
                a.scroll_to(view, (px - w / 10.0).max(0.0).floor(), y);
            }
        } else {
            let offset = self.smooth_offset(w, margin, now);
            // Whole pixels, as page mode's: a fractional scroll puts every 1 px waveform column
            // across two pixels, and the translucent halves blend dimmer -- the waveforms pulsed
            // brighter and dimmer with every tick.
            if px > x + offset || px < x {
                a.scroll_to(view, (px - offset).max(0.0).floor(), y);
            }
        }
        self.last_x = Some(a.scroll_x);
    }

    fn smooth_offset(&mut self, width: f64, margin: f64, now: Instant) -> f64 {
        let FollowState::Returning { started, offset } = self.state else {
            return margin;
        };
        let elapsed = now.saturating_duration_since(started);
        if elapsed >= RETURN_DURATION {
            self.state = FollowState::Following;
            return margin;
        }
        // Ease the playhead's screen position while it keeps advancing in the project.
        let progress = elapsed.as_secs_f64() / RETURN_DURATION.as_secs_f64();
        let eased = progress * progress * (3.0 - 2.0 * progress);
        let offset = offset.clamp(margin, (width - 1.0).max(margin));
        margin + (offset - margin) * (1.0 - eased)
    }
}

fn smooth_margin(width: f64) -> f64 {
    (width * 0.4).floor()
}

/// The view centred on the playhead at content x `px` (Scroll to Playhead).
pub fn scroll_to_playhead(a: &mut Arrangement, view: &ViewState, px: f64) {
    let y = a.scroll_y;
    a.scroll_to(view, (px - a.width / 2.0).max(0.0).floor(), y);
}
