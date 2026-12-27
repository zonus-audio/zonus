//! The shell view's live state: the menus the app opens over it, and the status, readout, button,
//! play-look, beat and meter values pushed into its widgets. A child module of `shell_view.rs`
//! (split out to keep it under the file-size limit), so it sees the view's private fields.

use super::*;

impl ShellView {
    /// The mixer's read-out field over `rect`, holding `text`.
    pub fn open_mixer_field(&self, ui: &mut Ui, rect: zonus_ui::Rect, text: &str) {
        if let Some(m) = &self.mixer {
            ui.with_widget::<crate::mixer::MixerView, _>(m.view, |w, ctx| {
                w.open_field(ctx, rect, text)
            });
        }
    }

    /// A text prompt in the middle of the window, as a dialog stands (C++ `AlertWindow`); its
    /// answer comes back as `ShellEvent::Prompt` with the id this returns.
    pub fn open_prompt(&self, ui: &mut Ui, prompt: zonus_ui::Prompt) -> Option<WidgetId> {
        let r = ui.rect(self.dock)?;
        let at = zonus_ui::Rect::new(r.x + r.w / 2.0 - 160.0, r.y + r.h / 3.0, 1.0, 1.0);
        ui.open_popup(self.dock, prompt, at, zonus_ui::Placement::At)
    }

    /// The Routing panel's input menu, and list `n`'s add menu.
    pub fn show_routing_menu(
        &self,
        ui: &mut Ui,
        list: Option<usize>,
        rows: &[zonus_app_core::menu_rows::MenuRow],
    ) {
        if let Some(r) = &self.routing {
            match list {
                Some(n) => r.show_list_menu(ui, n, rows, &self.menu_icons),
                None => r.show_input_menu(ui, rows, &self.menu_icons),
            }
        }
    }

    /// The piano roll's grid menu `rows` at its point (x, y).
    pub fn show_roll_menu(
        &self,
        ui: &mut Ui,
        rows: &[zonus_app_core::menu_rows::MenuRow],
        x: f32,
        y: f32,
    ) {
        if let Some(r) = &self.piano_roll {
            r.show_menu_at(ui, rows, x, y, &self.menu_icons);
        }
    }

    /// The piano roll's lane picker's menu `rows`, under it.
    pub fn show_roll_lane_menu(&self, ui: &mut Ui, rows: &[zonus_app_core::menu_rows::MenuRow]) {
        if let Some(r) = &self.piano_roll {
            r.show_lane_menu(ui, rows, &self.menu_icons);
        }
    }

    /// The routing matrix's menu `rows` at its grid's point (x, y).
    pub fn show_matrix_menu(
        &self,
        ui: &mut Ui,
        rows: &[zonus_app_core::menu_rows::MenuRow],
        x: f32,
        y: f32,
    ) {
        if let Some(m) = &self.matrix {
            m.show_menu(ui, rows, zonus_ui::Point::new(x, y), &self.menu_icons);
        }
    }

    /// The mixer's menu at its point (x, y).
    pub fn show_mixer_menu(
        &self,
        ui: &mut Ui,
        rows: &[zonus_app_core::menu_rows::MenuRow],
        x: f32,
        y: f32,
    ) {
        if let Some(m) = &self.mixer {
            ui.with_widget::<crate::mixer::MixerView, _>(m.view, |w, ctx| {
                w.show_menu(ctx, rows, zonus_ui::Point::new(x, y), &self.menu_icons)
            });
        }
    }

    /// The mixer's strips, as the app has them now.
    /// The mixer's mini graphs' pictures (`MixerPanel::set_minis`).
    pub fn set_mixer_minis(
        &self,
        ui: &mut Ui,
        wants: &[crate::mixer_minis::MiniWant],
        render: &mut dyn FnMut(zonus_app_core::arrangement::Uuid, u32, u32) -> Option<Vec<u8>>,
    ) {
        if let Some(m) = &self.mixer {
            m.set_minis(ui, wants, render);
        }
    }

    pub fn show_mixer(
        &self,
        ui: &mut Ui,
        scene: zonus_app_core::mixer::MixerScene,
        mixer: &zonus_app_core::mixer::Mixer,
    ) {
        if let Some(m) = &self.mixer {
            m.show(ui, scene, mixer);
        }
    }

    /// What the status bar says (`status_bar::StatusScene`); the main window's only.
    pub fn set_status(&self, ui: &mut Ui, scene: &zonus_app_core::status_bar::StatusScene) {
        if let Some(s) = self.status {
            let scene = scene.clone();
            ui.with_widget::<crate::status_bar_view::StatusBarView, _>(s, |b, ctx| {
                b.set_scene(ctx, scene)
            });
        }
    }

