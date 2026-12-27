//! The layout's windows: a floating one's edges stop where its dock's headers still fit (the
//! person's report: they shrank it to a line), the main window's are the platform's.

use super::*;

/// The last smallest size the app gave `win`'s edges, if it gave one.
fn min_of(f: &Fixture, win: WindowKey) -> Option<Option<Size>> {
    f.s.min_sizes
        .iter()
        .rev()
        .find(|(w, _)| *w == win)
        .map(|(_, s)| *s)
}

#[test]
fn a_floating_window_is_kept_as_big_as_its_header_and_the_main_window_is_not_limited() {
    let mut f = Fixture::new();
    let detached =
        f.app
            .model
            .layout
            .detach_to_new_window(ROUTING, "min-test", [120, 80, 400, 300], false);
    assert!(detached);
    f.with(|a, h| a.sync_windows(h));
    let (win, dock) = f
        .app
        .views
        .iter()
        .find(|(_, v)| v.window == "min-test")
        .map(|(w, v)| (*w, v.dock))
        .expect("its view");
    let min = min_of(&f, win).flatten();
    assert_eq!(
        min,
        f.h.ui.dock_min_size(dock),
        "the window's minimum is its dock's"
    );
    let min = min.expect("a minimum");
    // The header: 24 px high, a short tab and its pin, float and close buttons wide.
    assert!(
        min.h == 24.0 && min.w >= 48.0 + 3.0 * 24.0,
        "the header's size, got {min:?}"
    );
    let main = f.app.main_window().expect("the main window");
    assert_eq!(
        min_of(&f, main),
        None,
        "the main window keeps the platform's limit"
    );

    // A second panel beside the first: the minimum follows the layout.
    let moved = f.app.model.layout.dock_to_window_edge(
        "min-test",
        MIXER,
        zonus_app_core::dock_manager::DropZone::Right,
    );
    assert!(moved, "the mixer docked at the window's right wall");
    f.with(|a, h| a.sync_windows(h));
    let wider = min_of(&f, win).flatten().expect("a minimum");
    assert!(
        wider.w > min.w && wider.h == min.h,
        "two headers side by side: {wider:?} after {min:?}"
    );
}
