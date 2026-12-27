//! The gain-reduction meter of the dynamics devices (C++ `ui::GainReductionMeter`): a bar that
//! hangs from 0 dB at the top and grows as the device clamps down, with a marker for the deepest
//! recent reduction, a scale every 6 dB and a "GR" caption. The compressor, the gate (and the
//! ducker and the expander on its engine) and the limiter draw this one.
//!
//! The ballistics are the mixer meters' (`MixerStripMath.h`): the bar jumps to a deeper reduction
//! and falls to 82 % a tick; the hold marker stays a second, then falls to 98.5 % a tick, never
//! under the bar. A tick is 1/24 s.

use std::time::Instant;

use zonus_device_sdk::EditorContext;
use zonus_ui::{Border, LayoutCtx, PaintCtx, Point, Rect, TextLayout};

use crate::parts::{Palette, bold_text_in, text_in};

/// Ticks a second (C++ `kRefreshHz`).
pub const REFRESH_HZ: f32 = 24.0;
/// How many ticks the deepest reduction is held (C++ `kHoldTicks`: a second).
pub const HOLD_TICKS: i32 = REFRESH_HZ as i32;
/// The bar's fall each tick (C++ `stripmath::kBarDecay`).
pub const BAR_DECAY: f32 = 0.82;
/// The hold marker's fall each tick once released (C++ `stripmath::kHoldDecay`).
pub const HOLD_DECAY: f32 = 0.985;
/// The room for the dB labels at the right (C++ `kScaleW`).
const SCALE_W: f32 = 22.0;
/// The caption's row at the bottom.
const FOOTER: f32 = 13.0;
/// A label every this many dB.
const SCALE_STEP_DB: f32 = 6.0;
/// Under this (dB) the bar or the hold marker is not drawn and the meter counts as still.
const QUIET_DB: f32 = 0.01;

/// The dB of the scale's ticks, a reduction magnitude from 0 down to `range`.
pub fn scale_ticks(range: f32) -> Vec<f32> {
    let mut ticks = Vec::new();
    let mut db = 0.0;
    while db <= range + 0.01 {
        ticks.push(db);
        db += SCALE_STEP_DB;
    }
    ticks
}

/// The bar's rectangle in the meter's `area`: the caption and the scale taken off first, 2 px in
/// at each side.
pub fn bar_area(area: Rect) -> Rect {
    Rect::new(
        area.x + 2.0,
        area.y,
        area.w - SCALE_W - 4.0,
        area.h - FOOTER,
    )
}

/// The meter: its state and its laid-out text.
pub struct GainReductionMeter {
    range: f32,
    bar: f32,
    hold: f32,
    hold_ticks: i32,
    ticked: Option<Instant>,
    labels: Vec<TextLayout>,
    caption: Option<TextLayout>,
}

impl GainReductionMeter {
    /// A meter whose scale ends `range` dB down (at least 1; the compressor and the limiter 24, the
    /// gate 60).
    pub fn new(range: f32) -> Self {
        Self {
            range: range.max(1.0),
            bar: 0.0,
            hold: 0.0,
            hold_ticks: 0,
            ticked: None,
            labels: Vec::new(),
            caption: None,
        }
    }

    pub fn range(&self) -> f32 {
        self.range
    }

    /// The bar, dB of reduction (>= 0).
    pub fn bar(&self) -> f32 {
        self.bar
    }

    /// The hold marker, dB of reduction.
    pub fn hold(&self) -> f32 {
        self.hold
    }

    /// One tick on the reduction the device reports, `gain_db` (<= 0; a boost counts as none).
    pub fn tick(&mut self, gain_db: f32) {
        let gr = (-gain_db).clamp(0.0, self.range);
        self.bar = gr.max(self.bar * BAR_DECAY);
        if gr >= self.hold {
            self.hold = gr;
            self.hold_ticks = HOLD_TICKS;
        } else {
            self.hold_ticks -= 1;
            if self.hold_ticks <= 0 {
                self.hold = self.bar.max(self.hold * HOLD_DECAY);
            }
        }
    }

    /// A tick on the device's reduction when one is due (24 a second); whether anything moved.
    pub fn refresh(&mut self, device: &EditorContext) -> bool {
        let now = Instant::now();
        if self
            .ticked
            .is_some_and(|t| now.duration_since(t).as_secs_f32() < 1.0 / REFRESH_HZ)
        {
            return false;
        }
        self.ticked = Some(now);
        let before = (self.bar, self.hold);
        self.tick(device.gain_reduction_db());
        before != (self.bar, self.hold)
    }

    /// Whether the bar or the hold marker is still showing, so the editor keeps ticking.
    pub fn busy(&self) -> bool {
        self.bar > QUIET_DB || self.hold > QUIET_DB
    }

    pub fn layout(&mut self, ctx: &mut LayoutCtx) {
        let pal = Palette::of(ctx.theme());
        self.labels = scale_ticks(self.range)
            .into_iter()
            .map(|db| {
                let text = if db == 0.0 {
                    "0".to_owned()
                } else {
                    format!("-{}", db as i32)
                };
                text_in(ctx, &text, 10.0, pal.text_dim)
            })
            .collect();
        self.caption = Some(bold_text_in(ctx, "GR", 10.5, pal.text_dim));
    }

    pub fn paint(&self, ctx: &mut PaintCtx, area: Rect, pal: &Palette) {
        let bar = bar_area(area);
        ctx.fill(bar, pal.well);
        ctx.stroke(
            bar,
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        let y_for = |db: f32| bar.y + db / self.range * bar.h;
        for (db, t) in scale_ticks(self.range).into_iter().zip(&self.labels) {
            let y = y_for(db);
            ctx.fill(Rect::new(bar.x, y.round(), bar.w, 1.0), pal.divider);
            ctx.text(
                t,
                Point::new(bar.x + bar.w + 4.0, (y - t.height() / 2.0).round()),
            );
        }
        if self.bar > QUIET_DB {
            ctx.fill(
                Rect::new(bar.x + 1.0, bar.y, bar.w - 2.0, y_for(self.bar) - bar.y),
                pal.warning,
            );
        }
        if self.hold > QUIET_DB {
            let y = y_for(self.hold).clamp(bar.y, bar.y + bar.h - 1.0);
            ctx.fill(
                Rect::new(bar.x + 1.0, y - 0.75, bar.w - 2.0, 1.5),
                pal.text_bright,
            );
        }
        if let Some(gr) = &self.caption {
            ctx.text(
                gr,
                Point::new(
                    (area.x + (area.w - gr.width()) / 2.0).round(),
                    area.y + area.h - FOOTER,
                ),
            );
        }
    }
}
