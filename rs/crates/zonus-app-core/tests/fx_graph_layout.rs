//! The FX chain panel's graph (C++ `FxChainPanel::layoutFxGrid`, `placeNode`, `dropTargetFor`):
//! where blocks, "+"s and drop targets are, from a tree's layout. The C++ suite had no test of it;
//! these pin the rules its comments state.

use zonus_app_core::fx_graph_layout::{
    BLOCK_H, Badge, CAP_H, DropKind, EMPTY_H, FORK, GUTTER, GraphLayout, PAD, STAGE_GAP, badges,
    graph_height, node_height,
};
use zonus_app_core::geometry::Rect;
use zonus_model::fx_tree::{Kind, Node};
use zonus_model::project::FxPlacement;

fn serial(children: Vec<Node>) -> Node {
    Node {
        kind: Kind::Serial,
        device: -1,
        children,
    }
}

fn parallel(children: Vec<Node>) -> Node {
    Node {
        kind: Kind::Parallel,
        device: -1,
        children,
    }
}

fn d(i: i32) -> Node {
    Node::device(i)
}

const AREA: Rect = Rect::new(0, 0, 300, 400);

fn anchors(l: &GraphLayout, p: FxPlacement) -> Vec<i32> {
    l.inserts
        .iter()
        .filter(|i| i.placement == p)
        .map(|i| i.anchor)
        .collect()
}

#[test]
fn an_empty_chain_has_one_plus_in_the_middle() {
    let l = GraphLayout::new(&serial(vec![]), 0, AREA);
    assert_eq!(l.inserts.len(), 1);
    let ip = l.inserts[0];
    let c = (ip.bounds.x + ip.bounds.w / 2, ip.bounds.y + ip.bounds.h / 2);
    assert!(
        c == (150, 200) && ip.anchor == -1 && ip.placement == FxPlacement::SerialAfter,
        "the '+' at {c:?} (150, 200), anchor {} (-1), {:?}",
        ip.anchor,
        ip.placement
    );
    assert_eq!(graph_height(None, 0), EMPTY_H);
    assert_eq!(
        l.drop_target_for(150, 200).kind,
        DropKind::None,
        "nothing to drop on"
    );
}

#[test]
fn serial_stages_go_down_the_page_with_a_plus_on_every_seam() {
    let root = serial(vec![d(0), d(1), d(2)]);
    let l = GraphLayout::new(&root, 3, AREA);
    let ys: Vec<i32> = l.blocks.iter().map(|b| b.bounds.y).collect();
    let first = CAP_H + STAGE_GAP;
    assert_eq!(
        ys,
        [
            first,
            first + BLOCK_H + STAGE_GAP,
            first + 2 * (BLOCK_H + STAGE_GAP)
        ],
        "three stages a gap apart"
    );
    let b = l.blocks[0].bounds;
    assert_eq!(
        (b.x, b.w),
        (PAD + GUTTER + 2, 300 - 2 * (PAD + GUTTER) - 4),
        "inside the gutters, trimmed 2 px each side"
    );
    assert_eq!(
        graph_height(Some(&root), 3),
        CAP_H + STAGE_GAP + node_height(&root) + STAGE_GAP + CAP_H
    );
    assert_eq!(
        anchors(&l, FxPlacement::StageBefore),
        [0],
        "one before the first stage"
    );
    assert_eq!(
        anchors(&l, FxPlacement::StageAfter),
        [0, 1, 2],
        "one after each stage (between them, and after the last)"
    );
    assert_eq!(
        anchors(&l, FxPlacement::Parallel),
        [0, 0, 1, 1, 2, 2],
        "both flanks of every stage"
    );
    assert_eq!(l.connectors.len(), 2, "a link between each pair of stages");
}

