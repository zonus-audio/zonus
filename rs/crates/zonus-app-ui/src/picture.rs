//! `Picture`: a registered image in its own colours at a fixed size, named for a screen reader.

use zonus_ui::{
    ImageId, ImageSource, MeasureCtx, PaintCtx, Rect, Size, Ui, Widget, accesskit, taffy,
};

pub struct Picture {
    image: ImageId,
    size: Size,
    label: &'static str,
}

impl Picture {
    /// Registers `image`. Whoever closes the picture's window removes it (`Ui::remove_image`).
    pub fn new(
        ui: &mut Ui,
        image: impl Into<ImageSource>,
        size: Size,
        label: &'static str,
    ) -> Self {
        Self {
            image: ui.add_image(image),
            size,
            label,
        }
    }

    pub fn image(&self) -> ImageId {
        self.image
    }
}

impl Widget for Picture {
    fn measure(
        &mut self,
        _: &mut MeasureCtx,
        _: taffy::Size<Option<f32>>,
        _: taffy::Size<taffy::AvailableSpace>,
    ) -> Size {
        self.size
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        ctx.image(Rect::new(0.0, 0.0, self.size.w, self.size.h), self.image);
    }

    fn accessibility_role(&self) -> accesskit::Role {
        accesskit::Role::Image
    }

    fn accessibility(&self, node: &mut accesskit::Node) {
        node.set_label(self.label);
    }
}
