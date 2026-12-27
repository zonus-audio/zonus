//! The compressor's editor (C++ `CompressorView`): the transfer curve on equal -60 to 0 dB axes over
//! the unity diagonal, the knee shaded, the threshold marked, two handles (drag the knee for the
//! threshold, the right-hand end for the ratio), the operating point where the detector is now, a
//! banner when what you hear is not what the plot shows; beside it the gain-reduction meter; under
//! it SC EXT and SC LISTEN; then seven knobs.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::gain_reduction::GainReductionMeter;
use zonus_device_ui::parts::Palette;
use zonus_ui::{
    CursorIcon, EventCtx, LayoutCtx, PaintCtx, Point, PointerButton, PointerEvent, PointerKind,
    Rect, Size, Widget, WidgetCtx,
};

use super::{
    ATTACK, DETECTOR_SLOT, KNEE, MAKEUP, RATIO, RELEASE, SC_EXT, SC_FREQ, SC_LISTEN, THRESHOLD,
    transfer_db,
};
use crate::dynamics::detector;
use crate::dynamics::plot::{self, GRAB_R, Labels, MAX_DB, MIN_DB, db_at_x, db_at_y, x_for, y_for};
use crate::editor_kit::{KitEditor, KnobItem, Layout, Picture, PictureEdit, TopItem};

/// Quieter than this and the operating point is corner clutter.
const FLOOR_DB: f32 = -59.0;
/// The meter's range, dB of reduction (C++ `GainReductionMeter`'s default).
const METER_RANGE: f32 = 24.0;

pub fn db_label(v: f64) -> String {
    format!("{}{v:.1} dB", if v > 0.0 { "+" } else { "" })
}

pub fn ms_label(v: f64) -> String {
    if v < 10.0 {
        format!("{v:.1} ms")
    } else {
        format!("{} ms", v.round())
    }
}

pub fn ratio_label(v: f64) -> String {
    format!("{v:.1}:1")
}

pub fn knee_label(v: f64) -> String {
    if v <= 0.0 { "hard".into() } else { db_label(v) }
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
    size: (580, 330),
    top: &[],
    controls: &[
        TopItem::Switch {
            index: SC_EXT,
            label: "SC EXT",
            width: 70.0,
            tooltip: "Detect from the sidechain input instead of the signal passing through (pick \
                      the source track next to the preset menu)",
        },
        TopItem::Gap(4.0),
        TopItem::Switch {
            index: SC_LISTEN,
            label: "SC LISTEN",
            width: 86.0,
            tooltip: "Monitor what the detector hears, so you can set the high-pass by ear",
        },
    ],
    controls_right: true,
    knobs: &[
        knob(THRESHOLD, "THRESH", db_label, false),
        knob(RATIO, "RATIO", ratio_label, false),
        knob(KNEE, "KNEE", knee_label, false),
        knob(ATTACK, "ATTACK", ms_label, false),
        knob(RELEASE, "RELEASE", ms_label, false),
        knob(MAKEUP, "MAKEUP", db_label, true),
        knob(SC_FREQ, "SC HP", detector::hz_label, false),
    ],
    upper_knobs: &[],
    knob_inset: 2.0,
    margin: 8.0,
    meters: 1,
};

pub static EDITOR: KitEditor<TransferView> = KitEditor {
    layout: &LAYOUT,
    hook: None,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Threshold,
    Ratio,
}

/// The curve, its handles and the operating point, and the gain-reduction meter beside them.
pub struct TransferView {
    threshold: f32,
    ratio: f32,
    knee: f32,
    makeup: f32,
    listening: bool,
    external: bool,
    detector_db: f32,
    meter: GainReductionMeter,
    hovered: Option<Handle>,
    dragging: Option<Handle>,
    labels: Labels,
}

impl TransferView {
    fn transfer(&self, db: f32) -> f32 {
        transfer_db(db, self.threshold, self.ratio, self.makeup, self.knee)
    }

    /// Where handle `h` sits in a picture of `size`.
    pub fn handle_pos(&self, size: Size, h: Handle) -> Point {
        let (area, _) = plot::areas(size.w, size.h);
        let in_db = match h {
            Handle::Threshold => self.threshold,
            Handle::Ratio => MAX_DB,
        };
        Point::new(
            x_for(area, in_db.clamp(MIN_DB, MAX_DB)),
            y_for(area, self.transfer(in_db)).clamp(area.y, area.y + area.h),
        )
    }

    fn handle_at(&self, size: Size, p: Point) -> Option<Handle> {
        [Handle::Threshold, Handle::Ratio]
            .into_iter()
            .find(|h| plot::near(self.handle_pos(size, *h), p, GRAB_R))
    }

