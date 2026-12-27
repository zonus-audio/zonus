//! Project Settings (the C++ `ProjectSettingsComponent`), without its widgets: the settings that
//! live in the project file and travel with it, as opposed to Settings, which is this machine's.
//! Everything here is also settable where it is used (the mixer's menu, a comp's menu, Audio
//! Settings); this is the answer to "where do I set that?".
//!
//! Tabs: Audio (sample rate, record bit depth, pan law, stretch quality, follow-tempo clips,
//! rendered stretches), Comping (a new comp's crossfade, every boundary's shape), Timeline (the
//! grid's phase), Metronome (the accent patterns this song plays instead of the user's). Not here,
//! on purpose: the tempo and meter maps and the markers, which are drawn on the timeline.

use zonus_engine::pan_law::{NUM_PAN_LAWS, PanLaw};
use zonus_model::click_notes::{Pattern, PatternTable};
use zonus_model::project::Project;
use zonus_model::timeline::TimeSignature;

use crate::pattern_editor::PatternSource;

pub const TITLE: &str = "Project Settings";
pub const TABS: [&str; 4] = ["Audio", "Comping", "Timeline", "Metronome"];

/// The sample rates a project may be at.
pub const RATES: [f64; 6] = [44100.0, 48000.0, 88200.0, 96000.0, 176400.0, 192000.0];
pub const DEPTHS: [i32; 3] = [16, 24, 32];
/// A new comp's crossfade, as the comp's own menu offers it.
pub const COMP_LENGTHS: [f64; 5] = [0.0, 5.0, 10.0, 20.0, 50.0];
pub const COMP_CURVES: [&str; 5] = [
    "Linear",
    "Equal power",
    "S-curve",
    "Exponential",
    "Logarithmic",
];
pub const STRETCH: [&str; 3] = [
    "Re-render (lowest CPU)",
    "Real time, R2 (many clips)",
    "Real time, R3 (better, ~22)",
];
pub const DRAFT: [&str; 2] = [
    "Final quality always",
    "Draft while working, final on export",
];
pub const CACHE: [&str; 2] = [
    "Keep in the project (opens fast)",
    "Do not keep (smaller project)",
];

/// One row: its label, its choices and the one chosen, and the sentence under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChoiceRow {
    pub label: &'static str,
    pub choices: Vec<String>,
    pub chosen: usize,
    pub note: String,
}

/// Which setting a row edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    SampleRate,
    BitDepth,
    PanLaw,
    Stretch,
    Draft,
    Cache,
    CompLength,
    CompCurve,
}

impl Setting {
    pub const AUDIO: [Setting; 6] = [
        Setting::SampleRate,
        Setting::BitDepth,
        Setting::PanLaw,
        Setting::Draft,
        Setting::Stretch,
        Setting::Cache,
    ];
    pub const COMPING: [Setting; 2] = [Setting::CompLength, Setting::CompCurve];
}

const DASH: &str = "\u{2014}";

