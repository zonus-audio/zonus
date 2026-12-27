//! The FX chain panel's tree bar (C++ `FxChainPanelTreeBar.cpp`): one chip per FX tree plus a "+".
//! Selecting a chip points the whole graph below at that tree; right-clicking one is where its
//! anchors, enable and removal live, because those are per-tree properties and the graph already
//! owns the panel's real estate.

use zonus_box::Uuid;
use zonus_model::project::{PathPoint, Project};

use crate::geometry::Rect;
use crate::menu_rows::{MenuRow, item_if, ticked};

/// The row of tree chips above the graph.
pub const TREE_BAR_H: i32 = 22;
/// The narrowest a chip is drawn.
const MIN_CHIP_W: i32 = 46;
/// The padding a chip puts around its label.
pub const CHIP_PAD: i32 = 16;

/// A chip: where it is, and the tree it stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeChip {
    pub bounds: Rect,
    pub index: usize,
}

/// The bar laid out: the chips that fit, and the "+" after them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeBar {
    pub row: Rect,
    pub chips: Vec<TreeChip>,
    pub add: Rect,
}

impl TreeBar {
    /// The chips in `row`, each `label_widths[i]` (the label's text width) and its padding; the
    /// ones that do not fit are left out, reachable once the panel is wider.
    pub fn new(row: Rect, label_widths: &[i32]) -> Self {
        let mut chips = Vec::new();
        let mut x = row.x;
        for (index, w) in label_widths.iter().enumerate() {
            let w = (w + CHIP_PAD).max(MIN_CHIP_W);
            if x + w > row.right() - 22 {
                break;
            }
            chips.push(TreeChip {
                bounds: Rect::new(x, row.y + 2, w, row.h - 4),
                index,
            });
            x += w + 4;
        }
        let add = Rect::new(x.min(row.right() - 20), row.y + 2, 18, row.h - 4);
        Self { row, chips, add }
    }

    /// The tree of the chip at a point.
    pub fn chip_at(&self, x: i32, y: i32) -> Option<usize> {
        self.chips
            .iter()
            .find(|c| c.bounds.contains(x, y))
            .map(|c| c.index)
    }
}

fn point_name(p: PathPoint) -> &'static str {
    match p {
        PathPoint::PrePan => "pre-pan",
        PathPoint::PostPan => "post-pan",
        PathPoint::PostFader => "post-fader",
    }
}

/// A tree's chip label. EVERY tree is named by its anchors, the default one included. It used to
/// read "Insert", which was friendlier and wrong twice over: it said nothing about where the tree
/// sits, and it went on saying "Insert" after its return was moved -- hiding the one change that
/// matters. The return is shown ONLY when it differs from the tap: a tree that returns where it
/// tapped is an insert and reads as one point.
pub fn tree_label(project: &Project, tree: Uuid) -> String {
    let (tap, ret) = (project.fx_tree_tap(tree), project.fx_tree_return(tree));
    if tap == ret {
        point_name(tap).to_string()
    } else {
        format!("{} \u{2192} {}", point_name(tap), point_name(ret))
    }
}

/// The tree menu's ids: a tap point, a return point, enable, remove.
const TAP_BASE: u32 = 100;
const RETURN_BASE: u32 = 200;
pub const TREE_MENU_ENABLED: u32 = 300;
pub const TREE_MENU_REMOVE: u32 = 301;

/// The menu item that taps the tree at `p`.
pub fn tree_menu_tap(p: PathPoint) -> u32 {
    TAP_BASE + p as u32
}

/// The menu item that returns the tree at `p`.
pub fn tree_menu_return(p: PathPoint) -> u32 {
    RETURN_BASE + p as u32
}

const POINTS: [(PathPoint, &str); 3] = [
    (PathPoint::PrePan, "Pre-pan"),
    (PathPoint::PostPan, "Post-pan / pre-fader"),
    (PathPoint::PostFader, "Post-fader"),
];

/// The tree's menu (a right-click on its chip). The default tree cannot be disabled or removed, and
/// the menu SAYS SO rather than greying two items and leaving you to guess: every insert path
/// resolves to tree 0, so a track without one has nowhere to put an effect.
pub fn tree_menu(project: &Project, track: Uuid, index: usize) -> Vec<MenuRow> {
    let Some(&tree) = project.fx_tree_ids(track).get(index) else {
        return Vec::new();
    };
    let (tap, ret) = (project.fx_tree_tap(tree), project.fx_tree_return(tree));
    let taps = POINTS
        .iter()
        .map(|(p, label)| ticked(tree_menu_tap(*p), label, *p == tap))
        .collect();
    // Only the points at or below the tap are offered: a return above its own tap is feedback,
    // and the same rule that refuses it in the model decides what is on this menu.
    let returns = POINTS
        .iter()
        .filter(|(p, _)| *p >= tap)
        .map(|(p, label)| ticked(tree_menu_return(*p), label, *p == ret))
        .collect();
    let default = index == 0;
    let enabled = MenuRow::Item {
        id: TREE_MENU_ENABLED,
        label: if default {
            "Enabled  (the default tree is always on)".into()
        } else {
            "Enabled".into()
        },
        enabled: !default,
        checked: Some(project.is_fx_tree_enabled(tree)),
        decor: None,
    };
    let remove = if default {
        "Remove  (the default tree cannot be removed)"
    } else {
        "Remove"
    };
    vec![
        MenuRow::Header(tree_label(project, tree)),
        MenuRow::Submenu {
            title: "Tap".into(),
            rows: taps,
        },
        MenuRow::Submenu {
            title: "Return".into(),
            rows: returns,
        },
        MenuRow::Separator,
        enabled,
        item_if(TREE_MENU_REMOVE, remove, !default),
    ]
}

/// What the tree menu's choice did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeMenuDone {
    Nothing,
    Changed,
    /// The tree is gone.
    Removed,
}

/// Does the tree menu's choice `id` on the track's tree `index`; one undo step.
pub fn perform_tree_menu(
    project: &mut Project,
    track: Uuid,
    index: usize,
    id: u32,
) -> TreeMenuDone {
    let Some(&tree) = project.fx_tree_ids(track).get(index) else {
        return TreeMenuDone::Nothing;
    };
    match id {
        TREE_MENU_ENABLED if index > 0 => {
            let on = project.is_fx_tree_enabled(tree);
            project.set_fx_tree_enabled(tree, !on);
            TreeMenuDone::Changed
        }
        TREE_MENU_REMOVE if index > 0 => {
            project.remove_fx_tree(track, tree);
            TreeMenuDone::Removed
        }
        _ if (TAP_BASE..TAP_BASE + 3).contains(&id)
            || (RETURN_BASE..RETURN_BASE + 3).contains(&id) =>
        {
            let (tap, ret) = (project.fx_tree_tap(tree), project.fx_tree_return(tree));
            let (new_tap, mut new_ret) = if id >= RETURN_BASE {
                (tap, PathPoint::from_stored((id - RETURN_BASE) as i32))
            } else {
                (PathPoint::from_stored((id - TAP_BASE) as i32), ret)
            };
            // Moving the tap DOWN can strand the return above it. Carry the return with it rather
            // than refusing the edit -- the user moved the thing they pointed at.
            if new_ret < new_tap {
                new_ret = new_tap;
            }
            project.set_fx_tree_anchors(tree, new_tap, new_ret);
            TreeMenuDone::Changed
        }
        _ => TreeMenuDone::Nothing,
    }
}
