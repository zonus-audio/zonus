//! A plug-in with no editor of its own, its parameters shown in its window (`zonus_app_core::generic_params`), read from the running
//! instance; a drag heard at once (`set_param_live`), the release kept in the box, one undo step.

use zonus_app_core::generic_params::{ParamRow, param_rows};
use zonus_app_ui::generic_params_view::{GenericParamAction, GenericParamsView};
use zonus_box::Uuid;
use zonus_ui::Ui;

use super::super::ZonusApp;

impl ZonusApp {
    /// The running device's parameters as rows; empty when it has none, or is not playing.
    fn generic_rows(&mut self, device: Uuid) -> Vec<ParamRow> {
        let Some(mut set) = self.audio.handle.devices_mut() else {
            return Vec::new();
        };
        let Some(d) = set.get_mut(device) else {
            return Vec::new();
        };
        let params = d.params().to_vec();
        let Some(i) = d.instance_mut() else {
            return Vec::new();
        };
        let i = &*i;
        param_rows(&params, &|p| i.param_value(p.id), &|p, v| {
            i.format_param(p.id, v)
        })
    }

    /// `device`'s window shows its parameters, when its plug-in has no editor and no view of its
    /// own but has parameters -- or, `instead_of_editor`, when its editor could not be shown (no
    /// native view on this platform yet, or the editor would not open); whether it does.
    pub(super) fn open_generic_params(
        &mut self,
        ui: &mut Ui,
        device: Uuid,
        instead_of_editor: bool,
    ) -> bool {
        let editorless = instead_of_editor
            || self.audio.handle.devices_mut().is_some_and(|mut set| {
                set.get_mut(device)
                    .and_then(|d| d.instance_mut())
                    .is_some_and(|i| i.editor().is_none() && i.software_view().is_none())
            });
        let rows = if editorless {
            self.generic_rows(device)
        } else {
            Vec::new()
        };
        let Some(panel) = self
            .fx
            .devices
            .views
            .get(&device)
            .filter(|_| !rows.is_empty())
        else {
            return false;
        };
        panel.use_generic_params(ui, true);
        let place = panel.generic();
        if !self.fx.devices.generic.contains_key(&device)
            && let Some(view) = GenericParamsView::build(ui, place)
        {
            self.fx.devices.generic.insert(device, view);
        }
        if let Some(view) = self.fx.devices.generic.get_mut(&device) {
            view.show(ui, &rows);
        }
        self.fx.devices.notes.insert(device, String::new());
        true
    }

    /// Its window gone: its rows with it.
    pub(super) fn close_generic_params(&mut self, device: Uuid) {
        self.fx.devices.generic.remove(&device);
    }

    /// A parameter row's drag or release; whether `action` was one.
    pub(super) fn generic_param_action(&mut self, ui: &mut Ui, action: &zonus_ui::Action) -> bool {
        let found = (self.fx.devices.generic.iter())
            .find_map(|(d, v)| v.on_action(action).map(|a| (*d, a)));
        let Some((device, a)) = found else {
            return false;
        };
        match a {
            GenericParamAction::Live { key, value } => {
                self.audio
                    .handle
                    .running_devices()
                    .set_param_live(device, &key, value);
            }
            GenericParamAction::Commit { key, value } => {
                self.session
                    .project
                    .set_effect_param(device, &key, value as f32);
                self.fx_edited(ui);
            }
        }
        // The plug-in's text for the value it now has.
        let rows = self.generic_rows(device);
        if let Some(view) = self.fx.devices.generic.get_mut(&device) {
            view.show(ui, &rows);
        }
        true
    }
}
