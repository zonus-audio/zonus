//! The Help menu (C++ `MainComponentPerform`'s `about`, `pluginFormats`): About Zonus in a window of
//! its own, since it shows the ASIO logo while the sound runs through ASIO, and the formats in an alert.

use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::help_texts;
use zonus_app_ui::about_view::{self, AboutView};
use zonus_ui::{Action, Size, WindowKey};

use super::{Host, ZonusApp};
use zonus_ui_winit::{Alert, AlertLevel, WindowSpec};

/// The formats this build hosts: `zonus-plugin-host`'s list, less the ones its platform gates
/// leave out here (Audio Units and JSFX on macOS only, LV2 not on Windows).
fn hosted_here() -> Vec<&'static str> {
    use zonus_plugin_api::Format as F;
    (zonus_plugin_host::formats::FORMATS.iter())
        .filter(|f| match f {
            F::Au | F::Jsfx => cfg!(target_os = "macos"),
            F::Lv2 => !cfg!(windows),
            _ => true,
        })
        .map(|f| super::fx::plugins::format_name(*f))
        .collect()
}

impl ZonusApp {
    pub(crate) fn help_command(&mut self, host: &mut dyn Host, id: CommandId) -> bool {
        let (title, text) = match id {
            commands::ABOUT => {
                self.open_about(host);
                return true;
            }
            commands::PLUGIN_FORMATS => help_texts::plugin_formats(&hosted_here()),
            _ => return false,
        };
        if let Some(w) = self.main_window() {
            host.alert(w, &Alert::new(AlertLevel::Info, title, text));
        }
        true
    }

    /// Help > About Zonus...: the window, opened once.
    pub(crate) fn open_about(&mut self, host: &mut dyn Host) {
        if let Some((win, _)) = &self.settings_ui.about {
            host.raise_window(*win);
            return;
        }
        let Ok(icon) = crate::icon::vector() else {
            return;
        };
        let asio = (self.audio.device.as_ref())
            .is_some_and(|d| d.backend == zonus_io_api::BackendKind::Asio);
        let (w, h) = about_view::size(asio);
        let mut spec = WindowSpec::new(about_view::TITLE, Size::new(w, h));
        spec.resizable = false;
        let text = help_texts::about(env!("CARGO_PKG_VERSION"));
        if let Some(win) = host.open_window(spec)
            && let Some(root) = host.ui().root(win)
        {
            match AboutView::build(host.ui(), root, icon, &text, asio) {
                Some(v) => self.settings_ui.about = Some((win, v)),
                None => host.close_window(win),
            }
        }
    }

    /// An action from About Zonus; false for anyone else's.
    pub(crate) fn about_action(&mut self, host: &mut dyn Host, action: &Action) -> bool {
        match &self.settings_ui.about {
            Some((win, v)) if v.closes(action) => {
                let win = *win;
                self.about_close(host, win)
            }
            _ => false,
        }
    }

    pub(crate) fn about_close(&mut self, host: &mut dyn Host, window: WindowKey) -> bool {
        let Some((_, v)) = self.settings_ui.about.take_if(|(w, _)| *w == window) else {
            return false;
        };
        host.close_window(window);
        for image in v.images {
            host.ui().remove_image(image);
        }
        true
    }
}
