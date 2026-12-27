//! The Tone Generator's editor (C++ `ToneView`): a ruler you hunt along. The read-out names the
//! frequency coming out (in hertz, as a note, and as a harmonic of an open guitar string when it is
//! near one), the ruler under it is a log axis from 20 Hz to 20 kHz with the sweep's band, the
//! marker and the six open strings along its bottom. Clicking or dragging on the ruler goes there,
//! clicking a string's mark snaps to it, and touching the ruler while sweeping catches the sweep
//! first. CATCH stops a sweep and keeps the frequency it had reached; it is a button of its own so
//! the SWEEP switch, which presets and automation move too, never rewrites the frequency.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{
    Button, Colour, EventCtx, LayoutCtx, PaintCtx, Point, PointerButton, PointerEvent, PointerKind,
    Rect, Size, TextLayout, Ui, Widget, WidgetCtx, WidgetState,
};

use super::{
    FREQ, GUITAR_STRINGS, HZ_SLOT, LEVEL, MAX_HZ, MIN_HZ, RATE, SPAN, SWEEP, WAVE, WAVE_LABELS,
    Wave, harmonic_hint, peak_headroom_db, sweep_bounds, sweeping, will_clip,
};
use crate::compressor::editor::db_label;
use crate::crossover::editor::{ACCENT_LIGHT, handle};
use crate::editor_kit::{KitApp, KitEditor, KnobItem, Layout, Picture, PictureEdit, TopItem};
use crate::pitch_tracker::note_name;

const READOUT_H: f32 = 52.0;
const GAP: f32 = 8.0;
/// The open strings' labels along the bottom of the ruler.
const STRING_STRIP_H: f32 = 18.0;
const GRAB_PIXELS: f32 = 6.0;
/// The plot's inset from its frame (C++ `plot::kEdgeInset`).
const EDGE_INSET: f32 = 7.0;
/// The CATCH button's action id.
pub const CATCH: u32 = 1;

/// A 1-2-5 sequence per decade.
const GRID_HZ: [f32; 13] = [
    20.0, 30.0, 50.0, 100.0, 200.0, 300.0, 500.0, 1000.0, 2000.0, 3000.0, 5000.0, 10000.0, 20000.0,
];

/// A frequency as the read-out and the knob write it.
pub fn hz_label(hz: f32, decimals: usize) -> String {
    if hz >= 1000.0 {
        format!("{:.2} kHz", hz / 1000.0)
    } else {
        format!("{hz:.decimals$} Hz")
    }
}

fn short_hz_label(hz: f32) -> String {
    if hz >= 1000.0 {
        format!("{}k", (hz / 1000.0).round())
    } else {
        format!("{}", hz.round())
    }
}

fn freq_label(v: f64) -> String {
    hz_label(v as f32, 1)
}

fn span_label(v: f64) -> String {
    format!("{v:.2} oct")
}

fn rate_label(v: f64) -> String {
    format!("{v:.1} s")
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
    size: (620, 326),
    top: &[],
    controls: &[
        TopItem::Combo {
            index: WAVE,
            labels: &WAVE_LABELS,
            width: 110.0,
            tooltip: "Sine to find a resonance, square to excite many harmonics at once, white \
                      or pink noise to excite everything",
        },
        TopItem::Gap(GAP),
        TopItem::Switch {
            index: super::ON,
            label: "ON",
            width: 70.0,
            tooltip: "The output on and off, ramped so it never clicks",
        },
        TopItem::Gap(GAP),
        TopItem::Switch {
            index: SWEEP,
            label: "SWEEP",
            width: 80.0,
            tooltip: "Sweep up and down the span around the frequency",
        },
        TopItem::Gap(GAP),
        TopItem::Action {
            id: CATCH,
            label: "CATCH",
            width: 80.0,
            tooltip: "Stop the sweep and keep the frequency it had reached",
        },
    ],
    controls_right: false,
    knobs: &[
        knob(FREQ, "FREQ", freq_label),
        knob(LEVEL, "LEVEL", db_label),
        knob(SPAN, "SPAN", span_label),
        knob(RATE, "RATE", rate_label),
    ],
    upper_knobs: &[],
    knob_inset: 3.0,
    margin: 10.0,
    meters: 1,
};

pub static EDITOR: KitEditor<ToneView> = KitEditor {
    layout: &LAYOUT,
    hook: Some(after_update),
};

/// Writes `index` as one gesture.
fn write(context: &EditorContext, index: usize, value: f64) {
    context.begin(index);
    context.set(index, value);
    context.end(index);
}

