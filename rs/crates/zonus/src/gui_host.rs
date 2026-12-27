//! What the app asks of the platform (`Host`) and the winit shell's answer to it (`ShellHost`): the
//! windows, the dialogs and the end. A test harness is the other `Host`, so the app's own path
//! through its actions is what the tests drive.

use std::path::{Path, PathBuf};

use zonus_ui::{Container, DialogLevel, MessageDialog, Size, Ui, WidgetId, WindowKey, tokens};
use zonus_ui_winit::{Alert, AlertLevel, FileDialog, Shell, WindowFrame, WindowSpec};

/// `alert` as the app's own dialog (the person's choice over the system's). Its buttons are shown
/// in reverse, so the first -- the one the app offers first -- is the default on the right, the
/// platform's place; `answer_of` maps a press back.
pub(crate) fn dialog_of(alert: &Alert) -> MessageDialog {
    let level = match alert.level {
        AlertLevel::Info => DialogLevel::Info,
        AlertLevel::Warning => DialogLevel::Warning,
        AlertLevel::Error => DialogLevel::Error,
    };
    let mut labels: Vec<&str> = alert.buttons.iter().take(3).map(String::as_str).collect();
    if labels.is_empty() {
        labels.push("OK");
    }
    labels.reverse();
    MessageDialog::new(level, alert.title.as_str(), alert.text.as_str()).with_buttons(&labels)
}

/// A press on `dialog_of(alert)`'s button `shown` (left to right) as the alert's own index.
pub(crate) fn answer_of(alert_buttons: usize, shown: Option<usize>) -> Option<usize> {
    let n = alert_buttons.clamp(1, 3);
    shown.filter(|&d| d < n).map(|d| n - 1 - d)
}

/// What the app asks of the platform: windows, dialogs and the end. The winit shell in the app, a
/// test harness in the tests, so the app's own path through its actions is what the tests drive.
pub trait Host {
    fn ui(&mut self) -> &mut Ui;
    fn open_window(&mut self, spec: WindowSpec) -> Option<WindowKey>;
    fn set_always_on_top(&mut self, window: WindowKey, on: bool);
    /// The work area of the monitor holding `p` (logical screen pixels), to keep a new window on;
    /// None where the host knows no monitors.
    fn work_area_at(&mut self, _p: zonus_ui::Point) -> Option<zonus_ui::Rect> {
        None
    }
    /// An empty native view at `host`'s place, for a plug-in's editor to open into (its handle);
    /// None where the host has none.
    fn create_native_container(
        &mut self,
        _host: zonus_ui::WidgetId,
    ) -> Option<zonus_ui_winit::raw_window_handle::RawWindowHandle> {
        None
    }
    /// The native view at `host` given back (a container goes with it).
    fn detach_native(&mut self, _host: zonus_ui::WidgetId) {}
    /// `window`'s inner size set to `size` (logical pixels), and whether its edges resize it: a
    /// device window fitted to an editor that keeps its own size.
    fn fit_window(&mut self, _window: WindowKey, _size: Size, _resizable: bool) {}
    /// Where `window` is; None where the host cannot say.
    fn window_frame(&mut self, _window: WindowKey) -> Option<WindowFrame> {
        None
    }
    /// `window` put back where `frame` says.
    fn place_window(&mut self, _window: WindowKey, _frame: &WindowFrame) {}
    /// The smallest inner size `window`'s edges leave it (logical pixels); None takes it away.
    fn set_min_window_size(&mut self, _window: WindowKey, _size: Option<Size>) {}
    fn close_window(&mut self, window: WindowKey);
    fn exit(&mut self);
    fn set_title(&mut self, window: WindowKey, title: &str);
    /// A notice (one button) in the app's own dialog: Some(0) at once. A question, which has to
    /// wait for its answer, is `ask` (through `ZonusApp::ask_then`); one asked here is dismissed.
    fn alert(&mut self, window: WindowKey, alert: &Alert) -> Option<usize>;
    /// `alert` shown in the app's own dialog over `window`, its answer to come as a
    /// `DialogAction` from the dialog (`ZonusApp::ask_then`); the dialog, or None.
    fn ask(&mut self, window: WindowKey, alert: &Alert) -> Option<WidgetId> {
        self.ui().show_dialog(window, dialog_of(alert))
    }
    /// Brings an open window to the front with the keyboard (a device window asked for again).
    fn raise_window(&mut self, _window: WindowKey) {}
    /// A file or a folder from one chooser (macOS); elsewhere a file, `dialog`'s filters applying.
    fn pick_file_or_folder(&mut self, window: WindowKey, dialog: &FileDialog) -> Option<PathBuf>;
    fn pick_folder(&mut self, window: WindowKey, dialog: &FileDialog) -> Option<PathBuf>;
    /// One or more files; empty when cancelled.
    fn pick_files(&mut self, window: WindowKey, dialog: &FileDialog) -> Vec<PathBuf>;
    fn save_file(&mut self, window: WindowKey, dialog: &FileDialog) -> Option<PathBuf>;
    /// The OS's appearance, once known.
    fn appearance(&self) -> Option<zonus_ui::Appearance> {
        None
    }
    /// `path` shown in the OS's file manager: a folder opened, a file selected in its folder.
    fn reveal(&mut self, path: &Path) -> Result<(), String>;
}

