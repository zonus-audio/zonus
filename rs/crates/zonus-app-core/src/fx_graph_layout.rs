//! The FX chain panel's graph laid out (C++ `FxChainPanel::layoutFxGrid`, `placeNode`,
//! `dropTargetFor` and the hit tests): an AxeFX-style grid of one FX tree, serial stages down the
//! page and parallel branches side by side, with the "+" insert points on every seam and the drop
//! targets a dragged block can land on. Pure geometry from the tree's layout; the view draws it.

use zonus_model::fx_tree::{Kind, Node};
use zonus_model::project::FxPlacement;

use crate::geometry::Rect;

/// Radius of a "+" circle.
pub const PLUS_R: i32 = 6;
/// Its (square) hit target -- bigger than the circle, on purpose.
pub const PLUS_HIT: i32 = 18;
/// A block's height.
pub const BLOCK_H: i32 = 24;
// The gaps are sized so a "+" sits in one with room to spare on both sides. They used to be just
// wider than the circle, which read as the button being wedged between the blocks rather than
// sitting on the link between them.
pub const STAGE_GAP: i32 = PLUS_R * 2 + 14;
pub const LANE_GAP: i32 = 6;
/// The in and out caps' height.
pub const CAP_H: i32 = 14;
pub const PAD: i32 = 8;
/// The split and merge bands of a parallel container.
pub const FORK: i32 = 20;
/// A gutter down both flanks of the graph, so the "add a parallel branch" buttons have somewhere to
/// sit that is not on top of a block. Without it the tree fills the width and a flank "+" would
/// land on the S/M/B badges.
pub const GUTTER: i32 = PLUS_R * 2 + 12;
/// The height of an empty chain's graph: room for the "No effects" hint.
pub const EMPTY_H: i32 = 44;
/// How near a block's right edge a drop means "parallel with it".
const PARALLEL_EDGE: i32 = 14;

/// A device leaf: its index in the tree box's `fx` list, and where it is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub device: i32,
    pub bounds: Rect,
}

/// A "+" on a seam: the hit target (the circle is drawn centred in it), the device index the
/// placement is relative to (-1 = append to an empty tree), and the placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InsertPoint {
    pub bounds: Rect,
    pub anchor: i32,
    pub placement: FxPlacement,
}

/// A link of the signal path, from one point to another (always horizontal or vertical).
pub type Connector = ((i32, i32), (i32, i32));

/// What a block dropped somewhere does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DropKind {
    #[default]
    None,
    SerialAfter,
    Parallel,
    AppendBranch,
    StageBefore,
    StageAfter,
    /// Dragged clearly outside the graph: the block goes.
    Remove,
}

impl DropKind {
    /// The insert placement a drop of a copy takes.
    pub fn placement(self) -> FxPlacement {
        match self {
            Self::Parallel => FxPlacement::Parallel,
            Self::AppendBranch => FxPlacement::BranchEnd,
            Self::StageBefore => FxPlacement::StageBefore,
            Self::StageAfter => FxPlacement::StageAfter,
            Self::SerialAfter | Self::None | Self::Remove => FxPlacement::SerialAfter,
        }
    }
}

/// A drop target against a stable anchor device index, and the marker line drawn for it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DropTarget {
    pub kind: DropKind,
    pub anchor: i32,
    pub marker: Rect,
}

/// A block's four badges, right-aligned inside it: D | S | M | B.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Badges {
    pub solo: Rect,
    pub mute: Rect,
    pub bypass: Rect,
    pub dry: Rect,
}

/// Which badge a point is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    Solo,
    Mute,
    Bypass,
    Dry,
}

/// The laid-out graph of one tree.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphLayout {
    /// The whole graph's area (scroll-offset), what a drop outside of means "remove".
    pub area: Rect,
    pub blocks: Vec<Block>,
    /// Parallel containers' borders.
    pub containers: Vec<Rect>,
    pub connectors: Vec<Connector>,
    /// Each top-level slot's y range and an anchor device in it.
    pub top_bands: Vec<((i32, i32), i32)>,
    /// "Append to this branch" drop zones and an anchor device in each.
    pub branch_slots: Vec<(Rect, i32)>,
    pub inserts: Vec<InsertPoint>,
    /// The ports of the whole tree, to the in and out caps.
    pub root_in: (i32, i32),
    pub root_out: (i32, i32),
}

