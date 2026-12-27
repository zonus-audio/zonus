//! The clip, take and comp-group builders of the schema.

use std::sync::Arc;

use zonus_box::{BoxData, BoxGraph, Object, Uuid, Value};

use super::{append_child, empty_array, key, types};
use crate::boxtime;
use crate::time::{SampleCount, TimeConv};
use crate::timeline::{Comp, FadeCurve};

const EQUAL_POWER: i32 = FadeCurve::EqualPower as i32;

/// What a new audio clip is: its name, where it sits, the window into its source, its gain, and
/// the media it plays. An empty `source_file` or `media` is not written.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipSpec {
    pub name: String,
    pub start: SampleCount,
    pub offset: SampleCount,
    pub length: SampleCount,
    pub gain: f64,
    pub source_file: String,
    pub media: String,
}

impl Default for ClipSpec {
    fn default() -> Self {
        Self {
            name: String::new(),
            start: 0,
            offset: 0,
            length: 0,
            gain: 1.0,
            source_file: String::new(),
            media: String::new(),
        }
    }
}

/// Sets every property of a fresh audio-clip box. No transaction of its own and no link under a
/// parent, so split, glue and duplicate can build a clip inside a larger single-undo-step edit.
/// Fades default to none.
pub fn init_clip_box(g: &mut BoxGraph, clip: Uuid, tc: &TimeConv, spec: &ClipSpec) {
    g.set(clip, key::NAME, spec.name.as_str());
    // The window in SECONDS, through boxtime so the span rule is applied once: the length is
    // measured from the start, which is why the start is written first.
    boxtime::set_window(g, clip, spec.start, spec.length, tc);
    boxtime::set_offset(g, clip, spec.offset, tc);
    g.set(clip, key::GAIN, spec.gain);
    boxtime::set_fade_in(g, clip, 0, tc);
    g.set(clip, key::FADE_IN_CURVE, EQUAL_POWER);
    boxtime::set_fade_out(g, clip, 0, tc);
    g.set(clip, key::FADE_OUT_CURVE, EQUAL_POWER);
    for flag in [
        key::FADE_IN_XFADE,
        key::FADE_OUT_XFADE,
        key::REVERSED,
        key::PHASE_INVERT,
        key::LOOP_ENABLED,
        key::MUTED,
    ] {
        g.set(clip, flag, false);
    }
    g.set(clip, key::COLOUR, 0); // per-clip colour override; 0 = inherit the track's
    if !spec.source_file.is_empty() {
        g.set(clip, key::SOURCE_FILE, spec.source_file.as_str());
    }
    if !spec.media.is_empty() {
        g.set(clip, key::MEDIA, spec.media.as_str()); // the audio itself, by its name in media/
    }
}

/// Adds an audio-clip box and links it under a track, as one undo step.
pub fn add_clip(g: &mut BoxGraph, track: Uuid, tc: &TimeConv, spec: &ClipSpec) -> Uuid {
    g.transaction(|g| {
        let clip = g.create_box(types::AUDIO_CLIP);
        init_clip_box(g, clip, tc, spec);
        append_child(g, track, key::CLIPS, clip);
        clip
    })
}

/// How an audio clip PLAYS, as opposed to where it sits, which window it shows and how it fades:
/// the properties every copy of a clip carries (a split half, a duplicate, a paste).
///
/// ONE list, because each of those copies used to name the properties itself, and a property added
/// later reached whichever copies somebody remembered. A key the original does not have stays
/// absent in the copy.
///
/// `media` heads it: a copy plays the SAME audio. The time-stretch keys are on it for a sharper
/// reason than "the copy should sound the same": a stretched clip's window is measured in STRETCHED
/// samples, so a copy that keeps the window and loses the ratio reads the same numbers at 1.0. The
/// warp markers travel verbatim because they map the whole media. `followBeats` is right for a
/// duplicate or a paste and wrong for a split half, which covers fewer beats; the split measures it
/// again for both halves. The view keys are how the clip is DRAWN, so a split half does not change
/// colour under the user's hand.
pub const CLIP_PLAYBACK_KEYS: [&str; 21] = [
    key::MEDIA,
    key::REVERSED,
    key::PHASE_INVERT,
    key::MUTED,
    key::COLOUR,
    key::LOOP_ENABLED,
    key::LOOP_START_SEC,
    key::LOOP_UNIT_SEC,
    key::CHANNEL_MODE,
    key::CHANNEL_INDEX,
    key::STRETCH_RATIO,
    key::CLIP_TEMPO,
    key::TRANSPOSE,
    key::PRESERVE_FORMANTS,
    key::WARP_MARKERS,
    key::FOLLOW_TEMPO,
    key::FOLLOW_BEATS,
    key::VIEW_WAVEFORM_DISPLAY,
    key::VIEW_SPECTROGRAM_RANGE,
    key::VIEW_COLOUR_RANGE,
    key::VIEW_COLOUR_HUES,
];

/// A clip's playback properties captured by value, in the list's order: what the clipboard holds
/// between copy and paste, when there is no box left to read them from.
pub type ClipPlayback = Vec<(Arc<str>, Value)>;

pub fn capture_clip_playback(clip: &BoxData) -> ClipPlayback {
    CLIP_PLAYBACK_KEYS
        .iter()
        .filter_map(|k| clip.get_ref(k).map(|v| (Arc::from(*k), v.clone())))
        .collect()
}

