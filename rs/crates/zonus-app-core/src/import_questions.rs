//! What an import asks before it places anything, as the words and the choices of a message box
//! (the C++ `ImportDestinationDialog` and `MidiImportDialog`, which were windows of their own): the
//! shell shows each and hands the pressed button back here.
//!
//! - Several audio files: new tracks, takes of one comp, or one after another on the target.
//! - A MIDI file with several parts landing on a track: new tracks, or merged on that track.
//! - A MIDI file with a tempo, meter or markers the project lacks: take them or keep the
//!   project's; the default offered first is what `MidiImportQuestions::timing_by_default` says.
//!
//! The audio question is a dialog of its own (`DestinationScene`) that opens on the last
//! destination confirmed, kept in `ui.json` as `importDestination`.

use zonus_model::project::{ImportDestination, MidiDestination};

use crate::ui_settings::UiSettings;

/// A question: its title, its text and the buttons, the first the default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    pub text: String,
    pub buttons: Vec<String>,
}

/// What the Import Audio dialog shows (C++ `ImportDestinationDialog`): a heading, three options
/// each with a hint under it, and the one it opens on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DestinationScene {
    pub title: String,
    pub heading: String,
    /// The options in the order of `ImportDestination`: a label and its hint.
    pub options: [(String, String); 3],
    pub selected: usize,
}

/// The dialog's size (C++ `preferredWidth`, `preferredHeight`).
pub const DESTINATION_SIZE: (f32, f32) = (460.0, 296.0);

/// The index of `dest` among the options, and back (out of range: the first, new tracks).
pub fn destination_index(dest: ImportDestination) -> usize {
    match dest {
        ImportDestination::NewTracks => 0,
        ImportDestination::CompTakes => 1,
        ImportDestination::Sequential => 2,
    }
}

pub fn destination_at(index: usize) -> ImportDestination {
    match index {
        1 => ImportDestination::CompTakes,
        2 => ImportDestination::Sequential,
        _ => ImportDestination::NewTracks,
    }
}

/// The destination the dialog opens on: the last one confirmed, kept in the settings, limited to
/// the three there are (C++ `jlimit (0, 2, uiSettings.importDestination)`).
pub fn stored_destination(settings: &UiSettings) -> ImportDestination {
    destination_at(settings.import_destination.clamp(0, 2) as usize)
}

/// Keeps `dest` as the choice to offer next time.
pub fn store_destination(settings: &mut UiSettings, dest: ImportDestination) {
    settings.import_destination = destination_index(dest) as i32;
}

/// Where several audio files go; `track` names the target, `None` off the tracks. Opens on
/// `initial`.
pub fn audio_destination(
    files: usize,
    track: Option<&str>,
    initial: ImportDestination,
) -> DestinationScene {
    let on = format!("\"{}\"", track.unwrap_or("a new track"));
    DestinationScene {
        title: "Import Audio".into(),
        heading: format!("Import {files} audio files"),
        options: [
            (
                "One new track per file".into(),
                "Each file lands on its own track, all starting together".into(),
            ),
            (
                "Takes in one comp".into(),
                format!("Take lanes of a single comp on {on} - comp the best parts later"),
            ),
            (
                "One after another".into(),
                format!("Back-to-back on {on}, in file order"),
            ),
        ],
        selected: destination_index(initial),
    }
}

/// Where a MIDI file's `parts` go when it lands on `track`.
pub fn midi_destination(file: &str, parts: usize, track: &str) -> Question {
    Question {
        title: "Import MIDI".into(),
        text: format!(
            "\"{file}\" has {parts} parts. Put each on a track of its own, or all of them on {track}?"
        ),
        buttons: vec!["New Tracks".into(), format!("Merged on {track}")],
    }
}

pub fn midi_destination_of(button: Option<usize>) -> Option<MidiDestination> {
    match button? {
        0 => Some(MidiDestination::NewTracks),
        1 => Some(MidiDestination::MergedOnTarget),
        _ => None,
    }
}

/// Whether to take the file's tempo, meter and markers; the default first.
pub fn midi_timing(file: &str, take_by_default: bool) -> Question {
    let (take, keep) = (
        "Take the File's".to_string(),
        "Keep the Project's".to_string(),
    );
    Question {
        title: "Import MIDI".into(),
        text: format!(
            "\"{file}\" has a tempo, time signatures or markers of its own. Take them, replacing the project's?"
        ),
        buttons: if take_by_default {
            vec![take, keep]
        } else {
            vec![keep, take]
        },
    }
}

/// The pressed button of `midi_timing`: whether to take the timing; `None` cancels.
pub fn midi_timing_of(button: Option<usize>, take_by_default: bool) -> Option<bool> {
    match button? {
        0 => Some(take_by_default),
        1 => Some(!take_by_default),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_audio_dialog_says_what_c_plus_plus_said() {
        let s = audio_destination(3, Some("Vox"), ImportDestination::CompTakes);
        println!("{s:#?}");
        assert_eq!(s.title, "Import Audio");
        assert_eq!(s.heading, "Import 3 audio files");
        assert_eq!(
            s.options.clone().map(|(l, h)| format!("{l} | {h}")),
            [
                "One new track per file | Each file lands on its own track, all starting together",
                "Takes in one comp | Take lanes of a single comp on \"Vox\" - comp the best parts later",
                "One after another | Back-to-back on \"Vox\", in file order",
            ]
        );
        assert_eq!(s.selected, 1, "opens on the destination given");
        let off = audio_destination(2, None, ImportDestination::NewTracks);
        assert_eq!(
            off.options[2].1, "Back-to-back on \"a new track\", in file order",
            "off the tracks"
        );
    }

    #[test]
    fn a_stored_value_out_of_range_is_limited_and_a_choice_is_kept() {
        let mut s = UiSettings::default();
        for (stored, want) in [
            (-5, ImportDestination::NewTracks),
            (0, ImportDestination::NewTracks),
            (1, ImportDestination::CompTakes),
            (2, ImportDestination::Sequential),
            (9, ImportDestination::Sequential),
        ] {
            s.import_destination = stored;
            let got = stored_destination(&s);
            println!("stored {stored}: {got:?}");
            assert_eq!(got, want, "stored {stored}");
        }
        store_destination(&mut s, ImportDestination::CompTakes);
        assert_eq!(s.import_destination, 1);
    }
}
