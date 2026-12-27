//! A zero-latency convolver whose response can be rewritten while it plays, allocating nothing,
//! its work spread so no block pays for a long partition at once.
//!
//! Non-uniformly partitioned, as W. G. Gardner describes ("Efficient convolution without
//! input-output delay", JAES 43(3), 1995): the first [`HEAD`] taps are convolved directly, in the
//! time domain, so the first sample out is the first sample in; the rest is cut into segments, each
//! convolved by uniformly partitioned overlap-save in the frequency domain (F. Wefers, "Partitioned
//! convolution algorithms for real-time auralization", 2015, ch. 5): parts of 64 samples over
//! `[128, 1024)`, of 512 over `[1024, 8192)`, of 4096 over the rest. Each segment starts at twice
//! its parts' length: overlap-save has the output of a part of input ready one part after it, and
//! the segment's second part of delay is the time its computation is spread over. So the step a
//! part of input sets off (a forward transform, a complex product per part of the response, an
//! inverse transform) is done a share at a time as the next part of input arrives (Gardner's
//! time-distributed scheme), and its result plays the part after: the cost per block follows the
//! block's length, not the longest partition.
//!
//! START and LENGTH rewrite the response while it plays (C++ re-partitions on the message thread),
//! so every stage holds two sets of parts: one plays while the other is written, a bounded amount
//! per block ([`Engine::advance`], [`UNITS_PER_SAMPLE`] transform samples per sample played, the
//! cut's gain summed a piece at a time in the same budget), and they swap when it is complete. A
//! window asked for while one is being written waits for it and is written next (only the newest
//! one). After a swap each stage plays out what it computed before it, with the old response, for
//! up to twice its partition (128, 1024 and 8192 samples), while the head plays the new one: for
//! that long the output is the new response's head and the old one's later parts. Everything is
//! allocated in [`Engine::new`], off the audio thread.

use std::sync::Arc;

use realfft::num_complex::Complex;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

use super::impulse::{Cut, Window, energy};

/// The taps convolved directly.
pub const HEAD: usize = 128;
/// Each frequency-domain stage: its parts' length (it starts at twice that) and where it ends.
const STAGES: [(usize, usize); 3] = [(64, 1024), (512, 8192), (4096, usize::MAX)];
/// The longest partition: a step begun before a swap has ended this many samples after it.
const LONGEST: usize = 4096;
/// The rewrite's budget: transform samples (or samples of the gain's sum) per sample played. Four
/// stereo seconds take about 0.36 s of playing to rewrite, at any block size.
pub const UNITS_PER_SAMPLE: i64 = 64;
/// The samples worked on at once.
const CHUNK: usize = 256;
/// The gain's sum is taken this many samples at a time.
const ENERGY_PIECE: usize = 2048;

/// One processing channel of a stage: the input's spectra, the overlap-save window, and the step
/// under way.
struct Lane {
    /// The input's last spectra, `cap` of `bins`, the newest at `head`.
    line: Vec<Complex<f32>>,
    head: usize,
    /// The previous part of input and the one being filled.
    window: Vec<f32>,
    filled: usize,
    /// The window the step under way transforms.
    input: Vec<f32>,
    sum: Vec<Complex<f32>>,
    /// The output being played, and the one the step under way computes.
    play: Vec<f32>,
    next: Vec<f32>,
    /// The step's response channel, set, parts, and how many of its units are done.
    channel: usize,
    set: usize,
    active: usize,
    done: usize,
    busy: bool,
}

struct Stage {
    /// The parts' length; the response's sample the stage starts at is twice it.
    p: usize,
    start: usize,
    end: usize,
    /// The parts it holds room for, and each one's bins.
    cap: usize,
    bins: usize,
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    scratch_f: Vec<Complex<f32>>,
    scratch_i: Vec<Complex<f32>>,
    time: Vec<f32>,
    /// Per set, per response channel: `cap` parts of `bins`, scaled by `1 / (2 p)`.
    parts: [Vec<Complex<f32>>; 2],
    /// Per set: the parts the response reaches (the rest are not multiplied).
    active: [usize; 2],
    lanes: Vec<Lane>,
}

