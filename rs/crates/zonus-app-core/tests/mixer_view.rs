//! The mixer's layout (C++ `MixerView::resized` with the skin's metrics): strips in row order, the
//! master pinned on the right, the rows inside a strip, a skin changing them, and what a press is
//! over. The fader's law on screen is `tests/fader_look.rs`.

use zonus_app_core::geometry::Rect;
use zonus_app_core::meter_style::MeterConfig;
use zonus_app_core::metering_state::MeteringState;
use zonus_app_core::mixer::{Mixer, MixerSlot};
use zonus_app_core::view_state::{View, ViewState};
use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::project::TrackView;

fn fx() -> (Project, ViewState, Mixer, Uuid, Uuid) {
    let mut p = Project::new();
    p.ensure_master_track();
    let folder = p.add_track("Drums", Uuid::nil());
    let kick = p.add_track("Kick", Uuid::nil());
    p.set_track_parent(kick, folder);
    let v = ViewState::default();
    let mut m = Mixer::default();
    m.refresh(&p, &v);
    m.set_size(800, 500);
    (p, v, m, folder, kick)
}

#[test]
fn strips_go_in_row_order_and_the_master_is_pinned_on_the_right() {
    let (_, _, m, folder, kick) = fx();
    let placed = m.placed();
    let ids: Vec<Uuid> = placed.iter().map(|(s, _)| s.id).collect();
    assert_eq!(ids[..2], [folder, kick]);
    assert!(placed[2].0.master, "the master last");
    // Modern: 104 wide (C++ `ModernMixerSkin::metrics`, not the struct's default 92).
    assert_eq!(placed[0].1.strip, Rect::new(0, 20, 104, 480));
    assert_eq!(placed[1].1.strip.x, 104);
    assert_eq!(placed[2].1.strip, Rect::new(696, 20, 104, 480));
}

#[test]
fn a_strips_rows_from_the_top_and_the_fader_and_meter_in_what_is_left() {
    let (_, _, m, ..) = fx();
    let r = m.placed()[0].1.clone();
    // Inside 4 px: band 11, name 16, pan 40, buttons 20, gap 10; the read-outs 28 at the bottom.
    assert_eq!(r.band, Rect::new(4, 24, 96, 11));
    assert_eq!(r.name, Rect::new(4, 35, 96, 16));
    assert_eq!(r.pan, Rect::new(32, 51, 40, 40));
    assert_eq!(r.buttons[0], Rect::new(5, 91, 22, 20));
    assert_eq!(r.buttons[3].right(), 99);
    assert_eq!(r.readouts, Rect::new(4, 466, 96, 28));
    // Under the routing row, four insert and two send positions; then the gap. The meter column
    // is Modern's 38: its scale, two bars and the gain-reduction lane.
    assert_eq!(r.meter, Rect::new(62, 251, 38, 215));
    assert_eq!(r.fader, Rect::new(4, 251, 56, 215));
    let master = m.placed()[2].1.clone();
    assert_eq!(master.fader.y, r.fader.y, "the master's fader lines up");
    assert!(master.pan.is_empty() && master.buttons[2].is_empty());
}

#[test]
fn an_analog_skin_lays_out_its_chunkier_module() {
    let (_, v, mut m, ..) = fx();
    m.set_skin("consoleE");
    let placed = m.placed();
    let r = placed[0].1.clone();
    println!("{r:?}");
    assert_eq!(r.strip, Rect::new(0, 22, 116, 478));
    // Inside 4: band 11, name 18, pan 46, buttons 22, gap 12; read-outs 30 less 2 at the bottom.
    assert_eq!(r.name, Rect::new(4, 37, 108, 18));
    assert_eq!(r.pan, Rect::new(35, 55, 46, 46));
    assert_eq!(r.buttons[0].y, 101);
    // Buttons 22, routing 20, inserts 72, sends 38, gap 12.
    assert_eq!(r.fader.y, 101 + 22 + 20 + 72 + 38 + 12);
    assert_eq!(r.meter.w, 48);
    assert_eq!(placed[2].1.strip.x, 800 - 116, "the master too");
    let scene = m.scene(&v, &MeteringState::default(), MeterConfig::default(), None);
    assert_eq!(scene.header, Rect::new(0, 0, 800, 22));
    assert_eq!(scene.header_label, "  MIXER  -  CONSOLE E");
    m.set_skin("no such skin");
    assert_eq!(m.skin.id, "modern");
}

