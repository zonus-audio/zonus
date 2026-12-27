//! Dynamic distortion's editor (C++ `DynamicDistortionView`): on the left the drive each frequency
//! gets (the emphasis band, drawn from the same coefficients the audio runs; drag it to move its
//! frequency and its gain), on the right the clip shape with the shaper's input peak riding it;
//! above them the band's type, the shape and the channels; below, seven knobs.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_device_ui::spectrum::LogAxis;
use zonus_ui::{
    Border, Colour, EventCtx, LayoutCtx, PaintCtx, Point, PointerButton, PointerEvent, PointerKind,
    Rect, Size, TextLayout, Widget, WidgetCtx,
};

use super::{
    BIAS, CHANNELS, DRIVE, FFREQ, FGAIN, FILTER_TYPES, FQ, FTYPE, MIX, MONO, OUTPUT, PEAK_SLOT,
    SHAPE, SHAPES, band, bias, character, drive_db, emphasis,
};
use crate::db::db_to_gain;
use crate::editor_kit::{KitEditor, KnobItem, Layout, Picture, PictureEdit, TopItem, percent_of};
use zonus_fx::saturation::saturate;

const AXIS: LogAxis = LogAxis::new(30.0, 18_000.0);
const DRIVE_TOP: f32 = 26.0;
const DRIVE_FLOOR: f32 = -26.0;
const SCALE_H: f32 = 13.0;
/// The band's colour (`theme::punch`).
const PUNCH: Colour = Colour::rgb(0xF2A33A);

pub fn hz_label(v: f64) -> String {
    if v >= 1000.0 {
        format!("{:.1} kHz", v / 1000.0)
    } else {
        format!("{} Hz", v.round())
    }
}

fn signed_db(v: f64) -> String {
    format!("{}{v:.1} dB", if v > 0.0 { "+" } else { "" })
}

fn q_label(v: f64) -> String {
    format!("{v:.2}")
}

fn drive_label(v: f64) -> String {
    format!("{v:.1} dB")
}

fn bias_label(v: f64) -> String {
    if v.abs() < 0.02 {
        "even".into()
    } else {
        format!("{v:.2}")
    }
}

const fn knob(
    index: usize,
    caption: &'static str,
    format: fn(f64) -> String,
    bipolar: bool,
) -> KnobItem {
    KnobItem {
        index,
        caption,
        format,
        bipolar,
    }
}

static LAYOUT: Layout = Layout {
    size: (700, 380),
    top: &[
        TopItem::Combo {
            index: FTYPE,
            labels: &FILTER_TYPES,
            width: 92.0,
            tooltip: "The shape of the drive-versus-frequency curve",
        },
        TopItem::Gap(6.0),
        TopItem::Combo {
            index: SHAPE,
            labels: &SHAPES,
            width: 100.0,
            tooltip: "The clip shape, gentle to harsh. The curve on the right is this choice drawn \
                      - a name says nothing about where the corner is",
        },
        TopItem::Gap(6.0),
        TopItem::Combo {
            index: MONO,
            labels: &CHANNELS,
            width: 84.0,
            tooltip: "Mono sums before the shaper, so the two sides distort as one signal instead \
                      of making their own uncorrelated harmonics",
        },
    ],
    controls: &[],
    controls_right: false,
    knobs: &[
        knob(FFREQ, "FREQ", hz_label, false),
        knob(FGAIN, "DRIVE HERE", signed_db, true),
        knob(FQ, "Q", q_label, false),
        knob(DRIVE, "DRIVE", drive_label, false),
        knob(BIAS, "BIAS", bias_label, true),
        knob(MIX, "MIX", percent_of, false),
        knob(OUTPUT, "OUTPUT", signed_db, true),
    ],
    upper_knobs: &[],
    knob_inset: 3.0,
    margin: 10.0,
    meters: 1,
};

pub static EDITOR: KitEditor<DriveView> = KitEditor {
    layout: &LAYOUT,
    hook: None,
};

/// The drive per frequency and the clip shape.
pub struct DriveView {
    params: Vec<f64>,
    rate: f64,
    peak: f32,
    dragging: bool,
    labels: Vec<TextLayout>,
    titles: Option<(TextLayout, TextLayout, TextLayout)>,
}

