//! A source read back to front: sample `i` is the inner source's `len - 1 - i`. What a reversed clip
//! streams through the real-time stretcher while its render waits -- a phase vocoder only runs
//! forwards, so it is fed a reversed READING rather than asked to run backwards.
//!
//! No RAM view of its own (the samples are not in that order anywhere), so the player copies it a
//! chunk at a time, as it does a streamed source.

use zonus_media::source::{AudioSource, AudioSourcePtr};

pub struct ReversedSource {
    inner: AudioSourcePtr,
}

impl ReversedSource {
    pub fn new(inner: AudioSourcePtr) -> Self {
        Self { inner }
    }

    fn mirror(&self, index: i64) -> i64 {
        self.inner.len() as i64 - 1 - index
    }
}

impl AudioSource for ReversedSource {
    fn channels(&self) -> usize {
        self.inner.channels()
    }

    fn len(&self) -> usize {
        self.inner.len()
    }

    fn sample(&self, channel: usize, index: i64) -> f32 {
        if index < 0 || index >= self.len() as i64 {
            return 0.0;
        }
        self.inner.sample(channel, self.mirror(index))
    }

    fn magnitude(&self, channel: usize, start: i64, n: usize) -> f32 {
        // The same samples, the range mirrored.
        let first = self.mirror(start + n as i64 - 1);
        self.inner.magnitude(channel, first, n)
    }

    fn read_offline(&self, start: i64, dest: &mut [&mut [f32]]) {
        let n = dest.first().map_or(0, |d| d.len());
        if n == 0 {
            return;
        }
        self.inner
            .read_offline(self.mirror(start + n as i64 - 1), dest);
        for d in dest.iter_mut() {
            d.reverse();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zonus_media::source::make_ram_source;

    #[test]
    fn it_reads_the_inner_source_back_to_front() {
        let r = ReversedSource::new(make_ram_source(vec![vec![1.0, 2.0, 3.0, 4.0]]));
        let got: Vec<f32> = (-1..5).map(|i| r.sample(0, i)).collect();
        assert_eq!(got, [0.0, 4.0, 3.0, 2.0, 1.0, 0.0]);
        let mut a = [0.0f32; 3];
        r.read_offline(1, &mut [&mut a[..]]);
        assert_eq!(a, [3.0, 2.0, 1.0], "offline, the same order");
        assert_eq!(r.magnitude(0, 0, 2), 4.0, "the first two are 4 and 3");
    }
}
