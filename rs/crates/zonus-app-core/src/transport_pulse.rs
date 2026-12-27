//! How the toolbar's Play button tells the transport's three states apart (C++ `ToolbarButton`'s
//! `shownKey` and its paused pulse, phased in `MainComponent`'s frame timer): rolling, it is lit and
//! drawn as Pause; paused, it stays lit and only its glyph flashes; stopped, it is unlit. A paused
//! transport that looked like a stopped one would hide the one thing the button has to say.
//!
//! The phase is the app's, not a button's: what pulses is a transport state, and every strip that
//! shows Play pulses in step. The app wakes for the next flip (`PausedPulse::next_flip`) rather
//! than run a timer of its own.

use std::time::{Duration, Instant};

/// How long each phase of the pulse lasts (C++: 450 ms).
pub const PULSE: Duration = Duration::from_millis(450);

/// What the Play button shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlayLook {
    /// Lit in the play colour: rolling, or held.
    pub lit: bool,
    /// Drawn as Pause: the transport rolls, so a press pauses it.
    pub pause_icon: bool,
    /// The glyph takes the face's own colour and vanishes: the off phase of the paused pulse.
    pub glyph_hidden: bool,
}

/// The paused pulse's phase, flipped every `PULSE` while the transport is paused.
#[derive(Clone, Copy, Debug, Default)]
pub struct PausedPulse {
    phase: bool,
    flipped: Option<Instant>,
}

impl PausedPulse {
    /// The phase at `now`: flipped once `PULSE` has passed since the last flip, off whenever the
    /// transport is not paused, so the next pause starts with the glyph shown.
    pub fn step(&mut self, paused: bool, now: Instant) -> bool {
        if !paused {
            *self = Self::default();
            return false;
        }
        match self.flipped {
            None => self.flipped = Some(now),
            Some(at) if now.duration_since(at) >= PULSE => {
                self.phase = !self.phase;
                self.flipped = Some(now);
            }
            Some(_) => {}
        }
        self.phase
    }

    /// When the next flip is due, while paused: the app's wake.
    pub fn next_flip(&self, paused: bool) -> Option<Instant> {
        paused.then_some(self.flipped?).map(|at| at + PULSE)
    }

    /// The Play button for a transport that is `playing` or `paused`.
    pub fn look(&self, playing: bool, paused: bool) -> PlayLook {
        PlayLook {
            lit: playing || paused,
            pause_icon: playing,
            glyph_hidden: paused && self.phase,
        }
    }
}