/// The row `s` shows for `p`.
pub fn row(p: &Project, s: Setting) -> ChoiceRow {
    let strings = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
    match s {
        Setting::SampleRate => ChoiceRow {
            label: "Sample rate",
            choices: RATES.iter().map(|r| format!("{} Hz", *r as i64)).collect(),
            chosen: RATES
                .iter()
                .position(|r| (*r - p.sample_rate()).abs() < 0.5)
                .unwrap_or(1),
            note: format!(
                "The rate this project is recorded and rendered at. Changing it here does not \
                 reconfigure the audio interface {DASH} set that in Audio Devices; they are two \
                 different things and only agreeing by habit."
            ),
        },
        Setting::BitDepth => ChoiceRow {
            label: "Record bit depth",
            choices: DEPTHS.iter().map(|b| format!("{b}-bit")).collect(),
            chosen: DEPTHS
                .iter()
                .position(|b| *b == p.record_bit_depth())
                .unwrap_or(1),
            note: "What new recordings are written as. Files already recorded keep the depth they \
                   were made at."
                .into(),
        },
        Setting::PanLaw => ChoiceRow {
            label: "Pan law",
            choices: (0..NUM_PAN_LAWS)
                .map(|i| PanLaw::from_i32(i).name().to_string())
                .collect(),
            chosen: p.pan_law().clamp(0, NUM_PAN_LAWS - 1) as usize,
            note: format!(
                "How a pan control maps to left and right {DASH} how loud a centred source is \
                 against a hard-panned one. Applies to track pan and to sends."
            ),
        },
        Setting::Draft => ChoiceRow {
            label: "Stretch quality",
            choices: strings(&DRAFT),
            chosen: usize::from(p.is_draft_stretch_while_editing()),
            note: format!(
                "Which of Rubber Band's two engines renders a stretched, transposed or warped \
                 clip. Final quality always means one render, so what you hear while working is \
                 bit-for-bit what a bounce gives you. Draft uses the cheaper engine {DASH} \
                 measured at 5.7x less work {DASH} and re-renders at final quality before an \
                 export, a bounce or a freeze, which makes those slower to start and means the \
                 monitor is no longer exactly the master."
            ),
        },
        Setting::Stretch => ChoiceRow {
            label: "Follow-tempo clips",
            choices: strings(&STRETCH),
            chosen: match (p.is_follow_tempo_realtime(), p.is_realtime_stretch_finer()) {
                (false, _) => 0,
                (true, false) => 1,
                (true, true) => 2,
            },
            note: format!(
                "How a clip set to follow the project tempo is stretched. Three steps of one trade, \
                 in order of what they cost.  RE-RENDER: nothing to play, because the audio is \
                 rendered up front by the good engine {DASH} but a tempo edit has to be rendered \
                 before it is heard.  REAL TIME, R2: heard the instant you drag, and its WORST \
                 block costs 2-4% of the buffer, so a couple of dozen clips can stream at once.  \
                 REAL TIME, R3: the same immediacy through the better engine, but its worst block \
                 costs about 18% of a small buffer {DASH} so about five clips, or sixteen at a \
                 512-frame buffer, and the re-prime after a locate doubles to 43 ms.  The worst \
                 block is what decides: an audio callback has no deadline on the average, and R3 \
                 does its heavy work on the blocks where a frame lands.  What you commit and what \
                 you export are rendered with R3 in all three cases; only playback differs.  \
                 Clips that are reversed or looped always re-render {DASH} neither can be \
                 streamed."
            ),
        },
        Setting::Cache => ChoiceRow {
            label: "Rendered stretches",
            choices: strings(&CACHE),
            chosen: usize::from(!p.is_caching_stretch_renders()),
            note: format!(
                "Whether a rendered stretch is kept in the project folder, so reopening reads it \
                 instead of rendering it again. Keeping them is what makes a project with \
                 follow-tempo clips open at once rather than after minutes of work {DASH} and it \
                 costs disk: about 118 MB for a five-minute stereo clip, which can be more than \
                 the audio the project started from. Turning it off deletes what is already there \
                 on the next save. What you hear and what you export are identical either way; \
                 only the waiting differs."
            ),
        },
        Setting::CompLength => {
            let cur = p.comp_xfade_ms();
            let nearest = (0..COMP_LENGTHS.len())
                .min_by(|a, b| {
                    (COMP_LENGTHS[*a] - cur)
                        .abs()
                        .total_cmp(&(COMP_LENGTHS[*b] - cur).abs())
                })
                .unwrap_or(0);
            ChoiceRow {
                label: "Crossfade for new comps",
                choices: COMP_LENGTHS
                    .iter()
                    .map(|ms| {
                        if *ms <= 0.0 {
                            "Off (hard cut)".to_string()
                        } else {
                            format!("{} ms", *ms as i64)
                        }
                    })
                    .collect(),
                chosen: nearest,
                note: "A comp boundary joins two takes recorded at different moments, so a hard \
                       cut there clicks. This is what a NEW comp is given; comps already made keep \
                       theirs, and each one is still settable from its own context menu."
                    .into(),
            }
        }
        Setting::CompCurve => ChoiceRow {
            label: "Crossfade shape",
            choices: strings(&COMP_CURVES),
            chosen: p.comp_xfade_curve().clamp(0, 4) as usize,
            note: "Applies to every comp boundary in the project at once. Equal power is the only \
                   one of the five that holds the level steady between two takes of the same \
                   part, which are very nearly uncorrelated."
                .into(),
        },
    }
}