    /// What dragging `h` to `p` sets: the threshold where the knee is, the ratio that puts the
    /// curve's end there.
    fn drag_value(&self, size: Size, h: Handle, p: Point) -> Option<(usize, f64)> {
        let (area, _) = plot::areas(size.w, size.h);
        match h {
            Handle::Threshold => Some((THRESHOLD, f64::from(db_at_x(area, p.x)))),
            Handle::Ratio => {
                let over = MAX_DB - self.threshold;
                let above = db_at_y(area, p.y) - self.makeup - self.threshold;
                (over > 0.01 && above > 0.01).then(|| (RATIO, f64::from(over / above)))
            }
        }
    }

    pub fn detector_db(&self) -> f32 {
        self.detector_db
    }

    /// The gain-reduction meter's bar and peak hold, dB of reduction.
    pub fn meter(&self) -> (f32, f32) {
        (self.meter.bar(), self.meter.hold())
    }

    fn param(h: Handle) -> usize {
        match h {
            Handle::Threshold => THRESHOLD,
            Handle::Ratio => RATIO,
        }
    }

    fn read(&mut self, device: &EditorContext) -> bool {
        let before = (
            self.threshold,
            self.ratio,
            self.knee,
            self.makeup,
            self.listening,
            self.external,
        );
        self.threshold = device.value(THRESHOLD) as f32;
        self.ratio = device.value(RATIO) as f32;
        self.knee = device.value(KNEE) as f32;
        self.makeup = device.value(MAKEUP) as f32;
        self.listening = device.value(SC_LISTEN) >= 0.5;
        self.external = device.value(SC_EXT) >= 0.5;
        before
            != (
                self.threshold,
                self.ratio,
                self.knee,
                self.makeup,
                self.listening,
                self.external,
            )
    }
}

impl Picture for TransferView {
    fn new(device: &EditorContext) -> Self {
        let mut v = Self {
            threshold: 0.0,
            ratio: 1.0,
            knee: 0.0,
            makeup: 0.0,
            listening: false,
            external: false,
            detector_db: -100.0,
            meter: GainReductionMeter::new(METER_RANGE),
            hovered: None,
            dragging: None,
            labels: Labels::default(),
        };
        v.read(device);
        v
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let banner = (self.listening, self.external);
        if self.read(device) {
            if banner != (self.listening, self.external) {
                ctx.request_layout();
            }
            ctx.request_paint();
        }
        let now_db = device.meter(DETECTOR_SLOT);
        if (now_db - self.detector_db).abs() >= 0.05 {
            self.detector_db = now_db;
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

impl Widget for TransferView {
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
                    if let Some((i, v)) = self.drag_value(size, h, p) {
                        ctx.submit(PictureEdit::Set(i, v));
                    }
                    ctx.set_handled();
                } else {
                    let h = self.handle_at(size, p);
                    if h != self.hovered {
                        self.hovered = h;
                        ctx.set_cursor(match h {
                            Some(Handle::Threshold) => Some(CursorIcon::EwResize),
                            Some(Handle::Ratio) => Some(CursorIcon::NsResize),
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
        self.labels = Labels::layout(ctx, "IN dB", "OUT", self.listening, self.external);
        self.meter.layout(ctx);
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let (area, meter) = plot::areas(size.w, size.h);
        plot::paint_ground(ctx, area, &pal);
        let (left, right, top, bottom) = (area.x, area.x + area.w, area.y, area.y + area.h);
        ctx.line(
            Point::new(left, bottom),
            Point::new(right, top),
            1.0,
            pal.faint.with_alpha(128),
        );
        ctx.push_clip(area, 0.0);
        if self.knee > 0.0 {
            let x0 = x_for(area, (self.threshold - self.knee * 0.5).max(MIN_DB));
            let x1 = x_for(area, (self.threshold + self.knee * 0.5).min(MAX_DB));
            ctx.fill(
                Rect::new(x0, top, (x1 - x0).max(1.0), area.h),
                pal.accent.with_alpha(26),
            );
        }
        let tx = x_for(area, self.threshold).round();
        ctx.fill(Rect::new(tx, top, 1.0, area.h), pal.accent.with_alpha(115));
        let curve: Vec<Point> = (0..=area.w as usize)
            .map(|px| {
                let x = left + px as f32;
                Point::new(x, y_for(area, self.transfer(db_at_x(area, x))))
            })
            .collect();
        ctx.polyline(&curve, 2.0, pal.accent);
        for h in [Handle::Threshold, Handle::Ratio] {
            let active = self.hovered == Some(h) || self.dragging == Some(h);
            plot::paint_handle(ctx, self.handle_pos(size, h), active, &pal);
        }
        ctx.pop_clip();
        if self.detector_db >= FLOOR_DB {
            let in_db = self.detector_db.clamp(MIN_DB, MAX_DB);
            let at = Point::new(
                x_for(area, in_db),
                y_for(area, self.transfer(in_db)).clamp(top, bottom),
            );
            plot::paint_point(ctx, at, &pal);
        }
        plot::paint_frame(ctx, area, &self.labels, &pal);
        self.meter.paint(ctx, meter, &pal);
    }
}
