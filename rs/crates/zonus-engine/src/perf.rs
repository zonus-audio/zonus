//! What the performance panel reads: the block against
//! its deadline, each thread that takes part in a block, each track's task and each device's
//! `process` call. The audio threads only add to atomics (`Span`), which the message thread takes
//! and resets on its 4 Hz tick (`PerfShared::snapshot`); nothing here allocates, locks or blocks on
//! an audio thread. The per-track, per-device and per-thread figures are measured only while
//! someone asks (`set_enabled`: the panel is open); the block's own time always is, as the status
//! bar's meter needs it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};

use arc_swap::ArcSwap;
use zonus_box::Uuid;

use crate::track::Track;

/// The most threads the figures are kept for: the device's and its workers below
/// `AHEAD_THREAD_BASE`, the render-ahead side's from it.
pub const MAX_THREADS: usize = 64;

/// The render-ahead side's first thread index (`ahead_runner.rs`): its own, then its workers.
pub const AHEAD_THREAD_BASE: usize = MAX_THREADS / 2;

/// Durations added on an audio thread: their sum, the worst, how many.
#[derive(Debug, Default)]
pub struct Span {
    sum_ns: AtomicU64,
    worst_ns: AtomicU64,
    count: AtomicU64,
}

impl Span {
    pub(crate) fn add(&self, ns: u64) {
        self.sum_ns.fetch_add(ns, Ordering::Relaxed);
        self.worst_ns.fetch_max(ns, Ordering::Relaxed);
        self.count.fetch_add(1, Ordering::Relaxed);
    }

    /// What was added since the last take, and back to nothing. A sample added between the three
    /// swaps lands half in this reading and half in the next: a display figure, not an account.
    pub fn take(&self) -> SpanReading {
        SpanReading {
            sum_ns: self.sum_ns.swap(0, Ordering::Relaxed),
            worst_ns: self.worst_ns.swap(0, Ordering::Relaxed),
            count: self.count.swap(0, Ordering::Relaxed),
        }
    }
}

/// A `Span` as taken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpanReading {
    pub sum_ns: u64,
    pub worst_ns: u64,
    pub count: u64,
}

impl SpanReading {
    pub fn average_ns(&self) -> u64 {
        self.sum_ns.checked_div(self.count).unwrap_or(0)
    }
}

/// One device's `process` calls.
#[derive(Debug, Default)]
pub struct DevicePerf {
    pub(crate) process: Span,
}

/// One track's task: its whole share of a block (inputs pulled, clips, chain, fader).
#[derive(Debug, Default)]
pub struct TrackPerf {
    pub(crate) task: Span,
    /// This block's, for the critical path.
    pub(crate) last_ns: AtomicU64,
    /// Its chain is rendered ahead, the blocks its ring
    /// held past the one last played, and the blocks that were not ready in time.
    pub(crate) ahead: AtomicBool,
    pub(crate) ahead_fill: AtomicU32,
    pub(crate) late: AtomicU64,
}

/// What became of a worker's join of the stream's real-time context.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RealtimeState {
    /// Not a worker, or not started yet.
    Unknown,
    Joined,
    Refused,
    /// The stream offers none (on this platform).
    NotOffered,
}

/// One thread taking part in blocks: 0 is the device's, 1.. the workers.
#[derive(Debug, Default)]
pub struct ThreadPerf {
    /// Per block, the time it spent running tasks.
    pub(crate) busy: Span,
    /// Per block, the CPU time its own clock counted over its tasks (0 where unmeasured): less
    /// than `busy` when the OS took the thread off its core in the middle of one.
    pub(crate) cpu: Span,
    pub(crate) tasks: AtomicU64,
    /// Steps of another task's chain it ran (P-2's shared branches).
    pub(crate) shared_steps: AtomicU64,
    realtime: AtomicU8,
}

impl ThreadPerf {
    pub(crate) fn set_realtime(&self, s: RealtimeState) {
        self.realtime.store(s as u8, Ordering::Relaxed);
    }
    fn realtime(&self) -> RealtimeState {
        match self.realtime.load(Ordering::Relaxed) {
            1 => RealtimeState::Joined,
            2 => RealtimeState::Refused,
            3 => RealtimeState::NotOffered,
            _ => RealtimeState::Unknown,
        }
    }
}

/// Who is measured: per track, its task's figures and its devices'.
#[derive(Debug, Default)]
pub struct PerfLayout {
    pub tracks: Vec<TrackLayout>,
}

#[derive(Debug)]
pub struct TrackLayout {
    pub box_id: Uuid,
    pub master: bool,
    pub perf: Arc<TrackPerf>,
    pub devices: Vec<DeviceLayout>,
}

#[derive(Debug)]
pub struct DeviceLayout {
    pub box_id: Uuid,
    pub name: String,
    pub latency: u32,
    pub perf: Arc<DevicePerf>,
}

