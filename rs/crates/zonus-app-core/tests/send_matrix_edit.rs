//! The routing matrix answering the pointer (C++ `SendMatrixViewMouse.cpp`): an empty cell makes a
//! send of its row's channels, the parent column switches the feed or feeds it from a group, a
//! send's buttons and level and pan, several sends unfolding the track, the menus, the wheel and a
//! typed level.

use zonus_app_core::send_level::dragged;
use zonus_app_core::send_matrix::{self as sm, cell_buttons};
use zonus_app_core::send_matrix_edit::{Live, MatrixEdit, MenuFor, Press, Release, SendRef};
use zonus_box::Uuid;
use zonus_model::project::{Project, SendChannels};

struct Fx {
    p: Project,
    m: MatrixEdit,
    vox: Uuid,
    bus: Uuid,
}

/// Vox and Bus, no sends; rows: Vox, Bus. Columns: parent, Vox, Bus.
fn fx() -> Fx {
    let mut p = Project::new();
    p.ensure_master_track();
    let vox = p.add_track("Vox", Uuid::nil());
    let bus = p.add_track("Bus", Uuid::nil());
    let mut m = MatrixEdit::default();
    m.refresh(&p, &[]);
    Fx { p, m, vox, bus }
}

/// The middle of a part of cell (row, col).
fn centre(r: zonus_app_core::geometry::Rect) -> (i32, i32) {
    (r.x + r.w / 2, r.y + r.h / 2)
}

#[test]
fn an_empty_cell_makes_a_unity_post_fader_send_of_its_rows_channels() {
    let mut f = fx();
    let (x, y) = centre(f.m.grid().cell_bounds(0, 2));
    assert_eq!(f.m.press(&mut f.p, x, y, false, false), Press::Edited);
    let s = &f.p.sends(f.vox)[0];
    assert_eq!((s.target, s.gain, s.tap, s.src_count), (f.bus, 1.0, 0, 0));
    // Its own column takes nothing.
    let (x, y) = centre(f.m.grid().cell_bounds(0, 1));
    assert_eq!(f.m.press(&mut f.p, x, y, false, false), Press::Nothing);
}

#[test]
fn the_parent_cell_switches_the_feed_and_a_group_row_feeds_it_from_its_channels() {
    let mut f = fx();
    let (x, y) = centre(f.m.grid().cell_bounds(0, 0));
    assert!(f.p.master_send(f.vox));
    assert_eq!(f.m.press(&mut f.p, x, y, false, false), Press::Edited);
    assert!(!f.p.master_send(f.vox), "off");
    // A six-channel track, unfolded: its 3/4 row feeds the parent from 3/4, the feed on with it.
    f.p.set_track_channels(f.vox, 6);
    f.m.refresh(&f.p, &[]);
    let (x, y) = centre(f.m.grid().row_header_bounds(0));
    f.m.press(&mut f.p, x, y, false, false);
    assert!(f.m.rows()[0].expanded, "its name folds its groups out");
    let (x, y) = centre(f.m.grid().cell_bounds(2, 0));
    assert_eq!(f.m.press(&mut f.p, x, y, false, false), Press::Edited);
    let pm = f.p.track_parent_mapping(f.vox);
    println!("{pm:?}");
    assert_eq!((pm.src_first, pm.count), (2, 2));
    assert!(f.p.master_send(f.vox), "the feed back on");
}

#[test]
fn a_sends_buttons_switch_its_tap_mute_phase_and_remove_it() {
    let mut f = fx();
    f.p.add_send(f.vox, f.bus, 0.5, false, 0.0, SendChannels::default());
    f.m.refresh(&f.p, &[]);
    let b = cell_buttons(f.m.grid().cell_bounds(0, 2));
    let press = |f: &mut Fx, r| {
        let (x, y) = centre(r);
        f.m.press(&mut f.p, x, y, false, false)
    };
    assert_eq!(press(&mut f, b.tap), Press::Edited);
    assert_eq!(f.p.sends(f.vox)[0].tap, 1, "post, then pre-fader");
    press(&mut f, b.mute);
    press(&mut f, b.phase);
    let s = &f.p.sends(f.vox)[0];
    assert!(s.mute && s.phase);
    press(&mut f, b.remove);
    assert!(f.p.sends(f.vox).is_empty());
}