#[test]
fn a_press_finds_its_part_and_a_hidden_strip_is_only_peeked_at() {
    let (mut p, mut v, mut m, folder, kick) = fx();
    assert_eq!(
        m.slot_at(115, 100).map(|(id, s, _)| (id, s)),
        Some((kick, MixerSlot::Input))
    );
    assert_eq!(m.slot_at(190, 100).map(|s| s.1), Some(MixerSlot::Solo));
    assert_eq!(m.slot_at(20, 300).map(|s| s.1), Some(MixerSlot::Fader));
    assert_eq!(m.slot_at(80, 300).map(|s| s.1), Some(MixerSlot::Meter));
    assert_eq!(m.slot_at(20, 40).map(|s| s.1), Some(MixerSlot::Name));
    let scene = m.scene(&v, &MeteringState::default(), MeterConfig::default(), None);
    assert_eq!(
        scene.strips[1].band,
        Some((scene.strips[0].colour, Some("Drums".into())))
    );
    p.set_track_hidden(folder, TrackView::Mixer, true);
    m.refresh(&p, &v);
    assert_eq!(m.placed()[0].0.id, kick);
    v.set_showing_hidden(View::Mixer, true);
    m.refresh(&p, &v);
    assert_eq!(m.placed()[0].0.id, folder, "peeked at");
}

#[test]
fn the_width_grip_straddles_a_strips_edge_and_the_read_outs_split_in_two() {
    let (mut p, v, mut m, folder, kick) = fx();
    // The folder's right edge is x 104: 4 px either side is its grip, not the kick's.
    assert_eq!(
        m.slot_at(107, 300).map(|s| (s.0, s.1)),
        Some((folder, MixerSlot::WidthGrip))
    );
    assert_eq!(m.slot_at(101, 300).map(|s| s.1), Some(MixerSlot::WidthGrip));
    assert_eq!(m.slot_at(109, 300).map(|s| s.1), Some(MixerSlot::Fader));
    assert_eq!(
        m.slot_at(20, 470).map(|s| s.1),
        Some(MixerSlot::GainReadout)
    );
    assert_eq!(m.slot_at(20, 485).map(|s| s.1), Some(MixerSlot::PanReadout));
    assert_eq!(Mixer::dragged_width(92, 400), 260, "clamped");
    p.set_track_mixer_width(folder, 120);
    m.refresh(&p, &v);
    assert_eq!(m.placed()[1].1.strip.x, 120, "the next strip follows");
    assert_eq!(m.placed()[1].0.id, kick);
}

#[test]
fn the_mixer_menus_hide_a_strip_peek_at_it_and_set_the_meter_and_the_pan_law() {
    use zonus_app_core::mixer_menu::{self as mm, MixerMenuOutcome as O};
    use zonus_app_core::ui_settings::UiSettings;
    let (mut p, mut v, mut m, folder, kick) = fx();
    let mut st = UiSettings::default();
    assert_eq!(
        mm::perform(&mut p, &mut v, &mut st, Some(folder), mm::HIDE),
        O::Project
    );
    assert!(p.is_track_hidden_in(folder, TrackView::Mixer));
    let rows = mm::mixer_menu(&p, &v, &st);
    let label = |rows: &[zonus_app_core::menu_rows::MenuRow]| {
        rows.iter().find_map(|r| match r {
            zonus_app_core::menu_rows::MenuRow::Item { id, label, .. }
                if *id == mm::SHOW_HIDDEN =>
            {
                Some(label.clone())
            }
            _ => None,
        })
    };
    assert_eq!(label(&rows).as_deref(), Some("Show 1 hidden track"));
    assert_eq!(
        mm::perform(&mut p, &mut v, &mut st, None, mm::SHOW_HIDDEN),
        O::View
    );
    assert!(v.is_showing_hidden(View::Mixer));
    // Peeked at, the hidden strip is there, and veiled; the others are not.
    m.refresh(&p, &v);
    let hidden: Vec<(Uuid, bool)> = m.strips.iter().map(|s| (s.id, s.hidden)).collect();
    assert_eq!(hidden, [(folder, true), (kick, false)]);
    assert_eq!(
        mm::perform(&mut p, &mut v, &mut st, None, mm::METER_SCALE + 2),
        O::Settings
    );
    assert_eq!(st.mixer_meter_scale, 2);
    assert_eq!(
        mm::perform(&mut p, &mut v, &mut st, None, mm::SHOW_PAN),
        O::Settings
    );
    assert!(!st.mixer_show_pan);
    assert_eq!(
        mm::perform(&mut p, &mut v, &mut st, None, mm::PAN_LAW + 1),
        O::Project
    );
    assert_eq!(p.pan_law(), 1);
}

