//! The Routing panel's view (the C++ `RoutingPanel` component): the title, the input button, the
//! master / parent feed's checkbox, and the three send lists (`send_list::SendListPopup`, the S/R
//! pad's own list) under their captions, in a scroll view. It shows
//! `zonus_app_core::routing_panel::RoutingPanel` and reports what was pressed; the edits are the
//! app's.

use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, ButtonAction, CheckAction, CheckState, Checkbox, Container, EventCtx, Label, PaintCtx,
    Point, Rect, ScrollView, Ui, Widget, WidgetId, WidgetState,
};

use crate::arrangement_strips::ArrangementAction;
use crate::send_list::{SendListEvent, SendListPopup};
use crate::theme::tokens as t;

/// What the panel reports.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RoutingAction {
    /// The input button: its menu opens under it.
    Input,
    /// An item of the input menu.
    InputMenu(u32),
    /// The feed's checkbox, as it now stands.
    Feed(bool),
    /// List `n` (sends, receives, hardware outputs) reported this.
    List(usize, SendListEvent),
}

/// The panel's root: it lays its children out by their styles and turns what they report into
/// `RoutingAction`s, so a list's or a menu's report never reaches anyone else.
struct Root {
    input: Option<WidgetId>,
    feed: Option<WidgetId>,
    lists: Vec<WidgetId>,
}

impl Widget for Root {
    fn layout_with_taffy(&self) -> bool {
        true
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &Action) -> bool {
        let report = if Some(action.source) == self.input && action.get::<ButtonAction>().is_some()
        {
            RoutingAction::Input
        } else if Some(action.source) == self.feed {
            match action.get::<CheckAction>() {
                Some(CheckAction::Changed(s)) => RoutingAction::Feed(*s == CheckState::On),
                None => return false,
            }
        } else if let Some(i) = self.lists.iter().position(|l| *l == action.source) {
            match action.get::<ArrangementAction>() {
                Some(ArrangementAction::SendList(e)) => RoutingAction::List(i, *e),
                _ => return false,
            }
        } else if let Some(id) = crate::context_menu::chosen(action) {
            RoutingAction::InputMenu(id)
        } else {
            return false;
        };
        ctx.submit(report);
        true
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let size = ctx.size();
        let lane = ctx.colour(t::LANE, WidgetState::default());
        ctx.fill(Rect::new(0.0, 0.0, size.w, size.h), lane);
        let edge = ctx.colour(t::DIVIDER, WidgetState::default());
        ctx.fill(Rect::new(0.0, 0.0, 1.0, size.h), edge);
    }
}

pub struct RoutingPanelView {
    root: WidgetId,
    title: WidgetId,
    body: WidgetId,
    input: WidgetId,
    feed: WidgetId,
    sections: Vec<(WidgetId, WidgetId)>,
}

fn column() -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        padding: zonus_ui::taffy::Rect::length(6.0),
        gap: zonus_ui::taffy::Size {
            width: length(0.0),
            height: length(6.0),
        },
        ..Style::DEFAULT
    }
}

/// The rows under the title: a column with the panel's gaps.
fn body() -> Style {
    Style {
        padding: zonus_ui::taffy::Rect::length(0.0),
        ..column()
    }
}

/// The input row: its caption and its button in a line.
fn input_row() -> Style {
    Style {
        display: Display::Flex,
        align_items: AlignItems::CENTER,
        gap: zonus_ui::taffy::Size {
            width: length(6.0),
            height: length(0.0),
        },
        ..Style::DEFAULT
    }
}

fn shown(on: bool, style: Style) -> Style {
    Style {
        display: if on { style.display } else { Display::None },
        ..style
    }
}