pub(crate) struct ShellHost<'a, 'b>(pub(crate) &'a mut Shell<'b>);

impl Host for ShellHost<'_, '_> {
    fn ui(&mut self) -> &mut Ui {
        self.0.ui
    }
    fn open_window(&mut self, spec: WindowSpec) -> Option<WindowKey> {
        self.0
            .open_window(spec, Container::with_background(tokens::PANEL))
            .map_err(|e| eprintln!("zonus: a window did not open: {e}"))
            .ok()
    }
    fn set_always_on_top(&mut self, window: WindowKey, on: bool) {
        self.0.set_always_on_top(window, on);
    }
    fn work_area_at(&mut self, p: zonus_ui::Point) -> Option<zonus_ui::Rect> {
        self.0.work_area_at(p)
    }
    fn create_native_container(
        &mut self,
        host: zonus_ui::WidgetId,
    ) -> Option<zonus_ui_winit::raw_window_handle::RawWindowHandle> {
        self.0
            .create_native_container(host)
            .map_err(|e| eprintln!("zonus: no native view for an editor: {e}"))
            .ok()
    }
    fn detach_native(&mut self, host: zonus_ui::WidgetId) {
        self.0.detach_native(host);
    }
    fn fit_window(&mut self, window: WindowKey, size: Size, resizable: bool) {
        self.0.set_resizable(window, resizable);
        self.0.set_window_size(window, size);
    }
    fn window_frame(&mut self, window: WindowKey) -> Option<WindowFrame> {
        self.0.window_frame(window)
    }
    fn place_window(&mut self, window: WindowKey, frame: &WindowFrame) {
        self.0.place_window(window, frame);
    }
    fn set_min_window_size(&mut self, window: WindowKey, size: Option<Size>) {
        self.0.set_min_window_size(window, size);
    }
    fn close_window(&mut self, window: WindowKey) {
        self.0.close_window(window);
    }
    fn exit(&mut self) {
        self.0.exit();
    }
    fn set_title(&mut self, window: WindowKey, title: &str) {
        self.0.set_title(window, title);
    }
    fn raise_window(&mut self, window: WindowKey) {
        self.0.raise_window(window);
    }
    fn alert(&mut self, window: WindowKey, alert: &Alert) -> Option<usize> {
        // The app's own dialog, never the system's (the person's choice). A notice is answered
        // at once; a question cannot wait for it here -- it is asked through `ZonusApp::ask_then`
        // -- so one asked this way is dismissed.
        self.0.ui.show_dialog(window, dialog_of(alert));
        if alert.buttons.len() > 1 {
            debug_assert!(false, "a question asked through Host::alert: use ask_then");
            return None;
        }
        Some(0)
    }
    fn pick_file_or_folder(&mut self, window: WindowKey, dialog: &FileDialog) -> Option<PathBuf> {
        self.0.pick_file_or_folder(window, dialog)
    }
    fn pick_folder(&mut self, window: WindowKey, dialog: &FileDialog) -> Option<PathBuf> {
        self.0.pick_folder(window, dialog)
    }
    fn pick_files(&mut self, window: WindowKey, dialog: &FileDialog) -> Vec<PathBuf> {
        self.0.pick_files(window, dialog)
    }
    fn save_file(&mut self, window: WindowKey, dialog: &FileDialog) -> Option<PathBuf> {
        self.0.save_file(window, dialog)
    }
    fn appearance(&self) -> Option<zonus_ui::Appearance> {
        self.0.appearance()
    }
    fn reveal(&mut self, path: &Path) -> Result<(), String> {
        self.0.reveal(path)
    }
}
