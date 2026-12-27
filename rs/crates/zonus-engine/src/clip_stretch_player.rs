//! Streams a clip's audio through a real-time stretcher, so a follow-tempo clip is heard at the
//! project's tempo without rendering it first (the C++ `engine/ClipStretchPlayer`).
//!
//! A clip reads its source by index, in any order; a phase vocoder is a stream that only makes
//! sense read forwards. This turns one into the other. **The discontinuity is the whole problem**:
//! a locate, a loop wrap or starting mid-clip asks for output the stretcher has no state for, and
//! the only honest answer is to reset it, put the input head where it belongs, and **prime** (pad
//! the input by the start pad, then throw away the start delay of output).
//!
//! **The prime is spread over several blocks**, because doing it in one is a spike on the audio
//! thread. The clip stays silent for `prime_spread_blocks` blocks after a locate, and the input head
//! is placed for **where playback will be when the prime ends** -- the transport does not wait, so
//! priming for the locate position would resume the clip that far in the past.
//!
//! **A uniform stretch takes its input as the stretcher asks for it** (`samples_required`, 247
//! frames a hop for R2, at least `MIN_FEED`), not a chunk of `FEED` at a time: the stretcher
//! processes what it is given there and then, so a chunk of 1024 put the work of 32 blocks into one
//! 32-frame block (121-151 us at p99 against 36-41, measured on one stereo clip). The output is
//! the same to the bit at a constant ratio. **A warped one keeps the chunks of `FEED`**: where the
//! ratio changes, what comes out depends on where the pushes fall against the ratio's changes, and
//! the C++ player -- the reference these renders are checked against -- pushes 1024 at a time.
//!
//! Real-time safety: the stretcher and every buffer are built in `prepare`; `read` allocates
//! nothing.

use zonus_media::source::AudioSource;
use zonus_media::stretch::{Engine, Mode, TimeStretch};

use crate::buffer::AudioBuffer;
use crate::types::SampleCount;
use crate::warp_schedule::WarpSchedule;

/// The most input pushed per turn of the fill loop; TimeStretch's own chunk.
const FEED: usize = 1024;
/// The least: what a turn pushes when the stretcher asks for less (or for nothing, as it may
/// before it has produced anything), so a turn always moves the input on.
const MIN_FEED: usize = 64;
/// Input a fill loop may push before it gives up, as `MAX_PRIME_CHUNKS` chunks of `FEED`.
const MAX_PRIME_INPUT: usize = MAX_PRIME_CHUNKS as usize * FEED;
/// A prime that has produced nothing after this many chunks is not going to; spinning on the audio
/// thread is worse than a short gap.
const MAX_PRIME_CHUNKS: i32 = 64;
/// The widest stretch: what C++ caps its pointer arrays at.
pub const MAX_CHANNELS: usize = 32;

pub struct ClipStretchPlayer {
    ts: TimeStretch,
    channels: usize,
    prepared: bool,

    /// No points: a plain uniform stretch at `head_rate`.
    schedule: WarpSchedule,
    semitones: f64,
    formants: bool,

    /// Where a sequential read continues; -1 = nothing primed.
    next_output_pos: SampleCount,
    /// The read head in the ORIGINAL source.
    input_pos: SampleCount,
    prime_count: i32,

    spread_blocks: i32,
    priming: bool,
    /// The output position the input head was placed for.
    primed_for: SampleCount,
    /// Output still to throw away, and how much of it each read pays off.
    discard_left: i32,
    discard_per_call: i32,

    /// Output discarded while priming.
    scratch: AudioBuffer,
    /// One feed chunk of input, for a source that cannot hand out its samples.
    feed_scratch: AudioBuffer,
}

impl Default for ClipStretchPlayer {
    fn default() -> Self {
        Self {
            ts: TimeStretch::default(),
            channels: 0,
            prepared: false,
            schedule: WarpSchedule::default(),
            semitones: 0.0,
            formants: false,
            next_output_pos: -1,
            input_pos: 0,
            prime_count: 0,
            spread_blocks: 4,
            priming: false,
            primed_for: 0,
            discard_left: 0,
            discard_per_call: 0,
            scratch: AudioBuffer::default(),
            feed_scratch: AudioBuffer::default(),
        }
    }
}

fn pitch_scale(semitones: f64) -> f64 {
    2.0f64.powf(semitones / 12.0)
}

impl ClipStretchPlayer {
    pub fn new() -> Self {
        Self::default()
    }

    /// Build the stretcher and every buffer `read` needs. Message thread. `prime_spread_blocks` is
    /// how many blocks a re-prime is paid off over: 1 is one spike and no silence.
    pub fn prepare(
        &mut self,
        sample_rate: f64,
        channels: usize,
        max_block: usize,
        prime_spread_blocks: i32,
        engine: Engine,
    ) {
        if sample_rate <= 0.0 || channels == 0 || max_block == 0 {
            self.prepared = false;
            return;
        }
        self.channels = channels.min(MAX_CHANNELS);
        self.spread_blocks = prime_spread_blocks.clamp(1, 64);
        // R2 by default: this runs every block on the audio thread.
        self.ts
            .prepare(sample_rate, self.channels, Mode::RealTime, engine);
        self.ts.set_time_ratio(self.schedule.head_rate);
        self.ts.set_pitch_scale(pitch_scale(self.semitones));
        self.ts.set_formant_preserved(self.formants);
        // The scratch holds a whole feed chunk: the most one pull can hand back.
        self.scratch.set_size(self.channels, FEED.max(max_block));
        self.feed_scratch.set_size(self.channels, FEED);
        self.next_output_pos = -1;
        self.priming = false;
        self.prepared = true;
    }

