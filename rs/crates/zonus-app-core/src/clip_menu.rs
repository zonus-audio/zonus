//! A clip's right-click menu, as data (the C++ `ArrangementView::showClipMenu`,
//! `appendCommonClipItems`, `appendSharedClipItems` and their handlers): what it offers for the
//! clip clicked and the selection it is part of, and what a choice does. The structural items are
//! the commands themselves (their ids), so the menu and the keys run one code path; the clip's own
//! items have ids of their own and act on every selected clip they apply to, as one undo step.
//!
//! Detect Tempo / Bars / Beat Grid are commands (`tempo_detect`). A comp's Follow Tempo and an
//! audio clip's Time & Pitch submenu are the app's: a refusal is said in a dialog (`time_pitch`). The Waveform submenu is `clip_waveform_menu`'s. Normalize is the app's: it reads the clip's audio.

use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::schema::key;

use crate::arrangement::ClipKind;
use crate::clip_commands::is_midi;
use crate::clip_hit::{ClipHit, ClipZone, gain_of};
use crate::command_ids as cmd;
use crate::view_state::ViewState;

pub use crate::menu_rows::MenuRow;
use crate::menu_rows::{RowDecor, item, item_if, swatch, ticked};

/// The clip's own items, apart from the commands' ids.
pub(crate) const BASE: u32 = 0xC000_0000;
pub const FADE_IN_SHAPE: u32 = BASE + 100;
pub const FADE_OUT_SHAPE: u32 = BASE + 200;
pub const REMOVE_FADES: u32 = BASE + 300;
pub const REMOVE_FADE_IN: u32 = BASE + 301;
pub const REMOVE_FADE_OUT: u32 = BASE + 302;
pub const REVERSE: u32 = BASE + 500;
pub const MUTE: u32 = BASE + 502;
/// Opens the name field: the app's, since it is a view.
pub const RENAME: u32 = BASE + 503;
pub const RESET_GAIN: u32 = BASE + 504;
pub const LOOP: u32 = BASE + 505;
/// A comp result's Follow Tempo, on the comp clicked (C++ id 550); the app performs it, since a
/// refusal is said (`time_pitch::toggle_comp_follow`).
pub const COMP_FOLLOW_TEMPO: u32 = BASE + 550;
/// An audio clip's gain set so it peaks at 0 dBFS; the app measures the peak.
pub const NORMALIZE: u32 = BASE + 501;
/// The picker for a colour of one's own, on the clip clicked (C++ id 508).
pub const COLOUR_CUSTOM: u32 = BASE + 508;
pub const COLOUR_DEFAULT: u32 = BASE + 509;
pub const COLOUR: u32 = BASE + 510;
/// A comp result's crossfade: Off, 5, 10, 20, 50 ms (`xfMs`).
pub const XFADE: u32 = BASE + 600;
/// Adopt this comp's crossfade length for new comps.
pub const XFADE_DEFAULT: u32 = BASE + 610;
/// The crossfade shape, project-wide.
pub const XFADE_SHAPE: u32 = BASE + 620;
/// A MIDI clip's fades as a share of its own length, and its level in steps (C++
/// `appendMidiClipItems`).
pub const MIDI_FADE_IN: u32 = BASE + 700;
pub const MIDI_FADE_OUT: u32 = BASE + 710;
pub const MIDI_LEVEL: u32 = BASE + 720;
const MIDI_FADE_SHARES: [(i64, &str); 5] = [
    (32, "1/32"),
    (16, "1/16"),
    (8, "1/8"),
    (4, "1/4"),
    (2, "1/2"),
];
const MIDI_LEVEL_STEPS: [(f32, &str); 4] = [
    (6.0, "+6 dB"),
    (3.0, "+3 dB"),
    (-3.0, "-3 dB"),
    (-6.0, "-6 dB"),
];
const XFADE_MS: [f64; 5] = [0.0, 5.0, 10.0, 20.0, 50.0];
const XFADE_LABELS: [&str; 5] = ["Off", "5 ms", "10 ms", "20 ms", "50 ms"];

