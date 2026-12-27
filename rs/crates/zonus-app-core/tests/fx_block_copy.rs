//! A block copied (C++ `FxChainPanel`'s copy drop and `copySelectedBlock` / `pasteBlock`): the
//! running device's whole state and its mix, a new device placed at the drop or after the
//! selection, one undo step each.

use crate::fx_fixture::{project, registry};
use zonus_app_core::fx_chain_panel::{BlockDraw, FxChainPanel, FxOutcome, FxPress};
use zonus_app_core::geometry::Rect;
use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::schema::key;

fn panel_on(p: &Project, track: Uuid) -> FxChainPanel {
    let mut panel = FxChainPanel::default();
    panel.set_registry(registry());
    panel.set_size(300, 400);
    panel.show(p, track);
    panel
}

fn ordered(blocks: &[BlockDraw]) -> Vec<String> {
    let mut b: Vec<&BlockDraw> = blocks.iter().collect();
    b.sort_by_key(|b| b.bounds.y);
    b.iter().map(|b| b.name.clone()).collect()
}

fn mid(r: Rect) -> (i32, i32) {
    (r.x + r.w / 2, r.y + r.h / 2)
}

fn mix(p: &Project, device: Uuid) -> f64 {
    p.graph().get_box(device).unwrap().get(key::MIX).to_double()
}

#[test]
fn a_block_dropped_with_the_copy_role_is_copied_with_its_mix() {
    let mut p = project();
    let t = p.add_track("Gtr", Uuid::nil());
    let comp = p.add_effect(t, "compressor");
    let plate = p.add_effect(t, "plate");
    p.set_effect_mix(comp, 0.25);
    let mut panel = panel_on(&p, t);
    let blocks = panel.scene(&p).graph.blocks;
    let find = |n: &str| blocks.iter().find(|b| b.name == n).unwrap().bounds;
    let ((cx, cy), (px, py)) = (mid(find("Compressor")), mid(find("Plate")));
    panel.press(&mut p, cx, cy, FxPress::default());
    panel.drag(cx, cy + 20);
    panel.drag(px - 20, py);
    let copy = FxPress {
        copy: true,
        ..FxPress::default()
    };
    let out = panel.release(&mut p, px - 20, py, copy);
    let ids = p.effect_ids(t);
    assert_eq!(ids.len(), 3, "a third device: {out:?}");
    let new = *ids.iter().find(|d| **d != comp && **d != plate).unwrap();
    assert_eq!(out, FxOutcome::Selected(new), "the copy is selected");
    assert_eq!(
        ordered(&panel.scene(&p).graph.blocks),
        ["Compressor", "Plate", "Compressor"],
        "the original stays; the copy lands after the plate"
    );
    assert_eq!(mix(&p, new), 0.25, "with the original's mix");
    p.undo();
    assert_eq!(p.effect_ids(t).len(), 2, "one undo step");
}

#[test]
fn copy_and_paste_put_the_block_after_the_selection() {
    let mut p = project();
    let t = p.add_track("Gtr", Uuid::nil());
    let comp = p.add_effect(t, "compressor");
    let plate = p.add_effect(t, "plate");
    let mut panel = panel_on(&p, t);
    assert!(!panel.can_paste(), "nothing copied yet");
    assert!(
        !panel.can_copy(),
        "nothing selected to copy (C++ `canCopyBlock`)"
    );
    let blocks = panel.scene(&p).graph.blocks;
    let c = blocks.iter().find(|b| b.device == comp).unwrap().bounds;
    let (cx, cy) = mid(c);
    panel.press(&mut p, cx, cy, FxPress::default());
    panel.release(&mut p, cx, cy, FxPress::default());
    assert!(panel.can_copy(), "a block selected on a track");
    assert!(panel.copy_selected(&p), "the selected block copied");
    let pl = panel
        .scene(&p)
        .graph
        .blocks
        .into_iter()
        .find(|b| b.device == plate)
        .unwrap()
        .bounds;
    let (qx, qy) = mid(pl);
    panel.press(&mut p, qx, qy, FxPress::default());
    panel.release(&mut p, qx, qy, FxPress::default());
    let out = panel.paste(&mut p);
    let ids = p.effect_ids(t);
    assert_eq!(ids.len(), 3);
    assert!(
        matches!(out, FxOutcome::Selected(d) if d == ids[2]),
        "{out:?}"
    );
    assert_eq!(
        ordered(&panel.scene(&p).graph.blocks),
        ["Compressor", "Plate", "Compressor"]
    );
    p.undo();
    assert_eq!(p.effect_ids(t).len(), 2, "one undo step");
}

#[test]
fn a_preset_dropped_on_the_graph_lands_at_its_plus_or_on_its_block() {
    use zonus_app_core::preset_actions::{
        PresetActionKind, perform_preset_action, preset_action_for_drop,
    };
    use zonus_app_core::preset_catalog::PresetEntry;
    let mut p = project();
    let t = p.add_track("Gtr", Uuid::nil());
    let comp = p.add_effect(t, "compressor");
    let panel = panel_on(&p, t);
    let eq = PresetEntry {
        device_id: "plate".into(),
        device_name: "Plate".into(),
        name: "Vocal Plate".into(),
        ..PresetEntry::default()
    };
    // On the "+" after the compressor: an EQ inserted there.
    let plus = panel.scene(&p).graph.inserts.last().unwrap().bounds;
    let (x, y) = mid(plus);
    let mut drop = panel.preset_drop_point(&p, x, y, false);
    assert!(drop.into_chain && drop.track == t);
    let action = preset_action_for_drop(&p, &eq, &mut drop, &[]);
    assert_eq!(action.kind, PresetActionKind::Insert);
    perform_preset_action(&mut p, &eq, &action, t, drop.insert());
    assert_eq!(p.effect_ids(t).len(), 2, "inserted at the plus");
    // On the compressor's block: onto that device.
    let panel = panel_on(&p, t);
    let b = panel
        .scene(&p)
        .graph
        .blocks
        .iter()
        .find(|b| b.device == comp)
        .unwrap()
        .bounds;
    let (bx, by) = mid(b);
    let drop = panel.preset_drop_point(&p, bx, by, true);
    assert_eq!((drop.onto_device, drop.append), (comp, true));
}