#[test]
fn a_parallel_stage_forks_and_a_serial_link_inside_it_gets_a_plus() {
    // Stage 1: device 0. Stage 2: device 1 beside (device 2 then device 3).
    let root = serial(vec![d(0), parallel(vec![d(1), serial(vec![d(2), d(3)])])]);
    let l = GraphLayout::new(&root, 4, AREA);
    assert_eq!(l.containers.len(), 1);
    let c = l.containers[0];
    assert_eq!(
        c.h,
        BLOCK_H * 2 + STAGE_GAP + 2 * FORK,
        "a parallel container is its tallest branch and the two fork bands"
    );
    let x = |dev: i32| l.block_of(dev).unwrap().x;
    let y = |dev: i32| l.block_of(dev).unwrap().y;
    assert!(
        x(1) < x(2) && x(2) == x(3) && y(3) > y(2) && y(1) == y(2),
        "branches side by side: x {} {} {}, y {} {} {}",
        x(1),
        x(2),
        x(3),
        y(1),
        y(2),
        y(3)
    );
    assert_eq!(
        anchors(&l, FxPlacement::SerialAfter),
        [2],
        "the link inside the branch, after device 2"
    );
    assert_eq!(
        anchors(&l, FxPlacement::Parallel),
        [0, 0, 1, 1],
        "a container's stage is anchored on its first device"
    );
    assert_eq!(l.branch_slots.len(), 2);
}

#[test]
fn a_drop_lands_by_where_the_pointer_is() {
    let root = serial(vec![
        d(0),
        parallel(vec![d(1), serial(vec![d(2), d(3)])]),
        d(4),
    ]);
    let l = GraphLayout::new(&root, 5, AREA);
    let b0 = l.block_of(0).unwrap();
    let (mx, my) = (b0.x + b0.w / 2, b0.y + b0.h / 2);

    let t = l.drop_target_for(mx, my);
    assert!(
        t.kind == DropKind::SerialAfter && t.anchor == 0,
        "on a block: after it ({t:?})"
    );
    let t = l.drop_target_for(b0.right() - 3, my);
    assert!(
        t.kind == DropKind::Parallel && t.anchor == 0,
        "its right edge: beside it ({t:?})"
    );

    // Below branch 1 (device 1 is shorter than its neighbour): the end of that branch.
    let b1 = l.block_of(1).unwrap();
    let t = l.drop_target_for(b1.x + b1.w / 2, b1.bottom() + 10);
    assert!(
        t.kind == DropKind::AppendBranch && t.anchor == 1,
        "below a branch ({t:?})"
    );

    let t = l.drop_target_for(150, b0.y - 5);
    assert!(
        t.kind == DropKind::StageBefore && t.anchor == 0,
        "above the first stage ({t:?})"
    );
    let t = l.drop_target_for(150, b0.bottom() + STAGE_GAP / 2);
    assert!(
        t.kind == DropKind::StageAfter && t.anchor == 0,
        "between stages ({t:?})"
    );
    let b4 = l.block_of(4).unwrap();
    let t = l.drop_target_for(150, b4.bottom() + 5);
    assert!(
        t.kind == DropKind::StageAfter && t.anchor == 4,
        "below the last ({t:?})"
    );
    assert_eq!(
        l.drop_target_for(150, 500).kind,
        DropKind::Remove,
        "outside the graph: removed"
    );
    assert_eq!(DropKind::AppendBranch.placement(), FxPlacement::BranchEnd);
}

#[test]
fn hits_find_the_plus_the_block_and_its_badges() {
    let l = GraphLayout::new(&serial(vec![d(0), d(1)]), 2, AREA);
    let ip = l.inserts[0];
    assert_eq!(l.insert_at(ip.bounds.x + 1, ip.bounds.y + 1), Some(0));
    let b = l.block_of(1).unwrap();
    assert_eq!(l.block_at(b.x + 2, b.y + 2), Some(1));
    assert_eq!(l.block_at(0, 0), None);
    let bd = badges(b);
    assert!(
        bd.dry.right() < bd.solo.x && bd.solo.right() < bd.mute.x && bd.mute.right() < bd.bypass.x,
        "D | S | M | B, left to right"
    );
    assert_eq!(bd.bypass.right(), b.right() - 4);
    assert_eq!(
        GraphLayout::badge_at(b, bd.mute.x + 1, bd.mute.y + 1),
        Some(Badge::Mute)
    );
    assert_eq!(GraphLayout::badge_at(b, b.x + 1, b.y + 1), None);
}
