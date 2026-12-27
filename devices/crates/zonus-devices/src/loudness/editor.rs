//! The loudness meter's editor (C++ `LoudnessMeterView`), an EBU-mode meter: momentary and
//! short-term bars on a LUFS scale with their maxima and the target, the true-peak bar with its
//! -1 dBTP ceiling, the distribution of the momentary loudness since the last reset, a gauge of the
//! integrated loudness against the target, the read-outs, and a history of the last 16 seconds.
//! Under it the target: a caption, -14 and -23, a slider with its value, and Reset.
//!
//! The history and the distribution are the editor's, sampled 20 times a second as the C++ timer
//! does, whatever rate the window repaints at.

use std::time::{Duration, Instant};

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{
    Border, Colour, LayoutCtx, Paint, PaintCtx, Point, Rect, Size, TextLayout, Theme, Ui, Widget,
    WidgetCtx, WidgetState,
};

use super::{
    INTEGRATED_SLOT, MAX_MOMENTARY_SLOT, MAX_SHORT_TERM_SLOT, MOMENTARY_SLOT, RANGE_SLOT, RESET,
    SHORT_TERM_SLOT, SLOTS, TARGET, TRUE_PEAK_SLOT,
};
use crate::editor_kit::{KitApp, KitEditor, Layout, Picture, TopItem};

const TOP_LUFS: f32 = -3.0;
const BOTTOM_LUFS: f32 = -45.0;
/// About 16 s at 20 Hz.
pub const HIST_CAP: usize = 320;
pub const DIST_BINS: usize = 60;
const SILENCE: f32 = -100.0;
const TICK: Duration = Duration::from_millis(50);

pub const MINUS_14: u32 = 1;
pub const MINUS_23: u32 = 2;
pub const RESET_BUTTON: u32 = 3;

fn target_label(v: f64) -> String {
    format!("{v:.1} LUFS")
}

static LAYOUT: Layout = Layout {
    size: (510, 322),
    top: &[],
    controls: &[
        TopItem::Label {
            text: "Target",
            width: 48.0,
        },
        TopItem::Action {
            id: MINUS_14,
            label: "-14",
            width: 34.0,
            tooltip: "The streaming target, -14 LUFS",
        },
        TopItem::Gap(4.0),
        TopItem::Action {
            id: MINUS_23,
            label: "-23",
            width: 34.0,
            tooltip: "The broadcast target, -23 LUFS (EBU R128)",
        },
        TopItem::Gap(8.0),
        TopItem::Slider {
            index: TARGET,
            tooltip: "The loudness the gauge and the zones are measured against",
        },
        TopItem::Value {
            index: TARGET,
            width: 62.0,
            format: target_label,
        },
        TopItem::Gap(10.0),
        TopItem::Action {
            id: RESET_BUTTON,
            label: "Reset",
            width: 74.0,
            tooltip: "Start the integrated measurement, the range, the maxima and the true peak \
                      again",
        },
    ],
    controls_right: false,
    knobs: &[],
    upper_knobs: &[],
    knob_inset: 3.0,
    margin: 10.0,
    meters: SLOTS,
};

pub static EDITOR: KitEditor<LoudnessView> = KitEditor {
    layout: &LAYOUT,
    hook: Some(after_update),
};

fn write(context: &EditorContext, index: usize, value: f64) {
    context.begin(index);
    context.set(index, value);
    context.end(index);
}

/// -14, -23 and Reset.
fn after_update(app: &mut KitApp<LoudnessView>, ui: &mut Ui) {
    let pressed = app.take_pressed();
    for id in &pressed {
        match *id {
            MINUS_14 => write(&app.context, TARGET, -14.0),
            MINUS_23 => write(&app.context, TARGET, -23.0),
            _ => app.context.signal(RESET),
        }
    }
    if pressed.contains(&RESET_BUTTON)
        && let Some(pic) = app.probe().map(|p| p.picture)
    {
        ui.with_widget::<LoudnessView, _>(pic, |v, ctx| {
            v.clear();
            ctx.request_paint();
        });
    }
}

/// The reading as the read-outs write it: "-inf" at or below -70.
pub fn lufs_label(lufs: f32) -> String {
    if lufs <= -70.0 {
        "-inf".into()
    } else {
        format!("{lufs:.1}")
    }
}

