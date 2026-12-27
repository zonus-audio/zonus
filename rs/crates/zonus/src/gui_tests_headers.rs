//! The header column driven as the app is: its grips and its menus; and the other strips' menus.

use super::*;

#[test]
fn a_tracks_bottom_edge_in_the_header_column_resizes_it() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "resize") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let lane = f.app.arrangement.lanes()[0];
    let edge = zonus_ui::Point::new(o.x + 60.0, o.y + (lane.top + lane.base) as f32 - 2.0);
    f.h.press(zonus_ui::PointerButton::Primary, edge);
    f.deliver();
    let to = zonus_ui::Point::new(edge.x, edge.y + 30.0);
    f.h.move_to(to);
    f.deliver();
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    assert_eq!(
        f.app.arrangement.lanes()[0].base,
        lane.base + 30,
        "30 px taller"
    );
    let edge = zonus_ui::Point::new(edge.x, edge.y + 30.0);
    f.h.double_click(edge);
    f.deliver();
    assert_eq!(
        f.app.arrangement.lanes()[0].base,
        zonus_app_core::track_layout::DEFAULT_TRACK_HEIGHT,
        "a double click puts the default back"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_right_click_on_a_header_opens_the_tracks_menu_and_volume_adds_its_envelope() {
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "trackmenu") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let lane = f.app.arrangement.lanes()[0];
    let track = f.app.arrangement.rows.tracks[lane.index].id;
    f.h.right_click(zonus_ui::Point::new(
        o.x + 40.0,
        o.y + lane.top as f32 + 28.0,
    ));
    f.deliver();
    assert!(
        f.app.header_menu_target.is_some(),
        "the track's menu is open"
    );
    assert!(
        f.app.view.is_track_selected(track),
        "and the click selected the track"
    );
    f.with(|a, h| a.header_menu(h.ui(), zonus_app_core::header_menu::ENVELOPE));
    let after = f.app.arrangement.lanes()[0];
    assert_eq!(
        after.height,
        lane.height + zonus_app_core::track_layout::AUTO_LANE_HEIGHT_DEFAULT,
        "a volume band under the track"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_right_click_in_an_envelope_band_opens_its_menus_and_a_points_value_is_typed() {
    let Some((dir, copy)) = corpus_copy("automation.zproj", "envmenu") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    let (scene, _) = f
        .app
        .arrangement
        .envelopes(&f.app.session.project, &f.app.view);
    let env = scene
        .envelopes
        .iter()
        .find(|e| !e.overlay && !e.nodes.is_empty())
        .cloned()
        .expect("an envelope band with points");
    // Far right of the band's middle, away from any point: the lane's own menu.
    let at = zonus_ui::Point::new(o.x + o.w - 4.0, o.y + env.y + 2.0);
    f.h.right_click(at);
    f.deliver();
    let menu = f.app.envelope_menu;
    assert!(
        matches!(menu, Some((lane, _)) if lane == env.lane),
        "the band's menu is open: {menu:?}"
    );
    f.with(|a, h| a.lane_menu(h.ui(), zonus_app_core::envelope_menu::SELECT_ALL));
    let n = f.app.session.project.automation_points(env.lane).len();
    assert_eq!(
        f.app.view.selected_automation_points().len(),
        n,
        "all {n} points selected"
    );
    assert!(f.app.envelope_menu.is_none(), "the menu is done");
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();

    // On a point: its menu, and Set Value types a number beside it -- another point's value, so
    // it is in range whatever the target is.
    let pts = f.app.session.project.automation_points(env.lane);
    let (index, node) = env
        .nodes
        .iter()
        .enumerate()
        .find(|(_, n)| n.x > 20.0 && n.x < o.w - 80.0)
        .expect("a point well on screen");
    let other = pts
        .iter()
        .map(|p| p.value)
        .find(|v| (v - pts[index].value).abs() > 1.0e-3)
        .unwrap_or(pts[index].value);
    // Alone: a point in a selection of several answers with the segment's or the lane's menu.
    f.app.view.clear_automation_point_selection();
    f.h.right_click(zonus_ui::Point::new(o.x + node.x, o.y + env.y + node.y));
    f.deliver();
    assert_eq!(
        f.app.envelope_menu,
        Some((
            env.lane,
            zonus_app_core::envelope_menu::EnvelopeMenuKind::Point(index)
        ))
    );
    // The popup closed as a person's choice would close it, then the choice.
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    f.with(|a, h| a.lane_menu(h.ui(), zonus_app_core::envelope_menu::SET_VALUE));
    f.deliver();
    assert!(f.app.naming.is_some(), "the value's field is open");
    f.h.type_text(&zonus_model::typed_value::shown(other, 3));
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    let now = f.app.session.project.automation_points(env.lane)[index].value;
    assert!(
        (now - other).abs() < 1.0e-3,
        "typed {other}, the point holds {now}"
    );
    f.command(commands::UNDO);
    assert_eq!(
        f.app.session.project.automation_points(env.lane)[index].value,
        pts[index].value,
        "one undo"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn custom_colour_from_an_envelope_bands_menu_opens_the_chooser_and_lands_on_its_lane() {
    let Some((dir, copy)) = corpus_copy("automation.zproj", "envcolour") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let lanes_id = f.app.views[0].1.arrangement.as_ref().unwrap().lanes;
    let o = f.h.ui.rect(lanes_id).unwrap();
    let (scene, _) = f
        .app
        .arrangement
        .envelopes(&f.app.session.project, &f.app.view);
    let env = scene
        .envelopes
        .iter()
        .find(|e| !e.overlay && !e.nodes.is_empty())
        .cloned()
        .expect("an envelope band with points");
    // Away from any point: the lane's own menu, as the other test opens it.
    let at = zonus_ui::Point::new(o.x + o.w - 4.0, o.y + env.y + 2.0);
    f.h.right_click(at);
    f.deliver();
    assert!(
        matches!(f.app.envelope_menu, Some((lane, _)) if lane == env.lane),
        "the band's menu is open: {:?}",
        f.app.envelope_menu
    );
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    let before = f.app.session.project.automation_colour(env.lane);
    let depth = f.app.session.project.graph().history_mark().depth;
    f.with(|a, h| a.lane_menu(h.ui(), zonus_app_core::header_menu::LANE_COLOUR_CUSTOM));
    assert!(
        f.app.colour_pick.is_some(),
        "the chooser is open (the lane's stored colour is {before:#x})"
    );
    let pick = |f: &mut Fixture, argb: u32, done: bool| {
        let c = zonus_app_ui::colours::from_argb(argb);
        let a = if done {
            zonus_ui::ColourAction::Committed(c)
        } else {
            zonus_ui::ColourAction::Changed(c)
        };
        f.with(|app, h| app.colour_event(h.ui(), a));
    };
    pick(&mut f, 0xff11_2233, false);
    pick(&mut f, 0xff44_5566, true);
    let p = &f.app.session.project;
    assert_eq!(
        (
            p.automation_colour(env.lane),
            p.graph().history_mark().depth
        ),
        (0xff44_5566, depth + 1),
        "the lane holds the chosen colour as one undo step (depth was {depth})"
    );
    f.app.session.project.undo();
    assert_eq!(
        f.app.session.project.automation_colour(env.lane),
        before,
        "undone"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_marker_lanes_menu_adds_a_marker_and_loops_a_region_and_the_tempo_lanes_selects() {
    let mut f = Fixture::new();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let Some(markers_id) = f.app.views[0].1.arrangement.as_ref().unwrap().markers else {
        return; // the marker lane is hidden in these settings
    };
    let r = f.h.ui.rect(markers_id).unwrap();
    f.h.right_click(zonus_ui::Point::new(r.x + 100.0, r.y + r.h / 2.0));
    f.deliver();
    assert!(
        matches!(f.app.timeline_menu, Some(Some((None, _)))),
        "the lane's menu: {:?}",
        f.app.timeline_menu
    );
    f.with(|a, h| a.timeline_menu(h.ui(), zonus_app_core::timeline_menus::MARKER_ADD));
    // The popup stays up until the toolkit closes it; Esc does, as a person would.
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    assert_eq!(f.app.session.project.markers().markers().len(), 1, "added");

    // A region from 2 s to 4 s, looped by its menu.
    let sr = f.app.session.project.sample_rate() as i64;
    f.app.session.project.add_marker(2 * sr, "Verse", 0, 2 * sr);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let mid = f
        .app
        .arrangement
        .x_of_sample(&f.app.session.project, &f.app.view, 3 * sr) as f32;
    f.h.right_click(zonus_ui::Point::new(r.x + mid, r.y + r.h / 2.0));
    f.deliver();
    assert!(
        matches!(f.app.timeline_menu, Some(Some((Some(_), _)))),
        "the region's menu: {:?}",
        f.app.timeline_menu
    );
    f.with(|a, h| a.timeline_menu(h.ui(), zonus_app_core::timeline_menus::MARKER_LOOP));
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    let t = f.app.audio.transport();
    assert_eq!(
        (t.loop_start(), t.loop_end(), t.is_loop_enabled()),
        (2 * sr, 4 * sr, true)
    );
    assert!(
        f.app.session.project.view_loop_region().2,
        "kept in the project"
    );

    let tempo = f.app.views[0].1.arrangement.as_ref().unwrap().tempo;
    let r = f.h.ui.rect(tempo).unwrap();
    f.h.right_click(zonus_ui::Point::new(r.x + 300.0, r.y + 4.0));
    f.deliver();
    assert_eq!(f.app.timeline_menu, Some(None), "the tempo lane's menu");
    f.with(|a, h| a.timeline_menu(h.ui(), zonus_app_core::timeline_menus::TEMPO_SELECT_ALL));
    assert_eq!(f.app.view.selected_tempo_points(), [0]);
}

#[test]
fn command_t_and_the_plus_add_tracks_right_click_s_is_solo_safe_and_below_is_the_track_list() {
    let mut f = Fixture::new();
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let n = f.app.session.project.tracks().len();
    assert!(f.key("cmd+t"), "⌘T is bound");
    f.deliver();
    assert_eq!(
        f.app.session.project.tracks().len(),
        n + 1,
        "⌘T added a track"
    );

    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let (bx, by, bw, bh) = f.app.arrangement.add_button_rect();
    f.h.click(zonus_ui::Point::new(
        o.x + bx + bw / 2.0,
        o.y + by + bh / 2.0,
    ));
    f.deliver();
    assert_eq!(
        f.app.session.project.tracks().len(),
        n + 2,
        "the + added another"
    );

    // Right-click on a track's S: solo-safe, no menu.
    let lane = *f.app.arrangement.lanes().last().unwrap();
    let id = f.app.arrangement.rows.tracks[lane.index].id;
    let solo = (0..zonus_app_core::header_width::DEFAULT)
        .flat_map(|x| (lane.top..lane.top + lane.base).map(move |y| (x, y)))
        .find(|&(x, y)| {
            f.app
                .arrangement
                .slot_at(x as f32, y as f32 - f.app.arrangement.scroll_y as f32)
                .is_some_and(|(sid, s, _)| {
                    sid == id && s == zonus_app_core::track_slots::Slot::Solo
                })
        })
        .expect("the S on screen");
    f.h.right_click(zonus_ui::Point::new(
        o.x + solo.0 as f32,
        o.y + solo.1 as f32 - f.app.arrangement.scroll_y as f32,
    ));
    f.deliver();
    let safe = f
        .app
        .session
        .project
        .track_box(id)
        .unwrap()
        .get(zonus_model::schema::key::SOLO_SAFE)
        .to_bool();
    assert!(safe, "solo-safe");
    assert!(f.app.header_menu_target.is_none(), "and no menu");

    // Below the last lane, past the + button (which the added tracks moved down): the track
    // list's menu.
    let (_, by, _, bh) = f.app.arrangement.add_button_rect();
    let below = by + bh + 4.0;
    assert!(below < o.h, "room under the button: {below} of {}", o.h);
    f.h.right_click(zonus_ui::Point::new(o.x + 20.0, o.y + below));
    f.deliver();
    assert!(
        matches!(
            f.app.header_menu_target,
            Some(header_menus::HeaderMenuTarget::TrackList)
        ),
        "the track list's menu: {:?}",
        f.app.header_menu_target
    );
}

/// The rect of `track`'s `slot` in the header column (`width` wide), found by asking the hit test.
pub(super) fn slot_rect(
    f: &Fixture,
    track: zonus_box::Uuid,
    slot: zonus_app_core::track_slots::Slot,
) -> zonus_app_core::track_slots::Rect {
    let w = f.app.arrangement.width as i32;
    let found = (0..w.max(200))
        .step_by(2)
        .flat_map(|x| (0..400).step_by(2).map(move |y| (x, y)))
        .find_map(|(x, y)| {
            f.app
                .arrangement
                .slot_at(x as f32, y as f32)
                .filter(|(id, s, _)| *id == track && *s == slot)
        });
    match found {
        Some((_, _, r)) => r,
        None => panic!("no {slot:?} on the track"),
    }
}

/// The first lane's track, made tall enough for the routing row.
pub(super) fn tall_first_track(f: &mut Fixture) -> zonus_box::Uuid {
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    let lane = f.app.arrangement.lanes()[0];
    let track = f.app.arrangement.rows.tracks[lane.index].id;
    f.app.session.project.set_track_height(track, 160);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    track
}

#[test]
fn a_press_on_the_out_pad_opens_its_menu_and_the_choice_cuts_the_master_feed() {
    use zonus_app_core::track_slots::Slot;
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "outpad") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let track = tall_first_track(&mut f);
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let r = slot_rect(&f, track, Slot::Output);
    let i = f.app.arrangement.rows.find(track).unwrap();
    assert!(
        f.app.arrangement.rows.tracks[i].state.routing.parent_bus,
        "it feeds the master"
    );
    f.h.click(zonus_ui::Point::new(
        o.x + (r.x + r.w / 2) as f32,
        o.y + (r.y + r.h / 2) as f32,
    ));
    f.deliver();
    assert!(
        matches!(
            f.app.header_menu_target,
            Some(super::header_menus::HeaderMenuTarget::Routing(t)) if t == track
        ),
        "the OUT menu is open: {:?}",
        f.app.header_menu_target
    );
    f.with(|a, h| a.header_menu(h.ui(), zonus_app_core::routing_menus::FEED_PARENT));
    assert!(!f.app.session.project.master_send(track), "the feed is cut");
    let i = f.app.arrangement.rows.find(track).unwrap();
    assert!(
        !f.app.arrangement.rows.tracks[i].state.routing.parent_bus,
        "and the pad's orange third goes dark"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_left_half_of_s_r_lists_the_sends_and_its_add_menu_makes_one() {
    use zonus_app_core::send_list::ListKind;
    use zonus_app_core::track_slots::Slot;
    use zonus_app_ui::send_list::SendListEvent;
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "srpad") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let bus = f
        .app
        .session
        .project
        .add_track("Bus", zonus_box::Uuid::nil());
    let track = tall_first_track(&mut f);
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let r = slot_rect(&f, track, Slot::SendsReceives);
    f.h.click(zonus_ui::Point::new(
        o.x + r.x as f32 + 3.0,
        o.y + (r.y + r.h / 2) as f32,
    ));
    f.deliver();
    let (popup, list) = f.app.send_list.clone().expect("the list is open");
    assert_eq!((list.track, list.kind), (track, ListKind::Sends));
    assert!(f.h.ui.rect(popup).is_some(), "as a popup");

    // The add button: its menu, and the choice of the bus.
    let at = |x: i32, y: i32| SendListEvent::Press {
        x: x as f32,
        y: y as f32,
        mods: zonus_app_core::keys::Mods::NONE,
        clicks: 1,
    };
    let add = list.add;
    f.with(|a, h| a.send_list_event(h.ui(), at(add.x + 4, add.y + 4)));
    let rows = list.add_menu(&f.app.session.project);
    let id = rows
        .iter()
        .find_map(|m| match m {
            zonus_app_core::menu_rows::MenuRow::Item { id, label, .. }
                if label == "Send to Bus" =>
            {
                Some(*id)
            }
            _ => None,
        })
        .expect("the bus is offered");
    f.with(|a, h| a.send_list_event(h.ui(), SendListEvent::Menu(id)));
    let sends = f.app.session.project.sends(track);
    assert_eq!(sends.len(), 1, "{sends:?}");
    assert_eq!(sends[0].target, bus);
    let (_, list) = f.app.send_list.clone().unwrap();
    assert_eq!(list.rows.len(), 1, "the list read again");
    let i = f.app.arrangement.rows.find(track).unwrap();
    assert!(
        f.app.arrangement.rows.tracks[i].state.routing.sends,
        "S lit"
    );

    // Its pan knob dragged and let go: one commit.
    let pan = list.rows[0].rects.pan;
    let (x, y) = (pan.x + pan.w / 2, pan.y + pan.h / 2);
    f.with(|a, h| a.send_list_event(h.ui(), at(x, y)));
    f.with(|a, h| a.send_list_event(h.ui(), SendListEvent::Drag { y: (y + 30) as f32 }));
    f.with(|a, h| a.send_list_event(h.ui(), SendListEvent::Release));
    let pan = f.app.session.project.sends(track)[0].pan;
    assert!((pan + 0.5).abs() < 1e-6, "30 px down is half left: {pan}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_cable_dragged_from_s_r_onto_another_header_makes_the_send() {
    use zonus_app_core::track_slots::Slot;
    let Some((dir, copy)) = corpus_copy("audio-plain.zproj", "cable") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    let bus = f
        .app
        .session
        .project
        .add_track("Bus", zonus_box::Uuid::nil());
    // Tall enough that the bus's header is on screen: a cable lands only on a header it is over.
    super::mixer::tall(&mut f);
    let track = tall_first_track(&mut f);
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let r = slot_rect(&f, track, Slot::SendsReceives);
    let lane = f
        .app
        .arrangement
        .lanes()
        .iter()
        .find(|l| f.app.arrangement.rows.tracks[l.index].id == bus)
        .copied()
        .expect("the bus has a lane");
    let from = zonus_ui::Point::new(o.x + r.x as f32 + 3.0, o.y + (r.y + r.h / 2) as f32);
    let to = zonus_ui::Point::new(o.x + 60.0, o.y + lane.top as f32 + 20.0);
    f.h.press(zonus_ui::PointerButton::Primary, from);
    f.deliver();
    f.h.move_to(to);
    f.deliver();
    let scene = f
        .app
        .arrangement
        .headers(&f.app.view)
        .cable
        .expect("in the air");
    let over = scene
        .targets
        .iter()
        .find(|t| t.hovered)
        .expect("a target under it");
    assert!(over.allowed, "the bus takes it");
    assert_eq!(
        scene.label.as_deref().map(|l| l.ends_with("Bus")),
        Some(true),
        "{:?}",
        scene.label
    );
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let sends = f.app.session.project.sends(track);
    assert_eq!(
        sends.iter().map(|s| s.target).collect::<Vec<_>>(),
        vec![bus]
    );
    assert!(f.app.arrangement.cable.is_none(), "taken down");
    assert!(
        f.app.send_list.is_none(),
        "a drag is not the click that opens the list"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_track_whose_fx_panel_is_up_has_its_fx_pad_read_open() {
    let mut f = Fixture::new();
    let a = f.app.session.project.add_track("A", zonus_box::Uuid::nil());
    let b = f.app.session.project.add_track("B", zonus_box::Uuid::nil());
    f.app.adopt_engine().unwrap();
    f.with(|app, h| app.refresh_arrangement(h.ui()));
    f.deliver();
    f.app.arrangement.fx_open = vec![b];
    let open: Vec<(zonus_box::Uuid, bool)> = f
        .app
        .arrangement
        .headers(&f.app.view)
        .rows
        .iter()
        .filter(|r| r.id == a || r.id == b)
        .map(|r| (r.id, r.fx.open))
        .collect();
    assert_eq!(open, vec![(a, false), (b, true)], "only B's panel is up");
}

#[test]
fn a_frozen_track_has_its_fx_pad_read_frozen() {
    let mut f = Fixture::new();
    let t = f.app.session.project.add_track("A", zonus_box::Uuid::nil());
    f.app.adopt_engine().unwrap();
    let pad = |f: &mut Fixture| {
        f.with(|app, h| app.refresh_arrangement(h.ui()));
        f.deliver();
        let rows = f.app.arrangement.headers(&f.app.view).rows;
        rows.iter().find(|r| r.id == t).expect("its header").fx
    };
    // The flag alone is not frozen: with no render to play, the track plays live (C++ `isFrozen`).
    f.app.session.project.set_track_frozen(t, true);
    assert!(!pad(&mut f).frozen, "{:?}", pad(&mut f));
    f.app.session.project.note_frozen_audio(t, true);
    let fx = pad(&mut f);
    assert!(
        fx.frozen && fx.lit,
        "frozen and lit with no effects: {fx:?}"
    );
}

#[test]
fn the_envelope_lane_height_commands_reach_the_lanes() {
    let mut f = Fixture::new();
    f.command(commands::ADD_TRACK);
    let track = f.app.view.selected_track().expect("the new track selected");
    let lane = (f.app.session.project).add_automation_lane(track, zonus_model::schema::key::GAIN);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    let default = zonus_app_core::track_layout::AUTO_LANE_HEIGHT_DEFAULT;
    let step = zonus_app_core::view_commands::LANE_STEP;
    f.command(commands::AUTOMATION_LANES_TALLER);
    let p = &f.app.session.project;
    assert_eq!(p.automation_lane_height(lane), default + step);
    f.command(commands::AUTOMATION_LANES_SHORTER);
    f.command(commands::AUTOMATION_LANES_SHORTER);
    let p = &f.app.session.project;
    assert_eq!(p.automation_lane_height(lane), default - step);
}

#[test]
fn the_header_cursor_says_what_a_press_would_do() {
    use zonus_app_core::header_cursor::HeaderCursor as C;
    let mut f = Fixture::new();
    f.command(commands::ADD_TRACK);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    let track = f.app.view.selected_track().expect("the new track selected");
    let a = &f.app.arrangement;
    let lane = *a
        .lanes()
        .iter()
        .find(|l| a.rows.tracks[l.index].id == track)
        .unwrap();
    let top = (f64::from(lane.top) - a.scroll_y) as f32;
    // Every cursor along the header's rows.
    let mut seen = Vec::new();
    for y in (0..lane.base - 2).map(|d| top + d as f32) {
        for x in (0..400).map(|x| x as f32) {
            let c = a.header_cursor(&f.app.view, x, y);
            if !seen.contains(&c) {
                seen.push(c);
            }
        }
    }
    for want in [C::Text, C::Hand, C::Grab, C::Normal] {
        assert!(seen.contains(&want), "{want:?} in {seen:?}");
    }
    let (nx, ny, nw, nh) = a.track_name_rect(track).unwrap();
    let on_name = (nx + nw / 2.0, ny + nh / 2.0);
    assert_eq!(a.header_cursor(&f.app.view, on_name.0, on_name.1), C::Text);
    let bottom = top + lane.base as f32 - 1.0;
    assert_eq!(a.header_cursor(&f.app.view, 40.0, bottom), C::Resize);
    // Not selected: a click on the name selects, so the pointer is the plain one.
    f.app.view.select_track(None);
    let a = &f.app.arrangement;
    assert_eq!(
        a.header_cursor(&f.app.view, on_name.0, on_name.1),
        C::Normal
    );
}

#[test]
fn shift_escape_panics_the_engine_and_stops_the_transport() {
    let mut f = Fixture::new();
    f.command(commands::TRANSPORT_PLAY_STOP);
    assert!(f.app.audio.transport().is_playing(), "playing");
    assert!(f.key("Shift+Escape"), "⇧Esc is Panic's key");
    assert!(
        !f.app.audio.transport().is_playing(),
        "the panic stopped it"
    );
}

#[test]
fn a_track_losing_channels_marks_them_at_the_end_of_its_name() {
    let mut f = Fixture::new();
    f.command(commands::ADD_TRACK);
    let track = f.app.view.selected_track().expect("the new track selected");
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let row = |f: &Fixture| {
        let scene = f.app.arrangement.headers(&f.app.view);
        scene.rows.into_iter().find(|r| r.id == track).unwrap()
    };
    assert_eq!(
        row(&f).lost,
        None,
        "a stereo track into a stereo master loses nothing"
    );
    // Six channels into the stereo master: 3-6 reach nothing.
    f.app.session.project.set_track_channels(track, 6);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let (n, why) = row(&f).lost.expect("a marker");
    assert_eq!(n, 4, "{why}");
    assert!(why.contains("reach nothing"), "{why}");
}

#[test]
fn the_headers_s_r_pad_says_what_each_half_does() {
    use zonus_app_core::track_slots::Slot;
    let mut f = Fixture::new();
    f.command(commands::ADD_TRACK);
    let track = tall_first_track(&mut f);
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let r = slot_rect(&f, track, Slot::SendsReceives);
    // From one half straight to the other: the tooltip follows the text at the pointer.
    let tip = |f: &mut Fixture, x: f32| {
        f.h.move_to(zonus_ui::Point::new(x, o.y + (r.y + r.h / 2) as f32));
        f.h.advance(std::time::Duration::from_secs(2));
        f.h.frame();
        let id = f.h.ui.tooltip(f.app.views[0].0)?;
        f.h.ui
            .with_widget::<zonus_ui::Tooltip, _>(id, |w, _| w.text().to_string())
    };
    let sends = tip(&mut f, o.x + r.x as f32 + 3.0).expect("a tooltip over Sends");
    assert!(sends.starts_with("Sends"), "{sends}");
    let receives = tip(&mut f, o.x + (r.x + r.w) as f32 - 3.0).expect("and over Receives");
    assert!(receives.starts_with("Receives"), "{receives}");
}

#[test]
fn a_track_template_dropped_between_headers_lands_in_that_gap() {
    use zonus_app_core::preset_catalog::{PresetEntry, PresetKind};
    use zonus_app_core::preset_drag::PresetDrag;
    let dir = std::env::temp_dir().join(format!("zonus-header-template-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut f = Fixture::new();
    f.command(commands::ADD_TRACK);
    f.command(commands::ADD_TRACK);
    // A template of one track named "Solo".
    let file = dir.join("Solo.tracktemplate");
    {
        let p = &mut f.app.session.project;
        let t = p.add_track("Solo", zonus_box::Uuid::nil());
        let tpl = p.track_template_to_value(&[t], "Solo", &[]);
        zonus_model::track_template::write_file(&file, &tpl).unwrap();
        p.undo();
    }
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let names = |f: &Fixture| {
        let p = &f.app.session.project;
        let ordinary = |t: &&zonus_box::Uuid| !p.caps(**t).is_some_and(|c| c.is_master());
        p.tracks()
            .iter()
            .filter(ordinary)
            .map(|t| p.track_name(*t))
            .collect::<Vec<_>>()
    };
    let before = names(&f);
    let entry = PresetEntry {
        kind: PresetKind::Track,
        name: "Solo".into(),
        user: true,
        file: Some(file),
        ..PresetEntry::default()
    };
    // Over the top edge of the second track's header: the gap above it.
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let second = f.app.arrangement.lanes()[1];
    let y = o.y + (second.top as f64 - f.app.arrangement.scroll_y) as f32 + 3.0;
    let at = zonus_ui::Point::new(o.x + 20.0, y);
    f.h.move_to(at);
    f.h.ui
        .with_widget::<zonus_app_ui::arrangement::Headers, _>(headers, |_, ctx| {
            ctx.start_drag(zonus_ui::DragData::new(PresetDrag::new(&entry)), None)
        });
    let over = zonus_ui::Point::new(at.x + 2.0, at.y);
    f.h.move_to(over);
    f.deliver();
    assert_eq!(
        f.app.arrangement.drop.map(|(slot, _)| slot),
        Some(1),
        "the line above the second"
    );
    f.h.release(zonus_ui::PointerButton::Primary, over);
    f.deliver();
    assert_eq!(f.app.arrangement.drop, None);
    let after = names(&f);
    assert_eq!(after.len(), before.len() + 1, "{before:?} -> {after:?}");
    assert_eq!(after[1], "Solo", "between the two: {after:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// C++ `showTrackMenu`'s Channels > Other...: a prompt where the menu was, and the typed width the
/// track's, one undo step.
#[test]
fn a_tracks_channels_other_asks_for_a_width_and_sets_it() {
    let mut f = Fixture::new();
    let track = (f.app.session.project).add_track("Wide", zonus_box::Uuid::nil());
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let lane = (f.app.arrangement.lanes().iter())
        .find(|l| f.app.arrangement.rows.tracks[l.index].id == track)
        .expect("its lane");
    f.h.right_click(zonus_ui::Point::new(
        o.x + 40.0,
        o.y + lane.top as f32 + 28.0,
    ));
    f.deliver();
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    f.with(|a, h| a.header_menu(h.ui(), zonus_app_core::header_menu::WIDTH_OTHER));
    f.h.frame();
    f.h.type_text("6");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    assert_eq!(
        f.app.session.project.track_channels(track),
        6,
        "the typed width"
    );
    f.command(commands::UNDO);
    assert_eq!(
        f.app.session.project.track_channels(track),
        2,
        "one undo step"
    );
}

/// C++ `showTrackMenu`'s Output...: the OUT cell's menu from the track's menu, where it was opened,
/// and its choice carried out on the track -- reachable on a lane too short to show the cell.
#[test]
fn a_tracks_output_item_opens_the_out_menu_and_its_choice_lands() {
    let mut f = Fixture::new();
    let track = (f.app.session.project).add_track("Short", zonus_box::Uuid::nil());
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let lane = (f.app.arrangement.lanes().iter())
        .find(|l| f.app.arrangement.rows.tracks[l.index].id == track)
        .expect("its lane");
    f.h.right_click(zonus_ui::Point::new(
        o.x + 40.0,
        o.y + lane.top as f32 + 20.0,
    ));
    f.deliver();
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    f.with(|a, h| a.header_menu(h.ui(), zonus_app_core::header_menu::OUTPUT_MENU));
    assert!(
        matches!(
            f.app.header_menu_target,
            Some(header_menus::HeaderMenuTarget::Routing(t)) if t == track
        ),
        "the OUT menu is open: {:?}",
        f.app.header_menu_target
    );
    assert!(f.app.session.project.master_send(track));
    f.with(|a, h| a.header_menu(h.ui(), zonus_app_core::routing_menus::FEED_PARENT));
    assert!(!f.app.session.project.master_send(track), "the feed is cut");
}

/// C++ `AutomationLane::getMouseCursor`: with the ⇧ point tool over an envelope's band, + off a
/// point and - on one, shown with the mouse still as ⇧ goes down.
#[test]
fn shift_over_an_envelope_band_shows_the_point_tools_cursor() {
    use zonus_app_core::lane_cursor::LaneCursor as C;
    let mut f = Fixture::new();
    let track = (f.app.session.project).add_track("Env", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(track));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let headers = f.app.views[0].1.arrangement.as_ref().unwrap().headers;
    let o = f.h.ui.rect(headers).unwrap();
    let lane = (f.app.arrangement.lanes().iter())
        .find(|l| f.app.arrangement.rows.tracks[l.index].id == track)
        .copied()
        .expect("its lane");
    f.h.right_click(zonus_ui::Point::new(
        o.x + 40.0,
        o.y + lane.top as f32 + 20.0,
    ));
    f.deliver();
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    f.with(|a, h| a.header_menu(h.ui(), zonus_app_core::header_menu::ENVELOPE));
    f.deliver();
    let after = (f.app.arrangement.lanes().iter())
        .find(|l| f.app.arrangement.rows.tracks[l.index].id == track)
        .copied()
        .unwrap();
    // The band under the track's own row; a point in its middle.
    let y = after.top as f32 + lane.height as f32 + 10.0;
    let band = f
        .app
        .arrangement
        .envelope_band_at(&f.app.view, y)
        .expect("its volume band");
    let env = band.lane;
    let sr = f.app.session.project.sample_rate() as i64;
    f.app
        .session
        .project
        .add_automation_point(env, 2 * sr, 0.5, 0, 0.0);
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    let at_point = |f: &Fixture| {
        let scene = f
            .app
            .arrangement
            .envelopes(&f.app.session.project, &f.app.view)
            .0;
        (scene.envelopes.iter())
            .find_map(|e| e.nodes.first().map(|n| (n.x, e.y + n.y)))
            .expect("the point drawn")
    };
    let (px, py) = at_point(&f);
    let a = &f.app.arrangement;
    let p = &f.app.session.project;
    let cur = |x: f32, y: f32| a.lane_cursor(p, &f.app.view, x, y, true, false);
    assert_eq!(cur(px, py), C::RemovePoint, "⇧ on the point removes it");
    assert_eq!(cur(px + 60.0, y), C::AddPoint, "⇧ off it adds one");
    assert_ne!(
        a.lane_cursor(p, &f.app.view, px + 60.0, y, false, false),
        C::AddPoint,
        "not without ⇧"
    );
}
