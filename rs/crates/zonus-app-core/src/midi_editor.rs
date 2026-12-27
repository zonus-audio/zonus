//! The MIDI editor without a window (the C++ `model/MidiEditorModel`): where a note is on screen,
//! what the grid snaps to, and what the note verbs do to a list. The view draws what these say; the
//! tests hold them to their answers.
//!
//! A selection is a list of INDICES into the note list, and every edit returns the new indices with
//! the new notes: the edits re-sort (the scheduler binary-searches the list), and a sort silently
//! invalidates every index somebody held. There is no version of a call that returns notes alone.

use zonus_model::midi_clip::Note;
use zonus_model::tempo_map::PPQN;

const PQ: i64 = PPQN as i64;

/// What is visible: ticks across, MIDI note numbers down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PianoRollView {
    pub first_tick: i64,
    pub tick_span: i64,
    pub lowest_note: i32,
    pub highest_note: i32,
    pub width_px: i32,
    pub height_px: i32,
}

impl Default for PianoRollView {
    fn default() -> Self {
        Self {
            first_tick: 0,
            tick_span: 4 * PQ,
            lowest_note: 36,
            highest_note: 84,
            width_px: 800,
            height_px: 400,
        }
    }
}

impl PianoRollView {
    /// What ONE note gets at the ends of the zoom: a grid division narrower than this cannot be hit,
    /// wider and a bar no longer fits; rows below this stop being separable, above it fewer than an
    /// octave and a half fits.
    pub const MIN_SLOT_PX: f64 = 5.0;
    pub const MAX_SLOT_PX: f64 = 160.0;
    pub const MIN_ROW_PX: f64 = 4.0;
    pub const MAX_ROW_PX: f64 = 32.0;

    pub fn visible_rows(&self) -> i32 {
        self.highest_note - self.lowest_note + 1
    }

    /// The horizontal zoom kept so one GRID DIVISION (a new note's length) stays between the limits.
    pub fn clamp_span(&mut self, division_ticks: i64) {
        if self.width_px <= 0 || division_ticks <= 0 {
            return;
        }
        let zin = division_ticks as f64 * f64::from(self.width_px) / Self::MAX_SLOT_PX;
        let zout = division_ticks as f64 * f64::from(self.width_px) / Self::MIN_SLOT_PX;
        self.tick_span = ((self.tick_span as f64).clamp(zin, zout) as i64).max(1);
    }

    /// The vertical zoom kept between the row limits and inside 0..127; `lowest_note` is the anchor.
    pub fn clamp_rows(&mut self) {
        if self.height_px <= 0 {
            return;
        }
        let max_rows =
            ((f64::from(self.height_px) / Self::MIN_ROW_PX).floor() as i32).clamp(1, 128);
        let min_rows =
            ((f64::from(self.height_px) / Self::MAX_ROW_PX).ceil() as i32).clamp(1, max_rows);
        let rows = self.visible_rows().clamp(min_rows, max_rows);
        self.lowest_note = self.lowest_note.clamp(0, 127 - rows + 1);
        self.highest_note = self.lowest_note + rows - 1;
    }

    /// Fewer rows is taller; below 1 zooms in.
    pub fn zoom_rows(&mut self, factor: f64) {
        let rows = (f64::from(self.visible_rows()) * factor).round() as i32;
        self.highest_note = self.lowest_note + rows.max(1) - 1;
        self.clamp_rows();
    }

    pub fn px_per_tick(&self) -> f64 {
        if self.tick_span > 0 {
            f64::from(self.width_px) / self.tick_span as f64
        } else {
            0.0
        }
    }
    pub fn note_height_px(&self) -> f64 {
        let rows = self.visible_rows();
        if rows > 0 {
            f64::from(self.height_px) / f64::from(rows)
        } else {
            0.0
        }
    }
    pub fn tick_to_x(&self, tick: i64) -> f64 {
        (tick - self.first_tick) as f64 * self.px_per_tick()
    }
    pub fn x_to_tick(&self, x: f64) -> i64 {
        let per = self.px_per_tick();
        if per > 0.0 {
            self.first_tick + (x / per).round() as i64
        } else {
            self.first_tick
        }
    }
    /// The TOP of the note's row: higher pitches higher, so y counts down from the highest note.
    pub fn note_to_y(&self, note: i32) -> f64 {
        f64::from(self.highest_note - note) * self.note_height_px()
    }
    pub fn y_to_note(&self, y: f64) -> i32 {
        let h = self.note_height_px();
        if h <= 0.0 {
            return self.highest_note;
        }
        (self.highest_note - (y / h).floor() as i32).clamp(self.lowest_note, self.highest_note)
    }
    pub fn is_visible(&self, n: &Note) -> bool {
        n.note_number >= self.lowest_note
            && n.note_number <= self.highest_note
            && n.end_tick() > self.first_tick
            && n.start_tick < self.first_tick + self.tick_span
    }
}

