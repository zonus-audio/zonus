//! The cab's editor (C++ `CabView`): at the left the speaker from the front, its cone and dust cap,
//! the two microphones on it (drag one: across is POSITION from the cap to the edge, up is
//! DISTANCE, drawn to scale against the speaker), the chosen driver and its published figures under
//! it; at the right the chain's response, drawn from [`response_db`] (what the audio runs, so the
//! comb the two microphones make walks across it as one moves), and under it the driver's
//! impedance, so the amp's SPEAKER can be matched by eye. Under the picture the speaker and the two
//! microphones' lists and the second's polarity; two rows of knobs, the second microphone's under
//! the first's.
//!
//! As in C++ but for two things the kit lays out: OUTPUT sits in the second row's empty first cell
//! rather than over the plot's top right corner, and the polarity switch beside the second
//! microphone's list rather than beside its LEVEL knob. And one the C++ had by accident: its mouse
//! hit-tests a face 280 px high but paints one 266 px high, so a microphone is grabbed 7 px below
//! where it is drawn; here one face serves both.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_device_ui::spectrum::LogAxis;
use zonus_ui::{
    Border, CursorIcon, EventCtx, LayoutCtx, PaintCtx, Point, PointerButton, PointerEvent,
    PointerKind, Rect, Size, TextLayout, Widget, WidgetCtx,
};

use super::{
    INV, MIC_NAMES, NUM_MICS, OUTPUT, RES, SPEAKER_NAMES, SPK, TOP, dist, lvl, mic, pos,
    response_db, speaker_load, speaker_of,
};
use crate::bitcrusher::editor::db_label;
use crate::crossover::editor::ARM_ORANGE;
use crate::editor_kit::{KitEditor, KnobItem, Layout, Picture, PictureEdit, TopItem};
use crate::enhancer::editor::whole_hz;

const AXIS: LogAxis = LogAxis::new(40.0, 18_000.0);
const TOP_DB: f32 = 12.0;
const BOTTOM_DB: f32 = -42.0;
/// The distance the face's height stands for.
const MAX_DISTANCE_CM: f32 = 100.0;
/// The speaker panel's width, and the gap to the plot (C++ 240 and 12).
pub const FACE_W: f32 = 240.0;
const GAP: f32 = 12.0;
/// How near a microphone a press grabs it (C++ 16 px).
const GRAB_R: f32 = 16.0;
/// A list's width in the row under the picture: a third of it, less 6 px each side (C++).
const LIST_W: f32 = 220.0;
const SWITCH_W: f32 = 26.0;

fn top_label(v: f64) -> String {
    format!("{:.1} k", v / 1000.0)
}

/// "cap", "cone" or "edge" (C++ the position knob's formatter).
pub fn position_label(v: f64) -> String {
    let v = v as f32;
    if v < 0.33 {
        "cap".into()
    } else if v > 0.66 {
        "edge".into()
    } else {
        "cone".into()
    }
}

fn distance_label(v: f64) -> String {
    format!("{v:.1} cm")
}

