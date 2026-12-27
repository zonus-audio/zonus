//! The automation envelopes as two layers (C++ `AutomationLane::paint`,
//! `TrackHeaderColumn::paintAutomationHeaders`): the bands and their curves over the lanes' clips,
//! and the bands' header blocks over the header column. Neither takes the pointer: the lanes do,
//! asking the arrangement what is under it; an overlay's name plate is where it was painted
//! (`label_at`).

use zonus_app_core::arrangement::Uuid;
use zonus_app_core::arrangement_envelopes::{Envelope, EnvelopeHeader, EnvelopesScene};
use zonus_app_core::grid_lines::GridLineKind;
use zonus_ui::{
    Border, Colour, PaintCtx, Point, Rect, Size, TextLayout, Widget, WidgetCtx, WidgetState,
};

use crate::arrangement_strips::{colour, hline, style, vline};
use crate::colours::{from_argb, with_alpha};
use crate::theme::tokens as t;

/// The curve's colour: its own, the accent where it has none, grey while it is not in force.
fn curve_colour(e_colour: u32, in_force: bool, accent: Colour, off: Colour) -> Colour {
    match (in_force, e_colour) {
        (false, _) => with_alpha(off, 0.5),
        (true, 0) => accent,
        (true, c) => from_argb(c),
    }
}

#[derive(Default)]
pub struct Envelopes {
    scene: EnvelopesScene,
    /// Each overlay's name plate: where it is, its lane, and its name and state laid out.
    plates: Vec<Plate>,
}

struct Plate {
    rect: Rect,
    lane: Uuid,
    name: TextLayout,
    state: TextLayout,
}

impl Envelopes {
    pub fn set_scene(&mut self, ctx: &mut WidgetCtx, scene: EnvelopesScene) {
        if scene != self.scene {
            self.scene = scene;
            self.lay_out_plates(ctx);
            ctx.request_paint();
        }
    }

    /// The overlay whose name plate holds `p`, as last painted.
    pub fn label_at(&self, p: Point) -> Option<Uuid> {
        self.plates
            .iter()
            .rev()
            .find(|l| l.rect.contains(p))
            .map(|l| l.lane)
    }

    /// The plates sized to what they say: "Name (Mode)" and a margin, 70 to 260 px, 4 px in from
    /// the visible left edge (C++ `labelBounds`).
    fn lay_out_plates(&mut self, ctx: &mut WidgetCtx) {
        let theme = ctx.theme().clone();
        let ink = |k| theme.colour(k, WidgetState::default());
        let (on, off, record) = (ink(t::TEXT), ink(t::TEXT_MUTED), ink(t::RECORD));
        self.plates = (self.scene.envelopes.iter())
            .filter_map(|e| Some((e, e.label.as_ref()?)))
            .map(|(e, l)| {
                let mut text = |s: &str, c| ctx.text_layout(s, &style(10.0, false, c), None);
                let name = text(&l.name, if l.on { on } else { off });
                let state = text(&l.state, if l.loud { record } else { off });
                let whole = text(&format!("{} {}   ", l.name, l.state), on).width();
                let w = (whole + 26.0).clamp(70.0, 260.0);
                Plate {
                    rect: Rect::new(4.0, e.y + l.y, w, l.height),
                    lane: e.lane,
                    name,
                    state,
                }
            })
            .collect();
    }

    /// An overlay's plate, drawn last so the curve never crosses it: a solid-ish ground over the
    /// waveform, the curve's colour as its rim and swatch, the name, and the state in brackets
    /// when it fits.
    fn paint_plate(ctx: &mut PaintCtx, plate: &Plate, curve: Colour) {
        let r = plate.rect;
        let window = colour(ctx, zonus_ui::tokens::WINDOW);
        ctx.rounded(r, 3.0, with_alpha(window, 0.85));
        let rim = Border {
            width: 1.0,
            colour: with_alpha(curve, 0.55),
        };
        ctx.stroke(r, 3.0, rim);
        let swatch = Rect::new(r.x + 5.0, r.y + (r.h - 7.0) / 2.0, 7.0, 7.0);
        ctx.rounded(swatch, 2.0, curve);
        let x = r.x + 5.0 + 8.0 + 4.0;
        let mid = |t: &TextLayout| r.y + (r.h - t.height()) / 2.0;
        ctx.push_clip(Rect::new(x, r.y, (r.x + r.w - 5.0 - x).max(0.0), r.h), 0.0);
        ctx.text(&plate.name, Point::new(x, mid(&plate.name)));
        let after = plate.name.width() + 4.0;
        if r.w - 5.0 - (x - r.x) > after + 8.0 {
            ctx.text(&plate.state, Point::new(x + after, mid(&plate.state)));
        }
        ctx.pop_clip();
    }

