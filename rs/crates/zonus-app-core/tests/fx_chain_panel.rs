//! The FX chain panel's model (C++ `FxChainPanel`, `…Mouse`, `…TreeBar`): what it shows of a
//! track's FX trees and what a click, a drag, a "+" and the tree bar do -- through the calls the
//! view makes. Every edit is one undo step.

use crate::fx_fixture;
use zonus_model::plugin::PluginRef;

use fx_fixture::{project, registry};
use zonus_app_core::fx_chain_panel::{BlockDraw, FxChainPanel, FxOutcome, FxPress};
use zonus_app_core::fx_graph_layout::badges;
use zonus_app_core::fx_tree_bar::{
    TREE_MENU_ENABLED, TREE_MENU_REMOVE, tree_menu, tree_menu_return,
};
use zonus_app_core::geometry::Rect;
use zonus_app_core::menu_rows::MenuRow;
use zonus_box::Uuid;
use zonus_model::project::{FxPlacement, PathPoint, Project};
use zonus_model::schema::key;

fn panel_on(p: &Project, track: Uuid) -> FxChainPanel {
    let mut panel = FxChainPanel::default();
    panel.set_registry(registry());
    panel.set_size(300, 400);
    panel.show(p, track);
    panel
}

fn block<'a>(blocks: &'a [BlockDraw], name: &str) -> &'a BlockDraw {
    blocks
        .iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("no block {name} among {:?}", names(blocks)))
}

fn names(blocks: &[BlockDraw]) -> Vec<String> {
    let mut b: Vec<&BlockDraw> = blocks.iter().collect();
    b.sort_by_key(|b| b.bounds.y);
    b.iter().map(|b| b.name.clone()).collect()
}

fn mid(r: Rect) -> (i32, i32) {
    (r.x + r.w / 2, r.y + r.h / 2)
}

fn chain_names(p: &Project, panel: &FxChainPanel) -> Vec<String> {
    names(&panel.scene(p).graph.blocks)
}

#[test]
fn the_graph_shows_the_chain_in_chain_order_with_its_names() {
    let mut p = project();
    let t = p.add_track("Vocal", Uuid::nil());
    let comp = p.add_effect(t, "compressor");
    p.add_effect(t, "eq");
    // Placed in front of the compressor: insertion order is not chain order.
    p.add_effect_at(t, "plate", comp, FxPlacement::StageBefore, Uuid::nil());
    p.add_plugin_effect(t, &PluginRef::new("clap", "some.vst3", "Big Synth"));
    let panel = panel_on(&p, t);
    let s = panel.scene(&p);
    assert_eq!(s.title, "FX  -  Vocal");
    assert_eq!(
        names(&s.graph.blocks),
        ["Plate", "Compressor", "Parametric EQ", "Big Synth"],
        "chain order, built-ins by the registry's name, a plug-in by its own"
    );
    assert!(s.graph.empty_text.is_none() && !s.graph.inserts.is_empty());

    let none = panel_on(&p, Uuid::nil());
    assert_eq!(none.scene(&p).title, "No track selected");
    let e = p.add_track("Empty", Uuid::nil());
    let empty = panel_on(&p, e);
    let es = empty.scene(&p);
    assert!(
        es.graph.blocks.is_empty()
            && es.graph.empty_text.as_deref() == Some("No effects yet.")
            && es.graph.inserts.len() == 1,
        "an empty chain says so and has one '+'"
    );
}

#[test]
fn a_click_selects_and_a_badge_toggles_its_flag_in_one_step() {
    let mut p = project();
    let t = p.add_track("Bass", Uuid::nil());
    let comp = p.add_effect(t, "compressor");
    let mut panel = panel_on(&p, t);
    let b = block(&panel.scene(&p).graph.blocks, "Compressor").bounds;

    let (x, y) = (b.x + 6, b.y + b.h / 2);
    let out = panel.press(&mut p, x, y, FxPress::default());
    panel.release(&mut p, x, y, FxPress::default());
    assert_eq!(
        out,
        FxOutcome::Selected(comp),
        "a click on the block selects it"
    );
    assert!(block(&panel.scene(&p).graph.blocks, "Compressor").selected);

    let m = badges(b).mute;
    let out = panel.press(&mut p, m.x + 2, m.y + 2, FxPress::default());
    panel.release(&mut p, m.x + 2, m.y + 2, FxPress::default());
    let muted = p.graph().get_box(comp).unwrap().get(key::MUTED).to_bool();
    assert!(
        out == FxOutcome::Changed
            && muted
            && block(&panel.scene(&p).graph.blocks, "Compressor").muted,
        "M mutes it: {out:?}, muted {muted}"
    );
    p.undo();
    assert!(
        !p.graph().get_box(comp).unwrap().get(key::MUTED).to_bool(),
        "one undo step"
    );
    let bp = badges(b).bypass;
    panel.press(&mut p, bp.x + 2, bp.y + 2, FxPress::default());
    assert!(
        p.graph().get_box(comp).unwrap().get(key::BYPASS).to_bool(),
        "B bypasses it"
    );
}

