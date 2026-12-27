//! What the metronome is handed (the C++ `app/MetronomeSettings.h` `applyMetronomeSettings` and the
//! sample half of `model/MetronomeAccents`): one place that decides what the click is, from the
//! user's settings with an open project's overrides on top, field by field, so closing that project
//! gives the user their own click back unchanged. Where the click GOES is a bus binding and lives
//! with the busses (`audio_routing::metronome_output_channels`).

use std::path::{Path, PathBuf};

use zonus_model::click_notes::{Accent, NUM_SOUNDING_ACCENTS, PatternTable, Sound, slot_of};
use zonus_model::metronome_patterns::{PatternOverrides, resolve_patterns};
use zonus_model::project::MetronomeOverrides;

use crate::metronome_accents::{MetronomeAccents, resolve_click_sample};
use crate::ui_settings::UiSettings;

/// Everything the engine's metronome is told.
#[derive(Clone, Debug, PartialEq)]
pub struct ClickConfig {
    pub enabled: bool,
    pub during_playback: bool,
    pub during_recording: bool,
    pub subdivision: i32,
    pub stride: i32,
    pub patterns: PatternTable,
    /// Per sounding accent, in slot order.
    pub sounds: [Sound; NUM_SOUNDING_ACCENTS],
    /// The file each accent plays instead of its tone, in slot order.
    pub sample_files: [Option<PathBuf>; NUM_SOUNDING_ACCENTS],
}

/// The sound each accent makes: the user's, with a project's overrides on top. A REAPER session
/// knows a primary and a secondary sound and one length, so those override the downbeat, the beat
/// and every accent's length; the subdivision follows an overridden beat's PITCH and keeps the
/// user's level; the accent stays entirely the user's.
pub fn resolve_metronome_sounds(
    mine: &MetronomeAccents,
    project: Option<&MetronomeOverrides>,
) -> [Sound; NUM_SOUNDING_ACCENTS] {
    let mut out: [Sound; NUM_SOUNDING_ACCENTS] = std::array::from_fn(|i| mine[i].sound);
    let Some(p) = project else {
        return out;
    };
    let (down, beat, sub) = (
        slot_of(Accent::Downbeat),
        slot_of(Accent::Beat),
        slot_of(Accent::Subdivision),
    );
    if let Some(l) = p.downbeat_level {
        out[down].level = l;
    }
    if let Some(hz) = p.downbeat_hz {
        out[down].hz = hz;
    }
    if let Some(l) = p.beat_level {
        out[beat].level = l;
    }
    if let Some(hz) = p.beat_hz {
        out[beat].hz = hz;
        out[sub].hz = hz;
    }
    if let Some(ms) = p.tone_ms {
        for s in &mut out {
            s.length_ms = ms;
        }
    }
    out
}

/// The click as `ui` sets it, with the open project's pattern and sound overrides on top; the
/// samples resolved in `sample_folder` (the settings folder's `Metronome`), none without one.
pub fn click_config(
    ui: &UiSettings,
    project: Option<(&PatternOverrides, &MetronomeOverrides)>,
    sample_folder: Option<&Path>,
) -> ClickConfig {
    let none = PatternOverrides::default();
    let patterns = resolve_patterns(&ui.metronome_patterns, project.map_or(&none, |p| p.0));
    ClickConfig {
        enabled: ui.metronome_enabled,
        during_playback: ui.metronome_during_playback,
        during_recording: ui.metronome_during_recording,
        subdivision: ui.metronome_subdivision,
        stride: ui.metronome_stride,
        patterns,
        sounds: resolve_metronome_sounds(&ui.metronome_accents, project.map(|p| p.1)),
        sample_files: std::array::from_fn(|i| {
            sample_folder
                .and_then(|f| resolve_click_sample(&ui.metronome_accents[i].sample_file, f))
        }),
    }
}

/// A chosen file copied into the click folder; the NAME to store, or why not. The same file chosen
/// twice is not copied twice (identical contents are reused); a different file of the same name
/// gets a numbered name rather than replacing one another accent may be playing.
pub fn import_click_sample(source: &Path, folder: &Path) -> Result<String, String> {
    crate::file_import::copy_into_folder(source, folder)
}

/// What choosing a file in Settings does: refuse one the engine could not play -- before anything
/// is copied -- and otherwise import it.
pub fn adopt_click_sample(source: &Path, folder: &Path) -> Result<String, String> {
    zonus_engine::click_sample::Sample::load(source)?;
    import_click_sample(source, folder)
}
