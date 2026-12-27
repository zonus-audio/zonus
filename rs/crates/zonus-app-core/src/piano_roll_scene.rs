//! What the piano roll draws (the C++ `PianoRollPanelPaint.cpp`), in the panel's pixels: the piano
//! strip, the rows and the grid, the shade outside the clip's window with its loop marks, the notes
//! -- coloured by velocity, a line at their velocity, faint where they do not sound, cut where the
//! window ends --, the lane under the grid, and the edit cursor. The view only paints this.

use crate::midi_editor::{grid_lines, is_selected, velocity_line_y};
use crate::midi_lane::points;
use crate::piano_roll::PianoRoll;
use zonus_model::midi_clip::MidiClip;
use zonus_model::tempo_map::PPQN;

/// A rectangle in pixels, fractional as the roll's zoom is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl FRect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

fn fr(r: crate::geometry::Rect) -> FRect {
    FRect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32)
}

/// One key of the strip.
#[derive(Clone, Debug, PartialEq)]
pub struct Key {
    pub rect: FRect,
    pub black: bool,
    /// "C4" on every C, and on every white key when a row is tall enough to read it.
    pub label: Option<String>,
    /// The key sounding now (the strip played, or an audition).
    pub held: bool,
}

/// One row of the grid: a black key's band, and a line on every C.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub y: f32,
    pub h: f32,
    pub black: bool,
    pub c_line: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NoteDraw {
    pub index: usize,
    pub rect: FRect,
    pub velocity: i32,
    /// Inside the clip's window: drawn solid; outside, faint and outlined.
    pub sounds: bool,
    /// The velocity line: its y and thickness, on a note tall enough to carry one.
    pub velocity_line: Option<(f32, f32)>,
    pub picked: bool,
    /// Where the window cuts a sounding note that runs past its end.
    pub cut_x: Option<f32>,
}

/// A velocity handle at a note's start, with a stem below it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VelocityMark {
    pub note: usize,
    pub x: f32,
    pub y: f32,
    pub value: i32,
    pub picked: bool,
}

/// A mark in the lane: a note's velocity or a controller event.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LaneMark {
    Velocity(VelocityMark),
    Point { x: f32, y: f32, value: i32 },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    /// No clip: "No MIDI clip selected", rather than an empty grid that reads as an empty clip.
    pub empty: bool,
    pub header: FRect,
    pub keys_area: FRect,
    pub keys: Vec<Key>,
    /// The seam between the strip and the grid.
    pub seam: FRect,
    pub grid: FRect,
    pub rows: Vec<Row>,
    /// Grid lines: x, and whether on a beat.
    pub lines: Vec<(f32, bool)>,
    /// The window's edges, and the shade outside them.
    pub window: Option<(f32, f32)>,
    /// Where each repeat of a looped clip begins.
    pub loop_edges: Vec<f32>,
    pub notes: Vec<NoteDraw>,
    pub lane: FRect,
    pub lane_marks: Vec<LaneMark>,
    /// The lane's short name, on its picker.
    pub lane_label: String,
    /// The lane has nothing to show: what to say instead.
    pub lane_hint: Option<&'static str>,
    pub cursor_x: Option<f32>,
    /// The marquee being dragged.
    pub marquee: Option<FRect>,
}

const NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

/// A note's name with sharps and its octave, middle C is C4.
pub fn note_name(n: i32) -> String {
    format!(
        "{}{}",
        NAMES[n.rem_euclid(12) as usize],
        n.div_euclid(12) - 1
    )
}

pub fn is_black(n: i32) -> bool {
    matches!(n.rem_euclid(12), 1 | 3 | 6 | 8 | 10)
}

/// The lane's value at `y` and the y of a value, inside `lane` (3 px margins).
pub fn lane_y_for(lane: FRect, value: i32, max: i32) -> f32 {
    let h = (lane.h - 6.0).max(1.0);
    let t = value as f32 / max.max(1) as f32;
    lane.y + 3.0 + (1.0 - t) * h
}

