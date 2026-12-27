//! A dock tab's menu (C++ `DockAreaComponent::showTabMenu`): the app's end of
//! `DockAction::TabMenu`. What is offered and where a moved panel opens are `zonus-app-core`'s
//! (`dock_manager`); the moves and the close are the ones the tab header's buttons make.

use zonus_app_core::dock_manager::{TabMenuItem, new_window_bounds, tab_menu_rows};
use zonus_ui::{DockAction, Point, Rect};

use super::{Host, ZonusApp};

/// The panel a tab menu is open for, and the window whose dock it was asked in.
pub(crate) struct TabMenuTarget {
    panel: String,
    window: String,
    /// Where "Move to new window" opens it, worked out when the menu opened.
    bounds: [i32; 4],
}

/// Where a floated panel opens when the host cannot place windows (`DockAction::Float`'s).
const FALLBACK_BOUNDS: [i32; 4] = [80, 80, 480, 360];

impl ZonusApp {
    pub(crate) fn open_tab_menu(
        &mut self,
        host: &mut dyn Host,
        view: usize,
        panel: &str,
        at: Point,
    ) {
        let Some(info) = self.model.panel_info(panel) else {
            return;
        };
        let bounds = self.tab_group_bounds(host, view, panel);
        let window = self.views[view].1.window.clone();
        self.tab_menu = Some(TabMenuTarget {
            panel: panel.into(),
            window,
            bounds,
        });
        let rows = tab_menu_rows(info.closable);
        self.views[view].1.show_tab_menu(host.ui(), &rows, at);
    }

    /// The tab group's area, on the screen, moved 40 px; the float's default where the host does
    /// not say where its windows are.
    fn tab_group_bounds(&self, host: &mut dyn Host, view: usize, panel: &str) -> [i32; 4] {
        let (win, v) = &self.views[view];
        let Some(origin) = host.window_frame(*win).map(|f| f.content) else {
            return FALLBACK_BOUNDS;
        };
        let ui = host.ui();
        // The header (the tab) and the area under it, the active panel's: a hidden tab's own
        // panel has no place.
        let mut group = ui.dock_tab_rect(v.dock, panel);
        for p in self.model.layout.tab_group_of(panel) {
            let shown = ui.dock_panel(&p).and_then(|w| ui.rect(w));
            group = match (group, shown) {
                (Some(g), Some(s)) if s.w > 0.0 && s.h > 0.0 => Some(union(g, s)),
                (g, _) => g,
            };
        }
        match group {
            Some(g) => new_window_bounds([g.x, g.y, g.w, g.h], [origin.x, origin.y]),
            None => FALLBACK_BOUNDS,
        }
    }

    pub(crate) fn tab_menu_chosen(&mut self, host: &mut dyn Host, item: TabMenuItem) {
        let Some(target) = self.tab_menu.take() else {
            return;
        };
        let TabMenuTarget {
            panel,
            window,
            bounds,
        } = target;
        match item {
            TabMenuItem::NewWindow => {
                let id = self.next_float_id();
                if self
                    .model
                    .layout
                    .detach_to_new_window(&panel, &id, bounds, false)
                {
                    self.sync_windows(host);
                }
            }
            TabMenuItem::MainWindow => {
                if self.model.layout.move_to_main_window(&panel) {
                    self.sync_windows(host);
                }
            }
            TabMenuItem::Close => {
                // The close button's path (`apply_dock`).
                let view = (self.views.iter().position(|(_, v)| v.window == window))
                    .or_else(|| self.main_view());
                if let Some(view) = view {
                    self.dock(host, view, &DockAction::Close { panel });
                }
            }
        }
    }
}

fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    let (r, bottom) = ((a.x + a.w).max(b.x + b.w), (a.y + a.h).max(b.y + b.h));
    Rect::new(x, y, r - x, bottom - y)
}
