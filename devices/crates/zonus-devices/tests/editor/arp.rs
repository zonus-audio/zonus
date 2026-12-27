//! Phase D in the editor: the lane's steps edited by clicking and dragging, and the browser's lock
//! keeping the arpeggiator as it is when a preset is chosen.

use super::*;

fn open_arp() -> Open<FmSixApp> {
    let mut o = open_fm();
    let tabs =
        o.ui.paint_order(o.key)
            .into_iter()
            .find(|id| o.ui.widget::<zonus_ui::Tabs>(*id).is_some())
            .unwrap();
    let strip = o.ui.children(tabs)[0];
    let arp = o.ui.children(strip)[6];
    click_on(&mut o, arp);
    o
}

fn region(o: &Open<FmSixApp>, n: usize, which: usize) -> Point {
    let lane = o.app.probe().unwrap().lane;
    let r = o.ui.rect(lane).unwrap();
    let local = fm::lane::LaneView::regions(n, Size::new(r.w, r.h), 16)[which];
    Point::new(r.x + local.x + local.w / 2.0, r.y + local.y + local.h / 2.0)
}

#[test]
fn fm_six_the_lane_cycles_a_step_and_drags_its_level() {
    let mut o = open_arp();
    let kind = region(&o, 2, 0);
    click(&mut o, kind);
    assert_eq!(value(&o, "arpst3kind"), 1.0, "On becomes Rest");
    click(&mut o, kind);
    assert_eq!(value(&o, "arpst3kind"), 2.0, "then Tie");
    let ratchet = region(&o, 0, 2);
    click(&mut o, ratchet);
    assert_eq!(value(&o, "arpst1ratchet"), 2.0);
    let octave = region(&o, 0, 3);
    click(&mut o, octave);
    assert_eq!(value(&o, "arpst1oct"), 1.0);
    // A drag from the bar's middle to its top: the level to the full.
    let mid = region(&o, 4, 1);
    drag(&mut o, mid, Point::new(mid.x, mid.y - 200.0));
    println!("step 5 level {}", value(&o, "arpst5level"));
    assert!(value(&o, "arpst5level") > 0.99);
    if let Some(dir) = std::env::var_os("ZONUS_SNAPSHOT_DIR") {
        o.context.set(o.context.index_of("arplane").unwrap(), 8.0);
        o.frame(Duration::from_millis(16));
        let gpu = super::snapshot_gpu();
        Snapshot::take(&gpu, &mut o.ui, o.key, o.now, 0x18_19_1D)
            .write_ppm(&std::path::Path::new(&dir).join("fmsix-arp-lane.ppm"))
            .expect("write the snapshot");
    }
}

#[test]
fn fm_six_lock_arp_keeps_the_arpeggiator_through_a_preset() {
    let mut o = open_fm();
    o.context.set(o.context.index_of("arpstyle").unwrap(), 6.0);
    o.frame(Duration::from_millis(16));
    let lock = switch(&o, "Lock Arp");
    click_on(&mut o, lock);
    let next = button(&o, ">");
    click_on(&mut o, next);
    assert_eq!(
        value(&o, "arpstyle"),
        6.0,
        "the preset did not take the style"
    );
    // Unlocked, the preset's (the default) wins.
    click_on(&mut o, lock);
    click_on(&mut o, next);
    assert_eq!(value(&o, "arpstyle"), 0.0);
}
