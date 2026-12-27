//! The Measure Latency window (lane I, P6 step 9; C++ `DevicesTableComponent::openLatencyMeasure`):
//! Audio Settings' "Measure latency..." opens it for the main device; Measure starts the engine's
//! calibration (lane A2's), the result is asked for every `POLL_MS` while it runs (`idle`), and
//! Apply offset stores the offset and shows it in the Audio Settings window. A run is cancelled
//! when it times out or its window closes (lane A2's `cancel_latency_calibration`).

use std::time::{Duration, Instant};

use zonus_app_core::latency_measure::{InputChoice, LatencyMeasure, MeasureRequest};
use zonus_app_ui::latency_measure_view::{LatencyAction, LatencyMeasureView};
use zonus_ui::{Action, Size, Ui, WindowKey};
use zonus_ui_winit::WindowSpec;

use super::{Host, ZonusApp};

pub(crate) struct LatencyWindow {
    pub window: WindowKey,
    view: LatencyMeasureView,
    pub dialog: LatencyMeasure,
}

#[derive(Default)]
pub(crate) struct LatencyState {
    pub open: Option<LatencyWindow>,
}

impl ZonusApp {
    /// The dialog for the main device: its outputs, and the combined inputs with their device and
    /// reported latency.
    fn latency_dialog(&self) -> Option<LatencyMeasure> {
        let (d, c) = (self.audio.device.as_ref()?, self.audio.config.as_ref()?);
        let h = &self.audio.handle;
        let mut inputs = Vec::new();
        let mut add = |device: &str, name: String| {
            let ch = inputs.len();
            inputs.push(InputChoice {
                label: format!("{}: {name}", ch + 1),
                device: device.to_string(),
                baseline: h.input_latency_for(ch),
            });
        };
        for (i, c) in d.inputs.iter().enumerate() {
            add(
                &d.name,
                c.name.clone().unwrap_or_else(|| format!("In {}", i + 1)),
            );
        }
        for s in h.satellite_inputs() {
            for _ in 0..s.channels {
                add(&s.name, s.name.clone());
            }
        }
        let outputs: Vec<String> = d
            .outputs
            .iter()
            .enumerate()
            .map(|(i, o)| o.name.clone().unwrap_or_else(|| format!("Out {}", i + 1)))
            .collect();
        Some(LatencyMeasure::new(
            &d.name,
            f64::from(c.sample_rate),
            &outputs,
            inputs,
            i64::from(c.latency.output_frames),
        ))
    }

    /// "Measure latency...": the window, once, while a device runs.
    pub(crate) fn open_latency(&mut self, host: &mut dyn Host) {
        if self.settings_ui.latency.open.is_some() {
            return;
        }
        let Some(dialog) = self.latency_dialog() else {
            return;
        };
        let (w, h) = LatencyMeasure::SIZE;
        let spec = WindowSpec::new(LatencyMeasure::TITLE, Size::new(w, h));
        if let Some(window) = host.open_window(spec)
            && let Some(root) = host.ui().root(window)
        {
            match LatencyMeasureView::build(host.ui(), root, &dialog) {
                Some(view) => {
                    self.settings_ui.latency.open = Some(LatencyWindow {
                        window,
                        view,
                        dialog,
                    })
                }
                None => host.close_window(window),
            }
        }
    }

    pub(crate) fn latency_action(&mut self, host: &mut dyn Host, action: &Action) -> bool {
        let Some(w) = &self.settings_ui.latency.open else {
            return false;
        };
        if host.ui().window_of(action.source) != Some(w.window) {
            return false;
        }
        let Some(a) = w.view.on_action(action) else {
            return true;
        };
        let request = {
            let d = &mut self.settings_ui.latency.open.as_mut().unwrap().dialog;
            match a {
                LatencyAction::Output(i) => {
                    d.out = i;
                    None
                }
                LatencyAction::Input(i) => {
                    d.input = i;
                    None
                }
                LatencyAction::Measure => d.measure(),
                LatencyAction::Apply => {
                    if d.apply(&mut self.audio_settings) {
                        self.store_audio_settings();
                    }
                    None
                }
            }
        };
        if let Some(MeasureRequest::Start { out, input }) = request
            && let Err(e) = self.audio.handle.start_latency_calibration(out, input)
            && let Some(w) = &mut self.settings_ui.latency.open
        {
            w.dialog.refused(&e);
        }
        self.show_latency(host.ui());
        self.show_audio_settings(host.ui());
        true
    }

    fn show_latency(&self, ui: &mut Ui) {
        if let Some(w) = &self.settings_ui.latency.open {
            w.view.show(ui, &w.dialog);
        }
    }

    pub(crate) fn latency_close(&mut self, host: &mut dyn Host, window: WindowKey) -> bool {
        match &self.settings_ui.latency.open {
            Some(w) if w.window == window => {}
            _ => return false,
        }
        let w = self.settings_ui.latency.open.take().unwrap();
        // No measurement left running behind a closed window (C++ cancelled in its destructor).
        if w.dialog.measuring() {
            self.audio.handle.cancel_latency_calibration();
        }
        host.close_window(window);
        true
    }

    /// While a run goes on: its result asked for; when to ask again.
    pub(crate) fn poll_latency(&mut self, ui: &mut Ui, now: Instant) -> Option<Instant> {
        let w = self
            .settings_ui
            .latency
            .open
            .as_mut()
            .filter(|w| w.dialog.measuring())?;
        match self.audio.handle.latency_calibration_result() {
            Some(r) => w.dialog.result(&r),
            None => {
                if w.dialog.nothing_yet() == Some(MeasureRequest::Cancel) {
                    self.audio.handle.cancel_latency_calibration();
                }
            }
        }
        let again = w.dialog.measuring();
        self.show_latency(ui);
        again.then(|| now + Duration::from_millis(LatencyMeasure::POLL_MS))
    }
}