fn tp_label(db: f32) -> String {
    if db <= -99.0 {
        "-inf".into()
    } else {
        format!("{db:.1}")
    }
}

fn norm_of(lufs: f32) -> f32 {
    ((lufs - BOTTOM_LUFS) / (TOP_LUFS - BOTTOM_LUFS)).clamp(0.0, 1.0)
}

fn y_for(area: Rect, lufs: f32) -> f32 {
    area.y + area.h - norm_of(lufs) * area.h
}

/// The meter's colours (C++ `meterLow`, `meterMid`, `meterHigh`), the app's when its theme has them.
#[derive(Clone, Copy)]
struct Zones {
    low: Colour,
    mid: Colour,
    high: Colour,
}

impl Zones {
    fn of(theme: &Theme) -> Zones {
        let get = |token: &str, fallback: u32| {
            let c = theme.colour(token, WidgetState::default());
            if c == Theme::MISSING {
                Colour::rgb(fallback)
            } else {
                c
            }
        };
        Zones {
            low: get("zonus.meter.low", 0x32CD32),
            mid: get("zonus.meter.mid", 0xFFFF00),
            high: get("zonus.meter.high", 0xFF0000),
        }
    }

    /// On target green, over it amber and then red.
    fn for_dev(self, dev: f32) -> Colour {
        if dev > 2.0 {
            self.high
        } else if dev > 0.5 {
            self.mid
        } else {
            self.low
        }
    }
}

/// The readings the picture draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Readings {
    pub momentary: f32,
    pub short_term: f32,
    pub integrated: f32,
    pub max_momentary: f32,
    pub max_short_term: f32,
    pub range: f32,
    pub true_peak: f32,
}

impl Readings {
    fn of(device: &EditorContext) -> Readings {
        // A slot never written reads 0, which is no reading: the device writes the floor from its
        // first block on, and a momentary, short-term and true peak all exactly 0 is a device that
        // has not run yet (an editor opened on an inactive device showed 0 LUFS and counted it).
        let unwritten = [MOMENTARY_SLOT, SHORT_TERM_SLOT, TRUE_PEAK_SLOT]
            .iter()
            .all(|&s| device.meter(s) == 0.0);
        if unwritten {
            return Readings::SILENT;
        }
        Readings {
            momentary: device.meter(MOMENTARY_SLOT),
            short_term: device.meter(SHORT_TERM_SLOT),
            integrated: device.meter(INTEGRATED_SLOT),
            max_momentary: device.meter(MAX_MOMENTARY_SLOT),
            max_short_term: device.meter(MAX_SHORT_TERM_SLOT),
            range: device.meter(RANGE_SLOT),
            true_peak: device.meter(TRUE_PEAK_SLOT),
        }
    }

    const SILENT: Readings = Readings {
        momentary: SILENCE,
        short_term: SILENCE,
        integrated: SILENCE,
        max_momentary: SILENCE,
        max_short_term: SILENCE,
        range: 0.0,
        true_peak: SILENCE,
    };
}

#[derive(Default)]
struct Texts {
    title: Option<TextLayout>,
    scale: Vec<TextLayout>,
    bars: Vec<TextLayout>,
    gauge: Vec<TextLayout>,
    cells: Vec<(TextLayout, TextLayout, TextLayout)>,
}

pub struct LoudnessView {
    target: f32,
    now: Readings,
    hist_m: Vec<f32>,
    hist_s: Vec<f32>,
    hist_pos: usize,
    hist_count: usize,
    dist: [u32; DIST_BINS],
    dist_max: u32,
    last_tick: Option<Instant>,
    texts: Texts,
}

impl LoudnessView {
    /// The history and the distribution forgotten (Reset).
    pub fn clear(&mut self) {
        self.hist_m.fill(SILENCE);
        self.hist_s.fill(SILENCE);
        self.hist_pos = 0;
        self.hist_count = 0;
        self.dist = [0; DIST_BINS];
        self.dist_max = 1;
    }

    pub fn readings(&self) -> Readings {
        self.now
    }

    /// How many history entries are kept, and the distribution's counts.
    pub fn history_len(&self) -> usize {
        self.hist_count
    }