#[test]
fn the_masters_loudness_reads_momentary_over_integrated() {
    assert_eq!(
        Mixer::loudness_labels(-14.04, -23.0),
        ("M -14.0".to_string(), "I -23.0 LUFS".to_string())
    );
    // Below the measurement floor, and before anything was measured.
    assert_eq!(
        Mixer::loudness_labels(-80.0, f32::NEG_INFINITY),
        ("M -inf".to_string(), "I -inf LUFS".to_string())
    );
}

/// C++ `stripsMouseDrag`'s reorder and `commitReorder`: armed by a press on a name, started past
/// 4 px; the default layout moves the track, a named one only its entry.
#[test]
fn a_strip_dragged_by_its_name_moves_its_track_or_only_its_layout_entry() {
    use zonus_app_core::mixer_reorder::{StripReorder, commit, rename_order};
    use zonus_model::track_layouts::Scope;
    let mut p = Project::new();
    p.ensure_master_track();
    let a = p.add_track("A", Uuid::nil());
    let b = p.add_track("B", Uuid::nil());
    let c = p.add_track("C", Uuid::nil());
    let strips = [
        Rect::new(0, 20, 100, 400),
        Rect::new(100, 20, 100, 400),
        Rect::new(200, 20, 100, 400),
    ];
    let mut r = StripReorder::arm(0, 50);
    assert!(!r.drag_to(53, &strips), "3 px is a wobble");
    assert_eq!(r.to, None);
    assert!(r.drag_to(260, &strips));
    assert_eq!(r.to, Some(2), "past the last centre: the last");
    assert_eq!(
        r.marker(&strips),
        Some(Rect::new(299, 20, 3, 400)),
        "its right edge"
    );
    assert!(r.drag_to(120, &strips));
    assert_eq!(r.to, Some(1));

    let order = |p: &Project| -> Vec<Uuid> {
        p.tracks()
            .into_iter()
            .filter(|t| [a, b, c].contains(t))
            .collect()
    };
    assert!(commit(&mut p, a, c), "the default layout: the track moves");
    assert_eq!(order(&p), [b, c, a]);
    p.undo();
    assert_eq!(order(&p), [a, b, c], "one undo step");

    // A named layout: only its entry moves; the project's order stays.
    let l = p.capture_track_layout(Scope::Mixer, "Live");
    p.save_track_layout(&l);
    p.set_active_track_layout(Scope::Mixer, "Live");
    assert!(commit(&mut p, c, a));
    assert_eq!(order(&p), [a, b, c], "the project is untouched");
    let rows: Vec<Uuid> = p
        .mixer_rows()
        .into_iter()
        .map(|e| e.track)
        .filter(|t| [a, b, c].contains(t))
        .collect();
    assert_eq!(rows, [c, a, b], "the layout's order");
    assert!(!commit(&mut p, a, a), "onto itself: nothing");

    let master = p.master_track().unwrap();
    assert_eq!(
        rename_order(&p, &[a, master, b]),
        [a, b],
        "the master is not renamed"
    );
}

