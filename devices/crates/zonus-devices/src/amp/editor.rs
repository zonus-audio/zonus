//! The amp's editor (C++ `AmpView`): the front panel, and above it what a real front panel cannot
//! show, the tone stack's own response, solved from the netlist the audio runs through, with the
//! speaker load the power stage drives beside it (6 dB down, so the two do not overlap); under the
//! plot the PREAMP and POWER drive meters, so GAIN up with MASTER down and the reverse can be seen
//! as well as heard; then INPUT, STACK and OVERSAMPLING, and nine knobs. A control the chosen stack
//! does not have is greyed (the parameter stays, so a preset reloads on any stack).

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_device_ui::spectrum::LogAxis;
use zonus_ui::{
    Knob as KnobWidget, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Ui, Widget, WidgetCtx,
};

use super::tone_stack::{self, Knob};
use super::{
    BASS, GAIN, INPUT, INPUTS, MASTER, MID, OUTPUT, OVERSAMPLE, OVERSAMPLING, POWER_SLOT,
    PREAMP_SLOT, PRESENCE, RESONANCE, SPEAKER, STACK, TREBLE, design_of, tone_stacks,
};
use crate::bitcrusher::editor::db_label;
use crate::crossover::editor::ARM_ORANGE;
use crate::editor_kit::{KitApp, KitEditor, KnobItem, Layout, Picture, TopItem};
use crate::enhancer::editor::whole_hz;
use crate::speaker_load::{SpeakerDivider, SpeakerLoad};

const AXIS: LogAxis = LogAxis::new(30.0, 18_000.0);
const TOP_DB: f32 = 6.0;
const BOTTOM_DB: f32 = -36.0;
/// The drive meters' row under the plot, and the selectors' captions under that.
const METERS_H: f32 = 20.0;
const CAPTIONS_H: f32 = 18.0;
/// A selector's width and its distance from the next: a third of the row, less 6 px each side.
const SELECTOR_W: f32 = 233.0;
const SELECTOR_GAP: f32 = 12.0;

/// An amp knob's read-out: 0 to 10 in tenths, as painted on it.
pub fn tenths(v: f64) -> String {
    format!("{v:.1}")
}

const fn knob(index: usize, caption: &'static str, format: fn(f64) -> String) -> KnobItem {
    KnobItem {
        index,
        caption,
        format,
        bipolar: false,
    }
}

/// 400 px tall in C++: the knob row is taller here, so the window grows by as much and the plot
/// keeps the C++ view's 736 x 233.
static LAYOUT: Layout = Layout {
    size: (760, 425),
    top: &[],
    controls: &[
        TopItem::Gap(6.0),
        TopItem::Combo {
            index: INPUT,
            labels: &INPUTS,
            width: SELECTOR_W,
            tooltip: "The amplifier's two jacks: Low halves the signal at the first grid, a cleaner \
                      amplifier rather than a quieter one",
        },
        TopItem::Gap(SELECTOR_GAP),
        TopItem::Combo {
            index: STACK,
            labels: &tone_stacks::NAMES,
            width: SELECTOR_W,
            tooltip: "The tone stack's component values: the same gain structure, another network",
        },
        TopItem::Gap(SELECTOR_GAP),
        TopItem::Combo {
            index: OVERSAMPLING,
            labels: &OVERSAMPLE,
            width: SELECTOR_W,
            tooltip: "How much the amplifier is oversampled: six nonlinearities at the project \
                      rate would alias, so the choice is how much, not whether",
        },
    ],
    controls_right: false,
    knobs: &[
        knob(GAIN, "GAIN", tenths),
        knob(BASS, "BASS", tenths),
        knob(MID, "MIDDLE", tenths),
        knob(TREBLE, "TREBLE", tenths),
        knob(PRESENCE, "PRESENCE", tenths),
        knob(RESONANCE, "RESONANCE", tenths),
        knob(SPEAKER, "SPEAKER", whole_hz),
        knob(MASTER, "MASTER", tenths),
        knob(OUTPUT, "OUTPUT", db_label),
    ],
    upper_knobs: &[],
    knob_inset: 2.0,
    margin: 12.0,
    meters: 2,
};

