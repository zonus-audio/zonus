//! Named track layouts and the per-track view state (`Tests_TrackLayouts.cpp`).

use zonus_box::Uuid;
use zonus_model::project::{Project, TrackView};
use zonus_model::schema::key;
use zonus_model::track_layouts::{self as lay, Entry, Layout, Scope};

fn ids() -> (Uuid, Uuid, Uuid) {
    (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4())
}

#[test]
fn a_new_track_joins_visible_and_a_gone_one_is_kept_in_the_store() {
    let (a, b, c) = ids();
    let l = Layout {
        scope: Scope::Mixer,
        name: "L".into(),
        entries: vec![Entry::track(b, true, 0), Entry::track(a, true, 0)],
    };
    let r = lay::reconcile(&l, &[a, b, c]);
    assert_eq!(lay::visible_tracks(&r, false), [b, a, c]);
    assert!(
        r.last().unwrap().visible,
        "a track you cannot see is a track you have lost"
    );

    let r = lay::reconcile(&l, &[a, c]);
    assert_eq!(lay::visible_tracks(&r, false), [a, c]);
    assert_eq!(l.entries.len(), 2, "the stored layout still names b");
}

#[test]
fn hidden_entries_show_when_peeking_and_separators_never_name_a_track() {
    let (a, b, c) = ids();
    let l = Layout {
        entries: vec![
            Entry::track(a, true, 0),
            Entry::separator("Drums", 0),
            Entry::track(b, false, 0),
            Entry::track(c, true, 0),
        ],
        ..Layout::default()
    };
    let r = lay::reconcile(&l, &[a, b, c]);
    assert_eq!(lay::visible_tracks(&r, false), [a, c]);
    assert_eq!(lay::visible_tracks(&r, true), [a, b, c]);
    assert!(r[1].is_separator() && r[1].label == "Drums");
}

#[test]
fn a_move_past_the_end_lands_at_the_end_and_out_of_range_is_nothing() {
    let (a, b, c) = ids();
    let mut e = vec![
        Entry::track(a, true, 0),
        Entry::track(b, true, 0),
        Entry::track(c, true, 0),
    ];
    lay::move_entry(&mut e, 0, 99);
    assert_eq!(lay::visible_tracks(&e, false), [b, c, a]);
    lay::move_entry(&mut e, -1, 0);
    lay::move_entry(&mut e, 5, 0);
    lay::move_entry(&mut e, 1, 1);
    assert_eq!(lay::visible_tracks(&e, false), [b, c, a]);
}

#[test]
fn a_layout_round_trips_in_cpps_shape() {
    let (a, b, _) = ids();
    let l = Layout {
        scope: Scope::Mixer,
        name: "Mix".into(),
        entries: vec![
            Entry::track(a, true, 140),
            Entry::separator("Drums", 0xff10_2030),
            Entry::track(b, false, 0),
        ],
    };
    let v = lay::to_value(&l);
    let e = v.get("entries").as_array().unwrap();
    assert!(!e[0].has_property("hidden") && e[0].get("width").to_int() == 140);
    assert!(!e[2].has_property("width") && e[2].get("hidden").to_bool());
    assert_eq!(
        e[1].get("colour").to_int(),
        0xff10_2030_u32 as i32,
        "an int, as C++ writes it"
    );
    assert_eq!(lay::from_value(&v), l);

    let junk = zonus_box::json::parse_or_void(
        r#"{"name":"X","entries":[{"track":""},7,{"separator":""}]}"#,
    );
    let back = lay::from_value(&junk);
    assert_eq!(back.scope, Scope::Mixer, "no scope reads as the mixer");
    assert_eq!(
        back.entries.len(),
        1,
        "neither a track nor a separator is skipped"
    );
}

#[test]
fn saving_switching_renaming_and_losing_one() {
    let mut p = Project::new();
    let t1 = p.add_track("One", Uuid::nil());
    p.add_track("Two", Uuid::nil());
    assert!(p.active_track_layout(Scope::Mixer).is_none());
    assert!(p.track_layouts().is_empty() && p.view_property(key::TRACK_LAYOUTS).is_void());

    p.set_track_hidden(t1, TrackView::Mixer, true);
    let snap = p.capture_track_layout(Scope::Mixer, "Mix");
    assert_eq!(snap.entries.len(), 2);
    assert!(!snap.entries[0].visible);

    p.save_track_layout(&snap);
    p.set_active_track_layout(Scope::Mixer, "Mix");
    assert!(p.active_track_layout(Scope::Mixer).is_some());
    assert!(
        p.active_track_layout(Scope::Arrangement).is_none(),
        "the lists are independent"
    );

    assert!(p.rename_track_layout(Scope::Mixer, "Mix", "  Final "));
    assert_eq!(p.active_track_layout_name(Scope::Mixer), "Final");
    assert!(
        !p.rename_track_layout(Scope::Mixer, "Final", "   "),
        "never empty"
    );
    p.save_track_layout(&Layout {
        name: "Other".into(),
        ..Layout::default()
    });
    assert!(
        !p.rename_track_layout(Scope::Mixer, "Other", "Final"),
        "never a taken name"
    );
    p.save_track_layout(&Layout::default());
    assert_eq!(
        p.track_layouts().len(),
        2,
        "the default cannot be overwritten"
    );

    p.remove_track_layout(Scope::Mixer, "Final");
    assert_eq!(p.track_layouts_of(Scope::Mixer).len(), 1);
    assert!(p.active_track_layout(Scope::Mixer).is_none());
    assert_eq!(p.active_track_layout_name(Scope::Mixer), "");
}

