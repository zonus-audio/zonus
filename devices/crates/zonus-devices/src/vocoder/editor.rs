//! The vocoder's editor (C++ `VocoderView`): the band count, the analysis channel, FREEZE and the
//! modulator's meter across the top; the modulator band by band (each band's envelope, orange while
//! frozen), or, with nothing arriving on the sidechain, what to do about it; then two rows of
//! knobs.
//!
//! Beyond the C++ view, which left MIX to nothing: a MIX knob among the bottom row's, so every
//! parameter has a control.
//!
//! The C++ view tells a sidechain that is routed but silent from one that is not routed at all;
//! a plug-in is not told whether its port is connected, so this one says what both need.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{Border, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Widget, WidgetCtx};

use super::{
    ANALYSIS, ATTACK, BAND_NAMES, BAND_SLOT, BANDS, CHANNELS, DECAY, FREEZE, HP_MIX, LEVEL_SLOT,
    MAX_BANDS, MAX_HZ, MIN_HZ, MIX, OUTPUT, PRESENT_SLOT, RESO, SHIFT, TILT, WIDTH, analysis_hz,
    band_count,
};
use crate::compressor::editor::db_label;
use crate::compressor::gain_to_db;
use crate::crossover::editor::{ARM_ORANGE, MUTE};
use crate::editor_kit::{KitApp, KitEditor, KnobItem, Layout, Picture, TopItem, percent_of};

fn short_hz(hz: f32) -> String {
    if hz >= 1000.0 {
        format!("{:.1}k", hz / 1000.0)
    } else {
        format!("{}", hz.round())
    }
}

fn min_label(v: f64) -> String {
    format!("{} Hz", v.round())
}

fn max_label(v: f64) -> String {
    format!("{:.1} kHz", v / 1000.0)
}

/// RESONANCE reads as the Q it makes, which depends on the band layout too; the hook rewrites it.
fn reso_label(v: f64) -> String {
    percent_of(v)
}

fn shift_label(v: f64) -> String {
    if v.abs() < 0.005 {
        return "none".into();
    }
    let body = if (v - v.round()).abs() < 0.005 {
        format!("{}", v.round())
    } else {
        format!("{v:.2}")
    };
    format!("{}{body} st", if v > 0.0 { "+" } else { "" })
}

fn hp_label(v: f64) -> String {
    if v < 0.005 {
        "off".into()
    } else {
        percent_of(v)
    }
}

pub fn ms_label(v: f64) -> String {
    crate::compressor::editor::ms_label(v)
}

fn tilt_label(v: f64) -> String {
    if v.abs() < 0.02 {
        "flat".into()
    } else {
        format!("{}{:.1} dB", if v > 0.0 { "+" } else { "" }, v * 12.0)
    }
}

