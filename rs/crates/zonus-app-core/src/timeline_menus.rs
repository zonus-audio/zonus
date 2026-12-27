//! The tempo and marker lanes' right-click menus, as data (the C++ `TempoLane::showContextMenu`,
//! `MarkerLane::showMarkerMenu`, `showLaneMenu`). The tempo lane's acts on its selection -- delete
//! (never the start anchor), average, merge, snap to the grid -- and selects all, either side of the
//! playhead, or the rest. A marker's renames in place, colours, loops a region and deletes; the
//! lane's adds a marker where it was opened.
//!
//! Not yet: the tempo point editor (C++ opens it on a single point; here the point is selected and
//! the lane's menu shows), a custom colour.

use zonus_model::project::Project;

use crate::arrangement::Arrangement;
use crate::header_menu::{PALETTE, colours};
use crate::menu_rows::{MenuRow, item, item_if};
use crate::point_lane as pl;
use crate::view_state::ViewState;

const TEMPO: u32 = 0xF000_0000;
pub const TEMPO_DELETE: u32 = TEMPO + 1;
pub const TEMPO_AVERAGE: u32 = TEMPO + 2;
pub const TEMPO_MERGE: u32 = TEMPO + 3;
pub const TEMPO_SNAP: u32 = TEMPO + 4;
pub const TEMPO_SELECT_ALL: u32 = TEMPO + 5;
pub const TEMPO_SELECT_RIGHT: u32 = TEMPO + 6;
pub const TEMPO_SELECT_LEFT: u32 = TEMPO + 7;
pub const TEMPO_INVERT: u32 = TEMPO + 8;

const MARKER: u32 = 0xF100_0000;
pub const MARKER_RENAME: u32 = MARKER + 1;
/// The picker for a colour of one's own (C++ id 2).
pub const MARKER_COLOUR_CUSTOM: u32 = MARKER + 2;
pub const MARKER_COLOUR_DEFAULT: u32 = MARKER + 3;
pub const MARKER_DELETE: u32 = MARKER + 4;
pub const MARKER_LOOP: u32 = MARKER + 5;
pub const MARKER_COLOUR: u32 = MARKER + 100;
pub const MARKER_ADD: u32 = MARKER + 200;

/// What a marker menu's choice asks of the app beyond the project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkerOutcome {
    Edited,
    /// Open marker `index`'s name field.
    Rename(i32),
    /// Loop the transport over [start, end) and keep it in the project.
    Loop(i64, i64),
    Nothing,
}

/// The tempo lane's menu, on its selection.
pub fn tempo_menu(view: &ViewState) -> Vec<MenuRow> {
    let sel = view.selected_tempo_points();
    let multi = sel.len() > 1;
    // The start anchor can be neither deleted nor snapped.
    let deletable = if sel.contains(&0) {
        sel.len() > 1
    } else {
        !sel.is_empty()
    };
    vec![
        item_if(
            TEMPO_DELETE,
            if multi { "Delete Selected" } else { "Delete" },
            deletable,
        ),
        item_if(TEMPO_AVERAGE, "Average BPM", multi),
        item_if(TEMPO_MERGE, "Merge into One Point", multi),
        item_if(TEMPO_SNAP, "Snap to Grid", deletable),
        MenuRow::Separator,
        item(TEMPO_SELECT_ALL, "Select All"),
        item(TEMPO_SELECT_RIGHT, "Select All Right of Playhead"),
        item(TEMPO_SELECT_LEFT, "Select All Left of Playhead"),
        item(TEMPO_INVERT, "Invert Selection"),
    ]
}

