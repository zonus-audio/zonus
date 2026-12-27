//! MIDI saved as a Standard MIDI File (C++ `MainComponentMidiFiles`, `saveMidiSong`): the selected
//! MIDI clips, the selected track's, or every track's, asked where and written beside the target
//! first, so a failed write never leaves half a file where a good one was.

use std::path::{Path, PathBuf};

use zonus_app_core::clip_commands::is_midi;
use zonus_app_core::commands::{self, CommandId};
use zonus_model::smf::{self, Song};
use zonus_ui_winit::{AlertLevel, FileDialog};

use super::{Host, ZonusApp};

/// Where the save dialog opens: the user's documents, as C++ proposes.
fn documents() -> Option<PathBuf> {
    let d = PathBuf::from(std::env::var_os("HOME")?).join("Documents");
    d.is_dir().then_some(d)
}

/// `bytes` into `path` through a sibling file renamed over it.
fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut temp = path.as_os_str().to_owned();
    temp.push(".part");
    let temp = PathBuf::from(temp);
    std::fs::write(&temp, bytes)
        .and_then(|()| std::fs::rename(&temp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&temp);
        })
}

impl ZonusApp {
    /// Save as MIDI File (the clips), Save Track as MIDI File, Export MIDI File; false for any
    /// other command.
    pub(crate) fn midi_file_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        let p = &self.session.project;
        let (song, name) = match id {
            commands::SAVE_MIDI_CLIPS => {
                let clips: Vec<_> = self
                    .view
                    .selected_clips()
                    .iter()
                    .copied()
                    .filter(|c| is_midi(p, *c))
                    .collect();
                let song = p.midi_song_of_clips(&clips);
                // One part is named for itself; several, for the project.
                let name = match song.tracks.as_slice() {
                    [one] => one.name.clone(),
                    _ => self.session.name(),
                };
                (song, name)
            }
            commands::SAVE_TRACK_AS_MIDI => {
                let Some(t) = self.view.selected_track() else {
                    return true;
                };
                (p.midi_song_of_tracks(&[t]), p.track_name(t))
            }
            commands::EXPORT_MIDI_FILE => (p.midi_song_of_tracks(&[]), self.session.name()),
            _ => return false,
        };
        self.save_midi_song(host, &song, &name);
        true
    }

    fn save_midi_song(&mut self, host: &mut dyn Host, song: &Song, name: &str) {
        if song.tracks.is_empty() {
            self.ask(
                host,
                AlertLevel::Info,
                "Nothing to save",
                "No MIDI clip here plays anything -- an empty or muted clip saves no notes.",
                &[],
            );
            return;
        }
        let Some(w) = self.main_window() else {
            return;
        };
        let name = if name.is_empty() { "Untitled" } else { name };
        let mut dialog = FileDialog::new()
            .title("Save MIDI file")
            .filter("MIDI file", &["mid", "midi"])
            .file_name(format!("{name}.mid"));
        if let Some(d) = documents() {
            dialog = dialog.directory(d);
        }
        let Some(mut path) = host.save_file(w, &dialog) else {
            return;
        };
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        if !matches!(ext.as_deref(), Some("mid" | "midi")) {
            path.set_extension("mid");
        }
        if let Err(e) = write_whole(&path, &smf::write(song)) {
            let text = format!("{} could not be written: {e}", path.display());
            self.ask(host, AlertLevel::Warning, "Save failed", &text, &[]);
        }
    }
}
