//! The editor of the gate, the ducker and the expander (C++ `GateView`, one view for the three):
//! the gain each detector level gets, both branches of the hysteresis (solid where it opens,
//! dashed where it lets go, the band between shaded), three handles (the threshold, the
//! hysteresis, the range), the operating point where the detector and the gain are now, the
//! sidechain banner, a gain-reduction meter of 60 dB, SC EXT and SC LISTEN, and the knobs.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::gain_reduction::GainReductionMeter;
use zonus_device_ui::parts::Palette;
use zonus_ui::{
    CursorIcon, EventCtx, LayoutCtx, PaintCtx, Point, PointerButton, PointerEvent, PointerKind,
    Rect, Size, Widget, WidgetCtx,
};

use super::{
    ATTACK, DETECTOR_SLOT, HOLD, HYST, Law, RANGE, RATIO, RELEASE, SC_EXT, SC_FREQ, SC_LISTEN,
    THRESHOLD, law_of, values_of,
};
use crate::compressor::editor::{db_label, ms_label, ratio_label};
use crate::dynamics::detector;
use crate::dynamics::plot::{self, GRAB_R, Labels, MAX_DB, MIN_DB, db_at_x, db_at_y, x_for, y_for};
use crate::editor_kit::{KitEditor, KnobItem, Layout, Picture, PictureEdit, TopItem};

const FLOOR_DB: f32 = -59.0;
/// Deeper than the compressor's: a closed gate reduces by up to 80 dB.
const METER_RANGE: f32 = 60.0;

pub fn range_label(v: f64) -> String {
    if v >= -0.05 {
        "off".into()
    } else {
        db_label(v)
    }
}

pub fn hyst_label(v: f64) -> String {
    if v <= 0.0 { "off".into() } else { db_label(v) }
}

const fn knob(index: usize, caption: &'static str, format: fn(f64) -> String) -> KnobItem {
    KnobItem {
        index,
        caption,
        format,
        bipolar: false,
    }
}

const CONTROLS: [TopItem; 3] = [
    TopItem::Switch {
        index: SC_EXT,
        label: "SC EXT",
        width: 70.0,
        tooltip: "Detect from the sidechain input instead of the signal passing through (pick the \
                  source track next to the preset menu)",
    },
    TopItem::Gap(4.0),
    TopItem::Switch {
        index: SC_LISTEN,
        label: "SC LISTEN",
        width: 86.0,
        tooltip: "Monitor what the detector hears, so you can set the high-pass by ear",
    },
];

const SHARED_KNOBS: [KnobItem; 7] = [
    knob(THRESHOLD, "THRESH", db_label),
    knob(RANGE, "RANGE", range_label),
    knob(ATTACK, "ATTACK", ms_label),
    knob(HOLD, "HOLD", ms_label),
    knob(RELEASE, "RELEASE", ms_label),
    knob(HYST, "HYST", hyst_label),
    knob(SC_FREQ, "SC HP", detector::hz_label),
];

static GATE_LAYOUT: Layout = Layout {
    size: (580, 330),
    top: &[],
    controls: &CONTROLS,
    controls_right: true,
    knobs: &SHARED_KNOBS,
    upper_knobs: &[],
    knob_inset: 2.0,
    margin: 8.0,
    meters: 1,
};

/// The expander's eighth knob: its ratio.
static EXPANDER_KNOBS: [KnobItem; 8] = [
    SHARED_KNOBS[0],
    SHARED_KNOBS[1],
    SHARED_KNOBS[2],
    SHARED_KNOBS[3],
    SHARED_KNOBS[4],
    SHARED_KNOBS[5],
    SHARED_KNOBS[6],
    knob(RATIO, "RATIO", ratio_label),
];

static EXPANDER_LAYOUT: Layout = Layout {
    size: (580, 330),
    top: &[],
    controls: &CONTROLS,
    controls_right: true,
    knobs: &EXPANDER_KNOBS,
    upper_knobs: &[],
    knob_inset: 2.0,
    margin: 8.0,
    meters: 1,
};