/// The nearest grid line: nearest, not floor, so a note dragged a hair past a line lands on it.
pub fn snap(tick: i64, division: i64) -> i64 {
    if division <= 0 {
        return tick;
    }
    (tick as f64 / division as f64).round() as i64 * division
}

/// Straight time: the identity of `swing`.
pub const STRAIGHT: f64 = 0.5;

fn floor_div(a: i64, b: i64) -> i64 {
    (a as f64 / b as f64).floor() as i64
}

/// The nearest line of a SWUNG grid: in every pair of divisions the first line stays and the second
/// sits `swing` of the way across (0.5 straight, 2/3 triplet feel), nearest of the three candidates.
pub fn snap_swung(tick: i64, division: i64, swing: f64) -> i64 {
    if division <= 0 {
        return tick;
    }
    if (swing - STRAIGHT).abs() < 1.0e-9 {
        return snap(tick, division);
    }
    let pair = division * 2;
    let sw = swing.clamp(0.25, 0.75);
    let start = floor_div(tick, pair) * pair;
    let off = start + (pair as f64 * sw).round() as i64;
    let mut best = start;
    for c in [off, start + pair] {
        if (c - tick).abs() < (best - tick).abs() {
            best = c;
        }
    }
    best
}

/// Every swung grid line from `from` to `to`, in order: the painter and the snap ask the same.
pub fn grid_lines(from: i64, to: i64, division: i64, swing: f64) -> Vec<i64> {
    let mut lines = Vec::new();
    if division <= 0 || to < from {
        return lines;
    }
    let pair = division * 2;
    let offset = (pair as f64 * swing.clamp(0.25, 0.75)).round() as i64;
    let mut start = floor_div(from, pair) * pair;
    while start <= to + pair {
        for l in [start, start + offset] {
            if (from..=to).contains(&l) {
                lines.push(l);
            }
        }
        start += pair;
    }
    lines.sort_unstable();
    lines.dedup();
    lines
}

/// What a dragged edge may land on: the grid (where the music says) and other notes' edges (where
/// the music is), each on its own; both off is a free drag.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapOptions {
    pub to_grid: bool,
    pub to_notes: bool,
    pub division_ticks: i64,
    pub swing: f64,
    /// How near a note edge attracts, from a PIXEL distance, so it feels the same at every zoom.
    pub tolerance_ticks: i64,
}

impl Default for SnapOptions {
    fn default() -> Self {
        Self {
            to_grid: true,
            to_notes: false,
            division_ticks: PQ / 4,
            swing: STRAIGHT,
            tolerance_ticks: PQ / 8,
        }
    }
}

/// The nearest enabled target, or `tick` when none is in reach; the grid wins ties, note edges only
/// attract within the tolerance, `ignore` keeps a note from snapping to itself.
pub fn snap_tick(tick: i64, notes: &[Note], opt: &SnapOptions, ignore: &[usize]) -> i64 {
    let mut best = tick;
    let mut best_d = i64::MAX;
    let mut consider = |c: i64| {
        let d = (c - tick).abs();
        if d < best_d {
            best_d = d;
            best = c;
        }
    };
    if opt.to_grid {
        consider(snap_swung(tick, opt.division_ticks, opt.swing));
    }
    if opt.to_notes {
        for (i, n) in notes.iter().enumerate() {
            if ignore.contains(&i) {
                continue;
            }
            for edge in [n.start_tick, n.end_tick()] {
                if (edge - tick).abs() <= opt.tolerance_ticks {
                    consider(edge);
                }
            }
        }
    }
    best
}

fn sort_by_start(notes: &mut [Note]) {
    notes.sort_by_key(|n| n.start_tick);
}

