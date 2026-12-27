//! The mixer while a cue mix is up (the cue half of C++ `MixerView::refresh`, `rowsToShow` and
//! `MixerViewPaint`): the bus leaves the strips and takes the master column, every other strip's
//! fader, pan, M and Ø show its send into the bus, its OUT pad is the send's tap, and a strip not
//! in the mix is veiled. What the controls do is `cue_mix`.

use zonus_box::Uuid;
use zonus_model::project::Project;

use crate::cue_mix::CueSend;
use crate::mixer::{Mixer, MixerStrip};
use crate::mixer_columns::short_tap_label;
use crate::track_layout::TrackState;

/// What a cue mix makes of a strip's drawing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StripCue {
    /// A track's strip: its send's tap where OUT is, or none when it is not in the mix (veiled,
    /// a dash where the tap would be).
    Send { tap: Option<String> },
    /// The master column showing the bus: its M and S where MONO and DIM are, its pan where the
    /// correlation is, its name in the accent.
    Bus,
}

/// The cue mix as of the last refresh: the bus, and each strip's send into it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CueState {
    pub bus: Option<Uuid>,
    pub sends: Vec<(Uuid, Option<CueSend>)>,
}

impl Mixer {
    /// The bus while a cue mix is up.
    pub fn cue_bus(&self) -> Option<Uuid> {
        self.cue_state.bus
    }

    /// Re-read after the strips: which bus, and each strip's send into it.
    pub(crate) fn refresh_cue(&mut self, p: &Project) {
        let bus = self.cue.bus_in(p);
        self.cue_state = CueState {
            bus,
            sends: match bus {
                Some(_) => self
                    .strips
                    .iter()
                    .map(|s| (s.id, self.cue.send_of(p, s.id)))
                    .collect(),
                None => Vec::new(),
            },
        };
    }

    /// Whether strip `s`'s read-outs end in its pan: a track's, and a cue bus's in the master
    /// column, which has a pan of its own there (the person's ask; C++ showed the gain alone).
    pub fn shows_pan_readout(&self, s: &MixerStrip) -> bool {
        !s.vca && (!s.master || self.cue_state.bus == Some(s.id))
    }

    /// `track`'s send into the bus as of the last refresh.
    pub fn cue_send(&self, track: Uuid) -> Option<CueSend> {
        self.cue_state
            .sends
            .iter()
            .find(|(t, _)| *t == track)
            .and_then(|(_, s)| *s)
    }

    /// What a cue mix makes of strip `s`: its state rebound to its send (gain, pan, mute and phase;
    /// silence, centre and off when it has none), and how it is drawn. None outside a cue mix.
    pub(crate) fn cue_override(&self, s: &MixerStrip, st: &mut TrackState) -> Option<StripCue> {
        let bus = self.cue_state.bus?;
        if s.id == bus {
            return Some(StripCue::Bus);
        }
        let cs = self.cue_send(s.id);
        st.gain = cs.map_or(0.0, |c| c.gain);
        st.pan = cs.map_or(0.0, |c| c.pan);
        st.muted = cs.is_some_and(|c| c.mute);
        st.phase = cs.is_some_and(|c| c.phase);
        Some(StripCue::Send {
            tap: cs.map(|c| short_tap_label(c.tap).to_string()),
        })
    }
}

/// Where the cue bus's pan knob stands in the master column: over the correlation meter and the
/// loudness, both blank in a cue mix, as large as a track's pan knob (`knob`, the skin's `pan_h`)
/// where they allow. C++ held it to the correlation's 12 px row; the person asked for it larger and
/// drawn as a track's (2026-10-23).
pub fn cue_pan_rect(r: &crate::mixer_strip_layout::StripRects, knob: i32) -> crate::geometry::Rect {
    let c = r.correlation;
    let bottom = if r.loudness.is_empty() {
        c.bottom()
    } else {
        r.loudness.bottom()
    };
    let area = crate::geometry::Rect::new(c.x, c.y, c.w, (bottom - c.y).max(0));
    let side = knob.min(area.w).min(area.h);
    crate::geometry::Rect::new(
        area.x + (area.w - side) / 2,
        area.y + (area.h - side) / 2,
        side,
        side,
    )
}