/// The first device down a subtree's first children, -1 when there is none.
pub fn first_device_of(n: &Node) -> i32 {
    let mut d = n;
    while !d.is_device() && !d.children.is_empty() {
        d = &d.children[0];
    }
    if d.is_device() { d.device } else { -1 }
}

/// The natural pixel height of a subtree.
pub fn node_height(n: &Node) -> i32 {
    if n.is_device() || n.children.is_empty() {
        return BLOCK_H;
    }
    if n.kind == Kind::Serial {
        let h: i32 = n.children.iter().map(node_height).sum();
        return h + (n.children.len() as i32 - 1) * STAGE_GAP;
    }
    // Parallel: branches sit side by side -> the tallest branch + the split/merge fork bands.
    n.children.iter().map(node_height).max().unwrap_or(0) + 2 * FORK
}

/// The pixels the graph needs: the caps, the gaps and the tree; an empty chain's hint otherwise.
pub fn graph_height(root: Option<&Node>, num_devices: usize) -> i32 {
    match root {
        Some(r) if num_devices > 0 => CAP_H + STAGE_GAP + node_height(r) + STAGE_GAP + CAP_H,
        _ => EMPTY_H,
    }
}

fn centre(r: Rect) -> (i32, i32) {
    (r.x + r.w / 2, r.y + r.h / 2)
}

impl GraphLayout {
    /// Lays `root` (the tree's completed layout, `num_devices` leaves) into `area`.
    pub fn new(root: &Node, num_devices: usize, area: Rect) -> Self {
        let mut l = Self {
            area,
            ..Self::default()
        };
        if num_devices == 0 {
            // An empty chain still gets one "+", in the middle of the empty space. It is the only
            // way in from here, and sending someone to the menu bar for their first plug-in when
            // every later one is a click on the graph would be a seam in the wrong place.
            l.add_insert(centre(area), -1, FxPlacement::SerialAfter);
            return l;
        }
        // The gutters are where the parallel "+"s live, so the tree itself is laid out inside them.
        let x = area.x + PAD + GUTTER;
        let w = area.w - 2 * (PAD + GUTTER);

        // Lay the root's children vertically (like `place`'s serial case) but also record the
        // top-level slot bands and an anchor device in each, for "drop in a gap -> a new top-level
        // serial slot".
        let mut y = area.y + CAP_H + STAGE_GAP;
        let single;
        let kids: &[Node] = if root.is_device() {
            single = [root.clone()];
            &single
        } else {
            &root.children
        };
        let mut prev_out = (0, 0);
        for (i, child) in kids.iter().enumerate() {
            let h = node_height(child);
            let (cin, cout) = l.place(child, Rect::new(x, y, w, h));
            l.top_bands.push(((y, y + h), first_device_of(child)));
            if i == 0 {
                l.root_in = cin;
            } else {
                l.connectors.push((prev_out, cin));
            }
            prev_out = cout;
            y += h + STAGE_GAP;
        }
        l.root_out = prev_out;

        // Seams between the top-level stages, and the flanks. Placement here is by *stage* rather
        // than by device, which is what makes it safe against a stage that is a whole parallel
        // container: stage-before / stage-after take the anchor's top-level slot, not the anchor.
        let cx = area.x + area.w / 2;
        let bands = l.top_bands.clone();
        if let (Some(first), Some(last)) = (bands.first(), bands.last()) {
            l.add_insert(
                (cx, first.0.0 - STAGE_GAP / 2),
                first.1,
                FxPlacement::StageBefore,
            );
            for pair in bands.windows(2) {
                let mid = (pair[0].0.1 + pair[1].0.0) / 2;
                l.add_insert((cx, mid), pair[0].1, FxPlacement::StageAfter);
            }
            l.add_insert(
                (cx, last.0.1 + STAGE_GAP / 2),
                last.1,
                FxPlacement::StageAfter,
            );

            // Both flanks of every stage: a new branch running alongside it. Left and right do the
            // same thing -- the tree has no notion of which side a branch is added on -- and both
            // are there because reaching for the nearer one is the whole point of the flanks.
            let left_x = area.x + PAD + GUTTER / 2;
            let right_x = area.right() - PAD - GUTTER / 2;
            for band in bands.iter().filter(|b| b.1 >= 0) {
                let mid_y = band.0.0 + BLOCK_H / 2;
                l.add_insert((left_x, mid_y), band.1, FxPlacement::Parallel);
                l.add_insert((right_x, mid_y), band.1, FxPlacement::Parallel);
            }
        }
        l
    }

