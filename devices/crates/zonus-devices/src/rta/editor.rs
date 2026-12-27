//! The realtime analyser's editor (C++ `RtaView`), which is the whole device: bars, and a number
//! under the pointer. Each bar is the energy of its band, the tilt drawn into the bars (referenced
//! at 1 kHz) while the dB scale down the side stays untilted and says so; peak hold a thin line
//! above each bar. The lists choose the bands, the input and the window; DECAY, TILT and RANGE.

use std::time::Instant;

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_device_ui::spectrum::{Analyser, FFT_SIZE, FLOOR_DB};
use zonus_ui::{
    Border, EventCtx, LayoutCtx, PaintCtx, Point, PointerEvent, PointerKind, Rect, Size,
    TextLayout, Widget, WidgetCtx,
};

use super::{
    BAND_LABELS, BANDS, DECAY, HI_HZ, HOLD, LO_HZ, MAX_BANDS, RANGE, SOURCE_LABELS, SRC,
    TAP_POS_SLOT, TILT, WINDOW, WINDOW_LABELS, band_edges, decay_db_per_second, floor_db,
    num_bands, peak_hold, read_tap, tilt_db_per_octave, window_of,
};
use crate::crossover::editor::ACCENT_LIGHT;
use crate::editor_kit::{KitEditor, KnobItem, Layout, Picture, TopItem};

/// The C++ timer's rate, which DECAY's dB per second is divided by.
const REFRESH_HZ: f32 = 30.0;
const GRID_HZ: [f32; 6] = [50.0, 100.0, 500.0, 1000.0, 5000.0, 10000.0];

fn hz_label(hz: f32) -> String {
    if hz >= 10_000.0 {
        format!("{} kHz", (hz / 1000.0).round())
    } else if hz >= 1000.0 {
        format!("{:.1} kHz", hz / 1000.0)
    } else {
        format!("{} Hz", hz.round())
    }
}

fn decay_label(v: f64) -> String {
    format!("{} dB/s", v.round())
}

fn tilt_label(v: f64) -> String {
    if v < 0.05 {
        "flat".into()
    } else {
        format!("{v:.1} dB/oct")
    }
}

fn range_label(v: f64) -> String {
    format!("{} dB", v.round())
}

const fn knob(index: usize, caption: &'static str, format: fn(f64) -> String) -> KnobItem {
    KnobItem {
        index,
        caption,
        format,
        bipolar: false,
    }
}

static LAYOUT: Layout = Layout {
    size: (680, 380),
    top: &[
        TopItem::Combo {
            index: BANDS,
            labels: &BAND_LABELS,
            width: 92.0,
            tooltip: "How finely the range is divided. Fewer bands is easier to read at a glance; \
                      more of them resolves a narrow peak",
        },
        TopItem::Gap(6.0),
        TopItem::Combo {
            index: SRC,
            labels: &SOURCE_LABELS,
            width: 76.0,
            tooltip: "Which channel is analysed. Sum hears both, which is what a balance question \
                      is usually about",
        },
        TopItem::Gap(6.0),
        TopItem::Combo {
            index: WINDOW,
            labels: &WINDOW_LABELS,
            width: 128.0,
            tooltip: "Rectangular resolves two close tones that the others smear together, at the \
                      price of skirts around a single one. Blackman-Harris buries the skirts, for \
                      finding a quiet partial beside a loud one",
        },
        TopItem::Gap(12.0),
        TopItem::Switch {
            index: HOLD,
            label: "PEAK HOLD",
            width: 86.0,
            tooltip: "Keep the highest each band has reached, as a line above it",
        },
    ],
    controls: &[],
    controls_right: false,
    knobs: &[
        knob(DECAY, "DECAY", decay_label),
        knob(TILT, "TILT", tilt_label),
        knob(RANGE, "RANGE", range_label),
    ],
    upper_knobs: &[],
    knob_inset: 3.0,
    margin: 10.0,
    meters: 1,
};

pub static EDITOR: KitEditor<BarsView> = KitEditor {
    layout: &LAYOUT,
    hook: None,
};

