//! The Inspector (C++ `InspectorPanel`): the properties of what is selected -- one track, one
//! clip, one comp's result or one take -- and the edits made to them, each one undo step through
//! the project's setters. Anything else selected (several, or nothing) shows a summary line.
//!
//! Which rows a selection shows follows C++: a name everywhere; gain and colour on a track, a clip
//! and a comp; mute and polarity on a track, a clip and a take; pan, stereo width, channels and
//! solo on a track; reverse on a clip; the fades on a clip, a comp and a take; the active comp on
//! a comp; the rating on a take.

use zonus_box::Uuid;
use zonus_model::boxtime;
use zonus_model::clip_channel_modes::{
    ChannelModeChoice, channel_mode_choices, index_of_channel_mode,
};
use zonus_model::project::{Project, WaveformDisplay};
use zonus_model::schema::key;

use crate::view_state::ViewState;

/// What the Inspector is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Inspected {
    #[default]
    None,
    Track(Uuid),
    Clip(Uuid),
    Comp(Uuid),
    Take(Uuid),
}

/// What a selection is, as C++ `resolveSelection` decides: a take first, then one comp, then one
/// clip, then one track with no clip or comp chosen.
pub fn inspected(view: &ViewState, project: &Project) -> Inspected {
    let exists = |id: Uuid| project.graph().get_box(id).is_some();
    // A take that plays (C++ `boundTake`: a runtime clip); one whose file is missing falls through.
    if let Some(take) = view.selected_take()
        && exists(take)
        && project.plays_media(take)
    {
        return Inspected::Take(take);
    }
    let comps = view.selected_comps();
    if comps.len() == 1 && exists(comps[0]) {
        return Inspected::Comp(comps[0]);
    }
    let clips = view.selected_clips();
    if clips.len() == 1 && exists(clips[0]) {
        return Inspected::Clip(clips[0]);
    }
    let tracks = view.selected_tracks();
    if clips.is_empty() && comps.is_empty() && tracks.len() == 1 && exists(tracks[0]) {
        return Inspected::Track(tracks[0]);
    }
    Inspected::None
}

/// A fade's length in milliseconds and its curve.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fade {
    pub ms: f64,
    pub curve: i32,
}

/// What the Inspector shows; a row is there when its field is Some.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InspectorScene {
    pub inspected: Inspected,
    /// What a selection the Inspector does not edit says.
    pub summary: Option<String>,
    pub name: Option<String>,
    /// ARGB.
    pub colour: Option<u32>,
    /// Linear gain.
    pub gain: Option<f32>,
    pub muted: Option<bool>,
    pub phase: Option<bool>,
    /// -1..1.
    pub pan: Option<f32>,
    /// 0 (mono) to 2 (200 %).
    pub width: Option<f32>,
    /// The track's channel count (hidden on a VCA, which carries none).
    pub channels: Option<i32>,
    /// A track's solo-safe: solo never mutes it.
    pub solo_safe: Option<bool>,
    /// Pan and width shape channels 1/2 only: on a track wider than two their captions say so.
    pub pair_note: bool,
    /// A frozen track was rendered at the width it has: the picker is not live (C++
    /// `isTrackEditLocked`).
    pub channels_locked: bool,
    pub soloed: Option<bool>,
    pub reversed: Option<bool>,
    pub fade_in: Option<Fade>,
    pub fade_out: Option<Fade>,
    /// The comp's choices ("A", "B", ...) and the active one.
    pub comps: Option<(Vec<String>, usize)>,
    pub rating: Option<i32>,
    /// A track's input and output buttons' labels (their menus are the routing panel's).
    pub routing: Option<(String, String)>,
    /// A clip's or take's channels, for a source of two or more: the choices and the one it is
    /// (None: a channel the file does not have).
    pub channel_mode: Option<(Vec<String>, Option<usize>)>,
    /// A clip's waveform: 0 the project's, then plain, coloured, spectrogram.
    pub waveform: Option<usize>,
    /// The waveform row's choices, the first saying what the project's default is.
    pub waveforms: Vec<String>,
    /// The Waveform colours... button: a clip, or a track that holds clips (C++
    /// `refreshWaveformControls`).
    pub colours_editor: bool,
}

