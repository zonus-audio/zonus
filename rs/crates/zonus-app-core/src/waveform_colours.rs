//! The range and hues of coloured waveforms, for the project, some tracks or some clips (the C++
//! `WaveformColoursEditor`), as data: what the editor
//! shows for a target and what each of its edits writes. View properties, kept with the project
//! and never an undo step.
//!
//! A clip follows its track's range and hues, a track the project's hues; the project follows
//! nothing. The range belongs to tracks and clips only.

use zonus_box::Uuid;
use zonus_model::project::{
    ColourHues, Project, clamped_colour_range, describe_colour_hues, describe_colour_range,
};

use crate::spectral_colours::Palette;

/// What the editor's views draw with: the range's axis and its least width, the presets.
pub use zonus_model::project::{
    COLOUR_RANGE_MAX_HZ, COLOUR_RANGE_MIN_HZ, COLOUR_RANGE_MIN_OCTAVES, ColourRange, HueBrightness,
    colour_hues_presets, colour_range_presets,
};

/// What the editor edits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColoursTarget {
    Project,
    Tracks(Vec<Uuid>),
    Clips(Vec<Uuid>),
}

impl ColoursTarget {
    /// The line over the editor saying what it edits.
    pub fn caption(&self) -> &'static str {
        match self {
            ColoursTarget::Project => "Project colours (a track or a clip may have its own)",
            ColoursTarget::Tracks(t) if t.len() > 1 => "Colours of the selected tracks",
            ColoursTarget::Tracks(_) => "Track colours",
            ColoursTarget::Clips(c) if c.len() > 1 => "Colours of the selected clips",
            ColoursTarget::Clips(_) => "Clip colours",
        }
    }

    fn first_clip(&self) -> Option<Uuid> {
        match self {
            ColoursTarget::Clips(c) => c.first().copied(),
            _ => None,
        }
    }

    /// The track whose range and hues it shows: the first track's, or the first clip's.
    fn track(&self, project: &Project) -> Uuid {
        match self {
            ColoursTarget::Tracks(t) => t.first().copied().unwrap_or_else(Uuid::nil),
            ColoursTarget::Clips(c) => c
                .first()
                .and_then(|c| project.track_of_clip(*c))
                .unwrap_or_else(Uuid::nil),
            ColoursTarget::Project => Uuid::nil(),
        }
    }
}

/// A choice list as the editor shows it: what to follow (or nothing to follow), the presets, and
/// the value itself when it is no preset.
#[derive(Clone, Debug, PartialEq)]
pub struct Choices {
    pub items: Vec<String>,
    pub selected: usize,
    /// Whether the first item, following, can be chosen.
    pub can_follow: bool,
}

/// What the editor shows for a target.
#[derive(Clone, Debug, PartialEq)]
pub struct ColoursView {
    pub caption: String,
    /// The range rows: for a track or a clip.
    pub range: Option<(Choices, ColourRange)>,
    pub hues: Choices,
    pub shown_hues: ColourHues,
    /// The project's own colours can be opened from here (a track's or a clip's editor).
    pub project_button: bool,
}

impl ColoursView {
    pub fn palette(&self) -> Palette {
        Palette::of(&self.shown_hues)
    }
}

/// An edit from the editor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColoursEdit {
    /// The range list's item: 0 follows the track (clips only), 1.. the presets.
    RangeChoice(usize),
    /// The range strip dragged.
    Range(ColourRange),
    /// The hues list's item: 0 follows, 1.. the presets (the brightness kept).
    HuesChoice(usize),
    /// The hue bar dragged: the low and high hues.
    Hues(f64, f64),
    /// The low and high hues traded.
    Swap,
    Brightness(HueBrightness),
}

fn shown_hues(project: &Project, target: &ColoursTarget) -> ColourHues {
    let track = target.track(project);
    match target {
        ColoursTarget::Tracks(_) => project.resolved_track_colour_hues(track),
        ColoursTarget::Clips(_) => target.first_clip().map_or_else(
            || project.view_colour_hues(),
            |c| project.resolved_colour_hues(c, track),
        ),
        ColoursTarget::Project => project.view_colour_hues(),
    }
}

fn track_range(project: &Project, track: Uuid) -> ColourRange {
    if track.is_nil() {
        ColourRange::default()
    } else {
        project.track_colour_range(track)
    }
}

