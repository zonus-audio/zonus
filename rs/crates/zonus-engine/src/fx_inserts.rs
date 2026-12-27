//! The FX chain as the flat list of inserts a mixer strip shows (the C++ `engine/FxInserts.h`).
//!
//! **Depth first, left to right**: a serial run reads top to bottom; a split puts its first branch
//! next, the whole of it, then the next branch below, so a branch further RIGHT in the tree sits
//! LOWER in the strip. That is the one order under which the strip never reorders itself when the
//! chain is edited elsewhere. `depth` and `branch` are carried so a strip can say the chain is not
//! really a column.

use zonus_box::Uuid;
use zonus_model::fx_tree::{Kind, Node};

use crate::fx_graph::FxGraph;
use crate::track::Track;

/// One position on the strip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub device_box_id: Uuid,
    /// Which of the track's FX trees it is in.
    pub tree: usize,
    /// Splits crossed to reach it; 0 is the main path.
    pub depth: i32,
    /// 0 for a split's first branch, 1 for the next.
    pub branch: i32,
}

/// A layout over `box_ids`, flattened. A leaf naming a device the list lacks is skipped: a strip
/// position pointing at nothing is one somebody will click.
pub fn flatten_layout(root: &Node, box_ids: &[Uuid], tree: usize) -> Vec<Slot> {
    fn walk(n: &Node, ids: &[Uuid], tree: usize, depth: i32, branch: i32, out: &mut Vec<Slot>) {
        if n.is_device() {
            if let Some(id) = usize::try_from(n.device).ok().and_then(|d| ids.get(d)) {
                out.push(Slot {
                    device_box_id: *id,
                    tree,
                    depth,
                    branch,
                });
            }
            return;
        }
        // A serial run is the same path and does not deepen; a split does, and numbers its branches.
        let split = n.kind == Kind::Parallel;
        for (i, c) in n.children.iter().enumerate() {
            let (d, b) = if split {
                (depth + 1, i as i32)
            } else {
                (depth, branch)
            };
            walk(c, ids, tree, d, b, out);
        }
    }
    let mut out = Vec::new();
    walk(root, box_ids, tree, 0, 0, &mut out);
    out
}

/// One tree, flattened.
pub fn flatten_tree(graph: &FxGraph, tree: usize) -> Vec<Slot> {
    flatten_layout(graph.layout(), &graph.device_box_ids(), tree)
}

/// Every insert on a track, tree after tree, in strip order.
pub fn flatten_track(track: &Track) -> Vec<Slot> {
    (0..track.num_fx_trees())
        .filter_map(|t| track.fx_tree_graph(t).map(|g| flatten_tree(g, t)))
        .flatten()
        .collect()
}

/// Nothing nested, nothing split: the case where the strip tells the whole truth.
pub fn is_plain_series(slots: &[Slot]) -> bool {
    slots.iter().all(|s| s.depth == 0)
}