/// A track's widths to choose from (C++ `trackWidthChoices`): the usual ones up to the most a
/// track carries, and the track's own when it is none of them, in order.
pub fn track_width_choices(current: i32) -> Vec<i32> {
    use zonus_model::timeline::{MAX_TRACK_CHANNELS, MIN_TRACK_CHANNELS};
    let mut widths = vec![2, 4, 6, 8, 12, 16, 24, 32, 48, 64];
    if (MIN_TRACK_CHANNELS..=MAX_TRACK_CHANNELS).contains(&current) && !widths.contains(&current) {
        let at = widths.partition_point(|w| *w < current);
        widths.insert(at, current);
    }
    widths
}

/// How the picker names a width: "2 (stereo)", else the number.
pub fn track_width_label(w: i32) -> String {
    if w == 2 {
        "2 (stereo)".into()
    } else {
        w.to_string()
    }
}

/// The waveform row's choices after the first (the project's, named by `waveform_choices`).
pub const WAVEFORMS: [&str; 4] = ["Project Default", "Plain", "Coloured", "Spectrogram"];

/// The waveform row's choices: following the project says WHAT it follows, so the choice is never
/// a mystery (C++ "Project Default (Coloured by Frequency)").
pub fn waveform_choices(project: &Project) -> Vec<String> {
    let default = match project.view_waveform_display() {
        WaveformDisplay::Plain => "Plain",
        WaveformDisplay::Coloured => "Coloured by Frequency",
        WaveformDisplay::Spectrogram => "Spectrogram",
    };
    let mut out = vec![format!("Project Default ({default})")];
    out.extend(WAVEFORMS[1..].iter().map(|s| s.to_string()));
    out
}

/// An edit made in the Inspector.
#[derive(Clone, Debug, PartialEq)]
pub enum InspectorEdit {
    Name(String),
    Colour(u32),
    Gain(f32),
    Muted(bool),
    Phase(bool),
    Pan(f32),
    Width(f32),
    Channels(i32),
    /// "Other...": a typed width asked for (the app's prompt, then `Channels`).
    ChannelsOther,
    Soloed(bool),
    /// Kept out of solo's mute of the others (C++ solo-safe, a right click on Solo).
    SoloSafe(bool),
    Reversed(bool),
    FadeIn(Fade),
    FadeOut(Fade),
    Comp(usize),
    Rating(i32),
    /// The channel mode choice, by its place in the row's list.
    ChannelMode(usize),
    /// The waveform choice (`WAVEFORMS`).
    Waveform(usize),
}

/// The channels of the file a clip plays, as the media reported them; 0 when unknown.
fn source_channels(project: &Project, clip: Uuid) -> i32 {
    let file = project.clip_source_file(clip);
    project
        .media_pool()
        .into_iter()
        .find(|r| r.source_file == file)
        .map_or(0, |r| r.channels)
}

fn channel_choices(project: &Project, clip: Uuid) -> Vec<ChannelModeChoice> {
    channel_mode_choices(source_channels(project, clip))
}

fn channel_row(project: &Project, clip: Uuid) -> Option<(Vec<String>, Option<usize>)> {
    let choices = channel_choices(project, clip);
    if choices.is_empty() {
        return None;
    }
    let mode = number(project, clip, key::CHANNEL_MODE, 0.0) as i32;
    let first = number(project, clip, key::CHANNEL_INDEX, 0.0) as i32;
    let at = index_of_channel_mode(&choices, mode, first);
    let mut labels: Vec<String> = choices.into_iter().map(|c| c.label).collect();
    // A channel the file does not have is named, not shown as the first choice (C++
    // "Channel 3 (not in this file)"); choosing it changes nothing.
    let at = at.or_else(|| {
        labels.push(format!("Channel {} (not in this file)", first + 1));
        Some(labels.len() - 1)
    });
    Some((labels, at))
}

