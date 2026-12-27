//! Panels a person opens on a thing -- a track's FX panel, a device's editor -- rather than panels
//! a workspace has: their ids name a track or a device box, which means nothing in another project,
//! so they are never filed among the closed panels to reopen, and never saved with a layout
//! (C++ `layoutForSaving`, `dropOwnFxPanel`).

use crate::dock_layout::DockLayout;

/// Whether `id` is in a window of `layout`.
pub fn is_shown(layout: &DockLayout, id: &str) -> bool {
    layout.windows.iter().any(|w| w.root.contains_panel(id))
}

/// `id` put away for good: out of the layout, and not kept among the closed panels.
pub fn close_for_good(layout: &mut DockLayout, id: &str) {
    layout.remove_panel(id);
    layout.closed_panels.retain(|p| p != id);
}

/// The layout as it is saved: without any panel whose id starts with one of `prefixes`, and
/// without filing them as closed, which would bring the id back on load.
pub fn layout_without(layout: &DockLayout, prefixes: &[&str]) -> DockLayout {
    let mut snapshot = layout.clone();
    let mut ids = Vec::new();
    for w in &snapshot.windows {
        w.root.collect_panels(&mut ids);
    }
    let opened = |p: &str| prefixes.iter().any(|x| p.starts_with(x));
    for id in ids.iter().filter(|i| opened(i)) {
        snapshot.remove_panel(id);
    }
    snapshot.closed_panels.retain(|p| !opened(p));
    snapshot
}