/// Each start moved towards the grid by `strength` (0 none, 1 onto it): full quantise removes the
/// timing that made a performance one. NOT clamped at 0: tick 0 is the content origin.
pub fn quantise(mut notes: Vec<Note>, division: i64, strength: f64, swing: f64) -> Vec<Note> {
    let s = strength.clamp(0.0, 1.0);
    for n in &mut notes {
        let target = snap_swung(n.start_tick, division, swing);
        n.start_tick += ((target - n.start_tick) as f64 * s).round() as i64;
    }
    sort_by_start(&mut notes);
    notes
}

/// Each END towards the grid, the start kept: a late release is a different mistake from a late
/// attack. Never shortened out of existence: one tick at least.
pub fn quantise_ends(mut notes: Vec<Note>, division: i64, strength: f64, swing: f64) -> Vec<Note> {
    let s = strength.clamp(0.0, 1.0);
    for n in &mut notes {
        let target = snap_swung(n.end_tick(), division, swing);
        let end = n.end_tick() + ((target - n.end_tick()) as f64 * s).round() as i64;
        n.length_ticks = (end - n.start_tick).max(1);
    }
    notes
}

/// Pitches shifted, CLAMPED at the ends rather than wrapped.
pub fn transpose(mut notes: Vec<Note>, semitones: i32) -> Vec<Note> {
    for n in &mut notes {
        n.note_number = (n.note_number + semitones).clamp(0, 127);
    }
    notes
}

/// Each note stretched to meet the next start; the last left alone, an overlap left alone.
pub fn legato(mut notes: Vec<Note>) -> Vec<Note> {
    sort_by_start(&mut notes);
    for i in 0..notes.len().saturating_sub(1) {
        let next = notes[i + 1].start_tick;
        if notes[i].end_tick() < next {
            notes[i].length_ticks = next - notes[i].start_tick;
        }
    }
    notes
}

// --- selection and bulk edits ----------------------------------------------------------------------

/// Sorted, unique indices.
pub type Selection = Vec<usize>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edit {
    pub notes: Vec<Note>,
    pub selection: Selection,
}

pub fn is_selected(sel: &[usize], i: usize) -> bool {
    sel.contains(&i)
}

/// The notes sorted with the selection carried through the sort: every bulk edit ends here.
pub fn sort_carrying_selection(notes: Vec<Note>, picked: &[bool]) -> Edit {
    let mut zipped: Vec<(Note, bool)> = notes
        .into_iter()
        .enumerate()
        .map(|(i, n)| (n, picked.get(i).copied().unwrap_or(false)))
        .collect();
    zipped.sort_by_key(|(n, _)| n.start_tick);
    let mut out = Edit::default();
    for (i, (n, p)) in zipped.into_iter().enumerate() {
        out.notes.push(n);
        if p {
            out.selection.push(i);
        }
    }
    out
}

pub fn marks(count: usize, sel: &[usize]) -> Vec<bool> {
    let mut picked = vec![false; count];
    for &i in sel {
        if i < count {
            picked[i] = true;
        }
    }
    picked
}

/// The selection moved in time and pitch as one edit: pitch clamps for the WHOLE selection (a chord
/// at 127 is not flattened into a unison), time does not clamp.
pub fn move_selected(
    mut notes: Vec<Note>,
    sel: &[usize],
    delta_ticks: i64,
    delta_semitones: i32,
) -> Edit {
    let picked = marks(notes.len(), sel);
    let mut allowed = delta_semitones;
    for (n, p) in notes.iter().zip(&picked) {
        if *p {
            allowed = match delta_semitones {
                d if d > 0 => allowed.min(127 - n.note_number),
                d if d < 0 => allowed.max(-n.note_number),
                _ => 0,
            };
        }
    }
    for (n, p) in notes.iter_mut().zip(&picked) {
        if *p {
            n.start_tick += delta_ticks;
            n.note_number += allowed;
        }
    }
    sort_carrying_selection(notes, &picked)
}

/// Every selected note lengthened or shortened by the same amount, never below `min_ticks`.
pub fn resize_selected(mut notes: Vec<Note>, sel: &[usize], delta: i64, min_ticks: i64) -> Edit {
    let picked = marks(notes.len(), sel);
    let floor = min_ticks.max(1);
    for (n, p) in notes.iter_mut().zip(&picked) {
        if *p {
            n.length_ticks = (n.length_ticks + delta).max(floor);
        }
    }
    sort_carrying_selection(notes, &picked)
}