/// C++ `handleLayoutMenu`, `newLayoutTyped`, `insertSeparator`: a layout saved under a typed name
/// and shown, a separator in it before the selected strip as a 14 px column, a rename refused when
/// it takes another layout's name, Delete falling back to the default.
#[test]
fn layouts_are_saved_by_a_typed_name_and_hold_separators_as_narrow_columns() {
    use zonus_app_core::mixer_layouts::{self as ml, LayoutChoice, LayoutTyping, SEPARATOR_W};
    use zonus_model::track_layouts::Scope;
    let (mut p, v, mut m, folder, kick) = fx();
    assert_eq!(ml::label(&p), ("Default layout".to_string(), false));

    // "Add separator" in the default layout: a layout's name first.
    let ask = ml::perform(&mut p, ml::ADD_SEPARATOR, Some(kick));
    assert_eq!(
        ask,
        LayoutChoice::Type(
            LayoutTyping::New {
                then_separator: true
            },
            "Mix".into()
        )
    );
    let LayoutChoice::Type(what, _) = ask else {
        unreachable!()
    };
    assert!(
        !ml::typed(&mut p, &what, "   ", Some(kick)),
        "an empty name is refused"
    );
    assert!(ml::typed(&mut p, &what, " Live ", Some(kick)));
    assert_eq!(ml::label(&p), ("Live".to_string(), true), "made and shown");
    m.refresh(&p, &v);
    assert_eq!(m.separators.len(), 1);
    assert_eq!(m.separators[0].before, 1, "before Kick, the selected strip");
    let placed = m.placed();
    let x = |id| placed.iter().find(|(s, _)| s.id == id).unwrap().1.strip.x;
    assert_eq!(
        x(kick) - x(folder),
        104 + SEPARATOR_W,
        "the column between them"
    );
    let cols = m.placed_separators();
    assert_eq!(cols[0].0.x, 104, "after Drums");
    assert_eq!(cols[0].0.w, SEPARATOR_W);

    // The menu: the saved layout ticked; a new one cannot take its name.
    let menu = ml::layout_menu(&p);
    let zonus_app_core::menu_rows::MenuRow::Submenu { title, .. } = &menu else {
        panic!()
    };
    assert_eq!(title, "Layout  -  Live");
    let new = ml::perform(&mut p, ml::SAVE_NEW, None);
    let LayoutChoice::Type(what, offered) = new else {
        panic!("{new:?}")
    };
    assert_eq!(offered, "Mix", "the first free name");
    assert!(
        !ml::typed(&mut p, &what, "Live", None),
        "another layout's name"
    );
    assert!(ml::typed(&mut p, &what, "Mix", None));
    assert_eq!(p.track_layouts_of(Scope::Mixer).len(), 2);

    // Rename and Delete act on the active one; Default switches back.
    let LayoutChoice::Type(what, text) = ml::perform(&mut p, ml::RENAME, None) else {
        panic!()
    };
    assert_eq!(text, "Mix");
    assert!(!ml::typed(&mut p, &what, "Live", None), "taken");
    assert!(ml::typed(&mut p, &what, "Stage", None));
    assert_eq!(ml::label(&p).0, "Stage");
    assert_eq!(ml::perform(&mut p, ml::DELETE, None), LayoutChoice::Done);
    assert!(!ml::label(&p).1, "back to the default");
    assert_eq!(ml::perform(&mut p, ml::SAVED, None), LayoutChoice::Done);
    assert_eq!(ml::label(&p).0, "Live");
    assert_eq!(ml::perform(&mut p, ml::DEFAULT, None), LayoutChoice::Done);
    m.refresh(&p, &v);
    assert!(m.separators.is_empty(), "the default layout has none");
}

