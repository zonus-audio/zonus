//! The `midi files` op of the script runner: a song saved as a MIDI file and opened again.

use zonus_box::Value;
use zonus_model::project::{MidiDestination, MidiImportOptions};
use zonus_model::smf;

use super::*;

impl Runner {
    /// Runs `op` if it is one of these; `Ok(false)` when it is not.
    pub(super) fn run_midi_files(&mut self, name: &str, op: &Value) -> Result<bool, String> {
        if name != "midiRoundTrip" {
            return Ok(false);
        }
        let ids = self.box_list(op, "ids")?;
        let song = if text(op, "from") == "clips" {
            self.p.midi_song_of_clips(&ids)
        } else {
            self.p.midi_song_of_tracks(&ids)
        };
        let back = smf::read(&smf::write(&song)).map_err(|e| format!("midiRoundTrip: {e}"))?;
        let options = MidiImportOptions {
            destination: if int(op, "destination") == 1 {
                MidiDestination::MergedOnTarget
            } else {
                MidiDestination::NewTracks
            },
            target_track: if op.has_property("target") {
                self.track(op, "target")?
            } else {
                zonus_box::Uuid::nil()
            },
            at_sample: i64_(op, "atSample"),
            take_timing: flag(op, "takeTiming"),
            file_name: text(op, "fileName"),
        };
        let made = self.p.import_midi_song(&back, &options);
        self.bind_first(op, &made.clips);
        Ok(true)
    }
}