#[test]
fn a_drag_moves_a_block_and_a_drag_out_removes_it() {
    let mut p = project();
    let t = p.add_track("Gtr", Uuid::nil());
    let comp = p.add_effect(t, "compressor");
    p.add_effect(t, "eq");
    p.add_effect(t, "plate");
    let mut panel = panel_on(&p, t);
    let blocks = panel.scene(&p).graph.blocks;
    let (c, plate) = (
        block(&blocks, "Compressor").bounds,
        block(&blocks, "Plate").bounds,
    );

    // A press that does not move is not a drag.
    let (cx, cy) = mid(c);
    panel.press(&mut p, cx, cy, FxPress::default());
    panel.drag(cx + 2, cy + 2);
    panel.release(&mut p, cx + 2, cy + 2, FxPress::default());
    assert_eq!(
        chain_names(&p, &panel),
        ["Compressor", "Parametric EQ", "Plate"]
    );

    // Onto the plate's body: after it.
    panel.press(&mut p, cx, cy, FxPress::default());
    panel.drag(cx, cy + 20);
    let (px, py) = mid(plate);
    panel.drag(px - 20, py);
    let marker = panel.scene(&p).graph.drop_marker;
    let out = panel.release(&mut p, px - 20, py, FxPress::default());
    assert!(marker.is_some(), "the drop is marked while dragging");
    assert_eq!(
        out,
        FxOutcome::Selected(comp),
        "the moved block stays selected"
    );
    assert_eq!(
        chain_names(&p, &panel),
        ["Parametric EQ", "Plate", "Compressor"]
    );
    p.undo();
    panel.show(&p, t);
    assert_eq!(
        chain_names(&p, &panel),
        ["Compressor", "Parametric EQ", "Plate"],
        "one undo step"
    );

    // Out of the graph: removed.
    let c = block(&panel.scene(&p).graph.blocks, "Compressor").bounds;
    let (cx, cy) = mid(c);
    panel.press(&mut p, cx, cy, FxPress::default());
    panel.drag(cx, 600);
    let removing = panel.scene(&p).graph.removing;
    let out = panel.release(&mut p, cx, 600, FxPress::default());
    assert!(
        removing.is_some() && out == FxOutcome::Removed(comp) && p.effect_ids(t).len() == 2,
        "dragged out: {out:?}, {} devices left",
        p.effect_ids(t).len()
    );
}

#[test]
fn a_plus_asks_for_an_insert_at_its_seam_in_the_tree_on_screen() {
    let mut p = project();
    let t = p.add_track("Keys", Uuid::nil());
    let comp = p.add_effect(t, "compressor");
    let mut panel = panel_on(&p, t);
    let s = panel.scene(&p);
    let before = s.graph.inserts[0].bounds;
    let out = panel.press(&mut p, before.x + 2, before.y + 2, FxPress::default());
    let tree = p.fx_tree_ids(t)[0];
    assert_eq!(
        out,
        FxOutcome::Insert {
            anchor: comp,
            placement: FxPlacement::StageBefore,
            tree,
            at: before,
        }
    );

    let second = p.add_fx_tree(t, PathPoint::PrePan, PathPoint::PostFader, 1.0);
    panel.select_tree(&p, 1);
    let only = panel.scene(&p).graph.inserts[0].bounds;
    let out = panel.press(&mut p, only.x + 2, only.y + 2, FxPress::default());
    assert!(
        matches!(out, FxOutcome::Insert { anchor, tree, .. } if anchor.is_nil() && tree == second),
        "an empty second tree: appended there, not in the default one ({out:?})"
    );
}

