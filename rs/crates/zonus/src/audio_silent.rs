//! The stream the engine runs on while no audio device is open: a thread asks it for blocks at the
//! pace of a device and throws the sound away. Devices and plug-ins exist only in tracks built for
//! a rate and a block, and the engine takes a project over only in its callback, so without one no
//! editor opened, no parameter could be read and nothing followed an edit.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use zonus_io_api::{
    ActiveConfig, AudioCallback, AudioStream, DeviceId, IoError, IoResult, Latency, ProcessContext,
};

/// The block it asks for, 10.7 ms at 48 kHz: nobody hears its latency.
const FRAMES: u32 = 512;

/// A thread further behind than this (the computer slept) goes on from now instead of catching up.
const FAR_BEHIND: Duration = Duration::from_millis(500);

/// Now in nanoseconds, on the clock the MIDI ports stamp their events with.
pub type HostClock = Box<dyn Fn() -> u64 + Send>;

/// What the thread owns while it runs, handed back when it stops.
struct Pump {
    callback: Box<dyn AudioCallback>,
    clock: HostClock,
    rate: u32,
    /// Frames asked for so far.
    done: u64,
}

pub struct SilentStream {
    config: ActiveConfig,
    /// None while the thread has it.
    pump: Option<Pump>,
    thread: Option<(Sender<()>, JoinHandle<Pump>)>,
}

impl SilentStream {
    /// `callback` prepared for `rate`, two outputs and no input.
    pub fn open(mut callback: Box<dyn AudioCallback>, rate: u32, clock: HostClock) -> Self {
        let config = ActiveConfig {
            device: DeviceId(String::new()),
            sample_rate: rate,
            max_frames: FRAMES,
            input_channels: Vec::new(),
            output_channels: vec![0, 1],
            latency: Latency::default(),
        };
        callback.prepare(&config);
        Self {
            config,
            pump: Some(Pump {
                callback,
                clock,
                rate,
                done: 0,
            }),
            thread: None,
        }
    }
}

impl AudioStream for SilentStream {
    fn config(&self) -> ActiveConfig {
        self.config.clone()
    }

    fn start(&mut self) -> IoResult<()> {
        let Some(pump) = self.pump.take() else {
            return Ok(()); // running
        };
        let (quit, told) = channel();
        let thread = std::thread::Builder::new()
            .name("zonus silent audio".into())
            .spawn(move || run(pump, &told))
            .map_err(|e| IoError::Backend(e.to_string()))?;
        self.thread = Some((quit, thread));
        Ok(())
    }

    fn stop(&mut self) {
        if let Some((quit, thread)) = self.thread.take() {
            drop(quit);
            self.pump = thread.join().ok();
        }
    }
}

impl Drop for SilentStream {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run(mut pump: Pump, told: &Receiver<()>) -> Pump {
    let period = Duration::from_secs_f64(f64::from(FRAMES) / f64::from(pump.rate));
    let (mut left, mut right) = ([0.0f32; FRAMES as usize], [0.0f32; FRAMES as usize]);
    let mut due = Instant::now();
    loop {
        let outputs: &mut [&mut [f32]] = &mut [&mut left, &mut right];
        let now = (pump.clock)();
        let mut block = ProcessContext::new(&[], outputs, FRAMES as usize, pump.done, now, false);
        pump.callback.process(&mut block);
        pump.done += u64::from(FRAMES);
        due += period;
        let now = Instant::now();
        if now > due + FAR_BEHIND {
            due = now;
        }
        // The sender dropped is the stop.
        match told.recv_timeout(due.saturating_duration_since(now)) {
            Err(RecvTimeoutError::Timeout) => {}
            Ok(()) | Err(RecvTimeoutError::Disconnected) => return pump,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

    /// Counts its blocks and checks that the stream's clock runs on without a gap.
    struct Counts(Arc<AtomicU64>);

    impl AudioCallback for Counts {
        fn prepare(&mut self, config: &ActiveConfig) {
            assert_eq!((config.sample_rate, config.max_frames), (48_000, FRAMES));
        }
        fn process(&mut self, ctx: &mut ProcessContext<'_>) {
            assert_eq!((ctx.input_count(), ctx.output_count()), (0, 2));
            let blocks = self.0.fetch_add(1, SeqCst);
            assert_eq!(ctx.sample_time, blocks * u64::from(FRAMES));
        }
    }

    fn wait_for(blocks: &AtomicU64, more_than: u64) {
        let started = Instant::now();
        while blocks.load(SeqCst) <= more_than {
            assert!(started.elapsed().as_secs() < 10, "no blocks");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn it_asks_for_blocks_at_a_devices_pace_until_stopped_and_starts_again() {
        let blocks = Arc::new(AtomicU64::new(0));
        let mut s = SilentStream::open(
            Box::new(Counts(Arc::clone(&blocks))),
            48_000,
            Box::new(|| 0),
        );
        assert_eq!(blocks.load(SeqCst), 0, "nothing before the start");
        let started = Instant::now();
        s.start().unwrap();
        s.start().unwrap();
        wait_for(&blocks, 20);
        s.stop();
        let ran = started.elapsed().as_secs_f64();
        let n = blocks.load(SeqCst);
        // Never ahead of the time that passed; how far behind is the machine's load.
        let due = ran * 48_000.0 / f64::from(FRAMES) + 1.0;
        assert!(n as f64 <= due, "{n} blocks in {ran:.3} s");
        std::thread::sleep(Duration::from_millis(30));
        assert_eq!(blocks.load(SeqCst), n, "none after the stop");
        s.start().unwrap();
        wait_for(&blocks, n);
    }
}
