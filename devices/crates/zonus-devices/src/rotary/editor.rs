//! The rotary's editor (C++ `RotaryView`): the cabinet from above, twice, the horn at the left and
//! the drum at the right, each rotor a lobe turning at its real current rate (the drum mirrored, as
//! it turns the other way), a curved arrow saying which way, the two microphones where MIC WIDTH
//! puts them (L fixed at twelve o'clock, R a handle dragged round the rim), and under each the
//! rate, marked " ..." while it ramps. The speed list above; seven knobs below.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, fill_polygon, text_in};
use zonus_ui::{
    Border, Colour, CursorIcon, EventCtx, LayoutCtx, PaintCtx, Point, PointerButton, PointerEvent,
    PointerKind, Rect, Size, TextLayout, Widget, WidgetCtx,
};

use super::{
    BALANCE, DOPPLER, DRUM_ANGLE_SLOT, DRUM_RAMP, DRUM_RATE_SLOT, HORN_ANGLE_SLOT, HORN_RAMP,
    HORN_RATE_SLOT, MIX, SPEED, SPEEDS, WIDTH, XOVER, targets,
};
use crate::editor_kit::{KitEditor, KnobItem, Layout, Picture, PictureEdit, TopItem, percent_of};
use std::f32::consts::{FRAC_PI_2, TAU};

/// The ring outside a cabinet the microphone heads live in (C++ `kMicRing`).
const MIC_RING: f32 = 19.0;
/// A caption's and a rate's strip (C++ 13 px, 2 px from the cabinet).
const STRIP: f32 = 13.0;
/// How near the right microphone's head a press grabs it.
const GRAB_R: f32 = 10.0;
/// The least turn redrawn (C++ 0.002).
const ANGLE_STEP: f32 = 0.002;

fn seconds_2(v: f64) -> String {
    format!("{v:.2} s")
}

/// C++: `v >= 1000 ? (v / 1000, 2) + " kHz" : roundToInt (v) + " Hz"`.
pub fn xover_label(v: f64) -> String {
    let v = v as f32;
    if v >= 1000.0 {
        format!("{:.2} kHz", v / 1000.0)
    } else {
        format!("{} Hz", v.round())
    }
}

/// "even" near the middle, else how far towards the drum or the horn.
pub fn balance_label(v: f64) -> String {
    let v = v as f32;
    if v.abs() < 0.02 {
        "even".into()
    } else {
        let side = if v < 0.0 { "drum" } else { "horn" };
        format!("{} {side}", (v.abs() * 100.0).round())
    }
}

/// "mono" when the microphones coincide, else the angle between them.
pub fn width_label(v: f64) -> String {
    let v = v as f32;
    if v < 0.02 {
        "mono".into()
    } else {
        format!("{}\u{b0}", (v * 180.0).round())
    }
}

const fn knob(index: usize, caption: &'static str, format: fn(f64) -> String) -> KnobItem {
    KnobItem {
        index,
        caption,
        format,
        bipolar: false,
    }
}

static LAYOUT: Layout = Layout {
    size: (640, 320),
    top: &[TopItem::Combo {
        index: SPEED,
        labels: &SPEEDS,
        width: 100.0,
        tooltip: "Slow and fast are the cabinet's two speeds. What you hear when you switch is \
                  the RAMP - the horn arrives long before the drum does",
    }],
    controls: &[],
    controls_right: false,
    knobs: &[
        knob(HORN_RAMP, "HORN RAMP", seconds_2),
        knob(DRUM_RAMP, "DRUM RAMP", seconds_2),
        knob(XOVER, "XOVER", xover_label),
        knob(DOPPLER, "DOPPLER", percent_of),
        KnobItem {
            index: BALANCE,
            caption: "BALANCE",
            format: balance_label,
            bipolar: true,
        },
        knob(WIDTH, "MIC WIDTH", width_label),
        knob(MIX, "MIX", percent_of),
    ],
    upper_knobs: &[],
    knob_inset: 3.0,
    margin: 10.0,
    meters: 4,
};

pub static EDITOR: KitEditor<CabinetView> = KitEditor {
    layout: &LAYOUT,
    hook: None,
};

/// A cabinet's centre and radius (C++ `RotaryView::Cabinet`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cabinet {
    pub centre: Point,
    pub radius: f32,
}