/// The fade shapes, in the order of their stored numbers (`FadeCurve`).
pub const FADE_SHAPES: [&str; 5] = [
    "Linear",
    "Equal Power",
    "S-Curve",
    "Exponential",
    "Logarithmic",
];
/// The clip colours offered (`kClipPalette`), and their names.
pub const CLIP_PALETTE: [(u32, &str); 8] = [
    (0xff5b_8def, "Blue"),
    (0xff43_c59e, "Green"),
    (0xffe6_b800, "Yellow"),
    (0xffe0_6c4f, "Red"),
    (0xffb5_6cd6, "Purple"),
    (0xff6c_c6e0, "Cyan"),
    (0xffd6_708f, "Pink"),
    (0xff8a_939b, "Grey"),
];

/// Whether an id is one of the clip's own items (else it is a command's).
pub fn is_clip_item(id: u32) -> bool {
    id >= BASE
}

/// What a clip's box says of it: name, fades and their curves, reversed, looped, muted, colour,
/// gain. MIDI clips through their own fields.
struct State {
    name: String,
    fades: (i64, i64),
    curves: (i32, i32),
    reversed: bool,
    looped: bool,
    muted: bool,
    colour: u32,
    gain: f32,
}

fn state(project: &Project, hit: &ClipHit) -> Option<State> {
    if hit.kind == ClipKind::Midi {
        let c = project.midi_clip(hit.id)?;
        return Some(State {
            name: c.name.clone(),
            fades: (c.fade_in_ticks, c.fade_out_ticks),
            curves: (c.fade_in_curve, c.fade_out_curve),
            reversed: c.reversed,
            looped: c.loop_length_ticks > 0,
            muted: c.muted,
            colour: c.colour,
            gain: c.gain,
        });
    }
    let b = project.graph().get_box(hit.id)?;
    let tc = project.time_conv();
    let int = |k: &str, d: i32| if b.has(k) { b.get(k).to_int() } else { d };
    let curves = if hit.kind == ClipKind::Comp {
        (
            project.comp_fade_curve(hit.id, true),
            project.comp_fade_curve(hit.id, false),
        )
    } else {
        (int(key::FADE_IN_CURVE, 1), int(key::FADE_OUT_CURVE, 1))
    };
    Some(State {
        name: b.get(key::NAME).to_text(),
        fades: (
            zonus_model::boxtime::fade_in(b, &tc),
            zonus_model::boxtime::fade_out(b, &tc),
        ),
        curves,
        reversed: b.get(key::REVERSED).to_bool(),
        looped: b.get(key::LOOP_ENABLED).to_bool(),
        muted: b.get(key::MUTED).to_bool(),
        colour: zonus_model::schema::colour_argb(&b.get(key::COLOUR)),
        gain: gain_of(b),
    })
}

/// The five shapes as items from `base`, the `current` one ticked, each with its curve drawn
/// rising (a fade in, the comps' crossfade) or falling (C++ `addFadeCurveItems`).
pub(crate) fn shapes(base: u32, current: i32, rising: bool) -> Vec<MenuRow> {
    FADE_SHAPES
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let mut row = ticked(base + i as u32, n, i as i32 == current);
            if let MenuRow::Item { decor, .. } = &mut row {
                *decor = Some(RowDecor::Curve {
                    shape: i as u8,
                    rising,
                });
            }
            row
        })
        .collect()
}

/// A fade shape's curve as `n` + 1 points across 0..1, its gain 0..1 (`fadeGain`), for its icon.
pub fn curve_points(shape: u8, rising: bool, n: usize) -> Vec<(f32, f32)> {
    (0..=n)
        .map(|i| {
            let u = i as f64 / n.max(1) as f64;
            let at = if rising { u } else { 1.0 - u };
            (
                u as f32,
                zonus_model::midi_play::fade_gain(i32::from(shape), at),
            )
        })
        .collect()
}

