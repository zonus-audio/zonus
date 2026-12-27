//! The performance panel driven as the app is: View >
//! Performance docks it, the engine starts measuring its tracks, a tick shows the figures, and
//! closing it stops the measuring again.

use std::time::Instant;

use super::*;

#[test]
fn the_performance_panel_measures_while_it_is_open_and_shows_the_block() {
    let mut f = Fixture::new();
    f.with(|a, _| a.adopt_engine()).unwrap();
    let t = f
        .app
        .session
        .project
        .add_track("Lead", zonus_box::Uuid::nil());
    f.with(|a, _| a.adopt_engine()).unwrap();
    let perf = |f: &Fixture| f.app.audio.handle.live().perf().enabled();
    assert!(!perf(&f), "closed: only the block is measured");

    f.command(commands::SHOW_PERFORMANCE);
    assert!(
        f.app.views.iter().any(|(_, v)| v.performance.is_some()),
        "View > Performance docks the panel"
    );
    let t0 = Instant::now();
    f.app.idle(&mut f.h.ui, t0);
    assert!(
        perf(&f),
        "open: the tracks, devices and threads are measured"
    );

    f.app.audio.transport().play();
    let speakers = zonus_io_api::DeviceId("speakers".into());
    f.backend.pump(&speakers, 20);
    let wake = f.app.idle(&mut f.h.ui, t0 + crate::gui::performance::TICK);
    f.h.frame();
    assert!(wake.is_some(), "it looks again");
    let summary = f.readout("Load ");
    println!("{summary}");
    assert!(summary.contains("Worst block"), "{summary}");
    let work = f.readout("The tracks' work");
    assert!(work.contains("of a block"), "{work}");
    // A table's row reads as its cells, joined.
    let rows =
        f.h.access()
            .all(Role::Row)
            .into_iter()
            .filter_map(|n| n.node.label().map(str::to_string))
            .collect::<Vec<_>>();
    let name = f.app.session.project.track_name(t);
    assert!(
        rows.iter().any(|r| r.starts_with(&format!("{name}, "))),
        "the track measured is in the table: {rows:?}"
    );
    assert!(
        rows.iter().any(|r| r.starts_with("Audio device, ")),
        "and the device's thread: {rows:?}"
    );
    assert!(
        rows.iter().any(|r| r.starts_with("Interface, "))
            && rows.iter().any(|r| r.starts_with("Disk, ")),
        "and the other parts of Zonus: {rows:?}"
    );
    // The memory's last rows sit below the table's fold (the rest is the model's test).
    assert!(
        rows.iter().any(|r| r.starts_with("Zonus in all, ")),
        "and the memory as the system counts it: {rows:?}"
    );

    f.command(commands::SHOW_PERFORMANCE);
    f.app
        .idle(&mut f.h.ui, t0 + 2 * crate::gui::performance::TICK);
    assert!(!perf(&f), "closed again: the measuring stops");
}