fn waveform_index(project: &Project, clip: Uuid) -> usize {
    match project.clip_waveform_display(clip) {
        None => 0,
        Some(WaveformDisplay::Plain) => 1,
        Some(WaveformDisplay::Coloured) => 2,
        Some(WaveformDisplay::Spectrogram) => 3,
    }
}

fn flag(project: &Project, id: Uuid, k: &str) -> bool {
    project
        .graph()
        .get_box(id)
        .is_some_and(|b| b.get(k).to_bool())
}

fn text(project: &Project, id: Uuid, k: &str) -> String {
    project
        .graph()
        .get_box(id)
        .map(|b| b.get(k).to_text())
        .unwrap_or_default()
}

fn number(project: &Project, id: Uuid, k: &str, otherwise: f64) -> f64 {
    project
        .graph()
        .get_box(id)
        .map(|b| b.get(k))
        .filter(|v| !v.is_void())
        .map_or(otherwise, |v| v.to_double())
}

fn colour(project: &Project, id: Uuid) -> u32 {
    number(project, id, key::COLOUR, 0.0) as i64 as u32
}

/// A clip's or a comp's own colour, else its track's (C++ `effectiveColour`: one with none
/// inherits the track's, as the arrangement draws it).
fn colour_or_track(project: &Project, id: Uuid, track: Option<Uuid>) -> u32 {
    // Alpha 0 means "the track's" (C++ `hasColour`).
    let own = colour(project, id) >> 24 != 0;
    match (own, track) {
        (false, Some(t)) => colour(project, t),
        _ => colour(project, id),
    }
}

/// The rate a fade's length is measured in: the engine's, the one the setters convert at, not the
/// project's declared one (C++ `fadeSampleRate`: on a 44.1 kHz session with the device at 48 kHz,
/// 10 ms typed came out 9.2 ms).
fn fade_rate(project: &Project) -> f64 {
    project.time_conv().rate().max(1.0)
}

/// A clip's or a take's fades, in milliseconds.
fn fades(project: &Project, id: Uuid) -> (Fade, Fade) {
    let tc = project.time_conv();
    let rate = fade_rate(project);
    let Some(b) = project.graph().get_box(id) else {
        return Default::default();
    };
    let ms = |samples: i64| samples as f64 * 1000.0 / rate;
    (
        Fade {
            ms: ms(boxtime::fade_in(b, &tc)),
            curve: number(project, id, key::FADE_IN_CURVE, 0.0) as i32,
        },
        Fade {
            ms: ms(boxtime::fade_out(b, &tc)),
            curve: number(project, id, key::FADE_OUT_CURVE, 0.0) as i32,
        },
    )
}

fn samples(project: &Project, ms: f64) -> i64 {
    (ms.max(0.0) * fade_rate(project) / 1000.0).round() as i64
}

/// The comp's comps by letter and the active one.
fn comp_choices(project: &Project, group: Uuid) -> (Vec<String>, usize) {
    let n = project
        .graph()
        .get_box(group)
        .and_then(|b| b.get(key::COMPS).as_array().map(|a| a.len()))
        .unwrap_or(0)
        .max(1);
    // A comp's own name where it has one, else its letter (C++ `compLabelAt`).
    let labels = (0..n)
        .map(|i| {
            let name = project.comp_name(group, i as i32);
            match (name.is_empty(), i < 26) {
                (false, _) => name,
                (true, true) => char::from(b'A' + i as u8).to_string(),
                (true, false) => (i + 1).to_string(),
            }
        })
        .collect();
    (labels, project.active_comp(group).max(0) as usize)
}

