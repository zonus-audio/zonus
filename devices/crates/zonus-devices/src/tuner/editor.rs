//! The tuner's editor (C++ `TunerView`). Single: a strobe ring with the note in it (still in tune,
//! spinning one way sharp and the other flat), a cents dial with its in-tune band and the needle,
//! the frequency and the cents. Poly: a column a string, lowest on the left: the cents, a meter with
//! the band and the needle, the string's note (a star when a lower string's harmonic shares it).
//! Auto shows what the device has chosen. The needles ease toward the reading; the reading itself
//! is the device's.
//!
//! One layout difference: the C++ stacks MODE and TUNING left of the two knobs; here they are the
//! controls row above them (`editor_kit`'s shape).

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{
    Border, Colour, Combo, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Ui, Widget,
    WidgetCtx,
};

use super::tunings::{MAX_STRINGS, NAMES};
use super::{
    CAPO, CLARITY_SLOT, HZ_SLOT, MODE, MODE_LABELS, Mode, REF_A, SHOWS_POLY_SLOT, STRINGS_SLOT,
    TUNING, string_slot,
};
use crate::editor_kit::{KitApp, KitEditor, KnobItem, Layout, Picture, TopItem};
use crate::pitch_tracker::note_name;

const IN_TUNE_CENTS: f32 = 3.0;
const SPAN_CENTS: f32 = 50.0;
const SEGMENTS: usize = 24;
const ARM_ORANGE: Colour = Colour::rgb(0xE8A33A);

fn ref_label(v: f64) -> String {
    format!("{} Hz", v.round())
}

fn capo_label(v: f64) -> String {
    let frets = v.round() as i32;
    if frets == 0 {
        "off".into()
    } else {
        format!("fret {frets}")
    }
}

static LAYOUT: Layout = Layout {
    size: (420, 322),
    top: &[],
    controls: &[
        TopItem::Combo {
            index: MODE,
            labels: &MODE_LABELS,
            width: 110.0,
            tooltip: "Single reads one note; Poly every open string of a strum; Auto shows \
                      whichever fits what is played",
        },
        TopItem::Gap(8.0),
        TopItem::Combo {
            index: TUNING,
            labels: &NAMES,
            width: 170.0,
            tooltip: "Which strings Poly and Auto listen for",
        },
    ],
    controls_right: false,
    knobs: &[
        KnobItem {
            index: REF_A,
            caption: "REF A",
            format: ref_label,
            bipolar: false,
        },
        KnobItem {
            index: CAPO,
            caption: "CAPO",
            format: capo_label,
            bipolar: false,
        },
    ],
    upper_knobs: &[],
    knob_inset: 3.0,
    margin: 12.0,
    meters: super::SLOTS,
};

pub static EDITOR: KitEditor<TunerView> = KitEditor {
    layout: &LAYOUT,
    hook: Some(after_update),
};

/// TUNING and CAPO only where strings are listened for (Poly and Auto).
fn after_update(app: &mut KitApp<TunerView>, ui: &mut Ui) {
    let strings = app.context.value(MODE).round() as i32 != 0;
    if let Some(id) = app.combo_of(TUNING) {
        ui.with_widget::<Combo, _>(id, |c, ctx| c.set_enabled(ctx, strings));
    }
    if let Some(id) = app.knob_of(CAPO) {
        ui.with_widget::<zonus_ui::Knob, _>(id, |k, ctx| k.set_enabled(ctx, strings));
    }
}

/// A string as the device publishes it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct StringReading {
    pub heard: bool,
    pub hz: f32,
    pub target: f32,
    pub shared: bool,
}

impl StringReading {
    pub fn cents(&self) -> f32 {
        if self.heard && self.hz > 0.0 && self.target > 0.0 {
            1200.0 * (self.hz / self.target).log2()
        } else {
            0.0
        }
    }
}