/// Stops the sweep and keeps where it had reached: the live frequency read first, since the
/// device reports the parameter's own again once the sweep is off.
pub fn catch_sweep(context: &EditorContext) {
    let caught = context.meter(HZ_SLOT).clamp(MIN_HZ, MAX_HZ);
    write(context, FREQ, f64::from(caught));
    write(context, SWEEP, 0.0);
}

/// CATCH pressed, and what is enabled: the frequency, span and rate knobs, SWEEP and CATCH only for
/// a waveform with a frequency, CATCH only while sweeping.
fn after_update(app: &mut KitApp<ToneView>, ui: &mut Ui) {
    for id in app.take_pressed() {
        if id == CATCH {
            catch_sweep(&app.context);
        }
    }
    let p = crate::gate::values_of(&app.context);
    let periodic = Wave::of(&p).periodic();
    for index in [FREQ, SPAN, RATE] {
        if let Some(id) = app.knob_of(index) {
            ui.with_widget::<zonus_ui::Knob, _>(id, |k, ctx| k.set_enabled(ctx, periodic));
        }
    }
    if let Some(s) = app.switches.iter().find(|s| s.index == SWEEP) {
        ui.with_widget::<Button, _>(s.id, |b, ctx| b.set_enabled(ctx, periodic));
    }
    if let Some(id) = app.action_of(CATCH) {
        ui.with_widget::<Button, _>(id, |b, ctx| b.set_enabled(ctx, sweeping(&p)));
    }
}

/// A log frequency axis from `MIN_HZ` to `MAX_HZ` over `x0..x1`.
#[derive(Clone, Copy, Debug)]
pub struct Axis {
    pub x0: f32,
    pub x1: f32,
}

impl Axis {
    pub fn to_pixel(self, hz: f32) -> f32 {
        let t = (hz.clamp(MIN_HZ, MAX_HZ) / MIN_HZ).ln() / (MAX_HZ / MIN_HZ).ln();
        self.x0 + t * (self.x1 - self.x0)
    }

    pub fn to_value(self, x: f32) -> f32 {
        let t = ((x - self.x0) / (self.x1 - self.x0).max(1.0)).clamp(0.0, 1.0);
        MIN_HZ * (MAX_HZ / MIN_HZ).powf(t)
    }
}

/// The read-out and the ruler.
pub struct ToneView {
    params: Vec<f64>,
    hz: f32,
    dragging: bool,
    hovered: Option<usize>,
    texts: Texts,
}

#[derive(Default)]
struct Texts {
    big: Option<TextLayout>,
    note: Option<TextLayout>,
    hint: Option<TextLayout>,
    grid: Vec<TextLayout>,
    strings: Vec<TextLayout>,
    noise: Option<TextLayout>,
    banner: Option<TextLayout>,
}

impl ToneView {
    /// The read-out's area and the ruler's, in the picture.
    pub fn areas(size: Size) -> (Rect, Rect) {
        let readout = Rect::new(0.0, 0.0, size.w, READOUT_H);
        let top = READOUT_H + GAP;
        let ruler = Rect::new(
            0.0,
            top,
            size.w,
            (size.h - top - 2.0).max(STRING_STRIP_H + 20.0),
        );
        (readout, ruler)
    }

    pub fn axis(size: Size) -> Axis {
        let (_, ruler) = Self::areas(size);
        Axis {
            x0: ruler.x + EDGE_INSET,
            x1: ruler.x + ruler.w - EDGE_INSET,
        }
    }

    /// The string mark under `p` (the strip along the ruler's bottom), if any.
    pub fn string_at(size: Size, p: Point) -> Option<usize> {
        let (_, ruler) = Self::areas(size);
        let strip_y = ruler.y + ruler.h - STRING_STRIP_H;
        if p.y < strip_y || p.y > ruler.y + ruler.h || p.x < ruler.x || p.x > ruler.x + ruler.w {
            return None;
        }
        let axis = Self::axis(size);
        GUITAR_STRINGS
            .iter()
            .position(|s| (axis.to_pixel(s.hz) - p.x).abs() <= GRAB_PIXELS * 2.0)
    }

    /// The frequency the picture shows: the device's, or the parameter's before its first block.
    pub fn shown_hz(&self) -> f32 {
        if self.hz > 0.0 {
            self.hz
        } else {
            self.params[FREQ] as f32
        }
    }

    pub fn dragging(&self) -> bool {
        self.dragging
    }

