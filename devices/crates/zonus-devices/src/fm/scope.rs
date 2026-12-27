//! The live output in FM Six's editor: what the device is playing now, as a scope held still on a
//! rising zero crossing (a steady tone stands rather than runs), with its peak level.
//!
//! The samples come from the plugin layer's copy of the output (`EditorContext::output`); what to
//! show is worked out here, in plain functions, and the widget only draws it.

use zonus_ui::{Border, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Widget, WidgetCtx};

use super::widgets::{Palette, text_in};

/// How much of the output the scope shows: about 21 ms at 48 kHz, two periods of a low E.
pub const SHOWN_FRAMES: usize = 1024;

/// Below this the output counts as silence (-100 dBFS).
const SILENT: f32 = 1.0e-5;

/// The `width` frames to show from `recent` (oldest first): from the latest rising zero crossing that
/// still has `width` frames after it, so a steady tone is drawn in the same place each frame; the
/// newest `width` when there is none (noise, silence, a tone too low to cross in time).
pub fn triggered(recent: &[f32], width: usize) -> &[f32] {
    if recent.len() <= width {
        return recent;
    }
    let last_start = recent.len() - width;
    (1..=last_start)
        .rev()
        .find(|&i| recent[i - 1] < 0.0 && recent[i] >= 0.0)
        .map_or(&recent[last_start..], |i| &recent[i..i + width])
}

/// The peak of `samples` in dBFS; None for silence.
pub fn peak_db(samples: &[f32]) -> Option<f64> {
    let peak = samples.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    (peak >= SILENT).then(|| 20.0 * f64::from(peak).log10())
}

/// What the title says: the peak, or that nothing plays.
pub fn caption(peak: Option<f64>) -> String {
    match peak {
        Some(db) => format!("OUTPUT   peak {db:+.1} dBFS"),
        None => "OUTPUT   silent".into(),
    }
}

/// The scope: a trace of the output across its width, centred on zero, and a title.
pub struct ScopeView {
    wave: Vec<f32>,
    title: String,
    title_layout: Option<TextLayout>,
}

impl Default for ScopeView {
    fn default() -> Self {
        Self {
            wave: Vec::new(),
            title: caption(None),
            title_layout: None,
        }
    }
}

impl ScopeView {
    /// New samples to draw and their peak.
    pub fn set(&mut self, ctx: &mut WidgetCtx, wave: &[f32], peak: Option<f64>) {
        let title = caption(peak);
        if title != self.title {
            self.title = title;
            ctx.request_layout();
            ctx.request_paint();
        }
        if wave != self.wave.as_slice() {
            self.wave.clear();
            self.wave.extend_from_slice(wave);
            ctx.request_paint();
        }
    }

    /// What it shows, for a test.
    pub fn wave(&self) -> &[f32] {
        &self.wave
    }

    pub fn title(&self) -> &str {
        &self.title
    }
}

impl Widget for ScopeView {
    /// Laid-out text carries its colour: a new theme lays it out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.title_layout = Some(text_in(ctx, &self.title, 11.0, pal.text_dim));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        ctx.fill(ctx.bounds(), pal.panel);
        let plot = Rect::new(6.0, 18.0, size.w - 12.0, size.h - 24.0);
        let mid = plot.y + plot.h / 2.0;
        ctx.fill(Rect::new(plot.x, mid, plot.w, 1.0), pal.divider);
        if self.wave.len() > 1 && plot.w > 1.0 {
            // One point a pixel column: the sample nearest to it.
            let columns = plot.w.max(2.0) as usize;
            let last = (self.wave.len() - 1) as f32;
            let pts: Vec<Point> = (0..columns)
                .map(|c| {
                    let t = c as f32 / (columns - 1) as f32;
                    let s = self.wave[(t * last).round() as usize].clamp(-1.0, 1.0);
                    Point::new(plot.x + plot.w * t, mid - s * plot.h / 2.0)
                })
                .collect();
            ctx.polyline(&pts, 1.5, pal.accent);
        }
        if let Some(t) = &self.title_layout {
            ctx.text(t, Point::new(6.0, 1.0));
        }
        ctx.stroke(
            ctx.bounds(),
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_steady_tone_is_held_on_its_rising_zero_crossing() {
        // 100 frames a period; the newest 600 of a running sine, starting mid-period.
        let tone: Vec<f32> = (0..600)
            .map(|i| ((i as f32 + 37.5) / 100.0 * std::f32::consts::TAU).sin())
            .collect();
        let shown = triggered(&tone, 200);
        assert_eq!(shown.len(), 200);
        assert!(
            shown[0] >= 0.0 && shown[0] < 0.07 && shown[1] > shown[0],
            "begins rising through zero: {:?}",
            &shown[..3]
        );
        // The latest crossing with room for 200 after it: between frames 362 and 363 (400 - 37.5).
        let at = shown.as_ptr() as usize - tone.as_ptr() as usize;
        assert_eq!(
            at / size_of::<f32>(),
            363,
            "the latest that fits 200 frames"
        );
    }

    #[test]
    fn without_a_crossing_the_newest_frames_are_shown_and_silence_says_so() {
        let dc = vec![0.5f32; 300];
        let shown = triggered(&dc, 100);
        assert_eq!(shown.as_ptr(), dc[200..].as_ptr());
        assert_eq!(triggered(&dc[..50], 100).len(), 50, "fewer than asked: all");
        assert_eq!(peak_db(&[0.0; 10]), None);
        assert_eq!(caption(None), "OUTPUT   silent");
        let half = peak_db(&[0.1, -0.5, 0.2]).unwrap();
        assert!((half - -6.0206).abs() < 1e-3, "{half}");
        assert_eq!(caption(Some(half)), "OUTPUT   peak -6.0 dBFS");
    }
}
