//! The S/R pad's lists (C++ `SendListView`): a row per send or receive, its switches, its knobs
//! held and committed on the release, and the add menu's verdicts.

use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::send_list::{ListKind, Press, SendList, WIDTH};
use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::sendroute;

fn centre(r: zonus_app_core::geometry::Rect) -> (i32, i32) {
    (r.x + r.w / 2, r.y + r.h / 2)
}

fn three() -> (Project, Uuid, Uuid, Uuid) {
    let mut p = Project::new();
    let a = p.add_track("Vocals", Uuid::nil());
    let b = p.add_track("Reverb", Uuid::nil());
    let c = p.add_track("Delay", Uuid::nil());
    sendroute::add_if_allowed(&mut p, a, b, false);
    sendroute::add_if_allowed(&mut p, c, b, false);
    (p, a, b, c)
}

#[test]
fn sends_list_the_targets_and_receives_list_the_sources_on_their_tracks() {
    let (p, a, b, c) = three();
    let s = SendList::of(&p, a, ListKind::Sends);
    let names: Vec<_> = s.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["\u{2192} Reverb"]);
    let r = SendList::of(&p, b, ListKind::Receives);
    let rows: Vec<_> = r
        .rows
        .iter()
        .map(|r| (r.name.as_str(), r.owner, r.index))
        .collect();
    assert_eq!(
        rows,
        [("\u{2190} Vocals", a, 0), ("\u{2190} Delay", c, 0)],
        "a receive edits the SOURCE's send"
    );
    assert_eq!(r.rows[1].rects.row.y, 32, "30 px rows, 2 apart");
    assert_eq!(
        r.rows[0].rects.remove.right(),
        WIDTH,
        "the remove button at the right"
    );
    assert_eq!(r.height(), 2 * 32 + 26 + 4);
    assert_eq!(r.add_label(), "+ Receive");
}

#[test]
fn the_switches_edit_the_send_and_remove_removes_it() {
    let (mut p, a, b, _) = three();
    let mut l = SendList::of(&p, a, ListKind::Sends);
    let r = l.rows[0].rects;
    let at = |r| centre(r);
    let (x, y) = at(r.tap);
    assert_eq!(l.press(&mut p, x, y, false), Press::Edited);
    assert_eq!(p.sends(a)[0].tap, 1, "post -> pre-fader");
    let (x, y) = at(r.mute);
    l.press(&mut p, x, y, false);
    let (x, y) = at(r.phase);
    l.press(&mut p, x, y, false);
    let s = &p.sends(a)[0];
    assert!(s.mute && s.phase, "{s:?}");
    let (x, y) = at(r.remove);
    assert_eq!(l.press(&mut p, x, y, false), Press::Edited);
    assert!(p.sends(a).iter().all(|s| s.target != b), "gone");
}

#[test]
fn a_knob_shows_its_drag_and_commits_one_step_on_the_release() {
    let (mut p, a, _, _) = three();
    let mut l = SendList::of(&p, a, ListKind::Sends);
    let (x, y) = centre(l.rows[0].rects.pan);
    let depth = p.graph().history_mark().depth;
    assert_eq!(l.press(&mut p, x, y, false), Press::Drag);
    assert_eq!(l.live(), None, "not before it moves");
    l.drag_to(y - 60);
    assert_eq!(l.shown(0).1, 1.0, "60 px up is hard right");
    // What the engine is to hear while the knob is held: the send's track and index, pan, value.
    assert_eq!(l.live(), Some((a, 0, true, 1.0)));
    assert_eq!(p.sends(a)[0].pan, 0.0, "not committed while held");
    assert!(l.release(&mut p));
    assert_eq!(p.sends(a)[0].pan, 1.0);
    assert_eq!(p.graph().history_mark().depth, depth + 1, "one step");

    let (x, y) = centre(l.rows[0].rects.level);
    l.press(&mut p, x, y, false);
    l.drag_to(y + 300);
    l.release(&mut p);
    let g = p.sends(a)[0].gain;
    assert!(g < 1.0e-4, "dragged to the bottom: {g}");
    assert_eq!(l.press(&mut p, x, y, true), Press::Edited, "⌘ puts it back");
    assert_eq!(p.sends(a)[0].gain, 1.0);
    l.press(&mut p, x, y, false);
    assert!(
        !l.release(&mut p),
        "a press that never moved commits nothing"
    );
}

#[test]
fn the_add_menu_greys_a_duplicate_with_its_reason_and_adds_an_allowed_send() {
    let (mut p, a, _, c) = three();
    let l = SendList::of(&p, a, ListKind::Sends);
    let rows = l.add_menu(&p);
    let items: Vec<(String, bool, u32)> = rows
        .iter()
        .filter_map(|r| match r {
            MenuRow::Item {
                id, label, enabled, ..
            } => Some((label.clone(), *enabled, *id)),
            _ => None,
        })
        .collect();
    let reverb = items
        .iter()
        .find(|i| i.0.starts_with("Send to Reverb"))
        .unwrap();
    assert!(
        !reverb.1 && reverb.0.contains('('),
        "already sent: {reverb:?}"
    );
    assert!(
        items.iter().all(|i| !i.0.contains("Vocals")),
        "never to itself: {items:?}"
    );
    let delay = items.iter().find(|i| i.0 == "Send to Delay").unwrap();
    assert!(delay.1);
    assert!(l.add(&mut p, delay.2));
    assert!(p.sends(a).iter().any(|s| s.target == c));
}

