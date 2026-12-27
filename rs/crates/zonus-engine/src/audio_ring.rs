//! A single-producer, single-consumer ring of multichannel audio (the C++ `engine/AudioRingBuffer`):
//! the bridge between a device on its own clock and the engine. It decouples the two block sizes
//! and absorbs the small rate difference the drift controller then corrects.
//!
//! Frames are kept interleaved in an `rtrb` ring, so a frame is always whole on both sides and
//! neither side ever waits for the other. `audio_ring` returns the two ends.

/// The writing end.
pub struct RingWriter {
    inner: rtrb::Producer<f32>,
    channels: usize,
}

/// The reading end.
pub struct RingReader {
    inner: rtrb::Consumer<f32>,
    channels: usize,
}

/// A ring of `capacity` frames of `channels` channels. Allocates: before streaming.
pub fn audio_ring(channels: usize, capacity: usize) -> (RingWriter, RingReader) {
    let channels = channels.max(1);
    let (p, c) = rtrb::RingBuffer::new(channels * capacity.max(1));
    (
        RingWriter { inner: p, channels },
        RingReader { inner: c, channels },
    )
}

impl RingWriter {
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Frames there is room for.
    pub fn free(&self) -> usize {
        self.inner.slots() / self.channels
    }

    /// Up to `n` frames from `src` (one slice per channel, each at least `n` long; channels the
    /// ring has and `src` lacks are written as silence, extra ones ignored). Returns the frames
    /// written: fewer than `n` when the ring is full.
    pub fn write(&mut self, src: &[&[f32]], n: usize) -> usize {
        let frames = n.min(self.free());
        if frames == 0 {
            return 0;
        }
        let ch = self.channels;
        let Ok(chunk) = self.inner.write_chunk_uninit(frames * ch) else {
            return 0;
        };
        let it = (0..frames).flat_map(|i| (0..ch).map(move |c| src.get(c).map_or(0.0, |s| s[i])));
        chunk.fill_from_iter(it);
        frames
    }
}

impl RingReader {
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Frames ready to read.
    pub fn ready(&self) -> usize {
        self.inner.slots() / self.channels
    }

    /// Up to `n` frames into `dst` (one slice per channel, each at least `n` long; channels
    /// beyond the ring's are left alone). Returns the frames read: fewer than `n` on an underrun,
    /// the rest of `dst` untouched.
    pub fn read(&mut self, dst: &mut [&mut [f32]], n: usize) -> usize {
        let frames = n.min(self.ready());
        if frames == 0 {
            return 0;
        }
        let ch = self.channels;
        let Ok(chunk) = self.inner.read_chunk(frames * ch) else {
            return 0;
        };
        let (a, b) = chunk.as_slices();
        for (k, v) in a.iter().chain(b).enumerate() {
            let (i, c) = (k / ch, k % ch);
            if let Some(d) = dst.get_mut(c) {
                d[i] = *v;
            }
        }
        chunk.commit_all();
        frames
    }

    /// Throws `n` frames away (or all there are).
    pub fn skip(&mut self, n: usize) -> usize {
        let frames = n.min(self.ready());
        if let Ok(chunk) = self.inner.read_chunk(frames * self.channels) {
            chunk.commit_all();
        }
        frames
    }
}
