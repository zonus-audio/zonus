//! The S/R pad's send or receive list, as a popup beside the pad (C++ `SendListView` in a
//! `CallOutBox`): it paints `zonus_app_core::send_list::SendList` and reports presses, drags and
//! releases in its own coordinates, and the add button's menu choice; what they do is the app's.

use zonus_app_core::geometry::Rect as IRect;
use zonus_app_core::send_list::{ListKind, SendList, tap_label};
use zonus_ui::{
    Border, EventCtx, PaintCtx, Point, PointerButton, PointerEvent, PointerKind, Rect, Size,
    TextLayout, Widget, WidgetCtx, WidgetState,
};

use crate::arrangement_strips::{ArrangementAction, colour, style};
use crate::colours::with_alpha;
use crate::theme::tokens as t;

/// What the list reports, in its own coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SendListEvent {
    Press {
        x: f32,
        y: f32,
        /// The modifiers held, for the app to read its roles from.
        mods: zonus_app_core::keys::Mods,
        /// 2 on a double-click.
        clicks: u8,
    },
    Drag {
        y: f32,
    },
    Release,
    /// The add button's menu chose this.
    Menu(u32),
    /// A list that fills its parent (the Routing panel's) was laid out this wide: its rows are to
    /// be laid out again for it.
    Resized(f32),
}

/// A row's texts: its name, its dB, its tap and its channel cell's.
struct RowTexts {
    name: TextLayout,
    db: TextLayout,
    tap: TextLayout,
    chan: Option<TextLayout>,
}

#[derive(Default)]
pub struct SendListPopup {
    list: SendList,
    rows: Vec<RowTexts>,
    /// "M", "Ø" and "×" unlit and lit, and the add button's label.
    glyphs: Vec<(&'static str, bool, TextLayout)>,
    add: Option<TextLayout>,
    held: bool,
    /// Fills its parent's width rather than standing `WIDTH` wide; the width it last reported.
    fill: bool,
    reported: f32,
}

const PAD: f32 = 4.0;

fn rect(r: IRect) -> Rect {
    Rect::new(r.x as f32 + PAD, r.y as f32 + PAD, r.w as f32, r.h as f32)
}

impl SendListPopup {
    /// A list that fills its parent's width (the Routing panel's), reporting it as it changes.
    pub fn filling() -> Self {
        Self {
            fill: true,
            ..Self::default()
        }
    }

    /// The list again (after an edit, or while a knob moves).
    pub fn set_list(&mut self, ctx: &mut WidgetCtx, list: SendList) {
        let resized = list.rows.len() != self.list.rows.len();
        self.list = list;
        self.texts(ctx);
        if resized {
            ctx.request_layout();
        }
        ctx.request_paint();
    }

    pub fn show_menu(
        &mut self,
        ctx: &mut WidgetCtx,
        rows: &[zonus_app_core::menu_rows::MenuRow],
        icons: &crate::icons::MenuIcons,
    ) {
        // Under the channel cell that opened it, else under the add button.
        let a = rect(self.list.menu_anchor());
        crate::context_menu::show(ctx, rows, Point::new(a.x, a.bottom()), icons);
    }

    fn texts(&mut self, ctx: &mut WidgetCtx) {
        let theme = ctx.theme().clone();
        let c = |token| theme.colour(token, WidgetState::default());
        let (bright, accent, secondary, ink_lit) = (
            c(t::TEXT_BRIGHT),
            c(t::ACCENT),
            c(t::TEXT_SECONDARY),
            c(t::PAD_INK_LIT),
        );
        let name_ink = if self.list.kind == ListKind::Receives {
            bright
        } else {
            accent
        };
        self.rows = (0..self.list.rows.len())
            .map(|i| {
                let r = &self.list.rows[i];
                let tap = r.send.tap;
                RowTexts {
                    name: ctx.text_layout(&r.name, &style(12.0, false, name_ink), None),
                    db: ctx.text_layout(
                        &self.list.level(i).1,
                        &style(11.0, false, secondary),
                        None,
                    ),
                    tap: ctx.text_layout(
                        tap_label(tap),
                        &style(10.0, true, if tap != 0 { ink_lit } else { secondary }),
                        None,
                    ),
                    chan: r.channels.as_ref().map(|c| {
                        let ink = if c.mapped { ink_lit } else { secondary };
                        ctx.text_layout(&c.label, &style(10.0, true, ink), None)
                    }),
                }
            })
            .collect();
        if self.glyphs.is_empty() {
            for g in ["M", "\u{d8}", "\u{d7}"] {
                for on in [false, true] {
                    let ink = if on { ink_lit } else { secondary };
                    let l = ctx.text_layout(g, &style(10.0, true, ink), None);
                    self.glyphs.push((g, on, l));
                }
            }
        }
        let label = self.list.add_label();
        self.add = Some(ctx.text_layout(label, &style(11.0, false, bright), None));
    }

    fn centred(ctx: &mut PaintCtx, l: &TextLayout, a: Rect) {
        let p = Point::new(
            (a.x + (a.w - l.width()) / 2.0).round(),
            (a.y + (a.h - l.height()) / 2.0).round(),
        );
        ctx.text(l, p);
    }

