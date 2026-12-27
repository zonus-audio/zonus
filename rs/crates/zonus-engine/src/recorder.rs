//! One input stream to a WAV file without blocking the audio thread (the C++ `engine/Recorder`).
//!
//! The audio thread pushes interleaved frames into a lock-free ring (`RecorderInput`); a shared
//! disk thread (`DiskThread`) drains every ring into its file. The file is opened on the message
//! thread and closed by the disk thread once the audio side is gone and the ring is empty, which is
//! what `Recorder::finalize` waits for. A full ring drops the block rather than wait and counts what it dropped.

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use zonus_wav::{SampleFormat, WavSpec, WavWriter};

use zonus_media::peaks::RecordPeaks;

use crate::types::MAX_TRACK_CHANNELS;

/// Frames between the audio thread and the disk: 32k, as C++'s FIFO.
pub const FIFO_FRAMES: usize = 32768;

/// What a take's file reports when it is closed.
#[derive(Debug, Default)]
struct JobState {
    done: Mutex<Option<Result<u64, String>>>,
    finished: Condvar,
    dropped_frames: AtomicU64,
}

struct Job {
    consumer: rtrb::Consumer<f32>,
    writer: WavWriter<BufWriter<File>>,
    state: Arc<JobState>,
}

/// The thread every recorder's ring drains on (C++'s shared `TimeSliceThread`). Dropping it closes
/// every file still open.
pub struct DiskThread {
    jobs: Sender<Job>,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl DiskThread {
    pub fn start() -> Self {
        let (tx, rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&stop);
        let handle = std::thread::Builder::new()
            .name("zonus-record-disk".into())
            .spawn(move || run(rx, flag))
            .expect("the record disk thread starts");
        Self {
            jobs: tx,
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for DiskThread {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn drain(job: &mut Job) -> Result<(), String> {
    let n = job.consumer.slots();
    if n == 0 {
        return Ok(());
    }
    let chunk = job.consumer.read_chunk(n).map_err(|e| e.to_string())?;
    let (a, b) = chunk.as_slices();
    // Whole frames on both sides: the ring holds a multiple of `channels` and every write is one.
    let res = job
        .writer
        .write_interleaved(a)
        .and_then(|_| job.writer.write_interleaved(b));
    chunk.commit_all();
    res.map_err(|e| e.to_string())
}

fn close(job: Job, failed: Option<String>) {
    let Job { writer, state, .. } = job;
    let frames = writer.frames_written();
    let res = match (failed, writer.finalize()) {
        (Some(e), _) => Err(e),
        (None, Ok(_)) => Ok(frames),
        (None, Err(e)) => Err(e.to_string()),
    };
    *state.done.lock().unwrap() = Some(res);
    state.finished.notify_all();
}

fn run(rx: Receiver<Job>, stop: Arc<AtomicBool>) {
    let mut jobs: Vec<(Job, Option<String>)> = Vec::new();
    loop {
        loop {
            match rx.try_recv() {
                Ok(j) => jobs.push((j, None)),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => break,
            }
        }
        let stopping = stop.load(Ordering::Acquire);
        let mut i = 0;
        while i < jobs.len() {
            let (job, failed) = &mut jobs[i];
            // Read whether the audio side is gone BEFORE draining: anything it wrote before going
            // is then in this drain, and nothing can arrive after it.
            let gone = job.consumer.is_abandoned();
            if failed.is_none()
                && let Err(e) = drain(job)
            {
                *failed = Some(e);
            }
            if gone || stopping {
                let (job, failed) = jobs.swap_remove(i);
                close(job, failed);
            } else {
                i += 1;
            }
        }
        if stopping {
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The audio thread's end of a take: its ring and its waveform trail.
pub struct RecorderInput {
    producer: rtrb::Producer<f32>,
    channels: usize,
    peaks: Arc<RecordPeaks>,
    state: Arc<JobState>,
}

impl RecorderInput {
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Audio thread: one block, `channels[..self.channels()]` used, each `n` long. Drops the block
    /// when the ring is full, and counts it.
    pub fn write(&mut self, channels: &[&[f32]], n: usize) {
        let ch = self.channels;
        if channels.len() < ch {
            return;
        }
        match self.producer.write_chunk_uninit(n * ch) {
            Ok(chunk) => {
                let it = (0..n).flat_map(|i| channels[..ch].iter().map(move |c| c[i]));
                chunk.fill_from_iter(it);
            }
            Err(_) => {
                self.state
                    .dropped_frames
                    .fetch_add(n as u64, Ordering::Relaxed);
            }
        }
        // The same block into the trail, so the waveform cannot drift from what was written.
        self.peaks.push(&channels[..ch]);
    }
}

/// The message thread's end of a take.
pub struct Recorder {
    file: PathBuf,
    channels: usize,
    state: Arc<JobState>,
    peaks: Arc<RecordPeaks>,
}

impl Recorder {
    /// Message thread: open `file` (replacing one there) at `bit_depth` (16, 24, else 32-bit
    /// float), hand its ring to `disk`, and return both ends.
    pub fn start(
        disk: &DiskThread,
        file: &Path,
        sample_rate: f64,
        channels: usize,
        bit_depth: u16,
    ) -> Result<(Recorder, RecorderInput), String> {
        let channels = channels.clamp(1, MAX_TRACK_CHANNELS as usize);
        let _ = std::fs::remove_file(file);
        let format = match bit_depth {
            16 => SampleFormat::Int16,
            24 => SampleFormat::Int24,
            _ => SampleFormat::Float32,
        };
        let spec = WavSpec {
            channels: channels as u16,
            sample_rate: sample_rate.round() as u32,
            format,
        };
        let writer = WavWriter::create(file, spec, None).map_err(|e| e.to_string())?;
        let (producer, consumer) = rtrb::RingBuffer::new(FIFO_FRAMES * channels);
        let state = Arc::new(JobState::default());
        disk.jobs
            .send(Job {
                consumer,
                writer,
                state: Arc::clone(&state),
            })
            .map_err(|_| "the record disk thread has stopped".to_string())?;
        let peaks = Arc::new(RecordPeaks::default());
        let shared = Arc::clone(&peaks);
        Ok((
            Recorder {
                file: file.to_path_buf(),
                channels,
                state: Arc::clone(&state),
                peaks: shared,
            },
            RecorderInput {
                producer,
                channels,
                peaks,
                state,
            },
        ))
    }

    pub fn file(&self) -> &Path {
        &self.file
    }
    pub fn channels(&self) -> usize {
        self.channels
    }
    /// The take's waveform as it arrives.
    pub fn peaks(&self) -> &Arc<RecordPeaks> {
        &self.peaks
    }
    /// Frames the ring had no room for.
    pub fn dropped_frames(&self) -> u64 {
        self.state.dropped_frames.load(Ordering::Relaxed)
    }

    /// Message thread, once the `RecorderInput` is dropped: waits for the ring to reach the disk and
    /// the file to close, and returns how many frames it holds.
    pub fn finalize(self) -> Result<u64, String> {
        let mut done = self.state.done.lock().unwrap();
        while done.is_none() {
            done = self.state.finished.wait(done).unwrap();
        }
        done.take().unwrap()
    }
}