impl Stage {
    fn new(p: usize, end: usize, capacity: usize, channels: usize, lanes: usize) -> Self {
        let n = 2 * p;
        let mut planner = RealFftPlanner::<f32>::new();
        let forward = planner.plan_fft_forward(n);
        let inverse = planner.plan_fft_inverse(n);
        let bins = p + 1;
        let cap = (capacity.min(end) - 2 * p).div_ceil(p);
        Stage {
            p,
            start: 2 * p,
            end,
            cap,
            bins,
            scratch_f: forward.make_scratch_vec(),
            scratch_i: inverse.make_scratch_vec(),
            forward,
            inverse,
            time: vec![0.0; n],
            parts: [
                vec![Complex::default(); channels * cap * bins],
                vec![Complex::default(); channels * cap * bins],
            ],
            active: [0; 2],
            lanes: (0..lanes)
                .map(|_| Lane {
                    line: vec![Complex::default(); cap * bins],
                    head: 0,
                    window: vec![0.0; n],
                    filled: 0,
                    input: vec![0.0; n],
                    sum: vec![Complex::default(); bins],
                    play: vec![0.0; p],
                    next: vec![0.0; p],
                    channel: 0,
                    set: 0,
                    active: 0,
                    done: 0,
                    busy: false,
                })
                .collect(),
        }
    }

    /// The parts a cut `take` samples long reaches.
    fn reached(&self, take: usize) -> usize {
        take.min(self.end)
            .saturating_sub(self.start)
            .div_ceil(self.p)
    }

    /// Part `k` of `channel`'s cut into set `set`, response channel `c`.
    fn write_part(&mut self, set: usize, c: usize, k: usize, channel: &[f32], cut: &Cut) {
        let from = self.start + k * self.p;
        for (i, t) in self.time.iter_mut().enumerate() {
            *t = if i < self.p {
                cut.tap(channel, from + i)
            } else {
                0.0
            };
        }
        let at = (c * self.cap + k) * self.bins;
        let spectrum = &mut self.parts[set][at..at + self.bins];
        self.forward
            .process_with_scratch(&mut self.time, spectrum, &mut self.scratch_f)
            .expect("lengths from the plan");
        let scale = 1.0 / (2 * self.p) as f32;
        spectrum.iter_mut().for_each(|s| *s *= scale);
    }

    /// One unit of lane `l`'s step: the forward transform, one part's product, or the inverse.
    fn unit(&mut self, l: usize) {
        let (p, cap, bins) = (self.p, self.cap, self.bins);
        let lane = &mut self.lanes[l];
        let u = lane.done;
        lane.done += 1;
        if u == 0 {
            self.time.copy_from_slice(&lane.input);
            let at = lane.head * bins;
            self.forward
                .process_with_scratch(
                    &mut self.time,
                    &mut lane.line[at..at + bins],
                    &mut self.scratch_f,
                )
                .expect("lengths from the plan");
            lane.sum.fill(Complex::default());
        } else if u <= lane.active {
            let k = u - 1;
            let x = &lane.line[(lane.head + k) % cap * bins..][..bins];
            let at = (lane.channel * cap + k) * bins;
            let h = &self.parts[lane.set][at..at + bins];
            for ((s, a), b) in lane.sum.iter_mut().zip(x).zip(h) {
                *s += a * b;
            }
        } else {
            if lane.active == 0 {
                lane.next.fill(0.0);
            } else {
                // A real signal's spectrum has no imaginary part at 0 and at the Nyquist bin;
                // rounding gives it one, which the inverse refuses.
                lane.sum[0].im = 0.0;
                lane.sum[bins - 1].im = 0.0;
                self.inverse
                    .process_with_scratch(&mut lane.sum, &mut self.time, &mut self.scratch_i)
                    .expect("lengths from the plan");
                lane.next.copy_from_slice(&self.time[p..]);
            }
            lane.busy = false;
        }
    }

    /// A part of input is complete: the step under way finished, its result to play, and the next
    /// step set off on this part.
    fn boundary(&mut self, l: usize, c: usize, set: usize) {
        while self.lanes[l].busy {
            self.unit(l);
        }
        let (p, cap, active) = (self.p, self.cap, self.active[set]);
        let lane = &mut self.lanes[l];
        std::mem::swap(&mut lane.play, &mut lane.next);
        lane.input.copy_from_slice(&lane.window);
        lane.window.copy_within(p.., 0);
        lane.head = (lane.head + cap - 1) % cap;
        (lane.channel, lane.set, lane.active) = (c, set, active);
        lane.done = 0;
        lane.busy = true;
    }

    /// `x` through lane `l` (response channel `c`, set `set`), added into `y`; the step under way
    /// advanced by the share of it these samples are due.
    fn run(&mut self, l: usize, c: usize, set: usize, x: &[f32], y: &mut [f32]) {
        let p = self.p;
        for (xi, yi) in x.iter().zip(y.iter_mut()) {
            let lane = &mut self.lanes[l];
            lane.window[p + lane.filled] = *xi;
            *yi += lane.play[lane.filled];
            lane.filled += 1;
            if lane.filled == p {
                lane.filled = 0;
                self.boundary(l, c, set);
            }
        }
        let lane = &self.lanes[l];
        let due = ((lane.active + 2) * lane.filled).div_ceil(p);
        while self.lanes[l].busy && self.lanes[l].done < due {
            self.unit(l);
        }
    }
}

