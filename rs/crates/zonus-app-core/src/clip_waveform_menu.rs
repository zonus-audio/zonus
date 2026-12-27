//! An audio clip's Waveform submenu (the C++ `ArrangementView::showClipMenu` waveform part and its
//! handler): the clip's own display mode or the project's, the spectrogram's range, and the
//! frequency range its colours span. View properties, kept with the project and never an undo
//! step; they act on every selected audio clip.
//!
//! Colours > Edit Colours... and Project Colours... open the editor (`waveform_colours`), which
//! the app shows.

use zonus_box::Uuid;
use zonus_model::project::{
    ColourRange, Project, SpectrogramRange, WaveformDisplay, colour_range_presets,
    describe_colour_range,
};

use crate::clip_menu::BASE;
use crate::menu_rows::{MenuRow, item, ticked};

/// Project Default, then Plain, Coloured, Spectrogram.
pub const PROJECT_DEFAULT: u32 = BASE + 560;
pub const MODE: u32 = BASE + 561;
/// Full, Low, Speech.
pub const RANGE: u32 = BASE + 565;
/// The track's range.
pub const COLOURS_TRACK: u32 = BASE + 570;
/// A preset range, one per `colour_range_presets`.
pub const COLOURS_PRESET: u32 = BASE + 571;
/// The clip's own range when it is no preset: shown, never chosen.
pub const COLOURS_OWN: u32 = BASE + 579;
/// The editor for the clips' range and hues, and for the project's hues.
pub const COLOURS_EDIT: u32 = BASE + 578;
pub const COLOURS_PROJECT: u32 = BASE + 576;

const MODES: [(WaveformDisplay, &str); 3] = [
    (WaveformDisplay::Plain, "Plain"),
    (WaveformDisplay::Coloured, "Coloured by Frequency"),
    (WaveformDisplay::Spectrogram, "Spectrogram"),
];

const RANGES: [(SpectrogramRange, &str); 3] = [
    (SpectrogramRange::Full, "Full (30 Hz - 16 kHz)"),
    (SpectrogramRange::Low, "Low (30 Hz - 2 kHz)"),
    (SpectrogramRange::Speech, "Speech (80 Hz - 8 kHz)"),
];

fn mode_name(m: WaveformDisplay) -> &'static str {
    MODES
        .iter()
        .find(|(k, _)| *k == m)
        .map_or("Plain", |(_, n)| n)
}

/// Whether `id` is one of this submenu's items.
pub fn is_waveform_item(id: u32) -> bool {
    (PROJECT_DEFAULT..=COLOURS_OWN).contains(&id)
}

/// The submenu for the audio clip `clip` on `track`.
pub fn waveform_menu(project: &Project, clip: Uuid, track: Uuid) -> MenuRow {
    let own = project.clip_waveform_display(clip);
    let resolved = project.resolved_waveform_display(clip);
    let mut rows = vec![ticked(
        PROJECT_DEFAULT,
        &format!(
            "Project Default ({})",
            mode_name(project.view_waveform_display())
        ),
        own.is_none(),
    )];
    for (k, (m, name)) in MODES.iter().enumerate() {
        rows.push(ticked(MODE + k as u32, name, own == Some(*m)));
    }
    rows.push(MenuRow::Separator);
    // Each enabled only while the clip shows what it shapes.
    let spectro = resolved == WaveformDisplay::Spectrogram;
    let current = project.clip_spectrogram_range(clip);
    let ranges = RANGES
        .iter()
        .enumerate()
        .map(|(k, (r, name))| enabled(ticked(RANGE + k as u32, name, *r == current), spectro))
        .collect();
    rows.push(MenuRow::Submenu {
        title: "Spectrogram Range".into(),
        rows: ranges,
    });
    let coloured = resolved == WaveformDisplay::Coloured;
    let own_range = project.clip_colour_range(clip);
    let mut colours = vec![
        MenuRow::Header("Frequency range".into()),
        enabled(
            ticked(
                COLOURS_TRACK,
                &format!(
                    "Track's ({})",
                    describe_colour_range(if track.is_nil() {
                        ColourRange::default()
                    } else {
                        project.track_colour_range(track)
                    })
                ),
                own_range.is_none(),
            ),
            coloured,
        ),
    ];
    let presets = colour_range_presets();
    for (k, (name, r)) in presets.iter().enumerate() {
        colours.push(enabled(
            ticked(COLOURS_PRESET + k as u32, name, own_range == Some(*r)),
            coloured,
        ));
    }
    if let Some(r) = own_range.filter(|r| !presets.iter().any(|(_, p)| p == r)) {
        colours.push(enabled(
            ticked(COLOURS_OWN, &describe_colour_range(r), true),
            false,
        ));
    }
    colours.push(MenuRow::Separator);
    colours.push(enabled(item(COLOURS_EDIT, "Edit Colours..."), coloured));
    colours.push(enabled(
        item(COLOURS_PROJECT, "Project Colours..."),
        coloured,
    ));
    rows.push(MenuRow::Submenu {
        title: "Colours".into(),
        rows: colours,
    });
    MenuRow::Submenu {
        title: "Waveform".into(),
        rows,
    }
}

fn enabled(mut row: MenuRow, on: bool) -> MenuRow {
    if let MenuRow::Item { enabled, .. } = &mut row {
        *enabled = *enabled && on;
    }
    row
}

/// A choice from the submenu for the audio clips `clips`; false for any other id.
pub fn perform_waveform(project: &mut Project, clips: &[Uuid], id: u32) -> bool {
    match id {
        PROJECT_DEFAULT => project.set_clip_waveform_display(clips, None),
        x if (MODE..MODE + MODES.len() as u32).contains(&x) => {
            project.set_clip_waveform_display(clips, Some(MODES[(x - MODE) as usize].0))
        }
        x if (RANGE..RANGE + RANGES.len() as u32).contains(&x) => {
            project.set_clip_spectrogram_range(clips, RANGES[(x - RANGE) as usize].0)
        }
        COLOURS_TRACK => project.set_clip_colour_range(clips, None),
        x if (COLOURS_PRESET..COLOURS_PRESET + 4).contains(&x) => {
            let presets = colour_range_presets();
            let Some((_, r)) = presets.get((x - COLOURS_PRESET) as usize) else {
                return false;
            };
            project.set_clip_colour_range(clips, Some(*r))
        }
        _ => return false,
    }
    true
}
