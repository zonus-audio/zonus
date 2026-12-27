//! REAPER channels: how wide a track is, which of a take's
//! source channels it plays, and which channels a send, a parent feed and a hardware output carry
//! (`ReaperImportChannels.cpp`). Every layout and behaviour was heard in REAPER 7.59
//! (`scripts/reaper/channel-fields.lua`); what REAPER does that we cannot is counted, never
//! approximated in silence.

use super::super::rpp::Node;
use super::super::session::{Clip, HwSend, Send, Track};
use super::report::Tally;
use crate::timeline::{MAX_TRACK_CHANNELS, MIN_TRACK_CHANNELS};

const WIDEST: i32 = MAX_TRACK_CHANNELS;

// Take channel modes (CHANMODE): 0-2 normal, reverse stereo, downmix; then one channel each from 3
// (channel 1) to 66 (channel 64); then a pair from 67 (1/2) to 129 (63/64).
const FIRST_SINGLE_MODE: i32 = 3;
const FIRST_PAIR_MODE: i32 = 67;

/// `AudioClip::ChannelMode`.
const MODE_DOWNMIX: i32 = 1;
const MODE_SINGLE: i32 = 2;
const MODE_PAIR: i32 = 3;

/// REAPER's source-channel field (`I_SRCCHAN`): the low ten bits the first channel, the rest how
/// many (0 a pair, 1 one channel, k >= 2 that many pairs). -1 is no audio at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SourceChannels {
    pub first: i32,
    pub count: i32,
    pub none: bool,
}

/// A hardware output: its invented name, how many channels land there, whether a loopback.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct HwOutput {
    pub name: String,
    pub width: i32,
    pub loopback: bool,
}

impl Default for HwOutput {
    fn default() -> Self {
        Self {
            name: String::new(),
            width: 2,
            loopback: false,
        }
    }
}

pub(super) fn decode_source_channels(field: i32) -> SourceChannels {
    if field < 0 {
        return SourceChannels {
            first: 0,
            count: 0,
            none: true,
        };
    }
    let pairs = field >> 10;
    SourceChannels {
        first: field & 1023,
        count: match pairs {
            0 => 2,
            1 => 1,
            _ => 2 * pairs,
        },
        none: false,
    }
}

/// `&1024` a mono output, `&512` a loopback, the low bits the first channel (0-based). The name
/// carries the channels it came from: "Out 3/4", "Out 7", "Out 1-6".
pub(super) fn decode_hw_output(output_field: i32, carried: i32) -> HwOutput {
    let mut out = HwOutput::default();
    if output_field < 0 {
        return out;
    }
    out.loopback = output_field & 512 != 0;
    out.width = if output_field & 1024 != 0 {
        1
    } else {
        carried.clamp(2, WIDEST)
    };
    let first = (output_field & 511) + 1;
    out.name = match out.width {
        1 => format!("Out {first}"),
        2 => format!("Out {first}/{}", first + 1),
        w => format!("Out {first}-{}", first + w - 1),
    };
    out
}

pub(super) fn read_track_channels(track: &Node, out: &mut Track, tally: &mut Tally) {
    let channels = track.integer_of("NCHAN", 0, 2);
    if channels > WIDEST {
        tally.tracks_beyond_max += 1;
    }
    out.channels = channels.clamp(MIN_TRACK_CHANNELS, WIDEST);
    out.parent_channel = track.integer_of("MAINSEND", 1, 0).max(0);
    out.parent_count = track.integer_of("MAINSEND_NCH", 0, 0).max(0);
    if out.parent_count == 1 {
        tally.parent_one_channel += 1;
    }
}

pub(super) fn read_take_channel_mode(item: &Node, clip: &mut Clip, tally: &mut Tally) {
    let mode = item.integer_of("CHANMODE", 0, 0);
    if mode == 1 {
        tally.reversed_stereo += 1;
    } else if mode == 2 {
        clip.channel_mode = MODE_DOWNMIX;
        clip.downmix_first_pair_only = true;
    } else if (FIRST_SINGLE_MODE..FIRST_PAIR_MODE).contains(&mode) {
        clip.channel_mode = MODE_SINGLE;
        clip.channel_index = mode - FIRST_SINGLE_MODE;
    } else if mode >= FIRST_PAIR_MODE && mode - FIRST_PAIR_MODE + 2 <= WIDEST {
        clip.channel_mode = MODE_PAIR;
        clip.channel_index = mode - FIRST_PAIR_MODE;
    } else if mode >= FIRST_PAIR_MODE {
        tally.channel_modes_beyond_max += 1;
    }
}

/// A receive's channels onto `send`; false when it carries no audio and is no send here.
pub(super) fn read_receive_channels(
    receive: &Node,
    source_width: i32,
    send: &mut Send,
    tally: &mut Tally,
) -> bool {
    let source = decode_source_channels(receive.integer(7, 0));
    if source.none {
        tally.midi_only_sends += 1;
        return false;
    }
    let destination = receive.integer(8, 0);
    if receive.integer(5, 0) != 0 || destination & 1024 != 0 {
        tally.send_mono_sums += 1;
    }
    send.src_first = source.first;
    send.dst_first = destination & 1023;
    // REAPER's pair is two channels, ours with no count every channel from the first: the count
    // is written only where they differ.
    let all = source.first == 0 && send.dst_first == 0 && source.count >= source_width;
    send.src_count = if all { 0 } else { source.count };
    true
}

/// A hardware output's channels onto `send`, and the output it lands on.
pub(super) fn read_hw_output_channels(
    hw_out: &Node,
    track_width: i32,
    send: &mut HwSend,
    tally: &mut Tally,
) -> HwOutput {
    let source = decode_source_channels(hw_out.integer(6, 0));
    if source.none {
        tally.midi_only_sends += 1;
        return HwOutput::default();
    }
    let out = decode_hw_output(hw_out.integer(0, -1), source.count);
    if out.width == 1 && source.count > 2 {
        tally.hw_mono_sums += 1;
    }
    send.src_first = source.first;
    send.src_count = if source.first == 0 && source.count >= track_width {
        0
    } else {
        source.count
    };
    out
}
