//! Analyze > Detect Tempo from Clip, Detect Bars, Detect Beat Grid and Align Bars to Playhead (the
//! C++ `ArrangementView::detectTempoFromClip`, `detectBarsFromClip`, `detectBeatGridFromClip`,
//! `alignBarsToPlayhead`): what the analysis of the one selected clip needs, gathered on the
//! message thread ([`request`]); the analysis itself, run on a worker thread over lane F's
//! `zonus_media::tempo` ([`run`]); and the result written into the project as one undo step, with
//! C++'s words for what was found ([`apply`]).
//!
//! As C++: Detect Tempo writes the tempo map from the clip on (the bar length too when it differs)
//! and the clip's own tempo; Detect Bars keeps the project's meter, writes a per-bar tempo map from
//! the first downbeat and re-anchors the grid; Detect Beat Grid writes a tempo point per beat near
//! the project's tempo, for a clip played freely. Align Bars needs no analysis: it slides the grid
//! so the nearest bar line is at the playhead. Not as C++: a streamed clip is analysed from its
//! source file (C++ gave up on audio not held in RAM), and both writes are one undo step.

use std::path::PathBuf;

use zonus_box::Uuid;
use zonus_media::source::AudioSourcePtr;
use zonus_media::tempo::{
    AnalysisInput, BarGrid, ClipTempoMap, TempoPoint as DetectedPoint, analyze_clip_bars,
    analyze_clip_beat_grid, analyze_clip_tempo_map,
};
use zonus_model::project::Project;
use zonus_model::timeline::{MeterPoint, TempoPoint, TimeSignature};

use crate::commands as cmd;
use crate::menu_rows::{MenuRow, item_if};

/// Which analysis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detection {
    Tempo,
    Bars,
    BeatGrid,
}

impl Detection {
    /// The title its notices carry, and what the status line says while it runs.
    pub fn title(self) -> &'static str {
        match self {
            Detection::Tempo => "Detect Tempo",
            Detection::Bars => "Detect Bars",
            Detection::BeatGrid => "Detect Beat Grid",
        }
    }
    pub fn running(self) -> &'static str {
        match self {
            Detection::Tempo => "Detecting tempo\u{2026}",
            Detection::Bars => "Detecting bars\u{2026}",
            Detection::BeatGrid => "Detecting beat grid\u{2026}",
        }
    }
}

/// A message for the person: its title and text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub title: &'static str,
    pub text: String,
}

/// The clip as the analysis sees it, taken from its runtime clip on the message thread.
#[derive(Clone)]
pub struct ClipAudio {
    pub source: AudioSourcePtr,
    /// The window's first source sample and its start on the timeline, in engine samples.
    pub source_offset: i64,
    pub start_sample: i64,
    pub length_samples: i64,
    /// The source file's own rate; 0 unknown.
    pub source_rate: f64,
}

/// Everything the worker needs: owned, so a copy can leave the message thread.
#[derive(Clone)]
pub struct Request {
    pub kind: Detection,
    pub clip: Uuid,
    audio: ClipAudio,
    window_len: usize,
    engine_rate: f64,
    source_file: Option<PathBuf>,
    clip_start_seconds: f64,
    clip_start_beat: f64,
    hint_bpm: f64,
    meter: usize,
}

/// What an analysis found.
pub enum Found {
    Tempo(ClipTempoMap),
    Bars(BarGrid),
    BeatGrid(Vec<DetectedPoint>),
}

/// At most this much of a clip is analysed (a whole song: multi-tempo sections).
const MAX_SECONDS: f64 = 600.0;

/// What `kind` needs of clip `clip`, or why it cannot run (too short).
pub fn request(
    project: &Project,
    kind: Detection,
    clip: Uuid,
    audio: ClipAudio,
    engine_rate: f64,
) -> Result<Request, Notice> {
    let sr = if engine_rate > 0.0 {
        engine_rate
    } else {
        44_100.0
    };
    let start = audio.source_offset;
    let len = audio
        .length_samples
        .min(audio.source.len() as i64 - start)
        .min((MAX_SECONDS * sr) as i64);
    if start < 0 || len < 2048 {
        let text = match kind {
            Detection::Tempo => "The clip is too short to estimate a tempo.",
            Detection::Bars | Detection::BeatGrid => "The clip is too short.",
        };
        return Err(Notice {
            title: kind.title(),
            text: text.into(),
        });
    }
    let clip_start_seconds = audio.start_sample as f64 / sr;
    let clip_start_beat = match kind {
        Detection::Tempo | Detection::BeatGrid => {
            project.clip_analysis_start_beat(clip_start_seconds)
        }
        Detection::Bars => project.bar_analysis_start_beat(clip_start_seconds),
    };
    let file = project.clip_source_file(clip);
    Ok(Request {
        kind,
        clip,
        audio,
        window_len: len as usize,
        engine_rate: sr,
        source_file: (!file.is_empty()).then(|| PathBuf::from(file)),
        clip_start_seconds,
        clip_start_beat,
        hint_bpm: project.clip_analysis_hint_bpm(clip_start_seconds),
        // The user's declared meter: auto 3-against-4 is unreliable.
        meter: project.meter_map().meter_at(0.0).numerator.max(2) as usize,
    })
}