    pub fn distribution(&self) -> &[u32; DIST_BINS] {
        &self.dist
    }

    /// One 20 Hz tick: the readings into the history, the momentary into the distribution.
    fn tick(&mut self) {
        let m = self.now.momentary;
        self.hist_m[self.hist_pos] = m;
        self.hist_s[self.hist_pos] = self.now.short_term;
        self.hist_pos = (self.hist_pos + 1) % HIST_CAP;
        self.hist_count = (self.hist_count + 1).min(HIST_CAP);
        if m > BOTTOM_LUFS {
            let bin = (((m - BOTTOM_LUFS) / (TOP_LUFS - BOTTOM_LUFS) * DIST_BINS as f32) as i32)
                .clamp(0, DIST_BINS as i32 - 1) as usize;
            self.dist[bin] += 1;
            self.dist_max = self.dist_max.max(self.dist[bin]);
        }
    }

    /// The picture's areas: the meters' block (scale, M, S, TP, distribution), the gauge, the
    /// three read-out rows, the history.
    fn areas(size: Size) -> Areas {
        let mut area = Rect::new(0.0, 0.0, size.w, size.h);
        let title = take_top(&mut area, 16.0);
        take_top(&mut area, 4.0);
        let history = take_bottom(&mut area, 66.0);
        take_bottom(&mut area, 6.0);
        let mut meters = take_left(&mut area, 182.0);
        let scale = take_left(&mut meters, 24.0);
        take_left(&mut meters, 2.0);
        let m = take_left(&mut meters, 30.0);
        take_left(&mut meters, 4.0);
        let s = take_left(&mut meters, 30.0);
        take_left(&mut meters, 5.0);
        let tp = take_left(&mut meters, 14.0);
        take_left(&mut meters, 7.0);
        let dist = meters;
        take_left(&mut area, 14.0);
        let mut top_row = take_top(&mut area, 102.0);
        let gauge = take_left(&mut top_row, 116.0);
        take_left(&mut top_row, 10.0);
        let momentary = take_top(&mut top_row, 50.0);
        let short_term = top_row;
        let mut r2 = take_top(&mut area, 34.0);
        let half = r2.w / 2.0;
        let range = take_left(&mut r2, half);
        let mut r3 = take_top(&mut area, 30.0);
        let half = r3.w / 2.0;
        let max_m = take_left(&mut r3, half);
        Areas {
            title,
            scale,
            bars: [m, s],
            tp,
            dist,
            gauge,
            cells: [momentary, short_term, range, r2, max_m, r3],
            history,
        }
    }
}

struct Areas {
    title: Rect,
    scale: Rect,
    bars: [Rect; 2],
    tp: Rect,
    dist: Rect,
    gauge: Rect,
    /// Momentary, short-term, range, true peak, max M, max S.
    cells: [Rect; 6],
    history: Rect,
}

fn take_top(r: &mut Rect, h: f32) -> Rect {
    let h = h.min(r.h);
    let out = Rect::new(r.x, r.y, r.w, h);
    r.y += h;
    r.h -= h;
    out
}

fn take_bottom(r: &mut Rect, h: f32) -> Rect {
    let h = h.min(r.h);
    r.h -= h;
    Rect::new(r.x, r.y + r.h, r.w, h)
}

fn take_left(r: &mut Rect, w: f32) -> Rect {
    let w = w.min(r.w);
    let out = Rect::new(r.x, r.y, w, r.h);
    r.x += w;
    r.w -= w;
    out
}

