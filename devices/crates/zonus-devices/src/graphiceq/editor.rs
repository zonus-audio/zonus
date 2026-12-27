//! The graphic EQ's editor (C++ `GraphicEqView`): the layout and Constant Q across the top; the
//! curve the bands add up to; under it a slider lane a band, dragged across (a stroke draws the
//! curve), double-clicked back to 0; FLAT, MASTER Q and OUTPUT at the bottom.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{
    Border, EventCtx, LayoutCtx, PaintCtx, Point, PointerButton, PointerEvent, PointerKind, Rect,
    Size, TextLayout, Ui, Widget, WidgetCtx,
};

use super::{
    CONSTANT_Q, MASTER_Q, MAX_BANDS, MAX_GAIN_DB, OUTPUT, TYPE, TYPE_NAMES, gain, response_db,
    type_of,
};
use crate::crossover::editor::ACCENT_LIGHT;
use crate::editor_kit::{KitApp, KitEditor, KnobItem, Layout, Picture, PictureEdit, TopItem};

const AXIS_LO: f32 = 20.0;
const AXIS_HI: f32 = 20_000.0;
const PLOT_TOP: f32 = 18.0;
const PLOT_FLOOR: f32 = -18.0;
/// The FLAT button's action id.
pub const FLAT: u32 = 0;

fn band_label(hz: f32) -> String {
    if hz >= 1000.0 {
        format!("{}k", (hz / 1000.0).round())
    } else if hz < 40.0 {
        format!("{hz:.1}")
    } else {
        format!("{}", hz.round())
    }
}

fn gain_label(v: f64) -> String {
    format!("{}{v:.1} dB", if v > 0.0 { "+" } else { "" })
}

fn mq_label(v: f64) -> String {
    if (v - 1.0).abs() < 0.02 {
        "normal".into()
    } else {
        format!("{v:.2}{}", if v < 1.0 { " wide" } else { " tight" })
    }
}

static LAYOUT: Layout = Layout {
    size: (660, 350),
    top: &[
        TopItem::Combo {
            index: TYPE,
            labels: &TYPE_NAMES,
            width: 170.0,
            tooltip: "How many bands, where they sit, and what shape they are. The passive layouts \
                      put shelves on the ends, so the outermost controls keep working past their \
                      corner instead of falling away either side",
        },
        TopItem::Gap(6.0),
        TopItem::Switch {
            index: CONSTANT_Q,
            label: "CONST Q",
            width: 78.0,
            tooltip: "Constant Q keeps a band's width whatever the gain. Variable Q narrows it as \
                      it is pushed, so small moves are broad and gentle - which is why a hardware \
                      EQ sounds less surgical than it looks",
        },
        // The C++ puts FLAT beside the knobs; the kit's knob row is centred, so it is up here.
        TopItem::Gap(6.0),
        TopItem::Action {
            id: FLAT,
            label: "FLAT",
            width: 60.0,
            tooltip: "Every band back to zero, as one undo step",
        },
    ],
    controls: &[],
    controls_right: false,
    upper_knobs: &[],
    knobs: &[
        KnobItem {
            index: MASTER_Q,
            caption: "MASTER Q",
            format: mq_label,
            bipolar: false,
        },
        KnobItem {
            index: OUTPUT,
            caption: "OUTPUT",
            format: gain_label,
            bipolar: true,
        },
    ],
    knob_inset: 3.0,
    margin: 10.0,
    meters: 0,
};

pub static EDITOR: KitEditor<SlidersView> = KitEditor {
    layout: &LAYOUT,
    hook: Some(after_update),
};

/// FLAT: every band to 0 as one gesture group.
fn after_update(app: &mut KitApp<SlidersView>, _: &mut Ui) {
    if app.take_pressed().contains(&FLAT) {
        let c = &app.context;
        for i in 0..MAX_BANDS {
            c.begin(gain(i));
        }
        for i in 0..MAX_BANDS {
            c.set(gain(i), 0.0);
        }
        for i in 0..MAX_BANDS {
            c.end(gain(i));
        }
    }
}

pub struct Areas {
    pub plot: Rect,
    pub sliders: Rect,
    pub labels: Rect,
}

pub struct SlidersView {
    params: Vec<f64>,
    rate: f64,
    dragging: Option<usize>,
    labels: Vec<TextLayout>,
    values: Vec<Option<TextLayout>>,
    scale: Vec<(TextLayout, f32)>,
    captions: Vec<TextLayout>,
}

