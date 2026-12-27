//! The performance panel's "other parts of Zonus": the
//! interface thread -- its frames' work and the longest wait between two, and Zonus's own share of
//! the thread -- the disk, and the work queued in the background. Pure: the app hands in the
//! moments and the counts.

use std::time::{Duration, Instant};

/// A window's frames on the interface thread, between two looks (`App::frame`'s events).
#[derive(Debug, Default)]
pub struct FrameMeter {
    began: Option<Instant>,
    last_presented: Option<Instant>,
    frames: u32,
    work: Duration,
    worst_work: Duration,
    worst_gap: Duration,
    /// Zonus's own callbacks (actions, keys, the idle turn): what it adds to the thread.
    busy: Duration,
}

/// What `FrameMeter::take` gives.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameReading {
    pub frames: u32,
    pub average_ms: f32,
    pub worst_ms: f32,
    /// The longest time between two frames handed to the screen.
    pub worst_gap_ms: f32,
    /// Zonus's own callbacks' time, in ms.
    pub busy_ms: f32,
}

fn ms(d: Duration) -> f32 {
    d.as_secs_f32() * 1000.0
}

impl FrameMeter {
    pub fn began(&mut self, now: Instant) {
        self.began = Some(now);
    }
    pub fn ended(&mut self, now: Instant) {
        if let Some(b) = self.began.take() {
            let d = now.saturating_duration_since(b);
            self.frames += 1;
            self.work += d;
            self.worst_work = self.worst_work.max(d);
        }
    }
    pub fn presented(&mut self, now: Instant) {
        if let Some(p) = self.last_presented {
            self.worst_gap = self.worst_gap.max(now.saturating_duration_since(p));
        }
        self.last_presented = Some(now);
    }
    /// A callback of Zonus's own took `d`.
    pub fn busy(&mut self, d: Duration) {
        self.busy += d;
    }

    /// The frames since the last take, and back to none (the gap is measured from the last one).
    pub fn take(&mut self) -> FrameReading {
        let r = FrameReading {
            frames: self.frames,
            average_ms: if self.frames == 0 {
                0.0
            } else {
                ms(self.work) / self.frames as f32
            },
            worst_ms: ms(self.worst_work),
            worst_gap_ms: ms(self.worst_gap),
            busy_ms: ms(self.busy),
        };
        let last = self.last_presented;
        *self = Self::default();
        self.last_presented = last;
        r
    }
}

/// The rest of Zonus as the app counts it at one look.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OtherFacts {
    pub frames: FrameReading,
    /// The look's length, for Zonus's share of the thread.
    pub interval_ms: f32,
    pub streamed_files: usize,
    /// Frames played as silence since the last look because a streamed window was not in yet.
    pub stream_misses: u64,
    pub recording: bool,
    /// Frames the takes being recorded dropped so far.
    pub recording_dropped: u64,
    pub stretches_waiting: usize,
    pub spectral_waiting: usize,
}

/// One line of the panel's "other parts" section: the part, and what it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtherRow {
    pub part: String,
    pub figure: String,
}

/// The lines for `f`.
pub fn other_rows(f: &OtherFacts) -> Vec<OtherRow> {
    let row = |part: &str, figure: String| OtherRow {
        part: part.to_string(),
        figure,
    };
    let fr = &f.frames;
    let share = if f.interval_ms > 0.0 {
        fr.busy_ms * 100.0 / f.interval_ms
    } else {
        0.0
    };
    let mut rows = vec![row(
        "Interface",
        if fr.frames == 0 {
            format!("no frames drawn; Zonus's own work {share:.0} % of the thread")
        } else {
            format!(
                "{} frames, {:.1} ms average, {:.1} ms worst; longest wait between two {:.0} ms; \
                 Zonus's own work {share:.0} % of the thread",
                fr.frames, fr.average_ms, fr.worst_ms, fr.worst_gap_ms
            )
        },
    )];
    rows.push(row(
        "Disk",
        match (f.streamed_files, f.stream_misses) {
            (0, _) => "nothing streamed: every clip is in memory".to_string(),
            (n, 0) => format!("{n} streamed file(s), every frame read in time"),
            (n, m) => {
                format!("{n} streamed file(s): {m} frame(s) played as silence, the disk was late")
            }
        },
    ));
    if f.recording {
        rows.push(row(
            "Recording",
            if f.recording_dropped == 0 {
                "every frame written".to_string()
            } else {
                format!(
                    "{} frame(s) dropped: the disk fell behind",
                    f.recording_dropped
                )
            },
        ));
    }
    rows.push(row(
        "Background",
        format!(
            "{} stretch render(s) waiting, {} spectral analysis/analyses waiting",
            f.stretches_waiting, f.spectral_waiting
        ),
    ));
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_are_timed_from_their_start_to_their_end_and_the_gap_between_presents() {
        let t0 = Instant::now();
        let at = |ms: u64| t0 + Duration::from_millis(ms);
        let mut m = FrameMeter::default();
        for (b, e, p) in [(0, 2, 3), (16, 22, 23), (90, 91, 92)] {
            m.began(at(b));
            m.ended(at(e));
            m.presented(at(p));
        }
        m.busy(Duration::from_millis(10));
        let r = m.take();
        assert_eq!(r.frames, 3);
        assert!((r.average_ms - 3.0).abs() < 0.01, "{}", r.average_ms);
        assert!((r.worst_ms - 6.0).abs() < 0.01 && (r.worst_gap_ms - 69.0).abs() < 0.01);
        assert!((r.busy_ms - 10.0).abs() < 0.01);
        m.presented(at(100));
        assert!(
            (m.take().worst_gap_ms - 8.0).abs() < 0.01,
            "the gap runs on from the last frame of the look before"
        );
    }

    #[test]
    fn the_rows_say_what_each_part_does() {
        let f = OtherFacts {
            frames: FrameReading {
                frames: 15,
                average_ms: 1.2,
                worst_ms: 3.4,
                worst_gap_ms: 40.0,
                busy_ms: 25.0,
            },
            interval_ms: 250.0,
            streamed_files: 3,
            stream_misses: 512,
            recording: true,
            recording_dropped: 0,
            stretches_waiting: 2,
            spectral_waiting: 1,
        };
        let rows = other_rows(&f);
        let text: Vec<String> = rows
            .iter()
            .map(|r| format!("{}: {}", r.part, r.figure))
            .collect();
        assert_eq!(
            text,
            [
                "Interface: 15 frames, 1.2 ms average, 3.4 ms worst; longest wait between two \
                 40 ms; Zonus's own work 10 % of the thread",
                "Disk: 3 streamed file(s): 512 frame(s) played as silence, the disk was late",
                "Recording: every frame written",
                "Background: 2 stretch render(s) waiting, 1 spectral analysis/analyses waiting",
            ]
        );
    }
}
