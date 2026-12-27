//! The main window opened where it was left as the app ended, kept in `ui.json`'s
//! `mainWindowState` (`zonus_app_core::window_state`).

use zonus_app_core::ui_settings::UiSettings;
use zonus_app_core::window_state::WindowState;
use zonus_ui::{Point, Rect};
use zonus_ui_winit::WindowFrame;

use super::{Host, ZonusApp};

impl ZonusApp {
    /// The main window put where `ui.json` says it was, kept on the monitor nearest that place,
    /// moved and shrunk the least to fit (a place another machine's screens gave). Nothing kept,
    /// and the platform places it.
    pub(crate) fn restore_main_window(&mut self, host: &mut dyn Host) {
        let Some(state) = WindowState::parse(&self.model.settings.main_window_state) else {
            return;
        };
        let Some(win) = self.main_window() else {
            return;
        };
        let mut content = Rect::new(
            state.x as f32,
            state.y as f32,
            state.w as f32,
            state.h as f32,
        );
        let centre = Point::new(content.x + content.w / 2.0, content.y + content.h / 2.0);
        if let Some(area) = host.work_area_at(centre) {
            content = content.kept_inside(area);
        }
        let maximized = state.full_screen;
        host.place_window(win, &WindowFrame { content, maximized });
    }

    /// Where the main window is, written to `ui.json` for the next start. Nothing where the host
    /// cannot say, which leaves what was kept.
    pub(crate) fn keep_main_window(&mut self, host: &mut dyn Host) {
        let Some(frame) = self.main_window().and_then(|w| host.window_frame(w)) else {
            return;
        };
        let r = frame.content;
        let text = WindowState {
            x: r.x.round() as i32,
            y: r.y.round() as i32,
            w: r.w.round() as i32,
            h: r.h.round() as i32,
            full_screen: frame.maximized,
        }
        .to_text();
        self.model.settings.main_window_state = text.clone();
        if let Some(dir) = &self.model.dir
            && let Err(e) = UiSettings::update_file(dir, |d| d.main_window_state = text)
        {
            eprintln!("zonus: the main window's place was not saved: {e}");
        }
    }

    /// The app ends: the main window's place kept first, as C++ `shutdown` does, and the floating
    /// windows' (C++ `captureWindowBounds` before the layout is saved).
    pub(crate) fn exit_app(&mut self, host: &mut dyn Host) {
        self.keep_main_window(host);
        self.keep_floating_windows(host);
        self.store_dock_layout();
        if let Some(r) = self.recovery.as_mut() {
            r.finish();
        }
        host.exit();
    }
}