pub static GATE_EDITOR: KitEditor<GainLawView> = KitEditor {
    layout: &GATE_LAYOUT,
    hook: None,
};

pub static DUCKER_EDITOR: KitEditor<GainLawView> = KitEditor {
    layout: &GATE_LAYOUT,
    hook: None,
};

pub static EXPANDER_EDITOR: KitEditor<GainLawView> = KitEditor {
    layout: &EXPANDER_LAYOUT,
    hook: None,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Threshold,
    Hysteresis,
    Range,
}

pub struct GainLawView {
    law: Law,
    params: Vec<f64>,
    detector_db: f32,
    applied_db: f32,
    meter: GainReductionMeter,
    hovered: Option<Handle>,
    dragging: Option<Handle>,
    labels: Labels,
}

impl GainLawView {
    fn at(&self, k: usize) -> f32 {
        self.params.get(k).copied().unwrap_or(0.0) as f32
    }

    fn gain_at(&self, db: f32, open: bool) -> f32 {
        self.law.target_db(&self.params, db, open)
    }

    /// Where it lets go: the threshold less the hysteresis.
    fn open_line_db(&self) -> f32 {
        (self.at(THRESHOLD) - self.at(HYST).max(0.0)).max(MIN_DB)
    }

    pub fn handle_pos(&self, size: Size, h: Handle) -> Point {
        let (area, _) = plot::areas(size.w, size.h);
        let thr = self.at(THRESHOLD).clamp(MIN_DB, MAX_DB);
        let range = self.at(RANGE).clamp(MIN_DB, MAX_DB);
        if h == Handle::Range {
            let x = if self.law.ducking() {
                (area.x + area.w - 18.0).min(x_for(area, thr) + 26.0)
            } else {
                (area.x + 18.0).max(x_for(area, self.open_line_db()) - 26.0)
            };
            return Point::new(x, y_for(area, range));
        }
        let db = if h == Handle::Hysteresis {
            self.open_line_db()
        } else {
            thr
        };
        Point::new(
            x_for(area, db),
            (y_for(area, 0.0) + y_for(area, range)) * 0.5,
        )
    }

    fn handle_at(&self, size: Size, p: Point) -> Option<Handle> {
        [Handle::Threshold, Handle::Hysteresis, Handle::Range]
            .into_iter()
            .find(|h| plot::near(self.handle_pos(size, *h), p, GRAB_R))
    }

    fn param(h: Handle) -> usize {
        match h {
            Handle::Threshold => THRESHOLD,
            Handle::Hysteresis => HYST,
            Handle::Range => RANGE,
        }
    }

    fn drag_value(&self, size: Size, h: Handle, p: Point) -> (usize, f64) {
        let (area, _) = plot::areas(size.w, size.h);
        let v = match h {
            Handle::Threshold => db_at_x(area, p.x),
            Handle::Hysteresis => (self.at(THRESHOLD) - db_at_x(area, p.x)).max(0.0),
            Handle::Range => db_at_y(area, p.y),
        };
        (Self::param(h), f64::from(v))
    }

    /// The detector level and the gain applied, as the operating point shows them.
    pub fn operating_point(&self) -> (f32, f32) {
        (self.detector_db, self.applied_db)
    }

    fn branch(&self, area: Rect, open: bool) -> Vec<Point> {
        (0..=area.w as usize)
            .map(|px| {
                let x = area.x + px as f32;
                let db = self.gain_at(db_at_x(area, x), open).clamp(MIN_DB, MAX_DB);
                Point::new(x, y_for(area, db))
            })
            .collect()
    }
}

