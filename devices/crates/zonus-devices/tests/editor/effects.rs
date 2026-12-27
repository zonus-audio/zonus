//! Phase C in the editor: the chain moves a module by dragging its row, puts it on the bus by its
//! badge, and shows the controls of the module chosen.

use super::*;

fn open_effects() -> (Open<FmSixApp>, zonus_ui::Rect) {
    let mut o = open_fm();
    let tabs =
        o.ui.paint_order(o.key)
            .into_iter()
            .find(|id| o.ui.widget::<zonus_ui::Tabs>(*id).is_some())
            .unwrap();
    let strip = o.ui.children(tabs)[0];
    let effects = o.ui.children(strip)[3];
    click_on(&mut o, effects);
    let chain = o.app.probe().unwrap().chain;
    let r = o.ui.rect(chain).unwrap();
    (o, r)
}

fn row_centre(r: zonus_ui::Rect, i: usize) -> Point {
    Point::new(r.x + 60.0, r.y + (i as f32 + 0.5) * fm::chain::ROW_H)
}

#[test]
fn fm_six_a_chain_row_dragged_moves_its_module() {
    let (mut o, r) = open_effects();
    // Reverb (the last row) dragged to the top.
    drag(&mut o, row_centre(r, 9), row_centre(r, 0));
    let slots: Vec<f64> = (1..=10).map(|n| value(&o, &format!("fxslot{n}"))).collect();
    println!("slots after the drag: {slots:?}");
    assert_eq!(slots, [9.0, 0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]);
    let chain = o.app.probe().unwrap().chain;
    let rows =
        o.ui.widget::<fm::chain::ChainView>(chain)
            .unwrap()
            .rows()
            .to_vec();
    assert_eq!(rows[0].module, 9, "the list shows the new order");
}

#[test]
fn fm_six_a_badge_puts_a_module_on_the_bus_and_a_click_chooses_one() {
    let (mut o, r) = open_effects();
    let size = zonus_ui::Size::new(r.w, r.h);
    let b = fm::chain::ChainView::badge_rect(8, size);
    click(
        &mut o,
        Point::new(r.x + b.x + b.w / 2.0, r.y + b.y + b.h / 2.0),
    );
    assert_eq!(value(&o, "fxbus9"), 1.0, "the delay is on the bus");
    click(&mut o, row_centre(r, 2));
    assert_eq!(
        o.app.probe().unwrap().fx_selected,
        2,
        "the third row, the compressor, is the module shown"
    );
    if let Some(dir) = std::env::var_os("ZONUS_SNAPSHOT_DIR") {
        let gpu = super::snapshot_gpu();
        Snapshot::take(&gpu, &mut o.ui, o.key, o.now, 0x18_19_1D)
            .write_ppm(&std::path::Path::new(&dir).join("fmsix-compressor.ppm"))
            .expect("write the snapshot");
    }
}