pub fn lane_value_at(lane: FRect, y: f32, max: i32) -> i32 {
    let h = (lane.h - 6.0).max(1.0);
    let t = (1.0 - (y - lane.y - 3.0) / h).clamp(0.0, 1.0);
    (t * max as f32).round() as i32
}

pub(crate) fn velocity_marks(r: &PianoRoll, lane: FRect) -> impl Iterator<Item = VelocityMark> {
    r.shown_notes()
        .iter()
        .enumerate()
        .filter_map(move |(note, n)| {
            let x = lane.x + r.view.tick_to_x(n.start_tick) as f32;
            (x >= lane.x && x < lane.right()).then(|| VelocityMark {
                note,
                x,
                y: lane_y_for(lane, n.velocity, r.lane.max_value()),
                value: n.velocity,
                picked: is_selected(&r.selection, note),
            })
        })
}

pub(crate) fn hit_velocity(
    lane: FRect,
    marks: impl Iterator<Item = VelocityMark>,
    x: f32,
    y: f32,
) -> Option<VelocityMark> {
    if !lane.contains(x, y) {
        return None;
    }
    // Selected handles take clicks throughout their hit area. Other overlaps go to the
    // nearest handle, with the last-painted note winning an exact tie.
    const HIT_RADIUS: f32 = 6.0;
    marks
        .filter_map(|m| {
            let distance = (x - m.x).hypot(y - m.y);
            (distance <= HIT_RADIUS).then_some((m, distance))
        })
        .min_by(|(a, da), (b, db)| {
            b.picked
                .cmp(&a.picked)
                .then_with(|| da.total_cmp(db))
                .then_with(|| b.note.cmp(&a.note))
        })
        .map(|(mark, _)| mark)
}

pub fn scene(r: &PianoRoll) -> Scene {
    let a = &r.areas;
    let mut s = Scene {
        empty: r.clip.is_nil(),
        header: fr(a.header),
        keys_area: fr(a.keys),
        grid: fr(a.grid),
        lane: fr(a.lane),
        lane_label: crate::midi_lane::short_lane_name(&r.lane),
        ..Scene::default()
    };
    if s.empty {
        return s;
    }
    let v = &r.view;
    let (gx, gy) = (s.grid.x, s.grid.y);
    let row_h = v.note_height_px() as f32;
    if row_h > 0.0 {
        for n in v.lowest_note..=v.highest_note {
            let y = gy + v.note_to_y(n) as f32;
            let black = is_black(n);
            let room = row_h >= 11.0;
            s.keys.push(Key {
                rect: FRect::new(s.keys_area.x, y, s.keys_area.w, row_h),
                black,
                label: (!black && (n.rem_euclid(12) == 0 || room)).then(|| note_name(n)),
                held: r.sounding == Some(n),
            });
            s.rows.push(Row {
                y,
                h: row_h,
                black,
                c_line: n.rem_euclid(12) == 0,
            });
        }
    }
    s.seam = FRect::new(s.keys_area.right(), gy, 3.0, s.grid.h);
    let pq = PPQN as i64;
    for t in grid_lines(
        v.first_tick,
        v.first_tick + v.tick_span,
        r.grid_ticks(),
        r.swing_amount(),
    ) {
        s.lines.push((gx + v.tick_to_x(t) as f32, t % pq == 0));
    }
    let (ws, we) = r.window;
    if we > ws {
        let (xs, xe) = (gx + v.tick_to_x(ws) as f32, gx + v.tick_to_x(we) as f32);
        s.window = Some((xs, xe));
        if r.loop_ticks > 0 && r.loop_ticks < we - ws {
            let mut k = 1;
            while ws + k * r.loop_ticks < we {
                s.loop_edges
                    .push(gx + v.tick_to_x(ws + k * r.loop_ticks) as f32);
                k += 1;
            }
        }
    }
    let has_window = we > ws;
    for (i, n) in r.shown_notes().iter().enumerate() {
        if !v.is_visible(n) {
            continue;
        }
        let rect = FRect::new(
            gx + v.tick_to_x(n.start_tick) as f32,
            gy + v.note_to_y(n.note_number) as f32 + 1.0,
            (n.length_ticks as f64 * v.px_per_tick()) as f32,
            row_h - 2.0,
        );
        let sounds = has_window && MidiClip::note_sounds(n, ws, we);
        let velocity_line = (sounds && rect.h >= 4.0).then(|| {
            let y = velocity_line_y(n.velocity, f64::from(rect.y), f64::from(rect.h)) as f32;
            (y, if rect.h >= 10.0 { 2.0 } else { 1.0 })
        });
        let cut_x = (sounds && n.end_tick() > we)
            .then(|| gx + v.tick_to_x(we) as f32)
            .filter(|x| *x > rect.x && *x < rect.right());
        s.notes.push(NoteDraw {
            index: i,
            rect,
            velocity: n.velocity,
            sounds,
            velocity_line,
            picked: is_selected(&r.selection, i),
            cut_x,
        });
    }
    if r.lane.is_note_property() {
        let mut marks: Vec<_> = velocity_marks(r, s.lane).collect();
        marks.sort_by_key(|m| m.picked);
        s.lane_marks = marks.into_iter().map(LaneMark::Velocity).collect();
        if r.shown_notes().is_empty() {
            s.lane_hint = Some("no notes");
        }
    } else {
        let pts = points(r.shown_events(), &r.lane);
        if pts.is_empty() {
            s.lane_hint = Some("drag to draw  -  right-click a point to remove it");
        }
        s.lane_marks.extend(pts.iter().filter_map(|p| {
            let x = s.lane.x + v.tick_to_x(p.tick) as f32;
            (x >= s.lane.x - 8.0 && x <= s.lane.right()).then(|| LaneMark::Point {
                x,
                y: lane_y_for(s.lane, p.value, r.lane.max_value()),
                value: p.value,
            })
        }));
    }
    let cx = gx + v.tick_to_x(r.edit_cursor) as f32;
    s.cursor_x = (cx >= gx && cx <= s.grid.right()).then_some(cx);
    s.marquee = r.marquee();
    s
}