impl DriveView {
    fn areas(size: Size) -> (Rect, Rect) {
        let h = (size.h - SCALE_H - 12.0).max(1.0);
        let curve_w = 150.0f32.min(size.w / 3.0);
        let curve = Rect::new(size.w - curve_w, 0.0, curve_w, h);
        (
            Rect::new(0.0, 0.0, (size.w - curve_w - 10.0).max(1.0), h),
            curve,
        )
    }

    fn x_for(area: Rect, hz: f32) -> f32 {
        area.x + AXIS.proportion(hz) * area.w
    }

    fn y_for(area: Rect, db: f32) -> f32 {
        area.y + (DRIVE_TOP - db) / (DRIVE_TOP - DRIVE_FLOOR) * area.h
    }

    /// The drive the band gives at `hz`, dB (C++ `driveAtDb`).
    pub fn drive_at_db(&self, hz: f32) -> f32 {
        let (kind, f, q, g) = emphasis(&self.params);
        let c = band(kind, f, q, g, self.rate);
        let at = f64::from(hz.clamp(1.0, (self.rate * 0.499) as f32));
        let m = c.magnitude(self.rate, at) as f32;
        if m > 0.0 {
            (20.0 * m.log10()).max(-60.0)
        } else {
            -60.0
        }
    }

    /// The clip shape at `x` (the drive applied), as the audio runs it.
    pub fn shape_at(&self, x: f32) -> f32 {
        let g = db_to_gain(drive_db(&self.params));
        saturate(character(&self.params), x * g, bias(&self.params))
    }

    pub fn peak(&self) -> f32 {
        self.peak
    }

    fn drag_to(&self, ctx: &mut EventCtx, p: Point) {
        let (area, _) = Self::areas(ctx.size());
        let t = ((p.x - area.x) / area.w.max(1.0)).clamp(0.0, 1.0);
        let hz = AXIS.hz_at(t).clamp(20.0, 20_000.0);
        let db = DRIVE_TOP
            - ((p.y - area.y) / area.h.max(1.0)).clamp(0.0, 1.0) * (DRIVE_TOP - DRIVE_FLOOR);
        ctx.submit(PictureEdit::Set(FFREQ, f64::from(hz)));
        ctx.submit(PictureEdit::Set(FGAIN, f64::from(db.clamp(-24.0, 24.0))));
    }
}