pub static EDITOR: KitEditor<AmpPicture> = KitEditor {
    layout: &LAYOUT,
    hook: Some(follow_stack),
};

/// The chosen stack's controls lit, the ones it does not have greyed (C++ `followStack`).
fn follow_stack(app: &mut KitApp<AmpPicture>, ui: &mut Ui) {
    let values = crate::gate::values_of(&app.context);
    let design = design_of(&values);
    for (index, k) in [(TREBLE, Knob::Treble), (MID, Knob::Mid), (BASS, Knob::Bass)] {
        if let Some(id) = app.knob_of(index) {
            let on = design.uses(k);
            ui.with_widget::<KnobWidget, _>(id, |w, ctx| w.set_enabled(ctx, on));
        }
    }
}

/// The tone stack's response and the speaker load over the drive meters.
pub struct AmpPicture {
    params: Vec<f64>,
    pre: f32,
    power: f32,
    title: Option<TextLayout>,
    captions: Vec<TextLayout>,
    meter_names: Vec<TextLayout>,
}

impl AmpPicture {
    /// The plot's area in a picture of `size`.
    pub fn plot_area(size: Size) -> Rect {
        let h = (size.h - METERS_H - CAPTIONS_H).max(110.0);
        Rect::new(0.0, 0.0, size.w, h)
    }

    fn x_for(r: Rect, hz: f32) -> f32 {
        r.x + AXIS.proportion(hz.clamp(30.0, 18_000.0)) * r.w
    }

    fn y_for(r: Rect, db: f32) -> f32 {
        r.y + (TOP_DB - db.clamp(BOTTOM_DB, TOP_DB)) / (TOP_DB - BOTTOM_DB) * r.h
    }

    /// The tone stack's response at `hz`, dB, at the parameters shown.
    pub fn stack_db(&self, hz: f32) -> f32 {
        let p = &self.params;
        let mag = tone_stack::response(
            design_of(p),
            p[TREBLE] as f32 * 0.1,
            p[MID] as f32 * 0.1,
            p[BASS] as f32 * 0.1,
            f64::from(hz),
        )
        .abs();
        (20.0 * mag.max(1.0e-6).log10()) as f32
    }

    /// What the speaker does to the power stage at `hz`, dB, before the loop fights it (C++
    /// `speakerLoadDb`).
    pub fn speaker_db(&self, hz: f32) -> f32 {
        let mut d = SpeakerDivider::default();
        d.set(
            SpeakerLoad {
                fs: self.params[SPEAKER],
                ..SpeakerLoad::default()
            },
            0.5,
        );
        d.response_db(f64::from(hz))
    }

    /// The drive meters as shown: (preamp, power), 0..1.
    pub fn meters(&self) -> (f32, f32) {
        (self.pre, self.power)
    }

    /// The plot's caption.
    pub fn title(&self) -> String {
        let design = design_of(&self.params);
        let knobs = [Knob::Treble, Knob::Mid, Knob::Bass]
            .iter()
            .filter(|k| design.uses(**k))
            .count();
        format!(
            "TONE STACK  \u{b7}  {}  \u{b7}  it only cuts, and its {knobs} controls are one network      \
             SPEAKER LOAD  \u{b7}  {} Hz",
            design.name,
            self.params[SPEAKER].round()
        )
    }
}

/// A meter rises at once and eases down a fifth of the way a tick (C++ `timerCallback`).
fn ease(shown: f32, now: f32) -> f32 {
    if now > shown {
        now
    } else {
        shown + (now - shown) * 0.2
    }
}

