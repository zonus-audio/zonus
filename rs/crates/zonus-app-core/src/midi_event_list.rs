//! The event list without a table (the C++ `model/MidiEventListModel`): what the rows are, what
//! each cell says, and what typing into one does.
//!
//! Rows span two lists: a clip keeps notes and events apart (a note has a length, a controller is a
//! point), so a row names which list it came from and its index there, and the rows are sorted by
//! tick with the two interleaved.

use zonus_model::meter_map::MeterMap;
use zonus_model::midi_clip::{ClipEvent, EventType, MidiClip, Note};
use zonus_model::tempo_map::PPQN;

use crate::typed_number::{contains_only, int_value, round_to_int};

const PQ: i64 = PPQN as i64;

/// The two lists together, because every edit here can touch either.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Lists {
    pub notes: Vec<Note>,
    pub events: Vec<ClipEvent>,
}

impl Lists {
    pub fn from_clip(c: &MidiClip) -> Self {
        Self {
            notes: c.notes().to_vec(),
            events: c.events().to_vec(),
        }
    }

    /// The clip with its contents replaced and its geometry untouched.
    pub fn into_clip(&self, mut clip: MidiClip) -> MidiClip {
        clip.clear();
        for n in &self.notes {
            clip.add_note(*n);
        }
        for e in &self.events {
            clip.add_event(*e);
        }
        clip
    }
}

/// C++ `engine::Note{}`.
pub fn default_note() -> Note {
    Note {
        start_tick: 0,
        length_ticks: PQ / 4,
        note_number: 60,
        velocity: 100,
        channel: 1,
    }
}

/// C++ `engine::ClipEvent{}`.
pub fn default_event() -> ClipEvent {
    ClipEvent {
        tick: 0,
        kind: EventType::Controller,
        channel: 1,
        a: 0,
        b: 0,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowKind {
    Note,
    Event,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub kind: RowKind,
    /// Into `notes` or `events`.
    pub index: usize,
    /// What it is sorted by.
    pub tick: i64,
}

/// The columns, in the order shown. `DataA`/`DataB` are generic on purpose: what they hold depends
/// on the row's type, which the Type column states.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Column {
    Position,
    Type,
    Channel,
    DataA,
    DataB,
    Length,
}

impl Column {
    pub const ALL: [Column; 6] = [
        Column::Position,
        Column::Type,
        Column::Channel,
        Column::DataA,
        Column::DataB,
        Column::Length,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Column::Position => "Position",
            Column::Type => "Type",
            Column::Channel => "Ch",
            Column::DataA => "Data 1",
            Column::DataB => "Data 2",
            Column::Length => "Length",
        }
    }
}

/// Sorted by tick, notes and events interleaved; stable, so a tie keeps its order across rebuilds.
pub fn build(l: &Lists) -> Vec<Row> {
    let mut rows: Vec<Row> = l
        .notes
        .iter()
        .enumerate()
        .map(|(i, n)| Row {
            kind: RowKind::Note,
            index: i,
            tick: n.start_tick,
        })
        .chain(l.events.iter().enumerate().map(|(i, e)| Row {
            kind: RowKind::Event,
            index: i,
            tick: e.tick,
        }))
        .collect();
    rows.sort_by_key(|r| r.tick);
    rows
}

// --- positions --------------------------------------------------------------------------------------

/// BAR:BEAT:TICK on the TIMELINE, through the meter: `shift_ticks` is
/// `timeline_start_tick - window_offset_tick`, what turns a content tick into a timeline one.
pub fn position_text(clip_tick: i64, meter: &MeterMap, shift_ticks: i64) -> String {
    let beats = (clip_tick + shift_ticks) as f64 / PQ as f64;
    let pos = meter.position_at(beats);
    let tick = round_to_int(pos.phase * PQ as f64).clamp(0, PPQN - 1);
    format!("{:03}:{}:{:03}", pos.bar + 1, pos.beat + 1, tick)
}

