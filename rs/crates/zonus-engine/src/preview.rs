//! The browser's audition (the C++ `engine/PreviewPlayer`): a source played through the output,
//! monitor only, without recording it or moving the transport, once, stopping at its end.
//!
//! The source reaches the audio thread through the engine's command ring (`EngineHandle::preview`)
//! and goes back the same way when replaced, so it is never dropped there; play, pause, the
//! position and seeking are atomics. The source is at the engine's rate, as every source the media
//! library imports is; a streamed one plays from what it has read ahead, as a clip does.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering};

use zonus_media::source::AudioSourcePtr;

use crate::buffer::AudioBuffer;
use crate::types::SampleCount;

/// What the message thread sees and sets.
#[derive(Debug)]
pub struct PreviewShared {
    playing: AtomicBool,
    position: AtomicI64,
    length: AtomicI64,
    /// A seek waiting for the audio thread; -1 for none.
    seek: AtomicI64,
    /// Sources sent that the audio thread has not taken yet. What the state above says is about the
    /// last of them, so the one still there is not played on.
    sent: AtomicU32,
}

impl Default for PreviewShared {
    fn default() -> Self {
        Self {
            playing: AtomicBool::new(false),
            position: AtomicI64::new(0),
            length: AtomicI64::new(0),
            seek: AtomicI64::new(-1),
            sent: AtomicU32::new(0),
        }
    }
}

impl PreviewShared {
    pub fn is_playing(&self) -> bool {
        self.playing.load(Ordering::Acquire)
    }
    /// Pauses: the source and the position stay, for `resume`.
    pub fn stop(&self) {
        self.playing.store(false, Ordering::Release);
    }
    pub fn resume(&self) {
        if self.length.load(Ordering::Acquire) > 0 {
            self.playing.store(true, Ordering::Release);
        }
    }
    pub fn position(&self) -> SampleCount {
        self.position.load(Ordering::Acquire)
    }
    pub fn length(&self) -> SampleCount {
        self.length.load(Ordering::Acquire)
    }
    pub fn seek(&self, pos: SampleCount) {
        self.seek.store(pos.max(0), Ordering::Release);
    }

    /// Message thread, before a source of `len` frames is sent: the state is its from here on, so
    /// that a seek, a stop or a look at it holds before the audio thread has taken it.
    pub(crate) fn sending(&self, len: SampleCount) {
        self.sent.fetch_add(1, Ordering::AcqRel);
        self.length.store(len, Ordering::Release);
        self.position.store(0, Ordering::Release);
        self.seek.store(-1, Ordering::Release);
        self.playing.store(len > 0, Ordering::Release);
    }

    /// Message thread: the source could not be sent.
    pub(crate) fn not_sent(&self) {
        self.playing.store(false, Ordering::Release);
        self.length.store(0, Ordering::Release);
        self.sent.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The audio thread's side.
#[derive(Default)]
pub struct PreviewPlayer {
    shared: Arc<PreviewShared>,
    source: Option<AudioSourcePtr>,
    scratch: AudioBuffer,
}

impl PreviewPlayer {
    pub fn shared(&self) -> &Arc<PreviewShared> {
        &self.shared
    }

    /// Sizes the scratch. Allocates: message thread.
    pub fn prepare(&mut self, max_block: usize) {
        self.scratch = AudioBuffer::new(2, max_block.max(1));
    }

    /// Audio thread: take the `source` sent (None stops), handing back the one it replaces.
    pub(crate) fn play(&mut self, source: Option<AudioSourcePtr>) -> Option<AudioSourcePtr> {
        let len = source.as_ref().map_or(0, |s| s.len() as i64);
        let old = std::mem::replace(&mut self.source, source.filter(|_| len > 0));
        // A block of the old source may have moved it since `sending`.
        self.shared.position.store(0, Ordering::Release);
        self.shared.sent.fetch_sub(1, Ordering::AcqRel);
        old
    }

    /// Audio thread: add the next `n` frames into `mix`, every channel from the source's own or
    /// its last. Stops at the end.
    pub(crate) fn render(&mut self, mix: &mut AudioBuffer, n: usize) {
        let s = &*self.shared;
        let Some(src) = self.source.as_ref() else {
            return;
        };
        if s.sent.load(Ordering::Acquire) > 0 {
            return;
        }
        let seek = s.seek.swap(-1, Ordering::AcqRel);
        if seek >= 0 {
            s.position.store(seek, Ordering::Release);
        }
        if !s.playing.load(Ordering::Acquire) || n > self.scratch.num_samples() {
            return;
        }
        let pos = s.position.load(Ordering::Acquire);
        let len = src.len() as i64;
        let src_ch = src.channels().clamp(1, 2);
        let take = ((len - pos).max(0) as usize).min(n);
        self.scratch.clear_range(0, n);
        let (a, b) = self.scratch.channels_mut().split_at_mut(1);
        let mut dest: [&mut [f32]; 2] = [&mut a[0][..take], &mut b[0][..take]];
        src.read(pos, &mut dest[..src_ch]);
        for ch in 0..mix.num_channels() {
            let from = self.scratch.channel(ch.min(src_ch - 1));
            for (d, v) in mix.channel_mut(ch)[..take].iter_mut().zip(from) {
                *d += *v;
            }
        }
        let next = pos + take as i64;
        s.position.store(next, Ordering::Release);
        if next >= len {
            s.playing.store(false, Ordering::Release);
        }
    }
}
