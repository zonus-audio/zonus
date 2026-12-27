//! The chord analyser's editor (C++ `ChordView`): the name large, or UNSURE, or "play a chord"; the
//! confidence as a bar; the twelve pitch classes it found, the chord's own in the accent colour and
//! anything else in orange, the root boxed and the bass underlined; how many notes and how much of
//! the sound they explain; CAPO, SENS and STEADY.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{
    Border, Colour, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Widget, WidgetCtx,
};

use super::detector::{ChordResult, chord_name, chord_tones, pitch_class_name};
use super::{CAPO, LEVEL_SLOT, SENS, SLOTS, STEADY, result_from};
use crate::editor_kit::{KitEditor, KnobItem, Layout, Picture};

const ARM_ORANGE: Colour = Colour::rgb(0xE8A33A);

fn capo_label(v: f64) -> String {
    let frets = v.round() as i32;
    if frets == 0 {
        "off".into()
    } else {
        format!("{frets} fr")
    }
}

fn sens_label(v: f64) -> String {
    format!("{v:.1} dB")
}

fn steady_label(v: f64) -> String {
    format!("{} ms", v.round())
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
    size: (440, 340),
    top: &[],
    controls: &[],
    controls_right: false,
    knobs: &[
        knob(CAPO, "CAPO", capo_label),
        knob(SENS, "SENS", sens_label),
        knob(STEADY, "STEADY", steady_label),
    ],
    upper_knobs: &[],
    knob_inset: 3.0,
    margin: 12.0,
    meters: SLOTS,
};

pub static EDITOR: KitEditor<ChordView> = KitEditor {
    layout: &LAYOUT,
    hook: None,
};

pub struct ChordView {
    capo: i32,
    result: ChordResult,
    shown_chroma: [f32; 12],
    shown_level: f32,
    texts: Vec<TextLayout>,
    cells: Vec<TextLayout>,
}

impl ChordView {
    /// The name shown, CAPO taken off; empty when nothing is known.
    pub fn name(&self) -> String {
        chord_name(&self.result, self.capo)
    }

    /// What stands in for a name: UNSURE while something sounds, else "play a chord".
    pub fn placeholder(&self) -> &'static str {
        if self.shown_level > 0.0005 {
            "UNSURE"
        } else {
            "play a chord"
        }
    }

    pub fn result(&self) -> ChordResult {
        self.result
    }

    fn working(&self) -> String {
        let r = &self.result;
        if r.num_voices > 0 {
            format!(
                "{} {} \u{00B7} {}% accounted for",
                r.num_voices,
                if r.num_voices == 1 { "note" } else { "notes" },
                (r.explained * 100.0).round()
            )
        } else {
            "before distortion, not after".into()
        }
    }
}

impl Picture for ChordView {
    fn new(device: &EditorContext) -> Self {
        Self {
            capo: device.value(CAPO).round() as i32,
            result: result_from(|_| 0.0),
            shown_chroma: [0.0; 12],
            shown_level: 0.0,
            texts: Vec::new(),
            cells: Vec::new(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        self.capo = device.value(CAPO).round() as i32;
        self.result = result_from(|s| device.meter(s));
        // Rise at once, fall slowly.
        for (shown, &target) in self.shown_chroma.iter_mut().zip(&self.result.chroma) {
            *shown = if target > *shown {
                target
            } else {
                *shown + (target - *shown) * 0.25
            };
        }
        let level = device.meter(LEVEL_SLOT);
        self.shown_level = if level > self.shown_level {
            level
        } else {
            self.shown_level + (level - self.shown_level) * 0.2
        };
        ctx.request_layout();
        ctx.request_paint();
    }

    fn busy(&self) -> bool {
        self.shown_level > 1.0e-5 || self.shown_chroma.iter().any(|&c| c > 0.001)
    }
}

impl Widget for ChordView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        let name = self.name();
        self.texts.clear();
        if name.is_empty() {
            let anything = self.shown_level > 0.0005;
            let p = self.placeholder();
            self.texts.push(if anything {
                bold_text_in(ctx, p, 30.0, pal.text_dim)
            } else {
                text_in(ctx, p, 20.0, pal.text_dim)
            });
        } else {
            self.texts.push(bold_text_in(ctx, &name, 64.0, pal.text));
        }
        self.texts
            .push(text_in(ctx, &self.working(), 11.0, pal.text_dim));
        self.cells = (0..12)
            .map(|pc| {
                let colour = if self.shown_chroma[pc] > 0.25 {
                    Colour::rgb(0xC8CAD2)
                } else {
                    pal.text_dim
                };
                text_in(ctx, pitch_class_name(pc as i32), 10.0, colour)
            })
            .collect();
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let r = self.result;
        let named = !self.name().is_empty();
        // The name.
        let name_area = Rect::new(0.0, 0.0, size.w, 108.0);
        if let Some(t) = self.texts.first() {
            ctx.text(
                t,
                Point::new(
                    (name_area.w - t.width()) / 2.0,
                    ((name_area.h - t.height()) / 2.0).round(),
                ),
            );
        }
        // The confidence.
        let conf = Rect::new(60.0, 108.0 + 2.0, size.w - 120.0, 4.0);
        ctx.fill(conf, pal.well);
        if r.confidence > 0.0 {
            ctx.fill(
                Rect::new(
                    conf.x,
                    conf.y,
                    (conf.w * r.confidence.clamp(0.0, 1.0)).round(),
                    conf.h,
                ),
                if named { pal.play } else { ARM_ORANGE },
            );
        }
        // The working: twelve cells.
        let area = Rect::new(0.0, 126.0, size.w, 62.0);
        let cell_w = area.w / 12.0;
        let tones = if r.known {
            chord_tones(r.root_pc, r.quality)
        } else {
            [false; 12]
        };
        for pc in 0..12 {
            let cell = Rect::new(
                area.x + cell_w * pc as f32 + 2.0,
                area.y,
                cell_w - 4.0,
                area.h,
            );
            let bar = Rect::new(cell.x, cell.y, cell.w, cell.h - 16.0);
            let v = self.shown_chroma[pc].clamp(0.0, 1.0);
            ctx.fill(bar, pal.well);
            if v > 0.01 {
                let h = bar.h * v;
                ctx.fill(
                    Rect::new(bar.x, bar.y + bar.h - h, bar.w, h),
                    if tones[pc] { pal.accent } else { ARM_ORANGE },
                );
            }
            if r.known && pc as i32 == r.root_pc {
                ctx.stroke(
                    bar,
                    0.0,
                    Border {
                        width: 1.5,
                        colour: pal.text,
                    },
                );
            }
            if pc as i32 == r.bass_pc {
                ctx.fill(
                    Rect::new(bar.x, bar.y + bar.h - 2.0, bar.w, 2.0),
                    pal.marker,
                );
            }
            if let Some(t) = self.cells.get(pc) {
                ctx.text(
                    t,
                    Point::new(
                        (cell.x + (cell.w - t.width()) / 2.0).round(),
                        cell.y + cell.h - 14.0,
                    ),
                );
            }
        }
        if let Some(t) = self.texts.get(1) {
            ctx.text(
                t,
                Point::new(((size.w - t.width()) / 2.0).round(), area.y + area.h + 2.0),
            );
        }
    }
}