/// "off" at the bottom of the range, where the C++ draws the microphone faded.
pub fn level_label(v: f64) -> String {
    if v <= -59.5 {
        "off".into()
    } else {
        db_label(v)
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

/// 720 x 470 in C++: the kit's knob rows are taller, so the window grows by as much and the
/// picture keeps the C++ view's 696 x 266.
static LAYOUT: Layout = Layout {
    size: (720, 526),
    top: &[],
    controls: &[
        TopItem::Gap(6.0),
        TopItem::Combo {
            index: SPK,
            labels: &SPEAKER_NAMES,
            width: LIST_W,
            tooltip: "The driver: its cone's breakup and its impedance. RESONANCE and TOP are the \
                      cabinet's and stay where they are",
        },
        TopItem::Gap(12.0),
        TopItem::Combo {
            index: mic(0),
            labels: &MIC_NAMES,
            width: LIST_W,
            tooltip: "The first microphone",
        },
        TopItem::Gap(12.0),
        TopItem::Combo {
            index: mic(1),
            labels: &MIC_NAMES,
            width: LIST_W - SWITCH_W - 4.0,
            tooltip: "The second microphone",
        },
        TopItem::Gap(4.0),
        TopItem::Switch {
            index: INV,
            label: "\u{d8}",
            width: SWITCH_W,
            tooltip: "Flip the second microphone's polarity",
        },
    ],
    controls_right: false,
    upper_knobs: &[&[
        knob(RES, "RESONANCE", whole_hz),
        knob(TOP, "TOP", top_label),
        knob(pos(0), "POS 1", position_label),
        knob(dist(0), "DIST 1", distance_label),
        knob(lvl(0), "LEVEL 1", level_label),
    ]],
    knobs: &[
        knob(OUTPUT, "OUTPUT", db_label),
        KnobItem::SPACER,
        knob(pos(1), "POS 2", position_label),
        knob(dist(1), "DIST 2", distance_label),
        knob(lvl(1), "LEVEL 2", level_label),
    ],
    knob_inset: 2.0,
    margin: 12.0,
    meters: 0,
};

pub static EDITOR: KitEditor<CabPicture> = KitEditor {
    layout: &LAYOUT,
    hook: None,
};

/// The speaker with its microphones, and the response and impedance beside it.
pub struct CabPicture {
    params: Vec<f64>,
    sr: f64,
    dragging: Option<usize>,
    hovered: Option<usize>,
    texts: Vec<TextLayout>,
    numbers: Vec<TextLayout>,
}

/// The face's centre and the cone's radius.
fn cone(face: Rect) -> (Point, f32) {
    let c = Point::new(face.x + face.w / 2.0, face.y + face.h / 2.0);
    (c, face.w.min(face.h) * 0.42)
}

impl CabPicture {
    /// The speaker's panel in a picture of `size`.
    pub fn face(size: Size) -> Rect {
        Rect::new(0.0, 0.0, FACE_W, size.h)
    }

    /// The plot's area in a picture of `size`: the response above, the impedance its lower third.
    pub fn plot(size: Size) -> Rect {
        Rect::new(FACE_W + GAP, 0.0, (size.w - FACE_W - GAP).max(1.0), size.h)
    }

    /// Where microphone `m` is drawn (C++ `micPoint`): across the cone from the cap with POSITION,
    /// up the panel with DISTANCE.
    pub fn mic_point(&self, face: Rect, m: usize) -> Point {
        let (c, radius) = cone(face);
        let p = (self.params[pos(m)] as f32).clamp(0.0, 1.0);
        let d = (self.params[dist(m)] as f32 / MAX_DISTANCE_CM).clamp(0.0, 1.0);
        Point::new(c.x + p * radius, c.y + radius * 0.55 - d * radius * 1.6)
    }

    fn mic_under(&self, face: Rect, at: Point) -> Option<usize> {
        (0..NUM_MICS).find(|m| {
            let p = self.mic_point(face, *m);
            ((p.x - at.x).powi(2) + (p.y - at.y).powi(2)).sqrt() < GRAB_R
        })
    }

    /// The position and the distance a point on the face means (C++ `mouseDrag`).
    pub fn placed_at(face: Rect, at: Point) -> (f64, f64) {
        let (c, radius) = cone(face);
        let p = ((at.x - c.x) / radius.max(1.0)).clamp(0.0, 1.0);
        let d = ((c.y + radius * 0.55 - at.y) / (radius * 1.6).max(1.0)).clamp(0.0, 1.0);
        (f64::from(p), f64::from((d * MAX_DISTANCE_CM).max(1.0)))
    }

    /// The response drawn at `hz`, dB: the chain's own (C++ `responseDb`).
    pub fn response_db(&self, hz: f32) -> f32 {
        response_db(&self.params, self.sr, f64::from(hz))
    }

    /// The impedance drawn at `hz`, ohms.
    pub fn ohms(&self, hz: f32) -> f64 {
        speaker_load(&self.params).ohms(f64::from(hz))
    }

    /// The driver's line under the speaker: its name and its maker's published figures.
    pub fn driver_line(&self) -> String {
        let v = speaker_of(&self.params);
        format!(
            "{}  \u{b7}  published {:.0} Hz, {:.1} kHz, {:.0} dB",
            v.name,
            v.documented_fs,
            v.documented_top_hz / 1000.0,
            v.sensitivity_db
        )
    }

    /// The impedance's caption: its value at resonance.
    pub fn impedance_line(&self) -> String {
        let l = speaker_load(&self.params);
        format!(
            "IMPEDANCE  \u{b7}  {} ohm at {} Hz",
            l.ohms(l.fs).round(),
            l.fs.round()
        )
    }

    fn x_for(r: Rect, hz: f32) -> f32 {
        r.x + AXIS.proportion(hz.clamp(40.0, 18_000.0)) * r.w
    }

    fn y_for(r: Rect, db: f32) -> f32 {
        r.y + (TOP_DB - db.clamp(BOTTOM_DB, TOP_DB)) / (TOP_DB - BOTTOM_DB) * r.h
    }

    fn edit(ctx: &mut EventCtx, m: usize, (p, d): (f64, f64)) {
        ctx.submit(PictureEdit::Set(pos(m), p));
        ctx.submit(PictureEdit::Set(dist(m), d));
    }

    fn paint_speaker(&self, ctx: &mut PaintCtx, pal: &Palette, r: Rect) {
        ctx.fill(r, pal.well);
        let (c, radius) = cone(r);
        let ring = |ctx: &mut PaintCtx, rad: f32, width: f32| {
            ctx.stroke(
                Rect::new(c.x - rad, c.y - rad, rad * 2.0, rad * 2.0),
                rad,
                Border {
                    width,
                    colour: pal.divider,
                },
            );
        };
        ring(ctx, radius, 1.5);
        ring(ctx, radius * 0.3, 1.0);
        if let [cap, edge, hint, driver, ..] = &self.texts[..] {
            ctx.text(
                cap,
                Point::new(c.x - cap.width() / 2.0, c.y - cap.height() / 2.0),
            );
            ctx.text(
                edge,
                Point::new(
                    c.x + radius - 4.0 - edge.width() / 2.0,
                    c.y - edge.height() / 2.0,
                ),
            );
            ctx.text(hint, Point::new(r.x + 6.0, r.y + 4.0));
            ctx.text(
                driver,
                Point::new(r.x + 6.0, r.y + r.h - 4.0 - driver.height()),
            );
        }
        for m in 0..NUM_MICS {
            let p = self.mic_point(r, m);
            let off = self.params[lvl(m)] <= -59.5;
            let colour = if m == 0 { pal.accent } else { ARM_ORANGE };
            // A line back to the cone: the distance is what makes the comb.
            let foot = Point::new(
                c.x + (self.params[pos(m)] as f32).clamp(0.0, 1.0) * radius,
                c.y + radius * 0.55,
            );
            ctx.line(p, foot, 1.0, colour.with_alpha(if off { 31 } else { 102 }));
            ctx.rounded(
                Rect::new(p.x - 7.0, p.y - 7.0, 14.0, 14.0),
                7.0,
                colour.with_alpha(if off { 64 } else { 255 }),
            );
            if self.hovered == Some(m) || self.dragging == Some(m) {
                ctx.stroke(
                    Rect::new(p.x - 9.0, p.y - 9.0, 18.0, 18.0),
                    9.0,
                    Border {
                        width: 1.5,
                        colour: pal.text,
                    },
                );
            }
            if let Some(t) = self.numbers.get(m * 2 + usize::from(off)) {
                ctx.text(t, Point::new(p.x - t.width() / 2.0, p.y - t.height() / 2.0));
            }
        }
    }

    fn paint_plot(&self, ctx: &mut PaintCtx, pal: &Palette, all: Rect) {
        ctx.fill(all, pal.well);
        let z_h = (all.h / 3.0).floor();
        let r = Rect::new(all.x, all.y, all.w, all.h - z_h);
        let z = Rect::new(all.x, all.y + all.h - z_h, all.w, z_h);
        for hz in [100.0, 250.0, 500.0, 1000.0, 2500.0, 5000.0, 10_000.0] {
            ctx.fill(
                Rect::new(Self::x_for(r, hz).round(), r.y, 1.0, r.h),
                pal.divider,
            );
        }
        ctx.fill(
            Rect::new(r.x, Self::y_for(r, 0.0).round(), r.w, 1.0),
            pal.divider,
        );
        let width = r.w.max(1.0) as usize;
        let hz_at = |px: usize| AXIS.hz_at(px as f32 / width as f32);
        ctx.push_clip(r, 0.0);
        let curve: Vec<Point> = (0..=width)
            .map(|px| Point::new(r.x + px as f32, Self::y_for(r, self.response_db(hz_at(px)))))
            .collect();
        ctx.polyline(&curve, 1.8, pal.accent);
        ctx.pop_clip();

        // The driver's impedance, 4 to 120 ohm on a log scale over the lower third.
        ctx.fill(Rect::new(z.x, z.y, z.w, 1.0), pal.divider);
        let ohms: Vec<Point> = (0..=width)
            .map(|px| {
                let t = ((self.ohms(hz_at(px)) / 4.0).ln() / (120.0f64 / 4.0).ln()).clamp(0.0, 1.0);
                Point::new(z.x + px as f32, z.y + z.h - t as f32 * z.h * 0.9)
            })
            .collect();
        ctx.polyline(&ohms, 1.4, pal.marker);
        if let [_, _, _, _, title, impedance, ..] = &self.texts[..] {
            ctx.text(title, Point::new(r.x + 6.0, r.y + 4.0));
            ctx.text(impedance, Point::new(z.x + 6.0, z.y + 2.0));
        }
    }
}

impl Picture for CabPicture {
    fn new(device: &EditorContext) -> Self {
        Self {
            params: crate::gate::values_of(device),
            sr: device.sample_rate().unwrap_or(48_000.0),
            dragging: None,
            hovered: None,
            texts: Vec::new(),
            numbers: Vec::new(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        let sr = device.sample_rate().unwrap_or(48_000.0);
        if now != self.params || sr != self.sr {
            self.params = now;
            self.sr = sr;
            ctx.request_layout();
            ctx.request_paint();
        }
    }
}

impl Widget for CabPicture {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (at, face) = (ctx.local(e.pos), Self::face(ctx.size()));
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                if let Some(m) = self.mic_under(face, at) {
                    self.dragging = Some(m);
                    ctx.capture_pointer();
                    // Through the parameters, never around them: a drag is undoable and
                    // automatable like any other move, and the knobs follow it.
                    ctx.submit(PictureEdit::Begin(pos(m)));
                    ctx.submit(PictureEdit::Begin(dist(m)));
                    Self::edit(ctx, m, Self::placed_at(face, at));
                    ctx.set_handled();
                    ctx.request_paint();
                }
            }
            PointerKind::Move => {
                if let Some(m) = self.dragging {
                    Self::edit(ctx, m, Self::placed_at(face, at));
                    ctx.set_handled();
                } else {
                    let m = self.mic_under(face, at);
                    if m != self.hovered {
                        self.hovered = m;
                        ctx.set_cursor(m.map(|_| CursorIcon::Move));
                        ctx.request_paint();
                    }
                }
            }
            PointerKind::Up(PointerButton::Primary) => {
                if let Some(m) = self.dragging.take() {
                    ctx.release_pointer();
                    ctx.submit(PictureEdit::End(pos(m)));
                    ctx.submit(PictureEdit::End(dist(m)));
                    ctx.set_handled();
                    ctx.request_paint();
                }
            }
            _ => {}
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.texts = vec![
            text_in(ctx, "CAP", 9.0, pal.text_dim),
            text_in(ctx, "EDGE", 9.0, pal.text_dim),
            text_in(ctx, "drag a microphone", 10.0, pal.text_dim),
            text_in(ctx, &self.driver_line(), 9.0, pal.text_dim),
            text_in(
                ctx,
                "RESPONSE  \u{b7}  the notches are the two microphones disagreeing",
                10.0,
                pal.text_dim,
            ),
            text_in(ctx, &self.impedance_line(), 9.0, pal.text_dim),
        ];
        // Each number bright, and faded for a microphone that is off.
        self.numbers = (1..=NUM_MICS)
            .flat_map(|m| [255u8, 89].map(|a| (m, a)))
            .map(|(m, a)| bold_text_in(ctx, &m.to_string(), 10.0, pal.text_bright.with_alpha(a)))
            .collect();
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        self.paint_speaker(ctx, &pal, Self::face(size));
        self.paint_plot(ctx, &pal, Self::plot(size));
    }
}