#[test]
fn the_tree_bar_names_switches_adds_and_edits_trees() {
    let mut p = project();
    let t = p.add_track("Drums", Uuid::nil());
    p.add_effect(t, "compressor");
    let mut panel = panel_on(&p, t);
    assert_eq!(
        panel.tree_labels(&p),
        ["pre-pan"],
        "every tree named by its anchors"
    );

    panel.layout_tree_bar(Rect::new(0, 0, 200, 22), &[50]);
    let add = panel.tree_bar().add;
    let out = panel.press_tree_bar(&mut p, add.x + 2, add.y + 2, false);
    let trees = p.fx_tree_ids(t);
    assert!(
        out == FxOutcome::Changed && trees.len() == 2 && panel.tree() == 1,
        "the + adds a tree and shows it: {out:?}, {} trees, showing {}",
        trees.len(),
        panel.tree()
    );
    p.set_fx_tree_anchors(trees[1], PathPoint::PrePan, PathPoint::PostFader);
    assert_eq!(
        panel.tree_labels(&p),
        ["pre-pan", "pre-pan \u{2192} post-fader"]
    );
    assert!(
        panel.scene(&p).graph.blocks.is_empty(),
        "the new tree is empty"
    );

    panel.layout_tree_bar(Rect::new(0, 0, 300, 22), &[50, 120]);
    let first = panel.tree_bar().chips[0].bounds;
    panel.press_tree_bar(&mut p, first.x + 2, first.y + 2, false);
    assert_eq!(panel.tree(), 0);
    let second = panel.tree_bar().chips[1].bounds;
    let out = panel.press_tree_bar(&mut p, second.x + 2, second.y + 2, true);
    assert_eq!(
        out,
        FxOutcome::TreeMenu(1),
        "a right-click opens the tree's menu"
    );

    // The default tree's menu says why it cannot be disabled or removed.
    let rows = tree_menu(&p, t, 0);
    let item = |rows: &[MenuRow], id: u32| {
        rows.iter().find_map(|r| match r {
            MenuRow::Item {
                id: i,
                label,
                enabled,
                ..
            } if *i == id => Some((label.clone(), *enabled)),
            _ => None,
        })
    };
    assert_eq!(
        item(&rows, TREE_MENU_REMOVE),
        Some(("Remove  (the default tree cannot be removed)".into(), false))
    );
    assert_eq!(
        item(&tree_menu(&p, t, 1), TREE_MENU_ENABLED).map(|i| i.1),
        Some(true)
    );

    // Moving the tap below the return carries the return with it.
    let tap_post_fader = tree_menu_tap_id(PathPoint::PostFader);
    panel.perform_tree_menu(&mut p, 1, tap_post_fader);
    assert_eq!(
        (p.fx_tree_tap(trees[1]), p.fx_tree_return(trees[1])),
        (PathPoint::PostFader, PathPoint::PostFader)
    );
    assert!(
        !tree_menu(&p, t, 1)
            .iter()
            .any(|r| matches!(r, MenuRow::Submenu { title, rows } if title == "Return" && rows.len() != 1)),
        "only the points at or below the tap are offered as a return"
    );
    let _ = tree_menu_return(PathPoint::PostFader);

    panel.select_tree(&p, 1);
    panel.perform_tree_menu(&mut p, 1, TREE_MENU_REMOVE);
    assert!(
        p.fx_tree_ids(t).len() == 1 && panel.tree() == 0,
        "removing the tree shown goes back to the default one"
    );
}

fn tree_menu_tap_id(point: PathPoint) -> u32 {
    zonus_app_core::fx_tree_bar::tree_menu_tap(point)
}

