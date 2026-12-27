//! The audio behind a waveform zoomed finer than its summary, read off the GUI thread.
//!
//! Reading a streamed media goes to its file, and converts it when its rate is not the engine's:
//! some 25 ms for four seconds, for every clip on screen, on every redraw. So a paint never reads.
//! It asks for the blocks its columns need ([`WaveDetail::want`]), draws the ones that are here and
//! the summary where they are not; two threads read what is missing, and [`WaveDetail::poll`] says
//! when to draw again. A scroll then reads only what comes into view, the next block on either side
//! already asked for.
//!
//! What no paint asks for any more is not read, and is let go once the blocks held pass
//! [`BUDGET`]. Blocks of the last paint are never let go: a view that needs more than the budget
//! would otherwise read in circles.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;

use zonus_media::source::AudioSourcePtr;

/// A block's frames: 1.4 s at 48 kHz, about 10 ms to read and convert.
const BLOCK: i64 = 1 << 16;
/// The bytes of blocks kept beside those on screen.
const BUDGET: usize = 128 << 20;
const READERS: usize = 2;

/// A media's block: its name and which.
type Key = (String, i64);
/// Planar audio, a `Vec` per channel.
type Audio = Vec<Vec<f32>>;

struct Job {
    source: AudioSourcePtr,
    channels: usize,
    frames: i64,
    /// The last paint that asked for it.
    paint: u64,
    /// Under a column, not merely beside one.
    on_screen: bool,
}