/// Accepts `"017:3:240"` and a plain tick count; None for anything else, never a guess.
pub fn parse_position(text: &str, meter: &MeterMap, shift_ticks: i64) -> Option<i64> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if !t.contains(':') {
        return contains_only(t, "-0123456789").then(|| int_value(t));
    }
    let parts: Vec<&str> = t.split(':').map(str::trim).collect();
    if parts.len() != 3
        || parts
            .iter()
            .any(|p| p.is_empty() || !contains_only(p, "-0123456789"))
    {
        return None;
    }
    let bar = int_value(parts[0]) as i32 - 1;
    let beat = int_value(parts[1]) as i32 - 1;
    let tick = int_value(parts[2]) as i32;
    // The inverse of the display through the SAME meter: in 6/8 a felt beat is a dotted quarter.
    let bar_start = meter.bar_start_beat(bar);
    let beat_len = meter.meter_at(bar_start).beat_length_in_beats();
    let quarters = bar_start + (f64::from(beat) + f64::from(tick) / PQ as f64) * beat_len;
    Some((quarters * PQ as f64).round() as i64 - shift_ticks)
}

/// A DURATION has no bar to belong to: beats and ticks.
pub fn duration_text(ticks: i64) -> String {
    format!("{}:{:03}", (ticks / PQ) as i32, ((ticks % PQ) as i32).abs())
}

pub fn parse_duration(text: &str) -> Option<i64> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    let Some((beat, tick)) = t.split_once(':') else {
        return contains_only(t, "-0123456789").then(|| int_value(t));
    };
    let (beat, tick) = (beat.trim(), tick.trim());
    if beat.is_empty()
        || tick.is_empty()
        || !contains_only(beat, "-0123456789")
        || !contains_only(tick, "0123456789")
    {
        return None;
    }
    Some(int_value(beat) * PQ + int_value(tick))
}

// --- note names -------------------------------------------------------------------------------------

/// Sharps, middle C is C4 ; empty outside 0..127.
pub fn note_name(note: i32) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    if !(0..128).contains(&note) {
        return String::new();
    }
    format!("{}{}", NAMES[(note % 12) as usize], note / 12 - 1)
}

/// `"C#4"`, `"Db-1"` and `"60"`; None for anything else or a note outside MIDI.
pub fn parse_note(text: &str) -> Option<i32> {
    let t = text.trim();
    if t.is_empty() {
        return None;
    }
    if contains_only(t, "0123456789") {
        return Some((int_value(t).clamp(0, 127)) as i32);
    }
    const SEMIS: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];
    let chars: Vec<char> = t.chars().collect();
    let letter = "CDEFGAB".find(chars[0].to_ascii_uppercase())?;
    let mut semitone = SEMIS[letter];
    let mut i = 1;
    match chars.get(1) {
        Some('#' | 's') => {
            semitone += 1;
            i += 1;
        }
        Some('b' | 'B') => {
            semitone -= 1;
            i += 1;
        }
        _ => {}
    }
    let octave: String = chars[i..].iter().collect();
    let octave = octave.trim();
    if octave.is_empty() || !contains_only(octave, "-0123456789") {
        return None;
    }
    let n = (int_value(octave) as i32 + 1) * 12 + semitone;
    (0..=127).contains(&n).then_some(n)
}

// --- what each cell says ----------------------------------------------------------------------------

pub fn type_name(t: EventType) -> &'static str {
    match t {
        EventType::Controller => "CC",
        EventType::PitchBend => "Pitch Bend",
        EventType::ProgramChange => "Program",
        EventType::ChannelPressure => "Ch Pressure",
        EventType::PolyPressure => "Poly Pressure",
    }
}

/// Every type a row may be, in the order the "add" menu offers them.
pub const ALL_TYPE_NAMES: [&str; 6] = [
    "Note",
    "CC",
    "Pitch Bend",
    "Program",
    "Ch Pressure",
    "Poly Pressure",
];

/// What a position means: the meter that names the bars and where the clip sits, bundled so a
/// caller cannot pass one and forget the other.
#[derive(Clone, Copy, Debug, Default)]
pub struct PositionContext<'a> {
    pub meter: Option<&'a MeterMap>,
    /// `timeline_start_tick - window_offset_tick`.
    pub shift_ticks: i64,
}

impl PositionContext<'_> {
    fn text(&self, tick: i64) -> String {
        match self.meter {
            Some(m) => position_text(tick, m, self.shift_ticks),
            None => duration_text(tick),
        }
    }
}