/// The analysis, on a worker thread; `progress` gets 0..1.
pub fn run(req: &Request, progress: &mut dyn FnMut(f64)) -> Found {
    let ram: &[Vec<f32>] = req.audio.source.ram().unwrap_or(&[]);
    let input = AnalysisInput::Clip {
        engine_audio: ram,
        window_start: req.audio.source_offset as usize,
        window_len: req.window_len,
        engine_rate: req.engine_rate,
        source_rate: req.audio.source_rate,
        source_file: req.source_file.as_deref(),
    };
    match req.kind {
        Detection::Tempo => Found::Tempo(analyze_clip_tempo_map(
            &input,
            req.clip_start_beat,
            progress,
        )),
        Detection::Bars => Found::Bars(analyze_clip_bars(
            &input,
            req.clip_start_beat,
            req.hint_bpm,
            req.meter,
            None,
            progress,
        )),
        Detection::BeatGrid => Found::BeatGrid(analyze_clip_beat_grid(
            &input,
            req.clip_start_beat,
            req.hint_bpm,
            progress,
        )),
    }
}

fn points(found: &[DetectedPoint]) -> Vec<TempoPoint> {
    found
        .iter()
        .map(|p| TempoPoint {
            beat: p.beat,
            bpm: p.bpm,
            ramp: p.ramp,
        })
        .collect()
}

/// `found` written into the project as one undo step (nothing when nothing was found), and what
/// to tell the person, in C++'s words.
pub fn apply(project: &mut Project, req: &Request, found: Found) -> Notice {
    let title = req.kind.title();
    let notice = |text: String| Notice { title, text };
    let hint = format!("{:.0}", req.hint_bpm);
    match found {
        Found::Tempo(map) => {
            let Some(&first) = map.sections.first().filter(|_| !map.points.is_empty()) else {
                return notice("Couldn't find a clear tempo in this clip.".into());
            };
            project.graph_mut().begin_transaction();
            // The bar length only when it changes, so a plain 4/4 adds nothing.
            if project.meter_map().meter_at(0.0).numerator != map.meter_numerator {
                project.set_meter_points(vec![MeterPoint {
                    bar: 0,
                    sig: TimeSignature {
                        numerator: map.meter_numerator,
                        denominator: 4,
                    },
                }]);
            }
            project.set_tempo_points_from_grid_beats(points(&map.points), req.clip_start_seconds);
            // The clip's own tempo: what the analysis measured of THIS audio, the first section's
            // (the one a stretch ratio is measured against).
            project.set_clip_native_tempo(req.clip, first);
            project.graph_mut().commit_transaction();
            notice(if map.sections.len() == 1 {
                format!("Detected a steady {first:.1} BPM.")
            } else {
                let each: Vec<String> = map.sections.iter().map(|b| format!("{b:.1}")).collect();
                format!(
                    "Detected {} tempo sections: {} BPM.",
                    map.sections.len(),
                    each.join(", ")
                )
            })
        }
        Found::Bars(grid) => {
            if grid.points.len() < 2 || grid.downbeats.len() < 2 {
                return notice(format!(
                    "Couldn't detect bars near {hint} BPM. Set the project tempo close to the feel and try again."
                ));
            }
            let bars = grid.downbeats.len();
            project.graph_mut().begin_transaction();
            // The meter is already the project's; the first point is the first downbeat.
            project.set_tempo_points_from_clip(
                points(&grid.points),
                req.clip_start_seconds + grid.downbeats[0],
            );
            if project.grid_beat_offset() != 0.0 {
                // A fresh detection re-anchors the grid at time 0.
                project.set_grid_beat_offset(0.0);
            }
            project.graph_mut().commit_transaction();
            notice(format!(
                "Detected {bars} bars in {}/4 near {hint} BPM \u{2014} the bar grid follows the performance. Use \"Align Bars to Playhead\" to slide a bar line onto the playhead.",
                req.meter
            ))
        }
        Found::BeatGrid(found) => {
            if found.len() < 4 {
                return notice(format!(
                    "Couldn't track a clear beat near {hint} BPM. Set the project tempo close to the feel and try again."
                ));
            }
            let beats = found.len();
            project.set_tempo_points_from_grid_beats(points(&found), req.clip_start_seconds);
            notice(format!(
                "Tracked {beats} beats near {hint} BPM \u{2014} the grid follows the performance. Set the bar length (meter) manually."
            ))
        }
    }
}

/// Align Bars to Playhead: the whole grid slid, as one undo step, so the bar line nearest
/// `playhead` seconds lands on it; bar numbers and the tempo stay as they are.
pub fn align_bars(project: &mut Project, playhead: f64) {
    let (tempo, meter) = (project.tempo_map(), project.meter_map());
    let at = tempo.time_to_beat(playhead);
    let bar = meter.bar_for_beat(at);
    let (this_bar, next_bar) = (meter.bar_start_beat(bar), meter.bar_start_beat(bar + 1));
    let nearest = if at - this_bar <= next_bar - at {
        this_bar
    } else {
        next_bar
    };
    let shift = nearest - at;
    if shift.abs() > 1.0e-12 {
        project.set_grid_beat_offset(tempo.beat_offset() + shift);
    }
}

/// An audio clip's menu's analyses, after Normalize (C++ `ArrangementViewClipMenu`): each runs on
/// the clip right-clicked, which the press made the selection -- so with several clips selected
/// the three that read one clip are not offered.
pub fn clip_menu_rows(multi: bool) -> Vec<MenuRow> {
    let one = !multi;
    vec![
        item_if(cmd::DETECT_TEMPO.0, "Detect Tempo from Clip", one),
        item_if(cmd::DETECT_BARS.0, "Detect Bars (auto downbeats)", one),
        item_if(cmd::ALIGN_BARS.0, "Align Bars to Playhead", true),
        item_if(
            cmd::DETECT_BEAT_GRID.0,
            "Detect Beat Grid (follow tempo)",
            one,
        ),
    ]
}