/// The two rotors and their microphones.
pub struct CabinetView {
    params: Vec<f64>,
    /// Turns, as the device reported them: the horn's and the drum's.
    angles: [f32; 2],
    /// Hz, as the device reported them.
    rates: [f32; 2],
    hovered: bool,
    dragging: bool,
    texts: Vec<TextLayout>,
}

impl CabinetView {
    /// The horn's cell and the drum's (C++ `resized`: the left half and the rest, 4 px in).
    pub fn areas(size: Size) -> [Rect; 2] {
        let half = (size.w / 2.0).floor();
        [
            Rect::new(4.0, 0.0, half - 8.0, size.h),
            Rect::new(half + 4.0, 0.0, size.w - half - 8.0, size.h),
        ]
    }

    /// Where a cell's cabinet sits, the caption and rate strips off first (C++ `cabinetFor`);
    /// `None` when it is too small to draw.
    pub fn cabinet(area: Rect) -> Option<Cabinet> {
        let inner = Rect::new(
            area.x,
            area.y + STRIP + 2.0,
            area.w,
            area.h - 2.0 * (STRIP + 2.0),
        );
        let radius = inner.w.min(inner.h) * 0.5 - MIC_RING;
        (radius > 6.0).then_some(Cabinet {
            centre: Point::new(inner.x + inner.w * 0.5, inner.y + inner.h * 0.5),
            radius,
        })
    }

    fn mic_head(c: Cabinet, turns: f32) -> Point {
        let a = turns * TAU - FRAC_PI_2;
        Point::new(
            c.centre.x + a.cos() * (c.radius + 10.0),
            c.centre.y + a.sin() * (c.radius + 10.0),
        )
    }

    fn width(&self) -> f32 {
        self.params[WIDTH] as f32
    }

    /// The right microphone's head in a cabinet, at the width now (C++ `rightMicAt`).
    pub fn right_mic(&self, c: Cabinet) -> Point {
        Self::mic_head(c, 0.5 * self.width())
    }

    /// Whether `p` is on the right microphone of either cabinet (C++ `overRightMic`).
    pub fn over_right_mic(&self, size: Size, p: Point) -> bool {
        Self::areas(size)
            .into_iter()
            .filter_map(Self::cabinet)
            .any(|c| distance(self.right_mic(c), p) <= GRAB_R)
    }

    /// The width a drag to `p` sets, measured round the nearer cabinet from twelve o'clock and
    /// folded past six (C++ `setWidthFromDrag`).
    pub fn width_at(size: Size, p: Point) -> Option<f32> {
        let [horn, drum] = Self::areas(size).map(Self::cabinet);
        let c = match (horn, drum) {
            (Some(h), Some(d)) => {
                if distance(p, h.centre) <= distance(p, d.centre) {
                    h
                } else {
                    d
                }
            }
            (Some(h), None) => h,
            (None, d) => d?,
        };
        let mut turns = (p.y - c.centre.y).atan2(p.x - c.centre.x) / TAU + 0.25;
        while turns < 0.0 {
            turns += 1.0;
        }
        while turns >= 1.0 {
            turns -= 1.0;
        }
        let folded = if turns > 0.5 { 1.0 - turns } else { turns };
        Some((2.0 * folded).clamp(0.0, 1.0))
    }

    /// The horn's and the drum's targets, Hz.
    fn targets(&self) -> [f32; 2] {
        let (h, d) = targets(&self.params);
        [h, d]
    }

    /// Whether rotor `r` (0 horn, 1 drum) has arrived at its speed (C++ within 0.05 Hz).
    pub fn arrived(&self, r: usize) -> bool {
        (self.rates[r] - self.targets()[r]).abs() < 0.05
    }

    /// What rotor `r`'s rate reads: "0.80 Hz", or "3.12 Hz ..." mid-ramp.
    pub fn rate_text(&self, r: usize) -> String {
        let dots = if self.arrived(r) { "" } else { " ..." };
        format!("{:.2} Hz{dots}", self.rates[r])
    }

    /// Where rotor `r` points as drawn, in turns: the drum mirrored (C++ `1 - drumAngle`).
    pub fn drawn_angle(&self, r: usize) -> f32 {
        if r == 0 {
            self.angles[0]
        } else {
            1.0 - self.angles[1]
        }
    }

