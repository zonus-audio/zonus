//! Wave 2f: the Surround Pan's editor without a window (C++ `Tests_SurroundPanView.cpp`): every
//! parameter on screen, a puck dragged alone, linked and mirrored, the side view lifting only where
//! there is a top layer, the knobs following the selected input, the header's account of the track,
//! the meters; and a snapshot.

use super::modulation::{on_screen, open_kit, snapshot};
use super::time::{all_inside, picture_rect};
use super::*;
use zonus_devices::editor_kit::{KitApp, Readout};
use zonus_devices::surroundpan::editor::{RoomView, status_text};
use zonus_devices::surroundpan::panner::Layout;
use zonus_devices::surroundpan::{
    self as sp, DEF, INPUTS, LAYOUT, LINK, PEAK_SLOTS, READ_SIGNAL, WIDTH_SLOT, in_h, in_x, in_y,
};

type O = Open<KitApp<RoomView>>;

fn open() -> O {
    let mut o = open_kit(&DEF, &sp::editor::EDITOR);
    o.frame(Duration::from_millis(16));
    o
}

fn view(o: &O) -> &RoomView {
    o.ui.widget::<RoomView>(o.app.probe().unwrap().picture)
        .unwrap()
}

/// Where puck `i` is on screen, in the room or in the side view.
fn puck(o: &O, i: usize, side: bool) -> Point {
    let (r, size) = picture_rect(o);
    let p = if side {
        view(o).puck_in_side(size, i)
    } else {
        view(o).puck_in_room(size, i)
    };
    Point::new(r.x + p.x, r.y + p.y)
}

fn xy(o: &O, i: usize) -> (f64, f64) {
    (o.context.value(in_x(i)), o.context.value(in_y(i)))
}

#[test]
fn surround_editor_has_every_room_wide_parameter_and_the_first_inputs_on_screen() {
    let o = open();
    let size = DEF.editor.unwrap().size();
    let shown = on_screen(&o, &DEF);
    println!("surroundpan: {size:?}, on screen {shown:?}");
    assert_eq!(size, (700, 580));
    let mut want = vec![
        "center", "distance", "in1h", "in1x", "in1y", "inputs", "layout", "lfe", "lfeCut", "link",
        "spread",
    ];
    want.sort();
    assert_eq!(shown, want);
    all_inside(&o, "surroundpan", size);
}

#[test]
fn a_puck_dragged_alone_linked_and_mirrored_moves_what_the_c_plus_plus_moves() {
    let mut o = open();
    let (_, size) = picture_rect(&o);
    let sq = RoomView::room_square(RoomView::areas(size).room);
    // 0.2 of the room to the right and 0.1 forward, in pixels.
    let (dx, dy) = (0.2 * sq.w * 0.5, -0.1 * sq.h * 0.5);
    let shift = |p: Point| Point::new(p.x + dx, p.y + dy);

    let (one, two) = (xy(&o, 0), xy(&o, 1));
    let from = puck(&o, 0, false);
    drag(&mut o, from, shift(from));
    let alone = (xy(&o, 0), xy(&o, 1));

    o.context.set(LINK, 1.0);
    o.frame(Duration::from_millis(16));
    let from = puck(&o, 0, false);
    drag(&mut o, from, shift(from));
    let linked = (xy(&o, 0), xy(&o, 1));

    o.context.set(LINK, 2.0);
    o.frame(Duration::from_millis(16));
    let from = puck(&o, 0, false);
    drag(&mut o, from, shift(from));
    let mirrored = (xy(&o, 0), xy(&o, 1));
    println!("start {one:?} {two:?}; alone {alone:?}; linked {linked:?}; mirrored {mirrored:?}");

    let near = |a: f64, b: f64| (a - b).abs() < 0.006;
    assert!(near(alone.0.0, one.0 + 0.2) && near(alone.0.1, one.1 + 0.1));
    assert!(alone.1 == two, "off: the other stays");
    let (d1, d2) = (linked.0.0 - alone.0.0, linked.1.0 - alone.1.0);
    assert!(
        near(d1, 0.2) && near(d2, 0.2),
        "link: both by the same offset"
    );
    assert!(near(mirrored.1.0, -mirrored.0.0) && near(mirrored.1.1, mirrored.0.1));
}

