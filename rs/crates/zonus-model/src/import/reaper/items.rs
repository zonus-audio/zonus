//! REAPER items into clips, and what an item and a track carry with them: the source, fades,
//! envelopes and the names of an FX chain (`ReaperImport.cpp`, the item half).

use super::super::rpp::Node;
use super::super::session::{Clip, Envelope, EnvelopePoint};
use super::channels::read_take_channel_mode;
use super::report::Tally;
use super::{EPS, decode_colour};
use crate::automation_curve::{BEND, HOLD, LINEAR, SMOOTH};
use crate::paths;
use crate::timeline::FadeCurve;

/// REAPER's fade shape: 0 linear and 1 (REAPER's default) our default are certain; the rest are
/// an approximation, reported.
fn fade_curve(shape: i32) -> FadeCurve {
    match shape {
        1 => FadeCurve::EqualPower,
        2 => FadeCurve::Exponential,
        3 => FadeCurve::Logarithmic,
        4 => FadeCurve::SCurve,
        _ => FadeCurve::Linear,
    }
}

/// A `FILE` path resolved against the project's directory, kept even when it does not exist. A
/// Windows relative path's backslashes become separators.
pub(super) fn resolve_media(path: &str, project_dir: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let path = if !path.contains('/') && path.contains('\\') {
        path.replace('\\', "/")
    } else {
        path.to_string()
    };
    if paths::is_absolute(&path) {
        paths::normalise(&path)
    } else {
        paths::resolve(project_dir, &path)
    }
}

/// A take's `<SOURCE>`; a SECTION wraps the real source one level down.
struct SourceInfo {
    file: String,
    /// WAVE, FLAC, MP3, MIDI, EMPTY, ...
    format: String,
    start_offset: f64,
    reversed: bool,
}

fn read_source(source: &Node, project_dir: &str) -> SourceInfo {
    let mut info = SourceInfo {
        file: String::new(),
        format: source.text_or(0, ""),
        start_offset: 0.0,
        reversed: false,
    };
    if info.format == "SECTION" {
        info.start_offset = source.number_of("STARTPOS", 0, 0.0);
        let mode = source.integer_of("MODE", 0, 0);
        info.reversed = mode == 2 || mode == 3;
        if let Some(inner) = source.child("SOURCE") {
            info.format = inner.text_or(0, "");
            info.file = resolve_media(&inner.text_of("FILE", 0, ""), project_dir);
        }
        return info;
    }
    info.file = resolve_media(&source.text_of("FILE", 0, ""), project_dir);
    info
}

