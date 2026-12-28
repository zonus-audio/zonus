//! The running engine moved to another stream (C++ `AudioEngine::applyDeviceSetup`): another main
//! device, or the same one at another buffer size or rate, with the project, its devices and the
//! transport kept -- no new `Engine`. A stream cannot hand its callback back, so the handle mints a
//! new `EngineCallback` over the same slot; the old stream's goes quiet the moment it does.
//!
//! The tracks playing were built for the old rate and block size, so the caller rebuilds from the
//! project after a reopen (`rebuild`, or the app's adopt): media is presented again at the new rate
//! (`MediaKept` opens a file again for another rate), devices are made again when their spec moved.
//! The transport's position is kept in seconds.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use zonus_io_api::{
    ActiveConfig, AudioBackend, AudioCallback, AudioStream, DeviceId, IoResult, StreamConfig,
};

use crate::live_callback::{EngineCallback, EngineHandle};

impl EngineHandle {
    /// A callback for a new stream. From now on only it reaches the engine: the previous one
    /// outputs silence (stop and drop its stream first; a block it is in the middle of finishes).
    /// Its stream's `prepare` sizes the engine for that stream.
    pub fn stream_callback(&mut self) -> EngineCallback {
        let slot = self.slot.as_ref().expect("split made the slot");
        let id = slot.current.fetch_add(1, Ordering::AcqRel) + 1;
        EngineCallback::new(Arc::clone(slot), id)
    }

    /// Stops and drops `stream`, opens `device` with `config` on the same engine and starts it:
    /// the configuration it opened with. Rebuild from the project afterwards. On an error the old
    /// stream is already gone and the engine is silent: reopen it, or another device. Message
    /// thread.
    pub fn reopen(
        &mut self,
        stream: &mut Option<Box<dyn AudioStream>>,
        backend: &dyn AudioBackend,
        device: &DeviceId,
        config: &StreamConfig,
    ) -> Result<ActiveConfig, String> {
        self.reopen_with(stream, |callback| backend.open(device, config, callback))
    }

    /// [`reopen`](Self::reopen) onto the stream `open` makes with the callback it is given.
    pub fn reopen_with(
        &mut self,
        stream: &mut Option<Box<dyn AudioStream>>,
        open: impl FnOnce(Box<dyn AudioCallback>) -> IoResult<Box<dyn AudioStream>>,
    ) -> Result<ActiveConfig, String> {
        let old_rate = self.shape().sample_rate();
        let old_pos = self.transport().position();
        if let Some(mut s) = stream.take() {
            s.stop();
        }
        let callback = self.stream_callback();
        let mut s = open(Box::new(callback)).map_err(|e| e.to_string())?;
        let active = s.config();
        // The position in seconds: a sample count means nothing without its rate.
        let new_rate = f64::from(active.sample_rate);
        if old_rate > 0.0 && new_rate > 0.0 && (old_rate - new_rate).abs() > 0.5 {
            let at = (old_pos as f64 * new_rate / old_rate).round() as i64;
            self.transport().set_position(at);
        }
        s.start().map_err(|e| e.to_string())?;
        *stream = Some(s);
        Ok(active)
    }
}
