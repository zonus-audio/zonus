//! The serial/parallel layout of an FX tree and its pure surgery (the port of `engine/FxTree`,
//! with `varToIndexTree`/`indexTreeToVar` of `ProjectFx.cpp`). Here, in the model, because the
//! model computes every layout edit and the runtime only follows the boxes.
//!
//! A leaf names a device by its index in the tree box's `fx` list; the box form (`fxTree`) names it
//! by box id, and the two convert at the boundary.

use zonus_box::{Object, Uuid, Value, uuid_to_string};

/// The C++ enum's order, which is also the stored `k`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Device = 0,
    Serial = 1,
    Parallel = 2,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    pub kind: Kind,
    /// The device index of a leaf, -1 for a container or an unknown device.
    pub device: i32,
    pub children: Vec<Node>,
}

impl Default for Node {
    fn default() -> Self {
        Self {
            kind: Kind::Serial,
            device: -1,
            children: Vec::new(),
        }
    }
}

impl Node {
    pub fn device(index: i32) -> Self {
        Self {
            kind: Kind::Device,
            device: index,
            children: Vec::new(),
        }
    }

    fn container(kind: Kind) -> Self {
        Self {
            kind,
            device: -1,
            children: Vec::new(),
        }
    }

    pub fn is_device(&self) -> bool {
        self.kind == Kind::Device
    }
}

pub fn subtree_has_device(n: &Node, device: i32) -> bool {
    if n.is_device() {
        return n.device == device;
    }
    n.children.iter().any(|c| subtree_has_device(c, device))
}

/// Every device index in the subtree, left to right.
pub fn collect_devices(n: &Node, out: &mut Vec<i32>) {
    if n.is_device() {
        out.push(n.device);
    } else {
        n.children.iter().for_each(|c| collect_devices(c, out));
    }
}

/// The path (child indices from `n`) to the container holding `device`'s leaf, and the leaf's slot.
fn find_device(n: &Node, device: i32) -> Option<(Vec<usize>, usize)> {
    for (i, c) in n.children.iter().enumerate() {
        if c.is_device() && c.device == device {
            return Some((Vec::new(), i));
        }
        if !c.is_device()
            && let Some((mut path, slot)) = find_device(c, device)
        {
            path.insert(0, i);
            return Some((path, slot));
        }
    }
    None
}

fn at_mut<'a>(n: &'a mut Node, path: &[usize]) -> &'a mut Node {
    path.iter().fold(n, |n, &i| &mut n.children[i])
}

/// The deepest parallel ancestor of `device` (its path) and the index of its branch holding it.
fn find_branch(n: &Node, device: i32) -> Option<Option<(Vec<usize>, usize)>> {
    if n.is_device() {
        return (n.device == device).then_some(None);
    }
    for (i, c) in n.children.iter().enumerate() {
        if let Some(found) = find_branch(c, device) {
            return Some(match found {
                Some((mut path, idx)) => {
                    path.insert(0, i);
                    Some((path, idx))
                }
                // The deepest one is the first met on the way up.
                None if n.kind == Kind::Parallel => Some((Vec::new(), i)),
                None => None,
            });
        }
    }
    None
}

/// The index in `root.children` of the top-level subtree holding `device`, or -1.
pub fn top_child_containing(root: &Node, device: i32) -> i32 {
    root.children
        .iter()
        .position(|c| subtree_has_device(c, device))
        .map_or(-1, |i| i as i32)
}

/// Splices same-kind nesting, drops empty containers, collapses one-child non-root containers.
pub fn normalize(n: &mut Node, is_root: bool) {
    if n.is_device() {
        return;
    }
    for c in &mut n.children {
        normalize(c, false);
    }
    let mut flat = Vec::new();
    for c in std::mem::take(&mut n.children) {
        if c.kind == n.kind {
            flat.extend(c.children);
        } else if !c.is_device() && c.children.is_empty() {
        } else {
            flat.push(c);
        }
    }
    n.children = flat;
    if !is_root && n.children.len() == 1 {
        *n = n.children.remove(0);
    }
}

/// Drops every leaf `drop` names and re-normalises.
pub fn drop_devices(n: &mut Node, drop: &dyn Fn(i32) -> bool) {
    if n.is_device() {
        return;
    }
    let mut kept = Vec::new();
    for mut c in std::mem::take(&mut n.children) {
        if c.is_device() && drop(c.device) {
            continue;
        }
        drop_devices(&mut c, drop);
        kept.push(c);
    }
    n.children = kept;
    normalize(n, true);
}

/// Drops every leaf outside `[0, num_devices)`: a layout naming a device its chain does not hold.
pub fn drop_unknown_devices(n: &mut Node, num_devices: i32) {
    drop_devices(n, &|d| d < 0 || d >= num_devices);
}

/// Removes `device`'s leaf (re-normalising); whether it was found.
pub fn detach_device(root: &mut Node, device: i32) -> bool {
    match find_device(root, device) {
        Some((path, slot)) => {
            at_mut(root, &path).children.remove(slot);
            normalize(root, true);
            true
        }
        None => false,
    }
}

/// After a device left the flat list, shifts every leaf above `removed` down by one.
pub fn reindex_after_removal(n: &mut Node, removed: i32) {
    if n.is_device() {
        if n.device > removed {
            n.device -= 1;
        }
    } else {
        n.children
            .iter_mut()
            .for_each(|c| reindex_after_removal(c, removed));
    }
}

