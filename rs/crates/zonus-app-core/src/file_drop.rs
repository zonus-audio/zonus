//! Files dragged from the OS onto the arrangement's lanes (the C++ `ArrangementView`'s file drag
//! and `MainComponent::importFilesToTrack`): which files count, where they would land -- drawn as an
//! outline while they are over the lanes -- and where a drop sends them.
//!
//! - **Where.** The track under the pointer, at the snapped time under it. Off the tracks, or on a
//!   track that takes no clips (the master, a VCA), the files get new tracks. Over a free stretch of
//!   an open take folder's row, they become takes in that row.
//! - **How many.** Files are taken in natural name order ("take 2" before "take 10"). One audio file
//!   goes straight onto its track (or a new one); several ask where (new tracks, takes of one comp,
//!   one after another). MIDI files take their own way (`midi_files`).
//!
//! The outline is as long as the audio files' total, read once when the drag enters by the shell
//! (from WAV headers; another format counts as no length, and the drop still places it at its true
//! length).

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use zonus_box::Uuid;
use zonus_model::project::{ImportDestination, Project};
use zonus_model::smf;

use crate::arrangement::Arrangement;
use crate::clip_hit::PlayheadSnap;
use crate::import_flow::is_audio_file;
use crate::view_state::ViewState;

/// The files of a drag, sorted and split.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileDrag {
    pub audio: Vec<PathBuf>,
    pub midi: Vec<PathBuf>,
    /// The audio's total length at the engine's rate, as far as the headers say.
    pub length: i64,
    /// Where the pointer is, in the lanes' viewport.
    pub at: Option<(f32, f32)>,
}

/// "take 2" before "take 10": digit runs compare as numbers, the rest ignoring case.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let take = |it: &mut std::iter::Peekable<std::str::Chars>| {
                    let mut s = String::new();
                    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
                        s.push(c);
                        it.next();
                    }
                    s
                };
                let (n, m) = (take(&mut x), take(&mut y));
                let (n, m) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                match n.len().cmp(&m.len()).then_with(|| n.cmp(m)) {
                    Ordering::Equal => {}
                    o => return o,
                }
            }
            (Some(c), Some(d)) => {
                match c.to_lowercase().cmp(d.to_lowercase()) {
                    Ordering::Equal => {}
                    o => return o,
                }
                x.next();
                y.next();
            }
        }
    }
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

impl FileDrag {
    /// The importable files of `paths`, sorted; `None` when there is none. `length_of` reads an
    /// audio file's length at the engine's rate, cheaply (a header), or answers 0.
    pub fn new(paths: &[PathBuf], length_of: &dyn Fn(&Path) -> i64) -> Option<Self> {
        let mut paths = paths.to_vec();
        paths.sort_by(|a, b| natural_cmp(&file_name(a), &file_name(b)));
        let audio: Vec<PathBuf> = paths.iter().filter(|p| is_audio_file(p)).cloned().collect();
        let midi: Vec<PathBuf> = paths.into_iter().filter(|p| smf::is_midi_file(p)).collect();
        if audio.is_empty() && midi.is_empty() {
            return None;
        }
        let length = audio.iter().map(|p| length_of(p)).sum();
        Some(Self {
            audio,
            midi,
            length,
            at: None,
        })
    }
}

/// Where a drop sends audio files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropTarget {
    /// A track that takes clips.
    Track(Uuid),
    /// Off the tracks, or a track that takes none: new tracks.
    NewTracks,
    /// A free stretch of an open take folder's row.
    TakeRow { comp: Uuid, lane: i32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DropPoint {
    pub target: DropTarget,
    /// The snapped time, in samples.
    pub at: i64,
}

/// What to do with a drop's audio files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioPlan {
    /// Placed at once: `track` is the target (none for new tracks).
    Batch {
        dest: ImportDestination,
        track: Option<Uuid>,
    },
    TakeRow {
        comp: Uuid,
        lane: i32,
    },
    /// Several files: the person chooses the destination (`ask_destination`).
    Ask {
        track: Option<Uuid>,
    },
}

/// One file goes straight on; several ask, whether the target is a track or new ones.
pub fn audio_plan(files: usize, target: DropTarget) -> AudioPlan {
    let track = match target {
        DropTarget::Track(t) => Some(t),
        _ => None,
    };
    match target {
        DropTarget::TakeRow { comp, lane } => AudioPlan::TakeRow { comp, lane },
        _ if files > 1 => AudioPlan::Ask { track },
        _ => AudioPlan::Batch {
            dest: if track.is_some() {
                ImportDestination::Sequential
            } else {
                ImportDestination::NewTracks
            },
            track,
        },
    }
}

impl Arrangement {
    /// Where files dropped at viewport (x, y) of the lanes land. `length` is their total, which
    /// must fit a take row's free stretch for them to become takes there.
    /// `playhead` is the transport's, a snap target only while it is stopped (`snap_sample`).
    pub fn file_drop_point(
        &self,
        project: &Project,
        view: &ViewState,
        x: f32,
        y: f32,
        length: i64,
        playhead: Option<PlayheadSnap>,
    ) -> DropPoint {
        let at = self.sample_at_x(project, view, f64::from(x) + self.scroll_x);
        let at = self.snap_sample(
            project,
            view,
            at,
            view.is_snap_enabled(),
            playhead,
            Uuid::nil(),
        );
        let track = self
            .lane_at(y)
            .map(|l| &self.rows.tracks[l.index])
            .filter(|t| t.caps.allows_clips())
            .map(|t| t.id);
        let Some(track) = track else {
            return DropPoint {
                target: DropTarget::NewTracks,
                at,
            };
        };
        let row = self
            .take_row_at(project, view, x, y)
            .filter(|h| project.take_row_is_free(h.comp, h.lane, at, at + length.max(1)));
        DropPoint {
            target: match row {
                Some(h) => DropTarget::TakeRow {
                    comp: h.comp,
                    lane: h.lane,
                },
                None => DropTarget::Track(track),
            },
            at,
        }
    }

    /// The outline of where the dragged audio would land (`fileDragActive`): on its take row, or on
    /// the track's own lane, as long as the files. x, y, w, h in the lanes' viewport.
    pub fn file_drop_outline(
        &self,
        project: &Project,
        view: &ViewState,
        playhead: Option<PlayheadSnap>,
    ) -> Option<(f32, f32, f32, f32)> {
        let drag = self.file_drag.as_ref()?;
        let (x, y) = drag.at?;
        if drag.length <= 0 {
            return None;
        }
        let lane = *self.lane_at(y)?;
        let p = self.file_drop_point(project, view, x, y, drag.length, playhead);
        let sx = |s: i64| (f64::from(self.x_of_sample(project, view, s)) - self.scroll_x) as f32;
        let (x0, x1) = (sx(p.at).max(0.0), sx(p.at + drag.length));
        let (top, h) = match (p.target, self.take_row_at(project, view, x, y)) {
            (DropTarget::TakeRow { .. }, Some(row)) => (row.top + 1.0, row.height - 2.0),
            _ => (
                (f64::from(lane.top) - self.scroll_y) as f32 + 4.0,
                (lane.base - 10).max(0) as f32,
            ),
        };
        (x1 > x0 && h > 0.0).then_some((x0, top, x1 - x0, h))
    }
}
