//! The About Zonus window: the app's icon, its name, version and what it is; with `asio`, the ASIO
//! Compatible Logo and Steinberg's notice, which a system alert could not show.

use zonus_ui::taffy::prelude::*;
use zonus_ui::{Action, Button, ButtonAction, Container, ImageId, Label, Ui, Vector, WidgetId};

use crate::arrangement::fixed;
use crate::asio_logo;
use crate::picture::Picture;
use crate::settings_theme::tokens as t;

pub const TITLE: &str = "About Zonus";
const PAD: f32 = 20.0;
const ICON: f32 = 72.0;

/// The window's size: higher with the logo.
pub fn size(asio: bool) -> (f32, f32) {
    (440.0, if asio { 218.0 } else { 150.0 })
}

pub struct AboutView {
    ok: WidgetId,
    /// What to take from the toolkit when the window closes.
    pub images: Vec<ImageId>,
}

fn stack(direction: FlexDirection, gap: f32) -> Style {
    Style {
        display: Display::Flex,
        flex_direction: direction,
        flex_shrink: 0.0,
        gap: zonus_ui::taffy::Size::length(gap),
        ..Style::DEFAULT
    }
}

/// The rest of a row's width, the text wrapped in it.
fn text_beside() -> Style {
    Style {
        flex_grow: 1.0,
        flex_basis: length(0.0),
        min_size: zonus_ui::taffy::Size {
            width: length(0.0),
            height: auto(),
        },
        ..Style::DEFAULT
    }
}

impl AboutView {
    pub fn build(
        ui: &mut Ui,
        root: WidgetId,
        icon: Vector,
        text: &str,
        asio: bool,
    ) -> Option<Self> {
        let page = ui.add_child_styled(
            root,
            Container::with_background(t::GROUND),
            Style {
                padding: zonus_ui::taffy::Rect::length(PAD),
                size: zonus_ui::taffy::Size {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                ..stack(FlexDirection::Column, 16.0)
            },
        )?;
        let mut images = Vec::new();
        let mut line = |ui: &mut Ui, picture: Picture, text: &str, token| {
            images.push(picture.image());
            let style = Style {
                align_items: AlignItems::CENTER,
                ..stack(FlexDirection::Row, PAD)
            };
            let row = ui.add_child_styled(page, Container::new(), style)?;
            // As wide for each, so the texts start under each other.
            let place = Style {
                justify_content: JustifyContent::CENTER,
                ..fixed(length(ICON), auto())
            };
            let place = ui.add_child_styled(row, Container::new(), place)?;
            ui.add_child(place, picture)?;
            ui.add_child_styled(row, Label::new(text).with_token(token), text_beside())
        };
        let icon = Picture::new(ui, icon, zonus_ui::Size::new(ICON, ICON), "Zonus");
        line(ui, icon, text, t::NAME)?;
        if asio {
            let logo = asio_logo::picture(ui)?;
            line(ui, logo, asio_logo::NOTICE, t::HINT)?;
        }
        let end = Style {
            justify_content: JustifyContent::END,
            ..stack(FlexDirection::Row, 0.0)
        };
        let row = ui.add_child_styled(page, Container::new(), end)?;
        let ok = ui.add_child_styled(row, Button::new("OK"), fixed(length(90.0), length(26.0)))?;
        // Return and Space close the window, as they did the alert.
        ui.focus(ok);
        Some(Self { ok, images })
    }

    /// Whether `action` is a press of OK.
    pub fn closes(&self, action: &Action) -> bool {
        action.source == self.ok && action.get::<ButtonAction>().is_some()
    }
}
