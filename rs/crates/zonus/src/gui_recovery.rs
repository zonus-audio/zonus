//! Recovery after a crash in the app (docs/crash-recovery-design.md): the open project's unsaved
//! state kept as it is edited (`zonus_app_core::recovery`), what a crash left offered once as the app
//! starts, and File > Recover Unsaved, which lists it until it is saved or discarded.

use std::path::Path;
use std::time::Instant;

use zonus_app_core::recovery::{self, Recovery, RecoveryChoice};
use zonus_app_core::session::Session;
use zonus_model::recovery::{State, remove_entry};
use zonus_ui_winit::{Alert, AlertLevel};

use super::{Host, ZonusApp};

/// How many projects the question at the start names.
const NAMED: usize = 5;

impl ZonusApp {
    /// Keeps the states beside the settings from now on. Without a settings folder there is
    /// nowhere to keep them.
    pub(crate) fn start_recovery(&mut self) {
        let Some(dir) = self.model.dir.clone() else {
            return;
        };
        match Recovery::start(&dir) {
            Ok(r) => self.recovery = Some(r),
            Err(e) => eprintln!("zonus: unsaved work is not kept for recovery: {e}"),
        }
        self.list_recoverable();
    }

    pub(crate) fn list_recoverable(&mut self) {
        self.model.recoverable = self.recovery.as_ref().map_or_else(Vec::new, Recovery::list);
    }

    /// Once an idle turn: the open project's state kept when it is due.
    pub(crate) fn pump_recovery(&mut self, host: &mut dyn Host, now: Instant) -> Option<Instant> {
        let r = self.recovery.as_mut()?;
        let next = r.pump(&self.session, now);
        if let Some(why) = r.take_failure() {
            self.status(
                host.ui(),
                &format!("Unsaved work could not be kept for recovery: {why}"),
            );
        }
        next
    }

    /// As the app starts: work a crash left is offered, once; File > Recover Unsaved keeps it.
    pub(crate) fn offer_recovery(&mut self, host: &mut dyn Host) {
        let Some(r) = self.recovery.as_ref() else {
            return;
        };
        let states = self.model.recoverable.clone();
        let new = r.offer(&states);
        let Some(latest) = new.first().map(|s| (*s).clone()) else {
            return;
        };
        let now = recovery::now_ms();
        let mut rows: Vec<String> = (new.iter().take(NAMED))
            .map(|s| recovery::label(s, now))
            .collect();
        if new.len() > NAMED {
            rows.push(format!("and {} more", new.len() - NAMED));
        }
        let more = if new.len() > 1 {
            "Recover opens the first."
        } else {
            "Recover opens it as it was."
        };
        let text = format!(
            "Zonus ended with unsaved changes in:\n\n{}\n\n{more} Nothing is overwritten until you \
             save, and File > Recover Unsaved keeps the list, with earlier states.",
            rows.join("\n")
        );
        let alert = Alert::new(AlertLevel::Warning, "Recover unsaved work?", text)
            .button("Recover")
            .button("Later");
        self.ask_then(host, alert, move |app, host, answer| {
            if answer == Some(0) {
                app.confirm_save_then(host, move |app, host| app.recover(host, latest));
            }
        });
    }

    /// File > Recover Unsaved.
    pub(crate) fn recovery_choice(&mut self, host: &mut dyn Host, choice: RecoveryChoice) {
        match choice {
            RecoveryChoice::Open(i) => {
                if let Some(state) = self.model.recoverable.get(i).cloned() {
                    self.confirm_save_then(host, move |app, host| app.recover(host, state));
                }
            }
            RecoveryChoice::DiscardAll => {
                let states = self.model.recoverable.clone();
                let n = recovery::newest_of_each(&states).len();
                let alert = Alert::new(
                    AlertLevel::Warning,
                    "Discard unsaved work?",
                    format!(
                        "The unsaved states of {n} project{} are deleted, with the audio of any \
                         never saved. This cannot be undone.",
                        if n == 1 { "" } else { "s" }
                    ),
                )
                .button("Discard")
                .button("Keep");
                self.ask_then(host, alert, move |app, _, answer| {
                    if answer == Some(0) {
                        for s in recovery::newest_of_each(&states) {
                            remove_entry(s.entry());
                        }
                        app.list_recoverable();
                    }
                });
            }
        }
    }

    /// `state` opened as the project, unsaved.
    fn recover(&mut self, host: &mut dyn Host, state: State) {
        self.audio.transport().stop();
        let opened = match Session::recover(&state) {
            Ok(s) => s,
            Err(e) => {
                let alert = Alert::new(AlertLevel::Warning, "Recovery failed", e);
                if let Some(w) = self.main_window() {
                    host.alert(w, &alert);
                }
                return;
            }
        };
        let folder = opened.opened_from().map(Path::to_path_buf);
        if let Err(e) = self.adopt_opened(opened, folder.as_deref()) {
            self.status(host.ui(), &e);
        }
        if let Some(r) = self.recovery.as_mut() {
            r.opened_from(state, &self.session);
        }
        self.list_recoverable();
        self.after_open(host);
        let name = self.session.name();
        self.status(host.ui(), &format!("Recovered {name}: save it to keep it"));
    }

    /// Before a save to `folder` (an archive's: its working dir): media only a state kept for
    /// recovery names is not swept out of it.
    pub(crate) fn guard_recoverable_media(&mut self, folder: Option<&Path>) {
        let media = folder.map(zonus_model::bundle::media_dir_in);
        let needed = (self.recovery.as_ref().zip(media)).is_some_and(|(r, m)| r.needs(&m));
        self.session.project.keep_unreferenced_media(needed);
    }

    /// The project was written: its states go.
    pub(crate) fn recovery_saved(&mut self) {
        let Some(r) = self.recovery.as_mut() else {
            return;
        };
        r.saved();
        let keep = self.session.working_dir().is_some_and(|d| r.needs(d));
        self.session.keep_working_dir(keep);
        self.list_recoverable();
    }

    /// Another project took the open one's place.
    pub(crate) fn recovery_closed(&mut self) {
        if let Some(r) = self.recovery.as_mut() {
            r.closed();
        }
        self.list_recoverable();
    }
}