fn width_label(v: f64) -> String {
    if v < 0.02 {
        "mono".into()
    } else {
        percent_of(v)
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
    size: (680, 400),
    top: &[
        TopItem::Combo {
            index: BANDS,
            labels: &BAND_NAMES,
            width: 94.0,
            tooltip: "More bands is more intelligible and more expensive; fewer is the coarse, \
                      robotic sound of an early vocoder",
        },
        TopItem::Gap(6.0),
        TopItem::Combo {
            index: ANALYSIS,
            labels: &CHANNELS,
            width: 86.0,
            tooltip: "Which side of the sidechain the analysis listens to. Mono sums both, which \
                      hears a voice however it happens to be routed",
        },
        TopItem::Gap(12.0),
        TopItem::Switch {
            index: FREEZE,
            label: "FREEZE",
            width: 66.0,
            tooltip: "Lock the band envelopes, holding whatever vowel was in flight",
        },
        TopItem::Gap(14.0),
        TopItem::Meter {
            slot: LEVEL_SLOT,
            caption: "MODULATOR",
            width: 150.0,
        },
    ],
    controls: &[],
    controls_right: false,
    upper_knobs: &[&[
        knob(MIN_HZ, "MIN", min_label, false),
        knob(MAX_HZ, "MAX", max_label, false),
        knob(RESO, "RESONANCE", reso_label, false),
        knob(SHIFT, "SHIFT", shift_label, true),
        knob(HP_MIX, "HP MIX", hp_label, false),
    ]],
    knobs: &[
        knob(ATTACK, "ATTACK", ms_label, false),
        knob(DECAY, "DECAY", ms_label, false),
        knob(TILT, "TILT", tilt_label, true),
        knob(WIDTH, "WIDTH", width_label, false),
        knob(MIX, "MIX", percent_of, false),
        knob(OUTPUT, "OUTPUT", db_label, true),
    ],
    knob_inset: 3.0,
    margin: 10.0,
    meters: MAX_BANDS + 2,
};

pub static EDITOR: KitEditor<BandsView> = KitEditor {
    layout: &LAYOUT,
    hook: Some(after_update),
};

/// RESONANCE shows the Q every band runs at (C++: "Q " and the device's `bandQ`).
fn after_update(app: &mut KitApp<BandsView>, ui: &mut zonus_ui::Ui) {
    let p = crate::gate::values_of(&app.context);
    let q = super::band_q(&p);
    if let Some(id) = app.knob_of(RESO) {
        ui.with_widget::<zonus_ui::Knob, _>(id, |k, ctx| {
            k.set_format(ctx, move |_| format!("Q {q:.1}"));
        });
    }
}

/// The band meters, the modulator's meter, and the advice when nothing arrives.
pub struct BandsView {
    params: Vec<f64>,
    /// Each band's envelope as drawn: rising at once, falling by a third each update.
    shown: [f32; MAX_BANDS],
    present: bool,
    texts: Vec<TextLayout>,
}

impl BandsView {
    /// The meters' area: the picture, less the room above the knobs the C++ leaves.
    pub fn meters(size: Size) -> Rect {
        Rect::new(0.0, 0.0, size.w, (size.h - 4.0).max(1.0))
    }

    pub fn shown(&self) -> [f32; MAX_BANDS] {
        self.shown
    }

    pub fn present(&self) -> bool {
        self.present
    }

    fn frozen(&self) -> bool {
        self.params[FREEZE] as f32 > 0.5
    }
}

impl Picture for BandsView {
    fn new(device: &EditorContext) -> Self {
        Self {
            params: crate::gate::values_of(device),
            shown: [0.0; MAX_BANDS],
            present: false,
            texts: Vec::new(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        if now != self.params {
            self.params = now;
            ctx.request_layout();
            ctx.request_paint();
        }
        let mut moved = false;
        for b in 0..MAX_BANDS {
            let now = device.meter(BAND_SLOT + b);
            let s = &mut self.shown[b];
            let next = if now > *s {
                now
            } else {
                *s + (now - *s) * 0.35
            };
            if (next - *s).abs() > 1e-6 {
                moved = true;
            }
            *s = next;
        }
        let present = device.meter(PRESENT_SLOT) > 0.5;
        if present != self.present {
            self.present = present;
            ctx.request_layout();
            moved = true;
        }
        if moved {
            ctx.request_paint();
        }
    }

    fn busy(&self) -> bool {
        self.shown.iter().any(|s| *s > 1e-4)
    }
}

impl Widget for BandsView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        let count = band_count(&self.params);
        self.texts = vec![
            bold_text_in(
                ctx,
                &short_hz(analysis_hz(&self.params, 0)),
                8.5,
                pal.text_dim,
            ),
            bold_text_in(
                ctx,
                &short_hz(analysis_hz(&self.params, count - 1)),
                8.5,
                pal.text_dim,
            ),
            bold_text_in(
                ctx,
                if self.frozen() {
                    "FROZEN - the bands are holding the last vowel"
                } else {
                    "the modulator, band by band"
                },
                9.0,
                pal.text_dim,
            ),
            bold_text_in(ctx, "NO MODULATOR ARRIVING", 13.0, MUTE),
        ];
        let advice = [
            "A vocoder shapes what is on this track with a SECOND signal - usually a voice - and \
             that second signal arrives on the sidechain. With nothing there, every band is shut \
             and the output is silence.",
            "Route the voice to this device's sidechain input, start playback, and check the \
             source track is neither silent nor muted. The meter beside FREEZE shows the \
             modulator arriving; if it moves, the routing is right.",
            "What is on the track itself is the carrier: a pad, a saw, a guitar.",
        ];
        for line in advice {
            let style = zonus_ui::TextStyle {
                size: 10.5,
                colour: pal.text_dim,
                ..ctx.theme().text(
                    zonus_ui::tokens::TEXT_BODY,
                    zonus_ui::WidgetState::default(),
                )
            };
            let width = ctx.size().w - 52.0;
            self.texts
                .push(ctx.text_layout(line, &style, Some(width.max(40.0))));
        }
        let _ = text_in;
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let frame = |ctx: &mut PaintCtx, r: Rect| {
            ctx.stroke(
                r,
                0.0,
                Border {
                    width: 1.0,
                    colour: pal.divider,
                },
            );
        };
        let area = Self::meters(size);
        ctx.fill(area, pal.well);
        if !self.present {
            ctx.fill(area, MUTE.with_alpha(41));
            let mut y = area.y + 18.0;
            if let Some(t) = self.texts.get(3) {
                ctx.text(
                    t,
                    Point::new((area.x + (area.w - t.width()) / 2.0).round(), y),
                );
                y += t.height() + 10.0;
            }
            for t in self.texts.iter().skip(4) {
                ctx.text(
                    t,
                    Point::new((area.x + (area.w - t.width()) / 2.0).round(), y),
                );
                y += t.height() + 8.0;
            }
            frame(ctx, area);
            return;
        }
        let count = band_count(&self.params);
        let w = (area.w / count as f32).floor().max(1.0);
        let left = area.x + ((area.w - w * count as f32) / 2.0).floor();
        let colour = if self.frozen() { ARM_ORANGE } else { pal.play };
        for b in 0..count {
            let cell = Rect::new(
                left + b as f32 * w + 1.0,
                area.y + 4.0,
                w - 2.0,
                area.h - 8.0,
            );
            ctx.fill(cell, pal.divider.with_alpha(128));
            let db = gain_to_db(self.shown[b], -54.0);
            let t = ((db + 54.0) / 54.0).clamp(0.0, 1.0);
            let h = (t * cell.h).round();
            if h > 0.0 {
                ctx.fill(Rect::new(cell.x, cell.y + cell.h - h, cell.w, h), colour);
            }
        }
        frame(ctx, area);
        if let (Some(lo), Some(hi), Some(caption)) =
            (self.texts.first(), self.texts.get(1), self.texts.get(2))
        {
            let y = area.y + area.h - 3.0 - lo.height();
            ctx.text(lo, Point::new(area.x + 5.0, y));
            ctx.text(hi, Point::new(area.x + area.w - 5.0 - hi.width(), y));
            ctx.text(caption, Point::new(area.x + 6.0, area.y + 4.0));
        }
    }
}
