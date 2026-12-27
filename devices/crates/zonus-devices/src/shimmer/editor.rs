//! The shimmer's editor (C++ `ShimmerView`): the ladder of passes, each bar an interval up (or
//! down) from the input and `feedback` times the one before, octaves marked; how many passes are
//! audible, how high they reach and how long the tail is, read out. Eight knobs in two rows.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{Border, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Widget, WidgetCtx};

use super::{DAMPING, FEEDBACK, HIGH_CUT, LOW_CUT, MIX, SHIFT, SIZE, WIDTH, passes, tail_seconds};
use crate::crossover::editor::ACCENT_LIGHT;
use crate::delay::editor::hz_label;
use crate::editor_kit::{KitEditor, KnobItem, Layout, Picture, percent_of};

const MIN_SPAN: f32 = 14.0;

fn shift_label(v: f64) -> String {
    let semis = v.round() as i32;
    let mut s = format!("{}{semis} st", if semis > 0 { "+" } else { "" });
    if semis != 0 && semis % 12 == 0 {
        s += &format!(" ({} oct)", semis.abs() / 12);
    }
    s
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
    // 286 in C++; the two rows of Rust knobs are taller, and the ladder keeps the C++ height.
    size: (620, 332),
    top: &[],
    controls: &[],
    controls_right: false,
    upper_knobs: &[&[
        knob(SHIFT, "SHIFT", shift_label, true),
        knob(FEEDBACK, "FEEDBACK", percent_of, false),
        knob(SIZE, "SIZE", percent_of, false),
        knob(DAMPING, "DAMP", percent_of, false),
    ]],
    knobs: &[
        knob(LOW_CUT, "LO CUT", hz_label, false),
        knob(HIGH_CUT, "HI CUT", hz_label, false),
        knob(WIDTH, "WIDTH", percent_of, false),
        knob(MIX, "MIX", percent_of, false),
    ],
    knob_inset: 2.0,
    margin: 8.0,
    meters: 0,
};

pub static EDITOR: KitEditor<LadderView> = KitEditor {
    layout: &LAYOUT,
    hook: None,
};

pub struct LadderView {
    params: Vec<f64>,
    texts: Vec<TextLayout>,
    octaves: Vec<(TextLayout, f32)>,
}

impl LadderView {
    /// The ladder's span in semitones.
    pub fn range(&self) -> (f32, f32) {
        let shift = self.params[SHIFT] as f32;
        let top = shift * passes(&self.params) as f32;
        let (mut lo, mut hi) = (top.min(0.0), top.max(0.0));
        if hi - lo < MIN_SPAN {
            lo -= MIN_SPAN * 0.5;
            hi += MIN_SPAN * 0.5;
        }
        let pad = (hi - lo) * 0.06;
        (lo - pad, hi + pad)
    }
}

impl Picture for LadderView {
    fn new(device: &EditorContext) -> Self {
        Self {
            params: crate::gate::values_of(device),
            texts: Vec::new(),
            octaves: Vec::new(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        if now != self.params {
            self.params = now;
            ctx.request_layout();
            ctx.request_paint();
        }
    }
}

impl Widget for LadderView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        let n = passes(&self.params);
        let top = self.params[SHIFT] as f32 * n as f32;
        let text = format!(
            "{n} {}   reaching {}{} st   tail {:.1} s",
            if n == 1 { "pass" } else { "passes" },
            if top > 0.0 { "+" } else { "" },
            top.round(),
            tail_seconds(&self.params)
        );
        self.texts = vec![
            bold_text_in(ctx, &text, 10.0, pal.text),
            text_in(
                ctx,
                "intervals from the input - the loop's filters trim the far end",
                9.0,
                pal.text_dim,
            ),
        ];
        let (lo, hi) = self.range();
        let mut semis = (lo / 12.0).ceil() as i32 * 12;
        self.octaves.clear();
        while semis as f32 <= hi {
            let t = if semis == 0 {
                "in".to_owned()
            } else {
                format!("{}{} oct", if semis > 0 { "+" } else { "" }, semis / 12)
            };
            self.octaves
                .push((text_in(ctx, &t, 9.0, pal.text_dim), semis as f32));
            semis += 12;
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let area = Rect::new(0.0, 0.0, size.w, size.h - 2.0);
        let r = Rect::new(2.0, 2.0, area.w - 4.0, area.h - 4.0);
        ctx.fill(area, pal.well);
        let (lo, hi) = self.range();
        let x_for = |s: f32| r.x + (s - lo) / (hi - lo) * r.w;
        let baseline = r.y + r.h;
        let full = r.h * 0.78;
        for (t, s) in &self.octaves {
            let x = x_for(*s);
            ctx.fill(
                Rect::new(x.floor(), area.y, 1.0, baseline - area.y),
                pal.divider,
            );
            ctx.text(
                t,
                Point::new((x - t.width() / 2.0).round(), area.y + area.h - 13.0),
            );
        }
        let shift = self.params[SHIFT] as f32;
        let fb = self.params[FEEDBACK] as f32;
        let mut amp = 1.0f32;
        for pass in 0..passes(&self.params) {
            let x = x_for(shift * pass as f32);
            let h = full * amp.clamp(0.0, 1.0);
            let c = if pass == 0 {
                pal.play.with_alpha(217)
            } else {
                ACCENT_LIGHT
            };
            ctx.fill(Rect::new(x - 2.5, baseline - h, 5.0, h), c);
            amp *= fb;
        }
        ctx.fill(
            Rect::new(area.x, baseline.floor(), area.w, 1.0),
            pal.faint.with_alpha(128),
        );
        ctx.stroke(
            area,
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        if let [a, b] = &self.texts[..] {
            ctx.text(a, Point::new(area.x + 6.0, area.y + 3.0));
            ctx.text(b, Point::new(area.x + 6.0, area.y + 17.0));
        }
    }
}