impl PerfLayout {
    /// The tracks' and their devices' figures, as `tracks` hold them. Allocates: message thread.
    pub fn of(tracks: &[Track]) -> Self {
        Self {
            tracks: tracks
                .iter()
                .filter(|t| !t.is_vca())
                .map(|t| TrackLayout {
                    box_id: t.box_id(),
                    master: t.is_master(),
                    perf: Arc::clone(t.perf()),
                    devices: (0..t.num_fx_trees())
                        .filter_map(|k| t.fx_tree_graph(k))
                        .flat_map(|g| g.slots.iter())
                        .map(|s| DeviceLayout {
                            box_id: s.box_id,
                            name: s.info.name.clone(),
                            latency: s.info.latency,
                            perf: Arc::clone(&s.perf),
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

/// Everything the panel reads, shared by the engine's threads and the message thread.
#[derive(Debug)]
pub struct PerfShared {
    enabled: AtomicBool,
    /// The callback's time per block, always measured.
    pub(crate) block: Span,
    /// The last block's own length, in ns: the deadline.
    pub(crate) deadline_ns: AtomicU64,
    /// Per block: the tracks' phase on the wall clock, the work its tasks did in all, and the
    /// longest chain of dependent tasks.
    pub(crate) tracks_phase: Span,
    pub(crate) work: Span,
    pub(crate) critical: Span,
    pub(crate) threads: [ThreadPerf; MAX_THREADS],
    thread_count: AtomicUsize,
    /// The render-ahead side's threads, from `AHEAD_THREAD_BASE`; 0 without one.
    ahead_thread_count: AtomicUsize,
    layout: ArcSwap<PerfLayout>,
}

impl Default for PerfShared {
    fn default() -> Self {
        Self {
            enabled: AtomicBool::new(false),
            block: Span::default(),
            deadline_ns: AtomicU64::new(0),
            tracks_phase: Span::default(),
            work: Span::default(),
            critical: Span::default(),
            threads: std::array::from_fn(|_| ThreadPerf::default()),
            thread_count: AtomicUsize::new(1),
            ahead_thread_count: AtomicUsize::new(0),
            layout: ArcSwap::from_pointee(PerfLayout::default()),
        }
    }
}

impl PerfShared {
    /// Whether the tracks, devices and threads are measured (the panel is open). Any thread.
    pub fn set_enabled(&self, on: bool) {
        self.enabled.store(on, Ordering::Relaxed);
    }
    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }
    pub(crate) fn set_thread_count(&self, n: usize) {
        self.thread_count
            .store(n.clamp(1, AHEAD_THREAD_BASE), Ordering::Relaxed);
    }
    pub(crate) fn set_ahead_thread_count(&self, n: usize) {
        self.ahead_thread_count
            .store(n.min(MAX_THREADS - AHEAD_THREAD_BASE), Ordering::Relaxed);
    }
    /// Thread `index`'s share of one block: `busy` ns of tasks, `tasks` of them, its CPU clock
    /// read `cpu0` when it started.
    pub(crate) fn note_thread(&self, index: usize, busy: u64, cpu0: u64, tasks: u64) {
        let Some(t) = self.threads.get(index) else {
            return;
        };
        t.busy.add(busy);
        let cpu1 = thread_cpu_ns();
        if cpu0 > 0 && cpu1 >= cpu0 {
            t.cpu.add(cpu1 - cpu0);
        }
        t.tasks.fetch_add(tasks, Ordering::Relaxed);
    }
    /// Thread `index`'s share of one block, as the task board counted it (`task_board.rs`):
    /// `busy` ns of tasks and chain steps, `cpu` ns its own clock counted over its tasks, `tasks`
    /// of them and `steps` of other tasks' chains.
    pub(crate) fn note_share(&self, index: usize, busy: u64, cpu: u64, tasks: u64, steps: u64) {
        let Some(t) = self.threads.get(index) else {
            return;
        };
        t.busy.add(busy);
        t.cpu.add(cpu);
        t.tasks.fetch_add(tasks, Ordering::Relaxed);
        t.shared_steps.fetch_add(steps, Ordering::Relaxed);
    }
    pub(crate) fn publish_layout(&self, layout: PerfLayout) {
        self.layout.store(Arc::new(layout));
    }

    /// The figures since the last snapshot, and every counter back to nothing. Message thread.
    pub fn snapshot(&self) -> PerfSnapshot {
        let layout = self.layout.load_full();
        let reading = |i: usize| {
            let t = &self.threads[i];
            ThreadReading {
                busy: t.busy.take(),
                cpu: t.cpu.take(),
                tasks: t.tasks.swap(0, Ordering::Relaxed),
                shared_steps: t.shared_steps.swap(0, Ordering::Relaxed),
                realtime: t.realtime(),
            }
        };
        let threads = (0..self.thread_count.load(Ordering::Relaxed))
            .map(reading)
            .collect();
        let ahead = self.ahead_thread_count.load(Ordering::Relaxed);
        let ahead_threads = (AHEAD_THREAD_BASE..AHEAD_THREAD_BASE + ahead)
            .map(reading)
            .collect();
        PerfSnapshot {
            block: self.block.take(),
            deadline_ns: self.deadline_ns.load(Ordering::Relaxed),
            tracks_phase: self.tracks_phase.take(),
            work: self.work.take(),
            critical: self.critical.take(),
            threads,
            ahead_threads,
            tracks: layout
                .tracks
                .iter()
                .map(|t| TrackReading {
                    box_id: t.box_id,
                    master: t.master,
                    task: t.perf.task.take(),
                    ahead: t.perf.ahead.load(Ordering::Relaxed),
                    ahead_fill: t.perf.ahead_fill.load(Ordering::Relaxed),
                    late: t.perf.late.swap(0, Ordering::Relaxed),
                    devices: t
                        .devices
                        .iter()
                        .map(|d| DeviceReading {
                            box_id: d.box_id,
                            name: d.name.clone(),
                            latency: d.latency,
                            process: d.perf.process.take(),
                        })
                        .collect(),
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PerfSnapshot {
    pub block: SpanReading,
    pub deadline_ns: u64,
    pub tracks_phase: SpanReading,
    pub work: SpanReading,
    pub critical: SpanReading,
    pub threads: Vec<ThreadReading>,
    /// The render-ahead side's, its own first (none without one).
    pub ahead_threads: Vec<ThreadReading>,
    pub tracks: Vec<TrackReading>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThreadReading {
    pub busy: SpanReading,
    pub cpu: SpanReading,
    pub tasks: u64,
    pub shared_steps: u64,
    pub realtime: RealtimeState,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrackReading {
    pub box_id: Uuid,
    pub master: bool,
    /// Its whole share of the blocks, wherever its chain ran.
    pub task: SpanReading,
    /// Its chain is rendered ahead now; how many blocks its ring held past the one played; how
    /// many blocks were not ready in time since the last reading.
    pub ahead: bool,
    pub ahead_fill: u32,
    pub late: u64,
    pub devices: Vec<DeviceReading>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeviceReading {
    pub box_id: Uuid,
    pub name: String,
    pub latency: u32,
    pub process: SpanReading,
}

/// The calling thread's CPU time in ns, by its own clock; 0 where there is none to read.
pub(crate) fn thread_cpu_ns() -> u64 {
    #[cfg(unix)]
    {
        let mut ts = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: a valid out-pointer; CLOCK_THREAD_CPUTIME_ID is the calling thread's.
        if unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) } == 0 {
            return ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64;
        }
    }
    0
}

/// Nanoseconds of a duration, saturated.
pub(crate) fn ns(d: std::time::Duration) -> u64 {
    u64::try_from(d.as_nanos()).unwrap_or(u64::MAX)
}

/// The process's memory as the OS counts it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProcessMemory {
    /// What the OS charges the process (macOS's physical footprint, what Activity Monitor shows;
    /// the resident size elsewhere).
    pub footprint: u64,
    pub resident: u64,
    /// The footprint's (or resident size's) highest so far.
    pub peak: u64,
}

/// This process's memory; none where it cannot be read. Message thread (a system call).
pub fn process_memory() -> Option<ProcessMemory> {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: an all-zero rusage_info_v4 is a valid value to be written over.
        let mut info: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
        // SAFETY: this process's id, the V4 flavour and a buffer of its size.
        let ok = unsafe {
            libc::proc_pid_rusage(
                libc::getpid(),
                libc::RUSAGE_INFO_V4,
                (&mut info as *mut libc::rusage_info_v4).cast(),
            )
        } == 0;
        ok.then_some(ProcessMemory {
            footprint: info.ri_phys_footprint,
            resident: info.ri_resident_size,
            peak: info.ri_lifetime_max_phys_footprint,
        })
    }
    #[cfg(target_os = "linux")]
    {
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let kb = |key: &str| {
            status
                .lines()
                .find_map(|l| l.strip_prefix(key))
                .and_then(|v| v.split_whitespace().next()?.parse::<u64>().ok())
                .map(|k| k * 1024)
        };
        let resident = kb("VmRSS:")?;
        Some(ProcessMemory {
            footprint: resident,
            resident,
            peak: kb("VmHWM:").unwrap_or(resident),
        })
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
        };
        use windows_sys::Win32::System::Threading::GetCurrentProcess;

        let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        let mut info = PROCESS_MEMORY_COUNTERS {
            cb: size,
            ..Default::default()
        };
        // SAFETY: this process's pseudo handle and a buffer of the size given.
        let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut info, size) } != 0;
        ok.then_some(ProcessMemory {
            footprint: info.WorkingSetSize as u64,
            resident: info.WorkingSetSize as u64,
            peak: info.PeakWorkingSetSize as u64,
        })
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    {
        None
    }
}
