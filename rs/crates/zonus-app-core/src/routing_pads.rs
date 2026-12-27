//! What lights a track's routing pads (the C++ `trackio::routingPadState` and `hasVcaGroup`): S/R
//! (sends | receives), IN (audio | MIDI), OUT (master or folder | hardware | MIDI) and VCA. Left is
//! what arrives, right what leaves, in all three split pads. Read off the document, so the header
//! and the mixer ask one question and cannot disagree; the rules for which strings count as
//! routed are `zonus_model::track_io`'s.

use zonus_box::Uuid;
use zonus_model::cue;
use zonus_model::project::Project;
use zonus_model::track_io;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoutingPads {
    /// S/R: this track feeds something, something feeds it.
    pub sends: bool,
    pub receives: bool,
    /// IN: audio arrives, MIDI arrives.
    pub audio_in: bool,
    pub midi_in: bool,
    /// OUT: the master (or folder) feed, hardware busses, a MIDI port.
    pub parent_bus: bool,
    pub hw_sends: bool,
    pub midi_out: bool,
    /// In at least one VCA group (a stale id naming a deleted group does not count).
    pub vca: bool,
}

impl RoutingPads {
    pub fn of(p: &Project, track: Uuid) -> Self {
        Self {
            sends: !p.sends(track).is_empty(),
            receives: cue::has_receives(p, track),
            audio_in: track_io::has_audio_input(&p.track_input_bus(track)),
            midi_in: track_io::has_midi_input(&p.track_midi_source(track)),
            parent_bus: track_io::feeds_parent_bus(p.master_send(track)),
            hw_sends: track_io::has_hw_sends(p.hw_send_buses(track).len()),
            midi_out: track_io::has_midi_output(&p.track_midi_output(track)),
            vca: !p.vca_masters_of(track).is_empty(),
        }
    }
}