#[test]
fn the_arrangement_rows_never_give_the_master_a_layout_row() {
    let mut q = Project::new();
    q.ensure_master_track();
    let one = q.add_track("One", Uuid::nil());
    let two = q.add_track("Two", Uuid::nil());
    let three = q.add_track("Three", Uuid::nil());
    let tracks = q.tracks();
    let at = |rows: &[usize]| rows.iter().map(|i| tracks[*i]).collect::<Vec<_>>();
    assert_eq!(at(&q.arrangement_row_order()), [one, two, three]);

    q.save_track_layout(&Layout {
        scope: Scope::Arrangement,
        name: "Reversed".into(),
        entries: vec![
            Entry::track(three, true, 0),
            Entry::separator("", 0),
            Entry::track(two, true, 0),
            Entry::track(one, true, 0),
        ],
    });
    q.set_active_track_layout(Scope::Arrangement, "Reversed");
    assert_eq!(at(&q.arrangement_row_order()), [three, two, one]);

    let four = q.add_track("Four", Uuid::nil());
    let tracks = q.tracks();
    let rows: Vec<_> = q
        .arrangement_row_order()
        .iter()
        .map(|i| tracks[*i])
        .collect();
    assert_eq!(
        rows,
        [three, two, one, four],
        "a new track still gets a row"
    );

    q.set_view_property(key::VIEW_SHOW_MASTER_LANE, true);
    assert_eq!(
        q.arrangement_row_order()[0],
        0,
        "the master's lane, shown, is row 0"
    );
    assert_eq!(q.arrangement_row_order().len(), 5);
}

#[test]
fn a_layouts_content_is_undoable_and_switching_is_not() {
    let mut u = Project::new();
    u.ensure_master_track();
    u.add_track("One", Uuid::nil());
    u.add_track("Two", Uuid::nil());
    let cap = u.capture_track_layout(Scope::Mixer, "Mix");
    u.save_track_layout(&cap);
    u.set_active_track_layout(Scope::Mixer, "Mix");
    let mut with_sep = u.active_track_layout(Scope::Mixer).unwrap();
    with_sep.entries.insert(0, Entry::separator("Drums", 0));
    u.save_track_layout(&with_sep);
    let seps = |u: &Project| {
        u.active_track_layout(Scope::Mixer)
            .map_or(0, |l| l.entries.iter().filter(|e| e.is_separator()).count())
    };
    assert_eq!(seps(&u), 1);
    u.undo();
    assert_eq!(seps(&u), 0);
    u.redo();
    assert_eq!(seps(&u), 1);

    u.set_active_track_layout(Scope::Mixer, "");
    u.undo();
    assert_eq!(
        u.active_track_layout_name(Scope::Mixer),
        "",
        "the switch was no undo step"
    );
    u.set_active_track_layout(Scope::Mixer, "Mix");
    assert_eq!(seps(&u), 0, "the undo took the separator");
}

#[test]
fn the_mixer_rows_keep_a_hidden_track_and_add_a_separator() {
    let mut m = Project::new();
    m.ensure_master_track();
    let k1 = m.add_track("Kick", Uuid::nil());
    m.add_track("Snare", Uuid::nil());
    assert_eq!(m.mixer_rows().len(), 2);
    m.set_track_hidden(k1, TrackView::Mixer, true);
    assert_eq!(m.mixer_rows().len(), 2);
    assert_eq!(m.mixer_rows().iter().filter(|e| e.visible).count(), 1);
    assert_eq!(m.num_hidden_tracks(TrackView::Mixer), 1);
    assert_eq!(m.num_hidden_tracks(TrackView::Arrangement), 0);

    let mut with_sep = m.capture_track_layout(Scope::Mixer, "Mix");
    with_sep.entries.insert(0, Entry::separator("Drums", 0));
    m.save_track_layout(&with_sep);
    m.set_active_track_layout(Scope::Mixer, "Mix");
    assert_eq!(m.mixer_rows().len(), 3);
    assert!(m.mixer_rows()[0].is_separator());
}

#[test]
fn view_state_is_clamped_persisted_and_never_undone() {
    let mut p = Project::new();
    let t = p.add_track("T", Uuid::nil());
    p.set_track_height(t, 9);
    p.set_track_mixer_width(t, 1000);
    p.set_track_collapse(t, 7);
    p.set_tracks_hidden(&[t], TrackView::Arrangement, true);
    let b = p.track_box(t).unwrap();
    assert_eq!(b.get(key::HEIGHT_PX).to_int(), 40);
    assert_eq!(b.get(key::MIXER_WIDTH).to_int(), 260);
    assert_eq!(b.get(key::FOLDER_COLLAPSE).to_int(), 2);
    assert!(p.is_track_hidden_in(t, TrackView::Arrangement));
    p.set_track_mixer_width(t, -5);
    p.set_track_height(t, 9000);
    assert_eq!(
        p.track_mixer_width(t),
        0,
        "0 is the skin's default, unclamped"
    );
    assert_eq!(p.track_box(t).unwrap().get(key::HEIGHT_PX).to_int(), 600);
    p.set_track_mixer_width(t, 20);
    assert_eq!(p.track_mixer_width(t), 48);
    p.undo();
    assert!(
        p.track_box(t).is_none(),
        "nothing on the undo stack: the undo took the track"
    );
}
