//! An envelope band's right-click menus, as data (the C++ `AutomationLane::showPointMenu`,
//! `showSegmentMenu`, `showBulkMenu`): on a point, the shape of the segment leaving it and its
//! removal; between two points, that segment's shape; elsewhere, the selection and the lane -- its
//! mode, bypass, height, colour, placement, hiding and removal, the lane's items the header
//! block's menu also offers (`header_menu`), performed by the same function.
//!
//! A point's value is typed beside it (`SET_VALUE`). The lane colour's Custom... is the app's, as in
//! the header block's menu: it opens the chooser.

use zonus_box::Uuid;
use zonus_model::automation_curve::{BEND, HOLD, LINEAR, SMOOTH};
use zonus_model::project::Project;
use zonus_model::typed_value;

use crate::arrangement::Arrangement;
use crate::arrangement_envelopes::Axis;
use crate::header_menu as hm;
use crate::menu_rows::{MenuRow, item, item_if, ticked};
use crate::point_lane as pl;
use crate::view_state::ViewState;

/// What the menu was opened on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvelopeMenuKind {
    Point(usize),
    Segment(usize),
    Lane,
}

const BASE: u32 = 0xE000_0000;
/// The shapes, in the menus' words: linear, smooth, fast at the start, fast at the end, hold.
pub const SHAPE: u32 = BASE + 1;
pub const STRAIGHTEN: u32 = BASE + 10;
pub const APPLY_TO_ALL: u32 = BASE + 11;
pub const DELETE_POINT: u32 = BASE + 12;
/// Typing the point's value beside it: the app opens the field (`envelope_value_field`).
pub const SET_VALUE: u32 = BASE + 13;
pub const DELETE_SELECTED: u32 = BASE + 20;
pub const SELECT_ALL: u32 = BASE + 21;
pub const INVERT: u32 = BASE + 22;
pub const CLEAR: u32 = BASE + 23;
pub const HEIGHT: u32 = BASE + 30;

/// A shape as the menus offer it, and as the curve stores it.
const SHAPES: [(&str, i32, f64); 5] = [
    ("Linear", LINEAR, 0.0),
    ("Smooth (ease both ends)", SMOOTH, 0.0),
    ("Fast at the start", BEND, 0.5),
    ("Fast at the end", BEND, -0.5),
    ("Hold (step)", HOLD, 0.0),
];
/// The lane heights offered: small, medium (the default, stored as 0), large.
const HEIGHTS: [(&str, i32); 3] = [("Small", 34), ("Medium", 0), ("Large", 110)];

/// Whether a stored shape is the one a menu row names.
fn is_shape(k: usize, curve: i32, tension: f64) -> bool {
    match k {
        2 => curve == BEND && tension > 0.0,
        3 => curve == BEND && tension < 0.0,
        _ => curve == SHAPES[k].1,
    }
}

fn shapes(curve: i32, tension: f64) -> Vec<MenuRow> {
    SHAPES
        .iter()
        .enumerate()
        .map(|(k, (name, ..))| ticked(SHAPE + k as u32, name, is_shape(k, curve, tension)))
        .collect()
}

/// The menu for `kind` in `lane`'s band.
pub fn envelope_menu(
    project: &Project,
    view: &ViewState,
    lane: Uuid,
    kind: EnvelopeMenuKind,
) -> Vec<MenuRow> {
    let pts = project.automation_points(lane);
    let owner = project.automation_owner_of(lane);
    let boolean = project.is_automation_target_boolean(owner, &project.automation_key(lane));
    match kind {
        EnvelopeMenuKind::Point(i) => {
            let Some(p) = pts.get(i) else {
                return Vec::new();
            };
            if boolean {
                return vec![item(DELETE_POINT, "Delete Point")];
            }
            let mut rows = vec![MenuRow::Header("Shape after this point".into())];
            rows.extend(shapes(p.curve, p.tension));
            rows.push(item_if(
                STRAIGHTEN,
                "Straighten",
                p.curve == BEND && p.tension != 0.0,
            ));
            rows.push(MenuRow::Separator);
            rows.push(item(SET_VALUE, "Set Value"));
            rows.push(item(DELETE_POINT, "Delete Point"));
            rows
        }
        EnvelopeMenuKind::Segment(i) => {
            let Some(p) = pts.get(i) else {
                return Vec::new();
            };
            let mut rows = vec![MenuRow::Header("Shape of this segment".into())];
            rows.extend(shapes(p.curve, p.tension));
            rows.push(item_if(
                STRAIGHTEN,
                "Straighten",
                p.curve == BEND && p.tension != 0.0,
            ));
            rows.push(MenuRow::Separator);
            rows.push(item(APPLY_TO_ALL, "Apply to Every Segment"));
            rows
        }
        EnvelopeMenuKind::Lane => {
            let sel = if view.selected_automation_lane() == Some(lane) {
                view.selected_automation_points().len()
            } else {
                0
            };
            let stored = project.automation_lane_height(lane);
            let mut rows = vec![
                item_if(DELETE_SELECTED, &format!("Delete {sel} point(s)"), sel > 0),
                item_if(SELECT_ALL, "Select All", !pts.is_empty()),
                item_if(INVERT, "Invert Selection", !pts.is_empty()),
                item_if(CLEAR, "Clear Selection", sel > 0),
                MenuRow::Separator,
                MenuRow::Submenu {
                    title: "Lane Height".into(),
                    rows: HEIGHTS
                        .iter()
                        .enumerate()
                        .map(|(k, (name, h))| {
                            let on = if *h == 0 { stored <= 0 } else { stored == *h };
                            ticked(HEIGHT + k as u32, name, on)
                        })
                        .collect(),
                },
            ];
            // The lane's own items, as its header block offers them, past their title.
            rows.extend(hm::envelope_menu(project, lane).into_iter().skip(1));
            rows
        }
    }
}

