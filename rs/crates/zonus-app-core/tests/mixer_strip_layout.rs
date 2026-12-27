//! A strip's rows and the master's column (C++ `MixerView::resized`), worked out by hand from the
//! C++ for a Modern mixer 800 x 500 with the default sections: pan, buttons, the routing row, four
//! insert positions, two send positions, the read-outs.

use zonus_app_core::geometry::Rect;
use zonus_app_core::mixer::MixerOptions;
use zonus_app_core::mixer_skin;
use zonus_app_core::mixer_strip_layout::{Bands, StripKind, master_rects, strip_rects};

fn bands(has_vca: bool) -> Bands {
    Bands::of(
        &mixer_skin::by_id("modern").metrics,
        &MixerOptions::default(),
        480,
        has_vca,
    )
}

const STRIP: Rect = Rect {
    x: 0,
    y: 20,
    w: 104,
    h: 480,
};

#[test]
fn the_bands_every_strip_shares_leave_the_fader_its_minimum() {
    let b = bands(false);
    println!("{b:?}");
    // 4 + 4 + band 11 + name 16 + pan 40 + buttons 20 + 2 + routing 18 + gap 10 + read-outs 30
    // + sends 38 + the fader's 56 leave 231 for the inserts, which ask for 4 x 18.
    assert_eq!(b.inserts, 72);
    assert_eq!(b.sends, 38);
    let tight = Bands::of(
        &mixer_skin::by_id("modern").metrics,
        &MixerOptions::default(),
        300,
        false,
    );
    assert_eq!(
        tight.inserts, 51,
        "a short mixer: the column yields, not the fader"
    );
}

#[test]
fn a_tracks_strip_has_its_knob_with_phase_and_fx_beside_it_then_the_routing_pads() {
    let r = strip_rects(STRIP, &bands(false), StripKind::Track, 2, &[]);
    println!("{r:?}");
    assert_eq!(r.pan, Rect::new(32, 51, 40, 40));
    // Ø centred in the gap right of the knob, FX stacked in the gap left of it.
    assert_eq!(r.phase, Rect::new(77, 62, 18, 18));
    assert_eq!(r.fx, Rect::new(6, 56, 24, 30));
    assert_eq!(r.buttons[0], Rect::new(5, 91, 22, 20));
    // S/R split in two, IN and OUT whole: a third of the row each.
    assert_eq!(r.sends_pad, Rect::new(5, 113, 15, 18));
    assert_eq!(r.receives_pad, Rect::new(20, 113, 15, 18));
    assert_eq!(r.in_pad, Rect::new(37, 113, 30, 18));
    assert_eq!(r.out_pad, Rect::new(69, 113, 30, 18));
}

#[test]
fn the_insert_and_send_positions_sit_above_the_fader_which_keeps_the_meter_beside_it() {
    let r = strip_rects(STRIP, &bands(false), StripKind::Track, 2, &[]);
    assert_eq!(r.insert_bounds, Rect::new(4, 131, 96, 72));
    assert_eq!(
        r.inserts,
        [
            Rect::new(5, 132, 94, 16),
            Rect::new(5, 150, 94, 16),
            Rect::new(5, 168, 94, 16),
            Rect::new(5, 186, 94, 16)
        ]
    );
    assert_eq!(
        r.sends,
        [Rect::new(5, 206, 94, 16), Rect::new(5, 224, 94, 16)]
    );
    assert_eq!(r.readouts, Rect::new(4, 466, 96, 28));
    assert_eq!(r.fader, Rect::new(4, 251, 56, 215));
    assert_eq!(r.meter, Rect::new(62, 251, 38, 215));
    assert!(r.vca_slot.is_empty(), "no VCA in the project, no slot");
}

#[test]
fn a_project_with_a_vca_gives_every_strip_its_group_slot_under_the_fader() {
    let b = bands(true);
    let r = strip_rects(STRIP, &b, StripKind::Track, 2, &[]);
    println!("{r:?}");
    assert_eq!(r.vca_slot, Rect::new(5, 453, 94, 12));
    assert_eq!(r.fader.bottom(), 452);
}

