//! Phase F in the editor: the custom algorithm's grid in the diagram's place, edited by dragging, and
//! the morph's pad and corners.

use super::*;

fn widget<W: zonus_ui::Widget + 'static>(o: &Open<FmSixApp>) -> zonus_ui::WidgetId {
    o.ui.paint_order(o.key)
        .into_iter()
        .find(|id| o.ui.widget::<W>(*id).is_some())
        .expect("the widget")
}

#[test]
fn fm_six_the_custom_grid_takes_the_diagrams_place_and_a_drag_sets_a_connection() {
    let mut o = open_fm();
    o.context.set(o.context.index_of("algomode").unwrap(), 1.0);
    o.frame(Duration::from_millis(16));
    o.frame(Duration::from_millis(16));
    let grid = widget::<fm::pads::AlgoGrid>(&o);
    let r = o.ui.rect(grid).unwrap();
    assert!(r.w > 0.0 && r.h > 0.0, "the grid is shown");
    // Row 2 (operator 2 modulated), column 1 (by operator 1): cell 7 + 0.
    let cell = fm::pads::AlgoGrid::cell_rect(7, Size::new(r.w, r.h));
    let from = Point::new(r.x + cell.x + cell.w / 2.0, r.y + cell.y + cell.h / 2.0);
    drag(&mut o, from, Point::new(from.x, from.y - 60.0));
    let v = value(&o, "cm21");
    println!("operator 1 into 2 after a 60 px drag: {v}");
    assert!((v - 0.5).abs() < 0.02);
    if let Some(dir) = std::env::var_os("ZONUS_SNAPSHOT_DIR") {
        let gpu = super::snapshot_gpu();
        Snapshot::take(&gpu, &mut o.ui, o.key, o.now, 0x18_19_1D)
            .write_ppm(&std::path::Path::new(&dir).join("fmsix-custom.ppm"))
            .expect("write the snapshot");
    }
}

#[test]
fn fm_six_the_morph_pad_moves_the_position_and_a_corner_stores_the_sound() {
    let mut o = open_fm();
    let tabs = widget::<zonus_ui::Tabs>(&o);
    let strip = o.ui.children(tabs)[0];
    let morph = o.ui.children(strip)[7];
    click_on(&mut o, morph);
    let pad = widget::<fm::pads::MorphPad>(&o);
    let r = o.ui.rect(pad).unwrap();
    let at = fm::pads::MorphPad::point_for(0.75, 0.25, Size::new(r.w, r.h));
    click(&mut o, Point::new(r.x + at.x, r.y + at.y));
    let (x, y) = (value(&o, "morphx"), value(&o, "morphy"));
    println!("morph at {x:.3}, {y:.3}");
    assert!((x - 0.75).abs() < 0.01 && (y - 0.25).abs() < 0.01);
    o.context.set(o.context.index_of("op2level").unwrap(), 77.0);
    o.frame(Duration::from_millis(16));
    let store = button(&o, "Store B");
    click_on(&mut o, store);
    assert_eq!(
        value(&o, "morphbop2level"),
        77.0,
        "corner B took operator 2's level"
    );
}