    /// The read-out's three lines: the frequency, the note with its cents, the hint.
    pub fn readout_lines(&self) -> (String, String, String) {
        if !Wave::of(&self.params).periodic() {
            let name = if Wave::of(&self.params) == Wave::Pink {
                "PINK NOISE"
            } else {
                "WHITE NOISE"
            };
            return (
                name.into(),
                String::new(),
                "broadband \u{2014} excites everything at once; use the sine to find out which one"
                    .into(),
            );
        }
        let hz = self.shown_hz();
        let (note, cents) = note_name(hz, 440.0);
        let note = if cents == 0 {
            note
        } else {
            format!("{note}{}{cents} ct", if cents > 0 { " +" } else { " " })
        };
        let hint = harmonic_hint(hz).map_or_else(
            || "not near an open-string harmonic".to_string(),
            |h| format!("\u{2248} {h}"),
        );
        (hz_label(hz, if hz < 1000.0 { 1 } else { 2 }), note, hint)
    }

    fn edit(&self, ctx: &mut EventCtx, index: usize, value: f64) {
        ctx.submit(PictureEdit::Begin(index));
        ctx.submit(PictureEdit::Set(index, value));
        ctx.submit(PictureEdit::End(index));
    }
}

impl Picture for ToneView {
    fn new(device: &EditorContext) -> Self {
        Self {
            params: crate::gate::values_of(device),
            hz: 0.0,
            dragging: false,
            hovered: None,
            texts: Texts::default(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let params = crate::gate::values_of(device);
        let hz = device.meter(HZ_SLOT);
        // A tenth of a hertz is below what the read-out shows, so a parked tone stays idle.
        let moved = (hz - self.hz).abs() > 0.1;
        if params != self.params || moved {
            self.params = params;
            if moved {
                self.hz = hz;
            }
            ctx.request_layout();
            ctx.request_paint();
        }
    }
}

impl Widget for ToneView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        let periodic = Wave::of(&self.params).periodic();
        let (_, ruler) = Self::areas(size);
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                if !periodic || !ruler.contains(p) {
                    return;
                }
                // Touching the ruler while sweeping means "here": it catches first.
                if sweeping(&self.params) {
                    let caught = self.shown_hz().clamp(MIN_HZ, MAX_HZ);
                    self.edit(ctx, FREQ, f64::from(caught));
                    self.edit(ctx, SWEEP, 0.0);
                }
                ctx.set_handled();
                if let Some(s) = Self::string_at(size, p) {
                    self.edit(ctx, FREQ, f64::from(GUITAR_STRINGS[s].hz));
                    return;
                }
                self.dragging = true;
                ctx.capture_pointer();
                ctx.submit(PictureEdit::Begin(FREQ));
                let hz = Self::axis(size).to_value(p.x);
                ctx.submit(PictureEdit::Set(FREQ, f64::from(hz)));
                ctx.request_paint();
            }
            PointerKind::Move => {
                if self.dragging {
                    let hz = Self::axis(size).to_value(p.x);
                    ctx.submit(PictureEdit::Set(FREQ, f64::from(hz)));
                    ctx.set_handled();
                } else {
                    let s = Self::string_at(size, p);
                    if s != self.hovered {
                        self.hovered = s;
                        ctx.request_paint();
                    }
                }
            }
            PointerKind::Up(PointerButton::Primary) => {
                if self.dragging {
                    self.dragging = false;
                    ctx.release_pointer();
                    ctx.submit(PictureEdit::End(FREQ));
                    ctx.set_handled();
                    ctx.request_paint();
                }
            }
            _ => {}
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        let (big, note, hint) = self.readout_lines();
        let periodic = Wave::of(&self.params).periodic();
        let near = harmonic_hint(self.shown_hz()).is_some();
        let t = &mut self.texts;
        if periodic {
            t.big = Some(bold_text_in(ctx, &big, 26.0, pal.text));
            t.note = Some(bold_text_in(ctx, &note, 15.0, pal.text));
            t.hint = Some(if near {
                bold_text_in(ctx, &hint, 13.0, pal.marker)
            } else {
                text_in(ctx, &hint, 13.0, pal.text_dim)
            });
            t.noise = None;
        } else {
            t.big = Some(bold_text_in(ctx, &big, 22.0, pal.text));
            t.note = None;
            t.hint = Some(text_in(ctx, &hint, 11.0, pal.text_dim));
            t.noise = Some(text_in(
                ctx,
                "noise has no frequency",
                12.0,
                pal.text_dim.with_alpha(153),
            ));
        }
        t.grid = GRID_HZ
            .iter()
            .map(|&hz| text_in(ctx, &short_hz_label(hz), 9.5, pal.text_dim.with_alpha(178)))
            .collect();
        t.strings = GUITAR_STRINGS
            .iter()
            .map(|s| bold_text_in(ctx, s.name, 10.0, pal.marker))
            .collect();
        t.banner = will_clip(&self.params).then(|| {
            let text = format!(
                "CLIPPING \u{2014} this waveform peaks above full scale over {}",
                db_label(f64::from(peak_headroom_db(Wave::of(&self.params))))
            );
            bold_text_in(ctx, &text, 9.5, pal.panel)
        });
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let (readout, ruler) = Self::areas(size);
        let periodic = Wave::of(&self.params).periodic();