impl Picture for GainLawView {
    fn new(device: &EditorContext) -> Self {
        Self {
            law: law_of(device.device_id()),
            params: values_of(device),
            detector_db: -100.0,
            applied_db: 0.0,
            meter: GainReductionMeter::new(METER_RANGE),
            hovered: None,
            dragging: None,
            labels: Labels::default(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = values_of(device);
        if now != self.params {
            let banner = |p: &[f64]| (p[SC_LISTEN] >= 0.5, p[SC_EXT] >= 0.5);
            if banner(&now) != banner(&self.params) {
                ctx.request_layout();
            }
            self.params = now;
            ctx.request_paint();
        }
        let (level, gain) = (device.meter(DETECTOR_SLOT), device.gain_reduction_db());
        if (level - self.detector_db).abs() >= 0.05 || (gain - self.applied_db).abs() >= 0.05 {
            (self.detector_db, self.applied_db) = (level, gain);
            ctx.request_paint();
        }
        if self.meter.refresh(device) {
            ctx.request_paint();
        }
    }

    fn busy(&self) -> bool {
        self.meter.busy()
    }
}

impl Widget for GainLawView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                if let Some(h) = self.handle_at(size, p) {
                    self.dragging = Some(h);
                    ctx.capture_pointer();
                    ctx.submit(PictureEdit::Begin(Self::param(h)));
                    ctx.set_handled();
                    ctx.request_paint();
                }
            }
            PointerKind::Move => {
                if let Some(h) = self.dragging {
                    let (i, v) = self.drag_value(size, h, p);
                    ctx.submit(PictureEdit::Set(i, v));
                    ctx.set_handled();
                } else {
                    let h = self.handle_at(size, p);
                    if h != self.hovered {
                        self.hovered = h;
                        ctx.set_cursor(match h {
                            Some(Handle::Range) => Some(CursorIcon::NsResize),
                            Some(_) => Some(CursorIcon::EwResize),
                            None => None,
                        });
                        ctx.request_paint();
                    }
                }
            }
            PointerKind::Up(PointerButton::Primary) => {
                if let Some(h) = self.dragging.take() {
                    ctx.release_pointer();
                    ctx.submit(PictureEdit::End(Self::param(h)));
                    ctx.set_handled();
                    ctx.request_paint();
                }
            }
            _ => {}
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let (listen, ext) = (self.at(SC_LISTEN) >= 0.5, self.at(SC_EXT) >= 0.5);
        self.labels = Labels::layout(ctx, "DETECTOR dB", "GAIN", listen, ext);
        self.meter.layout(ctx);
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let (area, meter) = plot::areas(size.w, size.h);
        plot::paint_ground(ctx, area, &pal);
        let unity = y_for(area, 0.0).round();
        ctx.fill(
            Rect::new(area.x, unity, area.w, 1.0),
            pal.faint.with_alpha(128),
        );
        ctx.push_clip(area, 0.0);
        let x_open = x_for(area, self.at(THRESHOLD).clamp(MIN_DB, MAX_DB));
        let x_close = x_for(area, self.open_line_db().clamp(MIN_DB, MAX_DB));
        if (x_open - x_close).abs() > 0.5 {
            ctx.fill(
                Rect::new(
                    x_open.min(x_close),
                    area.y,
                    (x_open - x_close).abs(),
                    area.h,
                ),
                pal.accent.with_alpha(26),
            );
        }
        ctx.fill(
            Rect::new(x_open.round(), area.y, 1.0, area.h),
            pal.accent.with_alpha(115),
        );
        // Where it lets go, dashed; where it triggers, solid.
        let letting_go = self.branch(area, true);
        for dash in letting_go.chunks(8).step_by(2) {
            ctx.polyline(dash, 1.0, pal.accent.with_alpha(77));
        }
        ctx.polyline(&self.branch(area, false), 2.0, pal.accent);
        for h in [Handle::Threshold, Handle::Hysteresis, Handle::Range] {
            let active = self.hovered == Some(h) || self.dragging == Some(h);
            plot::paint_handle(ctx, self.handle_pos(size, h), active, &pal);
        }
        ctx.pop_clip();
        if self.detector_db >= FLOOR_DB {
            let at = Point::new(
                x_for(area, self.detector_db.clamp(MIN_DB, MAX_DB)),
                y_for(area, self.applied_db.clamp(MIN_DB, MAX_DB)),
            );
            plot::paint_point(ctx, at, &pal);
        }
        plot::paint_frame(ctx, area, &self.labels, &pal);
        self.meter.paint(ctx, meter, &pal);
    }
}
