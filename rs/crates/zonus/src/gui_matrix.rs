//! The routing matrix panel's wiring (the C++ `SendMatrixView` in `MainComponent`): its edits come
//! from `zonus_app_core::send_matrix_edit`, a moving level or pan is heard through the engine's live
//! sends while it moves and written once on the release (or once the wheel rests), a typed level
//! goes through the panel's field, and a typed channel range -- the matrix's or the OUT pad's
//! "Range…" -- through a prompt (C++ `promptChannelRange`).

use zonus_app_core::send_matrix_edit::{
    Choice, Live, MatrixEdit, MenuFor, Press, Release, SendRef,
};
use zonus_app_ui::name_field::NameAction;
use zonus_app_ui::send_matrix_view::{MatrixAction, MatrixEvent};
use zonus_ui::Ui;

use super::ZonusApp;

/// What the field over the matrix is typing.
#[derive(Clone, Debug)]
enum Typing {
    Level(SendRef),
}

/// What a range prompt is asking for.
#[derive(Clone, Debug)]
pub(crate) enum RangeFor {
    /// The parent feed of a track (its OUT pad's "Range…").
    Parent(zonus_box::Uuid),
    /// A matrix menu's route.
    Matrix(MenuFor),
    /// A send list's channel cell: its send and route.
    Send(
        zonus_app_core::channel_routes::SendRef,
        zonus_app_core::route_menu::Route,
    ),
}

/// The routing views' own state beside the project: the matrix's, and the Routing panel's model
/// (`gui_routing`).
#[derive(Default)]
pub(crate) struct RoutingViews {
    pub(crate) edit: MatrixEdit,
    /// The menu open, and where it opened (a typed range's field opens there).
    pub(crate) menu: Option<(MenuFor, f32, f32)>,
    typing: Option<Typing>,
    /// The Routing panel as last shown, and the width its lists fill.
    pub(crate) panel: zonus_app_core::routing_panel::RoutingPanel,
    pub(crate) panel_width: Option<i32>,
    /// The range prompt open, and what it asks for.
    pub(crate) prompt: Option<(zonus_ui::WidgetId, RangeFor)>,
}

impl ZonusApp {
    /// The rows and columns again, from the project and its output busses.
    pub(crate) fn refresh_matrix(&mut self, ui: &mut Ui) {
        let busses: Vec<(String, i32)> = self
            .session
            .project
            .output_bus_layout()
            .iter()
            .map(|b| (b.name.clone(), b.width))
            .collect();
        self.routing_views
            .edit
            .refresh(&self.session.project, &busses);
        let lost = self.matrix_lost();
        self.routing_views.edit.set_lost(lost);
        self.show_matrix(ui);
    }

    /// The matrix as it is now, a moving level included.
    fn show_matrix(&self, ui: &mut Ui) {
        let Some(i) = self.main_view() else {
            return;
        };
        let Some(panel) = self.views[i].1.matrix.as_ref() else {
            return;
        };
        let scene = zonus_app_core::send_matrix_scene::scene(
            &self.routing_views.edit,
            &self.session.project,
        );
        panel.show(ui, scene);
    }

    /// A value heard now, before it is written.
    fn hear_matrix(&self, live: Live) {
        let h = &self.audio.handle;
        match live {
            Live::Gain(r, g) if r.hw => h.set_hw_send_gain_live(r.track, r.index, g),
            Live::Gain(r, g) => h.set_send_gain_live(r.track, r.index, g),
            Live::Pan(r, v) if r.hw => h.set_hw_send_pan_live(r.track, r.index, v),
            Live::Pan(r, v) => h.set_send_pan_live(r.track, r.index, v),
        };
    }

    pub(crate) fn matrix_event(&mut self, ui: &mut Ui, e: MatrixEvent) {
        match e {
            MatrixEvent::Pointer(a) => self.matrix_pointer(ui, a),
            MatrixEvent::Field(n) => self.matrix_field(ui, n),
        }
    }