/// The menu for a right-click on `hit` (already selected by the press). `can_explode`: some
/// selected clip has a source of more than one channel (the engine knows; C++
/// `canExplodeSelection`). `time_pitch`: an audio clip's Time & Pitch submenu
/// (`time_pitch::menu`), which needs the playhead the app knows.
pub fn clip_menu(
    project: &Project,
    view: &ViewState,
    hit: &ClipHit,
    can_explode: bool,
    time_pitch: Option<MenuRow>,
) -> Vec<MenuRow> {
    let Some(st) = state(project, hit) else {
        return Vec::new();
    };
    let multi = view.selected_clips().len() + view.selected_comps().len() > 1;
    let mut rows = Vec::new();
    let has_fades = st.fades.0 > 0 || st.fades.1 > 0;
    let fade_shapes = hit.kind != ClipKind::Midi;
    match hit.zone {
        ClipZone::FadeIn if fade_shapes => {
            rows.push(MenuRow::Header("Fade In".into()));
            rows.extend(shapes(FADE_IN_SHAPE, st.curves.0, true));
            rows.push(MenuRow::Separator);
            rows.push(item_if(REMOVE_FADE_IN, "Remove Fade In", st.fades.0 > 0));
        }
        ClipZone::FadeOut if fade_shapes => {
            rows.push(MenuRow::Header("Fade Out".into()));
            rows.extend(shapes(FADE_OUT_SHAPE, st.curves.1, false));
            rows.push(MenuRow::Separator);
            rows.push(item_if(REMOVE_FADE_OUT, "Remove Fade Out", st.fades.1 > 0));
        }
        _ => {
            rows.push(MenuRow::Header(if st.name.is_empty() {
                "Clip".into()
            } else {
                st.name.clone()
            }));
            if fade_shapes {
                rows.push(MenuRow::Submenu {
                    title: "Fade In Shape".into(),
                    rows: shapes(FADE_IN_SHAPE, st.curves.0, true),
                });
                rows.push(MenuRow::Submenu {
                    title: "Fade Out Shape".into(),
                    rows: shapes(FADE_OUT_SHAPE, st.curves.1, false),
                });
            }
        }
    }
    rows.push(MenuRow::Separator);
    rows.push(item(cmd::SPLIT_CLIPS.0, "Split at Playhead"));
    // An audio clip's starts snapped to the grid, right after the split as in C++ (a comp result
    // has it with its own items below, a MIDI clip not at all).
    if hit.kind == ClipKind::Audio {
        rows.push(item(
            cmd::QUANTIZE_STARTS.0,
            if multi {
                "Quantize Starts to Grid"
            } else {
                "Quantize Start to Grid"
            },
        ));
    }
    rows.push(item(
        cmd::DUPLICATE_CLIPS.0,
        if multi {
            "Duplicate Clips"
        } else {
            "Duplicate"
        },
    ));
    rows.push(item_if(cmd::GLUE_CLIPS.0, "Glue Clips", multi));
    // Explode splits a file's channels, which a MIDI clip has none of (C++ offers no structural
    // item on one; the person kept the rest for a MIDI clip, 2026-10-26).
    if hit.kind == ClipKind::Audio {
        // A track per channel of a multichannel clip, enabled by the question the command asks.
        rows.push(item_if(
            cmd::EXPLODE_CLIP_TO_TRACKS.0,
            "Explode to Tracks",
            can_explode,
        ));
    }
    rows.push(MenuRow::Separator);
    if hit.kind != ClipKind::Comp {
        rows.push(item(
            cmd::CUT_CLIPS.0,
            if multi { "Cut Clips" } else { "Cut" },
        ));
        rows.push(item(
            cmd::COPY_CLIPS.0,
            if multi { "Copy Clips" } else { "Copy" },
        ));
    }
    rows.push(item(
        cmd::DELETE_CLIPS.0,
        if multi { "Delete Clips" } else { "Delete" },
    ));
    if hit.kind == ClipKind::Comp {
        // The comp result's own: its name (an unnamed comp draws none, so there is nothing to
        // click until it has one), its start on the grid, and a mute, as a clip's.
        rows.push(MenuRow::Separator);
        rows.push(item_if(RENAME, "Rename", !multi));
        // Each take row a track of its own, the comp kept.
        rows.push(item_if(
            cmd::UNPACK_TAKES.0,
            "Unpack Takes to Tracks",
            project.take_row_count(hit.id) > 0,
        ));
        rows.push(item(
            cmd::QUANTIZE_STARTS.0,
            if multi {
                "Quantize Starts to Grid"
            } else {
                "Quantize Start to Grid"
            },
        ));
        // The whole comp tied to the tempo map: on the RESULT, because the region is what has a
        // musical length; its takes fill it one span at a time.
        rows.push(MenuRow::Item {
            id: COMP_FOLLOW_TEMPO,
            label: "Follow Tempo".into(),
            enabled: project.take_row_count(hit.id) > 0,
            checked: Some(crate::time_pitch::comp_follows_tempo(project, hit.id)),
            decor: None,
        });
        rows.push(ticked(MUTE, "Mute", st.muted));
    }
    if hit.kind != ClipKind::Comp {
        rows.push(MenuRow::Separator);
        rows.push(item_if(RENAME, "Rename", !multi));
        rows.push(ticked(REVERSE, "Reverse", st.reversed));
        rows.push(ticked(LOOP, "Loop", st.looped));
        rows.push(ticked(MUTE, "Mute", st.muted));
        // Audio clips into the takes of one comp, so takes can be recorded in.
        if hit.kind == ClipKind::Audio {
            rows.push(item(
                cmd::CONVERT_TO_COMP.0,
                if multi {
                    "Make Comp from Clips"
                } else {
                    "Convert to Comp"
                },
            ));
        }
        let mut colours: Vec<MenuRow> = CLIP_PALETTE
            .iter()
            .enumerate()
            .map(|(k, (argb, name))| swatch(COLOUR + k as u32, name, *argb, st.colour == *argb))
            .collect();
        colours.push(MenuRow::Separator);
        colours.push(item(COLOUR_CUSTOM, "Custom..."));
        colours.push(ticked(
            COLOUR_DEFAULT,
            "Default (track colour)",
            st.colour == 0,
        ));
        rows.push(MenuRow::Submenu {
            title: "Clip Colour".into(),
            rows: colours,
        });
    }
    rows.push(item_if(REMOVE_FADES, "Remove Fades", has_fades));
    // Audio only: it measures a peak in samples, and a clip of notes has none (its level is the
    // MIDI items' Level). With both kinds selected each kind's own items go under its own name
    // (C++ `mixedKinds`); with one kind there is nothing to separate from.
    let mixed = mixed_kinds(project, view, hit.id);
    if hit.kind == ClipKind::Audio {
        let mut audio = vec![item(NORMALIZE, "Normalize")];
        // Lane I's analyses (`tempo_detect`), where C++ has them.
        audio.extend(crate::tempo_detect::clip_menu_rows(multi));
        let track = project.track_of_clip(hit.id).unwrap_or_else(Uuid::nil);
        audio.extend(time_pitch);
        audio.push(crate::clip_waveform_menu::waveform_menu(
            project, hit.id, track,
        ));
        if mixed {
            let mut midi = midi_rows();
            midi.retain(|r| *r != MenuRow::Separator);
            rows.push(MenuRow::Separator);
            rows.push(MenuRow::Submenu {
                title: "Audio Clip".into(),
                rows: audio,
            });
            rows.push(MenuRow::Submenu {
                title: "MIDI Clip".into(),
                rows: midi,
            });
        } else {
            rows.extend(audio);
        }
    }
    rows.push(item_if(
        RESET_GAIN,
        "Reset Gain",
        (st.gain - 1.0).abs() > 1.0e-4,
    ));
    if hit.kind == ClipKind::Comp {
        rows.extend(crossfade_rows(project, hit.id));
    }
    if hit.kind == ClipKind::Midi {
        rows.extend(midi_rows());
    }
    rows
}

