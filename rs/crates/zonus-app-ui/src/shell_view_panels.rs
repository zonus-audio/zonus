//! The shell view's panel registration: every panel the app makes, once, on the dock's shelf.
//! A child module of `shell_view.rs` (split out to keep it under the file-size limit), so it sees
//! the view's private fields.

use super::*;

impl ShellView {
    /// Every panel the app makes, once, on this dock's shelf: the toolkit moves them from there.
    pub(super) fn register_panels(&mut self, ui: &mut Ui, model: &ShellModel, ctx: &NameContext) {
        for id in model.panel_ids() {
            let Some(info) = model.panel_info(&id) else {
                continue;
            };
            let ui_info = PanelInfo {
                title: info.title.clone(),
                closable: info.closable,
                central: info.central,
                bar: info.bar,
            };
            if let Some(tb) = id.strip_prefix(dl::TOOLBAR_PREFIX) {
                if model.toolbar(tb).is_some()
                    && let Some(strip) =
                        ui.add_dock_panel(self.dock, &id, ToolbarStrip::new(tb), ui_info)
                {
                    self.fill_toolbar(ui, strip, model, ctx, tb);
                }
                continue;
            }
            if id == dl::ARRANGEMENT {
                if let Some(panel) = ui.add_dock_panel(
                    self.dock,
                    &id,
                    Container::with_background(tokens::PANEL),
                    ui_info,
                ) {
                    let st = &model.settings;
                    let strips = TimelineStrips {
                        tempo: st.tempo_lane_height.clamp(24, 160) as f32,
                        markers: st.marker_lane_height.clamp(20, 120) as f32,
                        markers_shown: st.marker_lane_visible,
                        header_width: zonus_app_core::header_width::clamped(st.track_header_width)
                            as f32,
                    };
                    self.arrangement = ArrangementPanel::build(ui, panel, &mut self.icons, strips)
                        .map(|mut a| {
                            a.menu_icons = self.menu_icons.clone();
                            a
                        });
                }
                continue;
            }
            if id == dl::FX {
                if let Some(panel) = ui.add_dock_panel(
                    self.dock,
                    &id,
                    Container::with_background(crate::fx_theme::tokens::GROUND),
                    ui_info,
                ) {
                    self.fx = crate::fx_panel::FxPanel::build(ui, panel);
                }
                continue;
            }
            if id == dl::INSPECTOR {
                if let Some(panel) = ui.add_dock_panel(
                    self.dock,
                    &id,
                    Container::with_background(tokens::PANEL),
                    ui_info,
                ) {
                    self.inspector = crate::inspector_view::InspectorView::build(ui, panel);
                }
                continue;
            }
            if id == dl::BROWSER {
                if let Some(panel) = ui.add_dock_panel(
                    self.dock,
                    &id,
                    Container::with_background(tokens::PANEL),
                    ui_info,
                ) {
                    self.browser = crate::browser_view::BrowserPanel::build(ui, panel);
                }
                continue;
            }
            if id == dl::MIXER {
                if let Some(panel) = ui.add_dock_panel(
                    self.dock,
                    &id,
                    Container::with_background(tokens::PANEL),
                    ui_info,
                ) {
                    self.mixer = crate::mixer::MixerPanel::build(ui, panel);
                }
                continue;
            }
            if id == dl::TEMPO_TABLE {
                if let Some(panel) = ui.add_dock_panel(
                    self.dock,
                    &id,
                    Container::with_background(crate::theme::tokens::LANE),
                    ui_info,
                ) {
                    self.tempo_table = crate::tempo_table_view::TempoTablePanel::build(ui, panel);
                }
                continue;
            }
            if id == dl::MIDI_KEYBOARD {
                if let Some(panel) = ui.add_dock_panel(
                    self.dock,
                    &id,
                    Container::with_background(tokens::PANEL),
                    ui_info,
                ) {
                    self.midi_keyboard =
                        crate::midi_keyboard_view::MidiKeyboardPanel::build(ui, panel);
                }
                continue;
            }
            if id == dl::PERFORMANCE {
                if let Some(panel) = ui.add_dock_panel(
                    self.dock,
                    &id,
                    Container::with_background(tokens::PANEL),
                    ui_info,
                ) {
                    self.performance = crate::performance_view::PerformancePanel::build(ui, panel);
                }
                continue;
            }
            if id == dl::EVENT_LIST {
                if let Some(panel) = ui.add_dock_panel(
                    self.dock,
                    &id,
                    Container::with_background(tokens::PANEL),
                    ui_info,
                ) {
                    ui.set_style(panel, column(true));
                    self.event_list = crate::event_list_view::EventListPanel::build(ui, panel);
                }
                continue;
            }
            if id == dl::ROUTING {
                if let Some(panel) = ui.add_dock_panel(
                    self.dock,
                    &id,
                    Container::with_background(crate::theme::tokens::LANE),
                    ui_info,
                ) {
                    self.routing = crate::routing_panel_view::RoutingPanelView::build(ui, panel);
                }
                continue;
            }
            if id == dl::PIANO_ROLL {
                if let Some(panel) = ui.add_dock_panel(
                    self.dock,
                    &id,
                    Container::with_background(tokens::PANEL),
                    ui_info,
                ) {
                    self.piano_roll = crate::piano_roll_view::PianoRollPanel::build(ui, panel);
                }
                continue;
            }
            if id == dl::SEND_MATRIX {
                if let Some(panel) = ui.add_dock_panel(
                    self.dock,
                    &id,
                    Container::with_background(crate::theme::tokens::LANE),
                    ui_info,
                ) {
                    self.matrix = crate::send_matrix_view::MatrixPanel::build(ui, panel);
                }
                continue;
            }
            let centred = Style {
                display: Display::Flex,
                align_items: AlignItems::CENTER,
                justify_content: JustifyContent::CENTER,
                ..Style::DEFAULT
            };
            if let Some(panel) = ui.add_dock_panel(
                self.dock,
                &id,
                Container::with_background(tokens::PANEL),
                ui_info,
            ) {
                ui.set_style(panel, centred);
                ui.add_child(
                    panel,
                    Label::new(format!("{}: comes in {}", info.title, coming_in(&id))),
                );
            }
        }
    }
}