impl Picture for LoudnessView {
    fn new(device: &EditorContext) -> Self {
        Self {
            target: device.value(TARGET) as f32,
            now: Readings::SILENT,
            hist_m: vec![SILENCE; HIST_CAP],
            hist_s: vec![SILENCE; HIST_CAP],
            hist_pos: 0,
            hist_count: 0,
            dist: [0; DIST_BINS],
            dist_max: 1,
            last_tick: None,
            texts: Texts::default(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let target = device.value(TARGET) as f32;
        let now = Readings::of(device);
        let moved = target != self.target || now != self.now;
        self.target = target;
        self.now = now;
        let t = ctx.now();
        let last = *self.last_tick.get_or_insert(t);
        let ticks = (t.saturating_duration_since(last).as_millis() / TICK.as_millis()) as u32;
        for _ in 0..ticks.min(HIST_CAP as u32) {
            self.tick();
        }
        if ticks > 0 {
            self.last_tick = Some(last + TICK * ticks);
        }
        if moved || ticks > 0 {
            ctx.request_layout();
            ctx.request_paint();
        }
    }

    fn busy(&self) -> bool {
        // The history scrolls while something is heard; in silence it holds still.
        self.now.momentary > -70.0
    }
}

impl Widget for LoudnessView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        let zones = Zones::of(ctx.theme());
        let bright = Colour::rgb(0xC8CAD2);
        let t = &mut self.texts;
        t.title = Some(bold_text_in(ctx, "LOUDNESS  -  EBU R128", 12.0, pal.text));
        t.scale = [-6, -14, -23, -30, -40]
            .iter()
            .map(|lu| text_in(ctx, &lu.to_string(), 9.0, pal.text_dim))
            .collect();
        t.bars = ["M", "S", "TP", "Dist"]
            .iter()
            .map(|l| bold_text_in(ctx, l, if *l == "Dist" { 9.5 } else { 10.0 }, pal.text))
            .collect();
        let r = self.now;
        let has = r.integrated > -70.0;
        let dev = r.integrated - self.target;
        let big = if has {
            format!("{}{dev:.1}", if dev >= 0.0 { "+" } else { "" })
        } else {
            "--".into()
        };
        t.gauge = vec![
            bold_text_in(
                ctx,
                &big,
                22.0,
                if has {
                    zones.for_dev(dev)
                } else {
                    pal.text_dim
                },
            ),
            text_in(ctx, "LU vs target", 9.5, pal.text_dim),
            text_in(
                ctx,
                &format!("I {} LUFS", lufs_label(r.integrated)),
                11.0,
                pal.text,
            ),
        ];
        let tp_colour = if r.true_peak > -1.0 {
            zones.high
        } else {
            bright
        };
        let rows: [(&str, String, &str, f32, Colour); 6] = [
            ("Momentary", lufs_label(r.momentary), "LUFS", 17.0, bright),
            ("Short-term", lufs_label(r.short_term), "LUFS", 17.0, bright),
            (
                "Range (LRA)",
                format!("{:.1}", r.range),
                "LU",
                15.0,
                pal.accent,
            ),
            ("True peak", tp_label(r.true_peak), "dBTP", 15.0, tp_colour),
            ("Max M", lufs_label(r.max_momentary), "LUFS", 13.0, pal.text),
            (
                "Max S",
                lufs_label(r.max_short_term),
                "LUFS",
                13.0,
                pal.text,
            ),
        ];
        t.cells = rows
            .iter()
            .map(|(label, value, unit, size, colour)| {
                (
                    text_in(ctx, label, 11.0, pal.text_dim),
                    bold_text_in(ctx, value, *size, *colour),
                    text_in(ctx, unit, 10.0, pal.text_dim),
                )
            })
            .collect();
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let zones = Zones::of(ctx.theme());
        let a = Self::areas(ctx.size());
        let t = &self.texts;
        let ground = pal.well;
        let frame = Border {
            width: 1.0,
            colour: pal.divider,
        };
        if let Some(title) = &t.title {
            ctx.text(title, Point::new(a.title.x, a.title.y));
        }

        // The scale.
        for (k, lu) in [-6.0f32, -14.0, -23.0, -30.0, -40.0].iter().enumerate() {
            let y = y_for(a.scale, *lu);
            let right = a.scale.x + a.scale.w;
            ctx.fill(Rect::new(right - 4.0, y, 4.0, 1.0), pal.divider);
            if let Some(l) = t.scale.get(k) {
                ctx.text(
                    l,
                    Point::new(right - 5.0 - l.width(), (y - l.height() / 2.0).round()),
                );
            }
        }

        // The momentary and short-term bars.
        let readings = [
            (self.now.momentary, self.now.max_momentary),
            (self.now.short_term, self.now.max_short_term),
        ];
        for (k, (lufs, hold)) in readings.iter().enumerate() {
            let area = a.bars[k];
            let bar = Rect::new(area.x, area.y, area.w, (area.h - 16.0).max(1.0));
            ctx.fill(bar, ground);
            let top = y_for(bar, *lufs);
            let bottom = bar.y + bar.h;
            if top < bottom {
                // Green at the bottom, amber at the target, red at the top, up to the level.
                let mid_y =
                    y_for(bar, self.target).clamp(bar.y + 0.05 * bar.h, bar.y + 0.95 * bar.h);
                let lower_top = top.max(mid_y);
                ctx.rounded(
                    Rect::new(bar.x, lower_top, bar.w, bottom - lower_top),
                    0.0,
                    Paint::Linear {
                        from: Point::new(0.0, bottom),
                        to: Point::new(0.0, mid_y),
                        start: zones.low,
                        end: zones.mid,
                    },
                );
                if top < mid_y {
                    ctx.rounded(
                        Rect::new(bar.x, top, bar.w, mid_y - top),
                        0.0,
                        Paint::Linear {
                            from: Point::new(0.0, mid_y),
                            to: Point::new(0.0, bar.y),
                            start: zones.mid,
                            end: zones.high,
                        },
                    );
                }
            }
            let ty = y_for(bar, self.target);
            ctx.fill(Rect::new(bar.x, ty, bar.w, 1.0), pal.accent);
            if *hold > BOTTOM_LUFS {
                let hy = y_for(bar, *hold);
                ctx.fill(
                    Rect::new(bar.x, hy - 1.0, bar.w, 2.0),
                    Colour::rgb(0xFFFFFF),
                );
            }
            ctx.stroke(bar, 0.0, frame);
            if let Some(l) = t.bars.get(k) {
                ctx.text(
                    l,
                    Point::new(
                        (area.x + (area.w - l.width()) / 2.0).round(),
                        bar.y + bar.h + 2.0,
                    ),
                );
            }
        }

        // The true peak, -24 to 0 dBTP, its -1 dBTP ceiling.
        {
            let area = a.tp;
            let bar = Rect::new(area.x, area.y, area.w, (area.h - 16.0).max(1.0));
            ctx.fill(bar, ground);
            let norm = |db: f32| ((db + 24.0) / 24.0).clamp(0.0, 1.0);
            let bottom = bar.y + bar.h;
            let top = bottom - norm(self.now.true_peak) * bar.h;
            if top < bottom {
                let c = if self.now.true_peak > -1.0 {
                    zones.high
                } else {
                    zones.low
                };
                ctx.fill(Rect::new(bar.x, top, bar.w, bottom - top), c);
            }
            let cy = bottom - norm(-1.0) * bar.h;
            ctx.fill(Rect::new(bar.x, cy, bar.w, 1.0), zones.high);
            ctx.stroke(bar, 0.0, frame);
            if let Some(l) = t.bars.get(2) {
                ctx.text(
                    l,
                    Point::new(
                        (area.x + (area.w - l.width()) / 2.0).round(),
                        bar.y + bar.h + 2.0,
                    ),
                );
            }
        }

        // The distribution of the momentary loudness.
        {
            let area = a.dist;
            let col = Rect::new(area.x, area.y, area.w, (area.h - 16.0).max(1.0));
            ctx.fill(col, ground);
            let bh = col.h / DIST_BINS as f32 + 1.0;
            for (b, &count) in self.dist.iter().enumerate() {
                if count == 0 {
                    continue;
                }
                let bin_lufs =
                    BOTTOM_LUFS + (b as f32 + 0.5) / DIST_BINS as f32 * (TOP_LUFS - BOTTOM_LUFS);
                let y = y_for(col, bin_lufs);
                let w = count as f32 / self.dist_max as f32 * (col.w - 2.0);
                ctx.fill(
                    Rect::new(col.x + 1.0, y - bh * 0.5, w, bh),
                    zones.for_dev(bin_lufs - self.target),
                );
            }
            let ty = y_for(col, self.target);
            ctx.fill(Rect::new(col.x, ty, col.w, 1.0), pal.accent.with_alpha(178));
            ctx.stroke(col, 0.0, frame);
            if let Some(l) = t.bars.get(3) {
                ctx.text(
                    l,
                    Point::new(
                        (area.x + (area.w - l.width()) / 2.0).round(),
                        col.y + col.h + 2.0,
                    ),
                );
            }
        }

        self.paint_gauge(ctx, a.gauge, zones);

        // The read-outs: label left, value right against a unit column.
        for (k, cell) in a.cells.iter().enumerate() {
            let Some((label, value, unit)) = t.cells.get(k) else {
                continue;
            };
            let unit_x = cell.x + cell.w - 42.0;
            let mid = cell.y + cell.h / 2.0;
            ctx.text(
                label,
                Point::new(cell.x, (mid - label.height() / 2.0).round()),
            );
            ctx.text(
                value,
                Point::new(unit_x - value.width(), (mid - value.height() / 2.0).round()),
            );
            ctx.text(
                unit,
                Point::new(unit_x + 4.0, (mid - unit.height() / 2.0).round()),
            );
        }

        // The history: the momentary faint, the short-term bright.
        {
            let area = a.history;
            ctx.fill(area, ground);
            let ty = y_for(area, self.target);
            ctx.fill(
                Rect::new(area.x, ty, area.w, 1.0),
                pal.accent.with_alpha(153),
            );
            if self.hist_count >= 2 {
                let dx = area.w / (HIST_CAP - 1) as f32;
                let line = |h: &[f32]| -> Vec<Point> {
                    (0..self.hist_count)
                        .map(|k| {
                            let idx = (self.hist_pos + HIST_CAP - self.hist_count + k) % HIST_CAP;
                            Point::new(area.x + dx * k as f32, y_for(area, h[idx]))
                        })
                        .collect()
                };
                ctx.polyline(&line(&self.hist_m), 1.0, zones.mid.with_alpha(140));
                ctx.polyline(&line(&self.hist_s), 1.5, zones.low);
            }
            ctx.stroke(area, 0.0, frame);
        }
    }
}