/// Where a take is: its comp group and its lane (its stored lane, else its place in the group).
pub fn take_place(project: &Project, take: Uuid) -> Option<(Uuid, i32)> {
    project.tracks().into_iter().find_map(|t| {
        project.comp_group_ids(t).into_iter().find_map(|g| {
            let lane = project
                .playing_takes(g)
                .into_iter()
                .find(|(x, _)| *x == take)?
                .1;
            Some((g, lane))
        })
    })
}

/// What the Inspector shows for `what`; the summary for a selection it does not edit.
pub fn scene(
    project: &Project,
    view: &ViewState,
    what: Inspected,
    in_busses: &[crate::audio_settings::AudioBus],
) -> InspectorScene {
    let mut s = InspectorScene {
        inspected: what,
        ..InspectorScene::default()
    };
    match what {
        Inspected::None => {
            // Clips and comps counted together (C++ `InspectorPanelLayout`), then tracks.
            let t = view.selected_tracks().len();
            let (c, g) = (view.selected_clips().len(), view.selected_comps().len());
            s.summary = Some(if c + g > 1 {
                let what = if g > 0 && c == 0 { "comps" } else { "clips" };
                format!("{} {what} selected", c + g)
            } else if t > 1 {
                format!("{t} tracks selected")
            } else {
                "No selection".into()
            });
        }
        Inspected::Track(t) => {
            s.name = Some(project.track_name(t));
            s.colour = Some(colour(project, t));
            s.gain = Some(project.track_gain(t));
            s.muted = Some(flag(project, t, key::MUTED));
            s.phase = Some(flag(project, t, key::PHASE_INVERT));
            s.pan = Some(project.track_pan(t));
            s.width = Some(project.track_width(t));
            if !flag(project, t, key::IS_VCA) {
                s.channels = Some(project.track_channels(t));
                s.pair_note = project.track_channels(t) > 2;
                s.channels_locked = project.is_track_edit_locked(t);
            }
            s.soloed = Some(flag(project, t, key::SOLOED));
            s.solo_safe = Some(flag(project, t, key::SOLO_SAFE));
            s.colours_editor = project.caps(t).is_some_and(|c| c.allows_clips());
            let out = project.track_midi_output(t);
            s.routing = Some((
                crate::routing_panel::input_label(project, t, in_busses),
                if out.is_empty() {
                    "Output".into()
                } else {
                    format!("MIDI out: {out}")
                },
            ));
        }
        Inspected::Clip(c) => {
            s.name = Some(text(project, c, key::NAME));
            s.colour = Some(colour_or_track(project, c, project.track_of_clip(c)));
            s.colours_editor = true;
            s.waveforms = waveform_choices(project);
            s.gain = Some(number(project, c, key::GAIN, 1.0) as f32);
            s.muted = Some(flag(project, c, key::MUTED));
            s.phase = Some(flag(project, c, key::PHASE_INVERT));
            s.reversed = Some(flag(project, c, key::REVERSED));
            let (i, o) = fades(project, c);
            (s.fade_in, s.fade_out) = (Some(i), Some(o));
            s.channel_mode = channel_row(project, c);
            s.waveform = Some(waveform_index(project, c));
        }
        Inspected::Comp(g) => {
            s.name = Some(text(project, g, key::NAME));
            let track =
                (project.track_index_of_comp(g)).and_then(|i| project.tracks().get(i).copied());
            s.colour = Some(colour_or_track(project, g, track));
            s.gain = Some(number(project, g, key::GAIN, 1.0) as f32);
            let (i, o) = fades(project, g);
            s.fade_in = Some(Fade {
                curve: project.comp_fade_curve(g, true),
                ..i
            });
            s.fade_out = Some(Fade {
                curve: project.comp_fade_curve(g, false),
                ..o
            });
            s.comps = Some(comp_choices(project, g));
        }
        Inspected::Take(t) => {
            s.name = Some(text(project, t, key::NAME));
            s.muted = Some(flag(project, t, key::MUTED));
            s.phase = Some(flag(project, t, key::PHASE_INVERT));
            let (i, o) = fades(project, t);
            (s.fade_in, s.fade_out) = (Some(i), Some(o));
            s.rating = Some(project.clip_rating(t));
            s.channel_mode = channel_row(project, t);
        }
    }
    s
}