/// A choice from the tempo lane's menu; `playhead` in samples. False when it changed nothing.
pub fn perform_tempo(project: &mut Project, view: &mut ViewState, id: u32, playhead: i64) -> bool {
    let sel = view.selected_tempo_points().to_vec();
    let map = project.tempo_map();
    let n = map.points().len();
    match id {
        TEMPO_DELETE => {
            project.remove_tempo_points(&sel);
            view.select_tempo_points(Vec::new());
        }
        TEMPO_AVERAGE => project.average_tempo_points_bpm(&sel),
        TEMPO_MERGE => {
            project.merge_tempo_points(&sel);
            view.select_tempo_points(Vec::new());
        }
        TEMPO_SNAP => {
            project.snap_tempo_points_to_grid(&sel);
            view.select_tempo_points(Vec::new());
        }
        TEMPO_SELECT_ALL => {
            view.select_tempo_points(pl::all_points(n).into_iter().map(|i| i as i32).collect())
        }
        TEMPO_SELECT_RIGHT | TEMPO_SELECT_LEFT => {
            // Both sides in grid beats, as the lane draws them.
            let at = map.time_to_beat(playhead as f64 / project.sample_rate().max(1.0));
            let right = id == TEMPO_SELECT_RIGHT;
            let chosen = map
                .points()
                .iter()
                .enumerate()
                .filter(|(_, p)| (map.grid_beat_for_point_beat(p.beat) >= at) == right)
                .map(|(i, _)| i as i32)
                .collect();
            view.select_tempo_points(chosen);
        }
        TEMPO_INVERT => {
            let sel: Vec<usize> = sel.iter().map(|i| *i as usize).collect();
            view.select_tempo_points(
                pl::inverted(&sel, n)
                    .into_iter()
                    .map(|i| i as i32)
                    .collect(),
            );
        }
        _ => return false,
    }
    true
}

/// The menu for marker `index`, or for the lane when None.
pub fn marker_menu(project: &Project, index: Option<i32>) -> Vec<MenuRow> {
    let Some(m) = index.and_then(|i| {
        usize::try_from(i)
            .ok()
            .and_then(|i| project.markers().markers().get(i).cloned())
    }) else {
        return vec![item(MARKER_ADD, "Add Marker Here")];
    };
    let mut rows = vec![
        item(MARKER_RENAME, "Rename"),
        MenuRow::Submenu {
            title: "Colour".into(),
            rows: colours(
                MARKER_COLOUR,
                MARKER_COLOUR_DEFAULT,
                MARKER_COLOUR_CUSTOM,
                m.colour,
            ),
        },
    ];
    if m.length > 0 {
        rows.push(MenuRow::Separator);
        rows.push(item(MARKER_LOOP, "Loop this Region"));
    }
    rows.push(MenuRow::Separator);
    rows.push(item(MARKER_DELETE, "Delete"));
    rows
}

/// A choice from a marker menu opened at strip x on marker `index` (None: the lane).
pub fn perform_marker(
    a: &Arrangement,
    project: &mut Project,
    view: &mut ViewState,
    index: Option<i32>,
    x: f32,
    id: u32,
) -> MarkerOutcome {
    if id == MARKER_ADD {
        let at = a.grid_sample_at_x(
            project,
            view,
            f64::from(x) + a.scroll_x,
            view.is_snap_enabled(),
        );
        let name = project.markers().suggest_name();
        let i = project.add_marker(at, &name, 0, 0);
        view.select_marker(i);
        return MarkerOutcome::Edited;
    }
    let Some(i) = index else {
        return MarkerOutcome::Nothing;
    };
    let Some(m) = usize::try_from(i)
        .ok()
        .and_then(|k| project.markers().markers().get(k).cloned())
    else {
        return MarkerOutcome::Nothing;
    };
    match id {
        MARKER_RENAME => MarkerOutcome::Rename(i),
        MARKER_LOOP if m.length > 0 => MarkerOutcome::Loop(m.start, m.start + m.length),
        MARKER_DELETE => {
            project.remove_marker(i);
            view.select_markers(Vec::new());
            MarkerOutcome::Edited
        }
        MARKER_COLOUR_DEFAULT => {
            project.set_marker_colour(i, 0);
            MarkerOutcome::Edited
        }
        x if (MARKER_COLOUR..MARKER_COLOUR + PALETTE.len() as u32).contains(&x) => {
            project.set_marker_colour(i, PALETTE[(x - MARKER_COLOUR) as usize].0);
            MarkerOutcome::Edited
        }
        _ => MarkerOutcome::Nothing,
    }
}

/// Whether an id is one of these menus'.
pub fn is_timeline_item(id: u32) -> bool {
    (TEMPO..TEMPO + 0x100).contains(&id) || (MARKER..MARKER + 0x1000).contains(&id)
}