pub struct TunerView {
    ref_a: f32,
    hz: f32,
    shows_poly: bool,
    count: usize,
    strings: [StringReading; MAX_STRINGS],
    shown_cents: f32,
    strobe_phase: f32,
    shown_poly: [f32; MAX_STRINGS],
    heard_poly: [bool; MAX_STRINGS],
    texts: Vec<TextLayout>,
}

impl TunerView {
    pub fn shows_poly(&self) -> bool {
        self.shows_poly
    }

    /// The note and its cents, as the single display names them.
    pub fn note(&self) -> Option<(String, i32)> {
        (self.hz > 0.0).then(|| note_name(self.hz, self.ref_a))
    }

    pub fn shown_cents(&self) -> f32 {
        self.shown_cents
    }

    pub fn string(&self, s: usize) -> StringReading {
        self.strings[s]
    }

    pub fn shown_poly(&self, s: usize) -> f32 {
        self.shown_poly[s]
    }

    /// The line under the strings.
    pub fn poly_status(&self) -> &'static str {
        let heard = |s: &StringReading| s.heard;
        let strings = &self.strings[..self.count];
        if !strings.iter().any(heard) {
            "strum the open strings"
        } else if strings.iter().any(|s| s.heard && s.shared) {
            "* shares partials with a lower string: finish it in Single mode"
        } else {
            "tune the lowest string first"
        }
    }
}