    fn add_insert(&mut self, c: (i32, i32), anchor: i32, placement: FxPlacement) {
        self.inserts.push(InsertPoint {
            bounds: Rect::new(c.0 - PLUS_HIT / 2, c.1 - PLUS_HIT / 2, PLUS_HIT, PLUS_HIT),
            anchor,
            placement,
        });
    }

    /// Records a subtree's blocks, containers and connectors in `rect`; returns its ports {in (top),
    /// out (bottom)}.
    fn place(&mut self, n: &Node, rect: Rect) -> ((i32, i32), (i32, i32)) {
        let cx = rect.x + rect.w / 2;
        let (pin, pout) = ((cx, rect.y), (cx, rect.bottom()));
        if n.is_device() {
            self.blocks.push(Block {
                device: n.device,
                bounds: rect.without_left(2).without_right(2).with_height(BLOCK_H),
            });
            return (pin, pout);
        }
        if n.children.is_empty() {
            return (pin, pout);
        }

        if n.kind == Kind::Serial {
            let (mut first_in, mut prev_out) = ((0, 0), (0, 0));
            let mut y = rect.y;
            // The previous sibling's device index, or -1 if it was a container.
            let mut prev_device = -1;
            for (i, child) in n.children.iter().enumerate() {
                let h = node_height(child);
                let (cin, cout) = self.place(child, Rect::new(rect.x, y, rect.w, h));
                if i == 0 {
                    first_in = cin;
                } else {
                    self.connectors.push((prev_out, cin));
                    // A "+" on the link -- but only when the block above it is a device, because
                    // serial-after places relative to a device and there is no honest anchor for
                    // "after that whole parallel container". The gaps that container sits in are
                    // still reachable from the top level, where placement is by stage.
                    if prev_device >= 0 {
                        let mid = ((prev_out.0 + cin.0) / 2, (prev_out.1 + cin.1) / 2);
                        self.add_insert(mid, prev_device, FxPlacement::SerialAfter);
                    }
                }
                prev_out = cout;
                prev_device = if child.is_device() { child.device } else { -1 };
                y += h + STAGE_GAP;
            }
            return (first_in, prev_out);
        }

        // Parallel: the input drops to a split bus and forks to each branch's top; the outputs drop
        // to a merge bus and converge to the output. Orthogonal routing: every block is entered
        // from the top and left from the bottom.
        self.containers.push(rect);
        let n_kids = n.children.len() as i32;
        let lane_w = (rect.w / n_kids).max(24);
        // Midway between the container's top and the branches, and the branches and its bottom.
        let split = rect.y + FORK / 2;
        let merge = rect.bottom() - FORK / 2;
        self.connectors.push((pin, (cx, split)));
        self.connectors.push(((cx, merge), pout));

        let mut x = rect.x;
        for c in &n.children {
            let h = node_height(c);
            // Centre the branch within its lane so the centre branch lines up dead-centre with the
            // spine (the lane gap is split to both sides, not all on the right).
            let (cin, cout) = self.place(
                c,
                Rect::new(x + LANE_GAP / 2, rect.y + FORK, lane_w - LANE_GAP, h),
            );
            let bcx = cin.0;
            self.connectors.push(((cx, split), (bcx, split)));
            self.connectors.push(((bcx, split), cin));
            self.connectors.push((cout, (bcx, merge)));
            self.connectors.push(((bcx, merge), (cx, merge)));

            // "Append to this branch" drop zone: the column below the branch's content (always at
            // least the merge band).
            let branch_bottom = rect.y + FORK + h;
            self.branch_slots.push((
                Rect::new(x, branch_bottom, lane_w, rect.bottom() - branch_bottom),
                first_device_of(c),
            ));
            x += lane_w;
        }
        (pin, pout)
    }

