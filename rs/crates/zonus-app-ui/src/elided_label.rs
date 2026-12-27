//! `ElidedLabel`: a name on one line, shortened with an ellipsis to the room its cell has rather
//! than wrapped over the rows beside it; its tooltip then says the whole of it.

use zonus_ui::{
    LayoutCtx, MeasureCtx, PaintCtx, Point, Size, TextLayout, Widget, WidgetCtx, WidgetState,
    accesskit, taffy,
};

use crate::status_bar_view::fit_with_ellipsis;

pub struct ElidedLabel {
    text: String,
    /// The theme's text style token.
    token: &'static str,
    /// What of the text is drawn at the width it got, laid out.
    shown: String,
    layout: Option<TextLayout>,
}

impl ElidedLabel {
    pub fn new(text: impl Into<String>, token: &'static str) -> Self {
        let text = text.into();
        Self {
            shown: text.clone(),
            text,
            token,
            layout: None,
        }
    }

    /// The text as it is drawn: whole, or shortened with an ellipsis.
    pub fn shown(&self) -> &str {
        &self.shown
    }
}

impl Widget for ElidedLabel {
    /// As wide as the whole text, or as the room there is; always one line high.
    fn measure(
        &mut self,
        ctx: &mut MeasureCtx,
        known: taffy::Size<Option<f32>>,
        available: taffy::Size<taffy::AvailableSpace>,
    ) -> Size {
        let style = ctx.theme().text(self.token, WidgetState::default());
        let line = ctx.text_layout(&self.text, &style, None);
        // Rounded up: a width snapped to whole pixels must not shorten a name that fits.
        let whole = line.width().ceil();
        let w = match available.width {
            taffy::AvailableSpace::Definite(room) => whole.min(room),
            taffy::AvailableSpace::MinContent => 0.0,
            taffy::AvailableSpace::MaxContent => whole,
        };
        Size::new(
            known.width.unwrap_or(w),
            known.height.unwrap_or(line.height()),
        )
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, size: Size) {
        let style = ctx.theme().text(self.token, WidgetState::default());
        let mut lay = |s: &str| ctx.text_layout(s, &style, None);
        let (shown, l) = fit_with_ellipsis(&mut lay, &self.text, size.w);
        (self.shown, self.layout) = (shown, Some(l));
        ctx.request_paint();
    }

    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        // Laid-out text carries its colour.
        self.layout = None;
        ctx.request_layout();
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        if let Some(l) = &self.layout {
            ctx.text(l, Point::ZERO);
        }
    }

    fn tooltip(&self) -> Option<String> {
        (self.shown != self.text).then(|| self.text.clone())
    }

    fn accessibility_role(&self) -> accesskit::Role {
        accesskit::Role::Label
    }

    /// The whole text, however much of it is drawn.
    fn accessibility(&self, node: &mut accesskit::Node) {
        node.set_value(self.text.as_str());
    }
}
