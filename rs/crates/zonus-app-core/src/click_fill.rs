//! Edit > Clip > Fill with Click, as data (the C++ `fillSelectedClipsWithClick` and
//! `FillWithClickDialog`): which clips it fills, what the dialog
//! starts from -- the user's own metronome, so a filled clip and the click they hear start as one
//! sound, never persisted apart from it -- and the choices its lists offer.

use zonus_box::Uuid;
use zonus_model::project::Project;

/// What the dialog's views work with.
pub use zonus_model::click_notes::{Accent, NUM_SOUNDING_ACCENTS, Rate, SOUNDING_ACCENTS, Voice};

use crate::clip_commands::is_midi;
use crate::metronome_accents::voice_from;
use crate::ui_settings::UiSettings;
use crate::view_state::ViewState;

/// Everything the command needs, and the whole of what the dialog decides.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClickChoice {
    pub rate: Rate,
    pub voice: Voice,
    /// Give the clips' tracks that have no instrument the Metronome device, so the click is heard.
    pub add_player: bool,
}

/// Clicks per felt beat, so it means the same in 6/8 as in 4/4: the subdivision is the index + 1.
pub const SUBDIVISIONS: [&str; 4] = ["The beat", "Eighths (2)", "Triplets (3)", "Sixteenths (4)"];

/// Counted within the bar, so half time is beats 1 and 3 in 4/4.
pub const STRIDES: [(i32, &str); 3] = [
    (1, "Every beat"),
    (2, "Every 2nd beat (half time)"),
    (4, "Every 4th beat (a bar in 4/4)"),
];

/// The stride list's item for `stride` (anything else is every beat).
pub fn stride_index(stride: i32) -> usize {
    STRIDES.iter().position(|(s, _)| *s == stride).unwrap_or(0)
}

/// What the dialog opens with: the metronome's rate and voice; the Metronome offered (checked).
pub fn initial(st: &UiSettings) -> ClickChoice {
    ClickChoice {
        rate: Rate {
            subdivision: st.metronome_subdivision.clamp(1, 4),
            stride: STRIDES[stride_index(st.metronome_stride)].0,
        },
        voice: voice_from(&st.metronome_accents, st.metronome_midi_channel),
        add_player: true,
    }
}

/// The selected MIDI clips: what it fills.
pub fn selected_midi_clips(project: &Project, view: &ViewState) -> Vec<Uuid> {
    view.selected_clips()
        .iter()
        .copied()
        .filter(|c| is_midi(project, *c))
        .collect()
}

/// How many Metronome devices the project holds: whether a fill gave its tracks one.
pub fn metronomes(project: &Project) -> usize {
    use zonus_model::schema::{key, types};
    project
        .graph()
        .boxes_of_type(types::DEVICE)
        .filter(|b| b.get(key::DEVICE_ID).to_text() == zonus_model::project::CLICK_DEVICE_ID)
        .count()
}

/// What the status line says after a fill of `filled` clips; `missing_player` when the Metronome
/// was asked for and could not be made (no device library).
pub fn filled_text(filled: i32, missing_player: bool) -> String {
    let clips = if filled == 1 { "clip" } else { "clips" };
    if missing_player {
        format!(
            "Filled {filled} {clips} with a click; the Metronome device is not available, so nothing plays it"
        )
    } else {
        format!("Filled {filled} {clips} with a click")
    }
}

/// The dialog's heading.
pub fn heading(clips: usize) -> String {
    if clips == 1 {
        "Fill 1 clip with a click".into()
    } else {
        format!("Fill {clips} clips with a click")
    }
}

/// The offer of the Metronome, for `tracks` tracks that cannot play the click as they are.
pub fn player_offer(tracks: usize) -> String {
    if tracks == 1 {
        "Add the Metronome so the track plays the click".into()
    } else {
        format!("Add the Metronome to {tracks} tracks so they play the click")
    }
}

/// An accent's name as the dialog shows it.
pub fn accent_title(a: Accent) -> &'static str {
    match a {
        Accent::Downbeat => "Downbeat",
        Accent::Accent => "Accent",
        Accent::Beat => "Beat",
        Accent::Subdivision => "Subdivision",
        Accent::Off => "Off",
    }
}