/// Every selected START moved, each END kept.
pub fn resize_selected_from_start(
    mut notes: Vec<Note>,
    sel: &[usize],
    delta: i64,
    min_ticks: i64,
) -> Edit {
    let picked = marks(notes.len(), sel);
    let floor = min_ticks.max(1);
    for (n, p) in notes.iter_mut().zip(&picked) {
        if *p {
            let end = n.end_tick();
            let start = (n.start_tick + delta).min(end - floor);
            n.start_tick = start;
            n.length_ticks = end - start;
        }
    }
    sort_carrying_selection(notes, &picked)
}

/// The note on the same pitch butted against `index`'s start (exactly), if any.
pub fn butted_before(notes: &[Note], index: usize) -> Option<usize> {
    let n = notes.get(index)?;
    (0..notes.len()).find(|&i| {
        i != index && notes[i].note_number == n.note_number && notes[i].end_tick() == n.start_tick
    })
}

pub fn butted_after(notes: &[Note], index: usize) -> Option<usize> {
    let n = notes.get(index)?;
    (0..notes.len()).find(|&i| {
        i != index && notes[i].note_number == n.note_number && notes[i].start_tick == n.end_tick()
    })
}

/// The boundary two butted notes share, moved as one edit; clamped so neither note vanishes.
pub fn move_boundary(
    mut notes: Vec<Note>,
    sel: &[usize],
    left: Option<usize>,
    right: Option<usize>,
    mut new_tick: i64,
    min_ticks: i64,
) -> Edit {
    let floor = min_ticks.max(1);
    let left = left.filter(|i| *i < notes.len());
    let right = right.filter(|i| *i < notes.len());
    if let Some(l) = left {
        new_tick = new_tick.max(notes[l].start_tick + floor);
    }
    if let Some(r) = right {
        new_tick = new_tick.min(notes[r].end_tick() - floor);
    }
    if let Some(l) = left {
        notes[l].length_ticks = new_tick - notes[l].start_tick;
    }
    if let Some(r) = right {
        let end = notes[r].end_tick();
        notes[r].start_tick = new_tick;
        notes[r].length_ticks = end - new_tick;
    }
    let picked = marks(notes.len(), sel);
    sort_carrying_selection(notes, &picked)
}

pub fn set_length_of_selected(mut notes: Vec<Note>, sel: &[usize], length: i64) -> Edit {
    let picked = marks(notes.len(), sel);
    for (n, p) in notes.iter_mut().zip(&picked) {
        if *p {
            n.length_ticks = length.max(1);
        }
    }
    sort_carrying_selection(notes, &picked)
}

/// Each selected velocity nudged from its own value.
pub fn nudge_velocity_of_selected(mut notes: Vec<Note>, sel: &[usize], delta: i32) -> Edit {
    let picked = marks(notes.len(), sel);
    for (n, p) in notes.iter_mut().zip(&picked) {
        if *p {
            n.velocity = (n.velocity + delta).clamp(1, 127);
        }
    }
    sort_carrying_selection(notes, &picked)
}

pub fn set_velocity_of_selected(mut notes: Vec<Note>, sel: &[usize], velocity: i32) -> Edit {
    let picked = marks(notes.len(), sel);
    for (n, p) in notes.iter_mut().zip(&picked) {
        if *p {
            n.velocity = velocity.clamp(1, 127);
        }
    }
    sort_carrying_selection(notes, &picked)
}

/// The selected notes removed, NOTHING left selected.
pub fn delete_selected(notes: Vec<Note>, sel: &[usize]) -> Edit {
    let picked = marks(notes.len(), sel);
    Edit {
        notes: notes
            .into_iter()
            .zip(picked)
            .filter(|(_, p)| !p)
            .map(|(n, _)| n)
            .collect(),
        selection: Vec::new(),
    }
}

/// The selected notes rebased so the earliest starts at 0: a clipboard pasteable anywhere.
pub fn copy_selected(notes: &[Note], sel: &[usize]) -> Vec<Note> {
    let mut out: Vec<Note> = sel.iter().filter_map(|&i| notes.get(i).copied()).collect();
    if let Some(earliest) = out.iter().map(|n| n.start_tick).min() {
        for n in &mut out {
            n.start_tick -= earliest;
        }
    }
    sort_by_start(&mut out);
    out
}

