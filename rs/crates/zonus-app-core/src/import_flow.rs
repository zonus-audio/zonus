//! What an import takes and where its media goes (the pure part of the C++ `app/ImportFlow`). The
//! threaded read behind a progress window, and the summary of the files that failed, are the
//! shell's.

use std::path::Path;

use zonus_model::smf;

/// The audio file extensions the importer reads: the one list a file chooser, a drop and the
/// Browser all ask (C++ `ClipImporter::audioExtensions`; the Rust importer takes it from here).
pub const AUDIO_EXTENSIONS: [&str; 8] = ["wav", "wave", "aif", "aiff", "flac", "ogg", "mp3", "m4a"];

fn has_extension(path: &Path, list: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| list.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

pub fn is_audio_file(path: &Path) -> bool {
    has_extension(path, &AUDIO_EXTENSIONS)
}

/// Audio, or a MIDI file.
pub fn is_importable_file(path: &Path) -> bool {
    is_audio_file(path) || smf::is_midi_file(path)
}

/// A chooser wildcard: `["wav", "aif"]` -> `"*.wav;*.aif"`.
pub fn wildcard_for(extensions: &[&str]) -> String {
    extensions
        .iter()
        .map(|e| format!("*.{e}"))
        .collect::<Vec<_>>()
        .join(";")
}

/// The wildcard for a chooser or the Browser that offers both.
pub fn importable_wildcard() -> String {
    let all: Vec<&str> = AUDIO_EXTENSIONS
        .iter()
        .chain(smf::FILE_EXTENSIONS.iter())
        .copied()
        .collect();
    wildcard_for(&all)
}

/// The streaming window, in samples, for the read-ahead the user chose: at least 1024, at 48 kHz
/// when the rate is not known yet.
pub fn stream_window_samples(read_ahead_ms: i32, sample_rate: f64) -> i32 {
    let rate = if sample_rate > 0.0 {
        sample_rate
    } else {
        48000.0
    };
    crate::typed_number::round_to_int(f64::from(read_ahead_ms) / 1000.0 * rate).max(1024)
}
