//! The Routing panel (C++ `RoutingPanel`): the selected track's input, its feed and its three
//! lists; the master's title alone; nothing selected says so.

use zonus_app_core::routing_panel::RoutingPanel;
use zonus_app_core::send_list::ListKind;
use zonus_box::Uuid;
use zonus_model::project::Project;

#[test]
fn a_tracks_panel_has_its_input_feed_and_three_lists_and_the_master_its_title_alone() {
    let mut p = Project::new();
    p.ensure_master_track();
    let vox = p.add_track("Vox", Uuid::nil());
    let bus = p.add_track("Bus", Uuid::nil());
    zonus_model::sendroute::add_if_allowed(&mut p, vox, bus, false);
    p.add_hw_send(vox, "Phones", 1.0, false, 0.0, Default::default());
    let none = RoutingPanel::of(&p, None, &[], 300);
    assert_eq!(none.title, "No track selected");
    assert!(!none.routing);

    let panel = RoutingPanel::of(&p, Some(vox), &[], 300);
    assert_eq!(panel.title, "Routing  -  Vox");
    assert!(panel.routing && panel.feed_on);
    assert_eq!(panel.input, "None", "a new track listens to nothing");
    let kinds: Vec<(ListKind, usize)> =
        panel.lists.iter().map(|l| (l.kind, l.rows.len())).collect();
    assert_eq!(
        kinds,
        [
            (ListKind::Sends, 1),
            (ListKind::Receives, 0),
            (ListKind::Hardware, 1)
        ]
    );
    p.set_track_input_bus(vox, "");
    assert_eq!(
        RoutingPanel::of(&p, Some(vox), &[], 300).input,
        "Default (first channels)"
    );

    let master = p.master_track().unwrap();
    let m = RoutingPanel::of(&p, Some(master), &[], 300);
    assert!(
        !m.routing && m.lists.is_empty(),
        "the master: its title alone"
    );
}
