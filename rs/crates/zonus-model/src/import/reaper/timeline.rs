//! REAPER's timeline into ours: the tempo and meter maps, the metronome, markers and regions
//! (`ReaperImportTimeline.cpp`).

use super::super::rpp::Node;
use super::super::session::{ImportedSession, Marker};
use super::report::Tally;
use super::{EPS, decode_colour};
use crate::timeline::{MeterPoint, TempoPoint, TimeSignature};

const DEFAULT_BPM: f64 = 120.0;

/// How many quarter-note beats a segment of `seconds` spans. A ramp is linear in BEATS here, so
/// its span is the inverse of that map's own integral: every tempo point lands on the second
/// REAPER put it at.
fn beats_in_segment(seconds: f64, from_bpm: f64, to_bpm: f64, ramp: bool) -> f64 {
    if seconds <= 0.0 || from_bpm <= 0.0 {
        return 0.0;
    }
    if !ramp || to_bpm <= 0.0 || (to_bpm - from_bpm).abs() < 1.0e-6 {
        return seconds * from_bpm / 60.0;
    }
    seconds * (to_bpm - from_bpm) / (60.0 * (to_bpm / from_bpm).ln())
}

fn sig(numerator: i32, denominator: i32) -> TimeSignature {
    TimeSignature {
        numerator,
        denominator,
    }
}

pub(super) fn read_tempo_map(project: &Node, session: &mut ImportedSession, tally: &mut Tally) {
    let stated = project.number_of("TEMPO", 0, DEFAULT_BPM);
    let first_bpm = if stated > 0.0 { stated } else { DEFAULT_BPM };
    let first_sig = sig(
        project.integer_of("TEMPO", 1, 4),
        project.integer_of("TEMPO", 2, 4),
    )
    .normalised();
    session.tempo_points.push(TempoPoint {
        beat: 0.0,
        bpm: first_bpm,
        ramp: true,
    });
    session.meter_points.push(MeterPoint {
        bar: 0,
        sig: first_sig,
    });

    let Some(env) = project.child("TEMPOENVEX") else {
        return;
    };
    let (mut cur_time, mut cur_bpm, mut cur_beat) = (0.0, first_bpm, 0.0);
    let mut prev_shape = 0; // the shape of the segment walked INTO this point
    let mut cur_sig = first_sig;
    let (mut sig_bar, mut sig_beat) = (0, 0.0);
    for pt in env.all_children("PT") {
        let time = pt.number(0, 0.0);
        let flags = pt.integer(5, 0);
        let sets_tempo = flags & 2 == 0; // the bit is SET when "set tempo" is unticked
        let bpm = if sets_tempo && pt.number(1, 0.0) > 0.0 {
            pt.number(1, 0.0)
        } else {
            cur_bpm
        };
        let shape = pt.integer(2, 0);
        // A square point holds its tempo to the next point and then jumps; anything else ramps.
        let ramps = prev_shape != 1;
        cur_beat += beats_in_segment(time - cur_time, cur_bpm, bpm, ramps);
        if cur_beat > EPS || (bpm - cur_bpm).abs() > EPS {
            session.tempo_points.push(TempoPoint {
                beat: cur_beat,
                bpm,
                ramp: ramps,
            });
        }
        let sig_field = pt.integer(3, 0);
        if sig_field != 0 {
            let s = sig(sig_field & 0xffff, (sig_field >> 16) & 0xffff);
            let bar_len = cur_sig.bar_length_in_beats();
            let bars = if bar_len > 0.0 {
                (cur_beat - sig_beat) / bar_len
            } else {
                0.0
            };
            let bar = sig_bar + bars.round() as i32;
            if (bars - bars.round()).abs() > 1.0e-4 {
                tally.off_grid_meter_changes += 1;
            }
            session.meter_points.push(MeterPoint {
                bar,
                sig: s.normalised(),
            });
            cur_sig = s.normalised();
            sig_bar = bar;
            sig_beat = cur_beat;
        }
        cur_time = time;
        cur_bpm = bpm;
        prev_shape = shape;
    }
}

/// REAPER's metronome is per project, so a session carries the click it was written with. `VOL`
/// is a slider (0.5 is 0 dB, so the gain is twice it); `FREQ`'s first field is the DOWNBEAT.
pub(super) fn read_metronome(project: &Node, session: &mut ImportedSession, tally: &mut Tally) {
    let Some(metro) = project.child("METRONOME") else {
        return;
    };
    let m = &mut session.metronome;
    if let Some(vol) = metro.child("VOL") {
        const SLIDER_TO_GAIN: f64 = 2.0;
        if !vol.values.is_empty() {
            m.downbeat_level = Some((vol.number(0, 0.5) * SLIDER_TO_GAIN) as f32);
        }
        if vol.values.len() > 1 {
            m.beat_level = Some((vol.number(1, 0.5) * SLIDER_TO_GAIN) as f32);
        }
    }
    if let Some(freq) = metro.child("FREQ") {
        if !freq.values.is_empty() {
            m.downbeat_hz = Some(freq.number(0, 800.0));
        }
        if freq.values.len() > 1 {
            m.beat_hz = Some(freq.number(1, 1600.0));
        }
    }
    if let Some(len) = metro.child("BEATLEN")
        && len.integer(0, 0) > 0
    {
        m.tone_ms = Some(len.integer(0, 40));
    }
    // A click made of sound files is one we cannot reproduce.
    if let Some(samples) = metro.child("SAMPLES")
        && (!samples.text_or(0, "").is_empty() || !samples.text_or(1, "").is_empty())
    {
        tally.metronome_samples += 1;
    }
}

/// A region is two lines sharing an index, start then end; point markers have their own index
/// sequence. A region start with no end stays a point marker.
pub(super) fn read_markers(project: &Node, red_in_low_byte: bool, session: &mut ImportedSession) {
    let mut open_regions: Vec<(i32, Marker)> = Vec::new();
    for m in project.all_children("MARKER") {
        let index = m.integer(0, 0);
        let pos = m.number(1, 0.0);
        let flags = m.integer(3, 0);
        // Field 7 states the byte order ("B" or "R"); the project's platform is the fallback.
        let format_flag = m.text_or(6, "");
        let red_low = if format_flag.is_empty() {
            red_in_low_byte
        } else {
            format_flag.starts_with(['R', 'r'])
        };
        let marker = Marker {
            start: pos,
            length: 0.0,
            name: m.text_or(2, ""),
            colour: decode_colour(m.integer(4, 0), red_low),
        };
        if flags & 1 == 0 {
            session.markers.push(marker);
            continue;
        }
        match open_regions.iter().position(|(i, _)| *i == index) {
            None => open_regions.push((index, marker)),
            Some(at) => {
                let (_, mut region) = open_regions.remove(at);
                region.length = (pos - region.start).max(0.0);
                session.markers.push(region);
            }
        }
    }
    session
        .markers
        .extend(open_regions.into_iter().map(|(_, m)| m));
}