/// One envelope chunk: `PT <time> <value> <shape>`, and `ACT` saying whether it is armed. Shapes
/// 0 and 1 cross exactly; the rest are approximated and counted. False when it has no points.
pub(super) fn read_envelope(node: &Node, key: &str, out: &mut Envelope, tally: &mut Tally) -> bool {
    out.key = key.to_string();
    out.enabled = node.integer_of("ACT", 0, 1) != 0;
    for pt in node.all_children("PT") {
        let mut p = EnvelopePoint {
            time: pt.number(0, 0.0),
            value: pt.number(1, 0.0),
            ..EnvelopePoint::default()
        };
        match pt.integer(2, 0) {
            0 => p.shape = LINEAR,
            1 => p.shape = HOLD,
            s => {
                tally.approximate_env_shapes += 1;
                match s {
                    2 => p.shape = SMOOTH,
                    3 => (p.shape, p.tension) = (BEND, 0.5),
                    4 => (p.shape, p.tension) = (BEND, -0.5),
                    _ => p.shape = BEND,
                }
            }
        }
        out.points.push(p);
    }
    // Sorted, as a lane requires; C++'s `std::sort` and this stable sort agree unless two points
    // share a time.
    out.points.sort_by(|a, b| {
        a.time
            .partial_cmp(&b.time)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    !out.points.is_empty()
}

/// Every plug-in an FX chain names, added to the list of what a rebuild must put back.
pub(super) fn collect_fx_names(chain: &Node, into: &mut Vec<String>) {
    for fx in chain.children.iter().filter(|c| c.is_chunk) {
        let name = match fx.name.as_str() {
            "VST" | "AU" | "CLAP" | "LV2" => fx.text_or(0, ""),
            "JS" => format!("JS: {}", fx.text_or(0, "")),
            _ => continue,
        };
        if !into.contains(&name) {
            into.push(name);
        }
    }
}

/// An audio item into a clip; false when it is none (no source, empty, no file, no length).
pub(super) fn read_item(
    item: &Node,
    project_dir: &str,
    red_in_low_byte: bool,
    clip: &mut Clip,
    tally: &mut Tally,
) -> bool {
    let Some(source) = item.child("SOURCE") else {
        tally.empty_items += 1;
        return false;
    };
    // The fixed lane: `YPOS y height`, the lane a fraction of the track height.
    if let Some(ypos) = item.child("YPOS") {
        let h = ypos.number(1, 0.0);
        if h > 0.0 {
            clip.lane = round_to_int(ypos.number(0, 0.0) / h).max(0);
        }
    }
    let info = read_source(source, project_dir);
    if info.format == "MIDI" {
        tally.midi_items += 1;
        return false;
    }
    if info.format == "EMPTY" {
        tally.empty_items += 1;
        return false;
    }
    if info.file.is_empty() {
        tally.foreign_sources += 1; // a generator: timecode, video
        return false;
    }
    clip.name = item.text_of("NAME", 0, "");
    clip.position = item.number_of("POSITION", 0, 0.0);
    clip.length = item.number_of("LENGTH", 0, 0.0);
    clip.offset = item.number_of("SOFFS", 0, 0.0) + info.start_offset;
    clip.muted = item.flag_of("MUTE", 0, false);
    clip.loop_enabled = item.flag_of("LOOP", 0, false);
    clip.reversed = info.reversed;

    // Item trim times take volume; a negative take volume is REAPER's polarity flip.
    let trim = item.number_of("VOLPAN", 0, 1.0);
    let take_vol = item.number_of("VOLPAN", 2, 1.0);
    clip.gain = (trim * take_vol).abs();
    clip.phase_invert = take_vol < 0.0;

    if let Some(f) = item.child("FADEIN") {
        clip.fade_in = f.number(1, 0.0).max(0.0);
        clip.fade_in_curve = fade_curve(f.integer(0, 0));
        if clip.fade_in > 0.0 && f.integer(0, 0) > 1 {
            tally.approximate_fades += 1;
        }
    }
    if let Some(f) = item.child("FADEOUT") {
        clip.fade_out = f.number(1, 0.0).max(0.0);
        clip.fade_out_curve = fade_curve(f.integer(0, 0));
        if clip.fade_out > 0.0 && f.integer(0, 0) > 1 {
            tally.approximate_fades += 1;
        }
    }
    if let Some(rate) = item.child("PLAYRATE") {
        let play_rate = rate.number(0, 1.0);
        if play_rate > 0.0 && (play_rate - 1.0).abs() > 1.0e-6 {
            clip.stretch_ratio = 1.0 / play_rate; // ours output/input, REAPER's input/output
            if !rate.flag(1, true) {
                tally.resampled_items += 1;
            }
        }
        clip.transpose = rate.number(2, 0.0);
    }
    if clip.reversed && clip.offset > EPS {
        tally.approximate_reverse += 1;
    }
    read_take_channel_mode(item, clip, tally);
    clip.colour = decode_colour(item.integer_of("COLOR", 0, 0), red_in_low_byte);
    clip.source_file = info.file;
    clip.length > 0.0
}

/// To nearest, a half to even.
pub(super) fn round_to_int(v: f64) -> i32 {
    v.round_ties_even() as i32
}