    /// A pad lit in `lit` when `on`, `label` centred on it (C++ `paintGlyphToggle`).
    fn pad(
        ctx: &mut PaintCtx,
        a: Rect,
        on: bool,
        lit: zonus_ui::Colour,
        label: Option<&TextLayout>,
    ) {
        let fill = if on { lit } else { colour(ctx, t::PAD) };
        ctx.rounded(a, 3.0, fill);
        let edge = colour(ctx, t::PAD_EDGE);
        ctx.stroke(
            a,
            3.0,
            Border {
                width: 1.0,
                colour: edge,
            },
        );
        if let Some(l) = label {
            Self::centred(ctx, l, a);
        }
    }

    /// A glyph pad lit in `lit` when `on` (C++ `paintGlyphToggle`).
    fn toggle(
        &self,
        ctx: &mut PaintCtx,
        a: Rect,
        glyph: &'static str,
        on: bool,
        lit: zonus_ui::Colour,
    ) {
        let l = self.glyphs.iter().find(|(g, o, _)| *g == glyph && *o == on);
        Self::pad(ctx, a, on, lit, l.map(|(_, _, l)| l));
    }
}

impl Widget for SendListPopup {
    /// The theme changed: the text laid out in the old one's colours is laid out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        self.glyphs.clear();
        self.texts(ctx);
        ctx.request_paint();
    }

    fn measure(
        &mut self,
        _: &mut zonus_ui::MeasureCtx,
        _: zonus_ui::taffy::Size<Option<f32>>,
        _: zonus_ui::taffy::Size<zonus_ui::taffy::AvailableSpace>,
    ) -> Size {
        // Filling: as narrow as asked, and stretched to the parent's width by its layout.
        let w = if self.fill {
            160.0
        } else {
            zonus_app_core::send_list::WIDTH as f32 + 2.0 * PAD
        };
        Size::new(w, self.list.height() as f32 + 2.0 * PAD)
    }

    fn layout(&mut self, ctx: &mut zonus_ui::LayoutCtx, size: Size) {
        if self.fill && (size.w - self.reported).abs() >= 1.0 {
            self.reported = size.w;
            ctx.submit(ArrangementAction::SendList(SendListEvent::Resized(
                (size.w - 2.0 * PAD).max(0.0),
            )));
        }
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &zonus_ui::Action) -> bool {
        let Some(id) = crate::context_menu::chosen(action) else {
            return false;
        };
        ctx.submit(ArrangementAction::SendList(SendListEvent::Menu(id)));
        true
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let local = ctx.local(e.pos);
        let (x, y) = (local.x - PAD, local.y - PAD);
        let event = match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                self.held = true;
                ctx.capture_pointer();
                SendListEvent::Press {
                    x,
                    y,
                    mods: crate::convert::mods(&e.modifiers),
                    clicks: e.click_count,
                }
            }
            PointerKind::Move if self.held => SendListEvent::Drag { y },
            PointerKind::Up(PointerButton::Primary) if self.held => {
                self.held = false;
                ctx.release_pointer();
                SendListEvent::Release
            }
            _ => return,
        };
        ctx.submit(ArrangementAction::SendList(event));
        ctx.set_handled();
    }

    fn on_capture_lost(&mut self, _: &mut EventCtx) {
        self.held = false;
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let Size { w, h } = ctx.size();
        let all = Rect::new(0.0, 0.0, w, h);
        ctx.rounded(all, 4.0, colour(ctx, t::HEADER));
        let edge = colour(ctx, t::PAD_EDGE);
        ctx.stroke(
            all,
            4.0,
            Border {
                width: 1.0,
                colour: edge,
            },
        );
        let (accent, mute) = (colour(ctx, t::ACCENT), colour(ctx, t::SEND_MUTE));
        for (i, row) in self.list.rows.iter().enumerate() {
            let r = row.rects;
            let (_, pan) = self.list.shown(i);
            let (level, _) = self.list.level(i);
            if let Some(tx) = self.rows.get(i) {
                let n = rect(r.name);
                ctx.push_clip(n, 0.0);
                ctx.text(
                    &tx.name,
                    Point::new(n.x, (n.y + (n.h - tx.name.height()) / 2.0).round()),
                );
                ctx.pop_clip();
                Self::centred(ctx, &tx.db, rect(r.db));
            }
            crate::strip_paint::paint_level_knob(ctx, rect(r.level), level);
            crate::strip_paint::paint_knob(ctx, rect(r.pan), pan);
            let tx = self.rows.get(i);
            let lit = with_alpha(accent, 0.55);
            Self::pad(ctx, rect(r.tap), row.send.tap != 0, lit, tx.map(|t| &t.tap));
            // "3/4→1/2": what the send takes and where it lands.
            if let Some(c) = &row.channels {
                let label = tx.and_then(|t| t.chan.as_ref());
                Self::pad(ctx, rect(r.chan), c.mapped, lit, label);
            }
            self.toggle(ctx, rect(r.mute), "M", row.send.mute, mute);
            self.toggle(ctx, rect(r.phase), "\u{d8}", row.send.phase, accent);
            self.toggle(ctx, rect(r.remove), "\u{d7}", false, accent);
        }
        let a = rect(self.list.add);
        ctx.rounded(a, 3.0, colour(ctx, t::PAD));
        ctx.stroke(
            a,
            3.0,
            Border {
                width: 1.0,
                colour: edge,
            },
        );
        if let Some(l) = &self.add {
            Self::centred(ctx, l, a);
        }
    }
}
