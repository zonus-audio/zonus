//! The Audio Settings window (C++ `MainComponent::openAudioSettings`): the Devices tab and the
//! Channels & Busses tab, 640 x 520.

use zonus_ui::taffy::prelude::*;
use zonus_ui::{Action, Tabs, Ui, WidgetId};

use crate::arrangement::grow;
use crate::audio_devices_view::{DevicesAction, DevicesShown, DevicesView};
use crate::channel_busses_view::{BussesAction, BussesShown, BussesView};
use crate::settings_theme::page_ground;

pub const SIZE: (f32, f32) = (640.0, 520.0);
pub const TITLE: &str = "Audio Settings";

#[derive(Clone, Debug, PartialEq)]
pub enum AudioSettingsAction {
    Devices(DevicesAction),
    Busses(BussesAction),
}

pub struct AudioSettingsView {
    pub devices: DevicesView,
    pub busses: BussesView,
}

impl AudioSettingsView {
    pub fn build(
        ui: &mut Ui,
        root: WidgetId,
        devices: &DevicesShown,
        busses: &BussesShown,
    ) -> Option<Self> {
        ui.set_style(
            root,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                ..Style::DEFAULT
            },
        );
        let tabs = ui.add_child_styled(
            root,
            Tabs::new(&["Devices", "Channels & Busses"], 0),
            grow(),
        )?;
        let page = ui.add_child(tabs, page_ground())?;
        let devices = DevicesView::build(ui, page, devices)?;
        let page = ui.add_child(tabs, page_ground())?;
        let busses = BussesView::build(ui, page, busses)?;
        Some(Self { devices, busses })
    }

    pub fn on_action(&self, action: &Action) -> Option<AudioSettingsAction> {
        if let Some(a) = self.devices.on_action(action) {
            return Some(AudioSettingsAction::Devices(a));
        }
        self.busses
            .on_action(action)
            .map(AudioSettingsAction::Busses)
    }
}
