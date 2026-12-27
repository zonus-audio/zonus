//! A plug-in face the app draws itself (C++ `JsfxPluginEditor`): the frames the plug-in renders,
//! stretched over the widget, and the pointer and the keys over it, kept for the app to hand on.
//! The app runs the frames (about thirty a second while the window is up, as REAPER runs `@gfx`)
//! and sends the pointer immediately before each frame, which is the order a script reading
//! `mouse_cap` inside `@gfx` needs. What a key or a button means to the plug-in is the app's: this
//! widget knows nothing of the plug-in API.

use zonus_ui::{
    EventCtx, ImageId, KeyEvent, Modifiers, PaintCtx, PointerButton, PointerEvent, PointerKind,
    Rect, ScrollDelta, Widget,
};

/// Logical pixels a trackpad scrolls per wheel notch.
const PIXELS_PER_NOTCH: f32 = 40.0;

/// The pointer as the next frame should see it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewPointer {
    /// In the widget's logical pixels.
    pub x: f32,
    pub y: f32,
    pub left: bool,
    pub middle: bool,
    pub right: bool,
    pub modifiers: Modifiers,
    /// Notches since the last frame: a wheel is an event, not a state.
    pub wheel: f64,
    pub hwheel: f64,
}

/// A key going down or up over the view, as the toolkit gave it (the app converts it).
pub type ViewKey = KeyEvent;

#[derive(Default)]
pub struct SoftwareViewWidget {
    image: Option<ImageId>,
    pointer: ViewPointer,
    keys: Vec<ViewKey>,
}

impl SoftwareViewWidget {
    /// The pointer for the next frame, its wheel spent, and the keys since the last one.
    pub fn take_input(&mut self) -> (ViewPointer, Vec<ViewKey>) {
        let p = self.pointer;
        self.pointer.wheel = 0.0;
        self.pointer.hwheel = 0.0;
        (p, std::mem::take(&mut self.keys))
    }

    /// The frame to show; the one it replaces, for the app to remove.
    pub fn set_frame(&mut self, image: Option<ImageId>) -> Option<ImageId> {
        std::mem::replace(&mut self.image, image)
    }

    pub fn frame(&self) -> Option<ImageId> {
        self.image
    }
}

impl Widget for SoftwareViewWidget {
    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let at = ctx.local(e.pos);
        self.pointer.x = at.x;
        self.pointer.y = at.y;
        self.pointer.modifiers = e.modifiers;
        match e.kind {
            PointerKind::Down(_) => {
                ctx.request_focus();
                ctx.capture_pointer();
            }
            PointerKind::Up(_) if e.buttons.is_empty() => ctx.release_pointer(),
            PointerKind::Wheel { delta, .. } => {
                let (dx, dy) = match delta {
                    ScrollDelta::Lines(x, y) => (x, y),
                    ScrollDelta::Pixels(x, y) => (x / PIXELS_PER_NOTCH, y / PIXELS_PER_NOTCH),
                };
                // Accumulated: several notches between two frames are one gesture.
                self.pointer.wheel += f64::from(dy);
                self.pointer.hwheel += f64::from(dx);
            }
            _ => {}
        }
        self.pointer.left = e.buttons.contains(PointerButton::Primary);
        self.pointer.middle = e.buttons.contains(PointerButton::Middle);
        self.pointer.right = e.buttons.contains(PointerButton::Secondary);
        ctx.set_handled();
    }

    fn on_key(&mut self, ctx: &mut EventCtx, e: &KeyEvent) {
        self.keys.push(e.clone());
        ctx.set_handled();
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        // The window's own ground until the first frame (C++ filled black: a colour of its own).
        if let Some(id) = self.image {
            let size = ctx.size();
            ctx.image(Rect::new(0.0, 0.0, size.w, size.h), id);
        }
    }
}