#[test]
fn the_strip_and_the_header_edit_the_selected_block_and_the_chain() {
    let mut p = project();
    let t = p.add_track("Vox", Uuid::nil());
    let comp = p.add_effect(t, "compressor");
    let mut panel = panel_on(&p, t);
    assert!(
        panel.scene(&p).strip.mix.is_none(),
        "nothing selected, no mix"
    );
    let (x, y) = mid(block(&panel.scene(&p).graph.blocks, "Compressor").bounds);
    panel.press(&mut p, x - 40, y, FxPress::default());
    panel.release(&mut p, x - 40, y, FxPress::default());
    let s = panel.scene(&p);
    assert!(
        s.strip.caption == "Compressor" && s.strip.mix == Some(1.0) && !s.strip.dry_muted,
        "the strip follows the selection: {:?}",
        s.strip
    );

    panel.commit_mix(&mut p, 0.25);
    panel.set_dry_muted(&mut p, true);
    let b = p.graph().get_box(comp).unwrap();
    assert!(
        (b.get(key::MIX).to_double() - 0.25).abs() < 1e-6 && b.get(key::DRY_MUTE).to_bool(),
        "mix and dry are written"
    );
    p.undo();
    p.undo();
    assert!((p.graph().get_box(comp).unwrap().get(key::MIX).to_double() - 1.0).abs() < 1e-6);

    panel.set_chain_bypassed(&mut p, true);
    assert!(
        panel.scene(&p).chain_bypassed,
        "the whole chain bypassed, and the scene says so"
    );
    assert_eq!(panel.edit_selected(), FxOutcome::Edit(comp));
    assert_eq!(panel.remove_selected(&mut p), FxOutcome::Removed(comp));
    assert!(p.effect_ids(t).is_empty() && panel.scene(&p).strip.mix.is_none());
}

#[test]
fn a_double_click_opens_the_editor() {
    let mut p = project();
    let t = p.add_track("Pad", Uuid::nil());
    let eq = p.add_effect(t, "eq");
    let mut panel = panel_on(&p, t);
    let (x, y) = mid(block(&panel.scene(&p).graph.blocks, "Parametric EQ").bounds);
    let press = FxPress {
        clicks: 2,
        ..FxPress::default()
    };
    assert_eq!(panel.press(&mut p, x - 40, y, press), FxOutcome::Edit(eq));
}

#[test]
fn a_selected_missing_plug_in_offers_a_scan_and_a_missing_built_in_does_not() {
    let mut p = project();
    let t = p.add_track("Vox", Uuid::nil());
    let synth = p.add_plugin_effect(t, &PluginRef::new("clap", "some.vst3", "Big Synth"));
    let comp = p.add_effect(t, "compressor");
    let mut panel = panel_on(&p, t);
    panel.set_stand_ins(vec![synth, comp]);
    let pick = |panel: &mut FxChainPanel, p: &mut Project, name: &str| {
        let (x, y) = mid(block(&panel.scene(p).graph.blocks, name).bounds);
        panel.press(p, x - 40, y, FxPress::default());
        panel.release(p, x - 40, y, FxPress::default());
        panel.scene(p).strip
    };
    let s = pick(&mut panel, &mut p, "Big Synth");
    assert!(s.missing && s.scan && s.mix.is_none(), "{s:?}");
    let s = pick(&mut panel, &mut p, "Compressor");
    assert!(
        s.missing && !s.scan,
        "a built-in comes back with a library, not a scan: {s:?}"
    );
    panel.set_stand_ins(Vec::new());
    let s = pick(&mut panel, &mut p, "Big Synth");
    assert!(!s.scan && s.mix.is_some(), "running: {s:?}");
}

#[test]
fn edit_and_remove_need_a_selected_block_and_are_not_offered_on_an_empty_tree() {
    let mut p = project();
    let t = p.add_track("Vox", Uuid::nil());
    let mut panel = panel_on(&p, t);
    let s = panel.scene(&p);
    assert!(
        !s.has_blocks && !s.can_edit,
        "an empty tree: no Edit, no Remove"
    );
    p.add_effect(t, "compressor");
    panel.show(&p, t);
    let s = panel.scene(&p);
    assert!(
        s.has_blocks && !s.can_edit,
        "shown, but nothing selected yet"
    );
    let (x, y) = mid(block(&s.graph.blocks, "Compressor").bounds);
    panel.press(&mut p, x - 40, y, FxPress::default());
    panel.release(&mut p, x - 40, y, FxPress::default());
    assert!(panel.scene(&p).can_edit, "a block selected");
}