pub fn cell_text(l: &Lists, r: &Row, c: Column, ctx: &PositionContext) -> String {
    if r.kind == RowKind::Note {
        let Some(n) = l.notes.get(r.index) else {
            return String::new();
        };
        return match c {
            Column::Position => ctx.text(n.start_tick),
            Column::Type => "Note".into(),
            Column::Channel => n.channel.to_string(),
            Column::DataA => note_name(n.note_number),
            Column::DataB => n.velocity.to_string(),
            Column::Length => duration_text(n.length_ticks),
        };
    }
    let Some(e) = l.events.get(r.index) else {
        return String::new();
    };
    match c {
        Column::Position => ctx.text(e.tick),
        Column::Type => type_name(e.kind).into(),
        Column::Channel => e.channel.to_string(),
        // Blank where a field has no meaning for the type: a zero is a value somebody would edit.
        Column::DataA => match e.kind {
            EventType::Controller | EventType::ProgramChange => e.a.to_string(),
            EventType::PolyPressure => note_name(e.a),
            EventType::PitchBend | EventType::ChannelPressure => String::new(),
        },
        Column::DataB if e.kind == EventType::ProgramChange => String::new(),
        Column::DataB => e.b.to_string(),
        Column::Length => String::new(), // an event is a point in time
    }
}

/// False where a cell holds nothing to edit, so the view refuses the click.
pub fn is_editable(l: &Lists, r: &Row, c: Column) -> bool {
    if matches!(c, Column::Position | Column::Type | Column::Channel) {
        return true;
    }
    if r.kind == RowKind::Note {
        return matches!(c, Column::DataA | Column::DataB | Column::Length);
    }
    let Some(e) = l.events.get(r.index) else {
        return false;
    };
    match c {
        Column::Length => false,
        Column::DataA => matches!(
            e.kind,
            EventType::Controller | EventType::ProgramChange | EventType::PolyPressure
        ),
        _ => e.kind != EventType::ProgramChange,
    }
}

// --- edits ------------------------------------------------------------------------------------------

/// A row converted to another type: tick and channel kept, the data DEFAULTED rather than
/// reinterpreted (a velocity of 100 must not become controller 100).
pub fn set_row_type(l: &mut Lists, r: &Row, wanted: &str) {
    let wants_note = wanted == "Note";
    let (tick, channel);
    if r.kind == RowKind::Note {
        let Some(n) = l.notes.get(r.index) else {
            return;
        };
        (tick, channel) = (n.start_tick, n.channel);
        if wants_note {
            return;
        }
        l.notes.remove(r.index);
    } else {
        let Some(e) = l.events.get(r.index) else {
            return;
        };
        (tick, channel) = (e.tick, e.channel);
        if !wants_note && type_name(e.kind) == wanted {
            return;
        }
        l.events.remove(r.index);
    }

    if wants_note {
        l.notes.push(Note {
            start_tick: tick,
            channel,
            ..default_note()
        });
        l.notes.sort_by_key(|n| n.start_tick);
        return;
    }
    let (kind, a, b) = match wanted {
        "CC" => (EventType::Controller, 1, 64),
        "Pitch Bend" => (EventType::PitchBend, 0, 8192), // centre
        "Program" => (EventType::ProgramChange, 0, 0),
        "Ch Pressure" => (EventType::ChannelPressure, 0, 64),
        "Poly Pressure" => (EventType::PolyPressure, 60, 64),
        _ => return,
    };
    l.events.push(ClipEvent {
        tick,
        kind,
        channel,
        a,
        b,
    });
    l.events.sort_by_key(|e| e.tick);
}

