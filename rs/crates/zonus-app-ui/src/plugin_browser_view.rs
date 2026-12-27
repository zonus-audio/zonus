//! The plug-in browser's popup (C++ `PluginBrowser` in its call-out): a search field over the
//! grouped list of `zonus-app-core`'s `plugin_browser`. Typing filters, the arrows move through the
//! matches with the caret still in the field (typing and choosing are one gesture), Return or a
//! click chooses, Escape gives up. The field's own navigation keys carry the arrows, Return and
//! Escape; this paints the rows and reports the choice.

use zonus_app_core::plugin_browser::{BrowserChoice, BrowserRow, PluginBrowser};
use zonus_ui::taffy;
use zonus_ui::tokens;
use zonus_ui::{
    Action, CommitBy, EventCtx, FieldAction, FieldOptions, LayoutCtx, MeasureCtx, PaintCtx, Point,
    PointerButton, PointerEvent, PointerKind, Rect, ScrollDelta, Size, TextField, TextLayout,
    Widget, WidgetCtx, WidgetId, WidgetState,
};

/// What the browser reports to the widget that opened it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginBrowserAction {
    Chose(BrowserChoice),
    Cancelled,
}

const W: f32 = 320.0;
const H: f32 = 380.0;
const ROW_H: f32 = 22.0;
const SEARCH_H: f32 = 26.0;
const PAD: f32 = 6.0;
const DETAIL_W: f32 = 70.0;

/// A row's texts, laid out when the rows change (paint has no text system): a heading's, or an
/// entry's name and its detail.
struct RowText {
    header: bool,
    main: TextLayout,
    detail: Option<TextLayout>,
}

pub struct PluginBrowserView {
    model: PluginBrowser,
    field: Option<WidgetId>,
    /// How far the list is scrolled, in pixels.
    scroll: f32,
    done: bool,
    texts: Vec<RowText>,
    empty: Option<TextLayout>,
}

impl PluginBrowserView {
    pub fn new(model: PluginBrowser) -> Self {
        Self {
            model,
            field: None,
            scroll: 0.0,
            done: false,
            texts: Vec::new(),
            empty: None,
        }
    }

    /// The rows' texts laid out in the theme's styles.
    fn relayout(&mut self, ctx: &mut WidgetCtx) {
        let s = WidgetState::default();
        let header = ctx.theme().text(tokens::TABLE_HEADER_TEXT, s);
        let name = ctx.theme().text(tokens::MENU_TEXT, s);
        let detail = ctx.theme().text(tokens::MENU_SHORTCUT, s);
        self.texts = self
            .model
            .rows()
            .iter()
            .map(|r| match r {
                BrowserRow::Header(h) => RowText {
                    header: true,
                    main: ctx.text_layout(&h.to_uppercase(), &header, None),
                    detail: None,
                },
                BrowserRow::Entry {
                    name: n, detail: d, ..
                } => RowText {
                    header: false,
                    main: ctx.text_layout(n, &name, None),
                    detail: (!d.is_empty()).then(|| ctx.text_layout(d, &detail, None)),
                },
            })
            .collect();
        let size = ctx.size();
        self.empty = self
            .model
            .empty_text()
            .map(|t| ctx.text_layout(&t, &detail, Some((size.w - 4.0 * PAD).max(1.0))));
        ctx.request_paint();
    }

    fn list_rect(&self, size: Size) -> Rect {
        let top = PAD + SEARCH_H + PAD;
        Rect::new(0.0, top, size.w, (size.h - top - PAD).max(0.0))
    }

    /// The selected row kept in view.
    fn reveal(&mut self, size: Size) {
        let Some(sel) = self.model.selected() else {
            self.scroll = 0.0;
            return;
        };
        let h = self.list_rect(size).h;
        let top = sel as f32 * ROW_H;
        if top < self.scroll {
            self.scroll = top;
        } else if top + ROW_H > self.scroll + h {
            self.scroll = top + ROW_H - h;
        }
        self.clamp_scroll(size);
    }

    fn clamp_scroll(&mut self, size: Size) {
        let content = self.model.rows().len() as f32 * ROW_H;
        let max = (content - self.list_rect(size).h).max(0.0);
        self.scroll = self.scroll.clamp(0.0, max);
    }

    fn finish(&mut self, ctx: &mut EventCtx, what: PluginBrowserAction) {
        if self.done {
            return;
        }
        self.done = true;
        ctx.submit(what);
        let me = ctx.id();
        ctx.close_popup(me);
    }

    fn choose(&mut self, ctx: &mut EventCtx) {
        if let Some(c) = self.model.chosen() {
            self.finish(ctx, PluginBrowserAction::Chose(c));
        }
    }
}