    /// The "+" at a point, by its index in `inserts`.
    pub fn insert_at(&self, x: i32, y: i32) -> Option<usize> {
        self.inserts.iter().position(|i| i.bounds.contains(x, y))
    }

    /// The device of the block at a point.
    pub fn block_at(&self, x: i32, y: i32) -> Option<i32> {
        self.blocks
            .iter()
            .find(|b| b.bounds.contains(x, y))
            .map(|b| b.device)
    }

    /// Where a block's bounds are, by its device.
    pub fn block_of(&self, device: i32) -> Option<Rect> {
        self.blocks
            .iter()
            .find(|b| b.device == device)
            .map(|b| b.bounds)
    }

    /// The badge at a point on a block.
    pub fn badge_at(block: Rect, x: i32, y: i32) -> Option<Badge> {
        let b = badges(block);
        [
            (b.solo, Badge::Solo),
            (b.mute, Badge::Mute),
            (b.bypass, Badge::Bypass),
            (b.dry, Badge::Dry),
        ]
        .into_iter()
        .find(|(r, _)| r.contains(x, y))
        .map(|(_, which)| which)
    }

    /// Where a block dragged to a point lands.
    pub fn drop_target_for(&self, x: i32, y: i32) -> DropTarget {
        if self.blocks.is_empty() {
            return DropTarget::default();
        }
        // Dragged clearly outside the graph: remove the block.
        if !self.area.contains(x, y) {
            return DropTarget {
                kind: DropKind::Remove,
                anchor: -1,
                marker: Rect::default(),
            };
        }
        let target = |kind, anchor, marker| DropTarget {
            kind,
            anchor,
            marker,
        };

        // Over a block: the right edge -> parallel WITH it; the rest -> in series AFTER it.
        if let Some(b) = self.blocks.iter().find(|b| b.bounds.contains(x, y)) {
            let r = b.bounds;
            return if x >= r.right() - PARALLEL_EDGE {
                target(
                    DropKind::Parallel,
                    b.device,
                    Rect::new(r.right() - 3, r.y, 3, r.h),
                )
            } else {
                target(
                    DropKind::SerialAfter,
                    b.device,
                    Rect::new(r.x, r.bottom() - 1, r.w, 3),
                )
            };
        }

        // Below a parallel branch's content -> append in series at the END of that branch.
        if let Some((s, anchor)) = self
            .branch_slots
            .iter()
            .find(|(s, anchor)| *anchor >= 0 && s.contains(x, y))
        {
            let marker = Rect::new(s.x + 2, s.y + s.h / 2 - 1, s.w - 4, 3);
            return target(DropKind::AppendBranch, *anchor, marker);
        }

        // Otherwise a vertical gap between top-level slots -> a new top-level serial slot.
        let (x0, x1) = (self.area.x + PAD, self.area.right() - PAD);
        let (Some(first), Some(last)) = (self.top_bands.first(), self.top_bands.last()) else {
            return DropTarget::default();
        };
        if y < first.0.0 {
            return target(
                DropKind::StageBefore,
                first.1,
                Rect::new(x0, first.0.0 - 2, x1 - x0, 3),
            );
        }
        for pair in self.top_bands.windows(2) {
            let (band, next) = (pair[0], pair[1]);
            if y > band.0.1 && y < next.0.0 {
                let mid = (band.0.1 + next.0.0) / 2;
                return target(
                    DropKind::StageAfter,
                    band.1,
                    Rect::new(x0, mid - 1, x1 - x0, 3),
                );
            }
        }
        target(
            DropKind::StageAfter,
            last.1,
            Rect::new(x0, last.0.1 + 2, x1 - x0, 3),
        )
    }
}

/// A block's badges: four 13x12, right-aligned inside it -- D | S | M | B.
pub fn badges(b: Rect) -> Badges {
    let (w, h, gap) = (13, 12, 2);
    let y = b.y + (b.h - h) / 2;
    let bx = b.right() - 4 - w;
    let mx = bx - gap - w;
    let sx = mx - gap - w;
    let dx = sx - gap - w;
    Badges {
        solo: Rect::new(sx, y, w, h),
        mute: Rect::new(mx, y, w, h),
        bypass: Rect::new(bx, y, w, h),
        dry: Rect::new(dx, y, w, h),
    }
}