impl RoutingPanelView {
    /// The panel inside `parent`, which becomes a flex column.
    pub fn build(ui: &mut Ui, parent: WidgetId) -> Option<Self> {
        ui.set_style(
            parent,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                ..Style::DEFAULT
            },
        );
        let scroll = ui.add_child_styled(
            parent,
            ScrollView::new(),
            Style {
                min_size: zonus_ui::taffy::Size {
                    width: length(0.0),
                    height: length(0.0),
                },
                ..crate::arrangement::grow()
            },
        )?;
        let root = ui.add_child_styled(
            scroll,
            Root {
                input: None,
                feed: None,
                lists: Vec::new(),
            },
            column(),
        )?;
        let title = ui.add_child(root, Label::new("No track selected"))?;
        // What shows only while a track is selected: hidden whole by `Display::None`.
        let body = ui.add_child_styled(root, Container::new(), body())?;
        let input_row = ui.add_child_styled(body, Container::new(), input_row())?;
        ui.add_child(input_row, Label::new("Input"))?;
        let input = ui.add_child(input_row, zonus_ui::Button::new("None"))?;
        let feed = ui.add_child(body, Checkbox::new("Master / parent send", CheckState::Off))?;
        let mut sections = Vec::new();
        for caption in ["Sends", "Receives", "Hardware outputs"] {
            let head = ui.add_child(body, Label::new(caption))?;
            let list = ui.add_child(body, SendListPopup::filling())?;
            sections.push((head, list));
        }
        ui.with_widget::<Root, _>(root, |w, _| {
            w.input = Some(input);
            w.feed = Some(feed);
            w.lists = sections.iter().map(|(_, l)| *l).collect();
        });
        Some(Self {
            root,
            title,
            body,
            input,
            feed,
            sections,
        })
    }

    /// The panel as `model` says.
    pub fn show(&self, ui: &mut Ui, model: &zonus_app_core::routing_panel::RoutingPanel) {
        let title = model.title.clone();
        ui.with_widget::<Label, _>(self.title, |l, ctx| l.set_text(ctx, title));
        let on = model.routing;
        ui.set_style(self.body, shown(on, body()));
        let input = model.input.clone();
        ui.with_widget::<zonus_ui::Button, _>(self.input, |b, ctx| b.set_label(ctx, input));
        let state = if model.feed_on {
            CheckState::On
        } else {
            CheckState::Off
        };
        ui.with_widget::<Checkbox, _>(self.feed, |c, ctx| c.set_state(ctx, state));
        for (i, (_, list)) in self.sections.iter().enumerate() {
            if let Some(l) = model.lists.get(i) {
                let l = l.clone();
                ui.with_widget::<SendListPopup, _>(*list, |w, ctx| w.set_list(ctx, l));
            }
        }
    }

    /// The input menu `rows`, opened under the input button.
    pub fn show_input_menu(
        &self,
        ui: &mut Ui,
        rows: &[zonus_app_core::menu_rows::MenuRow],
        icons: &crate::icons::MenuIcons,
    ) {
        let (Some(b), Some(r)) = (ui.rect(self.input), ui.rect(self.root)) else {
            return;
        };
        let at = Point::new(b.x - r.x, b.y - r.y + b.h);
        ui.with_widget::<Root, _>(self.root, |_, ctx| {
            crate::context_menu::show(ctx, rows, at, icons);
        });
    }

    /// List `n`'s add menu, opened under its add button.
    pub fn show_list_menu(
        &self,
        ui: &mut Ui,
        n: usize,
        rows: &[zonus_app_core::menu_rows::MenuRow],
        icons: &crate::icons::MenuIcons,
    ) {
        if let Some((_, list)) = self.sections.get(n) {
            ui.with_widget::<SendListPopup, _>(*list, |w, ctx| w.show_menu(ctx, rows, icons));
        }
    }

    /// List `n`'s widget (sends, receives, hardware outputs).
    pub fn list(&self, n: usize) -> Option<WidgetId> {
        self.sections.get(n).map(|(_, l)| *l)
    }

    /// The feed's checkbox.
    pub fn feed(&self) -> WidgetId {
        self.feed
    }

    /// The panel's report, if `action` is one.
    pub fn on_action(&self, action: &Action) -> Option<RoutingAction> {
        if action.source == self.root {
            return action.get::<RoutingAction>().copied();
        }
        // A list's report made while it was laid out (its width) reaches the app as the list's
        // own, past the root: it is taken here too, so no other view takes it for its own list.
        let n = self
            .sections
            .iter()
            .position(|(_, l)| *l == action.source)?;
        match action.get::<ArrangementAction>() {
            Some(ArrangementAction::SendList(e)) => Some(RoutingAction::List(n, *e)),
            _ => None,
        }
    }
}
