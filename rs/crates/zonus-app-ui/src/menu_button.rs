//! A button that opens a menu (C++ a `TextButton` whose click shows a `PopupMenu` under it): it
//! opens on the press, as a pop-up button does, and stays drawn held while its menu is open. What
//! the menu lists is the app's: a press asks for it (`MenuButtonAction::Open`), the app answers
//! with `MenuButton::open`, and the choice comes back as `Chosen`.
//!
//! The toolkit gives a widget no hold on its children during an event, so the button's held look
//! is set from outside: by `open`, and by `follow` when the menu closes.

use zonus_app_core::menu_rows::MenuRow;
use zonus_ui::{
    Action, Button, ButtonAction, EventCtx, MenuAction, Placement, Rect, Ui, Widget, WidgetId,
    taffy,
};

/// What a menu button reports, from the wrapper's id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MenuButtonAction {
    /// Pressed: the app shows its menu (`MenuButton::open`).
    Open,
    /// An item of the menu.
    Chosen(u32),
}

/// The menu closed: the button is let go (`MenuButton::follow`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Closed(WidgetId);

pub struct MenuButton {
    button: Option<WidgetId>,
    popup: Option<WidgetId>,
}

impl MenuButton {
    /// A menu button labelled `label` in `parent`, styled `style`; its id (the wrapper's).
    pub fn add(
        ui: &mut Ui,
        parent: WidgetId,
        label: &str,
        style: taffy::Style,
    ) -> Option<WidgetId> {
        Self::add_tipped(ui, parent, label, None, style)
    }

    /// `add`, its button saying `tip` when the pointer rests on it.
    pub fn add_tipped(
        ui: &mut Ui,
        parent: WidgetId,
        label: &str,
        tip: Option<&str>,
        style: taffy::Style,
    ) -> Option<WidgetId> {
        let id = ui.add_child_styled(
            parent,
            MenuButton {
                button: None,
                popup: None,
            },
            style,
        )?;
        let fill = taffy::Style {
            flex_grow: 1.0,
            ..taffy::Style::DEFAULT
        };
        let mut b = Button::new(label).compact().opens_menu();
        if let Some(tip) = tip {
            b = b.with_tooltip(tip);
        }
        let button = ui.add_child_styled(id, b, fill)?;
        ui.with_widget::<MenuButton, _>(id, |m, _| m.button = Some(button));
        Some(id)
    }

    /// The button inside, for its label.
    pub fn button(ui: &mut Ui, id: WidgetId) -> Option<WidgetId> {
        ui.with_widget::<MenuButton, _>(id, |m, _| m.button)
            .flatten()
    }

    /// `rows` shown under the button, the button held down while they are.
    pub fn open(ui: &mut Ui, id: WidgetId, rows: &[MenuRow]) {
        let Some(button) = Self::button(ui, id) else {
            return;
        };
        ui.with_widget::<Button, _>(button, |b, ctx| b.set_held(ctx, true));
        let menu = crate::context_menu::menu_of(rows, &Default::default());
        ui.with_widget::<MenuButton, _>(id, |m, ctx| {
            let size = ctx.size();
            let popup = ctx.show_menu(menu, Rect::new(0.0, size.h, size.w, 0.0), Placement::At);
            m.popup = Some(popup);
        });
    }

    /// Applies what a menu button reports about itself (let go when its menu closed); whether
    /// `action` was that.
    pub fn follow(ui: &mut Ui, action: &Action) -> bool {
        let Some(&Closed(button)) = action.get::<Closed>() else {
            return false;
        };
        ui.with_widget::<Button, _>(button, |b, ctx| b.set_held(ctx, false));
        true
    }

    /// Whether the button is drawn held (its menu open).
    pub fn is_open(ui: &mut Ui, id: WidgetId) -> bool {
        ui.with_widget::<MenuButton, _>(id, |m, _| m.popup.is_some())
            .unwrap_or(false)
    }
}

impl Widget for MenuButton {
    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &Action) -> bool {
        if let Some(MenuAction::Chosen(id)) = action.get::<MenuAction>() {
            ctx.submit(MenuButtonAction::Chosen(*id));
            return true;
        }
        if Some(action.source) == self.button && action.get::<ButtonAction>().is_some() {
            ctx.submit(MenuButtonAction::Open);
            return true;
        }
        false
    }

    fn on_popup_closed(&mut self, ctx: &mut EventCtx, popup: WidgetId) {
        if self.popup == Some(popup) {
            self.popup = None;
            if let Some(button) = self.button {
                ctx.submit(Closed(button));
            }
        }
    }

    fn layout_with_taffy(&self) -> bool {
        true
    }
}