impl Picture for AmpPicture {
    fn new(device: &EditorContext) -> Self {
        Self {
            params: crate::gate::values_of(device),
            pre: 0.0,
            power: 0.0,
            title: None,
            captions: Vec::new(),
            meter_names: Vec::new(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        if now != self.params {
            self.params = now;
            ctx.request_layout();
            ctx.request_paint();
        }
        let pre = ease(self.pre, device.meter(PREAMP_SLOT));
        let power = ease(self.power, device.meter(POWER_SLOT));
        if (pre - self.pre).abs() > 1.0e-4 || (power - self.power).abs() > 1.0e-4 {
            (self.pre, self.power) = (pre, power);
            ctx.request_paint();
        }
    }

    fn busy(&self) -> bool {
        self.pre > 1.0e-3 || self.power > 1.0e-3
    }
}

impl Widget for AmpPicture {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.title = Some(text_in(ctx, &self.title(), 10.0, pal.text_dim));
        self.captions = ["INPUT", "STACK", "OVERSAMPLING"]
            .iter()
            .map(|t| text_in(ctx, t, 10.0, pal.text_dim))
            .collect();
        self.meter_names = ["PREAMP", "POWER"]
            .iter()
            .map(|t| bold_text_in(ctx, t, 10.0, pal.text_dim))
            .collect();
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let r = Self::plot_area(size);
        ctx.fill(r, pal.well);
        for hz in [50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0] {
            ctx.fill(
                Rect::new(Self::x_for(r, hz).round(), r.y, 1.0, r.h),
                pal.divider,
            );
        }
        for db in [0.0, -12.0, -24.0] {
            ctx.fill(
                Rect::new(r.x, Self::y_for(r, db).round(), r.w, 1.0),
                pal.divider,
            );
        }
        ctx.push_clip(r, 0.0);
        let width = r.w.max(1.0) as usize;
        let hz_at = |px: usize| AXIS.hz_at(px as f32 / width as f32);
        let stack: Vec<Point> = (0..=width)
            .map(|px| Point::new(r.x + px as f32, Self::y_for(r, self.stack_db(hz_at(px)))))
            .collect();
        ctx.polyline(&stack, 1.8, pal.accent);
        let load: Vec<Point> = (0..=width)
            .map(|px| {
                let y = Self::y_for(r, self.speaker_db(hz_at(px)) - 6.0);
                Point::new(r.x + px as f32, y)
            })
            .collect();
        ctx.polyline(&load, 1.2, pal.marker.with_alpha(191));
        ctx.pop_clip();
        if let Some(t) = &self.title {
            ctx.text(t, Point::new(r.x + 6.0, r.y + 4.0));
        }

        // The two drive meters, side by side under the plot.
        let row = Rect::new(2.0, r.y + r.h + 4.0, size.w - 4.0, METERS_H - 8.0);
        let half = (row.w / 2.0).floor();
        for (i, (v, colour)) in [(self.pre, pal.accent), (self.power, ARM_ORANGE)]
            .into_iter()
            .enumerate()
        {
            let cell = Rect::new(row.x + i as f32 * half + 2.0, row.y, half - 4.0, row.h);
            if let Some(t) = self.meter_names.get(i) {
                ctx.text(
                    t,
                    Point::new(cell.x, cell.y + ((cell.h - t.height()) / 2.0).round()),
                );
            }
            let bar = Rect::new(cell.x + 52.0, cell.y, (cell.w - 52.0).max(1.0), cell.h);
            ctx.fill(bar, pal.well);
            let lit = (bar.w * v.clamp(0.0, 1.0)).round();
            if lit > 0.0 {
                ctx.fill(Rect::new(bar.x, bar.y, lit, bar.h), colour);
            }
        }

        // The selectors' captions, each over its list in the row below the picture.
        for (i, t) in self.captions.iter().enumerate() {
            let x = 6.0 + i as f32 * (SELECTOR_W + SELECTOR_GAP);
            ctx.text(t, Point::new(x, size.h - t.height() - 1.0));
        }
    }
}