impl LoudnessView {
    /// The integrated loudness against the target on a 270-degree gauge, -12 to +6 LU.
    fn paint_gauge(&self, ctx: &mut PaintCtx, area: Rect, zones: Zones) {
        use std::f32::consts::PI;
        let (start, end) = (1.25 * PI, 2.75 * PI);
        let cx = area.x + area.w / 2.0;
        let cy = area.y + area.h / 2.0 + area.h * 0.10;
        let r = area.w.min(area.h) * 0.42;
        let line_w = 7.0;
        let frac = |dev: f32| ((dev + 12.0) / 18.0).clamp(0.0, 1.0);
        let angle = |dev: f32| start + frac(dev) * (end - start);
        let mut arc = |a0: f32, a1: f32, c: Colour, w: f32| {
            let steps = (((a1 - a0).abs() / 0.05).ceil() as usize).max(1);
            let pts: Vec<Point> = (0..=steps)
                .map(|i| {
                    let a = a0 + (a1 - a0) * i as f32 / steps as f32;
                    Point::new(cx + r * a.sin(), cy - r * a.cos())
                })
                .collect();
            ctx.polyline(&pts, w, c);
        };
        arc(start, angle(0.5), zones.low.with_alpha(77), line_w);
        arc(angle(0.5), angle(2.0), zones.mid.with_alpha(77), line_w);
        arc(angle(2.0), end, zones.high.with_alpha(77), line_w);
        let has = self.now.integrated > -70.0;
        let dev = self.now.integrated - self.target;
        if has {
            arc(start, angle(dev), zones.for_dev(dev), line_w);
        }
        // The target's tick, 0 LU.
        let a = angle(0.0);
        let p0 = Point::new(cx + (r - line_w) * a.sin(), cy - (r - line_w) * a.cos());
        let p1 = Point::new(cx + (r + 3.0) * a.sin(), cy - (r + 3.0) * a.cos());
        ctx.line(p0, p1, 2.0, Colour::rgb(0xC8CAD2));
        // The deviation, its caption and the integrated value in the middle.
        let mut y = cy - r * 0.7;
        let heights = [26.0, 12.0, r * 1.1 - 38.0];
        for (k, l) in self.texts.gauge.iter().enumerate() {
            let h = heights[k];
            ctx.text(
                l,
                Point::new(
                    (cx - l.width() / 2.0).round(),
                    (y + (h - l.height()) / 2.0).round(),
                ),
            );
            y += h;
        }
    }
}
