//! The mixer meter as numbers (the C++ `meterlook` and the skins' `drawMeter`): the column split
//! into the dB scale, the bars, the gain-reduction lane and the peak read-out; the scale's ticks;
//! each bar's fill or LED ladder, its hold, the peak's line over an RMS fill and the clip cap.
//! The painter only picks colours: a height's zone is `meter_style::zone`.

use crate::geometry::Rect;
use crate::meter_bars;
use crate::meter_style::{self as ms, MeterConfig, MeterStyle};
use crate::metering_state::ChannelLevels;
use crate::mixer_skin::{SkinLook, min_bar_width};
use crate::strip_math::gain_db_label;

/// The peak read-out's row under the bars.
const PEAK_H: i32 = 11;
/// The dB scale's column, between the fader and the bars (fits "-48", a gap and a tick).
const SCALE_W: i32 = 24;
/// The LED ladder: a 3 px block every 4 px.
const LED_STEP: i32 = 4;
const LED_SEG: i32 = 3;
/// The clip cap's height.
pub const CLIP_H: i32 = 3;
/// The hold line's height in the bar style.
pub const HOLD_H: i32 = 2;

/// One tick of the scale.
#[derive(Clone, Debug, PartialEq)]
pub struct ScaleTick {
    pub db: i32,
    pub y: i32,
    /// "+6", "0", "-12".
    pub label: String,
    /// The number's box: 14 tall round the tick, 5 px short of the column's right edge.
    pub label_rect: Rect,
}

/// One LED: where, how high up the bar it is (0..1, for its zone), and whether it is lit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LedSegment {
    pub rect: Rect,
    pub norm: f32,
    pub lit: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BarFill {
    /// The gradient, `filled` px up from the bottom.
    Bar { filled: i32 },
    /// The ladder, bottom first, and the held peak's segment, drawn brighter.
    Led {
        segments: Vec<LedSegment>,
        hold: Option<LedSegment>,
    },
}

/// One bar.
#[derive(Clone, Debug, PartialEq)]
pub struct BarDraw {
    pub rect: Rect,
    pub fill: BarFill,
    /// The bar style's hold line (2 px), its top.
    pub hold_y: Option<i32>,
    /// The peak's 1 px line over an RMS fill.
    pub overlay_y: Option<i32>,
    /// The latched clip: a cap on the bar's top.
    pub clip: bool,
}

/// The gain-reduction lane, filled from the top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GrDraw {
    pub rect: Rect,
    pub filled: i32,
}

/// Everything a mixer meter draws.
#[derive(Clone, Debug, PartialEq)]
pub struct MeterDraw {
    pub scale: Rect,
    pub ticks: Vec<ScaleTick>,
    pub bars: Vec<BarDraw>,
    pub gr: Option<GrDraw>,
    pub peak: Rect,
    pub peak_label: String,
    pub peak_clipped: bool,
}

/// `norm` (0..1) of `h`, to the nearest pixel.
fn px(norm: f32, h: i32) -> i32 {
    (norm * h as f32).round() as i32
}

fn ticks(col: Rect, cfg: MeterConfig) -> Vec<ScaleTick> {
    let (top, bottom) = ms::range(cfg.scale);
    ms::scale_labels(cfg.scale)
        .iter()
        .map(|&db| {
            let norm = ((db as f32 - bottom) / (top - bottom)).clamp(0.0, 1.0);
            let y = col.bottom() - px(norm, col.h);
            ScaleTick {
                db,
                y,
                label: if db > 0 {
                    format!("+{db}")
                } else {
                    db.to_string()
                },
                label_rect: Rect::new(col.x, y - 7, col.w, 14).without_right(5),
            }
        })
        .collect()
}

fn bar(
    rect: Rect,
    level: f32,
    hold: f32,
    clip: bool,
    overlay: Option<f32>,
    cfg: MeterConfig,
) -> BarDraw {
    let h = rect.h;
    let lvl = ms::norm(level, cfg.scale);
    let hld = ms::norm(hold, cfg.scale);
    // A bar squeezed to nothing (a short mixer) has no line to draw, and no range to clamp into.
    let line_at = |y: i32| (rect.h > 0).then(|| y.clamp(rect.y, rect.bottom() - 1));
    let (fill, hold_y) = match cfg.style {
        MeterStyle::Led => {
            let n = (h / LED_STEP).max(1);
            let seg = |i: i32| {
                let norm = (i + 1) as f32 / n as f32;
                let r = Rect::new(
                    rect.x,
                    rect.bottom() - (i + 1) * LED_STEP + (LED_STEP - LED_SEG),
                    rect.w,
                    LED_SEG,
                );
                (r, norm)
            };
            let segments = (0..n)
                .map(|i| {
                    let (r, norm) = seg(i);
                    LedSegment {
                        rect: r,
                        norm,
                        lit: norm <= lvl + 1.0e-4,
                    }
                })
                .collect();
            let hold = (hld > 0.0001).then(|| {
                let i = (((hld * n as f32).ceil() as i32) - 1).clamp(0, n - 1);
                let (r, norm) = seg(i);
                LedSegment {
                    rect: r,
                    norm,
                    lit: true,
                }
            });
            (BarFill::Led { segments, hold }, None)
        }
        MeterStyle::Bar => (
            BarFill::Bar { filled: px(lvl, h) },
            (hld > 0.0001)
                .then(|| line_at(rect.bottom() - px(hld, h)))
                .flatten(),
        ),
    };
    BarDraw {
        rect,
        fill,
        hold_y,
        overlay_y: overlay.and_then(|o| line_at(rect.bottom() - px(ms::norm(o, cfg.scale), h))),
        clip,
    }
}

/// The meter in `area` for `lv`, as `look` draws it.
pub fn meter_draw(area: Rect, lv: &ChannelLevels, cfg: MeterConfig, look: SkinLook) -> MeterDraw {
    let mut a = area;
    let peak = a.cut_bottom(PEAK_H);
    let scale = a.cut_left(SCALE_W);
    // The lane only when something compresses: 4 px on Modern, 5 on the analog bargraph.
    let gr = lv.has_dynamics.then(|| {
        let lane = a.cut_right(match look {
            SkinLook::Modern => 4,
            SkinLook::Analog => 5,
        });
        let rect = lane.without_left(1);
        let reduction = (-lv.gr_db / 20.0).clamp(0.0, 1.0);
        GrDraw {
            rect,
            filled: if reduction > 0.001 {
                px(reduction, rect.h)
            } else {
                0
            },
        }
    });
    let per = meter_bars::channels_per_bar(lv.num_channels, ms::MIXER_MAX_BARS);
    let n = meter_bars::bar_count(lv.num_channels, ms::MIXER_MAX_BARS) as i32;
    let gap = if n <= 2 { 2 } else { 1 };
    let bar_w = min_bar_width(look).max((a.w - gap * (n - 1)) / n);
    let bars = (0..n)
        .map(|b| {
            let m = meter_bars::bar_levels(lv, b as usize, per);
            let (level, over) = ms::bar_levels_for(m.bar, m.rms, cfg.mode);
            let r = a.cut_left(bar_w);
            a.cut_left(gap);
            bar(r, level, m.hold, m.clip, over, cfg)
        })
        .collect();
    let max = lv.max_peak();
    MeterDraw {
        scale,
        ticks: ticks(scale, cfg),
        bars,
        gr,
        peak,
        peak_label: gain_db_label(max),
        peak_clipped: max >= 1.0,
    }
}