impl Picture for TunerView {
    fn new(device: &EditorContext) -> Self {
        Self {
            ref_a: device.value(REF_A) as f32,
            hz: 0.0,
            shows_poly: false,
            count: 0,
            strings: [StringReading::default(); MAX_STRINGS],
            shown_cents: 0.0,
            strobe_phase: 0.0,
            shown_poly: [0.0; MAX_STRINGS],
            heard_poly: [false; MAX_STRINGS],
            texts: Vec::new(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        self.ref_a = device.value(REF_A) as f32;
        let _ = device.meter(CLARITY_SLOT);
        let mode = Mode::of(&[0.0, device.value(MODE)]);
        self.shows_poly = match mode {
            Mode::Poly => true,
            Mode::Single => false,
            Mode::Auto => device.meter(SHOWS_POLY_SLOT) >= 0.5,
        };
        self.count = (device.meter(STRINGS_SLOT).max(0.0) as usize).min(MAX_STRINGS);
        for s in 0..MAX_STRINGS {
            let r = StringReading {
                heard: device.meter(string_slot(s, 0)) >= 0.5,
                hz: device.meter(string_slot(s, 1)),
                target: device.meter(string_slot(s, 3)),
                shared: device.meter(string_slot(s, 4)) >= 0.5,
            };
            self.strings[s] = r;
            let was = self.heard_poly[s];
            self.heard_poly[s] = r.heard;
            if r.heard {
                let target = r.cents().clamp(-SPAN_CENTS, SPAN_CENTS);
                let shown = &mut self.shown_poly[s];
                *shown = if was {
                    *shown + (target - *shown) * 0.35
                } else {
                    target
                };
            }
        }
        self.hz = device.meter(HZ_SLOT);
        if let Some((_, cents)) = self.note() {
            let target = (cents as f32).clamp(-SPAN_CENTS, SPAN_CENTS);
            self.shown_cents += (target - self.shown_cents) * 0.35;
            self.strobe_phase += (self.shown_cents * 0.006).clamp(-0.35, 0.35);
        }
        ctx.request_layout();
        ctx.request_paint();
    }

    fn busy(&self) -> bool {
        // The strobe spins and the needles ease while a note is heard.
        self.hz > 0.0 || self.heard_poly.iter().any(|&h| h)
    }
}

impl Widget for TunerView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        let bright = Colour::rgb(0xC8CAD2);
        self.texts.clear();
        if self.shows_poly {
            for s in 0..self.count {
                let r = self.strings[s];
                let heard = self.heard_poly[s] && r.heard;
                let shown = self.shown_poly[s];
                let colour = if !heard {
                    pal.text_dim
                } else if shown.abs() <= IN_TUNE_CENTS {
                    pal.play
                } else {
                    bright
                };
                let c = shown.round() as i32;
                let cents = if heard {
                    format!("{}{c}", if c > 0 { "+" } else { "" })
                } else {
                    "-".into()
                };
                let note = format!(
                    "{}{}",
                    note_name(r.target, self.ref_a).0,
                    if r.shared { "*" } else { "" }
                );
                self.texts.push(bold_text_in(ctx, &cents, 13.0, colour));
                self.texts.push(bold_text_in(ctx, &note, 15.0, colour));
            }
            self.texts
                .push(text_in(ctx, self.poly_status(), 12.0, pal.text_dim));
        } else {
            let (note, cents) = self.note().unwrap_or(("-".into(), 0));
            let in_tune = self.hz > 0.0 && (cents as f32).abs() <= IN_TUNE_CENTS;
            let colour = if self.hz <= 0.0 {
                pal.text_dim
            } else if in_tune {
                pal.play
            } else {
                bright
            };
            self.texts.push(bold_text_in(ctx, &note, 48.0, colour));
            let line = if self.hz > 0.0 {
                format!(
                    "{:.2} Hz   {}{cents} cents",
                    self.hz,
                    if cents >= 0 { "+" } else { "" }
                )
            } else {
                "play a note".into()
            };
            self.texts.push(text_in(ctx, &line, 12.0, pal.text_dim));
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let size = ctx.size();
        let area = Rect::new(0.0, 0.0, size.w, size.h);
        if self.shows_poly {
            self.paint_poly(ctx, area);
        } else {
            self.paint_single(ctx, area);
        }
    }
}

impl TunerView {
    fn paint_single(&self, ctx: &mut PaintCtx, area: Rect) {
        let pal = Palette::of(ctx.theme());
        let have = self.hz > 0.0;
        let cents = self.note().map_or(0, |n| n.1);
        let in_tune = have && (cents as f32).abs() <= IN_TUNE_CENTS;

        // The strobe ring.
        let ring_h = 150.0f32.min(area.h * 0.6);
        let c = Point::new(area.x + area.w / 2.0, area.y + ring_h / 2.0);
        let outer = (area.w.min(ring_h)) * 0.5 - 2.0;
        let inner = outer * 0.72;
        let seg = std::f32::consts::TAU / SEGMENTS as f32;
        let colour = if !have {
            pal.divider.with_alpha(128)
        } else if in_tune {
            pal.play.with_alpha(217)
        } else {
            pal.accent.with_alpha(217)
        };
        // Each block as radial strokes across its angle: the toolkit draws lines, not sectors.
        let strokes = ((seg * outer) / 1.5).ceil().max(2.0) as usize;
        for i in (1..SEGMENTS).step_by(2) {
            let a0 = self.strobe_phase + i as f32 * seg;
            for k in 0..=strokes {
                let a = a0 + seg * k as f32 / strokes as f32;
                let (cos, sin) = (a.cos(), a.sin());
                ctx.line(
                    Point::new(c.x + (inner + 1.0) * cos, c.y + (inner + 1.0) * sin),
                    Point::new(c.x + (outer - 1.0) * cos, c.y + (outer - 1.0) * sin),
                    2.0,
                    colour,
                );
            }
        }
        for r in [outer, inner] {
            ctx.stroke(
                Rect::new(c.x - r, c.y - r, 2.0 * r, 2.0 * r),
                r,
                Border {
                    width: 1.0,
                    colour: pal.divider,
                },
            );
        }
        if let Some(note) = self.texts.first() {
            ctx.text(
                note,
                Point::new(
                    (c.x - note.width() / 2.0).round(),
                    (c.y - note.height() / 2.0).round(),
                ),
            );
        }

        // The cents dial.
        let dial = Rect::new(area.x + 20.0, area.y + ring_h + 6.0, area.w - 40.0, 42.0);
        let mid_x = dial.x + dial.w / 2.0;
        let half = dial.w / 2.0;
        for c10 in (-50..=50).step_by(10) {
            let x = mid_x + c10 as f32 / SPAN_CENTS * half;
            let major = c10 == 0;
            let y0 = if major { dial.y } else { dial.y + 6.0 };
            ctx.fill(
                Rect::new(x, y0, if major { 1.6 } else { 1.0 }, dial.y + dial.h - y0),
                pal.divider,
            );
        }
        let band = IN_TUNE_CENTS / SPAN_CENTS * half;
        ctx.fill(
            Rect::new(mid_x - band, dial.y, 2.0 * band, dial.h),
            pal.play.with_alpha(46),
        );
        if have {
            let x = mid_x + self.shown_cents / SPAN_CENTS * half;
            let c = if self.shown_cents.abs() <= IN_TUNE_CENTS {
                pal.play
            } else {
                ARM_ORANGE
            };
            ctx.fill(Rect::new(x - 1.5, dial.y - 3.0, 3.0, dial.h + 6.0), c);
        }
        if let Some(line) = self.texts.get(1) {
            ctx.text(
                line,
                Point::new(
                    (area.x + (area.w - line.width()) / 2.0).round(),
                    dial.y + dial.h + 10.0,
                ),
            );
        }
    }

