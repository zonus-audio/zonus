//! View state, the dock layout and the timeline's units (`Tests_Dock`, the selection rules of the
//! C++ `ViewState`, `musictime`).

use std::cell::Cell;
use std::rc::Rc;

use zonus_app_core::dock_layout::*;
use zonus_app_core::music_time::*;
use zonus_app_core::snap_grid::SnapGrid;
use zonus_app_core::view_state::*;
use zonus_box::Uuid;
use zonus_box::json::{self, Spacing};
use zonus_engine::transport::Transport;
use zonus_model::meter_map::MeterMap;

fn id(n: u128) -> Uuid {
    Uuid::from_u128(n)
}

#[test]
fn the_dock_layout_keeps_its_invariants() {
    let mut keep = DockLayout::default_layout();
    let gone = toolbar_panel_id("deleted");
    keep.insert_panel_at_top_of_main(&gone);
    keep.closed_panels
        .push(toolbar_panel_id("closed-and-deleted"));
    assert!(keep.mentions_panel(&gone));
    let kept = vec![
        toolbar_panel_id(MAIN_TOOLBAR),
        toolbar_panel_id(TRANSPORT_TOOLBAR),
    ];
    assert!(keep.prune_toolbar_panels(&kept));
    assert!(
        !keep.mentions_panel(&gone) && keep.count_panel(&gone) == 0,
        "a deleted toolbar leaves no slot"
    );
    assert!(
        !keep.mentions_panel(&toolbar_panel_id("closed-and-deleted")),
        "nor a closed one"
    );
    assert!(keep.mentions_panel(&kept[0]) && keep.mentions_panel(ARRANGEMENT));

    let mut a = DockLayout::default_layout();
    a.windows[0]
        .root
        .first_tab_group()
        .unwrap()
        .add_as_tab(TEMPO_TABLE, 0);
    a.normalize();
    let b = DockLayout::from_value(&a.to_value());
    assert_eq!(
        json::to_string(&a.to_value(), Spacing::Compact),
        json::to_string(&b.to_value(), Spacing::Compact)
    );
    assert_eq!(a, b, "round trip");

    let inner = DockNode::split(
        Orientation::Vertical,
        vec![DockNode::tabs(&["b"], 0), DockNode::tabs(&["c"], 0)],
        &[0.5, 0.5],
    );
    let mut outer = DockNode::split(
        Orientation::Vertical,
        vec![DockNode::tabs(&["a"], 0), inner],
        &[0.5, 0.5],
    );
    outer.normalize();
    let DockNode::Split {
        children, ratios, ..
    } = &outer
    else {
        panic!("a split")
    };
    assert_eq!(children.len(), 3, "same-orientation nesting flattened");
    assert_eq!(ratios, &vec![0.5, 0.25, 0.25], "proportions kept");
    let mut one = DockNode::split(
        Orientation::Horizontal,
        vec![DockNode::tabs(&["only"], 0)],
        &[1.0],
    );
    one.normalize();
    assert_eq!(
        one,
        DockNode::tabs(&["only"], 0),
        "a one-child split collapses"
    );
    let mut with_empty = DockNode::split(
        Orientation::Horizontal,
        vec![DockNode::tabs(&[], 0), DockNode::tabs(&["x"], 0)],
        &[0.5, 0.5],
    );
    with_empty.normalize();
    assert_eq!(with_empty, DockNode::tabs(&["x"], 0), "empties dropped");

    let mut bad = DockLayout {
        windows: vec![
            DockWindow {
                is_main: true,
                root: DockNode::tabs(&[MIXER], 0),
                ..DockWindow::default()
            },
            DockWindow {
                is_main: true,
                root: DockNode::tabs(&[FX], 0),
                ..DockWindow::default()
            },
        ],
        closed_panels: vec![],
    };
    bad.normalize();
    assert_eq!(
        bad.windows.iter().filter(|w| w.is_main).count(),
        1,
        "one main window"
    );
    let main = bad.windows.iter().find(|w| w.is_main).unwrap();
    assert!(
        main.root.contains_panel(ARRANGEMENT) && main.id == MAIN_WINDOW,
        "the arrangement put back"
    );

    let mut l = DockLayout::default_layout();
    let before = l.clone();
    assert!(!l.remove_panel(ARRANGEMENT), "never the arrangement");
    assert_eq!(l, before);

    let mut l = DockLayout::default_layout();
    l.windows[0]
        .root
        .first_tab_group()
        .unwrap()
        .add_as_tab(MIXER, 0);
    l.closed_panels.push(FX.into());
    l.normalize();
    assert_eq!(
        (l.count_panel(MIXER), l.count_panel(FX)),
        (1, 1),
        "each id once"
    );

    let original = DockNode::tabs(&[ARRANGEMENT], 0);
    let mut root = original.clone();
    root.split_insert(MIXER, Orientation::Horizontal, false);
    assert!(root.is_split());
    let mut l = DockLayout {
        windows: vec![DockWindow {
            is_main: true,
            root,
            ..DockWindow::default()
        }],
        closed_panels: vec![],
    };
    assert!(l.remove_panel(MIXER));
    assert_eq!(
        l.windows[0].root, original,
        "split then remove: back to the shape"
    );
    assert_eq!(
        l.closed_panels,
        vec![MIXER.to_string()],
        "remembered to reopen"
    );

    let d = DockLayout::default_layout();
    for p in [ARRANGEMENT, MIXER, FX, ROUTING, TEMPO_TABLE] {
        assert_eq!(d.count_panel(p), 1, "{p}");
    }
}

