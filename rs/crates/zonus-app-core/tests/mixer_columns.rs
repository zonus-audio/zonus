//! What a strip's insert positions, send positions and VCA slot say (C++
//! `MixerView::paintInsertColumn`, `sendSlotLook`, the VCA slot in `paintStrips`).

use zonus_app_core::mixer_columns::{
    InsertCell, InsertRole, SendKind, chain_of, insert_cells, send_looks, vca_label,
};
use zonus_app_core::send_level::to_proportion;
use zonus_box::Uuid;

use crate::fx_fixture::{project, registry};

fn labels(cells: &[InsertCell]) -> Vec<String> {
    cells
        .iter()
        .map(|c| match c {
            InsertCell::Empty => "-".into(),
            InsertCell::More(n) => format!("+{n} more"),
            InsertCell::Device { label, .. } => label.clone(),
        })
        .collect()
}

#[test]
fn a_chain_fills_its_positions_by_name_and_the_last_says_how_many_did_not_fit() {
    let mut p = project();
    let t = p.add_track("Vox", Uuid::nil());
    for d in ["compressor", "eq", "plate"] {
        p.add_effect(t, d);
    }
    let chain = chain_of(&p, t, &registry());
    let cells = insert_cells(&chain, 4, &[]);
    println!("{:?}", labels(&cells));
    assert_eq!(
        labels(&cells),
        ["Compressor", "Parametric EQ", "Plate", "-"]
    );
    assert!(matches!(
        cells[0],
        InsertCell::Device {
            role: InsertRole::Audio,
            starved: false,
            ..
        }
    ));
    for d in ["compressor", "eq", "plate"] {
        p.add_effect(t, d);
    }
    let chain = chain_of(&p, t, &registry());
    assert_eq!(chain.len(), 6);
    let cells = insert_cells(&chain, 4, &[]);
    // Positions 1-3 hold devices, the fourth stands for the other three.
    assert_eq!(
        labels(&cells),
        ["Compressor", "Parametric EQ", "Plate", "+3 more"]
    );
    assert_eq!(labels(&insert_cells(&chain, 0, &[])), Vec::<String>::new());
}

/// A device this machine cannot make (a stand-in, the engine says) wears the missing look in its
/// position (C++ `paintInsertColumn`'s `missingmark`), as its block in the FX panel does.
#[test]
fn a_device_this_machine_cannot_make_is_marked_missing() {
    let mut p = project();
    let t = p.add_track("Vox", Uuid::nil());
    let a = p.add_effect(t, "compressor");
    let b = p.add_effect(t, "eq");
    let chain = chain_of(&p, t, &registry());
    let missing = |cells: &[InsertCell]| -> Vec<bool> {
        cells
            .iter()
            .map(|c| matches!(c, InsertCell::Device { missing: true, .. }))
            .collect()
    };
    assert_eq!(
        missing(&insert_cells(&chain, 3, &[])),
        [false, false, false]
    );
    assert_eq!(
        missing(&insert_cells(&chain, 3, &[b])),
        [false, true, false]
    );
    let _ = a;
}

#[test]
fn a_send_shows_its_target_level_and_a_tag_only_when_it_is_not_the_default() {
    let mut p = project();
    let t = p.add_track("Vox", Uuid::nil());
    let verb = p.add_track("Verb", Uuid::nil());
    let delay = p.add_track("Delay", Uuid::nil());
    p.add_send(t, verb, 0.5, false, 0.0, Default::default());
    p.add_send(t, delay, 1.0, true, 0.0, Default::default());
    let looks = send_looks(&p, t, 3);
    println!("{looks:?}");
    assert_eq!(looks.len(), 3);
    assert_eq!(looks[0].kind, SendKind::Send);
    assert_eq!(looks[0].name, "Verb");
    assert_eq!(looks[0].db, "-6.0");
    assert_eq!(looks[0].tag, "");
    assert!((looks[0].level - to_proportion(0.5)).abs() < 1e-6);
    assert!((looks[0].unity - to_proportion(1.0)).abs() < 1e-6);
    assert_eq!(looks[1].tag, "pre");
    assert_eq!(looks[2].kind, SendKind::Empty);
    p.set_send_mute(t, 0, true);
    assert!(send_looks(&p, t, 3)[0].muted);
    let two = send_looks(&p, t, 1);
    assert_eq!(
        (two[0].kind, two[0].more),
        (SendKind::More, 2),
        "one position, two sends"
    );
}

#[test]
fn the_vca_slot_names_the_group_or_says_how_many() {
    let mut p = project();
    let t = p.add_track("Kick", Uuid::nil());
    assert_eq!(vca_label(&p, t), ("VCA".to_string(), false));
    let drums = p.add_vca_track("Drums");
    p.assign_to_vca(t, drums);
    assert_eq!(vca_label(&p, t), ("Drums".to_string(), true));
    let all = p.add_vca_track("All");
    p.assign_to_vca(t, all);
    assert_eq!(vca_label(&p, t), ("2 groups".to_string(), true));
    // A group inside a group says so in words.
    p.assign_to_vca(drums, all);
    assert_eq!(vca_label(&p, drums), ("in All".to_string(), true));
}