pub fn apply_clip_playback(g: &mut BoxGraph, clip: Uuid, props: &ClipPlayback) {
    for (k, v) in props {
        g.set(clip, k, v.clone());
    }
}

pub fn copy_clip_playback(g: &mut BoxGraph, from: Uuid, to: Uuid) {
    let Some(props) = g.get_box(from).map(capture_clip_playback) else {
        return;
    };
    apply_clip_playback(g, to, &props);
}

/// Seeds a comp-group box: one empty comp ("A"), packed, result gain and edge fades off like a
/// clip. No transaction of its own. `xfade_samples` is the new comp's boundary crossfade: a real
/// one, not zero, because a comp boundary joins two different takes and a hard cut there clicks.
pub fn init_comp_group_box(
    g: &mut BoxGraph,
    cg: Uuid,
    tc: &TimeConv,
    start: SampleCount,
    loop_length: SampleCount,
    xfade_samples: SampleCount,
) {
    boxtime::set_region(g, cg, start, loop_length, tc);
    g.set(cg, key::ACTIVE_TAKE, 0);
    g.set(cg, key::TAKES, empty_array());
    // Start with one empty comp. Legacy `comp`/`xfade` are read only when loading old files.
    let comp0: Value = Object::new()
        .with(key::NAME, "")
        .with(key::COMP, empty_array())
        .with(key::XFADE_SEC, tc.to_seconds(xfade_samples.max(0)))
        .into();
    g.set(cg, key::COMPS, vec![comp0]);
    g.set(cg, key::ACTIVE_COMP, 0);
    g.set(cg, key::COMP_EXPANDED, false); // packed by default; the user opens the take folder
    g.set(cg, key::TAKE_ROW_H, 0); // inherit the app-wide take-row height until resized
    boxtime::set_fade_in(g, cg, 0, tc);
    boxtime::set_fade_out(g, cg, 0, tc);
    g.set(cg, key::FADE_IN_CURVE, EQUAL_POWER);
    g.set(cg, key::FADE_OUT_CURVE, EQUAL_POWER);
    g.set(cg, key::GAIN, 1.0); // result master gain, unity like a clip
}

/// Writes a comp group's comps and active index onto its box. A free function because the
/// importer builds a graph with no project behind it and the project needs the identical bytes.
pub fn write_comps_onto(
    g: &mut BoxGraph,
    cg: Uuid,
    tc: &TimeConv,
    comps: &[Comp],
    active_comp: i32,
) {
    let arr: Value = comps
        .iter()
        .map(|c| {
            let segments: Value = c
                .segments
                .iter()
                .map(|seg| {
                    // Both edges are POSITIONS, not a start and a length: two consecutive segments
                    // share a boundary, and converting each edge keeps them joined by construction.
                    Object::new()
                        .with("fromSec", tc.to_seconds(seg.from))
                        .with("toSec", tc.to_seconds(seg.to))
                        .with("take", seg.lane) // the JSON key stays "take"; the value is the lane
                        .into()
                })
                .collect();
            Object::new()
                .with(key::NAME, c.name.as_str())
                .with(key::COMP, segments)
                .with(key::XFADE_SEC, tc.to_seconds(c.xfade))
                .into()
        })
        .collect();
    g.set(cg, key::COMPS, arr);
    let last = (comps.len() as i32 - 1).max(0);
    g.set(cg, key::ACTIVE_COMP, active_comp.clamp(0, last));
}

/// Adds a comp group (take region) under a track, as one undo step.
pub fn add_comp_group(
    g: &mut BoxGraph,
    track: Uuid,
    tc: &TimeConv,
    start: SampleCount,
    loop_length: SampleCount,
    xfade_samples: SampleCount,
) -> Uuid {
    g.transaction(|g| {
        let cg = g.create_box(types::COMP_GROUP);
        init_comp_group_box(g, cg, tc, start, loop_length, xfade_samples);
        append_child(g, track, key::COMP_GROUPS, cg);
        cg
    })
}

/// What a new take is: a window into a source file, on take lane `lane`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TakeSpec {
    pub name: String,
    pub offset: SampleCount,
    pub length: SampleCount,
    pub source_file: String,
    pub lane: i32,
    pub media: String,
}

/// Adds a take (an audio-clip window into a source) under a comp group, as one undo step.
pub fn add_take(g: &mut BoxGraph, comp_group: Uuid, tc: &TimeConv, spec: &TakeSpec) -> Uuid {
    g.transaction(|g| {
        let take = g.create_box(types::AUDIO_CLIP);
        g.set(take, key::NAME, spec.name.as_str());
        // Placement comes from the comp group, so a take's own start is 0, which also makes its
        // length a span off zero: right for a window into media.
        boxtime::set_window(g, take, 0, spec.length, tc);
        boxtime::set_offset(g, take, spec.offset, tc);
        g.set(take, key::GAIN, 1.0);
        g.set(take, key::RATING, 0); // take-folder favourite star (0 = unrated)
        g.set(take, key::TAKE_LANE, spec.lane);
        g.set(take, key::FADE_IN_CURVE, EQUAL_POWER);
        g.set(take, key::FADE_OUT_CURVE, EQUAL_POWER);
        if !spec.source_file.is_empty() {
            g.set(take, key::SOURCE_FILE, spec.source_file.as_str());
        }
        if !spec.media.is_empty() {
            g.set(take, key::MEDIA, spec.media.as_str());
        }
        append_child(g, comp_group, key::TAKES, take);
        take
    })
}
