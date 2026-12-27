//! The gesture vocabulary of a lane of points, as arithmetic (the C++ `model/PointLaneModel`): the
//! tempo curve and the automation envelopes differ in what a point IS and in nothing else -- click
//! to select, ⌘-click to toggle, rubber-band from empty space, ⇧ to add and remove, drag a
//! selection by one delta, right-click for the menu. Each lane keeps its own hands on the mouse;
//! what is shared here is every decision they make.

/// What the modifiers held at a click mean (`gestures::Held::lane_click` resolves them from the
/// keymap's roles; ⇧, ⌘, ⌘ and ⌥ by default).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClickMods {
    /// `lane.pointTool`: add a point, or remove the one clicked.
    pub point_tool: bool,
    /// `select.toggle`: the point clicked in or out of the selection; a rubber band adds.
    pub select_toggle: bool,
    /// `lane.freePlace`: a point placed off the grid.
    pub free_place: bool,
    /// `lane.toggleShape`: a double click flips the point's shape.
    pub toggle_shape: bool,
    /// Right-click / ctrl-click.
    pub popup: bool,
}

/// What the lane should do about a click.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Action {
    /// A tool click on a point that may not go.
    #[default]
    None,
    /// ⇧ on empty space.
    AddPoint,
    /// ⇧ on a point.
    RemovePoint,
    /// Right-click on empty space, or inside an active multi-selection.
    BulkMenu,
    /// Right-click one point that is not part of a multi-selection.
    PointMenu,
    /// Press on empty space: rubber-band from here.
    Marquee,
    /// Press on a point: maybe re-select, then move it (and its selection).
    Drag,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub action: Action,
    /// Drag: ⌘ was held, so toggle this point instead of selecting it.
    pub toggle_selection: bool,
    /// Drag: select just this point first (it was not already selected).
    pub replace_selection: bool,
    /// Marquee: ⌘ was held, so the rectangle ADDS to what was selected.
    pub marquee_adds: bool,
    /// PointMenu: select just this point before opening its editor.
    pub select_before_menu: bool,
}

/// What a press means. The ORDER is the part worth pinning: ⇧ first, before anything looks at the
/// selection (it once also toggled it, so one click did two things), then the menu, then empty
/// space, then the point. `first_point_protected`: point 0 may not be removed (the tempo map's
/// anchor); an automation lane passes false.
pub fn classify_click(
    hit: Option<usize>,
    m: ClickMods,
    selection_size: usize,
    hit_is_selected: bool,
    first_point_protected: bool,
) -> Outcome {
    let mut out = Outcome::default();
    if m.point_tool && !m.popup {
        out.action = match hit {
            None => Action::AddPoint,
            Some(0) if first_point_protected => Action::None,
            Some(_) => Action::RemovePoint,
        };
        return out;
    }
    if m.popup {
        if hit.is_some() && !(selection_size > 1 && hit_is_selected) {
            out.action = Action::PointMenu;
            out.select_before_menu = true;
        } else {
            out.action = Action::BulkMenu; // Select All and friends work with nothing selected
        }
        return out;
    }
    if hit.is_none() {
        out.action = Action::Marquee;
        out.marquee_adds = m.select_toggle;
        return out;
    }
    out.action = Action::Drag;
    if m.select_toggle {
        out.toggle_selection = true;
    } else if !hit_is_selected {
        out.replace_selection = true; // a selected point keeps the selection, so a group can drag
    }
    out
}

/// What a drag moves: the whole selection when the point pressed is in a multi-selection.
pub fn drag_set(hit: Option<usize>, selection: &[usize]) -> Vec<usize> {
    match hit {
        Some(h) if selection.len() > 1 && selection.contains(&h) => selection.to_vec(),
        Some(h) => vec![h],
        None => Vec::new(),
    }
}

/// ⌘-click: in if it was out, out if it was in.
pub fn toggled(selection: &[usize], index: usize) -> Vec<usize> {
    if selection.contains(&index) {
        selection.iter().copied().filter(|&i| i != index).collect()
    } else {
        let mut out = selection.to_vec();
        out.push(index);
        out
    }
}

/// What a rubber band selects, recomputed from `base` (the selection when the drag began) on every
/// move, so shrinking the band takes points back out.
pub fn marquee_selection(base: &[usize], enclosed: &[usize], add: bool) -> Vec<usize> {
    if !add {
        return enclosed.to_vec();
    }
    let mut out = base.to_vec();
    for &i in enclosed {
        if !out.contains(&i) {
            out.push(i);
        }
    }
    out
}

/// A point's position in the lane, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pt {
    pub x: i32,
    pub y: i32,
}

/// The points inside a rectangle given by two opposite corners in any order.
pub fn enclosed_by(a: Pt, b: Pt, positions: &[Pt]) -> Vec<usize> {
    let (x0, x1) = (a.x.min(b.x), a.x.max(b.x));
    let (y0, y1) = (a.y.min(b.y), a.y.max(b.y));
    (0..positions.len())
        .filter(|&i| (x0..=x1).contains(&positions[i].x) && (y0..=y1).contains(&positions[i].y))
        .collect()
}

pub fn all_points(n: usize) -> Vec<usize> {
    (0..n).collect()
}

pub fn inverted(selection: &[usize], n: usize) -> Vec<usize> {
    (0..n).filter(|i| !selection.contains(i)).collect()
}

/// Every point at or after `split`, or every point before it ("Select All Right/Left of Playhead").
pub fn from_index(split: usize, n: usize, at_or_after: bool) -> Vec<usize> {
    (0..n).filter(|&i| (i >= split) == at_or_after).collect()
}