/// What the editor shows for `target`.
pub fn view(project: &Project, target: &ColoursTarget) -> ColoursView {
    let track = target.track(project);
    let clip = target.first_clip();
    let hues = shown_hues(project, target);
    let range = match target {
        ColoursTarget::Project => None,
        _ => {
            let of_track = track_range(project, track);
            let own = match clip {
                Some(c) => project.clip_colour_range(c),
                None => Some(of_track),
            };
            let shown = own.unwrap_or(of_track);
            let presets = colour_range_presets();
            let follow = if clip.is_some() {
                format!("Track's ({})", describe_colour_range(of_track))
            } else {
                "Track's".to_string()
            };
            let choices = choices(
                follow,
                clip.is_some(),
                own.is_none(),
                presets.iter().map(|(n, _)| n.to_string()).collect(),
                presets.iter().position(|(_, r)| *r == shown),
                describe_colour_range(shown),
            );
            Some((choices, shown))
        }
    };
    // A clip follows its track's hues, a track the project's.
    let own = match target {
        ColoursTarget::Clips(_) => clip.and_then(|c| project.clip_colour_hues(c)),
        ColoursTarget::Tracks(_) => project.track_colour_hues(track),
        ColoursTarget::Project => Some(hues),
    };
    let (follow_name, followed) = match target {
        ColoursTarget::Clips(_) => ("Track's", project.resolved_track_colour_hues(track)),
        _ => ("Project's", project.view_colour_hues()),
    };
    let follow = if *target == ColoursTarget::Project {
        follow_name.to_string()
    } else {
        format!("{follow_name} ({})", describe_colour_hues(followed))
    };
    let presets = colour_hues_presets();
    let even = ColourHues {
        brightness: HueBrightness::Even,
        ..hues
    };
    let hue_choices = choices(
        follow,
        *target != ColoursTarget::Project,
        own.is_none(),
        presets.iter().map(|(n, _, _)| n.to_string()).collect(),
        presets
            .iter()
            .position(|(_, lo, hi)| *lo == hues.low_hue && *hi == hues.high_hue),
        describe_colour_hues(even),
    );
    ColoursView {
        caption: target.caption().to_string(),
        range,
        hues: hue_choices,
        shown_hues: hues,
        project_button: *target != ColoursTarget::Project,
    }
}

/// The follow item, the presets, and the value when it is none of them.
fn choices(
    follow: String,
    can_follow: bool,
    following: bool,
    presets: Vec<String>,
    preset: Option<usize>,
    value: String,
) -> Choices {
    let mut items = vec![follow];
    let n = presets.len();
    items.extend(presets);
    let selected = if following {
        0
    } else if let Some(p) = preset {
        1 + p
    } else {
        items.push(value);
        1 + n
    };
    Choices {
        items,
        selected,
        can_follow,
    }
}

/// An edit written to `target`. False when it wrote nothing (a choice that is no change, following
/// where nothing can be followed).
pub fn apply(project: &mut Project, target: &ColoursTarget, edit: ColoursEdit) -> bool {
    match edit {
        ColoursEdit::RangeChoice(0) => write_range(project, target, None),
        ColoursEdit::RangeChoice(i) => match colour_range_presets().get(i - 1) {
            Some((_, r)) => write_range(project, target, Some(*r)),
            None => false,
        },
        ColoursEdit::Range(r) => write_range(project, target, Some(clamped_colour_range(r))),
        ColoursEdit::HuesChoice(0) => write_hues(project, target, None),
        ColoursEdit::HuesChoice(i) => match colour_hues_presets().get(i - 1) {
            Some((_, lo, hi)) => {
                let h = ColourHues {
                    low_hue: *lo,
                    high_hue: *hi,
                    ..shown_hues(project, target)
                };
                write_hues(project, target, Some(h))
            }
            None => false,
        },
        ColoursEdit::Hues(lo, hi) => {
            let h = ColourHues {
                low_hue: lo,
                high_hue: hi,
                ..shown_hues(project, target)
            };
            write_hues(project, target, Some(h))
        }
        ColoursEdit::Swap => {
            let h = shown_hues(project, target);
            let swapped = ColourHues {
                low_hue: h.high_hue,
                high_hue: h.low_hue,
                ..h
            };
            write_hues(project, target, Some(swapped))
        }
        ColoursEdit::Brightness(b) => {
            let h = ColourHues {
                brightness: b,
                ..shown_hues(project, target)
            };
            write_hues(project, target, Some(h))
        }
    }
}

fn write_range(project: &mut Project, target: &ColoursTarget, r: Option<ColourRange>) -> bool {
    match (target, r) {
        (ColoursTarget::Clips(c), r) => project.set_clip_colour_range(c, r),
        (ColoursTarget::Tracks(t), Some(r)) => project.set_track_colour_range(t, r),
        _ => return false,
    }
    true
}

fn write_hues(project: &mut Project, target: &ColoursTarget, h: Option<ColourHues>) -> bool {
    match (target, h) {
        (ColoursTarget::Project, Some(h)) => project.set_view_colour_hues(h),
        (ColoursTarget::Tracks(t), h) => project.set_track_colour_hues(t, h),
        (ColoursTarget::Clips(c), h) => project.set_clip_colour_hues(c, h),
        _ => return false,
    }
    true
}
