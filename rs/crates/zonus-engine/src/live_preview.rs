//! Auditioning a file straight from disk (C++ `AudioEngine::startPreviewFile`): it plays at once,
//! streamed at the engine's rate, while whoever draws its peaks reads the file on its own thread.
//! Only WAV streams (`StreamAudioSource`); any other format is read into memory first, which
//! blocks for as long as decoding the file takes.

use std::path::Path;
use std::sync::Arc;

use zonus_media::source::{AudioSourcePtr, ReadAhead, StreamAudioSource};

use crate::live_callback::EngineHandle;

/// The window a previewed file streams in when media does not stream (frames at the engine's rate).
const PREVIEW_WINDOW: usize = 1 << 16;

impl EngineHandle {
    /// Audition the audio file at `path` from its start, monitor only, streamed: through the
    /// project's read-ahead when media streams, else through one of the handle's own; a format
    /// that does not stream is decoded into memory first. Err when the engine has no rate yet, the
    /// file does not open, or the command queue is full. Message thread.
    pub fn preview_file(&mut self, path: &Path) -> Result<(), String> {
        let rate = self.shape().sample_rate();
        if rate <= 0.0 {
            return Err("The audio device has not started yet.".into());
        }
        let (read_ahead, window) = match &self.stream_media {
            Some(s) => (Arc::clone(&s.read_ahead), s.window_frames),
            None => (
                Arc::clone(
                    self.preview_read_ahead
                        .get_or_insert_with(|| Arc::new(ReadAhead::start())),
                ),
                PREVIEW_WINDOW,
            ),
        };
        let source: AudioSourcePtr = match StreamAudioSource::open(path, window, rate) {
            Ok(s) => {
                read_ahead.attach(&s);
                s
            }
            Err(_) => {
                zonus_media::import::import_file(path, rate, None, &mut |_| {})
                    .map_err(|e| format!("{} cannot be played: {e:?}", path.display()))?
                    .source
            }
        };
        self.preview(Some(source))
    }
}
