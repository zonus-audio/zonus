//! Whether a track's input and output are routed to anything: the rules that light the halves of
//! the IN and OUT pads in the header and the mixer, in one place so the two agree (the C++
//! `TrackIoModel.h`).

/// "Explicitly nothing", for the audio bus and the MIDI source, whose EMPTY already means the
/// default channels and any source.
pub const NONE_SENTINEL: &str = "(none)";

pub fn has_audio_input(audio_bus: &str) -> bool {
    audio_bus != NONE_SENTINEL
}

pub fn has_midi_input(midi_source: &str) -> bool {
    midi_source != NONE_SENTINEL
}

pub fn feeds_parent_bus(master_send: bool) -> bool {
    master_send
}

pub fn has_hw_sends(num_hw_sends: usize) -> bool {
    num_hw_sends > 0
}

/// MIDI out has no sentinel: empty is its only nothing.
pub fn has_midi_output(midi_port: &str) -> bool {
    !midi_port.is_empty()
}
