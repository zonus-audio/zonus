//! Add Command's picker (lane I, P6 step 9; the C++ `CommandPicker`), shared by every Settings tab
//! that lists commands: it opens under the button, over the commands that tab may add, and each
//! pick goes to the tab that opened it. One is open at a time.

use zonus_app_core::command_list::{CommandPicker, ListEdit, picker_entries};
use zonus_app_core::commands::{CommandId, NameContext};
use zonus_app_core::surface_page::Surface;
use zonus_app_ui::command_picker_view::{CommandPickerView, PickerAction};
use zonus_ui::{Action, WidgetId};

use crate::gui::{Host, ZonusApp};

/// The tab a picker adds to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PickTarget {
    Macros,
    Surface(Surface),
    Toolbar,
    /// The selected mapping's command, in Settings > MIDI Control.
    MidiControl,
}

pub(crate) struct OpenPicker {
    view: CommandPickerView,
    picker: CommandPicker,
    target: PickTarget,
}

impl ZonusApp {
    /// A command's name as the lists show it (None: one this build does not know).
    pub(crate) fn command_label(&self) -> impl Fn(CommandId) -> Option<String> + '_ {
        let ctx = NameContext::default();
        move |id| self.model.command_name(id, &ctx).map(|n| n.0)
    }

    /// The open picker closed, as when its button's page is made again.
    pub(crate) fn close_picker(&mut self, ui: &mut zonus_ui::Ui) {
        if let Some(p) = self.settings_ui.picker.take() {
            ui.close_popup(p.view.popup);
        }
    }

    /// Add Command's picker under `anchor`, over the commands `can_add` allows, adding to `target`.
    pub(crate) fn open_picker(
        &mut self,
        host: &mut dyn Host,
        anchor: WidgetId,
        target: PickTarget,
        can_add: &dyn Fn(CommandId) -> bool,
    ) {
        if self.settings_ui.picker.is_some() {
            return;
        }
        let entries = picker_entries(&self.model, &NameContext::default(), can_add);
        let picker = CommandPicker::new(entries);
        let rect = host.ui().rect(anchor).unwrap_or_default();
        if let Some(view) = CommandPickerView::open(host.ui(), anchor, rect, &picker) {
            self.settings_ui.picker = Some(OpenPicker {
                view,
                picker,
                target,
            });
        }
    }

    /// An action of the open picker; false for anyone else's.
    pub(crate) fn picker_action(&mut self, host: &mut dyn Host, action: &Action) -> bool {
        let Some(OpenPicker {
            view,
            picker,
            target,
        }) = &mut self.settings_ui.picker
        else {
            return false;
        };
        if !view.owns(action) {
            return false;
        }
        let target = *target;
        let pick = match view.on_action(action) {
            Some(PickerAction::Query(text)) => {
                picker.set_query(&text);
                view.show(host.ui(), picker);
                None
            }
            // The field stays, its text selected for the next query.
            Some(PickerAction::Enter) => picker.pick(None),
            Some(PickerAction::Step(d)) => {
                picker.step(d);
                view.show(host.ui(), picker);
                None
            }
            Some(PickerAction::Pick(r)) => picker.pick(Some(r)),
            Some(PickerAction::Close) => {
                self.close_picker(host.ui());
                None
            }
            None => None,
        };
        if let Some(id) = pick {
            match target {
                PickTarget::Macros => self.macro_picked(host.ui(), id),
                PickTarget::Surface(s) => self.surface_edit(host.ui(), s, ListEdit::AddCommand(id)),
                PickTarget::Toolbar => self.toolbar_edit(host, ListEdit::AddCommand(id)),
                PickTarget::MidiControl => self.surface_command_picked(host.ui(), id),
            }
        }
        true
    }
}
