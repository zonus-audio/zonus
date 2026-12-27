//! Freezing a track (the C++ `engine/FreezeTrim.h` and the render half of the app's freeze): render
//! the track generously, then keep only what sounds, from the first sample above silence to the
//! last. Writing the capture into the bundle and flipping the flag are the app's.

use crate::buffer::AudioBuffer;
use crate::engine::Engine;
use crate::offline_renderer::{MemoryRender, Options};
use crate::types::SampleCount;

/// -100 dBFS: under one LSB of 16-bit audio (-90.3), so nothing audible is ever cut, and far above
/// a denormal, so a chain that never quite reaches zero is still trimmed.
pub const SILENCE_THRESHOLD: f32 = 0.00001;

/// Where a render sounds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    pub start: usize,
    /// 0: the whole render was silent.
    pub length: usize,
}

impl Span {
    pub fn is_empty(&self) -> bool {
        self.length == 0
    }
}

/// Silence is silence only where ALL channels are.
pub fn sounding_span(b: &AudioBuffer, threshold: f32) -> Span {
    let (n, ch) = (b.num_samples(), b.num_channels());
    if n == 0 || ch == 0 {
        return Span::default();
    }
    let loud = |i: usize| (0..ch).any(|c| b.sample(c, i).abs() >= threshold);
    let Some(first) = (0..n).find(|i| loud(*i)) else {
        return Span::default();
    };
    let last = (first..n).rev().find(|i| loud(*i)).unwrap_or(first);
    Span {
        start: first,
        length: last - first + 1,
    }
}

/// The capture cut to `s`; none when nothing sounded, which is "nothing to freeze", not a
/// zero-length freeze.
pub fn trimmed(b: &AudioBuffer, s: Span) -> Option<AudioBuffer> {
    if s.is_empty() {
        return None;
    }
    Some(AudioBuffer::from_channels(
        (0..b.num_channels())
            .map(|c| b.channel(c)[s.start..s.start + s.length].to_vec())
            .collect(),
    ))
}

/// A freeze render stepped by its caller (C++ `runWithProgress` around the freeze): track `index`
/// over `from .. to` with a generous `tail`, then trimmed to what sounds. End it with `finish` or
/// `cancel`: they put the transport back.
pub struct FreezeRender {
    render: MemoryRender,
    from: SampleCount,
}

impl FreezeRender {
    pub fn begin(
        engine: &mut Engine,
        index: usize,
        from: SampleCount,
        to: SampleCount,
        tail: SampleCount,
    ) -> Result<Self, String> {
        let opts = Options {
            from,
            to,
            tail,
            track_index: index as i32,
        };
        Ok(Self {
            render: MemoryRender::begin(engine, &opts)?,
            from,
        })
    }

    /// Up to `max_blocks` more blocks; how much is done, 0..1. On an error: `cancel` it.
    pub fn step(&mut self, engine: &mut Engine, max_blocks: usize) -> Result<f64, String> {
        self.render.step(engine, max_blocks)
    }

    pub fn is_done(&self) -> bool {
        self.render.is_done()
    }

    /// The capture and the timeline sample it starts at; none when the track renders to silence
    /// or the render was not finished.
    pub fn finish(self, engine: &mut Engine) -> Option<(AudioBuffer, SampleCount)> {
        let r = self.render.finish(engine);
        if r.cancelled {
            return None;
        }
        let span = sounding_span(&r.audio, SILENCE_THRESHOLD);
        trimmed(&r.audio, span).map(|t| (t, self.from + span.start as SampleCount))
    }

    pub fn cancel(self, engine: &mut Engine) {
        self.render.cancel(engine);
    }

    /// Stepped to the end in one go: `progress` gets 0..1 and returns false to cancel (Ok(None)).
    pub fn run(
        mut self,
        engine: &mut Engine,
        progress: &mut dyn FnMut(f64) -> bool,
    ) -> Result<Option<(AudioBuffer, SampleCount)>, String> {
        while !self.is_done() {
            match self.step(engine, 1) {
                Err(e) => {
                    self.cancel(engine);
                    return Err(e);
                }
                Ok(p) if !progress(p) => {
                    self.cancel(engine);
                    return Ok(None);
                }
                Ok(_) => {}
            }
        }
        Ok(self.finish(engine))
    }
}

/// Render track `index` over `from .. to` with a generous `tail`, trimmed to what sounds, in one
/// go (`FreezeRender` stepped to the end): the capture and the timeline sample it starts at, or
/// none when the track renders to silence or `progress` (0..1) returned false to cancel.
pub fn render_freeze(
    engine: &mut Engine,
    index: usize,
    from: SampleCount,
    to: SampleCount,
    tail: SampleCount,
    progress: &mut dyn FnMut(f64) -> bool,
) -> Result<Option<(AudioBuffer, SampleCount)>, String> {
    FreezeRender::begin(engine, index, from, to, tail)?.run(engine, progress)
}
