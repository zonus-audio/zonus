//! File > Export Audio (C++ `MainComponent::exportAudioFile`, `ExportAudioDialog`, `runExport`):
//! what the dialog asks -- the range, the tail rendered past the end so
//! a reverb is not cut off mid-air, and the bit depth -- and what that means in samples. The render
//! is the engine's (`offline_renderer`), with output widths set by the selected render targets.

use std::path::{Path, PathBuf};

use zonus_model::boxtime;
use zonus_model::project::Project;
use zonus_model::tempo_map::ticks_to_beats;

use crate::ui_settings::UiSettings;
use crate::view_state::ViewState;

/// The bit depths offered: 16, 24 and 32-bit float.
pub const BIT_DEPTHS: [i32; 3] = [16, 24, 32];
/// The longest tail the dialog sets.
pub const MAX_TAIL_SECONDS: f64 = 30.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportRange {
    #[default]
    Whole,
    Loop,
    Selection(i64, i64),
    Region(i64, i64),
    Explicit(i64, i64),
}

/// What the dialog collects (C++ `ExportAudioDialog::Choice`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExportChoice {
    pub range: ExportRange,
    pub tail_seconds: f64,
    pub bit_depth: i32,
}

impl Default for ExportChoice {
    fn default() -> Self {
        Self {
            range: ExportRange::Whole,
            tail_seconds: 2.0,
            bit_depth: 24,
        }
    }
}

impl ExportChoice {
    /// The last choice, kept in the settings; brought back to what the dialog offers.
    pub fn from_settings(s: &UiSettings) -> Self {
        Self {
            range: if s.export_range == 1 {
                ExportRange::Loop
            } else {
                ExportRange::Whole
            },
            tail_seconds: s.export_tail_seconds.clamp(0.0, MAX_TAIL_SECONDS),
            bit_depth: if BIT_DEPTHS.contains(&s.export_bit_depth) {
                s.export_bit_depth
            } else {
                24
            },
        }
    }

    pub fn store(&self, s: &mut UiSettings) {
        match self.range {
            ExportRange::Whole => s.export_range = 0,
            ExportRange::Loop => s.export_range = 1,
            _ => {}
        }
        s.export_tail_seconds = self.tail_seconds;
        s.export_bit_depth = self.bit_depth;
    }
}