#[test]
fn the_side_view_lifts_the_selected_puck_only_where_there_is_a_top_layer() {
    let mut o = open();
    let from = puck(&o, 0, true);
    drag(&mut o, from, Point::new(from.x, from.y - 40.0));
    let on_51 = o.context.value(in_h(0));
    o.context.set(LAYOUT, Layout::S714 as usize as f64);
    o.frame(Duration::from_millis(16));
    let from = puck(&o, 0, true);
    drag(&mut o, from, Point::new(from.x, from.y - 40.0));
    let on_714 = o.context.value(in_h(0));
    println!("height after a lift: 5.1 {on_51}, 7.1.4 {on_714:.3}");
    assert_eq!(on_51, 0.0);
    assert!(on_714 > 0.2);
}

#[test]
fn the_x_y_and_height_knobs_follow_the_selected_input() {
    let mut o = open();
    let before = o.app.knobs[3].index;
    let p = puck(&o, 1, false);
    click(&mut o, p);
    o.frame(Duration::from_millis(16));
    let after: Vec<usize> = o.app.knobs[3..].iter().map(|k| k.index).collect();
    println!(
        "X knob: input 1's {before}, after selecting 2 {after:?}, selected {}",
        view(&o).selected()
    );
    assert_eq!(before, in_x(0));
    assert_eq!(after, vec![in_x(1), in_y(1), in_h(1)]);
}

#[test]
fn the_inputs_list_counts_from_one() {
    let mut o = open();
    let combo = o.app.combo_of(INPUTS).unwrap();
    let selected = o.ui.widget::<zonus_ui::Combo>(combo).unwrap().selected();
    o.ui.with_widget::<zonus_ui::Combo, _>(combo, |c, ctx| {
        c.set_selected(ctx, 3);
        ctx.submit(zonus_ui::ComboAction::Selected(3));
    });
    o.app.update(&mut o.ui, o.key);
    println!(
        "two inputs shown as item {selected}; item 3 wrote {}",
        o.context.value(INPUTS)
    );
    assert_eq!(selected, 1);
    assert_eq!(o.context.value(INPUTS), 4.0);
}

#[test]
fn the_header_says_what_the_track_gives_the_layout_and_what_it_lacks() {
    let mut o = open();
    let readout = o.app.probe().unwrap().readout.unwrap();
    let said = |o: &O| {
        let r = o.ui.widget::<Readout>(readout).unwrap();
        (r.text().to_owned(), r.alert())
    };
    o.context.feed_meter(WIDTH_SLOT, 8.0);
    o.frame(Duration::from_millis(16));
    let fine = said(&o);
    o.context.set(LAYOUT, Layout::S714 as usize as f64);
    o.frame(Duration::from_millis(16));
    let short = said(&o);
    println!("{fine:?} / {short:?}");
    assert_eq!(fine, ("track 8 ch \u{b7} out 1\u{2013}6".into(), false));
    assert_eq!(
        short,
        ("7.1.4 needs 12 channels, the track has 8".into(), true)
    );
    assert_eq!(
        status_text(Layout::Quad, 2).0,
        "Quad needs 4 channels, the track has 2"
    );
}

#[test]
fn the_meters_read_the_peaks_clear_them_and_fall() {
    let mut o = open();
    o.context.take_signals();
    o.context.feed_meter(PEAK_SLOTS + 2, 0.5);
    o.frame(Duration::from_millis(40));
    let read = view(&o).levels()[2];
    let asked = o.context.take_signals() & (1 << READ_SIGNAL) != 0;
    o.context.feed_meter(PEAK_SLOTS + 2, 0.0);
    o.frame(Duration::from_millis(40));
    let fell = view(&o).levels()[2];
    println!("C read {read}, cleared asked {asked}, then {fell}");
    assert_eq!(read, 0.5);
    assert!(asked);
    assert!((fell - 0.5 * 0.85).abs() < 1.0e-6);
}

#[test]
fn surround_editor_snapshot() {
    let mut o = open();
    o.context.set(LAYOUT, Layout::S714 as usize as f64);
    o.context.set(INPUTS, 4.0);
    o.context.set(LINK, 2.0);
    o.context.set(in_h(0), 0.4);
    o.context.feed_meter(WIDTH_SLOT, 12.0);
    for (s, v) in [(0, 0.6f32), (2, 0.3), (8, 0.8), (4, 0.1)] {
        o.context.feed_meter(PEAK_SLOTS + s, v);
    }
    o.frame(Duration::from_millis(40));
    o.frame(Duration::from_millis(16));
    snapshot(&mut o, "surroundpan", DEF.editor.unwrap().size());
}