impl Scene {
    pub fn velocity_at(&self, x: f32, y: f32) -> Option<VelocityMark> {
        let marks = self.lane_marks.iter().filter_map(|mark| match *mark {
            LaneMark::Velocity(m) => Some(m),
            LaneMark::Point { .. } => None,
        });
        hit_velocity(self.lane, marks, x, y)
    }

    pub fn note_at(&self, x: f32, y: f32) -> Option<&NoteDraw> {
        if !self.grid.contains(x, y) {
            return None;
        }
        self.notes.iter().rev().find(|n| n.rect.contains(x, y))
    }
}

/// The pointer's shape over the roll (C++ `mouseMove`): a hand over the key strip; over a note, an
/// up-down arrow on its velocity line, a sideways one near either end, a grab elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RollCursor {
    Default,
    Key,
    Note,
    Edge,
    VelocityLine,
}

pub fn cursor_at(s: &Scene, x: f32, y: f32) -> RollCursor {
    if s.empty {
        return RollCursor::Default;
    }
    if s.keys_area.contains(x, y) {
        return RollCursor::Key;
    }
    if s.velocity_at(x, y).is_some() {
        return RollCursor::VelocityLine;
    }
    let Some(n) = s.note_at(x, y) else {
        return RollCursor::Default;
    };
    let row_h = f64::from(n.rect.h + 2.0);
    if let Some((line, _)) = n.velocity_line
        && crate::midi_editor::velocity_line_is_grabbable(row_h)
        && f64::from((y - line).abs()) <= crate::midi_editor::velocity_line_grab(row_h)
    {
        return RollCursor::VelocityLine;
    }
    let zone = (n.rect.w * 0.4).min(5.0);
    if (x - n.rect.x).abs() <= zone || (x - n.rect.right()).abs() <= zone {
        RollCursor::Edge
    } else {
        RollCursor::Note
    }
}