        // The read-out.
        ctx.fill(readout, pal.well);
        let bx = Rect::new(
            readout.x + 10.0,
            readout.y + 4.0,
            readout.w - 20.0,
            readout.h - 8.0,
        );
        let t = &self.texts;
        if let Some(big) = &t.big {
            ctx.text(
                big,
                Point::new(bx.x, (bx.y + (bx.h - big.height()) / 2.0).round()),
            );
        }
        if periodic {
            if let Some(note) = &t.note {
                let half = bx.h / 2.0;
                let y = bx.y + (half - note.height()) / 2.0;
                ctx.text(note, Point::new(bx.x + bx.w - note.width(), y.round()));
            }
            if let Some(hint) = &t.hint {
                let half = bx.h / 2.0;
                let y = bx.y + half + (half - hint.height()) / 2.0;
                ctx.text(hint, Point::new(bx.x + bx.w - hint.width(), y.round()));
            }
        } else if let Some(hint) = &t.hint {
            ctx.text(
                hint,
                Point::new(bx.x + bx.w - hint.width(), bx.y + bx.h - hint.height()),
            );
        }

        // The ruler.
        ctx.fill(ruler, pal.well);
        let strip_y = ruler.y + ruler.h - STRING_STRIP_H;
        let axis = Self::axis(size);
        let (top, bottom) = (ruler.y + 4.0, strip_y - 4.0);
        for (k, &hz) in GRID_HZ.iter().enumerate() {
            let x = axis.to_pixel(hz).round();
            ctx.fill(Rect::new(x, top, 1.0, bottom - top), pal.divider);
            if let Some(label) = t.grid.get(k) {
                // Centred on its line, kept inside the ruler at the two ends.
                let lx = (x - label.width() / 2.0)
                    .clamp(ruler.x + 2.0, ruler.x + ruler.w - 2.0 - label.width());
                ctx.text(label, Point::new(lx.round(), top));
            }
        }
        if periodic {
            if self.params[SWEEP] > 0.5 {
                let (low, high) = sweep_bounds(self.params[FREQ] as f32, self.params[SPAN] as f32);
                let (x0, x1) = (axis.to_pixel(low), axis.to_pixel(high));
                ctx.fill(
                    Rect::new(x0, top, (x1 - x0).max(1.0), bottom - top),
                    pal.accent.with_alpha(36),
                );
            }
            let x = axis.to_pixel(self.shown_hz());
            ctx.fill(Rect::new(x - 1.0, top, 2.0, bottom - top), ACCENT_LIGHT);
            handle(
                ctx,
                Point::new(x, (top + bottom) * 0.5),
                self.dragging,
                ACCENT_LIGHT,
                5.0,
            );
        } else if let Some(noise) = &t.noise {
            ctx.text(
                noise,
                Point::new(
                    (ruler.x + (ruler.w - noise.width()) / 2.0).round(),
                    (ruler.y + (ruler.h - noise.height()) / 2.0).round(),
                ),
            );
        }
        for (k, s) in GUITAR_STRINGS.iter().enumerate() {
            let x = axis.to_pixel(s.hz).round();
            let lit = periodic && self.hovered == Some(k);
            let c = pal.marker.with_alpha(if lit { 255 } else { 166 });
            ctx.fill(Rect::new(x, bottom, 1.0, strip_y + 4.0 - bottom), c);
            if let Some(label) = t.strings.get(k) {
                ctx.text(
                    label,
                    Point::new((x - label.width() / 2.0).round(), strip_y + 3.0),
                );
            }
        }
        // The warning that the generator itself is about to distort, over everything.
        if let Some(banner) = &t.banner {
            let area = Rect::new(ruler.x + 1.0, ruler.y + 1.0, ruler.w - 2.0, 16.0);
            ctx.fill(area, mute_colour(ctx).with_alpha(217));
            ctx.text(
                banner,
                Point::new(
                    (area.x + (area.w - banner.width()) / 2.0).round(),
                    (area.y + (area.h - banner.height()) / 2.0).round(),
                ),
            );
        }
    }
}

/// The C++ `theme::mute`: the app's mute colour, or a red when the host's theme lacks it.
fn mute_colour(ctx: &PaintCtx) -> Colour {
    let c = ctx.theme().colour("zonus.pip.mute", WidgetState::default());
    if c == zonus_ui::Theme::MISSING {
        Colour::rgb(0xD04040)
    } else {
        c
    }
}
