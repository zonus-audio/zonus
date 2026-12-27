//! The output's spectrum beside its scope: for FM, which partials a sound has says more than the
//! shape of its wave. A radix-2 FFT (the textbook Cooley-Tukey) of the last frames the device put out,
//! under a Hann window, gathered into bands spaced evenly in octaves from 30 Hz to 20 kHz.

use zonus_ui::{LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Widget, WidgetCtx};

use super::widgets::{Palette, text_in};

pub const BANDS: usize = 64;
const FLOOR_DB: f32 = -90.0;
const LOW_HZ: f64 = 30.0;
const HIGH_HZ: f64 = 20_000.0;

/// An in-place FFT of `re` and `im`, whose length is a power of two.
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = -std::f64::consts::TAU / len as f64;
        let (wr, wi) = (angle.cos(), angle.sin());
        for start in (0..n).step_by(len) {
            let (mut cr, mut ci) = (1.0f64, 0.0f64);
            for k in 0..len / 2 {
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * cr - im[b] * ci, re[b] * ci + im[b] * cr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
                let nr = cr * wr - ci * wi;
                ci = cr * wi + ci * wr;
                cr = nr;
            }
        }
        len <<= 1;
    }
}

/// Each band's level in decibels below full scale (a full-scale sine is 0), floored at -90, from the
/// last power-of-two frames of `x` at `rate`.
pub fn bands(x: &[f32], rate: f64) -> Vec<f32> {
    let n = x.len().next_power_of_two() / if x.len().is_power_of_two() { 1 } else { 2 };
    if n < 64 || rate <= 0.0 {
        return vec![FLOOR_DB; BANDS];
    }
    let x = &x[x.len() - n..];
    let mut re: Vec<f64> = x
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
            f64::from(*v) * w
        })
        .collect();
    let mut im = vec![0.0; n];
    fft(&mut re, &mut im);
    // A Hann-windowed full-scale sine's peak bin is n/4.
    let scale = 4.0 / n as f64;
    let octaves = (HIGH_HZ / LOW_HZ).log2();
    (0..BANDS)
        .map(|b| {
            let lo = LOW_HZ * 2.0f64.powf(octaves * b as f64 / BANDS as f64);
            let hi = LOW_HZ * 2.0f64.powf(octaves * (b + 1) as f64 / BANDS as f64);
            let (k0, k1) = (
                (lo / rate * n as f64).floor() as usize,
                ((hi / rate * n as f64).ceil() as usize).max((lo / rate * n as f64) as usize + 1),
            );
            let peak = (k0..k1.min(n / 2))
                .map(|k| (re[k] * re[k] + im[k] * im[k]).sqrt() * scale)
                .fold(0.0f64, f64::max);
            if peak > 0.0 {
                ((20.0 * peak.log10()) as f32).max(FLOOR_DB)
            } else {
                FLOOR_DB
            }
        })
        .collect()
}

pub struct SpectrumView {
    levels: Vec<f32>,
    title: Option<TextLayout>,
}

impl Default for SpectrumView {
    fn default() -> Self {
        Self {
            levels: vec![FLOOR_DB; BANDS],
            title: None,
        }
    }
}

impl SpectrumView {
    pub fn set(&mut self, ctx: &mut WidgetCtx, levels: Vec<f32>) {
        if levels != self.levels {
            self.levels = levels;
            ctx.request_paint();
        }
    }

    pub fn levels(&self) -> &[f32] {
        &self.levels
    }
}

impl Widget for SpectrumView {
    /// Laid-out text carries its colour: a new theme lays it out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.title = Some(text_in(ctx, "SPECTRUM  30 Hz - 20 kHz", 11.0, pal.text_dim));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        ctx.fill(ctx.bounds(), pal.panel);
        let plot = Rect::new(8.0, 18.0, size.w - 16.0, size.h - 24.0);
        let w = plot.w / BANDS as f32;
        for (b, db) in self.levels.iter().enumerate() {
            let h = plot.h * ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0);
            if h > 0.5 {
                ctx.fill(
                    Rect::new(
                        plot.x + b as f32 * w,
                        plot.y + plot.h - h,
                        (w - 1.0).max(1.0),
                        h,
                    ),
                    pal.marker.with_alpha(200),
                );
            }
        }
        ctx.fill(Rect::new(plot.x, plot.y + plot.h, plot.w, 1.0), pal.divider);
        if let Some(t) = &self.title {
            ctx.text(t, Point::new(8.0, 2.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_scale_sine_reads_zero_in_its_band_and_the_rest_low() {
        let rate = 48_000.0;
        let x: Vec<f32> = (0..4096)
            .map(|i| (std::f64::consts::TAU * 1000.0 * i as f64 / rate).sin() as f32)
            .collect();
        let b = bands(&x, rate);
        let top = b.iter().cloned().fold(f32::MIN, f32::max);
        let at = b.iter().position(|v| *v == top).unwrap();
        let centre =
            LOW_HZ * 2.0f64.powf((HIGH_HZ / LOW_HZ).log2() * (at as f64 + 0.5) / BANDS as f64);
        println!("peak {top:.2} dB in band {at} (about {centre:.0} Hz)");
        assert!(top.abs() < 1.5);
        assert!((centre / 1000.0).log2().abs() < 0.2);
        assert!(b[0] < -60.0 && b[BANDS - 1] < -60.0);
    }
}
