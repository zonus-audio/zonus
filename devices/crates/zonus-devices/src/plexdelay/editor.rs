//! The plex delay's editor (C++ `PlexDelayView`): the echo pattern of an impulse over 1.5 s,
//! rendered by a network of its own built from the settings (redrawn only when they change), held
//! in orange; what the diffusion is doing and what the pitch does per trip, read out; the input's
//! and the tail's level beside it. The line count, SYNC and the note value, and HOLD across the top;
//! three rows of knobs.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{Border, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Ui, Widget, WidgetCtx};

use super::{
    DECAY, DETUNE, DIFF, DIV, DMOD, GRAIN, HIGH_CUT, HOLD, INPUT_SLOT, KNOWN_SLOT, LINE_NAMES,
    LINES, LOW_CUT, MIX, MOD_DEPTH, MOD_RATE, MS_SLOT, OUTPUT, PREDELAY, SHIFT, SIZE, SYNC,
    Settings, TAIL_SLOT, TIME, WIDTH, base_ms, echo_envelope,
};
use crate::compressor::editor::db_label;
use crate::compressor::gain_to_db;
use crate::crossover::editor::ARM_ORANGE;
use crate::delay::editor::{hz_label, ms_label};
use crate::delay::{DIVISIONS, MODIFIERS};
use crate::editor_kit::{
    KitApp, KitEditor, KnobItem, Layout, Picture, TopItem, hertz_2, percent_of,
};

const WINDOW_SECONDS: f32 = 1.5;
const POINTS: usize = 360;
const METER_W: f32 = 34.0;

fn seconds_label(v: f64) -> String {
    if v < 10.0 {
        format!("{v:.2} s")
    } else {
        format!("{v:.1} s")
    }
}

fn size_label(v: f64) -> String {
    if v < 0.02 {
        "tight".into()
    } else if v > 0.98 {
        "wide".into()
    } else {
        percent_of(v)
    }
}

fn diff_label(v: f64) -> String {
    if v < 0.02 {
        "separate".into()
    } else if v > 0.98 {
        "full".into()
    } else {
        percent_of(v)
    }
}

fn predelay_label(v: f64) -> String {
    if v < 0.5 { "off".into() } else { ms_label(v) }
}

fn shift_label(v: f64) -> String {
    if v.abs() < 0.005 {
        return "off".into();
    }
    let body = if (v - v.round()).abs() < 0.005 {
        format!("{}", v.round())
    } else {
        format!("{v:.2}")
    };
    format!("{}{body} st / trip", if v > 0.0 { "+" } else { "" })
}

fn detune_label(v: f64) -> String {
    if v < 0.05 {
        "off".into()
    } else {
        format!("\u{b1}{v:.1} c")
    }
}

fn grain_label(v: f64) -> String {
    format!("{} ms", v.round())
}

fn depth_label(v: f64) -> String {
    if v < 0.02 {
        "off".into()
    } else {
        percent_of(v)
    }
}

fn lo_label(v: f64) -> String {
    if v <= 20.5 { "off".into() } else { hz_label(v) }
}