    /// `prepare` with the defaults: a spread of four blocks on the real-time engine.
    pub fn prepare_default(&mut self, sample_rate: f64, channels: usize, max_block: usize) {
        self.prepare(
            sample_rate,
            channels,
            max_block,
            4,
            Engine::default_for(Mode::RealTime),
        );
    }

    pub fn is_prepared(&self) -> bool {
        self.prepared
    }

    /// While a re-prime is paid off and the clip is deliberately silent.
    pub fn is_priming(&self) -> bool {
        self.priming
    }

    pub fn time_ratio(&self) -> f64 {
        self.schedule.head_rate
    }

    pub fn schedule(&self) -> &WarpSchedule {
        &self.schedule
    }

    /// How many times `read` has re-primed: playing straight through costs exactly one.
    pub fn prime_count(&self) -> i32 {
        self.prime_count
    }

    /// Forget everything mid-flight; the next `read` re-primes wherever it is asked from.
    pub fn reset(&mut self) {
        self.ts.reset();
        self.next_output_pos = -1;
        self.priming = false;
    }

    /// A uniform stretch, the ratio kept to 0.05..20.
    pub fn set_ratio(&mut self, time_ratio: f64, semitones: f64, preserve_formants: bool) {
        self.set_stretch(
            &WarpSchedule::uniform(time_ratio.clamp(0.05, 20.0)),
            semitones,
            preserve_formants,
        );
    }

    pub fn semitones(&self) -> f64 {
        self.semitones
    }

    pub fn formants(&self) -> bool {
        self.formants
    }

    /// The ratio VARYING across the clip; no points is the uniform case. A change costs the next
    /// read a re-prime, so set it only when it moves.
    pub fn set_stretch(
        &mut self,
        schedule: &WarpSchedule,
        semitones: f64,
        preserve_formants: bool,
    ) {
        if schedule.same_as(&self.schedule)
            && (semitones - self.semitones).abs() <= 1.0e-9
            && preserve_formants == self.formants
        {
            return;
        }
        self.schedule = schedule.clone();
        self.semitones = semitones;
        self.formants = preserve_formants;
        if self.prepared {
            // The rate is set per push from here on; this only stops a stale one until then.
            self.ts.set_time_ratio(schedule.head_rate);
            self.ts.set_pitch_scale(pitch_scale(semitones));
            self.ts.set_formant_preserved(preserve_formants);
            self.next_output_pos = -1;
            self.priming = false;
        }
    }

    /// Audio thread: `num_samples` of stretched audio into `dest` (one slice per channel, each at
    /// least that long) from output position `output_pos`, in STRETCHED samples from the start of
    /// `src`. Returns how many were written; fewer means the source ran out, and the caller pads
    /// with silence. Sequential calls are the fast path; any other position is a locate.
    pub fn read(
        &mut self,
        src: &dyn AudioSource,
        output_pos: SampleCount,
        dest: &mut [&mut [f32]],
        num_samples: usize,
    ) -> usize {
        if !self.prepared || num_samples == 0 || src.is_empty() || dest.len() < self.channels {
            return 0;
        }
        if self.next_output_pos != output_pos {
            self.begin_prime(src, output_pos, num_samples);
        }

        if self.priming {
            // Pay off a slice and stay quiet: a few silent blocks instead of one missed deadline.
            let slice = self.discard_per_call.min(self.discard_left);
            self.discard_left -= self.discard(src, slice);
            self.next_output_pos = output_pos + num_samples as SampleCount;
            if self.next_output_pos < self.primed_for || self.discard_left > 0 {
                return 0;
            }
            // Done. If the blocks did not land on `primed_for` exactly (a block size changed
            // mid-locate), the remainder is thrown away rather than left as a permanent offset.
            let slip = self.next_output_pos - self.primed_for;
            if slip > 0 {
                let n = slip.min(self.scratch.num_samples() as SampleCount) as i32;
                self.discard(src, n);
            }
            self.priming = false;
            return 0; // this block is still silent; the next one plays
        }

        let mut written = 0usize;
        // A budget of input, not of turns: a turn's feed is the stretcher's ask, so its size varies.
        let mut budget = MAX_PRIME_INPUT + 4 * num_samples + 4 * FEED;
        while written < num_samples {
            if self.ts.available() == 0 {
                match self.feed(src) {
                    Some(n) if n <= budget => budget -= n,
                    _ => break, // ran out (the caller pads with silence) or spun too long
                }
                continue;
            }
            let mut views: [&mut [f32]; MAX_CHANNELS] = std::array::from_fn(|_| &mut [][..]);
            for (v, d) in views.iter_mut().zip(dest.iter_mut()).take(self.channels) {
                *v = &mut d[written..num_samples];
            }
            let got = self.ts.pull(&mut views[..self.channels]);
            if got == 0 {
                break;
            }
            written += got;
        }
        self.next_output_pos = output_pos + written as SampleCount;
        written
    }

