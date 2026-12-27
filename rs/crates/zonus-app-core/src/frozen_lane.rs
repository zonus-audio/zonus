//! A frozen track's lane (C++ `ArrangementView::drawFrozenLane`): the render drawn instead of the
//! clips -- a lane showing both would give two answers to what the track plays -- as one darkened,
//! desaturated block from where the capture starts, its waveform a lane per channel (folded as a
//! clip's is), faint when the track is muted. Folded, its badge is followed by the channel count, as
//! a folded clip's header is: folded, a six-channel freeze looks like a mono one. The track's name
//! follows the badges. The capture is summarised from the freeze file once per file, in chunks as a
//! clip's media is (`build_peaks_for_file`), never read whole: a five-minute stereo freeze is 115 MB
//! of float. The summary stays in the file's own rate; at another engine rate its queries are scaled
//! (`WaveformPeaks::set_source_scale`) and its length and start are counted at the engine's, as the
//! engine's own source counts them.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::SystemTime;

use zonus_box::Uuid;
use zonus_engine::freeze_store;
use zonus_media::peaks::{WaveformPeaks, build_peaks_for_file};
use zonus_media::resample::converted_len;
use zonus_model::freeze_files;
use zonus_model::project::Project;
use zonus_model::schema::key;

use crate::arrangement::Arrangement;
use crate::track_layout::LaneRow;
use crate::view_state::ViewState;
use crate::waveform::{Wave, folds};

/// A frozen lane's block and waveform, in the strip's pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FrozenLane {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// The track's colour, packed ARGB.
    pub colour: u32,
    pub muted: bool,
    /// The track's name, drawn after the badges where the block is wide enough.
    pub name: String,
    /// The channels folded into one waveform lane for want of height (C++
    /// `wavelanes::foldedCount`); 0 when each has its own lane or the mono view is on.
    pub folded: usize,
    /// The waveform's columns from `wave_x`, in the band `wave_y`, `wave_h`.
    pub wave_x: f32,
    pub wave_y: f32,
    pub wave_h: f32,
    pub wave: Wave,
}

/// A freeze file's summary, in the file's own rate: its peaks, channels, length and where it starts
/// on the timeline, as the file counts them.
struct Summary {
    peaks: WaveformPeaks,
    channels: usize,
    file_frames: usize,
    file_rate: f64,
    file_start: i64,
}

/// A capture as the lane draws it at the engine's rate: its channels, length and start.
#[derive(Clone, Copy)]
struct Capture {
    channels: usize,
    frames: i64,
    start: i64,
}

/// The captures summarised so far, by track, each kept until its file changes; the rate their
/// queries are scaled for, so a rate change rescales and reads nothing.
#[derive(Default)]
pub struct FrozenStore {
    by_track: HashMap<Uuid, (PathBuf, Option<SystemTime>, Option<Summary>)>,
}

impl std::fmt::Debug for FrozenStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrozenStore")
            .field("tracks", &self.by_track.len())
            .finish()
    }
}

impl FrozenStore {
    /// Track `track`'s capture at `rate`, summarised again only when its file is another or has
    /// changed. Its peaks answer queries in `rate`'s samples once this returns.
    fn capture(&mut self, project: &Project, track: Uuid, rate: f64) -> Option<Capture> {
        let path = freeze_files::file_for(project.project_id(), track, project.freeze_dir());
        let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        let fresh = self
            .by_track
            .get(&track)
            .is_some_and(|(p, m, _)| *p == path && *m == modified);
        if !fresh {
            let summary = summarise(&path);
            self.by_track.insert(track, (path, modified, summary));
        }
        let s = self.by_track.get_mut(&track)?.2.as_mut()?;
        let at_rate = rate > 0.0 && (s.file_rate - rate).abs() >= 1.0e-6;
        let frames = if at_rate {
            converted_len(s.file_frames, s.file_rate, rate)
        } else {
            s.file_frames
        };
        s.peaks
            .set_source_scale(if at_rate { s.file_rate / rate } else { 1.0 });
        Some(Capture {
            channels: s.channels,
            frames: frames as i64,
            start: freeze_store::start_at_rate(s.file_start, s.file_rate, rate),
        })
    }

    /// The query of track `track`'s summary (`capture` has scaled it for the rate).
    fn peaks(&self, track: Uuid) -> Option<&WaveformPeaks> {
        Some(&self.by_track.get(&track)?.2.as_ref()?.peaks)
    }
}