/// What a rewrite does next.
#[derive(Clone, Copy, Debug)]
enum Phase {
    /// The gain: the faded window's energy, channel by channel, `at` samples summed.
    Energy {
        channel: usize,
        at: usize,
        acc: f32,
        loudest: f32,
    },
    Head,
    Parts {
        stage: usize,
        channel: usize,
        part: usize,
    },
}

#[derive(Clone, Copy, Debug)]
struct Rewrite {
    window: Window,
    cut: Option<Cut>,
    phase: Phase,
}

/// The convolver of a response of up to `capacity` samples in up to two channels, run on `lanes`
/// processing channels.
pub struct Engine {
    channels: usize,
    capacity: usize,
    /// Per set, per response channel: the head's taps, reversed.
    head: [Vec<f32>; 2],
    /// Per lane: the last `HEAD - 1` inputs and room for a chunk.
    history: Vec<Vec<f32>>,
    stages: Vec<Stage>,
    /// The set that plays.
    current: usize,
    /// The cut that plays, the one being written, and the window asked for meanwhile.
    cut: Cut,
    rewrite: Option<Rewrite>,
    wanted: Option<Window>,
    /// Nothing has played yet: the first cut is written into the set that plays.
    fresh: bool,
    /// Samples to play after a swap before the old set may be written: steps begun on it finish.
    hold: usize,
    /// The rewrite's budget left (negative: what the last block overspent).
    credit: i64,
}

impl Engine {
    /// Allocates and plans everything, and writes `window` of `response` (a slice per channel)
    /// into the set that plays, whole.
    pub fn new(response: &[Vec<f32>], capacity: usize, lanes: usize, window: Window) -> Self {
        let channels = response.len().clamp(1, 2);
        let stages = STAGES
            .iter()
            .filter(|(p, _)| capacity > 2 * *p)
            .map(|&(p, end)| Stage::new(p, end, capacity, channels, lanes))
            .collect();
        let mut e = Engine {
            channels,
            capacity,
            head: [vec![0.0; channels * HEAD], vec![0.0; channels * HEAD]],
            history: vec![vec![0.0; HEAD - 1 + CHUNK]; lanes],
            stages,
            current: 0,
            cut: Cut::from_energy(window, 0.0),
            rewrite: None,
            wanted: None,
            fresh: true,
            hold: 0,
            credit: 0,
        };
        e.begin(window);
        let mut unlimited = i64::MAX;
        e.work(response, &mut unlimited);
        e
    }

    /// The samples of response it holds room for.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// The cut that plays.
    pub fn cut(&self) -> Cut {
        self.cut
    }

    /// The window that will play once everything asked for is written.
    pub fn target(&self) -> Window {
        self.wanted
            .or(self.rewrite.map(|r| r.window))
            .unwrap_or(self.cut.window)
    }

    /// Whether a new cut is being written.
    pub fn rewriting(&self) -> bool {
        self.rewrite.is_some()
    }

    /// Asks for `window`: written now when nothing is, else after what is being written (only the
    /// newest window waits).
    pub fn request(&mut self, window: Window) {
        match self.rewrite {
            Some(r) => self.wanted = (window != r.window).then_some(window),
            None if window != self.cut.window => self.begin(window),
            None => {}
        }
    }

    fn begin(&mut self, window: Window) {
        self.rewrite = Some(Rewrite {
            window,
            cut: None,
            phase: Phase::Energy {
                channel: 0,
                at: 0,
                acc: 0.0,
                loudest: 0.0,
            },
        });
    }

    /// Writes as much more of the cut asked for as `frames` samples of playing pay for; when it is
    /// complete, it plays from the next sample. Whether a rewrite is still under way.
    pub fn advance(&mut self, response: &[Vec<f32>], frames: usize) -> bool {
        let pay = frames as i64 * UNITS_PER_SAMPLE;
        // Nothing banked beyond one block's pay: a long quiet does not buy a long block later.
        let mut credit = (self.credit + pay).min(pay);
        if self.rewrite.is_some() {
            self.work(response, &mut credit);
            self.credit = credit;
        } else {
            self.credit = 0;
        }
        self.rewrite.is_some()
    }