    fn paint_poly(&self, ctx: &mut PaintCtx, area: Rect) {
        let pal = Palette::of(ctx.theme());
        if self.count == 0 {
            return;
        }
        let status_h = 20.0;
        let body = Rect::new(area.x, area.y, area.w, area.h - status_h);
        let col_w = (body.w / self.count as f32).floor();
        for s in 0..self.count {
            let r = self.strings[s];
            let heard = self.heard_poly[s] && r.heard;
            let shown = self.shown_poly[s];
            let in_tune = heard && shown.abs() <= IN_TUNE_CENTS;
            let col = Rect::new(body.x + s as f32 * col_w + 4.0, body.y, col_w - 8.0, body.h);
            if let Some(t) = self.texts.get(2 * s) {
                ctx.text(
                    t,
                    Point::new((col.x + (col.w - t.width()) / 2.0).round(), col.y),
                );
            }
            if let Some(t) = self.texts.get(2 * s + 1) {
                ctx.text(
                    t,
                    Point::new(
                        (col.x + (col.w - t.width()) / 2.0).round(),
                        col.y + col.h - 22.0 + (22.0 - t.height()) / 2.0,
                    ),
                );
            }
            let meter_w = 26.0f32.min(col.w);
            let top = col.y + 20.0 + 6.0;
            let bottom = col.y + col.h - 22.0 - 6.0;
            let meter = Rect::new(col.x + (col.w - meter_w) / 2.0, top, meter_w, bottom - top);
            let mid_y = meter.y + meter.h / 2.0;
            let half = meter.h / 2.0;
            ctx.stroke(
                meter,
                0.0,
                Border {
                    width: 1.0,
                    colour: pal.divider.with_alpha(if heard { 255 } else { 128 }),
                },
            );
            let band = IN_TUNE_CENTS / SPAN_CENTS * half;
            ctx.fill(
                Rect::new(meter.x, mid_y - band, meter.w, 2.0 * band),
                pal.play.with_alpha(if heard { 56 } else { 20 }),
            );
            ctx.fill(Rect::new(meter.x, mid_y, meter.w, 1.0), pal.divider);
            if heard {
                let y = mid_y - shown / SPAN_CENTS * half;
                ctx.fill(
                    Rect::new(meter.x - 3.0, y - 1.5, meter.w + 6.0, 3.0),
                    if in_tune { pal.play } else { ARM_ORANGE },
                );
            }
        }
        if let Some(t) = self.texts.last() {
            ctx.text(
                t,
                Point::new(
                    (area.x + (area.w - t.width()) / 2.0).round(),
                    area.y + area.h - status_h + (status_h - t.height()) / 2.0,
                ),
            );
        }
    }
}