fn hi_label(v: f64) -> String {
    if v >= 19_500.0 {
        "off".into()
    } else {
        hz_label(v)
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
    size: (700, 470),
    top: &[
        TopItem::Combo {
            index: LINES,
            labels: &LINE_NAMES,
            width: 86.0,
            tooltip: "How many delay lines are in the matrix. More lines means the echoes multiply \
                      into a denser wash sooner",
        },
        TopItem::Gap(10.0),
        TopItem::Switch {
            index: SYNC,
            label: "SYNC",
            width: 52.0,
            tooltip: "Take the base time from the host's tempo",
        },
        TopItem::Gap(4.0),
        TopItem::Combo {
            index: DIV,
            labels: &DIVISIONS,
            width: 66.0,
            tooltip: "The note value the base time lasts, while synced",
        },
        TopItem::Gap(4.0),
        TopItem::Combo {
            index: DMOD,
            labels: &MODIFIERS,
            width: 84.0,
            tooltip: "Dotted is one and a half of the note value; a triplet is two thirds of it",
        },
        TopItem::Gap(12.0),
        TopItem::Switch {
            index: HOLD,
            label: "HOLD",
            width: 54.0,
            tooltip: "Freeze what is in the matrix and stop taking anything new. The dry still \
                      passes",
        },
    ],
    controls: &[],
    controls_right: false,
    upper_knobs: &[
        &[
            knob(TIME, "TIME", ms_label, false),
            knob(SIZE, "SIZE", size_label, false),
            knob(DECAY, "DECAY", seconds_label, false),
            knob(DIFF, "DIFFUSION", diff_label, false),
            knob(PREDELAY, "PRE-DELAY", predelay_label, false),
        ],
        &[
            knob(SHIFT, "SHIFT", shift_label, true),
            knob(DETUNE, "DETUNE", detune_label, false),
            knob(GRAIN, "GRANULE", grain_label, false),
            knob(MOD_RATE, "MOD RATE", hertz_2, false),
            knob(MOD_DEPTH, "MOD DEPTH", depth_label, false),
        ],
    ],
    knobs: &[
        knob(LOW_CUT, "LOW CUT", lo_label, false),
        knob(HIGH_CUT, "HIGH CUT", hi_label, false),
        knob(WIDTH, "WIDTH", width_label, false),
        knob(MIX, "MIX", percent_of, false),
        knob(OUTPUT, "OUTPUT", db_label, true),
    ],
    knob_inset: 3.0,
    margin: 10.0,
    meters: 4,
};

pub static EDITOR: KitEditor<PatternView> = KitEditor {
    layout: &LAYOUT,
    hook: Some(after_update),
};

/// While synced the time knob reads the resolved time, or "no tempo".
fn after_update(app: &mut KitApp<PatternView>, ui: &mut Ui) {
    let synced = app.context.value(SYNC) >= 0.5;
    let known = app.context.meter(KNOWN_SLOT) > 0.5 || app.context.sample_rate().is_none();
    let now = f64::from(app.context.meter(MS_SLOT));
    if let Some(id) = app.knob_of(TIME) {
        ui.with_widget::<zonus_ui::Knob, _>(id, |k, ctx| {
            k.set_enabled(ctx, !synced);
            if synced {
                if known {
                    k.set_format(ctx, move |_| ms_label(now));
                } else {
                    k.set_format(ctx, |_| "no tempo".into());
                }
            } else {
                k.set_format(ctx, ms_label);
            }
        });
    }
    for index in [DIV, DMOD] {
        if let Some(id) = app.combo_of(index) {
            ui.with_widget::<zonus_ui::Combo, _>(id, |c, ctx| c.set_enabled(ctx, synced));
        }
    }
}

pub struct PatternView {
    params: Vec<f64>,
    rate: f64,
    shown: Option<Settings>,
    envelope: Vec<f32>,
    input: f32,
    tail: f32,
    texts: Vec<TextLayout>,
    scale: Vec<TextLayout>,
}

impl PatternView {
    pub fn areas(size: Size) -> (Rect, Rect) {
        let h = (size.h - 4.0 - 13.0).max(1.0);
        let plot = Rect::new(0.0, 0.0, (size.w - METER_W - 8.0).max(1.0), h);
        let meter = Rect::new(size.w - METER_W, 0.0, METER_W, h);
        (plot, meter)
    }

    pub fn envelope(&self) -> &[f32] {
        &self.envelope
    }

    fn settings(&self) -> Settings {
        Settings::of(&self.params, base_ms(&self.params, 120.0))
    }
}

impl Picture for PatternView {
    fn new(device: &EditorContext) -> Self {
        Self {
            params: crate::gate::values_of(device),
            rate: device.sample_rate().unwrap_or(48_000.0),
            shown: None,
            envelope: vec![0.0; POINTS],
            input: 0.0,
            tail: 0.0,
            texts: Vec::new(),
            scale: Vec::new(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        if now != self.params {
            self.params = now;
            ctx.request_layout();
            ctx.request_paint();
        }
        let mut s = self.settings();
        if s.hold || self.params[SYNC] >= 0.5 {
            let ms = device.meter(MS_SLOT);
            if ms > 0.0 {
                s.base_ms = ms.clamp(5.0, super::MAX_BASE_MS);
            }
        }
        if self.shown != Some(s) {
            self.envelope = echo_envelope(&s, self.rate, POINTS, WINDOW_SECONDS);
            self.shown = Some(s);
            ctx.request_layout();
            ctx.request_paint();
        }
        let levels = (device.meter(INPUT_SLOT), device.meter(TAIL_SLOT));
        if levels != (self.input, self.tail) {
            (self.input, self.tail) = levels;
            ctx.request_paint();
        }
    }

    fn busy(&self) -> bool {
        self.tail > 0.001 || self.input > 0.001
    }
}

impl Widget for PatternView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        let s = self.shown.unwrap_or_else(|| self.settings());
        let state = if s.hold {
            "held - the matrix keeps what is in it and takes nothing new"
        } else if s.diffusion < 0.15 {
            "lines feed only themselves - separate echoes"
        } else if s.diffusion > 0.85 {
            "full cross-feed - the echoes multiply into a wash"
        } else {
            "cross-feeding - the gaps are filling in"
        };
        let mut pitch = String::new();
        if s.pitch_active() {
            if s.shift_semis.abs() > 0.005 {
                pitch += &format!(
                    "{}{:.2} st per trip",
                    if s.shift_semis > 0.0 { "+" } else { "" },
                    s.shift_semis
                );
            }
            if s.detune_cents > 0.05 {
                if !pitch.is_empty() {
                    pitch += ", ";
                }
                pitch += &format!("\u{b1}{:.1} c across the lines", s.detune_cents);
            }
        }
        self.texts = vec![
            bold_text_in(
                ctx,
                &format!("ECHO PATTERN  {WINDOW_SECONDS:.1} s"),
                9.0,
                pal.text_dim,
            ),
            text_in(ctx, state, 8.5, pal.text_dim),
            bold_text_in(ctx, &pitch, 8.5, pal.marker),
            bold_text_in(ctx, "IN  TAIL", 8.0, pal.text_dim),
        ];
        self.scale = (1..4)
            .map(|q| {
                text_in(
                    ctx,
                    &format!("{:.2} s", WINDOW_SECONDS * q as f32 / 4.0),
                    8.5,
                    pal.text_dim,
                )
            })
            .collect();
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let (plot, meter) = Self::areas(ctx.size());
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
        ctx.fill(plot, pal.well);
        let (top, bottom, w) = (plot.y, plot.y + plot.h, plot.w);
        for q in 1..4 {
            let x = (plot.x + w * q as f32 / 4.0).round();
            ctx.fill(Rect::new(x, top, 1.0, plot.h), pal.divider.with_alpha(102));
        }
        let y_for = |amp: f32| {
            let db = gain_to_db(amp, -60.0);
            bottom - ((db + 60.0) / 60.0).clamp(0.0, 1.0) * (bottom - top)
        };
        let held = self.params[HOLD] >= 0.5;
        let tint = if held { ARM_ORANGE } else { pal.accent };
        let last = (self.envelope.len().max(2) - 1) as f32;
        let pts: Vec<Point> = self
            .envelope
            .iter()
            .enumerate()
            .map(|(i, v)| Point::new(plot.x + w * i as f32 / last, y_for(*v)))
            .collect();
        for p in &pts {
            if p.y < bottom {
                ctx.fill(
                    Rect::new(p.x, p.y, (w / last).max(1.0), bottom - p.y),
                    tint.with_alpha(71),
                );
            }
        }
        ctx.polyline(&pts, 1.2, tint.with_alpha(230));
        frame(ctx, plot);
        if let [title, state, pitch, caption] = &self.texts[..] {
            ctx.text(title, Point::new(plot.x + 6.0, plot.y + 4.0));
            ctx.text(
                state,
                Point::new(plot.x + plot.w - 6.0 - state.width(), plot.y + 4.0),
            );
            ctx.text(
                pitch,
                Point::new(plot.x + plot.w - 6.0 - pitch.width(), plot.y + 17.0),
            );
            ctx.text(
                caption,
                Point::new(
                    meter.x + (meter.w - caption.width()) / 2.0,
                    meter.y + meter.h + 2.0,
                ),
            );
        }
        for (q, t) in self.scale.iter().enumerate() {
            let x = plot.x + w * (q + 1) as f32 / 4.0;
            ctx.text(t, Point::new((x - t.width() / 2.0).round(), bottom + 2.0));
        }
        ctx.fill(meter, pal.well);
        let bar = |level: f32| ((gain_to_db(level, -60.0) + 60.0) / 60.0).clamp(0.0, 1.0);
        let inner = Rect::new(meter.x + 2.0, meter.y + 2.0, meter.w - 4.0, meter.h - 4.0);
        let half = (inner.w / 2.0).floor();
        let h_in = (bar(self.input) * inner.h).round();
        ctx.fill(
            Rect::new(inner.x + 1.0, inner.y + inner.h - h_in, half - 2.0, h_in),
            pal.faint.with_alpha(153),
        );
        let h_tail = (bar(self.tail) * inner.h).round();
        ctx.fill(
            Rect::new(
                inner.x + half + 1.0,
                inner.y + inner.h - h_tail,
                inner.w - half - 2.0,
                h_tail,
            ),
            if held { ARM_ORANGE } else { pal.play },
        );
        frame(ctx, meter);
    }
}
