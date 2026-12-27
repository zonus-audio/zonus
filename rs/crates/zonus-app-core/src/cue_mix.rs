//! The cue mix, "sends on fader" (the C++ `MixerViewCue.cpp` and the cue items of `MixerViewMenus`,
//! `MixerViewMouse` and `MixerViewSends`): one bus is the mixer's master for a while, and every
//! strip's fader, pan, M and Ø edit that track's SEND into the bus instead of the track. Solo, arm,
//! the inserts and the meters keep meaning what they meant, which is what makes the mode safe. A
//! track with no send sits at -inf and joins the mix when its fader is let go above it.
//!
//! The bus is a way of looking, never saved: it lives in the mixer, like C++'s `cueBusTrackId`.

use zonus_box::Uuid;
use zonus_model::cue;
use zonus_model::project::{Project, SendChannels};
use zonus_model::schema::key;
use zonus_model::sendedit;
use zonus_model::sendroute::{self, Verdict};

use crate::menu_rows::{MenuRow, item, item_if, ticked};

const BASE: u32 = 0xF340_0000;
/// A strip's "Mix into <track>", or a send position's "Mix into <target>".
pub const MIX_INTO: u32 = BASE + 1;
pub const BACK_TO_MAIN: u32 = BASE + 2;
/// The tap of every send into the bus: + 0 pre-fader, + 1 post-fader, + 2 pre-FX (C++ 601..603).
pub const TAP_ALL: u32 = BASE + 10;
pub const ONLY_IN_MIX: u32 = BASE + 20;
pub const COPY_MAIN_MIX: u32 = BASE + 21;
/// A strip's tap pad: + the tap (0 post, 1 pre-fader, 2 pre-FX).
pub const TAP: u32 = BASE + 30;

/// Whether an id is one of these menus'.
pub fn is_cue_item(id: u32) -> bool {
    (BASE..BASE + 0x100).contains(&id)
}

/// Which bus the mixer is the master of, if any; and whether only the tracks in it show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CueMix {
    pub bus: Option<Uuid>,
    pub only_in_mix: bool,
}

/// A track's send into the bus, as a strip shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CueSend {
    pub index: i32,
    pub gain: f32,
    pub pan: f32,
    pub tap: i32,
    pub mute: bool,
    pub phase: bool,
}

impl CueMix {
    /// The bus while it is still a track of the project.
    pub fn bus_in(&self, p: &Project) -> Option<Uuid> {
        self.bus.filter(|b| p.track_box(*b).is_some())
    }

    /// `track` becomes the mixer's master; the master itself is the way back to the main mix.
    pub fn set_bus(&mut self, p: &Project, track: Option<Uuid>) {
        self.bus = track.filter(|t| !p.caps(*t).is_some_and(|c| c.is_master()));
    }

    /// `track`'s send into the bus, or none (not in the mix, the bus itself, or no mix up).
    pub fn send_of(&self, p: &Project, track: Uuid) -> Option<CueSend> {
        let bus = self.bus_in(p).filter(|b| *b != track)?;
        let index = cue::send_index_into(p, track, bus);
        let s = p.sends(track).get(usize::try_from(index).ok()?).cloned()?;
        Some(CueSend {
            index,
            gain: s.gain,
            pan: s.pan,
            tap: s.tap,
            mute: s.mute,
            phase: s.phase,
        })
    }

    /// Whether `track`'s strip shows in this mix: not the bus (its strip is the master column), and
    /// with "only tracks in this mix" not one that sends nothing into it.
    pub fn shows(&self, p: &Project, track: Uuid) -> bool {
        let Some(bus) = self.bus_in(p) else {
            return true;
        };
        track != bus && (!self.only_in_mix || self.send_of(p, track).is_some())
    }

    /// A strip's fader let go at `gain`: the send's level, the send made where there is none, one
    /// undo step. C++ made it on the fader's first move, so that a track joining the mix was heard
    /// while it moved, at the cost of a second undo step. PRE-fader, unlike every other way of
    /// making a send: a monitor mix must not follow the room's faders. Refused, as every other way
    /// of making a send refuses, when the bus already reaches the track.
    pub fn commit_gain(&self, p: &mut Project, track: Uuid, gain: f32) -> bool {
        if let Some(s) = self.send_of(p, track) {
            return sendedit::commit_gain(p, track, s.index, gain);
        }
        let Some(bus) = self.bus_in(p).filter(|b| *b != track) else {
            return false;
        };
        if sendroute::check(p, track, bus) != Verdict::Ok {
            return false;
        }
        p.add_send(track, bus, gain, true, 0.0, SendChannels::default()) >= 0
    }

    /// A strip's pan let go: only a send that exists follows it -- the fader is the way in, a pan
    /// makes no silent send nobody asked for.
    pub fn commit_pan(&self, p: &mut Project, track: Uuid, pan: f32) -> bool {
        self.send_of(p, track)
            .is_some_and(|s| sendedit::commit_pan(p, track, s.index, pan))
    }

    pub fn set_muted(&self, p: &mut Project, track: Uuid, muted: bool) -> bool {
        self.send_of(p, track)
            .is_some_and(|s| sendedit::commit_mute(p, track, s.index, muted))
    }