/// C++ `FxChainPanel`'s frozen state: a chain in a freeze render is shown read-only and says why
/// -- the overlay's flag, no "+", Edit and Remove not offered -- and nothing edits it: a click
/// selects nothing, a drag never starts, the tree bar's chips and "+" do nothing. "Frozen." on an
/// empty tree. Unfrozen, all of it comes back.
#[test]
fn a_frozen_chain_is_shown_read_only_and_nothing_edits_it() {
    let mut p = project();
    let t = p.add_track("Bass", Uuid::nil());
    p.add_effect(t, "compressor");
    p.add_effect(t, "eq");
    p.set_track_frozen(t, true);
    p.note_frozen_audio(t, true);
    let mut panel = panel_on(&p, t);
    panel.layout_tree_bar(Rect::new(0, 0, 300, 24), &[60]);
    let s = panel.scene(&p);
    assert!(s.frozen, "the overlay says why");
    assert!(s.graph.inserts.is_empty(), "nowhere to put anything");
    assert!(
        !s.can_edit && s.has_blocks,
        "the blocks shown, Edit and Remove not offered"
    );

    let b = block(&s.graph.blocks, "Compressor").bounds;
    let (x, y) = mid(b);
    assert_eq!(
        panel.press(&mut p, x, y, FxPress::default()),
        FxOutcome::None
    );
    panel.drag(x, y + 200);
    panel.release(&mut p, x, y + 200, FxPress::default());
    assert_eq!(
        chain_names(&p, &panel),
        ["Compressor", "Parametric EQ"],
        "a drag out removes nothing"
    );
    assert!(!block(&panel.scene(&p).graph.blocks, "Compressor").selected);

    let trees = p.fx_tree_ids(t).len();
    let add = panel.scene(&p).add_tree.expect("the tree bar's +");
    let (ax, ay) = mid(add);
    assert_eq!(panel.press_tree_bar(&mut p, ax, ay, false), FxOutcome::None);
    assert_eq!(p.fx_tree_ids(t).len(), trees, "no tree added");

    let e = p.add_track("Empty", Uuid::nil());
    p.set_track_frozen(e, true);
    p.note_frozen_audio(e, true);
    let empty = panel_on(&p, e);
    assert_eq!(empty.scene(&p).graph.empty_text.as_deref(), Some("Frozen."));

    // Unfrozen: editable again.
    p.set_track_frozen(t, false);
    let s = panel.scene(&p);
    assert!(!s.frozen && !s.graph.inserts.is_empty());
    let b = block(&s.graph.blocks, "Compressor").bounds;
    let (x, y) = mid(b);
    assert!(matches!(
        panel.press(&mut p, x, y, FxPress::default()),
        FxOutcome::Selected(_)
    ));
}

/// The graph scrolls when the tree is taller than the panel (C++ the viewport's scrollbar): a
/// bar along its right edge over the content, the blocks moved up by what was scrolled, and no
/// further than the content's end.
#[test]
fn a_tall_chain_scrolls_in_a_short_panel() {
    let mut p = project();
    let t = p.add_track("Bus", Uuid::nil());
    for _ in 0..8 {
        p.add_effect(t, "eq");
    }
    let mut panel = FxChainPanel::default();
    panel.set_registry(registry());
    panel.set_size(300, 150);
    panel.show(&p, t);
    let s = panel.scene(&p);
    let bar = s
        .graph
        .scroll
        .expect("a scrollbar: the tree is taller than the panel");
    assert!(bar.content > bar.visible && bar.visible == 150, "{bar:?}");
    assert_eq!(bar.offset, 0);
    let top = |panel: &FxChainPanel| {
        (panel.scene(&p).graph.blocks.iter())
            .map(|b| b.bounds.y)
            .min()
            .unwrap()
    };
    let before = top(&panel);
    assert!(panel.scroll_by(&p, 40), "it moved");
    assert_eq!(panel.scene(&p).graph.scroll.unwrap().offset, 40);
    assert_eq!(top(&panel), before - 40, "the blocks moved up by as much");
    let end = bar.content - bar.visible;
    assert!(panel.scroll_by(&p, 10_000));
    assert_eq!(
        panel.scene(&p).graph.scroll.unwrap().offset,
        end,
        "no further than the end"
    );
    assert!(!panel.scroll_by(&p, 10), "at the end it moves no more");
    assert!(panel.scroll_to(&p, 0));
    assert_eq!(top(&panel), before, "and back to the top");
}