impl Widget for PluginBrowserView {
    fn measure(
        &mut self,
        _ctx: &mut MeasureCtx,
        _known: taffy::Size<Option<f32>>,
        _available: taffy::Size<taffy::AvailableSpace>,
    ) -> Size {
        Size::new(W, H)
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, size: Size) {
        let field = match self.field {
            Some(f) => f,
            None => {
                let options = FieldOptions {
                    navigation_keys: true,
                    select_all_on_focus: false,
                    placeholder: Some("Search effects\u{2026}".into()),
                    ..FieldOptions::default()
                };
                let f = ctx.add_child(TextField::new("").with_options(options));
                // The browser opens ready to be typed into.
                ctx.focus_widget(f);
                self.field = Some(f);
                f
            }
        };
        ctx.place_child(
            field,
            Rect::new(PAD, PAD, (size.w - 2.0 * PAD).max(0.0), SEARCH_H),
        );
        self.relayout(ctx);
        self.clamp_scroll(size);
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &Action) -> bool {
        if Some(action.source) != self.field {
            return false;
        }
        let size = ctx.size();
        match action.get::<FieldAction>() {
            Some(FieldAction::Edited(text)) => {
                self.model.set_filter(text);
                self.scroll = 0.0;
                self.reveal(size);
                self.relayout(ctx);
            }
            Some(FieldAction::Navigate(dir)) => {
                self.model.step(*dir);
                self.reveal(size);
                ctx.request_paint();
            }
            Some(FieldAction::Committed {
                by: CommitBy::Enter,
                ..
            }) => self.choose(ctx),
            Some(FieldAction::Cancelled) => self.finish(ctx, PluginBrowserAction::Cancelled),
            _ => {}
        }
        true
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let size = ctx.size();
        let list = self.list_rect(size);
        match e.kind {
            PointerKind::Wheel { delta, .. } => {
                let dy = match delta {
                    ScrollDelta::Lines(_, y) => y * ROW_H * 3.0,
                    ScrollDelta::Pixels(_, y) => y,
                };
                self.scroll -= dy;
                self.clamp_scroll(size);
                ctx.request_paint();
            }
            PointerKind::Down(PointerButton::Primary) if list.contains(ctx.local(e.pos)) => {
                let row = ((ctx.local(e.pos).y - list.y + self.scroll) / ROW_H).floor();
                if row >= 0.0 {
                    // A click chooses, as Return does; a heading chooses nothing.
                    self.model.select(row as usize);
                    if self.model.selected() == Some(row as usize) {
                        ctx.request_paint();
                        self.choose(ctx);
                    }
                }
            }
            _ => {}
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let s = WidgetState::default();
        let size = ctx.size();
        let bounds = Rect::new(0.0, 0.0, size.w, size.h);
        let radius = ctx.theme().metric(tokens::MENU_RADIUS, s);
        let shadow = ctx.colour(tokens::MENU_SHADOW, s);
        ctx.shadow(bounds.translate(Point::new(0.0, 2.0)), radius, 6.0, shadow);
        let border = zonus_ui::Border {
            width: 1.0,
            colour: ctx.colour(tokens::MENU_BORDER, s),
        };
        let bg = ctx.colour(tokens::MENU_BACKGROUND, s);
        ctx.bordered(bounds, radius, bg, border);

        let list = self.list_rect(size);
        if let Some(layout) = &self.empty {
            let at = Point::new(
                list.x + ((list.w - layout.width()) / 2.0).max(PAD),
                list.y + ((list.h - layout.height()) / 2.0).max(0.0),
            );
            ctx.text(layout, at);
            return;
        }
        ctx.push_clip(list, 0.0);
        let first = (self.scroll / ROW_H).floor().max(0.0) as usize;
        let count = (list.h / ROW_H).ceil() as usize + 1;
        let header_bg = ctx.colour(tokens::TABLE_HEADER, s);
        let hl = ctx.colour(tokens::MENU_HIGHLIGHT, s);
        let selected = self.model.selected();
        for (i, text) in self.texts.iter().enumerate().skip(first).take(count) {
            let y = list.y + i as f32 * ROW_H - self.scroll;
            let r = Rect::new(list.x, y, list.w, ROW_H);
            let mid = |l: &TextLayout| y + (ROW_H - l.height()) / 2.0;
            if text.header {
                ctx.fill(r, header_bg);
                ctx.text(&text.main, Point::new(r.x + PAD, mid(&text.main)));
                continue;
            }
            if selected == Some(i) {
                ctx.fill(r, hl);
            }
            let dw = if text.detail.is_some() { DETAIL_W } else { 0.0 };
            ctx.push_clip(Rect::new(r.x, y, (r.w - PAD - dw).max(0.0), ROW_H), 0.0);
            ctx.text(&text.main, Point::new(r.x + 2.0 * PAD, mid(&text.main)));
            ctx.pop_clip();
            if let Some(d) = &text.detail {
                ctx.text(d, Point::new(r.x + r.w - PAD - d.width().min(dw), mid(d)));
            }
        }
        ctx.pop_clip();
    }

    fn accessibility_role(&self) -> zonus_ui::accesskit::Role {
        zonus_ui::accesskit::Role::Dialog
    }
}