impl SlidersView {
    pub fn areas(size: Size) -> Areas {
        let labels = Rect::new(0.0, size.h - 4.0 - 13.0, size.w, 13.0);
        let above = labels.y - 2.0;
        // The C++'s 150 px at most; the kit's knobs are taller than the C++'s, so the curve keeps
        // at least 60 px.
        let h = (above - 68.0).clamp(20.0, 150.0);
        let sliders = Rect::new(18.0, above - h, size.w - 36.0, h);
        let plot = Rect::new(0.0, 0.0, size.w, (sliders.y - 8.0).max(1.0));
        Areas {
            plot,
            sliders,
            labels,
        }
    }

    fn count(&self) -> usize {
        type_of(&self.params).count
    }

    /// Band `i`'s lane.
    pub fn lane(&self, sliders: Rect, i: usize) -> Rect {
        let w = (sliders.w / self.count() as f32).floor();
        Rect::new(sliders.x + i as f32 * w, sliders.y, w, sliders.h)
    }

    fn band_at(&self, sliders: Rect, p: Point) -> Option<usize> {
        if sliders.w <= 0.0 {
            return None;
        }
        let n = self.count();
        let i = ((p.x - sliders.x) / sliders.w * n as f32).floor();
        (i >= 0.0 && (i as usize) < n).then_some(i as usize)
    }

    fn y_for(sliders: Rect, db: f32) -> f32 {
        let t = ((MAX_GAIN_DB - db) / (2.0 * MAX_GAIN_DB)).clamp(0.0, 1.0);
        sliders.y + t * sliders.h
    }

    fn db_for(sliders: Rect, y: f32) -> f32 {
        let t = ((y - sliders.y) / sliders.h.max(1.0)).clamp(0.0, 1.0);
        MAX_GAIN_DB - t * 2.0 * MAX_GAIN_DB
    }

    /// Where band `i`'s knob sits.
    pub fn thumb(&self, size: Size, i: usize) -> Point {
        let s = Self::areas(size).sliders;
        let lane = self.lane(s, i);
        Point::new(
            lane.x + lane.w / 2.0,
            Self::y_for(s, self.params[gain(i)] as f32),
        )
    }

    fn set(ctx: &mut EventCtx, index: usize, value: f64) {
        ctx.submit(PictureEdit::Begin(index));
        ctx.submit(PictureEdit::Set(index, value));
        ctx.submit(PictureEdit::End(index));
    }
}