    fn matrix_pointer(&mut self, ui: &mut Ui, a: MatrixAction) {
        let resets = matches!(a, MatrixAction::Press { mods, .. }
            if self.held(mods).is(zonus_app_core::keymap_defaults::role::VALUE_RESET));
        let p = &mut self.session.project;
        match a {
            MatrixAction::Press {
                x,
                y,
                clicks,
                context,
                ..
            } => {
                let (xi, yi) = (x.round() as i32, y.round() as i32);
                // `value.reset` held, or a knob's second click: back to its default.
                let reset = resets || clicks >= 2;
                match self.routing_views.edit.press(p, xi, yi, reset, context) {
                    Press::Nothing => {}
                    Press::Edited => self.after_send_edit(ui),
                    Press::Unfolded => self.show_matrix(ui),
                    Press::Menu(rows, what) => {
                        self.routing_views.menu = Some((what, x, y));
                        if let Some(i) = self.main_view() {
                            self.views[i].1.show_matrix_menu(ui, &rows, x, y);
                        }
                    }
                }
            }
            MatrixAction::Drag { x, y } => {
                let (xi, yi) = (x.round() as i32, y.round() as i32);
                if let Some(live) = self.routing_views.edit.drag_to(xi, yi) {
                    self.hear_matrix(live);
                    self.show_matrix(ui);
                }
            }
            MatrixAction::Release => match self.routing_views.edit.release(p) {
                Release::Committed => self.after_send_edit(ui),
                Release::TypeLevel(rect, r, text) => {
                    self.routing_views.typing = Some(Typing::Level(r));
                    let rect = zonus_ui::Rect::new(
                        rect.x as f32,
                        rect.y as f32,
                        rect.w as f32,
                        rect.h as f32,
                    );
                    self.open_matrix_field(ui, rect, &text);
                }
                Release::Nothing => self.show_matrix(ui),
            },
            MatrixAction::Wheel { x, y, delta } => {
                let (xi, yi) = (x.round() as i32, y.round() as i32);
                if let Some(live) = self.routing_views.edit.wheel(p, xi, yi, delta) {
                    self.hear_matrix(live);
                    self.show_matrix(ui);
                }
            }
            MatrixAction::Hover { x, y } => {
                let tip = self.routing_views.edit.tooltip_at(
                    &self.session.project,
                    x.round() as i32,
                    y.round() as i32,
                );
                if let Some(panel) = self
                    .main_view()
                    .and_then(|i| self.views[i].1.matrix.as_ref())
                {
                    panel.set_tip(ui, tip);
                }
            }
            MatrixAction::WheelDone => {
                if self.routing_views.edit.commit_wheel(p) {
                    self.after_send_edit(ui);
                }
            }
            MatrixAction::Menu(id) => {
                let Some((what, _, _)) = self.routing_views.menu.take() else {
                    return;
                };
                match self.routing_views.edit.menu_choice(p, &what, id) {
                    Choice::Edited => self.after_send_edit(ui),
                    Choice::TypeRange => self.ask_range(ui, RangeFor::Matrix(what), None),
                    Choice::Nothing => {}
                }
            }
        }
    }

    fn open_matrix_field(&self, ui: &mut Ui, rect: zonus_ui::Rect, text: &str) {
        if let Some(panel) = self
            .main_view()
            .and_then(|i| self.views[i].1.matrix.as_ref())
        {
            panel.open_field(ui, rect, text);
        }
    }

    fn matrix_field(&mut self, ui: &mut Ui, n: NameAction) {
        let (Some(typing), NameAction::Committed(text)) = (self.routing_views.typing.take(), n)
        else {
            return;
        };
        let p = &mut self.session.project;
        let edited = match typing {
            Typing::Level(r) => MatrixEdit::type_level(p, r, &text),
        };
        if edited {
            self.after_send_edit(ui);
        }
    }
}

