//! The layout's windows in the app: how each opens, its view built, and the open ones kept in step
//! with the layout (C++ `DockRootWindow`), a floating one no smaller than its dock's headers, kept
//! where it was moved to, and closed with the question C++ asks when it holds several panels.

use zonus_app_core::{device_windows, fx_track_panels};
use zonus_app_ui::shell_view::ShellView;
use zonus_ui::{Point, Size, Ui, WindowKey};
use zonus_ui_winit::{Alert, AlertLevel, WindowSpec};

use super::{Host, ZonusApp};

impl ZonusApp {
    /// How layout window `id` opens: its size, and a floating window where the layout puts it,
    /// pinned above the others when it says so, and without a frame (its dock's header moves it;
    /// the user's choice of 2026-10-21 over C++'s framed `DockRootWindow`), a step lighter than
    /// the main one through the theme's floating variant (`sync_windows`). The main window opens
    /// where the platform puts it.
    pub(crate) fn window_spec(&self, id: &str, title: String) -> WindowSpec {
        let Some(w) = self.model.layout.windows.iter().find(|w| w.id == id) else {
            return WindowSpec::new(title, Size::new(1280.0, 800.0));
        };
        let spec = WindowSpec::new(title, Size::new(w.w.max(320) as f32, w.h.max(240) as f32));
        if w.is_main {
            return spec;
        }
        spec.at(Point::new(w.x as f32, w.y as f32))
            .always_on_top(w.always_on_top)
            .decorations(false)
    }

    /// Builds the view of layout window `id` in `win`, which shows `root`.
    pub fn build_view(&mut self, ui: &mut Ui, win: WindowKey, id: &str) {
        let Some(root) = ui.root(win) else { return };
        if let Some(v) = ShellView::build(ui, root, &self.model, &self.ctx, id) {
            self.views.push((win, v));
        }
    }

    /// Every layout window has its view and no view outlives its window; each shows the layout.
    pub(crate) fn sync_windows(&mut self, host: &mut dyn Host) {
        self.keep_floating_windows(host);
        let ids: Vec<String> = self
            .model
            .layout
            .windows
            .iter()
            .map(|w| w.id.clone())
            .collect();
        for (win, v) in std::mem::take(&mut self.views) {
            if ids.contains(&v.window) {
                self.views.push((win, v));
            } else {
                host.close_window(win);
            }
        }
        for id in ids {
            if self.views.iter().any(|(_, v)| v.window == id) {
                continue;
            }
            // Every window is "Zonus", as C++ `DockRootWindow` names them; the main one's title
            // follows the project (`show_title`).
            let mut spec = self.window_spec(&id, "Zonus".into());
            // On the monitor nearest where the layout puts it, moved the least to fit (C++ keeps a
            // floating window on screen): a layout saved on another machine can name a place off
            // every screen here.
            if let Some(at) = spec.position
                && let Some(area) = host.work_area_at(at)
            {
                let r = zonus_ui::Rect::new(at.x, at.y, spec.size.w, spec.size.h).kept_inside(area);
                spec.position = Some(Point::new(r.x, r.y));
                spec.size = Size::new(r.w, r.h);
            }
            if let Some(win) = host.open_window(spec) {
                // A floating window a step lighter than the main one (the user's choice): its
                // tokens through the theme's floating variant, which follows a theme switch.
                if self
                    .model
                    .layout
                    .windows
                    .iter()
                    .any(|w| w.id == id && !w.is_main)
                {
                    host.ui()
                        .set_window_variant(win, Some(zonus_ui::tokens::FLOATING));
                }
                self.build_view(host.ui(), win, &id);
            }
        }
        for (win, v) in &mut self.views {
            v.refresh(host.ui(), &self.model, &self.ctx);
            // A floating window's edges stop where its dock's headers still fit, or they shrank
            // it to a line (the person's report); the main window keeps the platform's limit.
            if self
                .model
                .layout
                .windows
                .iter()
                .any(|w| w.id == v.window && !w.is_main)
            {
                let min = host.ui().dock_min_size(v.dock);
                host.set_min_window_size(*win, min);
            }
        }
        self.store_dock_layout();
    }

    /// Where each floating window is now, into the layout (C++ `DockManager::captureWindowBounds`,
    /// which `onBoundsChanged` and every save call): the next start, and a workspace saved now,
    /// open it there. A window the host cannot place (Wayland) keeps what the layout says.
    pub(crate) fn keep_floating_windows(&mut self, host: &mut dyn Host) {
        for (win, v) in &self.views {
            let Some(w) =
                (self.model.layout.windows.iter_mut()).find(|w| w.id == v.window && !w.is_main)
            else {
                continue;
            };
            if let Some(f) = host.window_frame(*win) {
                let r = f.content;
                (w.x, w.y) = (r.x.round() as i32, r.y.round() as i32);
                (w.w, w.h) = (r.w.round() as i32, r.h.round() as i32);
            }
        }
    }

    /// A floating window closed (C++ `DockManager::secondaryWindowClosed`): closing it closes what
    /// is in it, which the View menu reopens. One panel goes at once, as its tab's × does; several
    /// are more than a click's worth, and which ones is not visible once the window is gone, so
    /// they are named and the person asked first -- over the main window, as the app's other
    /// questions: a floating window can be smaller than the dialog. Cancel leaves it as it was.
    pub(crate) fn close_floating_window(&mut self, host: &mut dyn Host, id: &str) {
        let panels = self.model.layout.panels_in_window(id);
        if panels.len() <= 1 {
            self.close_panels(host, &panels);
            return;
        }
        let titles: Vec<String> = panels.iter().map(|p| self.panel_title(p)).collect();
        let mut alert = Alert::new(
            AlertLevel::Info,
            format!("Close {} panels?", panels.len()),
            format!(
                "This window holds {}.\n\nThey can be reopened from the View menu.",
                titles.join(", ")
            ),
        );
        alert.buttons = vec!["Close All".into(), "Cancel".into()];
        self.ask_then(host, alert, move |app, host, answer| {
            if answer == Some(0) {
                app.close_panels(host, &panels);
            }
        });
    }

    /// `panels` closed, and the windows that held them with them.
    fn close_panels(&mut self, host: &mut dyn Host, panels: &[String]) {
        for p in panels {
            self.model.layout.remove_panel(p);
        }
        self.sync_windows(host);
    }

    /// A panel's title, as its tab shows it.
    fn panel_title(&self, id: &str) -> String {
        if let Some(info) = self.model.panel_info(id) {
            return info.title;
        }
        let project = &self.session.project;
        if let Some(track) = fx_track_panels::track_of_panel(id) {
            return self.fx.tracks.title(project, track);
        }
        if let Some(device) = device_windows::device_of_panel(id) {
            let registry = self.fx.panel.registry();
            return self.fx.devices.windows.title(project, registry, device);
        }
        id.to_string()
    }
}
