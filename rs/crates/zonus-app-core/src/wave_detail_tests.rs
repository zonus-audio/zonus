use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use zonus_media::source::AudioSource;

/// A streamed source: `index` as its sample, and how often it was read.
#[derive(Default)]
struct Ramp {
    reads: AtomicUsize,
}

const FRAMES: i64 = 10 * BLOCK + 100;

impl AudioSource for Ramp {
    fn channels(&self) -> usize {
        1
    }
    fn len(&self) -> usize {
        FRAMES as usize
    }
    fn sample(&self, _: usize, index: i64) -> f32 {
        index as f32
    }
    fn magnitude(&self, _: usize, start: i64, n: usize) -> f32 {
        (start + n as i64) as f32
    }
    fn read(&self, start: i64, dest: &mut [&mut [f32]]) {
        self.reads.fetch_add(1, Ordering::Relaxed);
        for (i, v) in dest[0].iter_mut().enumerate() {
            *v = (start + i as i64) as f32;
        }
    }
}

fn settle(d: &mut WaveDetail) {
    let until = Instant::now() + Duration::from_secs(10);
    while d.pending() {
        d.poll();
        assert!(Instant::now() < until, "the readers never finished");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn paint(d: &mut WaveDetail, src: &Arc<Ramp>, from: i64, to: i64) {
    let source: AudioSourcePtr = src.clone();
    d.begin_paint();
    d.want("a", &source, 1, FRAMES, [(from, to)].into_iter());
}

#[test]
fn a_block_is_read_once_and_a_scroll_reads_only_what_comes_into_view() {
    let (mut d, src) = (WaveDetail::default(), Arc::new(Ramp::default()));
    let reads = || src.reads.load(Ordering::Relaxed);
    paint(&mut d, &src, 10, BLOCK);
    let (mut mn, mut mx) = (f32::MAX, f32::MIN);
    settle(&mut d);
    assert_eq!(reads(), 2, "the block and the one after it");
    // Across the seam of two blocks.
    let m = d.of("a").unwrap();
    assert!(m.min_max(0, BLOCK - 5, BLOCK + 5, &mut mn, &mut mx));
    assert_eq!((mn, mx), ((BLOCK - 5) as f32, (BLOCK + 4) as f32));
    for _ in 0..5 {
        paint(&mut d, &src, 10, BLOCK);
        settle(&mut d);
    }
    assert_eq!(reads(), 2, "drawn again, not read again");
    paint(&mut d, &src, 20, BLOCK + 20);
    settle(&mut d);
    assert_eq!(reads(), 3, "the next one alone");
    // The source's last, shorter block.
    paint(&mut d, &src, FRAMES - 50, FRAMES);
    settle(&mut d);
    let m = d.of("a").unwrap();
    assert!(m.min_max(0, FRAMES - 1, FRAMES, &mut mn, &mut mx));
    assert_eq!(mx, (FRAMES - 1) as f32);
    assert!(!m.min_max(0, FRAMES - 1, FRAMES + 1, &mut mn, &mut mx));
}

#[test]
fn a_range_partly_here_is_refused_and_folds_nothing() {
    let (mut d, src) = (WaveDetail::default(), Arc::new(Ramp::default()));
    paint(&mut d, &src, 0, 10);
    settle(&mut d);
    let (mut mn, mut mx) = (0.0, 0.0);
    let m = d.of("a").unwrap();
    assert!(!m.min_max(0, 2 * BLOCK - 5, 2 * BLOCK + 5, &mut mn, &mut mx));
    assert_eq!((mn, mx), (0.0, 0.0));
}

#[test]
fn blocks_of_the_last_paint_stay_whatever_the_budget() {
    let (mut d, src) = (WaveDetail::default(), Arc::new(Ramp::default()));
    paint(&mut d, &src, 0, 10);
    settle(&mut d);
    paint(&mut d, &src, 5 * BLOCK, 5 * BLOCK + 10);
    settle(&mut d);
    d.let_go(0);
    let m = d.of("a").unwrap();
    let mut here: Vec<i64> = m.blocks.keys().copied().collect();
    here.sort_unstable();
    assert_eq!(
        here,
        [4, 5, 6],
        "the first paint's went, the last one's stayed"
    );
    assert_eq!(d.bytes, 3 * BLOCK as usize * 4);
}

#[test]
fn a_project_replaced_forgets_what_was_asked_for() {
    let (mut d, src) = (WaveDetail::default(), Arc::new(Ramp::default()));
    paint(&mut d, &src, 0, FRAMES);
    d.clear();
    assert!(!d.pending());
    std::thread::sleep(Duration::from_millis(20));
    assert!(!d.poll() && d.of("a").is_none());
}
