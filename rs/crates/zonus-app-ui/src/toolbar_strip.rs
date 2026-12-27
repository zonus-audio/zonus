//! A toolbar's strip, edited in place (the C++ `ToolbarStrip`'s editing): it holds the items as
//! children in a flex row and intercepts their input. A right press (or a Control click on macOS)
//! opens the item menu `toolbar_strip_edit` makes; a press with the `toolbar.edit` role's modifier
//! drags the item under it once it has moved; a toolbar item dragged over the strip shows a marker
//! where it would land, and dropping it reports the move. What the menu and the drop do is the
//! app's (`toolbar_strip_edit::apply`).

use zonus_app_core::keys::Mods;
use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::toolbar_strip_edit::{ToolbarItemDrag, insertion_index, item_at};
use zonus_ui::{
    Action, DRAG_DISTANCE, DragData, DragOver, DropEffect, EventCtx, PaintCtx, Phase, Point,
    PointerButton, PointerEvent, PointerKind, Rect, Widget, WidgetState,
};

use crate::icons::MenuIcons;

/// What a strip reports, every index one into its toolbar's items.
#[derive(Clone, Debug, PartialEq)]
pub enum StripAction {
    /// A right press at `pos` (the strip's point) on item `on` (None: the bar), where an Add would
    /// put a new item: `at`. The app answers with the menu (`ToolbarStrip::show_menu`).
    MenuAsked {
        on: Option<usize>,
        at: usize,
        pos: Point,
    },
    /// The item menu's choice, with the press it was opened by.
    Chosen {
        on: Option<usize>,
        at: usize,
        id: u32,
    },
    /// A toolbar item dropped here at `to`, with the modifiers held (the app reads `drag.copy`).
    Dropped {
        from: ToolbarItemDrag,
        to: usize,
        mods: Mods,
    },
}

pub struct ToolbarStrip {
    toolbar: String,
    /// The toolbar index of each child, in the bar's order.
    items: Vec<usize>,
    /// How many items the toolbar has, shown or not.
    count: usize,
    /// The `toolbar.edit` role's modifiers.
    edit: Mods,
    /// An edit press: where it went down and the item under it.
    press: Option<(Point, usize)>,
    /// The press the open menu was opened by.
    menu: Option<(Option<usize>, usize)>,
    /// Where a drag over the strip would land: a child slot, 0 to the children's count.
    marker: Option<usize>,
    /// The modifiers held over the strip during a drag, for the drop.
    drag_mods: zonus_ui::Modifiers,
}

impl ToolbarStrip {
    pub fn new(toolbar: &str) -> Self {
        Self {
            toolbar: toolbar.to_string(),
            items: Vec::new(),
            count: 0,
            edit: Default::default(),
            press: None,
            menu: None,
            marker: None,
            drag_mods: Default::default(),
        }
    }

    /// The toolbar index of each child, in order, and the toolbar's item count.
    pub fn set_items(&mut self, items: Vec<usize>, count: usize) {
        self.items = items;
        self.count = count;
    }

    /// The modifiers the `toolbar.edit` role names now.
    pub fn set_edit_mods(&mut self, edit: Mods) {
        self.edit = edit;
    }

    pub fn toolbar(&self) -> &str {
        &self.toolbar
    }

    /// The item menu `rows` at the strip's point `at`, for the press `StripAction::MenuAsked`
    /// reported.
    pub fn show_menu(
        &mut self,
        ctx: &mut zonus_ui::WidgetCtx,
        rows: &[MenuRow],
        at: Point,
        on: Option<usize>,
        insert: usize,
        icons: &MenuIcons,
    ) {
        self.menu = Some((on, insert));
        crate::context_menu::show(ctx, rows, at, icons);
    }

    /// Each shown item's toolbar index and its extent along the bar, in the bar's order: across a
    /// row, down a standing bar (C++ `ToolbarStripEditing`: one arithmetic for both).
    fn shown(&self, ctx: &zonus_ui::WidgetCtx) -> Vec<(usize, f32, f32)> {
        let down = standing(ctx.size());
        (ctx.children().into_iter().zip(&self.items))
            .filter_map(|(c, i)| {
                let r = ctx.child_rect(c)?;
                Some(if down {
                    (*i, r.y, r.y + r.h)
                } else {
                    (*i, r.x, r.x + r.w)
                })
            })
            .collect()
    }

    /// The child slot an item dropped `along` the bar goes before.
    fn slot(&self, ctx: &zonus_ui::WidgetCtx, along: f32) -> usize {
        let shown = self.shown(ctx);
        shown
            .iter()
            .position(|(_, a, b)| along < (a + b) / 2.0)
            .unwrap_or(shown.len())
    }
}