#[test]
fn a_level_drags_live_and_commits_once_its_read_out_types_it_and_a_reset_puts_it_back() {
    let mut f = fx();
    f.p.add_send(f.vox, f.bus, 0.5, false, 0.0, SendChannels::default());
    f.m.refresh(&f.p, &[]);
    let r = SendRef {
        hw: false,
        track: f.vox,
        index: 0,
    };
    let b = cell_buttons(f.m.grid().cell_bounds(0, 2));
    let (x, y) = centre(b.level);
    assert_eq!(f.m.press(&mut f.p, x, y, false, false), Press::Nothing);
    let live = f.m.drag_to(x, y - 40).expect("live");
    assert_eq!(live, Live::Gain(r, dragged(0.5, 40, 160)));
    assert_eq!(f.p.sends(f.vox)[0].gain, 0.5, "not written while dragging");
    assert_eq!(f.m.release(&mut f.p), Release::Committed);
    assert!((f.p.sends(f.vox)[0].gain - dragged(0.5, 40, 160)).abs() < 1e-6);

    // A click on the knob moves nothing (its second click resets it); one on its dB types it.
    f.m.press(&mut f.p, x, y, false, false);
    assert_eq!(
        f.m.release(&mut f.p),
        Release::Nothing,
        "a click on the knob"
    );
    let (lx, ly) = centre(b.level_label);
    f.m.press(&mut f.p, lx, ly, false, false);
    // A real click wobbles a pixel or two: still a click, not a drag (4 px).
    assert_eq!(
        f.m.drag_to(lx, ly - 2),
        None,
        "under the slack nothing moves"
    );
    let Release::TypeLevel(at, sref, text) = f.m.release(&mut f.p) else {
        panic!("a click on the read-out types into it")
    };
    assert_eq!(sref, r);
    assert!(
        at.contains(b.level.x, b.level.y) && at.w == b.badge.w,
        "typed across the cell over its knobs: {at:?}"
    );
    println!("typed {text}");
    assert!(MatrixEdit::type_level(&mut f.p, r, "-6"));
    assert!((f.p.sends(f.vox)[0].gain - 0.501_187).abs() < 1e-4);
    assert!(
        !MatrixEdit::type_level(&mut f.p, r, ""),
        "nothing typed is nothing changed"
    );

    assert_eq!(f.m.press(&mut f.p, x, y, true, false), Press::Edited);
    assert_eq!(
        f.p.sends(f.vox)[0].gain,
        1.0,
        "reset (⌘ or a double-click): 0 dB"
    );
    // The pan knob follows the pointer upwards: half its travel (80 px) from the centre is right.
    let (px, py) = centre(b.pan);
    assert_eq!(f.m.press(&mut f.p, px, py, false, false), Press::Nothing);
    assert_eq!(
        f.m.release(&mut f.p),
        Release::Nothing,
        "a click moves nothing"
    );
    f.m.press(&mut f.p, px, py, false, false);
    assert!(matches!(f.m.drag_to(px, py - 80), Some(Live::Pan(_, v)) if v == 1.0));
    f.m.release(&mut f.p);
    assert_eq!(f.p.sends(f.vox)[0].pan, 1.0);
    assert_eq!(f.m.press(&mut f.p, px, py, true, false), Press::Edited);
    assert_eq!(f.p.sends(f.vox)[0].pan, 0.0, "reset: the centre");
}