    fn paint_band(
        ctx: &mut PaintCtx,
        e: &Envelope,
        lines: &[zonus_app_core::arrangement::GridLine],
    ) {
        let w = ctx.size().w;
        if !e.overlay {
            ctx.fill(Rect::new(0.0, e.y, w, e.height), colour(ctx, t::LANE));
            hline(ctx, e.y, 0.0, w, colour(ctx, t::DIVIDER));
            let (sub, bar) = (colour(ctx, t::ENVELOPE_SUB), colour(ctx, t::GRID_BAR));
            for l in lines {
                let c = if l.kind == GridLineKind::Bar {
                    bar
                } else {
                    sub
                };
                vline(ctx, l.x, e.y, e.y + e.height, c);
            }
            hline(
                ctx,
                e.y + e.neutral,
                0.0,
                w,
                colour(ctx, t::ENVELOPE_NEUTRAL),
            );
        }
        let c = curve_colour(
            e.colour,
            e.in_force,
            colour(ctx, t::ACCENT),
            colour(ctx, t::TEXT_SECONDARY),
        );
        let points: Vec<Point> = e
            .curve
            .iter()
            .map(|&(x, y)| Point::new(x, e.y + y))
            .collect();
        // Thicker over a waveform, where a thin line is lost.
        ctx.polyline(&points, if e.overlay { 2.5 } else { 1.5 }, c);
        let handle = Border {
            width: 1.0,
            colour: with_alpha(c, 0.45),
        };
        for &(x, y) in &e.bends {
            ctx.stroke(Rect::new(x - 3.0, e.y + y - 3.0, 6.0, 6.0), 3.0, handle);
        }
        let hot = colour(ctx, t::TEXT);
        for n in &e.nodes {
            let r = Rect::new(n.x - 4.0, e.y + n.y - 4.0, 8.0, 8.0);
            ctx.rounded(
                r,
                if n.hold { 0.0 } else { 4.0 },
                if n.selected { hot } else { c },
            );
        }
        if e.writing {
            Self::paint_write_pass(ctx, e, w);
        }
    }

    /// What a write pass is performing, while it performs it (C++ `AutomationLane::paint`): the
    /// pass in the record colour over the curve it will replace, and a frame on the band, 2 px
    /// inside its top and bottom, so a pass that has not moved the curve yet is still seen.
    fn paint_write_pass(ctx: &mut PaintCtx, e: &Envelope, w: f32) {
        let rec = colour(ctx, t::RECORD);
        if e.write_pass.len() > 1 {
            let points: Vec<Point> = (e.write_pass.iter())
                .map(|&(x, y)| Point::new(x, e.y + y))
                .collect();
            ctx.polyline(&points, 2.0, rec);
        }
        let frame = with_alpha(rec, 0.55);
        let (top, h) = (e.y + 1.0, (e.height - 2.0).max(0.0));
        ctx.fill(Rect::new(0.0, top, w, 2.0), frame);
        ctx.fill(Rect::new(0.0, top + h - 2.0, w, 2.0), frame);
        ctx.fill(Rect::new(0.0, top + 2.0, 2.0, (h - 4.0).max(0.0)), frame);
        ctx.fill(
            Rect::new(w - 2.0, top + 2.0, 2.0, (h - 4.0).max(0.0)),
            frame,
        );
    }
}