/// What only a clip made of notes has: fades as a share of each clip's own length (a half-bar fade
/// on a one-bar clip and on a thirty-bar one are not the same gesture), its level up or down from
/// where it is, and the notes saved as a file.
fn midi_rows() -> Vec<MenuRow> {
    let shares = |base: u32| {
        MIDI_FADE_SHARES
            .iter()
            .enumerate()
            .map(|(i, (_, l))| item(base + i as u32, l))
            .collect()
    };
    vec![
        MenuRow::Separator,
        MenuRow::Submenu {
            title: "Fade In".into(),
            rows: shares(MIDI_FADE_IN),
        },
        MenuRow::Submenu {
            title: "Fade Out".into(),
            rows: shares(MIDI_FADE_OUT),
        },
        MenuRow::Submenu {
            title: "Level".into(),
            rows: MIDI_LEVEL_STEPS
                .iter()
                .enumerate()
                .map(|(i, (_, l))| item(MIDI_LEVEL + i as u32, l))
                .collect(),
        },
        MenuRow::Separator,
        // Beyond C++, which offers it in the Edit menu only: the clip clicked is the one to fill.
        item(cmd::FILL_CLIP_WITH_CLICK.0, "Fill with Click"),
        item(cmd::SAVE_MIDI_CLIPS.0, "Save as MIDI File..."),
    ]
}