impl Picture for DriveView {
    fn new(device: &EditorContext) -> Self {
        Self {
            params: crate::gate::values_of(device),
            rate: device.sample_rate().unwrap_or(48_000.0),
            peak: 0.0,
            dragging: false,
            labels: Vec::new(),
            titles: None,
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        let rate = device.sample_rate().unwrap_or(48_000.0);
        if now != self.params || rate != self.rate {
            (self.params, self.rate) = (now, rate);
            ctx.request_paint();
        }
        // The peak rises at once and eases down (C++ 0.3 of the way a tick).
        let p = device.meter(PEAK_SLOT);
        let shown = if p > self.peak {
            p
        } else {
            self.peak + (p - self.peak) * 0.3
        };
        if (shown - self.peak).abs() > 1.0e-4 {
            self.peak = shown;
            ctx.request_paint();
        }
    }

    fn busy(&self) -> bool {
        self.peak > 1.0e-3
    }
}

impl Widget for DriveView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let p = ctx.local(e.pos);
        let (area, _) = Self::areas(ctx.size());
        match e.kind {
            PointerKind::Down(PointerButton::Primary) if area.contains(p) => {
                self.dragging = true;
                ctx.capture_pointer();
                ctx.submit(PictureEdit::Begin(FFREQ));
                ctx.submit(PictureEdit::Begin(FGAIN));
                self.drag_to(ctx, p);
                ctx.set_handled();
            }
            PointerKind::Move if self.dragging => {
                self.drag_to(ctx, p);
                ctx.set_handled();
            }
            PointerKind::Up(PointerButton::Primary) if self.dragging => {
                self.dragging = false;
                ctx.release_pointer();
                ctx.submit(PictureEdit::End(FFREQ));
                ctx.submit(PictureEdit::End(FGAIN));
                ctx.set_handled();
            }
            _ => {}
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.labels = [100.0, 1000.0, 10_000.0]
            .iter()
            .map(|hz| text_in(ctx, &hz_label(*hz), 10.0, pal.text_dim))
            .collect();
        self.titles = Some((
            bold_text_in(ctx, "DRIVE PER FREQUENCY", 10.0, pal.text_dim),
            text_in(
                ctx,
                "more drive here means this range is squashed the most, so a boost is a CUT in the tone",
                9.5,
                pal.text_dim,
            ),
            bold_text_in(ctx, "CLIP SHAPE", 10.0, pal.text_dim),
        ));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let (area, curve) = Self::areas(size);
        let frame = |ctx: &mut PaintCtx, r: Rect| {
            ctx.stroke(
                r,
                0.0,
                Border {
                    width: 1.0,
                    colour: pal.divider,
                },
            )
        };
        ctx.fill(area, pal.well);
        for hz in [100.0, 1000.0, 10_000.0] {
            ctx.fill(
                Rect::new(Self::x_for(area, hz).round(), area.y, 1.0, area.h),
                pal.divider.with_alpha(102),
            );
        }
        for db in [24.0, 12.0, 0.0, -12.0, -24.0] {
            let a = if db == 0.0 { 230 } else { 102 };
            ctx.fill(
                Rect::new(area.x, Self::y_for(area, db).round(), area.w, 1.0),
                pal.divider.with_alpha(a),
            );
        }
        ctx.push_clip(area, 0.0);
        let zero = Self::y_for(area, 0.0);
        let mut pts = Vec::new();
        for px in (0..=area.w as usize).step_by(2) {
            let x = area.x + px as f32;
            let hz = AXIS.hz_at((x - area.x) / area.w.max(1.0));
            let y = Self::y_for(area, self.drive_at_db(hz));
            let (lo, hi) = if y < zero { (y, zero) } else { (zero, y) };
            ctx.fill(Rect::new(x, lo, 2.0, hi - lo), PUNCH.with_alpha(46));
            pts.push(Point::new(x, y));
        }
        ctx.polyline(&pts, 1.8, PUNCH);
        let (_, f, _, g) = emphasis(&self.params);
        let handle = Point::new(Self::x_for(area, f), Self::y_for(area, g));
        let r = Rect::new(handle.x - 6.0, handle.y - 6.0, 12.0, 12.0);
        if self.dragging {
            ctx.rounded(r, 6.0, pal.text);
        } else {
            ctx.stroke(
                r,
                6.0,
                Border {
                    width: 1.5,
                    colour: PUNCH,
                },
            );
        }
        ctx.pop_clip();
        frame(ctx, area);
        if let Some((title, hint, shape_title)) = &self.titles {
            ctx.text(title, Point::new(area.x + 6.0, area.y + 4.0));
            ctx.text(hint, Point::new(area.x + 6.0, area.y + 18.0));
            ctx.text(shape_title, Point::new(curve.x + 6.0, curve.y + 4.0));
        }
        for (hz, t) in [100.0, 1000.0, 10_000.0].iter().zip(&self.labels) {
            let x = (Self::x_for(area, *hz) - t.width() / 2.0).round();
            ctx.text(t, Point::new(x, area.y + area.h + 2.0));
        }

        ctx.fill(curve, pal.well);
        let (cx, cy) = (curve.x + curve.w / 2.0, curve.y + curve.h / 2.0);
        let half = curve.w.min(curve.h) * 0.5 - 6.0;
        ctx.fill(
            Rect::new(curve.x + 3.0, cy.round(), curve.w - 6.0, 1.0),
            pal.divider.with_alpha(128),
        );
        ctx.fill(
            Rect::new(cx.round(), curve.y + 3.0, 1.0, curve.h - 6.0),
            pal.divider.with_alpha(128),
        );
        ctx.push_clip(curve, 0.0);
        let shape: Vec<Point> = (0..=160)
            .map(|i| {
                let x = -1.0 + 2.0 * i as f32 / 160.0;
                let y = self.shape_at(x).clamp(-1.4, 1.4);
                Point::new(cx + x * half, cy - y * half)
            })
            .collect();
        ctx.polyline(&shape, 1.8, pal.accent);
        let at = self.peak.clamp(0.0, 1.0);
        if at > 0.001 {
            let y = self.shape_at(at).clamp(-1.4, 1.4);
            let c = Point::new(cx + at * half, cy - y * half);
            ctx.stroke(
                Rect::new(c.x - 4.5, c.y - 4.5, 9.0, 9.0),
                4.5,
                Border {
                    width: 1.5,
                    colour: pal.play,
                },
            );
        }
        ctx.pop_clip();
        frame(ctx, curve);
    }
}