impl Widget for Envelopes {
    /// The theme changed: the plates' text is laid out again in its colours.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        self.lay_out_plates(ctx);
    }

    fn hit_test(&self, _: Point, _: Size) -> bool {
        false
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let Size { w, h } = ctx.size();
        ctx.push_clip(Rect::new(0.0, 0.0, w, h), 0.0);
        for e in &self.scene.envelopes {
            ctx.push_clip(Rect::new(0.0, e.y, w, e.height), 0.0);
            Self::paint_band(ctx, e, &self.scene.lines);
            ctx.pop_clip();
        }
        let (accent, off) = (colour(ctx, t::ACCENT), colour(ctx, t::TEXT_SECONDARY));
        for plate in &self.plates {
            let Some(e) = self.scene.envelopes.iter().find(|e| e.lane == plate.lane) else {
                continue;
            };
            let curve = curve_colour(e.colour, e.in_force, accent, off);
            ctx.push_clip(Rect::new(0.0, e.y, w, e.height), 0.0);
            Self::paint_plate(ctx, plate, curve);
            ctx.pop_clip();
        }
        ctx.pop_clip();
    }
}

/// The bands' header blocks: a swatch, the name, and the mode once it is past Read.
#[derive(Default)]
pub struct EnvelopeHeaders {
    blocks: Vec<EnvelopeHeader>,
    texts: Vec<(TextLayout, Option<TextLayout>)>,
}

impl EnvelopeHeaders {
    pub fn set_blocks(&mut self, ctx: &mut WidgetCtx, blocks: Vec<EnvelopeHeader>) {
        if blocks == self.blocks {
            return;
        }
        let theme = ctx.theme().clone();
        let ink = |k| theme.colour(k, WidgetState::default());
        let (on, off, record) = (ink(t::TEXT), ink(t::TEXT_MUTED), ink(t::RECORD));
        self.texts = blocks
            .iter()
            .map(|b| {
                let name = ctx.text_layout(
                    &b.name,
                    &style(11.0, false, if b.on { on } else { off }),
                    None,
                );
                let ink = if b.quiet { off } else { record };
                let mode = (!b.mode.is_empty())
                    .then(|| ctx.text_layout(&b.mode, &style(10.0, false, ink), None));
                (name, mode)
            })
            .collect();
        self.blocks = blocks;
        ctx.request_paint();
    }
}

impl Widget for EnvelopeHeaders {
    /// The theme changed: the text laid out in the old one's colours is laid out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        let blocks = std::mem::take(&mut self.blocks);
        self.set_blocks(ctx, blocks);
    }

    fn hit_test(&self, _: Point, _: Size) -> bool {
        false
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let Size { w, h } = ctx.size();
        ctx.push_clip(Rect::new(0.0, 0.0, w, h), 0.0);
        let (ground, divider, accent) = (
            colour(ctx, t::ENVELOPE_HEADER),
            colour(ctx, t::DIVIDER),
            colour(ctx, t::ACCENT),
        );
        let rim = Border {
            width: 1.0,
            colour: with_alpha(Colour::rgb(0x000000), 0.3),
        };
        for (b, (name, mode)) in self.blocks.iter().zip(&self.texts) {
            ctx.push_clip(Rect::new(0.0, b.y, w, b.height), 0.0);
            ctx.fill(Rect::new(0.0, b.y + 1.0, w, b.height - 2.0), ground);
            hline(ctx, b.y, 0.0, w, divider);
            // The name row: 14 px under a 2 px inset, the 8 px swatch centred in its first 12.
            let (x, row) = (10.0, b.y + 2.0);
            let own = if b.colour != 0 {
                from_argb(b.colour)
            } else {
                accent
            };
            let swatch = Rect::new(x + 2.0, row + 3.0, 8.0, 8.0);
            ctx.rounded(swatch, 2.0, if b.on { own } else { with_alpha(own, 0.35) });
            ctx.stroke(swatch, 2.0, rim);
            ctx.text(
                name,
                Point::new(x + 16.0, row + (14.0 - name.height()) / 2.0),
            );
            if let Some(m) = mode
                && b.height - 4.0 - 14.0 >= 12.0
            {
                ctx.text(
                    m,
                    Point::new(x + 16.0, row + 14.0 + (12.0 - m.height()) / 2.0),
                );
            }
            ctx.pop_clip();
        }
        ctx.pop_clip();
    }
}