pub struct BarsView {
    params: Vec<f64>,
    analyser: Analyser,
    recent: Vec<f32>,
    /// The tap's position last read: a new one means new audio.
    seen: f32,
    rate: f64,
    shown: [f32; MAX_BANDS],
    peaks: [f32; MAX_BANDS],
    hovered: Option<usize>,
    analysed: Option<Instant>,
    texts: Vec<TextLayout>,
    scale_hz: Vec<TextLayout>,
    scale_db: Vec<TextLayout>,
}

impl BarsView {
    /// The plot: the picture less the frequency scale under it and the level scale down its right.
    pub fn plot(size: Size) -> Rect {
        Rect::new(
            0.0,
            0.0,
            (size.w - 26.0).max(1.0),
            (size.h - 12.0 - 13.0).max(1.0),
        )
    }

    fn x_for(r: Rect, hz: f32) -> f32 {
        let t = (hz.clamp(LO_HZ, HI_HZ).log10() - LO_HZ.log10()) / (HI_HZ.log10() - LO_HZ.log10());
        r.x + t * r.w
    }

    fn hz_for(r: Rect, x: f32) -> f32 {
        let t = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
        10f32.powf(LO_HZ.log10() + t * (HI_HZ.log10() - LO_HZ.log10()))
    }

    fn y_for(&self, r: Rect, db: f32) -> f32 {
        let floor = floor_db(&self.params);
        let t = ((0.0 - db) / (-floor).max(1.0)).clamp(0.0, 1.0);
        r.y + t * r.h
    }

    /// The tilt drawn into a band at `hz`, referenced at 1 kHz.
    pub fn tilt_at(&self, hz: f32) -> f32 {
        tilt_db_per_octave(&self.params) * (hz.max(1.0) / 1000.0).log2()
    }

    /// Band `b`'s level now, dBFS, untilted.
    pub fn band_db(&self, b: usize) -> f32 {
        self.shown[b]
    }

    pub fn peak_db(&self, b: usize) -> f32 {
        self.peaks[b]
    }

    pub fn hovered(&self) -> Option<usize> {
        self.hovered
    }

    /// The line at the plot's top left: the hovered band's edges and level, or the band count and
    /// the tilt.
    pub fn read_out(&self) -> String {
        let n = num_bands(&self.params);
        match self.hovered.filter(|&b| b < n) {
            Some(b) => {
                let (lo, hi) = band_edges(n, b);
                format!(
                    "{}  \u{2013}  {}     {:.1} dBFS",
                    hz_label(lo),
                    hz_label(hi),
                    self.shown[b]
                )
            }
            None => {
                let tilt = tilt_db_per_octave(&self.params);
                if tilt < 0.05 {
                    format!("{n} bands  no tilt")
                } else {
                    format!("{n} bands  {tilt:.1} dB/oct tilt")
                }
            }
        }
    }
}