#[test]
fn several_sends_unfold_the_track_and_a_menu_picks_their_channels() {
    let mut f = fx();
    f.p.set_track_channels(f.vox, 6);
    let ch = |a, b| SendChannels {
        src_first: a,
        src_count: b,
        dst_first: 0,
    };
    f.p.add_send(f.vox, f.bus, 1.0, false, 0.0, ch(0, 2));
    f.p.add_send(f.vox, f.bus, 1.0, false, 0.0, ch(2, 2));
    f.m.refresh(&f.p, &[]);
    let (x, y) = centre(f.m.grid().cell_bounds(0, 2));
    assert_eq!(f.m.press(&mut f.p, x, y, false, false), Press::Unfolded);
    assert!(f.m.rows()[0].expanded);
    // On the 3/4 row now: one send, whose menu moves it to 5/6.
    let row =
        f.m.rows()
            .iter()
            .position(|r| r.channels.label == "3/4")
            .unwrap();
    let (x, y) = centre(f.m.grid().cell_bounds(row, 2));
    let Press::Menu(rows, what) = f.m.press(&mut f.p, x, y, false, true) else {
        panic!("the cell's menu")
    };
    let id = rows
        .iter()
        .find_map(|r| match r {
            zonus_app_core::menu_rows::MenuRow::Item { id, label, .. } if label == "5/6" => {
                Some(*id)
            }
            _ => None,
        })
        .unwrap();
    assert!(matches!(what, MenuFor::Cell { .. }));
    assert_eq!(
        f.m.menu_choice(&mut f.p, &what, id),
        zonus_app_core::send_matrix_edit::Choice::Edited
    );
    assert_eq!(f.p.sends(f.vox)[1].src_first, 4);
    let _ = sm::CELL_H;
}

#[test]
fn the_wheel_moves_a_level_live_and_its_commit_comes_once() {
    let mut f = fx();
    f.p.add_send(f.vox, f.bus, 0.5, false, 0.0, SendChannels::default());
    f.m.refresh(&f.p, &[]);
    let (x, y) = centre(cell_buttons(f.m.grid().cell_bounds(0, 2)).level);
    let a = f.m.wheel(&f.p, x, y, 1.0).expect("over one send");
    let b = f.m.wheel(&f.p, x, y, 1.0).expect("again");
    let (Live::Gain(_, ga), Live::Gain(_, gb)) = (a, b) else {
        panic!()
    };
    assert!(
        gb > ga,
        "the second notch from the first's level: {ga} {gb}"
    );
    assert_eq!(f.p.sends(f.vox)[0].gain, 0.5);
    assert!(f.m.commit_wheel(&mut f.p));
    assert!((f.p.sends(f.vox)[0].gain - gb).abs() < 1e-6);
    assert!(!f.m.commit_wheel(&mut f.p), "once");
    // A mouse wheel's notch is 10/256, a trackpad's pixel 0.5/256.
    assert_eq!(
        zonus_app_core::send_level::wheel_delta(true, 1.0),
        10.0 / 256.0
    );
    assert_eq!(
        zonus_app_core::send_level::wheel_delta(false, 20.0),
        10.0 / 256.0
    );
    assert!(
        f.m.wheel(&f.p, 5, 5, 1.0).is_none(),
        "not over a send: the view scrolls"
    );
}

/// C++ `getTooltip`: the parent column, an empty cell, one send's buttons, nothing on its own column.
#[test]
fn the_matrix_says_what_each_part_under_the_pointer_does() {
    let mut f = fx();
    let tip = |f: &Fx, r: zonus_app_core::geometry::Rect| {
        let (x, y) = centre(r);
        f.m.tooltip_at(&f.p, x, y)
    };
    let g = f.m.grid().clone();
    assert_eq!(
        tip(&f, g.cell_bounds(0, 0)).as_deref(),
        Some("Feed to the parent on / off - right-click for its channels")
    );
    assert_eq!(
        tip(&f, g.cell_bounds(0, 2)).as_deref(),
        Some("Click to send all its channels")
    );
    assert_eq!(tip(&f, g.cell_bounds(0, 1)), None, "its own column");
    let (x, y) = centre(g.cell_bounds(0, 2));
    f.m.press(&mut f.p, x, y, false, false);
    f.m.refresh(&f.p, &[]);
    let b = cell_buttons(f.m.grid().cell_bounds(0, 2));
    assert_eq!(
        tip(&f, b.tap).as_deref(),
        Some("Tap: post-fader (click to cycle)")
    );
    assert_eq!(tip(&f, b.mute).as_deref(), Some("Mute send"));
    assert_eq!(tip(&f, b.remove).as_deref(), Some("Remove send"));
    assert!(tip(&f, b.level).unwrap().starts_with("Level (dB)"));
    assert!(tip(&f, b.badge).unwrap().starts_with("Channels it takes"));
}