#[derive(Default)]
struct State {
    queue: HashMap<Key, Job>,
    in_hand: HashSet<Key>,
    done: Vec<(Key, Audio)>,
    paint: u64,
    /// Moves when everything is forgotten: a block read for before is dropped.
    epoch: u64,
    stop: bool,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    wake: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

struct Block {
    audio: Audio,
    /// The last paint that asked for it.
    paint: u64,
}

/// The blocks of one media that are here.
#[derive(Default)]
pub struct MediaDetail {
    frames: i64,
    channels: usize,
    blocks: HashMap<i64, Block>,
}

impl MediaDetail {
    /// Folds the min and max of source `i0..i1` on channel `ch` into `mn` and `mx`; false, and
    /// nothing folded, unless all of it is here.
    pub fn min_max(&self, ch: usize, i0: i64, i1: i64, mn: &mut f32, mx: &mut f32) -> bool {
        if i1 <= i0 || i0 < 0 || i1 > self.frames || ch >= self.channels {
            return false;
        }
        let (mut lo, mut hi) = (*mn, *mx);
        for index in blocks_of(i0, i1) {
            let Some(b) = self.blocks.get(&index) else {
                return false;
            };
            let first = index * BLOCK;
            let (a, z) = ((i0 - first).max(0), (i1 - first).min(BLOCK));
            for &v in &b.audio[ch][a as usize..z as usize] {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
        (*mn, *mx) = (lo, hi);
        true
    }
}

/// The blocks source `i0..i1` (not empty) lies in.
fn blocks_of(i0: i64, i1: i64) -> std::ops::RangeInclusive<i64> {
    i0.div_euclid(BLOCK)..=(i1 - 1).div_euclid(BLOCK)
}

#[derive(Default)]
pub struct WaveDetail {
    media: HashMap<String, MediaDetail>,
    bytes: usize,
    paint: u64,
    shared: Arc<Shared>,
    /// Started by the first block asked for.
    readers: Vec<JoinHandle<()>>,
}

impl WaveDetail {
    /// A paint begins: what the one before it did not ask for may go.
    pub fn begin_paint(&mut self) {
        self.let_go(BUDGET);
        self.paint += 1;
        self.shared.lock().paint = self.paint;
    }

    fn let_go(&mut self, budget: usize) {
        if self.bytes <= budget {
            return;
        }
        let mut old: Vec<(u64, String, i64)> = (self.media.iter())
            .flat_map(|(name, m)| m.blocks.iter().map(move |(i, b)| (b.paint, name, *i)))
            .filter(|(paint, ..)| *paint < self.paint)
            .map(|(paint, name, i)| (paint, name.clone(), i))
            .collect();
        old.sort_unstable();
        for (_, name, index) in old {
            if self.bytes <= budget {
                break;
            }
            if let Some(b) = (self.media.get_mut(&name)).and_then(|m| m.blocks.remove(&index)) {
                self.bytes -= bytes_of(&b.audio);
            }
        }
    }

    /// Asks for the blocks of `name` (`frames` long) that the source ranges `spans` lie in, and for
    /// the one on either side of them.
    pub fn want(
        &mut self,
        name: &str,
        source: &AudioSourcePtr,
        channels: usize,
        frames: i64,
        spans: impl Iterator<Item = (i64, i64)>,
    ) {
        let on_screen: BTreeSet<i64> = spans
            .map(|(i0, i1)| (i0.max(0), i1.min(frames)))
            .filter(|(i0, i1)| i1 > i0)
            .flat_map(|(i0, i1)| blocks_of(i0, i1))
            .collect();
        let (Some(&first), Some(&last)) = (on_screen.first(), on_screen.last()) else {
            return;
        };
        if let Some(m) = self.media.get(name)
            && (m.frames != frames || m.channels != channels)
        {
            // Another file under the name, or another rate.
            self.bytes -= m.blocks.values().map(|b| bytes_of(&b.audio)).sum::<usize>();
            self.media.remove(name);
        }
        let m = (self.media.entry(name.to_string())).or_insert_with(|| MediaDetail {
            frames,
            channels,
            blocks: HashMap::new(),
        });
        let beside = [first - 1, last + 1]
            .into_iter()
            .filter(|i| (0..frames).contains(&(i * BLOCK)))
            .map(|i| (i, false));
        let mut missing = Vec::new();
        for (index, on_screen) in on_screen.iter().map(|i| (*i, true)).chain(beside) {
            match m.blocks.get_mut(&index) {
                Some(b) => b.paint = self.paint,
                None => missing.push((index, on_screen)),
            }
        }
        if missing.is_empty() {
            return;
        }
        {
            let mut st = self.shared.lock();
            for (index, on_screen) in missing {
                let key = (name.to_string(), index);
                if st.in_hand.contains(&key) || st.done.iter().any(|(k, _)| *k == key) {
                    continue;
                }
                // Two clips may show one media: under a column of either is on screen.
                let on_screen = on_screen
                    || (st.queue.get(&key)).is_some_and(|j| j.on_screen && j.paint == self.paint);
                st.queue.insert(
                    key,
                    Job {
                        source: AudioSourcePtr::clone(source),
                        channels,
                        frames,
                        paint: self.paint,
                        on_screen,
                    },
                );
            }
        }
        self.shared.wake.notify_all();
        while self.readers.len() < READERS {
            let shared = Arc::clone(&self.shared);
            let reader = std::thread::Builder::new()
                .name("zonus waveform detail".into())
                .spawn(move || read_blocks(&shared));
            match reader {
                Ok(r) => self.readers.push(r),
                Err(_) => break, // the summary stays drawn
            }
        }
    }

    /// The blocks of `name` that are here.
    pub fn of(&self, name: &str) -> Option<&MediaDetail> {
        self.media.get(name)
    }

    /// Takes what was read since the last call; whether there was anything (draw again).
    pub fn poll(&mut self) -> bool {
        let done = std::mem::take(&mut self.shared.lock().done);
        let any = !done.is_empty();
        for ((name, index), audio) in done {
            // As long as when it was asked for: a file replaced meanwhile asks again.
            let fits = |m: &&mut MediaDetail| {
                audio.len() == m.channels
                    && audio
                        .iter()
                        .all(|c| c.len() as i64 == block_len(index, m.frames))
            };
            if let Some(m) = self.media.get_mut(&name).filter(fits) {
                self.bytes += bytes_of(&audio);
                let paint = self.paint;
                if let Some(old) = m.blocks.insert(index, Block { audio, paint }) {
                    self.bytes -= bytes_of(&old.audio);
                }
            }
        }
        any
    }

    /// Blocks are being read, or wait to be, or to be taken.
    pub fn pending(&self) -> bool {
        let st = self.shared.lock();
        !(st.queue.is_empty() && st.in_hand.is_empty() && st.done.is_empty())
    }

    /// Another project, or another rate: nothing held or asked for counts any more.
    pub fn clear(&mut self) {
        self.media.clear();
        self.bytes = 0;
        let mut st = self.shared.lock();
        st.epoch += 1;
        st.queue.clear();
        st.in_hand.clear();
        st.done.clear();
    }
}

impl Drop for WaveDetail {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.wake.notify_all();
        for r in self.readers.drain(..) {
            let _ = r.join();
        }
    }
}

fn bytes_of(audio: &Audio) -> usize {
    audio.iter().map(|c| c.len() * size_of::<f32>()).sum()
}

fn block_len(index: i64, frames: i64) -> i64 {
    (frames - index * BLOCK).clamp(0, BLOCK)
}

/// A reader: the newest paint's blocks first, those on screen before those beside it.
fn read_blocks(shared: &Shared) {
    let mut st = shared.lock();
    while !st.stop {
        // Scrolled past before it was read. The paint now running may not have come to it yet.
        let paint = st.paint;
        st.queue.retain(|_, j| j.paint + 1 >= paint);
        let next = (st.queue.iter())
            .max_by_key(|(_, j)| (j.on_screen, j.paint))
            .map(|(k, _)| k.clone());
        let Some((key, job)) = next.and_then(|k| st.queue.remove_entry(&k)) else {
            st = shared.wake.wait(st).unwrap_or_else(|e| e.into_inner());
            continue;
        };
        st.in_hand.insert(key.clone());
        let epoch = st.epoch;
        drop(st);
        let len = block_len(key.1, job.frames) as usize;
        let mut audio = vec![vec![0.0f32; len]; job.channels];
        let mut dest: Vec<&mut [f32]> = audio.iter_mut().map(Vec::as_mut_slice).collect();
        job.source.read_offline(key.1 * BLOCK, &mut dest);
        drop(job);
        st = shared.lock();
        if st.epoch == epoch {
            st.in_hand.remove(&key);
            st.done.push((key, audio));
        }
    }
}

#[cfg(test)]
#[path = "wave_detail_tests.rs"]
mod tests;