    /// The status bar's widget, in the main window.
    pub fn status_bar(&self) -> Option<WidgetId> {
        self.status
    }

    /// The live controls' texts: `text` answers a widget id (None leaves it as it is). A label is
    /// touched only when its text changed, so a still transport repaints nothing.
    pub fn set_readouts(&mut self, ui: &mut Ui, text: &dyn Fn(&str) -> Option<String>) {
        for (label, widget, shown) in &mut self.readouts {
            if let Some(t) = text(widget)
                && t != *shown
            {
                *shown = t.clone();
                ui.with_widget::<Label, _>(*label, |l, ctx| l.set_text(ctx, t));
            }
        }
    }

    /// Every toolbar button lit while its command is on, in that command's colour (C++
    /// `ToolbarStrip::refreshFromCommands` with `commandOnColour`); `ticked` says which are. One
    /// whose command cannot run now (`enabled`) is dimmed and takes no press.
    pub fn set_button_states(
        &self,
        ui: &mut Ui,
        ticked: &dyn Fn(CommandId) -> Option<bool>,
        enabled: &dyn Fn(CommandId) -> bool,
    ) {
        for (w, id) in &self.buttons {
            let on = enabled(*id);
            ui.with_widget::<zonus_ui::Button, _>(*w, |b, ctx| b.set_enabled(ctx, on));
            // Play has three states, not two: `set_play_look`.
            if *id == zonus_app_core::commands::TRANSPORT_PLAY_STOP {
                continue;
            }
            let face = (ticked(*id) == Some(true))
                .then(|| crate::toolbar::command_on_token(*id).to_string());
            ui.with_widget::<zonus_ui::Button, _>(*w, |b, ctx| b.set_face_token(ctx, face));
        }
    }

    /// Every toolbar button's badge on its icon (`commands::badge`: Count-In's bar count; C++
    /// `ToolbarStrip::refreshFromCommands` with `commandBadge`). A text-only button shows none.
    pub fn set_button_badges(&self, ui: &mut Ui, badge: &dyn Fn(CommandId) -> String) {
        for (w, id) in &self.buttons {
            let b = badge(*id);
            ui.with_widget::<zonus_ui::Button, _>(*w, |w, ctx| w.set_badge(ctx, b));
        }
    }

    /// Every Play button as the transport has it (`transport_pulse::PlayLook`): lit while it rolls
    /// or is held, drawn as Pause while it rolls, its glyph vanishing into the face on the paused
    /// pulse's off phase (under the pointer it shows: the token's `:hovered` colour).
    pub fn set_play_look(&mut self, ui: &mut Ui, look: zonus_app_core::transport_pulse::PlayLook) {
        use crate::theme::tokens as t;
        let key = if look.pause_icon {
            crate::toolbar::PAUSE_ICON
        } else {
            "svg:play"
        };
        let icon = self.icons.image(ui, key);
        for (w, id) in &self.buttons {
            if *id != zonus_app_core::commands::TRANSPORT_PLAY_STOP {
                continue;
            }
            let face = look.lit.then(|| t::TRANSPORT_PLAY.to_string());
            let ink = look.glyph_hidden.then(|| t::TRANSPORT_PULSE.to_string());
            let swaps = self.plays.contains(w);
            ui.with_widget::<zonus_ui::Button, _>(*w, |b, ctx| {
                b.set_face_token(ctx, face);
                b.set_ink_token(ctx, ink);
                if swaps {
                    b.set_icon(ctx, icon);
                }
            });
        }
    }

    /// The beat indicators' cells (`beat_indicator_cells`).
    pub fn set_beat(&self, ui: &mut Ui, cells: &[zonus_app_core::beat_indicator::BeatCell]) {
        for (w, id, _) in &self.readouts {
            if id == "transport.beat" {
                let cells = cells.to_vec();
                ui.with_widget::<crate::toolbar_widgets::BeatIndicator, _>(*w, |b, ctx| {
                    b.set_cells(ctx, cells)
                });
            }
        }
    }

    /// The IN and OUT meters' bars: channels 1/2 of the input and the output, linear.
    pub fn set_meters(&self, ui: &mut Ui, input: [f32; 2], output: [f32; 2]) {
        for (w, id, _) in &self.readouts {
            let levels = match id.as_str() {
                "transport.meterIn" => input,
                "transport.meterOut" => output,
                _ => continue,
            };
            ui.with_widget::<crate::toolbar_widgets::ToolbarMeter, _>(*w, |m, ctx| {
                m.set_levels(ctx, levels)
            });
        }
    }
}