    /// The rewrite, one piece at a time while `credit` lasts (the last piece may overspend it).
    fn work(&mut self, response: &[Vec<f32>], credit: &mut i64) {
        while *credit > 0 {
            let Some(mut r) = self.rewrite else { return };
            let set = if self.fresh {
                self.current
            } else {
                1 - self.current
            };
            match r.phase {
                Phase::Energy {
                    channel,
                    at,
                    acc,
                    loudest,
                } => {
                    let take = r.window.take;
                    let to = (at + ENERGY_PIECE).min(take);
                    let acc = energy(&response[channel], &r.window, at..to, acc);
                    *credit -= (to - at).max(1) as i64;
                    r.phase = if to < take {
                        Phase::Energy {
                            channel,
                            at: to,
                            acc,
                            loudest,
                        }
                    } else if channel + 1 < self.channels {
                        Phase::Energy {
                            channel: channel + 1,
                            at: 0,
                            acc: 0.0,
                            loudest: loudest.max(acc),
                        }
                    } else {
                        r.cut = Some(Cut::from_energy(r.window, loudest.max(acc)));
                        Phase::Head
                    };
                }
                // The old set is not written while steps begun on it are under way.
                _ if !self.fresh && self.hold > 0 => return,
                Phase::Head => {
                    let cut = r.cut.expect("the gain first");
                    for (c, channel) in response.iter().enumerate().take(self.channels) {
                        let taps = &mut self.head[set][c * HEAD..(c + 1) * HEAD];
                        for (j, t) in taps.iter_mut().enumerate() {
                            *t = cut.tap(channel, HEAD - 1 - j);
                        }
                    }
                    *credit -= (HEAD * self.channels) as i64;
                    r.phase = Phase::Parts {
                        stage: 0,
                        channel: 0,
                        part: 0,
                    };
                }
                Phase::Parts {
                    stage,
                    channel,
                    part,
                } => {
                    let cut = r.cut.expect("the gain first");
                    if stage >= self.stages.len() {
                        self.finish(r, set);
                        continue;
                    }
                    let s = &mut self.stages[stage];
                    let reach = s.reached(cut.window.take);
                    r.phase = if part < reach {
                        s.write_part(set, channel, part, &response[channel], &cut);
                        *credit -= 2 * s.p as i64;
                        Phase::Parts {
                            stage,
                            channel,
                            part: part + 1,
                        }
                    } else if channel + 1 < self.channels {
                        Phase::Parts {
                            stage,
                            channel: channel + 1,
                            part: 0,
                        }
                    } else {
                        s.active[set] = reach;
                        Phase::Parts {
                            stage: stage + 1,
                            channel: 0,
                            part: 0,
                        }
                    };
                }
            }
            self.rewrite = Some(r);
        }
    }

    /// The rewrite is complete: it plays, and a window asked for meanwhile begins.
    fn finish(&mut self, r: Rewrite, set: usize) {
        self.current = set;
        self.cut = r.cut.expect("the gain first");
        self.rewrite = None;
        if !self.fresh {
            self.hold = LONGEST;
        }
        self.fresh = false;
        if let Some(w) = self.wanted.take()
            && w != self.cut.window
        {
            self.begin(w);
        }
    }

    /// `io` (one processing channel, lane `lane`, playing response channel `channel`) convolved,
    /// in place.
    pub fn process(&mut self, lane: usize, channel: usize, io: &mut [f32]) {
        let c = channel.min(self.channels - 1);
        let set = self.current;
        if lane == 0 {
            self.hold = self.hold.saturating_sub(io.len());
        }
        for chunk in io.chunks_mut(CHUNK) {
            let n = chunk.len();
            let mut x = [0.0f32; CHUNK];
            let mut y = [0.0f32; CHUNK];
            x[..n].copy_from_slice(chunk);
            // The head, directly: y[i] = sum of h[k] x[i - k] over k < HEAD, eight sums at once.
            let hist = &mut self.history[lane];
            hist[HEAD - 1..HEAD - 1 + n].copy_from_slice(&x[..n]);
            let taps = &self.head[set][c * HEAD..(c + 1) * HEAD];
            for (i, yi) in y[..n].iter_mut().enumerate() {
                let mut acc = [0.0f32; 8];
                for (h, v) in taps.chunks_exact(8).zip(hist[i..i + HEAD].chunks_exact(8)) {
                    for k in 0..8 {
                        acc[k] += h[k] * v[k];
                    }
                }
                *yi = ((acc[0] + acc[4]) + (acc[1] + acc[5]))
                    + ((acc[2] + acc[6]) + (acc[3] + acc[7]));
            }
            hist.copy_within(n..n + HEAD - 1, 0);
            for stage in &mut self.stages {
                stage.run(lane, c, set, &x[..n], &mut y[..n]);
            }
            chunk.copy_from_slice(&y[..n]);
        }
    }
}