/// Makes a layout name every device of its chain, as the engine plays it (C++ `fxtree::complete`):
/// the root a serial container, leaves naming no device dropped, every device left out appended as a
/// top-level slot, normalised. Every model edit of a layout starts here, so the order it computes
/// from is the order heard.
pub fn complete(root: &mut Node, num_devices: i32) {
    if root.kind != Kind::Serial {
        let inner = std::mem::take(root);
        root.children.push(inner);
    }
    drop_unknown_devices(root, num_devices);
    let mut present = Vec::new();
    collect_devices(root, &mut present);
    for i in 0..num_devices {
        if !present.contains(&i) {
            root.children.push(Node::device(i));
        }
    }
    normalize(root, true);
}

/// Appends `device` as a new top-level serial slot.
pub fn append_device(root: &mut Node, device: i32) {
    root.children.push(Node::device(device));
    normalize(root, true);
}

/// Puts `moved` beside `anchor` inside a container of `kind`, wrapping the anchor when its container
/// is the other kind (serial-after and parallel are the same move with the kinds swapped).
fn move_beside(root: &mut Node, moved: i32, anchor: i32, kind: Kind, after: bool) {
    if moved == anchor {
        return;
    }
    detach_device(root, moved);
    let Some((path, idx)) = find_device(root, anchor) else {
        normalize(root, true);
        return;
    };
    let parent = at_mut(root, &path);
    if parent.kind == kind {
        parent
            .children
            .insert(idx + usize::from(after), Node::device(moved));
    } else {
        let mut wrap = Node::container(kind);
        wrap.children
            .push(std::mem::take(&mut parent.children[idx]));
        wrap.children
            .insert(usize::from(after), Node::device(moved));
        parent.children[idx] = wrap;
    }
    normalize(root, true);
}

pub fn move_serial_after(root: &mut Node, moved: i32, anchor: i32) {
    move_beside(root, moved, anchor, Kind::Serial, true);
}

/// In series right before the anchor, inside its own branch (`move_stage_before` is before the
/// whole stage the anchor is in).
pub fn move_serial_before(root: &mut Node, moved: i32, anchor: i32) {
    move_beside(root, moved, anchor, Kind::Serial, false);
}

pub fn move_parallel(root: &mut Node, moved: i32, anchor: i32) {
    move_beside(root, moved, anchor, Kind::Parallel, true);
}

fn move_stage(root: &mut Node, moved: i32, anchor: i32, after: bool) {
    if moved == anchor {
        return;
    }
    detach_device(root, moved);
    let ti = top_child_containing(root, anchor);
    let at = if ti < 0 {
        root.children.len()
    } else {
        ti as usize + usize::from(after)
    };
    root.children.insert(at, Node::device(moved));
    normalize(root, true);
}

pub fn move_stage_before(root: &mut Node, moved: i32, anchor: i32) {
    move_stage(root, moved, anchor, false);
}

pub fn move_stage_after(root: &mut Node, moved: i32, anchor: i32) {
    move_stage(root, moved, anchor, true);
}

/// Appends `moved` to the end of the parallel branch holding `anchor`; a new top-level slot when the
/// anchor is in no parallel.
pub fn place_at_branch_end(root: &mut Node, moved: i32, anchor: i32) {
    if moved == anchor {
        return;
    }
    detach_device(root, moved);
    match find_branch(root, anchor) {
        Some(Some((path, idx))) => {
            let par = at_mut(root, &path);
            let branch = &mut par.children[idx];
            if branch.kind == Kind::Serial {
                branch.children.push(Node::device(moved));
            } else {
                let mut ser = Node::container(Kind::Serial);
                ser.children.push(std::mem::take(branch));
                ser.children.push(Node::device(moved));
                par.children[idx] = ser;
            }
        }
        _ => root.children.push(Node::device(moved)),
    }
    normalize(root, true);
}

// --- the box form ----------------------------------------------------------------------------

/// A stored `fxTree` as indices: each leaf's box id looked up in `order` (-1 when absent). Anything
/// not an object reads as an empty serial. A `k` outside 0..=2, which C++ would carry as an invalid
/// enum value, reads as serial here; no writer has ever produced one.
pub fn value_to_index_tree(v: &Value, order: &[Uuid]) -> Node {
    let k = v
        .as_object()
        .and_then(|o| o.get("k"))
        .map_or(Kind::Serial as i32, Value::to_int);
    let kind = match k {
        0 => Kind::Device,
        2 => Kind::Parallel,
        _ => Kind::Serial,
    };
    let mut n = Node::container(kind);
    if kind == Kind::Device {
        let id = v.get("d").to_text();
        n.device = order
            .iter()
            .position(|u| uuid_to_string(*u) == id)
            .map_or(-1, |i| i as i32);
    } else if let Some(arr) = v.get("c").as_array() {
        n.children = arr.iter().map(|c| value_to_index_tree(c, order)).collect();
    }
    n
}

/// The inverse: each index mapped back to its box id through `order`; an unknown one writes "".
pub fn index_tree_to_value(n: &Node, order: &[Uuid]) -> Value {
    let o = Object::new().with("k", n.kind as i32);
    if n.is_device() {
        let id = usize::try_from(n.device)
            .ok()
            .and_then(|i| order.get(i))
            .map(|u| uuid_to_string(*u))
            .unwrap_or_default();
        o.with("d", id.as_str()).into()
    } else {
        o.with(
            "c",
            n.children
                .iter()
                .map(|c| index_tree_to_value(c, order))
                .collect::<Value>(),
        )
        .into()
    }
}
