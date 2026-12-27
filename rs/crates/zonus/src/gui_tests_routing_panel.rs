//! The Routing panel driven as the app is (lane J): it shows the selected track's routing, its feed
//! checkbox switches the master send, a send's knob in its list drags and commits once, and the
//! hardware list's add button opens its output menu.

use super::*;

use super::mixer::{snapshot_if_asked, tall};

#[test]
fn the_routing_panel_shows_the_selected_track_and_edits_its_feed_and_sends() {
    let Some((dir, copy)) = corpus_copy("routing.zproj", "routing-panel") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    tall(&mut f);
    let kid = {
        let p = &f.app.session.project;
        p.tracks()
            .into_iter()
            .find(|t| p.track_name(*t) == "Kid 1")
            .unwrap()
    };
    f.app.view.select_track(Some(kid));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    // The lists report the width they were laid out at; the next pass lays their rows out for it.
    f.deliver();
    f.deliver();
    let panel = &f.app.routing_views.panel;
    assert!(
        panel.lists[0].rows[0].rects.row.w < zonus_app_core::send_list::WIDTH,
        "the rows fill the panel, not the popup's width: {:?}",
        panel.lists[0].rows[0].rects.row
    );
    assert_eq!(panel.title, "Routing  -  Kid 1");
    assert_eq!(panel.lists[0].rows.len(), 1, "its send to the Reverb bus");
    snapshot_if_asked(&mut f, "-routing");

    // The feed's checkbox: off, as one step.
    let feed = f.app.views[0].1.routing.as_ref().unwrap().feed();
    let r = f.h.ui.rect(feed).expect("shown");
    f.h.click(zonus_ui::Point::new(r.x + 8.0, r.y + r.h / 2.0));
    f.deliver();
    assert!(!f.app.session.project.master_send(kid), "the feed is off");
    f.command(commands::UNDO);
    assert!(
        f.app.session.project.master_send(kid),
        "one undo step brings it back"
    );
    // And off and on again by the checkbox.
    f.h.click(zonus_ui::Point::new(r.x + 8.0, r.y + r.h / 2.0));
    f.deliver();
    f.h.click(zonus_ui::Point::new(r.x + 8.0, r.y + r.h / 2.0));
    f.deliver();
    assert!(
        f.app.session.project.master_send(kid),
        "the feed is on again"
    );

    // The send's level knob in the panel's list, dragged down: written once on the release.
    let list = f.app.views[0].1.routing.as_ref().unwrap().list(0).unwrap();
    let o = f.h.ui.rect(list).expect("shown");
    let k = f.app.routing_views.panel.lists[0].rows[0].rects.level;
    // The list pads its rows by 4 px.
    let at = zonus_ui::Point::new(
        o.x + 4.0 + (k.x + k.w / 2) as f32,
        o.y + 4.0 + (k.y + k.h / 2) as f32,
    );
    let to = zonus_ui::Point::new(at.x, at.y + 30.0);
    let before = f.app.session.project.sends(kid)[0].gain;
    f.h.press(zonus_ui::PointerButton::Primary, at);
    f.deliver();
    f.h.move_to(to);
    f.deliver();
    assert_eq!(
        f.app.session.project.sends(kid)[0].gain,
        before,
        "held, not written"
    );
    f.h.release(zonus_ui::PointerButton::Primary, to);
    f.deliver();
    let after = f.app.session.project.sends(kid)[0].gain;
    println!("send {before} -> {after}");
    assert!(after < before, "turned down");
    f.command(commands::UNDO);
    assert_eq!(
        f.app.session.project.sends(kid)[0].gain,
        before,
        "one undo step"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn outs_range_is_typed_into_a_prompt_and_a_refused_one_is_asked_again() {
    let mut f = Fixture::new();
    let six = {
        let p = &mut f.app.session.project;
        p.ensure_master_track();
        let t = p.add_track("Six", zonus_box::Uuid::nil());
        p.set_track_channels(t, 6);
        t
    };
    f.with(|a, h| a.after_send_edit(h.ui()));
    f.deliver();
    let rows = zonus_app_core::routing_menus::output_menu(&f.app.session.project, six, &[], &[]);
    let range = fn_range(&rows).expect("Range… in OUT's Channels");
    f.with(|a, h| a.routing_choice(h.ui(), six, range));
    f.deliver();
    let first = f.app.routing_views.prompt.as_ref().map(|p| p.0);
    assert!(first.is_some(), "the prompt is up");
    f.h.type_text("9");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    let again = f.app.routing_views.prompt.as_ref().map(|p| p.0);
    assert!(
        again.is_some() && again != first,
        "refused: asked again by a new prompt ({first:?} -> {again:?})"
    );
    assert_eq!(
        f.app.session.project.track_parent_mapping(six).count,
        0,
        "nothing changed"
    );
    f.h.key(zonus_ui::NamedKey::Escape);
    f.deliver();
    f.with(|a, h| a.routing_choice(h.ui(), six, range));
    f.deliver();
    f.h.type_text("3-4");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    let m = f.app.session.project.track_parent_mapping(six);
    assert_eq!((m.src_first, m.count), (2, 2), "3/4 feeds the master");
    assert!(f.app.routing_views.prompt.is_none());
}

fn fn_range(rows: &[zonus_app_core::menu_rows::MenuRow]) -> Option<u32> {
    rows.iter().find_map(|r| match r {
        zonus_app_core::menu_rows::MenuRow::Item { id, label, .. }
            if label.starts_with("Range") =>
        {
            Some(*id)
        }
        zonus_app_core::menu_rows::MenuRow::Submenu { rows, .. } => fn_range(rows),
        _ => None,
    })
}

/// A send from a 6-channel track has a channel cell in the S/R list: a press opens its route menu
/// under it, a pair picked is one undo step, and "Range…" asks for a typed range. (The Routing
/// panel's lists have the cell too, but at its usual 233 px the fixed cells leave it no room, as
/// in C++.)
#[test]
fn a_wide_sends_channel_cell_picks_its_channels_from_the_menu_and_a_typed_range() {
    use zonus_app_core::send_list::ListKind;
    use zonus_app_ui::send_list::SendListEvent;
    let Some((dir, copy)) = corpus_copy("routing.zproj", "routing-channels") else {
        return;
    };
    let mut f = Fixture::new();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    tall(&mut f);
    let kid = {
        let p = &mut f.app.session.project;
        let kid = p
            .tracks()
            .into_iter()
            .find(|t| p.track_name(*t) == "Kid 1")
            .unwrap();
        p.set_track_channels(kid, 6);
        kid
    };
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    f.deliver();
    let pad = zonus_app_core::track_slots::Rect {
        x: 60,
        y: 60,
        w: 40,
        h: 20,
    };
    f.with(|a, h| a.open_send_list(h.ui(), kid, pad, 61.0));
    f.deliver();
    let (popup, list) = f.app.send_list.clone().expect("the list is open");
    assert_eq!(list.kind, ListKind::Sends);
    let c = list.rows[0]
        .channels
        .clone()
        .expect("a 6-channel send shows its channels");
    assert_eq!(c.label, "1/2\u{2192}1/2");
    let k = list.rows[0].rects.chan;
    assert!(k.w > 0, "room for it at the popup's width: {k:?}");
    let o = f.h.ui.rect(popup).expect("shown");
    let cell = zonus_ui::Point::new(
        o.x + 4.0 + (k.x + k.w / 2) as f32,
        o.y + 4.0 + (k.y + k.h / 2) as f32,
    );
    snapshot_if_asked(&mut f, "-channels");
    f.h.click(cell);
    f.deliver();
    let open = |f: &Fixture| {
        f.app
            .send_list
            .as_ref()
            .map(|(_, l)| l.menu_channels().is_some())
    };
    assert_eq!(open(&f), Some(true), "the cell opened its menu");
    let menu = f.app.send_list.as_ref().unwrap().1.channel_menu(0);
    let id = |label: &str| fn_label(&menu, label).unwrap();
    let pick = |f: &mut Fixture, id: u32| {
        f.with(|a, h| a.send_list_event(h.ui(), SendListEvent::Menu(id)));
        f.deliver();
    };
    pick(&mut f, id("3/4"));
    let s = &f.app.session.project.sends(kid)[0];
    assert_eq!((s.src_first, s.src_count), (2, 2), "3/4 sent");
    let label = |f: &Fixture| {
        f.app
            .send_list
            .as_ref()
            .and_then(|(_, l)| l.rows[0].channels.as_ref().map(|c| c.label.clone()))
    };
    assert_eq!(
        label(&f),
        Some("3/4\u{2192}1/2".to_string()),
        "the cell reads it"
    );
    f.command(commands::UNDO);
    assert_eq!(
        f.app.session.project.sends(kid)[0].src_first,
        0,
        "one undo step"
    );

    // "Range…": the range is typed into a prompt.
    f.with(|a, h| {
        a.send_list_event(
            h.ui(),
            SendListEvent::Press {
                x: (k.x + k.w / 2) as f32,
                y: (k.y + k.h / 2) as f32,
                mods: zonus_app_core::keys::Mods::NONE,
                clicks: 1,
            },
        )
    });
    f.deliver();
    pick(&mut f, id("Range\u{2026}"));
    assert!(f.app.routing_views.prompt.is_some(), "the prompt is up");
    f.h.type_text("5-6");
    f.h.key(zonus_ui::NamedKey::Enter);
    f.deliver();
    let s = &f.app.session.project.sends(kid)[0];
    assert_eq!((s.src_first, s.src_count), (4, 2), "5/6 sent");
    assert_eq!(
        label(&f),
        Some("5/6\u{2192}1/2".to_string()),
        "the open list follows"
    );
    let _ = std::fs::remove_dir_all(dir);
}

fn fn_label(rows: &[zonus_app_core::menu_rows::MenuRow], label: &str) -> Option<u32> {
    rows.iter().find_map(|r| match r {
        zonus_app_core::menu_rows::MenuRow::Item { id, label: l, .. } if l == label => Some(*id),
        zonus_app_core::menu_rows::MenuRow::Submenu { rows, .. } => fn_label(rows, label),
        _ => None,
    })
}