/// The comp's crossfade, the nearest offered length ticked; the shape is the whole project's.
fn crossfade_rows(project: &Project, comp: Uuid) -> Vec<MenuRow> {
    let sr = project.sample_rate().max(1.0);
    let cur = project.comp_xfade(comp);
    let nearest = (0..XFADE_MS.len())
        .min_by_key(|&i| (cur - (XFADE_MS[i] * 0.001 * sr) as i64).abs())
        .unwrap_or(0);
    let mut rows = vec![MenuRow::Separator, MenuRow::Header("Crossfade".into())];
    rows.extend(
        XFADE_LABELS
            .iter()
            .enumerate()
            .map(|(i, l)| ticked(XFADE + i as u32, l, i == nearest)),
    );
    rows.push(MenuRow::Submenu {
        title: "Shape (whole project)".into(),
        rows: shapes(XFADE_SHAPE, project.comp_xfade_curve(), true),
    });
    rows.push(item(XFADE_DEFAULT, "Use This Length for New Comps"));
    rows
}

/// Whether clip `clicked` is part of a selection holding clips of both kinds.
fn mixed_kinds(project: &Project, view: &ViewState, clicked: Uuid) -> bool {
    let sel = view.selected_clips();
    sel.contains(&clicked)
        && sel.iter().any(|c| is_midi(project, *c))
        && sel.iter().any(|c| !is_midi(project, *c))
}

/// What the menu is built for when `hit` was clicked (C++ `showMidiClipMenu`): a MIDI clip in a
/// mixed selection opens the one menu the audio side builds, on a selected audio clip's body, so
/// clicking either kind gives the same menu. Any other hit as it is.
pub fn menu_hit(project: &Project, view: &ViewState, hit: ClipHit) -> ClipHit {
    if hit.kind != ClipKind::Midi || !mixed_kinds(project, view, hit.id) {
        return hit;
    }
    let audio = view
        .selected_clips()
        .iter()
        .find(|c| !is_midi(project, **c));
    audio.map_or(hit, |&id| ClipHit {
        id,
        kind: ClipKind::Audio,
        zone: ClipZone::Body,
        track: project
            .track_of_clip(id)
            .and_then(|t| project.tracks().iter().position(|x| *x == t))
            .unwrap_or(hit.track),
        neighbor: None,
    })
}

/// The clips a clip item acts on: the clicked one, or -- when it is part of the selection -- every
/// selected clip (`both`: of either kind; else of the clicked one's kind), and selected comps for a
/// comp.
/// The audio clips a choice on `hit` reaches: the selected ones when it is selected.
pub fn audio_targets(project: &Project, view: &ViewState, hit: &ClipHit) -> Vec<Uuid> {
    targets(project, view, hit, false)
        .into_iter()
        .filter(|(_, k)| *k == ClipKind::Audio)
        .map(|(c, _)| c)
        .collect()
}

fn targets(
    project: &Project,
    view: &ViewState,
    hit: &ClipHit,
    both: bool,
) -> Vec<(Uuid, ClipKind)> {
    let kind_of = |id: Uuid| {
        if is_midi(project, id) {
            ClipKind::Midi
        } else {
            ClipKind::Audio
        }
    };
    if hit.kind == ClipKind::Comp {
        return if view.is_comp_selected(hit.id) {
            view.selected_comps()
                .iter()
                .map(|id| (*id, ClipKind::Comp))
                .collect()
        } else {
            vec![(hit.id, ClipKind::Comp)]
        };
    }
    if !view.is_clip_selected(hit.id) {
        return vec![(hit.id, hit.kind)];
    }
    view.selected_clips()
        .iter()
        .map(|id| (*id, kind_of(*id)))
        .filter(|(_, k)| both || *k == hit.kind)
        .collect()
}