impl ZonusApp {
    /// What only the running tracks know about where `track`'s channels go
    /// (`channel_routes::RouteFacts`): its clips' widths, its input's, its hardware sends' outputs,
    /// and the width of the bus the master leaves on.
    pub(crate) fn route_facts(
        &self,
        track: zonus_box::Uuid,
    ) -> zonus_app_core::channel_routes::RouteFacts {
        let infos = self.audio.handle.track_infos();
        let info = infos.iter().find(|t| t.box_id == track);
        let bus = zonus_app_core::audio_routing::effective_master_output_bus(
            &self.session.project,
            &self.audio_settings,
        );
        let width = self.audio_settings.resolve_output_bus_channels(&bus).len() as i32;
        zonus_app_core::channel_routes::RouteFacts {
            clip_outputs: info.map(|t| t.clip_outputs.clone()).unwrap_or_default(),
            input_count: info.map_or(0, |t| t.params.input_count()),
            hw_send_outputs: info.map(|t| t.hw_send_outputs.clone()).unwrap_or_default(),
            master_bus_width: if width > 0 { width } else { 2 },
        }
    }

    /// Every track's lost channels, for the matrix's row markers.
    fn matrix_lost(&self) -> Vec<(zonus_box::Uuid, i32)> {
        (self.lost_all().into_iter())
            .map(|(t, l)| (t, l.total()))
            .collect()
    }
}

impl ZonusApp {
    /// A prompt for the channels `what` takes: what it takes now in the field, or, after a refused
    /// answer, the answer and why it was refused.
    pub(crate) fn ask_range(&mut self, ui: &mut Ui, what: RangeFor, refused: Option<&str>) {
        use zonus_app_core::channel_picks::{range_prompt, range_refusal};
        let p = &self.session.project;
        let route = match &what {
            RangeFor::Parent(t) => {
                zonus_app_core::channel_routes::parent_route(p, *t, &p.track_name(*t))
            }
            RangeFor::Matrix(MenuFor::Parent { route, .. }) | RangeFor::Send(_, route) => {
                route.clone()
            }
            RangeFor::Matrix(MenuFor::Cell { sends }) => match sends.first() {
                Some((_, r)) => r.clone(),
                None => return,
            },
        };
        let (message, text) = range_prompt(route.pick, route.src_width);
        let (message, text) = match refused {
            Some(t) => (range_refusal(t, route.src_width), t.to_string()),
            None => (message, text),
        };
        let prompt =
            zonus_ui::Prompt::new(format!("Channels from {}", route.from_name), message, text);
        let Some(i) = self.main_view() else {
            return;
        };
        if let Some(id) = self.views[i].1.open_prompt(ui, prompt) {
            self.routing_views.prompt = Some((id, what));
        }
    }

    /// A prompt answered: a range typed is applied, one undo step; one that is no range of the
    /// channels is refused, said, and asked again; a cancel changes nothing.
    pub(crate) fn prompt_answer(
        &mut self,
        ui: &mut Ui,
        id: zonus_ui::WidgetId,
        a: zonus_ui::PromptAction,
    ) {
        let Some((_, what)) = self.routing_views.prompt.take().filter(|(p, _)| *p == id) else {
            return;
        };
        let zonus_ui::PromptAction::Committed(text) = a else {
            return;
        };
        let p = &mut self.session.project;
        let applied = match &what {
            RangeFor::Parent(t) => zonus_app_core::routing_menus::typed_parent_range(p, *t, &text),
            RangeFor::Matrix(m) => self.routing_views.edit.typed_range(p, m, &text),
            RangeFor::Send(r, route) => {
                zonus_app_core::channel_routes::typed_send_range(p, *r, route, &text)
            }
        };
        if applied {
            if let Err(e) = self.adopt_engine() {
                eprintln!("zonus: {e}");
            }
            self.refresh_arrangement(ui);
            self.refresh_open_send_list(ui);
        } else {
            self.ask_range(ui, what, Some(&text));
        }
    }
}