/// Text typed into a cell. False when it is not a value for that column, and then NOTHING changed.
pub fn set_cell(l: &mut Lists, r: &Row, c: Column, text: &str, ctx: &PositionContext) -> bool {
    if !is_editable(l, r, c) {
        return false;
    }
    let as_int = |lo: i32, hi: i32| -> Option<i32> {
        let t = text.trim();
        (!t.is_empty() && contains_only(t, "-0123456789"))
            .then(|| (int_value(t) as i32).clamp(lo, hi))
    };
    let position = || {
        ctx.meter
            .and_then(|m| parse_position(text, m, ctx.shift_ticks))
    };
    if c == Column::Type {
        set_row_type(l, r, text.trim());
        return true;
    }

    fn put<T>(slot: &mut T, v: Option<T>) -> bool {
        v.map(|v| *slot = v).is_some()
    }

    if r.kind == RowKind::Note {
        let Some(n) = l.notes.get_mut(r.index) else {
            return false;
        };
        return match c {
            Column::Position => put(&mut n.start_tick, position()),
            Column::Channel => put(&mut n.channel, as_int(1, 16)),
            Column::DataA => put(&mut n.note_number, parse_note(text)),
            Column::DataB => put(&mut n.velocity, as_int(1, 127)),
            // Floored at one tick: a note of no length is not a note.
            Column::Length => put(&mut n.length_ticks, parse_duration(text).map(|v| v.max(1))),
            Column::Type => false,
        };
    }
    let Some(e) = l.events.get_mut(r.index) else {
        return false;
    };
    match c {
        Column::Position => put(&mut e.tick, position()),
        Column::Channel => put(&mut e.channel, as_int(1, 16)),
        Column::DataA if e.kind == EventType::PolyPressure => put(&mut e.a, parse_note(text)),
        Column::DataA => put(&mut e.a, as_int(0, 127)),
        // The range follows the TYPE: 14 bits for a bend, 7 for the rest.
        Column::DataB => {
            let hi = if e.kind == EventType::PitchBend {
                16383
            } else {
                127
            };
            put(&mut e.b, as_int(0, hi))
        }
        Column::Type | Column::Length => false,
    }
}

/// Where a row inserted before or after `row_index` goes: half way to the neighbour, a beat out
/// when there is none, the neighbour's own tick when the gap cannot be halved.
pub fn insert_tick(rows: &[Row], row_index: usize, before: bool) -> i64 {
    let Some(here) = rows.get(row_index).map(|r| r.tick) else {
        return 0;
    };
    let neighbour = if before {
        row_index.checked_sub(1)
    } else {
        Some(row_index + 1)
    };
    let Some(neighbour) = neighbour.and_then(|i| rows.get(i)).map(|r| r.tick) else {
        return if before { here - PQ } else { here + PQ };
    };
    let mid = neighbour + (here - neighbour) / 2;
    if mid == here { neighbour } else { mid }
}

/// A row of `wanted` at `tick`; the index it landed at in the rebuilt row list, so a view can
/// select what it made. None when the name is not one of ours.
///
/// An event row starts as a default event (CC 0, value 0) converted by `set_row_type` -- which keeps
/// it as it is when "CC" is asked for, so a new CC row is controller 0 at 0, not the 1/64 a converted
/// row gets. Kept as the C++ does it.
pub fn add_row(
    l: &mut Lists,
    wanted: &str,
    tick: i64,
    channel: i32,
    velocity: i32,
    length_ticks: i64,
) -> Option<usize> {
    if wanted == "Note" {
        l.notes.push(Note {
            start_tick: tick,
            channel: channel.clamp(1, 16),
            velocity: velocity.clamp(1, 127),
            length_ticks: length_ticks.max(1),
            ..default_note()
        });
        l.notes.sort_by_key(|n| n.start_tick);
    } else {
        l.events.push(ClipEvent {
            tick,
            channel: channel.clamp(1, 16),
            ..default_event()
        });
        l.events.sort_by_key(|e| e.tick);
        // Found again by tick: the sort moved it.
        let at = l.events.iter().position(|e| e.tick == tick)?;
        set_row_type(
            l,
            &Row {
                kind: RowKind::Event,
                index: at,
                tick,
            },
            wanted,
        );
    }
    build(l).iter().position(|r| r.tick == tick)
}

/// Rows removed by their position in the ROW list, together and back to front, because deleting
/// from one list renumbers the other's rows.
pub fn remove_rows(l: &mut Lists, mut row_indices: Vec<usize>) {
    let rows = build(l);
    row_indices.sort_unstable();
    row_indices.dedup();
    let (mut notes, mut events) = (Vec::new(), Vec::new());
    for r in row_indices.iter().filter_map(|&i| rows.get(i)) {
        match r.kind {
            RowKind::Note => notes.push(r.index),
            RowKind::Event => events.push(r.index),
        }
    }
    for &i in notes.iter().rev() {
        if i < l.notes.len() {
            l.notes.remove(i);
        }
    }
    for &i in events.iter().rev() {
        if i < l.events.len() {
            l.events.remove(i);
        }
    }
}