#[test]
fn a_vca_strip_has_m_and_s_a_wide_fader_and_no_meter_but_keeps_every_line() {
    let r = strip_rects(STRIP, &bands(true), StripKind::Vca, 2, &[]);
    println!("{r:?}");
    assert!(r.pan.is_empty() && r.phase.is_empty() && r.fx.is_empty());
    assert!(
        r.buttons[0].is_empty() && r.buttons[1].is_empty(),
        "no I, no R"
    );
    assert_eq!(r.buttons[2], Rect::new(5, 91, 46, 20));
    assert_eq!(r.buttons[3], Rect::new(53, 91, 46, 20));
    assert!(r.sends_pad.is_empty() && r.out_pad.is_empty());
    assert!(r.inserts.is_empty() && r.sends.is_empty());
    assert_eq!(r.insert_bounds, Rect::new(4, 131, 96, 72), "reserved");
    assert_eq!(r.fader, Rect::new(4, 251, 96, 201));
    assert!(r.meter.is_empty());
    assert_eq!(
        r.vca_slot,
        Rect::new(5, 453, 94, 12),
        "a group inside a group says so"
    );
}

#[test]
fn the_master_column_puts_its_monitor_controls_and_loudness_where_a_track_has_pan_and_buttons() {
    let col = Rect::new(696, 20, 104, 480);
    let m = master_rects(col, &bands(false), 2, &[]);
    println!("{m:?}");
    assert_eq!(m.name, Rect::new(700, 35, 96, 16));
    assert_eq!(m.mono, Rect::new(701, 51, 46, 16));
    assert_eq!(m.dim, Rect::new(749, 51, 46, 16));
    assert_eq!(m.correlation, Rect::new(700, 69, 96, 12));
    assert_eq!(m.loudness, Rect::new(700, 85, 96, 26));
    assert_eq!(m.fx, Rect::new(701, 113, 38, 18));
    assert_eq!(m.out_pad, Rect::new(741, 113, 54, 18));
    assert_eq!(m.insert_bounds, Rect::new(700, 131, 96, 110));
    assert_eq!(m.inserts.len(), 4);
    assert_eq!(m.inserts[0], Rect::new(701, 132, 94, 16));
    assert_eq!(m.readouts, Rect::new(700, 466, 96, 30));
    // On the tracks' line.
    assert_eq!(m.fader, Rect::new(700, 251, 56, 215));
    assert_eq!(m.meter, Rect::new(758, 251, 38, 215));
}

#[test]
fn hidden_sections_give_their_rows_back_and_a_wider_meter_takes_from_the_fader() {
    let o = MixerOptions {
        show_routing: false,
        show_inserts: false,
        show_sends: false,
        ..MixerOptions::default()
    };
    let b = Bands::of(&mixer_skin::by_id("modern").metrics, &o, 480, false);
    assert_eq!((b.inserts, b.sends), (0, 0));
    let r = strip_rects(STRIP, &b, StripKind::Track, 6, &[]);
    println!("{r:?}");
    // The routing row is reserved when hidden (C++ keeps its line), its pads are not there.
    assert!(r.sends_pad.is_empty());
    assert_eq!(r.fader.y, 141);
    assert_eq!(r.meter.w, 38 + 4 * 3);
}

#[test]
fn a_devices_mini_graph_sits_under_its_position_and_the_column_grows_on_every_strip() {
    // The tallest strip asks 4 x 18 + 40: every strip's column is that (231 px of room).
    let b = Bands::with_column(
        &mixer_skin::by_id("modern").metrics,
        &MixerOptions::default(),
        480,
        false,
        4 * 18 + 40,
    );
    assert_eq!(b.inserts, 112);
    // Position 0 has a 40 px graph, position 1 none.
    let r = strip_rects(STRIP, &b, StripKind::Track, 2, &[Some(40), None]);
    println!("{:?} {:?}", r.inserts, r.previews);
    let top = r.insert_bounds.y;
    assert_eq!(r.inserts[0].y, top + 1, "the header");
    assert_eq!(r.previews.len(), 1);
    let p = r.previews[0];
    assert_eq!(p.index, 0);
    assert_eq!(
        p.edge_y,
        top + 18 + 40,
        "its bottom edge, the one a drag resizes"
    );
    assert_eq!(
        p.mini,
        Rect::new(
            r.insert_bounds.x + 2,
            top + 18 + 1,
            r.insert_bounds.w - 4,
            38
        )
    );
    assert_eq!(
        r.inserts[1].y,
        top + 18 + 40 + 1,
        "the next header under the graph"
    );
    // A strip whose devices ask for less leaves the rest blank: the same column.
    let plain = strip_rects(STRIP, &b, StripKind::Track, 2, &[]);
    assert_eq!(plain.insert_bounds, r.insert_bounds);
    assert_eq!(plain.fader.y, r.fader.y, "the faders line up");
}