#[test]
fn selection_follows_the_cpp_rules_and_announces_every_change() {
    let mut v = ViewState::default();
    let count = Rc::new(Cell::new(0));
    let c = Rc::clone(&count);
    let sub = v.changed.subscribe(move || c.set(c.get() + 1));

    v.select_track(Some(id(1)));
    v.select_track(Some(id(1)));
    assert_eq!(
        count.get(),
        1,
        "selecting the same track again says nothing"
    );
    v.toggle_track_selection(id(2));
    assert_eq!(
        (v.selected_track(), v.selected_tracks()),
        (Some(id(2)), &[id(1), id(2)][..]),
        "added becomes primary"
    );
    v.toggle_track_selection(id(2));
    assert_eq!(
        v.selected_track(),
        Some(id(1)),
        "removing the primary falls back to the last"
    );
    let order = [id(5), id(1), id(3), id(4)];
    assert_eq!(
        v.range_to_track(&order, id(4)),
        vec![id(1), id(3), id(4)],
        "in the panel's order"
    );
    assert_eq!(v.range_to_track(&order, id(9)), vec![id(9)]);

    v.select_clip(id(10));
    v.toggle_comp_selection(id(20));
    assert_eq!(
        (v.selected_clips(), v.selected_comps()),
        (&[id(10)][..], &[id(20)][..]),
        "a mixed selection"
    );
    assert!(
        !v.is_sole_selected_track(id(1)),
        "a clip is selected besides"
    );
    v.select_take(id(30));
    assert!(
        v.selected_clips().is_empty() && v.selected_comps().is_empty(),
        "a take is a focus of its own"
    );
    v.clear_all_selection();
    assert!(v.selected_take().is_none() && v.selected_tracks().is_empty());

    v.select_automation_point(id(40), 3);
    v.select_automation_point(id(41), 1);
    assert!(
        !v.is_automation_point_selected(id(40), 3) && v.is_automation_point_selected(id(41), 1),
        "one lane at a time"
    );

    let before = count.get();
    v.set_zoom_x(5000.0);
    assert_eq!(v.zoom_x(), MAX_ZOOM);
    v.set_zoom_x(5000.0);
    assert_eq!(
        count.get(),
        before + 1,
        "a clamped zoom that did not move says nothing"
    );
    v.set_meter_map(MeterMap::default());
    assert_eq!(
        count.get(),
        before + 1,
        "the same grid handed over again says nothing"
    );
    drop(sub);
    v.select_track(None);
    assert_eq!(
        count.get(),
        before + 1,
        "a dropped subscription hears nothing"
    );
}

#[test]
fn bars_beats_ticks_and_the_timeline_x() {
    let meter = MeterMap::default();
    let b = beat_to_bbt(&meter, 5.5);
    assert_eq!(
        b,
        Bbt {
            bar: 2,
            beat: 2,
            tick: 480
        }
    );
    assert_eq!(bbt_to_beat(&meter, 2, 2, 480), 5.5);
    assert_eq!(
        bbt_to_beat(&meter, 0, 9, 99999),
        4.0,
        "clamped into the bar and the beat"
    );

    let t = Transport::new();
    t.prepare(48000.0);
    t.set_tempo(120.0);
    let mut v = ViewState::default();
    // 28 px a beat; 120 BPM is half a second a beat.
    assert_eq!(timeline_sample_for_x(28.0, &t, &v, false), 24000);
    assert_eq!(timeline_x_for_sample(24000, &t, &v), 28.0);
    v.set_snap_grid(SnapGrid::Bar);
    assert_eq!(
        timeline_sample_for_x(28.0 * 2.9, &t, &v, true),
        4 * 24000,
        "snapped to the nearest bar line"
    );
    assert_eq!(
        timeline_sample_for_x(-50.0, &t, &v, false),
        0,
        "never before 0"
    );
}