/// The freeze file at `path` summarised in chunks from its header on; None when it is missing,
/// unreadable or empty (the track plays live).
fn summarise(path: &std::path::Path) -> Option<Summary> {
    let h = freeze_store::header(path)?;
    let peaks = build_peaks_for_file(path, &mut |_| {})?;
    Some(Summary {
        channels: peaks.channels(),
        peaks,
        file_frames: h.frames,
        file_rate: h.rate,
        file_start: h.start,
    })
}

impl Arrangement {
    /// Where the last frozen track's capture ends, in seconds; 0 with none.
    pub(crate) fn frozen_end_seconds(&mut self, project: &Project) -> f64 {
        let tc = project.time_conv();
        let frozen: Vec<Uuid> = (self.rows.tracks.iter())
            .map(|t| t.id)
            .filter(|id| {
                project
                    .track_box(*id)
                    .is_some_and(|b| b.get(key::FROZEN).to_bool())
            })
            .collect();
        let mut end = 0.0f64;
        for id in frozen {
            if let Some(c) = self.frozen.capture(project, id, tc.rate()) {
                end = end.max(tc.to_seconds(c.start + c.frames));
            }
        }
        end
    }

    /// The lane of a frozen track whose capture is there; None otherwise (its clips are drawn).
    pub(crate) fn frozen_lane(
        &mut self,
        project: &Project,
        view: &ViewState,
        lane: &LaneRow,
    ) -> Option<FrozenLane> {
        let t = &self.rows.tracks[lane.index];
        if lane.small
            || !project
                .track_box(t.id)
                .is_some_and(|b| b.get(key::FROZEN).to_bool())
        {
            return None;
        }
        let (id, colour, muted, name) = (t.id, t.colour, t.state.muted, t.name.clone());
        let rate = project.time_conv().rate();
        let (left, width, scroll_y) = (self.scroll_x, self.width, self.scroll_y);
        let Capture {
            start,
            frames,
            channels,
        } = self.frozen.capture(project, id, rate)?;
        let x_of = |s: i64| f64::from(self.x_of_sample(project, view, s)) - left;
        let (bx0, bx1) = (x_of(start).max(0.0), x_of(start + frames));
        if bx1 <= bx0 || bx0 >= width {
            return None;
        }
        let (y, h) = (
            (f64::from(lane.top) - scroll_y) as f32 + 4.0,
            (lane.base - 8).max(0) as f32,
        );
        // The waveform under a 13 px header strip, 2 px inside the block.
        let (wave_y, wave_h) = (y + 2.0 + 13.0, h - 4.0 - 13.0);
        let from = ((bx0 + left).floor() as i32 + 1).max(left.floor() as i32);
        let to = ((bx1 + left).ceil() as i32 - 1).min((left + width).ceil() as i32);
        let folded = if !view.is_waveform_mono() && folds(channels, wave_h) {
            channels
        } else {
            0
        };
        let one = folded > 0 || view.is_waveform_mono();
        let lanes = if one { 1 } else { channels.max(1) };
        let mut cols = Vec::new();
        if wave_h >= 4.0 && to > from {
            let ppb = view.pixels_per_beat();
            let tc = project.time_conv();
            let tempo = self.tempo.clone();
            let sample_at = |x: i32| {
                tc.to_samples(tempo.beat_to_time(if ppb > 0.0 { f64::from(x) / ppb } else { 0.0 }))
            };
            let peaks = self.frozen.peaks(id)?;
            cols.reserve((to - from) as usize * lanes);
            for x in from..to {
                let i0 = (sample_at(x) - start).clamp(0, frames);
                let mut i1 = (sample_at(x + 1) - start).clamp(0, frames);
                if i1 <= i0 {
                    i1 = (i0 + 1).min(frames);
                }
                for l in 0..lanes {
                    let (c0, c1) = if one { (0, channels) } else { (l, l + 1) };
                    let (mut mn, mut mx) = (0.0f32, 0.0f32);
                    for ch in c0..c1.min(channels) {
                        let (lo, hi) = peaks.query(ch, i0, i1);
                        mn = mn.min(lo);
                        mx = mx.max(hi);
                    }
                    cols.push((mn.clamp(-1.0, 1.0), mx.clamp(-1.0, 1.0)));
                }
            }
        }
        Some(FrozenLane {
            x: bx0 as f32,
            y,
            w: (bx1 - bx0) as f32,
            h,
            colour,
            muted,
            name,
            folded,
            wave_x: (f64::from(from) - left) as f32,
            wave_y,
            wave_h,
            wave: Wave {
                lanes,
                channels,
                cols,
                ..Wave::default()
            },
        })
    }
}
