//! Phase B in the editor: the Matrix page edits the routes, a source dragged onto a knob makes one,
//! and a modulated knob wears a ring.

use super::*;

/// The middle of the first widget of type `W` that `pick` accepts.
fn find<W: zonus_ui::Widget + 'static>(
    o: &Open<FmSixApp>,
    pick: impl Fn(&W) -> bool,
) -> Option<zonus_ui::WidgetId> {
    o.ui.paint_order(o.key)
        .into_iter()
        .find(|id| o.ui.widget::<W>(*id).is_some_and(&pick))
}

#[test]
fn fm_six_a_source_dragged_onto_a_knob_makes_a_route_and_a_ring() {
    let mut o = open_fm();
    let probe = o.app.probe().unwrap();
    let chip = find::<fm::modzone::ModChip>(&o, |c| c.source() == 1).expect("the LFO 1 chip");
    let level = probe.operator_knobs[0];
    let from = centre(&o, chip);
    let to = centre(&o, level);
    drag(&mut o, from, to);
    o.frame(Duration::from_millis(16));
    let route = (
        value(&o, "mm1src"),
        value(&o, "mm1dst"),
        value(&o, "mm1amt"),
    );
    println!("route 1 after the drop: {route:?}");
    assert!(
        route.0 == 1.0 && route.1 == 2.0 && (route.2 - 0.5).abs() < 1e-6,
        "LFO 1 to OP1 Level at half"
    );
    o.frame(Duration::from_millis(16));
    let rings =
        o.ui.widget::<fm::modzone::ModZone>(probe.zone)
            .unwrap()
            .rings()
            .to_vec();
    println!("{rings:?}");
    assert_eq!(rings.len(), 1, "the level knob wears a ring");
    assert!((rings[0].depth - 0.5).abs() < 1e-3);
    if let Some(dir) = std::env::var_os("ZONUS_SNAPSHOT_DIR") {
        let gpu = super::snapshot_gpu();
        Snapshot::take(&gpu, &mut o.ui, o.key, o.now, 0x18_19_1D)
            .write_ppm(&std::path::Path::new(&dir).join("fmsix-ring.ppm"))
            .expect("write the snapshot");
    }
}

#[test]
fn fm_six_the_matrix_page_edits_a_route() {
    let mut o = open_fm();
    let tabs = find::<zonus_ui::Tabs>(&o, |_| true).unwrap();
    let strip = o.ui.children(tabs)[0];
    let matrix_tab = o.ui.children(strip)[5];
    click_on(&mut o, matrix_tab);
    let probe = o.app.probe().unwrap();
    assert_eq!(
        probe.tab_controls[5].len(),
        2 * 6 + 12 * 4,
        "two envelopes of six and twelve routes of four"
    );
    o.context.set(o.context.index_of("mm3dst").unwrap(), 16.0);
    o.frame(Duration::from_millis(16));
    let combo = probe.tab_controls[5][12 + 2 * 4 + 2];
    assert_eq!(
        o.ui.widget::<zonus_ui::Combo>(combo).unwrap().selected(),
        16,
        "the destination list follows the host"
    );
    if let Some(dir) = std::env::var_os("ZONUS_SNAPSHOT_DIR") {
        let gpu = super::snapshot_gpu();
        Snapshot::take(&gpu, &mut o.ui, o.key, o.now, 0x18_19_1D)
            .write_ppm(&std::path::Path::new(&dir).join("fmsix-matrix.ppm"))
            .expect("write the snapshot");
    }
}