/// The clipboard at `at`, and what was pasted SELECTED, so the next gesture moves it.
pub fn paste(mut notes: Vec<Note>, clipboard: &[Note], at: i64) -> Edit {
    let mut picked = vec![false; notes.len()];
    for c in clipboard {
        let mut n = *c;
        n.start_tick += at;
        notes.push(n);
        picked.push(true);
    }
    sort_carrying_selection(notes, &picked)
}

/// A copy right after the selection's own span, selected.
pub fn duplicate_selected(notes: Vec<Note>, sel: &[usize]) -> Edit {
    let clip = copy_selected(&notes, sel);
    if clip.is_empty() {
        let picked = marks(notes.len(), sel);
        return sort_carrying_selection(notes, &picked);
    }
    let earliest = sel
        .iter()
        .filter_map(|&i| notes.get(i))
        .map(|n| n.start_tick)
        .min()
        .unwrap_or(0);
    let span = clip
        .iter()
        .map(|c| c.start_tick + c.length_ticks)
        .max()
        .unwrap_or(0);
    paste(notes, &clip, earliest + span)
}

/// Quantise scoped to the selection, or everything when there is none.
pub fn quantise_selected(
    mut notes: Vec<Note>,
    sel: &[usize],
    division: i64,
    strength: f64,
    swing: f64,
) -> Edit {
    let picked = marks(notes.len(), sel);
    let all = sel.is_empty();
    let s = strength.clamp(0.0, 1.0);
    for (n, p) in notes.iter_mut().zip(&picked) {
        if all || *p {
            let target = snap_swung(n.start_tick, division, swing);
            n.start_tick += ((target - n.start_tick) as f64 * s).round() as i64;
        }
    }
    sort_carrying_selection(notes, &picked)
}

/// Ends quantised one note at a time through `quantise_ends`, so its rule has one implementation.
pub fn quantise_ends_selected(
    mut notes: Vec<Note>,
    sel: &[usize],
    division: i64,
    strength: f64,
    swing: f64,
) -> Edit {
    let picked = marks(notes.len(), sel);
    let all = sel.is_empty();
    for (n, p) in notes.iter_mut().zip(&picked) {
        if all || *p {
            *n = quantise_ends(vec![*n], division, strength, swing)[0];
        }
    }
    sort_carrying_selection(notes, &picked)
}

/// How far a humanise may move things; 0 leaves that field alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HumanizeOptions {
    pub timing_ticks: i64,
    pub velocity: i32,
}

impl Default for HumanizeOptions {
    fn default() -> Self {
        Self {
            timing_ticks: PQ / 32,
            velocity: 8,
        }
    }
}

/// The draws of one humanise, from its seed: SplitMix64 (Steele, Lea and Flood, 2014).
struct Draws(u64);

impl Draws {
    /// Uniform in -1..1.
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        // The top 53 bits are a whole double in 0..1.
        (z >> 11) as f64 * (2.0 / (1u64 << 53) as f64) - 1.0
    }
}

/// Each note pushed slightly off, deterministically from `seed`, in place and WITHOUT sorting.
/// Triangular offsets (the mean of two draws), so the extremes are rare, as a hand misses; the whole
/// note moves, its length kept; velocity never reaches 0 (a note-on at 0 is a note-off).
pub fn humanize_in_place(notes: &mut [Note], opt: HumanizeOptions, seed: u32) {
    let mut draws = Draws(u64::from(seed));
    let mut draw = |range: i64| -> i64 {
        if range <= 0 {
            return 0;
        }
        ((draws.next() + draws.next()) * 0.5 * range as f64).round() as i64
    };
    for n in notes.iter_mut() {
        let dt = draw(opt.timing_ticks.max(0));
        let dv = draw(i64::from(opt.velocity.max(0)));
        n.start_tick += dt;
        n.velocity = (i64::from(n.velocity) + dv).clamp(1, 127) as i32;
    }
}

pub fn humanize(mut notes: Vec<Note>, opt: HumanizeOptions, seed: u32) -> Vec<Note> {
    humanize_in_place(&mut notes, opt, seed);
    sort_by_start(&mut notes);
    notes
}

/// Humanise scoped to the selection (or everything), the chosen notes drawn as ONE sequence.
pub fn humanize_selected(
    mut notes: Vec<Note>,
    sel: &[usize],
    opt: HumanizeOptions,
    seed: u32,
) -> Edit {
    let picked = marks(notes.len(), sel);
    let all = sel.is_empty();
    let where_: Vec<usize> = (0..notes.len()).filter(|&i| all || picked[i]).collect();
    let mut chosen: Vec<Note> = where_.iter().map(|&i| notes[i]).collect();
    humanize_in_place(&mut chosen, opt, seed);
    for (k, &i) in where_.iter().enumerate() {
        notes[i] = chosen[k];
    }
    sort_carrying_selection(notes, &picked)
}