/// A choice from `kind`'s menu in `lane`'s band. False when it changed nothing.
pub fn perform(
    project: &mut Project,
    view: &mut ViewState,
    lane: Uuid,
    kind: EnvelopeMenuKind,
    id: u32,
) -> bool {
    let index = match kind {
        EnvelopeMenuKind::Point(i) | EnvelopeMenuKind::Segment(i) => i as i32,
        EnvelopeMenuKind::Lane => -1,
    };
    let n = project.automation_points(lane).len();
    let selected: Vec<usize> = if view.selected_automation_lane() == Some(lane) {
        view.selected_automation_points()
            .iter()
            .map(|i| *i as usize)
            .collect()
    } else {
        Vec::new()
    };
    let as_i32 = |v: Vec<usize>| v.into_iter().map(|i| i as i32).collect::<Vec<_>>();
    match id {
        x if (SHAPE..SHAPE + SHAPES.len() as u32).contains(&x) && index >= 0 => {
            let (_, curve, tension) = SHAPES[(x - SHAPE) as usize];
            project.set_automation_point_curve(lane, index, curve, tension);
        }
        STRAIGHTEN if index >= 0 => project.set_automation_point_curve(lane, index, BEND, 0.0),
        APPLY_TO_ALL if index >= 0 => {
            // This segment's shape, given to all of them, as one undo step.
            let mut pts = project.automation_points(lane);
            let Some(p) = pts.get(index as usize).copied() else {
                return false;
            };
            for q in &mut pts {
                q.curve = p.curve;
                q.tension = p.tension;
            }
            project.set_automation_points(lane, pts);
        }
        DELETE_POINT if index >= 0 => {
            view.clear_automation_point_selection();
            project.remove_automation_point(lane, index);
        }
        DELETE_SELECTED => {
            view.clear_automation_point_selection();
            project.remove_automation_points(lane, &as_i32(selected));
        }
        SELECT_ALL => view.select_automation_points(lane, as_i32(pl::all_points(n))),
        INVERT => view.select_automation_points(lane, as_i32(pl::inverted(&selected, n))),
        CLEAR => view.clear_automation_point_selection(),
        x if (HEIGHT..HEIGHT + HEIGHTS.len() as u32).contains(&x) => {
            project.set_automation_lane_height(lane, HEIGHTS[(x - HEIGHT) as usize].1)
        }
        x => {
            if x == hm::LANE_REMOVE {
                view.clear_automation_point_selection();
            }
            return hm::perform_envelope(project, lane, x);
        }
    }
    true
}

impl Arrangement {
    /// Where point `index` of `lane` is typed (`askForPointValue`): beside it, to its right on its
    /// own height, in the lanes strip; and the value as the field opens on it, in the target's own
    /// units.
    pub fn envelope_value_field(
        &self,
        project: &Project,
        view: &ViewState,
        lane: Uuid,
        index: usize,
    ) -> Option<((f32, f32, f32, f32), String)> {
        let (scene, _) = self.envelopes(project, view);
        let env = scene.envelopes.iter().find(|e| e.lane == lane)?;
        let node = env.nodes.get(index)?;
        let value = project.automation_points(lane).get(index)?.value;
        let owner = project.automation_owner_of(lane);
        let boolean = project.is_automation_target_boolean(owner, &project.automation_key(lane));
        let rect = (node.x + 8.0, env.y + node.y - 9.0, 64.0, 18.0);
        Some((rect, typed_value::shown(value, if boolean { 0 } else { 3 })))
    }
}

/// A value typed for point `index` of `lane`, which was at `pos` when the field opened (found again
/// by it if an undo moved the list): one undo step, clamped to the target's range. Text that is not
/// a number changes nothing -- read as zero it would be hard left or silence.
pub fn set_typed_value(
    project: &mut Project,
    lane: Uuid,
    index: usize,
    pos: i64,
    text: &str,
) -> bool {
    let Some(value) = typed_value::number(text) else {
        return false;
    };
    let pts = project.automation_points(lane);
    let Some(at) = (if pts.get(index).is_some_and(|p| p.pos == pos) {
        Some(index)
    } else {
        pts.iter().position(|p| p.pos == pos)
    }) else {
        return false;
    };
    let (lo, hi) = Axis::of(project, lane).range();
    project.move_automation_point(lane, at as i32, pos, value.clamp(lo, hi));
    true
}

/// Whether an id is one of these menus' own (the lane's shared items are `header_menu`'s).
pub fn is_envelope_item(id: u32) -> bool {
    (BASE..BASE + 0x100).contains(&id) || hm::is_header_item(id)
}