/// What the dialog shows: each range described, and the choice it opens on.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportScene {
    pub whole_hint: String,
    pub whole_available: bool,
    pub loop_hint: String,
    pub loop_available: bool,
    pub choice: ExportChoice,
    pub selection: Option<ExportRangeOption>,
    pub regions: Vec<ExportRangeOption>,
    pub has_stems: bool,
    pub has_selected_tracks: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportRangeOption {
    pub label: String,
    pub range: ExportRange,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportOutput {
    #[default]
    Master,
    Stems,
    SelectedTracks,
}

/// "4.0 s from 2.0 s", or "4.0 s" from the start.
fn span(from: f64, to: f64) -> String {
    let len = format!("{:.1} s", to - from);
    if from > 0.0 {
        format!("{len} from {from:.1} s")
    } else {
        len
    }
}

impl ExportScene {
    /// The content ending at `content_end` seconds and the loop region, if one is set.
    pub fn new(content_end: f64, loop_region: Option<(f64, f64)>, initial: ExportChoice) -> Self {
        let looped = loop_region.filter(|(f, t)| t > f);
        let mut choice = initial;
        if looped.is_none() && choice.range == ExportRange::Loop {
            choice.range = ExportRange::Whole;
        }
        Self {
            whole_hint: span(0.0, content_end),
            whole_available: content_end > 0.0,
            loop_hint: looped
                .map_or_else(|| "No loop region is set".to_string(), |(f, t)| span(f, t)),
            loop_available: looped.is_some(),
            choice,
            selection: None,
            regions: Vec::new(),
            has_stems: false,
            has_selected_tracks: false,
        }
    }

    pub fn with_project(mut self, project: &Project, view: &ViewState) -> Self {
        let time = project.time_conv();
        let hint = |from, to| span(time.to_seconds(from), time.to_seconds(to));
        self.selection = selection_bounds(project, view).map(|(from, to)| ExportRangeOption {
            label: hint(from, to),
            range: ExportRange::Selection(from, to),
        });
        self.regions = project
            .markers()
            .markers()
            .iter()
            .filter_map(|m| {
                let end = m.start.checked_add(m.length)?;
                (m.length > 0).then(|| ExportRangeOption {
                    label: format!("{} · {}", m.name, hint(m.start, end)),
                    range: ExportRange::Region(m.start, end),
                })
            })
            .collect();
        let tracks = project.tracks();
        self.has_stems = !stem_tracks(project).is_empty();
        self.has_selected_tracks = tracks
            .iter()
            .any(|&id| is_audio_track(project, id) && view.is_track_selected(id));
        if !self.whole_available && self.choice.range == ExportRange::Whole {
            self.choice.range = if self.loop_available {
                ExportRange::Loop
            } else {
                self.selection
                    .as_ref()
                    .or_else(|| self.regions.first())
                    .map_or(ExportRange::Whole, |option| option.range)
            };
        }
        self
    }
}

pub fn is_audio_track(project: &Project, id: zonus_box::Uuid) -> bool {
    project.track_box(id).is_some_and(|track| {
        let caps = zonus_model::project::TrackCaps::of(track);
        !caps.is_master() && !caps.is_vca()
    })
}

pub fn stem_tracks(project: &Project) -> Vec<zonus_box::Uuid> {
    let tracks = project.tracks();
    tracks
        .iter()
        .copied()
        .filter(|&id| is_audio_track(project, id) && !tracks.contains(&project.parent_of(id)))
        .collect()
}

/// The bounding range of the selected arrangement clips and comps, including musical MIDI clips.
fn selection_bounds(project: &Project, view: &ViewState) -> Option<(i64, i64)> {
    let time = project.time_conv();
    let map = project.tempo_map();
    let audio_or_comp = |id, is_comp| {
        let b = project.graph().get_box(id)?;
        let from = boxtime::start(b, &time);
        let length = if is_comp {
            boxtime::loop_length(b, &time)
        } else {
            boxtime::length(b, &time)
        };
        Some((from, from.checked_add(length)?))
    };
    view.selected_clips()
        .iter()
        .filter_map(|&id| {
            if let Some(clip) = project.midi_clip(id) {
                let sample = |tick| time.to_samples(map.beat_to_time(ticks_to_beats(tick)));
                Some((
                    sample(clip.timeline_start_tick),
                    sample(
                        clip.timeline_start_tick
                            .checked_add(clip.window_length_ticks)?,
                    ),
                ))
            } else {
                audio_or_comp(id, false)
            }
        })
        .chain(
            view.selected_comps()
                .iter()
                .filter_map(|&id| audio_or_comp(id, true)),
        )
        .filter(|&(from, to)| from >= 0 && to > from)
        .reduce(|(from, to), (next_from, next_to)| (from.min(next_from), to.max(next_to)))
}

/// Why there is nothing to export, as a title and a text; None when there is something.
pub fn nothing_to_export(rate: f64, content_end: f64) -> Option<(&'static str, &'static str)> {
    if rate <= 0.0 {
        return Some((
            "Nothing to export",
            "Zonus has not started its audio engine yet.",
        ));
    }
    if content_end <= 0.0 {
        return Some(("Nothing to export", "This project has no audio in it yet."));
    }
    None
}

/// The render asked for, in samples: from, to (exclusive) and the tail. The content end is the
/// render's own (the engine's `content_end`), the loop the transport's.
pub fn plan(
    choice: &ExportChoice,
    content_end: i64,
    loop_region: Option<(i64, i64)>,
    rate: f64,
) -> (i64, i64, i64) {
    let tail = (choice.tail_seconds * rate) as i64;
    match (choice.range, loop_region.filter(|(f, t)| t > f)) {
        (ExportRange::Loop, Some((f, t))) => (f, t, tail),
        (
            ExportRange::Selection(f, t) | ExportRange::Region(f, t) | ExportRange::Explicit(f, t),
            _,
        ) => (f, t, tail),
        _ => (0, content_end, tail),
    }
}

/// The chosen file as a WAV: any other extension becomes ".wav".
pub fn wav_path(path: &Path) -> PathBuf {
    let is_wav = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("wav"));
    if is_wav {
        path.to_path_buf()
    } else {
        path.with_extension("wav")
    }
}

/// The report once it is written: "mix.wav is in /a/b".
pub fn finished_text(path: &Path) -> String {
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let dir = path
        .parent()
        .map_or_else(String::new, |d| d.display().to_string());
    format!("{name} is in {dir}")
}