/// A strip taller than it is wide stands (C++ `ToolbarStrip::isVertical`): read off the shape,
/// never stored, so it cannot disagree with what is on screen.
fn standing(size: zonus_ui::Size) -> bool {
    size.h > size.w
}

/// How far along the bar `p` is: its x across a row, its y down a standing bar.
fn along(size: zonus_ui::Size, p: Point) -> f32 {
    if standing(size) { p.y } else { p.x }
}

impl Widget for ToolbarStrip {
    fn layout_with_taffy(&self) -> bool {
        true
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        if ctx.phase() == Phase::Bubble {
            return;
        }
        let at = ctx.local(e.pos);
        match e.kind {
            PointerKind::Down(b) if crate::convert::context_press(b, &e.modifiers) => {
                let shown = self.shown(ctx);
                let a = along(ctx.size(), at);
                ctx.submit(StripAction::MenuAsked {
                    on: item_at(&shown, a),
                    at: insertion_index(&shown, self.count, a),
                    pos: at,
                });
                ctx.set_handled();
            }
            PointerKind::Down(PointerButton::Primary)
                if crate::convert::mods(&e.modifiers).contains(self.edit) =>
            {
                // The press, not where the pointer gets to: the drag is of what was under it.
                if let Some(i) = item_at(&self.shown(ctx), along(ctx.size(), at)) {
                    self.press = Some((at, i));
                    ctx.capture_pointer();
                }
                ctx.set_handled();
            }
            PointerKind::Move => {
                let Some((from, index)) = self.press else {
                    return;
                };
                if from.distance(at) < DRAG_DISTANCE {
                    return;
                }
                self.press = None;
                let data = DragData::new(ToolbarItemDrag {
                    toolbar: self.toolbar.clone(),
                    index,
                })
                .allow(&[DropEffect::Move, DropEffect::Copy]);
                ctx.start_drag(data, None);
                ctx.set_handled();
            }
            PointerKind::Up(_) if self.press.take().is_some() => {
                ctx.release_pointer();
                ctx.set_handled();
            }
            _ => {}
        }
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &Action) -> bool {
        let Some(id) = crate::context_menu::chosen(action) else {
            return false;
        };
        let Some((on, at)) = self.menu.take() else {
            return false;
        };
        ctx.submit(StripAction::Chosen { on, at, id });
        true
    }

    fn on_popup_closed(&mut self, _ctx: &mut EventCtx, _popup: zonus_ui::WidgetId) {
        // A choice arrives before the close; a menu closed without one leaves nothing behind.
        self.menu = None;
    }

    fn on_drag_over(&mut self, ctx: &mut EventCtx, over: &DragOver) -> DropEffect {
        if over.data.get::<ToolbarItemDrag>().is_none() {
            return DropEffect::None;
        }
        self.drag_mods = over.modifiers;
        let slot = Some(self.slot(ctx, along(ctx.size(), over.pos)));
        if slot != self.marker {
            self.marker = slot;
            ctx.request_paint();
        }
        over.proposed
    }

    fn on_drag_leave(&mut self, ctx: &mut EventCtx) {
        if self.marker.take().is_some() {
            ctx.request_paint();
        }
    }

    fn on_drop(&mut self, ctx: &mut EventCtx, data: &DragData, pos: Point, _: DropEffect) -> bool {
        if self.marker.take().is_some() {
            ctx.request_paint();
        }
        let Some(from) = data.get::<ToolbarItemDrag>() else {
            return false;
        };
        let to = insertion_index(&self.shown(ctx), self.count, along(ctx.size(), pos));
        let mods = crate::convert::mods(&self.drag_mods);
        ctx.submit(StripAction::Dropped {
            from: from.clone(),
            to,
            mods,
        });
        true
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let Some(slot) = self.marker else {
            return;
        };
        // At the leading edge of the item it would push along, or past the last one at the end.
        let rects: Vec<Rect> = (ctx.children().into_iter())
            .filter_map(|c| ctx.child_rect(c))
            .collect();
        let size = ctx.size();
        let down = standing(size);
        let span = |r: &Rect| {
            if down {
                (r.y, r.y + r.h)
            } else {
                (r.x, r.x + r.w)
            }
        };
        let at = match rects.get(slot) {
            Some(r) => span(r).0,
            None => rects.last().map_or(4.0, |r| span(r).1),
        };
        let accent = ctx.colour(crate::theme::tokens::ACCENT, WidgetState::default());
        // Across a standing bar, down a row.
        let line = if down {
            Rect::new(2.0, at - 1.0, (size.w - 4.0).max(0.0), 2.0)
        } else {
            Rect::new(at - 1.0, 2.0, 2.0, (size.h - 4.0).max(0.0))
        };
        ctx.fill(line, accent);
    }
}
