//! A send cable over the header column or the mixer's strips, and over the screen (C++
//! `sendcable::paintTarget` and `CableDrag::Overlay`):
//! every track that takes it outlined thinly in the cable's colour, every one that cannot veiled,
//! the one under the pointer outlined louder with what it says, and the cable itself hanging from
//! where it was pulled to the pointer, the way a patch cord does, with its chip beside the pointer.

use zonus_app_core::send_cable::CableScene;
use zonus_ui::{Border, Colour, PaintCtx, Point, Rect, TextLayout};

use crate::arrangement_strips::colour;
use crate::colours::with_alpha;
use crate::theme::tokens as t;

/// The pill a label or the chip sits in: `l` centred on (cx, cy).
fn pill(ctx: &mut PaintCtx, l: &TextLayout, cx: f32, cy: f32, edge: Colour, max_w: f32) {
    let w = (l.width() + 12.0).min(max_w);
    let r = Rect::new((cx - w / 2.0).round(), (cy - 9.0).round(), w, 18.0);
    ctx.rounded(r, 4.0, colour(ctx, t::PAD));
    ctx.stroke(
        r,
        4.0,
        Border {
            width: 1.0,
            colour: edge,
        },
    );
    ctx.push_clip(r, 4.0);
    let p = Point::new(
        (cx - l.width() / 2.0).round(),
        (cy - l.height() / 2.0).round(),
    );
    ctx.text(l, p);
    ctx.pop_clip();
}

/// The targets of `scene` over a column `w` wide, and the hovered one's `label`, laid out. The
/// cable itself and its chip hang over the whole screen (`CableOverlay`), so they show between
/// and beyond the views.
pub(crate) fn paint_targets(
    ctx: &mut PaintCtx,
    scene: &CableScene,
    w: f32,
    label: Option<&TextLayout>,
) {
    // S/R's own colours: green for what leaves, blue for what arrives.
    let takes = colour(
        ctx,
        if scene.receive {
            t::ACCENT
        } else {
            t::ROUTE_LEAVES
        },
    );
    let veil = colour(ctx, t::CABLE_VEIL);
    let refused = colour(ctx, t::SEND_MUTE);
    for target in &scene.targets {
        // A header row spans the column; a mixer strip is its own width.
        let (x, tw) = if target.width > 0.0 {
            (target.x, target.width)
        } else {
            (0.0, w)
        };
        let area = Rect::new(x + 1.0, target.y + 1.0, tw - 2.0, target.height - 2.0);
        if !target.allowed {
            ctx.fill(Rect::new(x, target.y, tw, target.height), veil);
        }
        if !target.hovered {
            if target.allowed {
                let edge = with_alpha(takes, 0.55);
                ctx.stroke(
                    area,
                    0.0,
                    Border {
                        width: 1.0,
                        colour: edge,
                    },
                );
            }
            continue;
        }
        let tint = if target.allowed { takes } else { refused };
        ctx.stroke(
            area,
            0.0,
            Border {
                width: 2.0,
                colour: tint,
            },
        );
        if let Some(l) = label {
            pill(ctx, l, x + tw / 2.0, target.y + 14.0, tint, tw - 6.0);
        }
    }
}

/// A send cable over the whole screen while it is in the air (C++ drags one image over every
/// window): hanging from where it was pulled to the pointer, the way a patch cord does, with its
/// chip beside the pointer. In screen coordinates.
pub struct CableOverlay {
    pub from: Point,
    pub to: Point,
    /// From the blue half: blue, else green.
    pub receive: bool,
    pub chip: Option<TextLayout>,
}

impl CableOverlay {
    /// The chip's text laid out as the views lay out a cable's texts.
    pub fn chip_layout(ui: &mut zonus_ui::Ui, text: &str) -> TextLayout {
        let ink = ui.theme().colour(t::TEXT, zonus_ui::WidgetState::default());
        ui.text_layout(
            text,
            &crate::arrangement_strips::style(10.0, true, ink),
            None,
        )
    }
}

impl zonus_ui::ScreenPaint for CableOverlay {
    fn paint(&mut self, ctx: &mut PaintCtx) {
        // S/R's own colours: green for what leaves, blue for what arrives.
        let takes = colour(
            ctx,
            if self.receive {
                t::ACCENT
            } else {
                t::ROUTE_LEAVES
            },
        );
        let (a, b) = (self.from, self.to);
        let sag = 50.0 + 0.15 * (b.x - a.x).abs();
        let (c1, c2) = (Point::new(a.x, a.y + sag), Point::new(b.x, b.y + sag));
        let curve: Vec<Point> = (0..=32)
            .map(|i| {
                let u = i as f32 / 32.0;
                let v = 1.0 - u;
                let (k0, k1, k2, k3) = (v * v * v, 3.0 * v * v * u, 3.0 * v * u * u, u * u * u);
                Point::new(
                    k0 * a.x + k1 * c1.x + k2 * c2.x + k3 * b.x,
                    k0 * a.y + k1 * c1.y + k2 * c2.y + k3 * b.y,
                )
            })
            .collect();
        ctx.polyline(&curve, 2.0, takes);
        ctx.rounded(Rect::new(a.x - 2.5, a.y - 2.5, 5.0, 5.0), 2.5, takes);
        ctx.rounded(Rect::new(b.x - 3.5, b.y - 3.5, 7.0, 7.0), 3.5, takes);
        if let Some(l) = &self.chip {
            pill(
                ctx,
                l,
                b.x + 14.0 + l.width() / 2.0,
                b.y + 18.0,
                takes,
                f32::MAX,
            );
        }
    }
}
