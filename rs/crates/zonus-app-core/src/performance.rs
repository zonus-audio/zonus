//! The performance panel's model: the engine's figures
//! (`zonus_engine::perf::PerfSnapshot`, taken on a 4 Hz tick) turned into what the panel shows --
//! shares of the deadline, the tracks and their devices worst first, the threads, the critical path
//! and what it means, and a minute of history. Pure: the interval, the device and the names are
//! handed in.

use std::collections::VecDeque;

use zonus_box::Uuid;
use zonus_engine::perf::{PerfSnapshot, RealtimeState, SpanReading};

/// How many ticks of history are kept: a minute at 4 Hz.
pub const HISTORY_TICKS: usize = 240;
/// How many ticks the "worst of the last 10 s" covers.
const RECENT_TICKS: usize = 40;

/// The device as it runs, for the deadline line.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DeviceFacts {
    pub sample_rate: u32,
    pub buffer: u32,
    /// The round trip the driver reports, in samples.
    pub latency: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PerformanceView {
    /// The callback's share of the wall clock since the last tick (the status bar's meter).
    pub load_pct: f32,
    /// The worst block since the last tick, and over the last 10 s, as shares of the deadline.
    pub worst_pct: f32,
    pub worst_recent_pct: f32,
    pub xruns: u64,
    /// Rate, buffer, period and latency, in words.
    pub device: String,
    /// The worst block per tick, oldest first, as shares of the deadline.
    pub history: Vec<f32>,
    pub threads: Vec<ThreadRow>,
    /// The block's work and its critical path, average shares of the deadline.
    pub work_pct: f32,
    pub critical_pct: f32,
    /// What the figures say to do, when they say anything.
    pub note: Option<String>,
    pub tracks: Vec<TrackRow>,
    /// Whether anything was measured beyond the block (the panel's figures arrive a tick late).
    pub measured: bool,
    /// The interface, the disk and the background work (`performance_other`), the app's to fill.
    pub other: Vec<crate::performance_other::OtherRow>,
    /// The memory (`performance_memory`), the app's to fill.
    pub memory: Vec<crate::performance_memory::MemoryRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ThreadRow {
    pub name: String,
    /// Its tasks' share of the wall clock, and its worst block's tasks as a share of the deadline.
    pub busy_pct: f32,
    pub worst_pct: f32,
    /// What its own CPU clock counted while it took part, as a share of the wall clock.
    pub cpu_pct: f32,
    pub tasks_per_block: f32,
    /// Steps of other tracks' chains it ran a block (their parallel branches).
    pub shared_per_block: f32,
    pub realtime: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TrackRow {
    pub box_id: Uuid,
    pub name: String,
    pub average_ms: f32,
    pub worst_ms: f32,
    /// Its worst task as a share of the deadline.
    pub worst_pct: f32,
    /// Its average task as a share of the deadline: its CPU load, as the meter counts the
    /// callback's (one core's time over the block's length).
    pub average_pct: f32,
    /// Its chain rendered ahead, the blocks ready past
    /// the one played, and the blocks that were not ready in time since the last tick.
    pub ahead: bool,
    pub ready_blocks: u32,
    pub late: u64,
    pub devices: Vec<DeviceRow>,
}

impl TrackRow {
    /// Where its chain runs, in words: "live", or "ahead, 18 blocks ready", with the late blocks
    /// when there were any.
    pub fn where_words(&self) -> String {
        let mut s = if self.ahead {
            format!("ahead, {} blocks ready", self.ready_blocks)
        } else {
            "live".to_string()
        };
        if self.late > 0 {
            s.push_str(&format!(", {} late", self.late));
        }
        s
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeviceRow {
    pub box_id: Uuid,
    pub name: String,
    pub average_ms: f32,
    pub worst_ms: f32,
    /// Its average `process` as a share of the deadline: its CPU load, as the track's is counted.
    pub block_pct: f32,
    /// Its share of its track's average.
    pub share_pct: f32,
    pub latency: u32,
}

/// The panel's state between ticks: the history.
#[derive(Debug, Default)]
pub struct PerformanceModel {
    history: VecDeque<f32>,
}

fn pct(part: u64, whole: u64) -> f32 {
    if whole == 0 {
        0.0
    } else {
        (part as f64 * 100.0 / whole as f64) as f32
    }
}

fn ms(ns: u64) -> f32 {
    (ns as f64 / 1.0e6) as f32
}

fn realtime_words(index: usize, s: RealtimeState) -> &'static str {
    match (index, s) {
        (0, _) => "the device's own",
        (_, RealtimeState::Joined) => "joined",
        (_, RealtimeState::Refused) => "refused",
        (_, RealtimeState::NotOffered) => "none on this system",
        (_, RealtimeState::Unknown) => "starting",
    }
}

/// What the work and the critical path say, as shares of the deadline, on `threads` threads.
pub fn critical_note(work_pct: f32, critical_pct: f32, threads: usize) -> Option<String> {
    if critical_pct >= 50.0 && critical_pct >= 0.8 * work_pct {
        return Some(format!(
            "One chain of tracks takes {critical_pct:.0} % of each block: more audio threads \
             will not lower it. The table below shows which track and which plug-in."
        ));
    }
    if threads == 1 && work_pct >= 50.0 && critical_pct < 0.5 * work_pct {
        return Some(format!(
            "The tracks take {work_pct:.0} % of each block on one thread, and could share it: \
             Audio Settings > Audio threads."
        ));
    }
    None
}

impl PerformanceModel {
    /// The view of `snap`, taken `interval_ns` after the one before, with `xruns` since the stream
    /// opened and the track names `name_of` gives (the master is named here).
    pub fn update(
        &mut self,
        snap: &PerfSnapshot,
        interval_ns: u64,
        xruns: u64,
        device: Option<DeviceFacts>,
        name_of: impl Fn(Uuid) -> Option<String>,
    ) -> PerformanceView {
        let deadline = snap.deadline_ns;
        let worst_pct = pct(snap.block.worst_ns, deadline);
        if self.history.len() == HISTORY_TICKS {
            self.history.pop_front();
        }
        self.history.push_back(worst_pct);
        let worst_recent_pct = self
            .history
            .iter()
            .rev()
            .take(RECENT_TICKS)
            .fold(0.0f32, |m, v| m.max(*v));

        let threads: Vec<ThreadRow> = snap
            .threads
            .iter()
            .enumerate()
            .map(|(i, t)| ThreadRow {
                name: if i == 0 {
                    "Audio device".to_string()
                } else {
                    format!("Worker {i}")
                },
                busy_pct: pct(t.busy.sum_ns, interval_ns),
                worst_pct: pct(t.busy.worst_ns, deadline),
                cpu_pct: pct(t.cpu.sum_ns, interval_ns),
                tasks_per_block: if t.busy.count == 0 {
                    0.0
                } else {
                    t.tasks as f32 / t.busy.count as f32
                },
                shared_per_block: if t.busy.count == 0 {
                    0.0
                } else {
                    t.shared_steps as f32 / t.busy.count as f32
                },
                realtime: realtime_words(i, t.realtime).to_string(),
            })
            .collect();
        let measured = snap.work.count > 0;
        let work_pct = pct(snap.work.average_ns(), deadline);
        let critical_pct = pct(snap.critical.average_ns(), deadline);
        let note = measured
            .then(|| critical_note(work_pct, critical_pct, threads.len()))
            .flatten();
        // The render-ahead side's threads after the callback's: their figures are per round, a
        // block of each chain that needed one.
        let mut threads = threads;
        threads.extend(snap.ahead_threads.iter().enumerate().map(|(i, t)| {
            let per = |n: u64| {
                if t.busy.count == 0 {
                    0.0
                } else {
                    n as f32 / t.busy.count as f32
                }
            };
            ThreadRow {
                name: if i == 0 {
                    "Render-ahead".to_string()
                } else {
                    format!("Render-ahead worker {i}")
                },
                busy_pct: pct(t.busy.sum_ns, interval_ns),
                worst_pct: pct(t.busy.worst_ns, deadline),
                cpu_pct: pct(t.cpu.sum_ns, interval_ns),
                tasks_per_block: per(t.tasks),
                shared_per_block: per(t.shared_steps),
                realtime: realtime_words(i + 1, t.realtime).to_string(),
            }
        }));

        let mut tracks: Vec<TrackRow> = snap
            .tracks
            .iter()
            .filter(|t| t.task.count > 0)
            .map(|t| {
                let avg = t.task.average_ns();
                TrackRow {
                    box_id: t.box_id,
                    name: if t.master {
                        "Master".to_string()
                    } else {
                        name_of(t.box_id).unwrap_or_else(|| "(track)".to_string())
                    },
                    average_ms: ms(avg),
                    worst_ms: ms(t.task.worst_ns),
                    worst_pct: pct(t.task.worst_ns, deadline),
                    average_pct: pct(avg, deadline),
                    ahead: t.ahead,
                    ready_blocks: t.ahead_fill,
                    late: t.late,
                    devices: device_rows(&t.devices, avg, deadline),
                }
            })
            .collect();
        tracks.sort_by(|a, b| b.worst_ms.total_cmp(&a.worst_ms));

        PerformanceView {
            load_pct: pct(snap.block.sum_ns, interval_ns),
            worst_pct,
            worst_recent_pct,
            xruns,
            device: device
                .map(device_words)
                .unwrap_or_else(|| "No audio device".into()),
            history: self.history.iter().copied().collect(),
            threads,
            work_pct,
            critical_pct,
            note,
            tracks,
            measured,
            other: Vec::new(),
            memory: Vec::new(),
        }
    }
}

fn device_rows(
    devices: &[zonus_engine::perf::DeviceReading],
    track_avg: u64,
    deadline: u64,
) -> Vec<DeviceRow> {
    let mut rows: Vec<DeviceRow> = devices
        .iter()
        .map(|d| {
            let p: &SpanReading = &d.process;
            DeviceRow {
                box_id: d.box_id,
                name: d.name.clone(),
                average_ms: ms(p.average_ns()),
                worst_ms: ms(p.worst_ns),
                block_pct: pct(p.average_ns(), deadline),
                share_pct: pct(p.average_ns(), track_avg),
                latency: d.latency,
            }
        })
        .collect();
    rows.sort_by(|a, b| b.worst_ms.total_cmp(&a.worst_ms));
    rows
}

/// "48 kHz, 512 samples (10.7 ms), round trip 1234 samples (25.7 ms)".
pub fn device_words(d: DeviceFacts) -> String {
    let rate = f64::from(d.sample_rate.max(1));
    let period = f64::from(d.buffer) * 1000.0 / rate;
    let trip = f64::from(d.latency) * 1000.0 / rate;
    let khz = f64::from(d.sample_rate) / 1000.0;
    format!(
        "{khz} kHz, {} samples ({period:.1} ms), round trip {} samples ({trip:.1} ms)",
        d.buffer, d.latency
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use zonus_engine::perf::{DeviceReading, ThreadReading, TrackReading};

    fn span(sum: u64, worst: u64, count: u64) -> SpanReading {
        SpanReading {
            sum_ns: sum,
            worst_ns: worst,
            count,
        }
    }

    fn snapshot() -> PerfSnapshot {
        let id = Uuid::from_u128;
        PerfSnapshot {
            // 25 blocks of 10 ms in a 250 ms tick, each 6 ms, the worst 9.
            block: span(150_000_000, 9_000_000, 25),
            deadline_ns: 10_000_000,
            tracks_phase: span(125_000_000, 6_000_000, 25),
            work: span(150_000_000, 7_000_000, 25),
            critical: span(125_000_000, 6_000_000, 25),
            threads: vec![
                ThreadReading {
                    busy: span(125_000_000, 6_000_000, 25),
                    cpu: span(130_000_000, 6_000_000, 25),
                    tasks: 50,
                    shared_steps: 0,
                    realtime: RealtimeState::Unknown,
                },
                ThreadReading {
                    busy: span(25_000_000, 1_000_000, 25),
                    cpu: span(30_000_000, 2_000_000, 25),
                    tasks: 25,
                    shared_steps: 0,
                    realtime: RealtimeState::Joined,
                },
            ],
            ahead_threads: vec![ThreadReading {
                busy: span(100_000_000, 5_000_000, 50),
                cpu: span(100_000_000, 5_000_000, 50),
                tasks: 50,
                shared_steps: 0,
                realtime: RealtimeState::Joined,
            }],
            tracks: vec![
                TrackReading {
                    box_id: id(1),
                    master: false,
                    task: span(25_000_000, 1_000_000, 25),
                    ahead: false,
                    ahead_fill: 0,
                    late: 0,
                    devices: vec![],
                },
                TrackReading {
                    box_id: id(2),
                    master: false,
                    task: span(125_000_000, 6_000_000, 25),
                    ahead: true,
                    ahead_fill: 18,
                    late: 2,
                    devices: vec![
                        DeviceReading {
                            box_id: id(21),
                            name: "Amp".into(),
                            latency: 0,
                            process: span(100_000_000, 5_000_000, 25),
                        },
                        DeviceReading {
                            box_id: id(22),
                            name: "Cab".into(),
                            latency: 64,
                            process: span(20_000_000, 1_000_000, 25),
                        },
                    ],
                },
                TrackReading {
                    box_id: id(100),
                    master: true,
                    task: span(0, 0, 0),
                    ahead: false,
                    ahead_fill: 0,
                    late: 0,
                    devices: vec![],
                },
            ],
        }
    }

    #[test]
    fn shares_are_of_the_deadline_and_the_wall_clock_and_the_heaviest_track_comes_first() {
        let mut m = PerformanceModel::default();
        let names = |id: Uuid| Some(format!("Track {}", id.as_u128()));
        let v = m.update(&snapshot(), 250_000_000, 2, None, names);
        assert_eq!(
            (v.load_pct, v.worst_pct),
            (60.0, 90.0),
            "(load, worst block)"
        );
        assert_eq!(v.xruns, 2);
        assert_eq!(
            v.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(),
            ["Track 2", "Track 1"],
            "worst first; the master unmeasured is left out"
        );
        let amp = &v.tracks[0].devices[0];
        assert_eq!(
            (
                amp.name.as_str(),
                amp.average_ms,
                amp.block_pct,
                amp.share_pct
            ),
            ("Amp", 4.0, 40.0, 80.0),
            "4 ms of a 10 ms block is 40 % of the CPU it has, and 80 % of its track's 5 ms"
        );
        assert_eq!(v.tracks[0].average_pct, 50.0, "the track's own 5 ms");
        assert_eq!(
            (v.tracks[0].where_words(), v.tracks[1].where_words()),
            (
                "ahead, 18 blocks ready, 2 late".to_string(),
                "live".to_string()
            )
        );
        let ahead = v.threads.last().expect("the render-ahead thread");
        assert_eq!(
            (ahead.name.as_str(), ahead.busy_pct, ahead.realtime.as_str()),
            ("Render-ahead", 40.0, "joined"),
            "after the callback's threads, its rounds' share of the wall clock"
        );
        assert_eq!(v.threads[0].name, "Audio device");
        assert_eq!(
            (
                v.threads[1].busy_pct,
                v.threads[1].tasks_per_block,
                v.threads[1].realtime.as_str()
            ),
            (10.0, 1.0, "joined")
        );
        assert_eq!((v.work_pct, v.critical_pct), (60.0, 50.0));
        assert!(
            v.note
                .as_deref()
                .is_some_and(|n| n.contains("more audio threads will not lower it")),
            "half the block on one chain: {:?}",
            v.note
        );
    }

    #[test]
    fn the_history_keeps_a_minute_and_the_recent_worst_ten_seconds() {
        let mut m = PerformanceModel::default();
        let mut s = snapshot();
        for tick in 0..HISTORY_TICKS + 10 {
            s.block.worst_ns = if tick == 5 { 10_000_000 } else { 1_000_000 };
            m.update(&s, 250_000_000, 0, None, |_| None);
        }
        let v = m.update(&s, 250_000_000, 0, None, |_| None);
        assert_eq!(
            v.history.len(),
            HISTORY_TICKS,
            "a minute, the oldest let go"
        );
        assert_eq!(
            v.worst_recent_pct, 10.0,
            "the spike long ago is out of the last 10 s"
        );
    }

    #[test]
    fn the_note_says_when_more_threads_would_help_and_when_they_would_not() {
        assert!(
            critical_note(80.0, 75.0, 4)
                .unwrap()
                .contains("will not lower")
        );
        assert!(
            critical_note(80.0, 20.0, 1)
                .unwrap()
                .contains("Audio threads")
        );
        assert_eq!(critical_note(80.0, 20.0, 4), None, "already shared");
        assert_eq!(
            critical_note(20.0, 20.0, 1),
            None,
            "nothing to say at a fifth of a block"
        );
    }

    #[test]
    fn the_device_in_words() {
        let d = DeviceFacts {
            sample_rate: 48_000,
            buffer: 512,
            latency: 1200,
        };
        assert_eq!(
            device_words(d),
            "48 kHz, 512 samples (10.7 ms), round trip 1200 samples (25.0 ms)"
        );
    }
}
