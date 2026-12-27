//! Devices this machine cannot make, told (C++ `MainComponentMissingDevices`): a stand-in's editor
//! is a notice instead (remove it, or scan), and a project that opens with some says so once. The
//! wording is `zonus_app_core::missing_devices`; the stand-ins are the engine's.

use zonus_app_core::commands;
use zonus_app_core::missing_devices::{
    DeviceChoice, MissingDevice, Notice, ReportChoice, device_notice, export_warning, is_zfx,
    report,
};
use zonus_box::Uuid;
use zonus_ui_winit::{Alert, AlertLevel};

use super::super::{Host, ZonusApp};

/// The engine's stand-ins as the notices need them: (device box, track, what it says).
fn stand_ins(app: &mut ZonusApp) -> Vec<(Uuid, Uuid, MissingDevice)> {
    let Some(set) = app.audio.handle.devices_mut() else {
        return Vec::new();
    };
    set.missing()
        .into_iter()
        .map(|m| {
            let d = MissingDevice {
                name: m.name,
                identifier: m.identifier,
                vendor: m.vendor,
                track_name: m.track_name,
                hosted: m.hosted,
                kept_state_bytes: m.kept_state_bytes,
            };
            (m.device_box, m.track, d)
        })
        .collect()
}

/// The notice shown in the app's own dialog; `then` gets the meaning of the button pressed (None
/// when it was dismissed).
fn ask<C: Copy + 'static>(
    app: &mut ZonusApp,
    host: &mut dyn Host,
    level: AlertLevel,
    n: &Notice<C>,
    then: impl FnOnce(&mut ZonusApp, &mut dyn Host, Option<C>) + 'static,
) {
    let alert = (n.buttons.iter()).fold(Alert::new(level, &n.title, &n.text), |a, (l, _)| {
        a.button(l)
    });
    let choices: Vec<C> = n.buttons.iter().map(|(_, c)| *c).collect();
    app.ask_then(host, alert, move |app, host, i| {
        then(app, host, i.and_then(|i| choices.get(i).copied()));
    });
}

impl ZonusApp {
    /// When `device` is a stand-in, its notice in place of its editor; whether it was one.
    pub(crate) fn show_missing_device(&mut self, host: &mut dyn Host, device: Uuid) -> bool {
        let Some((_, track, d)) = stand_ins(self).into_iter().find(|(b, ..)| *b == device) else {
            return false;
        };
        let mut notice = device_notice(&d);
        if is_zfx(&d) {
            self.append_bundle_failures(&mut notice.text);
        }
        ask(
            self,
            host,
            AlertLevel::Info,
            &notice,
            move |app, host, c| match c {
                Some(DeviceChoice::Remove) => {
                    app.session.project.remove_effect(track, device);
                    app.fx_edited(host.ui());
                }
                Some(DeviceChoice::Scan) => {
                    app.plugin_command(host, commands::SCAN_PLUGINS);
                }
                Some(DeviceChoice::Close) | None => {}
            },
        );
        true
    }

    /// A project that opened with stand-ins says so, once (C++ `reportMissingDevices`, after the
    /// missing media).
    pub(crate) fn report_missing_devices(&mut self, host: &mut dyn Host) {
        let missing: Vec<MissingDevice> = stand_ins(self).into_iter().map(|(.., d)| d).collect();
        let Some(mut n) = report(&missing) else {
            return;
        };
        if missing.iter().any(is_zfx) {
            self.append_bundle_failures(&mut n.text);
        }
        ask(self, host, AlertLevel::Warning, &n, |app, host, c| {
            if c == Some(ReportChoice::Scan) {
                app.plugin_command(host, commands::SCAN_PLUGINS);
            }
        });
    }

    fn append_bundle_failures(&self, text: &mut String) {
        let failures = self.audio.bundle_failures();
        if !failures.is_empty() {
            text.push_str("\n\n");
            text.push_str(&failures.join("\n"));
        }
    }

    /// The export destination is requested only after the user accepts missing effects.
    pub(crate) fn confirm_export_devices(
        &mut self,
        host: &mut dyn Host,
        then: impl FnOnce(&mut ZonusApp, &mut dyn Host, bool) + 'static,
    ) {
        let missing: Vec<_> = stand_ins(self).into_iter().map(|(.., d)| d).collect();
        let Some(text) = export_warning(&missing) else {
            then(self, host, true);
            return;
        };
        let alert = Alert::new(AlertLevel::Warning, "Export with missing devices", text)
            .button("Cancel")
            .button("Export Anyway");
        self.ask_then(host, alert, move |app, host, answer| {
            then(app, host, answer == Some(1));
        });
    }
}
