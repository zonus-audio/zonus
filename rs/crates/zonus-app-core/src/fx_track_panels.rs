//! Per-track FX panels (C++ `MainComponent::showFxForTrack`, `removeFxPanelFor`, `dropOwnFxPanel`,
//! `layoutForSaving`): the FX half of a track's FX pad toggles a panel for that track -- opened
//! floating and pinned beside the pad, because a chain is worked *against* the arrangement or the
//! mixer and falling behind the window it was opened from would defeat it. From then on it is an
//! ordinary dock panel. Closing it from the dock is the same as toggling it off. Each panel is an
//! `FxChainPanel` fixed on its track (the docked "FX" panel follows the selection instead).

use std::collections::BTreeMap;

use zonus_box::Uuid;
use zonus_model::project::Project;

use crate::dock_layout::DockLayout;
use crate::fx_chain_panel::FxChainPanel;
use crate::geometry::Rect;
use crate::opened_panels;

/// A per-track panel's id is this and its track's box id.
pub const PANEL_PREFIX: &str = "fx:";
/// The panel's window, as C++ opened it.
pub const WINDOW_W: i32 = 340;
pub const WINDOW_H: i32 = 520;

pub fn panel_id_for(track: Uuid) -> String {
    format!("{PANEL_PREFIX}{}", track.hyphenated())
}

/// The track a panel id names, if it is a per-track FX panel's.
pub fn track_of_panel(id: &str) -> Option<Uuid> {
    // Strictly: a lenient reading would take any hex it finds as an id.
    Uuid::parse_str(id.strip_prefix(PANEL_PREFIX)?)
        .ok()
        .filter(|t| !t.is_nil())
}

/// The layout window a track's panel opens in.
fn window_id_for(track: Uuid) -> String {
    format!("fxwin-{}", track.simple())
}

/// A window `w` x `h` beside `anchor`: on its right, or on its left when the screen has no room
/// there, kept on `screen` (C++ `DockManager::boundsBeside`).
pub fn bounds_beside(anchor: Rect, w: i32, h: i32, screen: Rect) -> Rect {
    let mut x = anchor.right() + 8;
    if x + w > screen.right() {
        // No room on the right (a strip near the screen edge): the left.
        x = anchor.x - w - 8;
    }
    // Kept on the screen: moved, not shrunk, unless it is larger than the screen.
    let (w, h) = (w.min(screen.w), h.min(screen.h));
    let x = x.clamp(screen.x, screen.right() - w);
    let y = anchor.y.clamp(screen.y, screen.bottom() - h);
    Rect::new(x, y, w, h)
}

/// What a toggle did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Toggled {
    Opened(String),
    Closed(String),
    /// No such track.
    Nothing,
}

#[derive(Debug, Default)]
pub struct FxTrackPanels {
    panels: BTreeMap<Uuid, FxChainPanel>,
}

impl FxTrackPanels {
    /// Whether the track's panel is shown somewhere.
    pub fn is_open(&self, layout: &DockLayout, track: Uuid) -> bool {
        self.panels.contains_key(&track) && opened_panels::is_shown(layout, &panel_id_for(track))
    }

    /// The tracks whose panels are open.
    pub fn tracks(&self) -> Vec<Uuid> {
        self.panels.keys().copied().collect()
    }

    pub fn panel(&self, track: Uuid) -> Option<&FxChainPanel> {
        self.panels.get(&track)
    }

    pub fn panel_mut(&mut self, track: Uuid) -> Option<&mut FxChainPanel> {
        self.panels.get_mut(&track)
    }

    /// The panel's tab and window title.
    pub fn title(&self, project: &Project, track: Uuid) -> String {
        format!("FX  -  {}", project.track_name(track))
    }

    /// The FX pad's FX half: the track's panel opened beside the pad (`pad` and `screen` in screen
    /// pixels), or put away when it is up -- wherever it has since been dragged to.
    pub fn toggle(
        &mut self,
        layout: &mut DockLayout,
        project: &Project,
        track: Uuid,
        pad: Rect,
        screen: Rect,
    ) -> Toggled {
        let id = panel_id_for(track);
        if self.is_open(layout, track) {
            self.close(layout, track);
            return Toggled::Closed(id);
        }
        if project.caps(track).is_none() {
            return Toggled::Nothing;
        }
        let mut panel = FxChainPanel::default();
        panel.show(project, track);
        self.panels.insert(track, panel);
        let b = bounds_beside(pad, WINDOW_W, WINDOW_H, screen);
        layout.detach_to_new_window(&id, &window_id_for(track), [b.x, b.y, b.w, b.h], true);
        Toggled::Opened(id)
    }

    /// The track's panel put away: out of the layout, and not kept among the closed panels to
    /// reopen, because it is a thing you opened, not a thing your workspace has.
    fn close(&mut self, layout: &mut DockLayout, track: Uuid) {
        opened_panels::close_for_good(layout, &panel_id_for(track));
        self.panels.remove(&track);
    }

    /// The panels the dock no longer shows (closed by their ×, their window closed) or whose track
    /// is gone, dropped -- the tracks they were for.
    pub fn prune(&mut self, layout: &mut DockLayout, project: &Project) -> Vec<Uuid> {
        let gone: Vec<Uuid> = self
            .panels
            .keys()
            .copied()
            .filter(|t| !self.is_open(layout, *t) || project.caps(*t).is_none())
            .collect();
        for t in &gone {
            self.close(layout, *t);
        }
        gone
    }

    /// The layout as it is saved: without the per-track panels, whose ids name tracks that mean
    /// nothing in another project and whose panels will not exist on the next run, and without
    /// filing them as closed, which would bring the id back on load.
    pub fn layout_for_saving(layout: &DockLayout) -> DockLayout {
        opened_panels::layout_without(layout, &[PANEL_PREFIX, crate::device_windows::PANEL_PREFIX])
    }
}