/// Choice `i` of setting `s` stored in `p` (one undo step, as each setter makes it). The new rate
/// when the sample rate changed: the app keeps this machine's setting in step and leaves the
/// device alone, as C++ did -- Audio Settings is where the device is set.
pub fn choose(p: &mut Project, s: Setting, i: usize) -> Option<f64> {
    match s {
        Setting::SampleRate => {
            let r = *RATES.get(i)?;
            p.set_sample_rate(r);
            return Some(r);
        }
        Setting::BitDepth => p.set_record_bit_depth(*DEPTHS.get(i)?),
        Setting::PanLaw if (i as i32) < NUM_PAN_LAWS => p.set_pan_law(i as i32),
        Setting::Draft if i < DRAFT.len() => p.set_draft_stretch_while_editing(i == 1),
        Setting::Stretch if i < STRETCH.len() => {
            if i == 0 {
                // The engine preference is left alone, so coming back to real time returns to the
                // engine that was chosen rather than to R2.
                p.set_follow_tempo_realtime(false);
            } else {
                // Engine first, mode second: the reconcile then already knows which to build.
                p.set_realtime_stretch_finer(i == 2);
                p.set_follow_tempo_realtime(true);
            }
        }
        Setting::Cache if i < CACHE.len() => p.set_caching_stretch_renders(i == 0),
        Setting::CompLength => p.set_comp_xfade_ms(*COMP_LENGTHS.get(i)?),
        Setting::CompCurve if i < COMP_CURVES.len() => p.set_comp_xfade_curve(i as i32),
        _ => {}
    }
    None
}

/// The Timeline tab's read-out of the grid's phase.
pub fn grid_phase(p: &Project) -> String {
    let beats = p.grid_beat_offset();
    if beats.abs() < 1.0e-9 {
        "aligned to bar 1".into()
    } else {
        format!("{beats:.3} beats")
    }
}

pub const GRID_NOTE: &str = "How far the bar grid is shifted from time zero, in quarter-note \
                             beats. Set by \"Align Bars to Playhead\" on the timeline; this is \
                             where to undo it.";

pub const METRONOME_HEADING: &str = "Accent patterns for this project. A signature you leave \
                                     alone plays your own pattern (Settings > Metronome); Reset \
                                     gives it back to you.";

/// The project's patterns over the user's: a row shows the project's where it has one and the
/// user's where it does not; a click writes the project's, Reset hands the signature back.
pub struct ProjectPatterns<'a> {
    pub project: &'a Project,
    pub user: &'a PatternTable,
}

impl PatternSource for ProjectPatterns<'_> {
    fn pattern_for(&self, sig: TimeSignature) -> Pattern {
        let o = self.project.metronome_pattern_overrides();
        o.find(sig)
            .cloned()
            .unwrap_or_else(|| self.user.pattern_for(sig))
    }
    fn is_set(&self, sig: TimeSignature) -> bool {
        self.project
            .metronome_pattern_overrides()
            .find(sig)
            .is_some()
    }
    fn held(&self) -> Vec<TimeSignature> {
        self.project.metronome_pattern_overrides().signatures()
    }
    fn note(&self, sig: TimeSignature) -> String {
        if self.is_set(sig) {
            "this project".into()
        } else {
            "yours".into()
        }
    }
}

/// The signatures the project's meter map uses, for a pattern editor to list unasked.
pub fn project_signatures(p: &Project) -> Vec<TimeSignature> {
    p.meter_map().points().iter().map(|pt| pt.sig).collect()
}