impl Picture for SlidersView {
    fn new(device: &EditorContext) -> Self {
        Self {
            params: crate::gate::values_of(device),
            rate: device.sample_rate().unwrap_or(48_000.0),
            dragging: None,
            labels: Vec::new(),
            values: Vec::new(),
            scale: Vec::new(),
            captions: Vec::new(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        if now != self.params {
            self.params = now;
            ctx.request_layout();
            ctx.request_paint();
        }
        self.rate = device.sample_rate().unwrap_or(48_000.0);
    }
}

impl Widget for SlidersView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        let s = Self::areas(size).sliders;
        match e.kind {
            PointerKind::Down(PointerButton::Primary) if s.contains(p) => {
                let Some(i) = self.band_at(s, p) else { return };
                if e.click_count >= 2 {
                    Self::set(ctx, gain(i), 0.0);
                } else {
                    self.dragging = Some(i);
                    Self::set(ctx, gain(i), f64::from(Self::db_for(s, p.y)));
                    ctx.capture_pointer();
                }
                ctx.set_handled();
                ctx.request_paint();
            }
            PointerKind::Move => {
                if self.dragging.is_some() {
                    // A stroke across the lanes sets each band it crosses.
                    if let Some(i) = self.band_at(s, p) {
                        self.dragging = Some(i);
                        Self::set(ctx, gain(i), f64::from(Self::db_for(s, p.y)));
                    }
                    ctx.set_handled();
                }
            }
            PointerKind::Up(PointerButton::Primary) if self.dragging.is_some() => {
                self.dragging = None;
                ctx.release_pointer();
                ctx.set_handled();
                ctx.request_paint();
            }
            _ => {}
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        let ty = type_of(&self.params);
        self.labels = (0..ty.count)
            .map(|i| {
                let spec = ty.bands[i];
                let name = if spec.name.is_empty() {
                    band_label(spec.hz)
                } else {
                    spec.name.to_owned()
                };
                text_in(ctx, &name, 8.5, pal.text_dim)
            })
            .collect();
        self.values = (0..ty.count)
            .map(|i| {
                let g = self.params[gain(i)];
                (g.abs() > 0.05).then(|| bold_text_in(ctx, &format!("{g:.1}"), 8.5, pal.text))
            })
            .collect();
        self.scale = [12.0f32, 6.0, 0.0, -6.0, -12.0]
            .iter()
            .map(|db| {
                let t = format!("{}{}", if *db > 0.0 { "+" } else { "" }, *db as i32);
                (text_in(ctx, &t, 8.0, pal.text_dim), *db)
            })
            .collect();
        let q = if self.params[CONSTANT_Q] >= 0.5 {
            "constant Q"
        } else {
            "variable Q"
        };
        self.captions = vec![
            bold_text_in(ctx, "what they add up to", 8.5, pal.text_dim),
            text_in(ctx, q, 8.5, pal.text_dim),
            text_in(ctx, "+12", 8.5, pal.text_dim),
            text_in(ctx, "-12", 8.5, pal.text_dim),
        ];
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let Areas {
            plot,
            sliders,
            labels,
        } = Self::areas(ctx.size());
        ctx.fill(plot, pal.well);
        let plot_y = |db: f32| plot.y + (PLOT_TOP - db) / (PLOT_TOP - PLOT_FLOOR) * plot.h;
        for (t, db) in &self.scale {
            let y = plot_y(*db).floor();
            let a = if *db == 0.0 { 204 } else { 115 };
            ctx.fill(Rect::new(plot.x, y, plot.w, 1.0), pal.divider.with_alpha(a));
            ctx.text(t, Point::new(plot.x + plot.w - 2.0 - t.width(), y - 6.0));
        }
        ctx.push_clip(plot, 0.0);
        let curve: Vec<Point> = (0..=plot.w as usize)
            .map(|px| {
                let t = px as f32 / plot.w.max(1.0);
                let hz = 10f32.powf(AXIS_LO.log10() + t * (AXIS_HI.log10() - AXIS_LO.log10()));
                Point::new(
                    plot.x + px as f32,
                    plot_y(response_db(&self.params, hz, self.rate)),
                )
            })
            .collect();
        ctx.polyline(&curve, 1.8, pal.accent);
        ctx.pop_clip();
        ctx.stroke(
            plot,
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        if let Some(t) = self.captions.first() {
            ctx.text(t, Point::new(plot.x + 6.0, plot.y + 3.0));
        }

        let zero = Self::y_for(sliders, 0.0).floor();
        ctx.fill(
            Rect::new(sliders.x, zero, sliders.w, 1.0),
            pal.divider.with_alpha(179),
        );
        for i in 0..self.count() {
            let lane = self.lane(sliders, i);
            let cx = lane.x + lane.w / 2.0;
            let y = Self::y_for(sliders, self.params[gain(i)] as f32);
            ctx.rounded(
                Rect::new(cx - 3.0, sliders.y, 6.0, sliders.h),
                3.0,
                pal.well,
            );
            let (from, to) = (zero.min(y), zero.max(y));
            ctx.rounded(
                Rect::new(cx - 3.0, from, 6.0, (to - from).max(1.0)),
                3.0,
                pal.accent.with_alpha(140),
            );
            let hot = self.dragging == Some(i);
            ctx.rounded(
                Rect::new(cx - 9.0, y - 5.0, 18.0, 10.0),
                4.0,
                if hot { pal.text } else { ACCENT_LIGHT },
            );
            if let Some(t) = self.labels.get(i) {
                ctx.text(
                    t,
                    Point::new(
                        (cx - t.width() / 2.0).round(),
                        labels.y + (labels.h - t.height()) / 2.0,
                    ),
                );
            }
            if let Some(Some(t)) = self.values.get(i) {
                ctx.text(t, Point::new((cx - t.width() / 2.0).round(), y - 20.0));
            }
        }
        if let [_, q, top, bottom] = &self.captions[..] {
            ctx.text(
                q,
                Point::new(sliders.x + sliders.w - q.width(), sliders.y - 12.0),
            );
            ctx.text(top, Point::new(sliders.x - 2.0 - 16.0, sliders.y - 1.0));
            ctx.text(
                bottom,
                Point::new(sliders.x - 2.0 - 16.0, sliders.y + sliders.h - 10.0),
            );
        }
    }
}
