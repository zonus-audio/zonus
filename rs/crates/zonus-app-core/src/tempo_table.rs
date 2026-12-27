//! The Tempo Map table, as data (the C++ `TempoMapTable`): a row per tempo point, sorted by beat --
//! its number, its position as Bar:Beat:Tick, its BPM and its kind -- and the verbs under it: add
//! a change, and Delete / Average BPM / Merge / Snap to Grid on the selection the table shares with
//! the tempo lane (`timeline_menus::perform_tempo`, the lane menu's own). A row is edited in the
//! tempo point's editor (`tempo_point_edit`), opened by activating it; a click on its Type flips
//! ramp and jump, a click on its × removes it (C++ `cellClicked`), the start anchor excepted.

use zonus_model::project::Project;

use crate::music_time::beat_to_bbt;
use crate::timeline_menus as tm;
use crate::view_state::ViewState;

/// The columns: "#", the position, the BPM, the kind, and the row's ×.
pub const COLUMNS: [(&str, f32); 5] = [
    ("#", 40.0),
    ("Position (bar:beat:tick)", 170.0),
    ("Tempo (BPM)", 96.0),
    ("Type", 72.0),
    ("", 32.0),
];

/// The Type column: a click flips ramp and jump.
pub const TYPE_COLUMN: usize = 3;
/// The × column: a click removes the row's point.
pub const DELETE_COLUMN: usize = 4;

/// Every row's five cells; the start anchor (row 0) has no ×, it cannot be removed.
pub fn rows(project: &Project) -> Vec<[String; 5]> {
    let meter = project.meter_map();
    project
        .tempo_map()
        .points()
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let b = beat_to_bbt(&meter, p.beat);
            [
                (i + 1).to_string(),
                format!("{}:{}:{}", b.bar, b.beat, b.tick),
                format!("{:.2}", p.bpm),
                if p.ramp { "Ramp" } else { "Jump" }.to_string(),
                if i == 0 { "" } else { "\u{d7}" }.to_string(),
            ]
        })
        .collect()
}

/// The verbs under the table, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableVerb {
    Delete,
    Average,
    Merge,
    Snap,
    Add,
}

pub const VERBS: [(TableVerb, &str); 5] = [
    (TableVerb::Delete, "Delete Selected"),
    (TableVerb::Average, "Average BPM"),
    (TableVerb::Merge, "Merge to One"),
    (TableVerb::Snap, "Snap to Grid"),
    (TableVerb::Add, "+ Add tempo change"),
];

/// Whether each verb can act on the selection: the anchor (the first point) is never deleted or
/// snapped, averaging and merging want two points.
pub fn enabled(view: &ViewState, verb: TableVerb) -> bool {
    let sel = view.selected_tempo_points();
    let n = sel.len();
    let past_anchor = if sel.contains(&0) { n > 1 } else { n > 0 };
    match verb {
        TableVerb::Delete | TableVerb::Snap => past_anchor,
        TableVerb::Average | TableVerb::Merge => n > 1,
        TableVerb::Add => true,
    }
}

/// A verb carried out; true when the project changed. Add puts a change a 4/4 bar past the last
/// point, at its tempo.
pub fn perform(project: &mut Project, view: &mut ViewState, verb: TableVerb) -> bool {
    let id = match verb {
        TableVerb::Add => {
            let map = project.tempo_map();
            let (beat, bpm) = map
                .points()
                .last()
                .map_or((0.0, 120.0), |p| (p.beat + 4.0, p.bpm));
            project.add_tempo_point(beat, bpm, true);
            return true;
        }
        TableVerb::Delete => tm::TEMPO_DELETE,
        TableVerb::Average => tm::TEMPO_AVERAGE,
        TableVerb::Merge => tm::TEMPO_MERGE,
        TableVerb::Snap => tm::TEMPO_SNAP,
    };
    tm::perform_tempo(project, view, id, 0)
}

/// A click on cell `column` of row `row` (C++ `TempoMapTable::cellClicked`): Type flips the
/// point's ramp and jump, × removes the point -- never the start anchor -- and lets the selection
/// go, its indices having shifted. True when the project changed; each one undo step.
pub fn cell_clicked(
    project: &mut Project,
    view: &mut ViewState,
    row: usize,
    column: usize,
) -> bool {
    let points = project.tempo_map().points().to_vec();
    let Some(p) = points.get(row) else {
        return false;
    };
    match column {
        TYPE_COLUMN => {
            project.set_tempo_point_ramp(row as i32, !p.ramp);
            true
        }
        DELETE_COLUMN if row > 0 => {
            project.remove_tempo_point(row as i32);
            view.clear_tempo_point_selection();
            true
        }
        _ => false,
    }
}