/// A choice of one of the clip's own items, for the clip clicked: one undo step. False when it
/// changed nothing.
pub fn perform(project: &mut Project, view: &ViewState, hit: &ClipHit, id: u32) -> bool {
    if crate::clip_waveform_menu::is_waveform_item(id) {
        let clips = audio_targets(project, view, hit);
        return crate::clip_waveform_menu::perform_waveform(project, &clips, id);
    }
    let Some(st) = state(project, hit) else {
        return false;
    };
    let tc = project.time_conv();
    let fades_of = |p: &Project, c: Uuid, k: ClipKind| -> (i64, i64) {
        if k == ClipKind::Midi {
            return p
                .midi_clip(c)
                .map_or((0, 0), |m| (m.fade_in_ticks, m.fade_out_ticks));
        }
        p.graph().get_box(c).map_or((0, 0), |b| {
            (
                zonus_model::boxtime::fade_in(b, &tc),
                zonus_model::boxtime::fade_out(b, &tc),
            )
        })
    };
    // The crossfade acts on the comp clicked, or on the project.
    let sr = project.sample_rate().max(1.0);
    match id {
        x if (XFADE..XFADE + XFADE_MS.len() as u32).contains(&x) => {
            let samples = (XFADE_MS[(x - XFADE) as usize] * 0.001 * sr) as i64;
            project.set_comp_xfade(hit.id, samples);
            return true;
        }
        x if (XFADE_SHAPE..XFADE_SHAPE + 5).contains(&x) => {
            project.set_comp_xfade_curve((x - XFADE_SHAPE) as i32);
            return true;
        }
        XFADE_DEFAULT => {
            let ms = project.comp_xfade(hit.id) as f64 * 1000.0 / sr;
            project.set_comp_xfade_ms(ms);
            return true;
        }
        _ => {}
    }
    // A fade's shape reaches the clicked kind; every other item each selected clip of the kind it
    // names -- a MIDI item from a mixed menu built on an audio clip reaches the MIDI clips.
    let both = !matches!(id, x if (FADE_IN_SHAPE..FADE_IN_SHAPE + 5).contains(&x)
        || (FADE_OUT_SHAPE..FADE_OUT_SHAPE + 5).contains(&x));
    let clips = targets(project, view, hit, both);
    project.graph_mut().begin_transaction();
    for (c, k) in clips {
        match (id, k) {
            (x, ClipKind::Audio) if (FADE_IN_SHAPE..FADE_IN_SHAPE + 5).contains(&x) => {
                project.set_clip_fade_in(c, fades_of(project, c, k).0, (x - FADE_IN_SHAPE) as i32)
            }
            (x, ClipKind::Audio) if (FADE_OUT_SHAPE..FADE_OUT_SHAPE + 5).contains(&x) => {
                project.set_clip_fade_out(c, fades_of(project, c, k).1, (x - FADE_OUT_SHAPE) as i32)
            }
            (x, ClipKind::Comp) if (FADE_IN_SHAPE..FADE_IN_SHAPE + 5).contains(&x) => project
                .set_comp_fade(
                    c,
                    fades_of(project, c, k).0,
                    (x - FADE_IN_SHAPE) as i32,
                    true,
                ),
            (x, ClipKind::Comp) if (FADE_OUT_SHAPE..FADE_OUT_SHAPE + 5).contains(&x) => project
                .set_comp_fade(
                    c,
                    fades_of(project, c, k).1,
                    (x - FADE_OUT_SHAPE) as i32,
                    false,
                ),
            (x, ClipKind::Midi) if (MIDI_FADE_IN..MIDI_FADE_OUT + 5).contains(&x) => {
                // Each clip against its own length; the other fade goes, as in C++.
                let fade_in = x < MIDI_FADE_OUT;
                let d = MIDI_FADE_SHARES
                    [(x - if fade_in { MIDI_FADE_IN } else { MIDI_FADE_OUT }) as usize]
                    .0;
                let own = project.midi_clip(c).map_or(0, |m| m.window_length_ticks);
                if own > 0 {
                    let f = own / d;
                    let (i, o) = if fade_in { (f, 0) } else { (0, f) };
                    project.set_midi_clip_fades(c, i, o);
                }
            }
            (x, ClipKind::Midi) if (MIDI_LEVEL..MIDI_LEVEL + 4).contains(&x) => {
                let db = MIDI_LEVEL_STEPS[(x - MIDI_LEVEL) as usize].0;
                let gain = project.midi_clip(c).map_or(1.0, |m| m.gain);
                project.set_midi_clip_gain(c, gain * 10f32.powf(db / 20.0));
            }
            (REMOVE_FADES, ClipKind::Midi) => project.set_midi_clip_fades(c, 0, 0),
            (REMOVE_FADES, _) => project.remove_fades(c),
            (REMOVE_FADE_IN, ClipKind::Audio) => project.set_clip_fade_in(c, 0, st.curves.0),
            (REMOVE_FADE_OUT, ClipKind::Audio) => project.set_clip_fade_out(c, 0, st.curves.1),
            (REMOVE_FADE_IN, ClipKind::Comp) => project.set_comp_fade(c, 0, st.curves.0, true),
            (REMOVE_FADE_OUT, ClipKind::Comp) => project.set_comp_fade(c, 0, st.curves.1, false),
            (REVERSE, ClipKind::Midi) => project.set_midi_clip_reversed(c, !st.reversed),
            (REVERSE, ClipKind::Audio) => project.set_clip_reversed(c, !st.reversed),
            (LOOP, ClipKind::Midi) => {
                // A MIDI loop is a length: off is none, on is the clip's own window.
                let unit = project.midi_clip(c).map_or(0, |m| m.window_length_ticks);
                project.set_midi_clip_loop(c, if st.looped { 0 } else { unit });
            }
            (LOOP, ClipKind::Audio) => project.set_clip_looped(c, !st.looped),
            (MUTE, ClipKind::Midi) => project.set_midi_clip_muted(c, !st.muted),
            (MUTE, ClipKind::Audio) => project.set_clip_muted(c, !st.muted),
            (MUTE, ClipKind::Comp) => project.set_comp_muted(c, !st.muted),
            (RESET_GAIN, ClipKind::Midi) => project.set_midi_clip_gain(c, 1.0),
            (RESET_GAIN, ClipKind::Audio) => project.set_clip_gain(c, 1.0),
            (RESET_GAIN, ClipKind::Comp) => project.set_comp_gain(c, 1.0),
            (COLOUR_DEFAULT, ClipKind::Audio | ClipKind::Midi) => project.set_clip_colour(c, 0),
            (x, ClipKind::Audio | ClipKind::Midi)
                if (COLOUR..COLOUR + CLIP_PALETTE.len() as u32).contains(&x) =>
            {
                project.set_clip_colour(c, CLIP_PALETTE[(x - COLOUR) as usize].0)
            }
            _ => {}
        }
    }
    project.graph_mut().commit_transaction();
    true
}

/// The clip verbs of the menu bar and the keys (C++ `reverseSelectedClip` and its kin): on the one
/// selected clip, as its own menu item acts. None for another command; Some(false) when not exactly
/// one clip is selected (C++ greys the command then).
pub fn perform_on_selection(
    project: &mut Project,
    view: &ViewState,
    command: cmd::CommandId,
) -> Option<bool> {
    let item = match command {
        cmd::REVERSE_CLIPS => REVERSE,
        cmd::MUTE_CLIPS => MUTE,
        cmd::LOOP_CLIPS => LOOP,
        cmd::REMOVE_FADES => REMOVE_FADES,
        cmd::RESET_CLIP_GAIN => RESET_GAIN,
        _ => return None,
    };
    let &[id] = view.selected_clips() else {
        return Some(false);
    };
    let kind = if is_midi(project, id) {
        ClipKind::Midi
    } else {
        ClipKind::Audio
    };
    let hit = ClipHit {
        id,
        kind,
        zone: ClipZone::Body,
        track: 0,
        neighbor: None,
    };
    Some(perform(project, view, &hit, item))
}