/// `edit` made to `what`, one undo step; whether it applied there.
pub fn apply(project: &mut Project, what: Inspected, edit: InspectorEdit) -> bool {
    use Inspected as I;
    use InspectorEdit as E;
    match (what, edit) {
        (I::Track(t), E::Name(n)) => project.set_track_name(t, &n),
        (I::Clip(c) | I::Take(c), E::Name(n)) => project.set_clip_name(c, &n),
        (I::Comp(g), E::Name(n)) => project.set_comp_result_name(g, &n),
        (I::Track(t), E::Colour(c)) => project.set_track_colour(t, c),
        (I::Clip(c), E::Colour(col)) => project.set_clip_colour(c, col),
        (I::Comp(g), E::Colour(c)) => project.set_comp_colour(g, c),
        (I::Track(t), E::Gain(g)) => project.set_track_gain(t, g),
        (I::Clip(c), E::Gain(g)) => project.set_clip_gain(c, g),
        (I::Comp(c), E::Gain(g)) => project.set_comp_gain(c, g),
        (I::Track(t), E::Muted(m)) => project.set_track_muted(t, m),
        (I::Clip(c) | I::Take(c), E::Muted(m)) => project.set_clip_muted(c, m),
        (I::Track(t), E::Phase(p)) => project.set_track_phase_invert(t, p),
        (I::Clip(c) | I::Take(c), E::Phase(p)) => project.set_clip_phase_invert(c, p),
        (I::Track(t), E::Pan(p)) => project.set_track_pan(t, p),
        (I::Track(t), E::Width(w)) => project.set_track_width(t, w),
        (I::Track(t), E::Channels(n)) => project.set_track_channels(t, n),
        (I::Track(t), E::SoloSafe(on)) => project.set_track_solo_safe(t, on),
        (I::Track(t), E::Soloed(s)) => project.set_track_soloed(t, s),
        (I::Clip(c), E::Reversed(r)) => project.set_clip_reversed(c, r),
        (I::Clip(c) | I::Take(c), E::FadeIn(f)) => {
            let n = samples(project, f.ms);
            project.set_clip_fade_in(c, n, f.curve)
        }
        (I::Clip(c) | I::Take(c), E::FadeOut(f)) => {
            let n = samples(project, f.ms);
            project.set_clip_fade_out(c, n, f.curve)
        }
        (I::Comp(g), E::FadeIn(f)) => {
            let n = samples(project, f.ms);
            project.set_comp_fade(g, n, f.curve, true)
        }
        (I::Comp(g), E::FadeOut(f)) => {
            let n = samples(project, f.ms);
            project.set_comp_fade(g, n, f.curve, false)
        }
        (I::Comp(g), E::Comp(i)) => project.set_active_comp(g, i as i32),
        (I::Take(t), E::Rating(r)) => project.set_clip_rating(t, r),
        (I::Clip(c) | I::Take(c), E::ChannelMode(i)) => {
            let Some(choice) = channel_choices(project, c).into_iter().nth(i) else {
                return false;
            };
            project.set_clip_channel_mode(c, choice.mode, choice.first)
        }
        (I::Clip(c), E::Waveform(i)) => {
            let mode = match i {
                1 => Some(WaveformDisplay::Plain),
                2 => Some(WaveformDisplay::Coloured),
                3 => Some(WaveformDisplay::Spectrogram),
                _ => None,
            };
            project.set_clip_waveform_display(&[c], mode)
        }
        _ => return false,
    }
    true
}
