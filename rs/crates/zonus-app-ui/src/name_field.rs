//! A name typed over where it is painted: a text field the lanes or
//! the header column open as their own child, over a clip's or a track's name, and what it
//! reports. The owner places it in its layout and passes it the field's actions.

use zonus_ui::{
    Action, CommitBy, EventCtx, FieldAction, FieldOptions, LayoutCtx, Rect, TextField, WidgetCtx,
    WidgetId,
};

/// What a name field reports: the name as typed, or nothing. Tab and ⇧Tab commit too, and then
/// report `Tab` (`forward` false for ⇧Tab): the owner may open the next name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NameAction {
    Committed(String),
    Cancelled,
    Tab { forward: bool },
}

#[derive(Default)]
pub struct NameField {
    field: Option<WidgetId>,
    rect: Option<Rect>,
}

impl NameField {
    /// Opens the field over `rect` (the owner's coordinates) holding `text`, all of it selected.
    pub fn open(&mut self, ctx: &mut WidgetCtx, rect: Rect, text: &str) {
        self.close(ctx);
        let field = TextField::new(text).with_options(FieldOptions::default());
        let id = ctx.add_child(field);
        self.field = Some(id);
        self.rect = Some(rect);
        ctx.focus_widget(id);
        ctx.request_layout();
    }

    fn close(&mut self, ctx: &mut WidgetCtx) {
        if let Some(f) = self.field.take() {
            ctx.remove_child(f);
        }
        self.rect = None;
    }

    pub fn is_open(&self) -> bool {
        self.field.is_some()
    }

    /// The open field's widget: its owner's owner reads what is typed through it.
    pub fn field(&self) -> Option<WidgetId> {
        self.field
    }

    /// Closes the field without a report: the owner's owner, having read what was typed, decides
    /// what becomes of it (C++ `ValueEntry::dismiss`, which keeps it).
    pub fn dismiss(&mut self, ctx: &mut WidgetCtx) {
        self.close(ctx);
    }

    /// Whether `p` (the owner's coordinates) is on the open field: the owner leaves such a press
    /// to it.
    pub fn contains(&self, p: zonus_ui::Point) -> bool {
        self.field.is_some() && self.rect.is_some_and(|r| r.contains(p))
    }

    /// The owner's layout: the field where it was opened.
    pub fn place(&self, ctx: &mut LayoutCtx) {
        if let (Some(f), Some(r)) = (self.field, self.rect) {
            ctx.place_child(f, r);
        }
    }

    /// A child's action: the field's commit or cancel becomes a `NameAction` and the field closes.
    /// True when it was the field's.
    pub fn take(&mut self, ctx: &mut EventCtx, action: &Action) -> bool {
        if Some(action.source) != self.field {
            return false;
        }
        match action.get::<FieldAction>() {
            Some(FieldAction::Committed { text, by }) => {
                ctx.submit(NameAction::Committed(text.clone()));
                self.close(ctx);
                if let CommitBy::Tab { backwards } = by {
                    ctx.submit(NameAction::Tab {
                        forward: !backwards,
                    });
                }
            }
            Some(FieldAction::Cancelled) => {
                ctx.submit(NameAction::Cancelled);
                self.close(ctx);
            }
            _ => {}
        }
        true
    }
}

/// A strip that types names over what it paints: its field, for the panel to dismiss when what it
/// names has moved.
pub trait NameOwner {
    fn name_field(&mut self) -> &mut NameField;
}