#[test]
fn the_hardware_list_edits_its_outputs_and_adds_one_per_bus() {
    let (mut p, a, _, _) = three();
    let busses = vec!["Phones".to_string(), "Talkback".to_string()];
    let empty = SendList::of(&p, a, ListKind::Hardware);
    assert_eq!(empty.add_label(), "+ Output");
    let menu = empty.add_output_menu(&p, &busses);
    let id = |rows: &[zonus_app_core::menu_rows::MenuRow], l: &str| {
        rows.iter()
            .find_map(|r| match r {
                zonus_app_core::menu_rows::MenuRow::Item { id, label, .. } if label == l => {
                    Some(*id)
                }
                _ => None,
            })
            .unwrap()
    };
    assert!(empty.add_output(&mut p, id(&menu, "Output to Phones"), &busses));
    let list = SendList::of(&p, a, ListKind::Hardware);
    assert_eq!(list.rows[0].name, "\u{21d2} Phones");
    let taken = list.add_output_menu(&p, &busses);
    assert_eq!(taken.len(), 1, "one send per bus: only Talkback is offered");

    // Its mute and a knob drag edit the hardware send, one step each.
    let mut list = list;
    let (mx, my) = centre(list.rows[0].rects.mute);
    assert_eq!(list.press(&mut p, mx, my, false), Press::Edited);
    assert!(p.hw_sends(a)[0].mute);
    let mut list = SendList::of(&p, a, ListKind::Hardware);
    let (kx, ky) = centre(list.rows[0].rects.level);
    assert_eq!(list.press(&mut p, kx, ky, false), Press::Drag);
    list.drag_to(ky + 30);
    assert!(list.release(&mut p));
    assert!(
        p.hw_sends(a)[0].gain < 1.0,
        "turned down: {}",
        p.hw_sends(a)[0].gain
    );
    p.undo();
    assert_eq!(p.hw_sends(a)[0].gain, 1.0, "one undo step");
    assert!(
        SendList::of(&p, a, ListKind::Hardware)
            .add_output_menu(&p, &[])
            .len()
            == 1
    );
}

fn item_id(rows: &[MenuRow], label: &str) -> Option<u32> {
    rows.iter().find_map(|r| match r {
        MenuRow::Item { id, label: l, .. } if l == label => Some(*id),
        MenuRow::Submenu { rows, .. } => item_id(rows, label),
        _ => None,
    })
}

#[test]
fn a_wide_or_mapped_send_has_a_channel_cell_that_opens_its_route_menu() {
    use zonus_app_core::send_list::ChannelChoice;
    let (mut p, a, b, _) = three();
    let plain = SendList::of(&p, a, ListKind::Sends);
    assert!(
        plain.rows[0].channels.is_none() && plain.rows[0].rects.chan.w == 0,
        "stereo into stereo, unmapped: no cell"
    );
    p.set_track_channels(a, 6);
    let mut l = SendList::of(&p, a, ListKind::Sends);
    let c = l.rows[0]
        .channels
        .clone()
        .expect("a 6-channel source shows its channels");
    assert_eq!((c.label.as_str(), c.mapped), ("1/2\u{2192}1/2", false));
    let r = l.rows[0].rects;
    assert!(
        r.chan.right() <= r.level.x && r.name.right() <= r.chan.x,
        "{r:?}"
    );
    let (x, y) = centre(r.chan);
    assert_eq!(l.press(&mut p, x, y, false), Press::Channels(0));
    let menu = l.channel_menu(0);
    let pair = item_id(&menu, "3/4").expect("the pair 3/4 is offered");
    assert!(SendList::is_channel_item(pair));
    assert_eq!(l.menu_anchor(), r.chan, "the menu stands under the cell");
    assert_eq!(l.channel_choice(&mut p, pair), ChannelChoice::Edited);
    assert_eq!((p.sends(a)[0].src_first, p.sends(a)[0].src_count), (2, 2));
    let mut l = SendList::of(&p, a, ListKind::Sends);
    let c = l.rows[0].channels.clone().unwrap();
    assert_eq!((c.label.as_str(), c.mapped), ("3/4\u{2192}1/2", true));
    let range = item_id(&l.channel_menu(0), "Range\u{2026}").expect("Range…");
    assert_eq!(
        l.channel_choice(&mut p, range),
        ChannelChoice::Nothing,
        "no cell pressed: no menu open"
    );
    let (x, y) = centre(l.rows[0].rects.chan);
    l.press(&mut p, x, y, false);
    assert_eq!(l.channel_choice(&mut p, range), ChannelChoice::TypeRange);
    p.undo();
    assert_eq!(p.sends(a)[0].src_first, 0, "one undo step");

    // A receive edits the source's send; it shows the same cell.
    let rec = SendList::of(&p, b, ListKind::Receives);
    assert!(rec.rows.iter().any(|r| r.channels.is_some()));
}

#[test]
fn a_hardware_sends_cell_needs_its_bus_and_reads_a_mono_bus_folded() {
    use zonus_model::bus_layout::LogicalBus;
    let (mut p, a, _, _) = three();
    p.ensure_master_track();
    p.add_hw_send(a, "Phones", 1.0, false, 0.0, Default::default());
    let l = SendList::of(&p, a, ListKind::Hardware);
    assert!(
        l.rows[0].channels.is_none(),
        "a bus not on this machine: no cell"
    );
    p.set_output_bus_layout(&[LogicalBus {
        name: "Phones".into(),
        width: 1,
    }]);
    p.set_track_channels(a, 4);
    let l = SendList::of(&p, a, ListKind::Hardware);
    let c = l.rows[0]
        .channels
        .as_ref()
        .expect("a 4-channel source onto a bus");
    assert_eq!(c.label, "1/2\u{2192}1", "a mono bus folds the first pair");
}