/// Within 32 px of an end, by at most 14 px.
#[test]
fn a_drag_near_either_end_of_the_strips_scrolls_them() {
    let (mut p, v, mut m, ..) = fx();
    for i in 0..12 {
        p.add_track(&format!("T{i}"), Uuid::nil());
    }
    m.refresh(&p, &v);
    m.set_size(800, 500);
    assert_eq!(m.scroll_x, 0);
    assert!(!m.edge_scroll(300), "the middle: nothing");
    assert!(!m.edge_scroll(5), "already at the left end");
    let right = m.strips_width() - 1;
    assert!(m.edge_scroll(right));
    assert_eq!(m.scroll_x, 14, "at most 14 px a move");
    assert!(m.edge_scroll(m.strips_width() - 30));
    assert_eq!(m.scroll_x, 14 + 2, "as far inside the border as it is");
    assert!(m.edge_scroll(0));
    assert_eq!(m.scroll_x, 2);
}

/// C++ `stripsTooltipAt`: S/R's halves, an empty send position, a send with how to edit it, Ø.
#[test]
fn the_strips_tooltips_say_what_the_pads_and_send_positions_do() {
    use zonus_app_core::mixer_tips::{pad_tooltip, tips};
    let (mut p, v, mut m, folder, kick) = fx();
    zonus_model::sendroute::add_if_allowed(&mut p, kick, folder, false);
    p.set_send_mute(kick, 0, true);
    m.refresh(&p, &v);
    let t = tips(&m, &p);
    let at = |r: Rect| {
        t.iter()
            .find(|(tr, _)| tr.contains(r.x + r.w / 2, r.y + r.h / 2))
            .map(|(_, s)| s.clone())
    };
    let placed = m.placed();
    let r = placed.iter().find(|(s, _)| s.id == kick).unwrap().1.clone();
    drop(placed);
    assert_eq!(at(r.sends_pad).as_deref(), Some(pad_tooltip(false)));
    assert_eq!(at(r.receives_pad).as_deref(), Some(pad_tooltip(true)));
    assert_eq!(at(r.phase).as_deref(), Some("Phase invert (polarity)"));
    let first = at(r.sends[0]).expect("the send's");
    assert!(first.starts_with("Drums  0.0 dB, post, muted\n"), "{first}");
    let empty = at(r.sends[1]).expect("an empty position's");
    assert!(empty.starts_with("Empty send slot"), "{empty}");
    assert_eq!(at(r.fx), None, "nothing missing: no word on the FX pad");
    m.missing = vec![(kick, "Valhalla".into())];
    let t = tips(&m, &p);
    let fx = t.iter().find(|(tr, _)| *tr == r.fx).map(|(_, s)| s.clone());
    assert_eq!(
        fx.as_deref(),
        Some("0 inserts  -  1 device is not installed: Valhalla"),
        "C++ `missingmark::padTooltip`"
    );
}

/// C++ `fxPadState`'s `missing`: a strip whose chain holds a device this machine could not make
/// draws its FX pad with a dot; the others do not.
#[test]
fn a_strip_with_a_device_not_installed_marks_its_fx_pad() {
    use zonus_app_core::meter_style::MeterConfig;
    use zonus_app_core::metering_state::MeteringState;
    let (_, v, mut m, folder, kick) = fx();
    m.missing = vec![(kick, "Valhalla".into())];
    let scene = m.scene(&v, &MeteringState::default(), MeterConfig::default(), None);
    let missing = |id| scene.strips.iter().find(|s| s.id == id).unwrap().fx.missing;
    assert!(missing(kick));
    assert!(!missing(folder));
}

/// C++ `Track::isFrozen`: frozen is the flag AND a render to play. A strip whose freeze file is
/// gone is not drawn frozen, as the header's pad is not.
#[test]
fn a_strip_is_frozen_only_while_its_render_is_there() {
    let (mut p, v, mut m, _, kick) = fx();
    p.set_track_frozen(kick, true);
    let frozen = |m: &Mixer| m.strips.iter().find(|s| s.id == kick).unwrap().frozen;
    m.refresh(&p, &v);
    assert!(
        !frozen(&m),
        "the flag alone: its render is gone, it plays live"
    );
    p.note_frozen_audio(kick, true);
    m.refresh(&p, &v);
    assert!(frozen(&m), "the flag and its render");
}