    /// The lobe of a rotor pointing `turns` round from twelve o'clock: the centre and 37 points
    /// across about 50 degrees either side (C++ `lobe`).
    pub fn lobe(c: Cabinet, turns: f32) -> Vec<Point> {
        let a = turns * TAU - FRAC_PI_2;
        std::iter::once(c.centre)
            .chain((-18..=18).map(|k| {
                let t = k as f32 / 18.0 * 0.9;
                let r = c.radius * (0.35 + 0.65 * (t * 1.7).cos());
                Point::new(
                    c.centre.x + (a + t).cos() * r,
                    c.centre.y + (a + t).sin() * r,
                )
            }))
            .collect()
    }

    fn paint_rotor(&self, ctx: &mut PaintCtx, pal: &Palette, r: usize, area: Rect) {
        let colour = rotor_colour(pal, r);
        // The caption in the top strip and the rate in the bottom one, each centred in it.
        for (k, top) in [(2 * r, area.y), (2 * r + 1, area.y + area.h - STRIP)] {
            if let Some(t) = self.texts.get(k) {
                ctx.text(
                    t,
                    Point::new(
                        (area.x + (area.w - t.width()) * 0.5).round(),
                        (top + (STRIP - t.height()) * 0.5).round(),
                    ),
                );
            }
        }
        let Some(c) = Self::cabinet(area) else {
            return;
        };
        let disc = Rect::new(
            c.centre.x - c.radius,
            c.centre.y - c.radius,
            2.0 * c.radius,
            2.0 * c.radius,
        );
        ctx.rounded(disc, c.radius, pal.well);
        ctx.stroke(
            disc,
            c.radius,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        paint_arrow(ctx, pal, c, r == 0);
        let lobe = Self::lobe(c, self.drawn_angle(r));
        fill_polygon(ctx, &lobe, colour.with_alpha(89));
        let mut outline = lobe;
        outline.push(c.centre);
        ctx.polyline(&outline, 1.4, colour);

        let hot = self.hovered || self.dragging;
        if self.width() < 0.02 {
            self.paint_mic(ctx, pal, c, 0.0, 4, hot);
        } else {
            self.paint_mic(ctx, pal, c, 0.0, 5, false);
            self.paint_mic(ctx, pal, c, 0.5 * self.width(), 6, hot);
        }
    }

    /// A microphone: a stem from the rim and a pill outside it with its letter (text `label`).
    fn paint_mic(
        &self,
        ctx: &mut PaintCtx,
        pal: &Palette,
        c: Cabinet,
        turns: f32,
        label: usize,
        hot: bool,
    ) {
        let a = turns * TAU - FRAC_PI_2;
        let rim = Point::new(
            c.centre.x + a.cos() * c.radius,
            c.centre.y + a.sin() * c.radius,
        );
        let head = Self::mic_head(c, turns);
        ctx.line(rim, head, 1.6, pal.text);
        let w = if label == 4 { 24.0 } else { 14.0 };
        let pill = Rect::new(head.x - w * 0.5, head.y - 7.0, w, 14.0);
        if hot {
            ctx.rounded(
                Rect::new(pill.x - 3.0, pill.y - 3.0, pill.w + 6.0, pill.h + 6.0),
                10.0,
                pal.accent.with_alpha(115),
            );
        }
        ctx.rounded(pill, 7.0, pal.text_bright);
        if let Some(t) = self.texts.get(label) {
            ctx.text(
                t,
                Point::new(
                    (pill.x + (pill.w - t.width()) * 0.5).round(),
                    (pill.y + (pill.h - t.height()) * 0.5).round(),
                ),
            );
        }
    }
}

fn distance(a: Point, b: Point) -> f32 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

/// Which way a rotor turns: an arc at nine o'clock and its head (C++ "which way it turns").
fn paint_arrow(ctx: &mut PaintCtx, pal: &Palette, c: Cabinet, clockwise: bool) {
    const ARC_TURNS: f32 = 0.11;
    let arc_r = c.radius * 0.88;
    let mid = 0.75 * TAU - FRAC_PI_2;
    let half = ARC_TURNS * TAU;
    let (from, to) = if clockwise {
        (mid - half, mid + half)
    } else {
        (mid + half, mid - half)
    };
    let at = |t: f32| Point::new(c.centre.x + t.cos() * arc_r, c.centre.y + t.sin() * arc_r);
    let arc: Vec<Point> = (0..=16)
        .map(|k| at(from + (to - from) * k as f32 / 16.0))
        .collect();
    let dim = pal.text_dim.with_alpha(191);
    ctx.polyline(&arc, 1.6, dim);
    let tip = at(to);
    let dir = if clockwise { 1.0 } else { -1.0 };
    let tangent = Point::new(-to.sin() * dir, to.cos() * dir);
    let normal = Point::new(-tangent.y, tangent.x);
    let p = |t: f32, n: f32| {
        Point::new(
            tip.x + tangent.x * t + normal.x * n,
            tip.y + tangent.y * t + normal.y * n,
        )
    };
    fill_polygon(ctx, &[p(6.0, 0.0), p(-2.0, 3.5), p(-2.0, -3.5)], dim);
}

impl Picture for CabinetView {
    fn new(device: &EditorContext) -> Self {
        Self {
            params: crate::gate::values_of(device),
            angles: [0.0; 2],
            // What the C++ device holds before its first block.
            rates: [zonus_fx::rotary::HORN_HZ[1], zonus_fx::rotary::DRUM_HZ[1]],
            hovered: false,
            dragging: false,
            texts: Vec::new(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        let angles = [device.meter(HORN_ANGLE_SLOT), device.meter(DRUM_ANGLE_SLOT)];
        let rates = [device.meter(HORN_RATE_SLOT), device.meter(DRUM_RATE_SLOT)];
        // Every slot at 0 is a device that has run no block yet (the drum starts half a turn
        // round, so one that has run reports something else): keep what the C++ shows until then.
        let (angles, rates) = if angles.iter().chain(&rates).all(|v| *v == 0.0) {
            (self.angles, self.rates)
        } else {
            (angles, rates)
        };
        let turned = angles
            .iter()
            .zip(&self.angles)
            .any(|(a, b)| (a - b).abs() > ANGLE_STEP);
        let texts_before = [self.rate_text(0), self.rate_text(1)];
        let params_moved = now != self.params;
        self.params = now;
        self.rates = rates;
        if turned {
            self.angles = angles;
        }
        if params_moved || texts_before != [self.rate_text(0), self.rate_text(1)] {
            ctx.request_layout();
            ctx.request_paint();
        } else if turned {
            ctx.request_paint();
        }
    }
}

impl Widget for CabinetView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                if self.over_right_mic(size, p) {
                    self.dragging = true;
                    ctx.capture_pointer();
                    // One gesture for the whole drag: placing the microphone is one undo step.
                    ctx.submit(PictureEdit::Begin(WIDTH));
                    if let Some(w) = Self::width_at(size, p) {
                        ctx.submit(PictureEdit::Set(WIDTH, f64::from(w)));
                    }
                    ctx.set_handled();
                    ctx.request_paint();
                }
            }
            PointerKind::Move => {
                if self.dragging {
                    if let Some(w) = Self::width_at(size, p) {
                        ctx.submit(PictureEdit::Set(WIDTH, f64::from(w)));
                    }
                    ctx.set_handled();
                } else {
                    let over = self.over_right_mic(size, p);
                    if over != self.hovered {
                        self.hovered = over;
                        ctx.set_cursor(over.then_some(CursorIcon::Grab));
                        ctx.request_paint();
                    }
                }
            }
            PointerKind::Up(PointerButton::Primary) => {
                if self.dragging {
                    self.dragging = false;
                    ctx.release_pointer();
                    ctx.submit(PictureEdit::End(WIDTH));
                    ctx.set_handled();
                    ctx.request_paint();
                }
            }
            _ => {}
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        let rate = |ctx: &mut LayoutCtx, view: &Self, r: usize| {
            let (colour, text) = (
                if view.arrived(r) {
                    pal.text_bright
                } else {
                    pal.marker
                },
                view.rate_text(r),
            );
            if view.arrived(r) {
                text_in(ctx, &text, 9.5, colour)
            } else {
                bold_text_in(ctx, &text, 9.5, colour)
            }
        };
        self.texts = vec![
            bold_text_in(ctx, "HORN", 9.0, pal.text_dim),
            rate(ctx, self, 0),
            bold_text_in(ctx, "DRUM", 9.0, pal.text_dim),
            rate(ctx, self, 1),
            bold_text_in(ctx, "L R", 9.0, pal.panel),
            bold_text_in(ctx, "L", 9.0, pal.panel),
            bold_text_in(ctx, "R", 9.0, pal.panel),
        ];
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let areas = Self::areas(ctx.size());
        for (r, area) in areas.into_iter().enumerate() {
            self.paint_rotor(ctx, &pal, r, area);
        }
    }
}

/// The colour a rotor is drawn in: the horn the accent, the drum the play colour.
pub fn rotor_colour(pal: &Palette, r: usize) -> Colour {
    if r == 0 { pal.accent } else { pal.play }
}
