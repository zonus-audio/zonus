//! Questions in the app's own dialog (the person's choice over the system's): asked, and their
//! answer handled when it comes, as a `DialogAction` from the dialog -- the toolkit draws the
//! dialog, so nothing can wait for it. What to do with the answer is kept beside the dialog.

use zonus_ui::{Action, DialogAction, WidgetId, WindowKey};
use zonus_ui_winit::Alert;

use super::host::answer_of;
use super::{Host, ZonusApp};

/// What a question does with its answer (the alert's button index, None when dismissed).
pub(crate) type Then = Box<dyn FnOnce(&mut ZonusApp, &mut dyn Host, Option<usize>)>;

impl ZonusApp {
    /// `alert` asked in the app's own dialog; `then` gets its answer when it comes -- at once,
    /// dismissed, when there is no window to ask in.
    pub(crate) fn ask_then(
        &mut self,
        host: &mut dyn Host,
        alert: Alert,
        then: impl FnOnce(&mut ZonusApp, &mut dyn Host, Option<usize>) + 'static,
    ) {
        let main = self.main_window();
        self.ask_in(host, main, alert, then);
    }

    /// `alert` asked in window `win` (a settings window asks over itself, not behind it in the
    /// main one), as `ask_then`.
    pub(crate) fn ask_in(
        &mut self,
        host: &mut dyn Host,
        win: Option<WindowKey>,
        alert: Alert,
        then: impl FnOnce(&mut ZonusApp, &mut dyn Host, Option<usize>) + 'static,
    ) -> Option<WidgetId> {
        let shown = win.and_then(|w| host.ask(w, &alert));
        match shown {
            Some(id) => self
                .questions
                .push((id, alert.buttons.len(), Box::new(then))),
            None => then(self, host, None),
        }
        shown
    }

    /// An action from one of the dialogs: its question's answer handled. False for any other.
    pub(crate) fn dialog_action(&mut self, host: &mut dyn Host, action: &Action) -> bool {
        let Some(DialogAction::Answered(shown)) = action.get::<DialogAction>() else {
            return false;
        };
        self.question_answered(host, action.source, *shown);
        true
    }

    /// Dialog `id` answered with the button `shown` (left to right), or dismissed.
    pub(crate) fn question_answered(
        &mut self,
        host: &mut dyn Host,
        id: WidgetId,
        shown: Option<usize>,
    ) {
        let Some(i) = self.questions.iter().position(|(d, ..)| *d == id) else {
            return;
        };
        let (_, buttons, then) = self.questions.remove(i);
        then(self, host, answer_of(buttons, shown));
    }
}