/// Legato scoped to the selection: a note meets the next note in the CLIP, selected or not.
pub fn legato_selected(notes: Vec<Note>, sel: &[usize]) -> Edit {
    let picked = marks(notes.len(), sel);
    let all = sel.is_empty();
    let mut sorted = sort_carrying_selection(notes, &picked);
    let after = marks(sorted.notes.len(), &sorted.selection);
    let starts: Vec<i64> = sorted.notes.iter().map(|n| n.start_tick).collect();
    for ((n, &next), &chosen) in sorted
        .notes
        .iter_mut()
        .zip(&starts[1.min(starts.len())..])
        .zip(&after)
    {
        if (all || chosen) && n.end_tick() < next {
            n.length_ticks = next - n.start_tick;
        }
    }
    sorted
}

/// Every note whose rectangle meets the box, in pitch AND time.
pub fn notes_in_rect(
    notes: &[Note],
    view: &PianoRollView,
    mut x0: f64,
    mut y0: f64,
    mut x1: f64,
    mut y1: f64,
) -> Selection {
    if x1 < x0 {
        std::mem::swap(&mut x0, &mut x1);
    }
    if y1 < y0 {
        std::mem::swap(&mut y0, &mut y1);
    }
    let (from, to) = (view.x_to_tick(x0), view.x_to_tick(x1));
    let (hi, lo) = (view.y_to_note(y0), view.y_to_note(y1));
    (0..notes.len())
        .filter(|&i| {
            let n = &notes[i];
            n.note_number >= lo && n.note_number <= hi && n.end_tick() > from && n.start_tick < to
        })
        .collect()
}

/// Every note the tick passes THROUGH cut in two, both halves selected; scoped to the selection
/// when there is one.
pub fn split_at(notes: Vec<Note>, sel: &[usize], tick: i64) -> Edit {
    let scoped = marks(notes.len(), sel);
    let scope = !sel.is_empty();
    let mut out = Vec::new();
    let mut picked = Vec::new();
    for (i, n) in notes.into_iter().enumerate() {
        if (!scope || scoped[i]) && n.start_tick < tick && n.end_tick() > tick {
            let mut left = n;
            let mut right = n;
            left.length_ticks = tick - n.start_tick;
            right.start_tick = tick;
            right.length_ticks = n.end_tick() - tick;
            out.extend([left, right]);
            picked.extend([true, true]);
        } else {
            out.push(n);
            picked.push(scoped[i]);
        }
    }
    sort_carrying_selection(out, &picked)
}

/// The velocity line inside a row: 127 at the top, 1 at the bottom.
pub fn velocity_line_y(velocity: i32, row_top: f64, row_height: f64) -> f64 {
    let t = f64::from(velocity.clamp(1, 127) - 1) / 126.0;
    row_top + (1.0 - t) * row_height
}

pub fn velocity_for_y(y: f64, row_top: f64, row_height: f64) -> i32 {
    if row_height <= 0.0 {
        return 100;
    }
    let t = (1.0 - (y - row_top) / row_height).clamp(0.0, 1.0);
    ((1.0 + t * 126.0).round() as i32).clamp(1, 127)
}

/// Whether a row is tall enough for its line to be seen and hit; which gesture a press means is
/// decided by its first movement (vertical: velocity), not by a threshold.
pub fn velocity_line_is_grabbable(row_height: f64) -> bool {
    row_height >= 5.0
}

/// Half the grab band: a share of the row, between 2 and 4 pixels.
pub fn velocity_line_grab(row_height: f64) -> f64 {
    (row_height * 0.3).clamp(2.0, 4.0)
}

/// The note under (x, y), searched from the LAST so the one drawn on top is picked.
pub fn hit_test(notes: &[Note], view: &PianoRollView, x: f64, y: f64) -> Option<usize> {
    let note = view.y_to_note(y);
    let tick = view.x_to_tick(x);
    (0..notes.len()).rev().find(|&i| {
        notes[i].note_number == note && tick >= notes[i].start_tick && tick < notes[i].end_tick()
    })
}