    /// Push the input the stretcher asks for (`MIN_FEED..=FEED`; `FEED` when warped), at ONE rate:
    /// a chunk straddling a marker is cut at it. How much was pushed; None when there is nothing
    /// left to push.
    fn feed(&mut self, src: &dyn AudioSource) -> Option<usize> {
        let total = src.len() as SampleCount;
        if self.input_pos >= total {
            return None;
        }
        let ask = if self.schedule.is_warped() {
            FEED
        } else {
            self.ts.samples_required().clamp(MIN_FEED, FEED)
        };
        let mut len = (ask as SampleCount).min(total - self.input_pos);
        let brk = self.schedule.next_break_after(self.input_pos);
        if brk > self.input_pos {
            len = len.min(brk - self.input_pos);
        }
        let len = len as usize;
        self.ts
            .set_time_ratio(self.schedule.rate_at_source(self.input_pos));

        let src_ch = src.channels().max(1);
        let at = self.input_pos as usize;
        let mut views: [&[f32]; MAX_CHANNELS] = [&[]; MAX_CHANNELS];
        // A source in RAM hands out its own samples and nothing is copied; a streamed one is
        // read a chunk at a time into `feed_scratch`, sized in `prepare` -- with `read`, a run per
        // window, not `sample` per frame and channel.
        let ram = src
            .ram()
            .filter(|r| (0..src_ch).all(|c| r.get(c).is_some_and(|v| v.len() >= at + len)));
        if let Some(ram) = ram {
            for (ch, v) in views.iter_mut().enumerate().take(self.channels) {
                *v = &ram[ch.min(src_ch - 1)][at..at + len];
            }
        } else {
            if self.feed_scratch.num_samples() < len
                || self.feed_scratch.num_channels() < self.channels
            {
                return None; // not prepared for this: stopping beats writing off the end
            }
            let read = src_ch.min(self.channels);
            let pos = self.input_pos;
            self.feed_scratch
                .with_slices_mut(read, 0, len, |v| src.read(pos, v));
            // A source with fewer channels than the stretch repeats its last one.
            for ch in read..self.channels {
                let (from, to) = self.feed_scratch.channels_mut().split_at_mut(ch);
                to[0][..len].copy_from_slice(&from[read - 1][..len]);
            }
            for (ch, v) in views.iter_mut().enumerate().take(self.channels) {
                *v = &self.feed_scratch.channel(ch)[..len];
            }
        }
        let last = self.input_pos + len as SampleCount >= total;
        self.ts.push(&views[..self.channels], last);
        self.input_pos += len as SampleCount;
        Some(len)
    }

    /// Throw away up to `n` samples of output, feeding as needed; how many it managed. Priming only.
    fn discard(&mut self, src: &dyn AudioSource, n: i32) -> i32 {
        let mut left = n;
        let mut budget = MAX_PRIME_INPUT;
        while left > 0 {
            if self.ts.available() == 0 {
                match self.feed(src) {
                    Some(n) if n <= budget => budget -= n,
                    _ => break,
                }
                continue;
            }
            let take = (left as usize)
                .min(self.ts.available())
                .min(self.scratch.num_samples());
            let (ts, channels) = (&mut self.ts, self.channels);
            let got = self
                .scratch
                .with_slices_mut(channels, 0, take, |v| ts.pull(v));
            if got == 0 {
                break;
            }
            left -= got as i32;
        }
        n - left
    }

    /// Start a re-prime for `output_pos`, paid off over the next calls. The input head is placed for
    /// where playback WILL be when it finishes; the pad is the source just before the target.
    fn begin_prime(&mut self, src: &dyn AudioSource, output_pos: SampleCount, block_hint: usize) {
        self.ts.reset();
        self.prime_count += 1;

        let silent =
            (self.spread_blocks - 1).max(0) as SampleCount * block_hint.max(1) as SampleCount;
        self.priming = self.spread_blocks > 1 && silent > 0;
        self.primed_for = output_pos + if self.priming { silent } else { 0 };

        let target = self.schedule.source_for_output(self.primed_for);
        let pad = self.ts.start_pad_samples() as SampleCount;
        self.input_pos = (target - pad).max(0);

        // Near the start of a clip there is not enough to pad with; what was short is output the
        // stretcher will not owe, so it comes off the discard instead of being thrown away twice.
        let short_by = pad - (target - self.input_pos);
        let owed = (short_by as f64 * self.schedule.rate_at_source(self.input_pos)).round() as i64;
        self.discard_left = (self.ts.latency_samples() as i64 - owed).max(0) as i32;
        self.discard_per_call = (self.discard_left / self.spread_blocks.max(1)).max(1);
        self.next_output_pos = output_pos;

        if !self.priming {
            let all = self.discard_left;
            self.discard_left -= self.discard(src, all);
        }
    }
}