impl Picture for BarsView {
    fn new(device: &EditorContext) -> Self {
        Self {
            params: crate::gate::values_of(device),
            analyser: Analyser::new(),
            recent: vec![0.0; FFT_SIZE],
            seen: -1.0,
            rate: 48_000.0,
            shown: [FLOOR_DB; MAX_BANDS],
            peaks: [FLOOR_DB; MAX_BANDS],
            hovered: None,
            analysed: None,
            texts: Vec::new(),
            scale_hz: Vec::new(),
            scale_db: Vec::new(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let params = crate::gate::values_of(device);
        if params != self.params {
            // The bands moved, or hold was switched: the old holds mean nothing.
            if params[BANDS] != self.params[BANDS] || params[HOLD] != self.params[HOLD] {
                self.peaks = [FLOOR_DB; MAX_BANDS];
            }
            self.params = params;
            ctx.request_layout();
            ctx.request_paint();
        }
        let at = device.meter(TAP_POS_SLOT);
        if at == self.seen {
            return;
        }
        self.seen = at;
        read_tap(|s| device.meter(s), &mut self.recent);
        // DECAY is per second; the analyser falls per update, which here come as the window paints.
        let now = Instant::now();
        let seconds = self.analysed.map_or(1.0 / REFRESH_HZ, |t| {
            now.duration_since(t).as_secs_f32().min(0.25)
        });
        self.analysed = Some(now);
        self.analyser.set_window(window_of(&self.params));
        self.analyser
            .update_falling(&self.recent, decay_db_per_second(&self.params) * seconds);
        self.rate = device.sample_rate().unwrap_or(48_000.0);
        let n = num_bands(&self.params);
        let holding = peak_hold(&self.params);
        for b in 0..n {
            let (lo, hi) = band_edges(n, b);
            self.shown[b] = self.analyser.band_level_db(lo, hi, self.rate);
            if holding {
                self.peaks[b] = self.peaks[b].max(self.shown[b]);
            }
        }
        ctx.request_layout();
        ctx.request_paint();
    }
}

impl Widget for BarsView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        if !matches!(e.kind, PointerKind::Move) {
            return;
        }
        let (p, size) = (ctx.local(e.pos), ctx.size());
        let r = Self::plot(size);
        let n = num_bands(&self.params);
        let band = r.contains(p).then(|| {
            let hz = Self::hz_for(r, p.x);
            (0..n).find(|&b| {
                let (lo, hi) = band_edges(n, b);
                hz >= lo && hz < hi
            })
        });
        let band = band.flatten();
        if band != self.hovered {
            self.hovered = band;
            ctx.request_layout();
            ctx.request_paint();
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.texts = vec![bold_text_in(ctx, &self.read_out(), 9.0, pal.text_dim)];
        if tilt_db_per_octave(&self.params) >= 0.05 {
            self.texts.push(text_in(
                ctx,
                "bars are tilted; the scale and the read-out are not",
                8.5,
                pal.text_dim,
            ));
        }
        self.scale_hz = GRID_HZ
            .iter()
            .map(|&f| text_in(ctx, &hz_label(f), 8.5, pal.text_dim))
            .collect();
        let floor = floor_db(&self.params);
        let mut db = 0.0f32;
        self.scale_db.clear();
        while db > floor {
            self.scale_db
                .push(text_in(ctx, &format!("{}", db.round()), 8.5, pal.text_dim));
            db -= 12.0;
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let r = Self::plot(ctx.size());
        ctx.fill(r, pal.well);
        let (top, bottom) = (r.y, r.y + r.h);
        let grid = pal.divider.with_alpha(102);
        for &f in &GRID_HZ {
            ctx.fill(Rect::new(Self::x_for(r, f).floor(), top, 1.0, r.h), grid);
        }
        let floor = floor_db(&self.params);
        let mut db = 0.0f32;
        while db > floor {
            ctx.fill(Rect::new(r.x, self.y_for(r, db).floor(), r.w, 1.0), grid);
            db -= 12.0;
        }
        let n = num_bands(&self.params);
        let holding = peak_hold(&self.params);
        ctx.push_clip(r, 0.0);
        for b in 0..n {
            let (lo, hi) = band_edges(n, b);
            let (x0, x1) = (Self::x_for(r, lo), Self::x_for(r, hi));
            let centre = (lo * hi).sqrt();
            let y = self.y_for(r, self.shown[b] + self.tilt_at(centre));
            let colour = if self.hovered == Some(b) {
                ACCENT_LIGHT
            } else {
                pal.accent
            };
            ctx.fill(
                Rect::new(x0, y, (x1 - x0 - 1.0).max(1.0), bottom - y),
                colour.with_alpha(217),
            );
            if holding && self.peaks[b] > FLOOR_DB + 0.5 {
                let py = self.y_for(r, self.peaks[b] + self.tilt_at(centre));
                ctx.fill(Rect::new(x0, py, (x1 - x0 - 1.0).max(1.0), 1.6), pal.marker);
            }
        }
        ctx.pop_clip();
        ctx.stroke(
            r,
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        for (k, &f) in GRID_HZ.iter().enumerate() {
            if let Some(t) = self.scale_hz.get(k) {
                let x = Self::x_for(r, f);
                ctx.text(t, Point::new((x - t.width() / 2.0).round(), bottom + 2.0));
            }
        }
        for (k, t) in self.scale_db.iter().enumerate() {
            let y = self.y_for(r, -12.0 * k as f32);
            ctx.text(
                t,
                Point::new(r.x + r.w + 3.0, (y - t.height() / 2.0).round()),
            );
        }
        if let Some(t) = self.texts.first() {
            ctx.text(t, Point::new(r.x + 6.0, r.y + 4.0));
        }
        if let Some(t) = self.texts.get(1) {
            ctx.text(t, Point::new(r.x + r.w - 6.0 - t.width(), r.y + 4.0));
        }
    }
}