    pub fn set_phase(&self, p: &mut Project, track: Uuid, phase: bool) -> bool {
        let Some(s) = self.send_of(p, track) else {
            return false;
        };
        p.set_send_phase(track, s.index, phase);
        true
    }

    /// The tap pad's menu, listed in signal order; none for a track not in the mix (no send, no
    /// tap to set).
    pub fn tap_menu(&self, p: &Project, track: Uuid) -> Option<Vec<MenuRow>> {
        let s = self.send_of(p, track)?;
        Some(vec![
            MenuRow::Header("Send tap".into()),
            ticked(TAP + 2, "Pre-FX", s.tap == 2),
            ticked(TAP + 1, "Pre-fader", s.tap == 1),
            ticked(TAP, "Post-fader", s.tap == 0),
        ])
    }

    /// A strip's menu items: "Mix into <it>" on an ordinary track, and the way back while a mix is up.
    pub fn strip_items(&self, p: &Project, track: Uuid) -> Vec<MenuRow> {
        if p.caps(track).is_some_and(|c| c.is_vca()) {
            return Vec::new();
        }
        let mut rows = vec![
            MenuRow::Separator,
            item(MIX_INTO, &mix_into_label(p, track)),
        ];
        if self.bus_in(p).is_some() {
            rows.push(item(BACK_TO_MAIN, "Back to main mix"));
        }
        rows
    }

    /// The mixer menu's own section, at its top and only while a mix is up: what is on screen is
    /// not the main mix, and the menu says so first.
    pub fn section(&self, p: &Project) -> Vec<MenuRow> {
        let Some(bus) = self.bus_in(p) else {
            return Vec::new();
        };
        let feeds = cue::feeds_into(p, bus).len();
        // Counted: the number answers "is there anything to convert?" without a click.
        let title = if feeds == 1 {
            "Tap for the 1 send into this bus".to_string()
        } else {
            format!("Tap for all {feeds} sends into this bus")
        };
        let tap_rows = if feeds > 0 {
            vec![
                item(TAP_ALL, "Pre-fader"),
                item(TAP_ALL + 1, "Post-fader"),
                item(TAP_ALL + 2, "Pre-FX"),
            ]
        } else {
            vec![item_if(TAP_ALL, "Pre-fader", false)]
        };
        vec![
            MenuRow::Header(format!("Cue mix  -  {}", name_of(p, bus))),
            MenuRow::Submenu {
                title,
                rows: tap_rows,
            },
            ticked(ONLY_IN_MIX, "Only tracks in this mix", self.only_in_mix),
            // One undo step, said rather than asked: a dialog in front of a live desk is worse than
            // a press of ctrl-Z behind it.
            item(COPY_MAIN_MIX, "Copy main mix into this bus (replaces it)"),
            item(BACK_TO_MAIN, "Back to main mix"),
            MenuRow::Separator,
        ]
    }

    /// A choice `id` from any of these menus; `track` is the strip (or the send's target) it was
    /// opened on. Returns whether the project changed, and the mix may have changed with it.
    pub fn perform(&mut self, p: &mut Project, track: Option<Uuid>, id: u32) -> CueOutcome {
        match id {
            MIX_INTO => {
                self.set_bus(p, track);
                CueOutcome::View
            }
            BACK_TO_MAIN => {
                self.bus = None;
                CueOutcome::View
            }
            ONLY_IN_MIX => {
                self.only_in_mix = !self.only_in_mix;
                CueOutcome::View
            }
            COPY_MAIN_MIX => match self.bus_in(p) {
                Some(bus) => {
                    p.copy_main_mix_into_sends(bus);
                    CueOutcome::Project
                }
                None => CueOutcome::Nothing,
            },
            x if (TAP_ALL..TAP_ALL + 3).contains(&x) => {
                // C++'s order: pre-fader, post-fader, pre-FX.
                let tap = [1, 0, 2][(x - TAP_ALL) as usize];
                match self.bus_in(p) {
                    Some(bus) if p.set_send_taps_into(bus, tap) > 0 => CueOutcome::Project,
                    _ => CueOutcome::Nothing,
                }
            }
            x if (TAP..TAP + 3).contains(&x) => {
                // The send list may have moved since the menu opened: read the index again.
                match track.and_then(|t| self.send_of(p, t).map(|s| (t, s))) {
                    Some((t, s)) => {
                        p.set_send_tap(t, s.index, (x - TAP) as i32);
                        CueOutcome::Project
                    }
                    None => CueOutcome::Nothing,
                }
            }
            _ => CueOutcome::Nothing,
        }
    }
}

/// What a cue choice changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CueOutcome {
    Project,
    /// The mixer's mix: the strips bind to other values.
    View,
    Nothing,
}

fn name_of(p: &Project, t: Uuid) -> String {
    p.track_box(t)
        .map(|b| b.get(key::NAME).to_text())
        .unwrap_or_default()
}

/// "Mix into Monitors".
pub fn mix_into_label(p: &Project, track: Uuid) -> String {
    format!("Mix into {}", name_of(p, track))
}
