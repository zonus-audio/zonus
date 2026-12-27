//! The name of the sound at the head of FM Six's window, large, with its family and character under
//! it: what is loaded is the first thing the window says.

use zonus_ui::{LayoutCtx, PaintCtx, Point, Size, TextLayout, Widget, WidgetCtx};

use super::widgets::{Palette, text_in};

pub struct PresetTitle {
    name: String,
    detail: String,
    layouts: Option<(TextLayout, TextLayout)>,
}

impl PresetTitle {
    pub fn new() -> Self {
        Self {
            name: String::new(),
            detail: String::new(),
            layouts: None,
        }
    }

    pub fn set(&mut self, ctx: &mut WidgetCtx, name: String, detail: String) {
        if name != self.name || detail != self.detail {
            self.name = name;
            self.detail = detail;
            ctx.request_layout();
            ctx.request_paint();
        }
    }

    pub fn shown(&self) -> (&str, &str) {
        (&self.name, &self.detail)
    }
}

impl Default for PresetTitle {
    fn default() -> Self {
        Self::new()
    }
}

impl Widget for PresetTitle {
    /// Laid-out text carries its colour: a new theme lays it out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.layouts = Some((
            text_in(ctx, &self.name, 17.0, pal.text),
            text_in(ctx, &self.detail, 11.0, pal.marker),
        ));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let size = ctx.size();
        if let Some((name, detail)) = &self.layouts {
            let y = ((size.h - name.height()) / 2.0).round();
            ctx.text(name, Point::new(4.0, y));
            ctx.text(
                detail,
                Point::new(
                    (name.width() + 16.0).round(),
                    (y + name.height() - detail.height() - 2.0).round(),
                ),
            );
        }
    }
}

/// A section's heading in the browser: small capitals over a rule, so one list does not run into
/// the next.
pub struct SectionHeading {
    text: String,
    layout: Option<TextLayout>,
}

impl SectionHeading {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            layout: None,
        }
    }

    pub fn set(&mut self, ctx: &mut WidgetCtx, text: String) {
        if text != self.text {
            self.text = text;
            ctx.request_layout();
            ctx.request_paint();
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }
}

impl Widget for SectionHeading {
    /// Laid-out text carries its colour: a new theme lays it out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.layout = Some(text_in(ctx, &self.text, 11.0, pal.marker));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        if let Some(t) = &self.layout {
            ctx.text(t, Point::new(2.0, (size.h - t.height() - 4.0).round()));
        }
        ctx.fill(
            zonus_ui::Rect::new(0.0, size.h - 1.0, size.w, 1.0),
            pal.marker.with_alpha(110),
        );
    }
}
