//! The harmoniser editor's ground (C++ `HarmoniserView::paint` and `resized`): the captions beside
//! the controls, what the mode means, and the panel of what is played and what each voice makes of
//! it. The controls are its children, each placed where [`Geometry`] puts it (the toolkit has no
//! absolute positioning), and a voice's knobs are hidden past the voices in use.

use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{
    Border, LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Widget, WidgetCtx, WidgetId,
};

use super::MAX_VOICES;

const MARGIN: f32 = 10.0;
/// A caption drawn left of its control.
pub const CAPTION_W: f32 = 58.0;
pub const ROW_H: f32 = 24.0;
/// A voice column's title, and the note it plays under it.
const TITLE_H: f32 = 14.0;
const NOTE_H: f32 = 22.0;
/// The Rust knob's height: its caption, face and read-out (the C++ `DeviceKnob` is 71).
pub const KNOB_H: f32 = 94.0;
/// The widest a knob's cell grows in the bottom row (C++ `parts::maxKnobCell`).
const MAX_CELL: f32 = 104.0;
/// The editor: the C++ view's 680 wide; 412 high there, 56 more for the taller Rust knob in the
/// voices' two rows and the bottom one.
pub const SIZE: (u32, u32) = (680, 468);

/// Where everything is, for the editor's size (C++ `HarmoniserView::resized`).
#[derive(Clone, Copy, Debug)]
pub struct Geometry {
    pub mode: Rect,
    pub key: Rect,
    pub scale: Rect,
    pub quality: Rect,
    pub voices: Rect,
    pub state: Rect,
    pub played: Rect,
    /// Each voice's column, and its interval, level and pan knobs.
    pub columns: [Rect; MAX_VOICES],
    pub interval: [Rect; MAX_VOICES],
    pub level: [Rect; MAX_VOICES],
    pub pan: [Rect; MAX_VOICES],
    pub mix: Rect,
    pub output: Rect,
}

impl Geometry {
    pub fn of(size: Size) -> Geometry {
        let (x0, y0) = (MARGIN, MARGIN);
        let (w, h) = (size.w - 2.0 * MARGIN, size.h - 2.0 * MARGIN);
        let knob_y = y0 + h - KNOB_H;
        let top = y0;
        let second = top + ROW_H + 6.0;
        let state_y = second + ROW_H + 10.0;
        let state = Rect::new(x0, state_y, w, knob_y - 10.0 - state_y);
        let mode = Rect::new(x0 + CAPTION_W, top, 150.0, ROW_H);
        let key = Rect::new(x0 + CAPTION_W, second, 64.0, ROW_H);
        let scale = Rect::new(key.x + key.w + CAPTION_W, second, 150.0, ROW_H);
        let quality = Rect::new(x0 + w - 180.0, second, 180.0, ROW_H);

        let inner = Rect::new(
            state.x + 12.0,
            state.y + 10.0,
            state.w - 24.0,
            state.h - 20.0,
        );
        let voices = Rect::new(inner.x + inner.w - 140.0, inner.y, 140.0, ROW_H);
        let played = Rect::new(inner.x, inner.y, voices.x - CAPTION_W - inner.x, ROW_H);
        let cols_y = inner.y + ROW_H + 8.0;
        let cols_h = inner.y + inner.h - cols_y;
        let col_w = (inner.w / MAX_VOICES as f32).floor();
        let mut columns = [Rect::new(0.0, 0.0, 0.0, 0.0); MAX_VOICES];
        let (mut interval, mut level, mut pan) = (columns, columns, columns);
        for v in 0..MAX_VOICES {
            let x = inner.x + col_w * v as f32;
            let cw = if v + 1 < MAX_VOICES {
                col_w
            } else {
                inner.x + inner.w - x
            };
            columns[v] = Rect::new(x, cols_y, cw, cols_h);
            let (cx, cw) = (x + 4.0, cw - 8.0);
            let first = cols_y + TITLE_H + NOTE_H;
            let half = (cw / 2.0).floor();
            interval[v] = Rect::new(cx + 2.0, first, half - 4.0, KNOB_H);
            level[v] = Rect::new(cx + half + 2.0, first, cw - half - 4.0, KNOB_H);
            let below = first + KNOB_H + 4.0;
            pan[v] = Rect::new(
                cx + ((cw - half) / 2.0).floor() + 2.0,
                below,
                half - 4.0,
                KNOB_H,
            );
        }

        let cell = MAX_CELL.min((w / 2.0).floor());
        let row_x = x0 + ((w - 2.0 * cell) / 2.0).floor();
        let mix = Rect::new(row_x + 3.0, knob_y, cell - 6.0, KNOB_H);
        let output = Rect::new(row_x + cell + 3.0, knob_y, cell - 6.0, KNOB_H);
        Geometry {
            mode,
            key,
            scale,
            quality,
            voices,
            state,
            played,
            columns,
            interval,
            level,
            pan,
            mix,
            output,
        }
    }
}

/// What the ground shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    pub diatonic: bool,
    /// How many voices sound.
    pub count: usize,
    /// "in A minor", in diatonic.
    pub key_line: String,
    /// The tracker heard a note it is sure of.
    pub heard: bool,
    /// [0] the note played, [1..=4] each voice ("" past the count, "off" at its lowest level), [5] a
    /// line when no note is heard (C++ `HarmoniserView::readout`).
    pub lines: Vec<String>,
    pub mode_text: String,
}

#[derive(Default)]
pub struct Ground {
    shown: Shown,
    texts: Vec<(TextLayout, Point)>,
    /// The controls: each child, where it goes, and the voice it belongs to.
    children: Vec<(WidgetId, Rect, Option<usize>)>,
}

impl Ground {
    pub fn shown(&self) -> &Shown {
        &self.shown
    }

    /// Takes child `id` to place at `rect`; hidden while `voice` is past the voices in use.
    pub fn adopt(&mut self, ctx: &mut WidgetCtx, id: WidgetId, rect: Rect, voice: Option<usize>) {
        self.children.push((id, rect, voice));
        ctx.request_layout();
    }

    pub fn set(&mut self, ctx: &mut WidgetCtx, shown: Shown) {
        if shown != self.shown {
            self.shown = shown;
            ctx.request_layout();
            ctx.request_paint();
        }
    }

    /// `t` placed at `r`'s left, right or centre, vertically centred.
    fn place(t: TextLayout, r: Rect, align: f32) -> (TextLayout, Point) {
        let x = r.x + (r.w - t.width()) * align;
        let y = r.y + (r.h - t.height()) / 2.0;
        let at = Point::new(x.round(), y.round());
        (t, at)
    }
}

impl Widget for Ground {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, size: Size) {
        let pal = Palette::of(ctx.theme());
        let g = Geometry::of(size);
        let s = self.shown.clone();
        let dim = pal.text_dim;
        let off = dim.with_alpha(115);
        let caption_of = |r: Rect| Rect::new(r.x - CAPTION_W, r.y, CAPTION_W - 6.0, r.h);
        let mut texts = Vec::new();
        let mut caption = |ctx: &mut LayoutCtx, text: &str, r: Rect, on: bool| {
            let t = bold_text_in(ctx, text, 9.0, if on { dim } else { off });
            texts.push(Self::place(t, caption_of(r), 1.0));
        };
        caption(ctx, "MODE", g.mode, true);
        caption(ctx, "QUALITY", g.quality, true);
        caption(ctx, "KEY", g.key, s.diatonic);
        caption(ctx, "SCALE", g.scale, s.diatonic);
        caption(ctx, "VOICES", g.voices, true);

        let meaning = Rect::new(g.mode.x + g.mode.w + 12.0, g.mode.y, 0.0, g.mode.h);
        let meaning = Rect::new(meaning.x, meaning.y, size.w - 10.0 - meaning.x, meaning.h);
        texts.push(Self::place(
            text_in(ctx, &s.mode_text, 10.5, dim),
            meaning,
            0.0,
        ));

        let mut played = g.played;
        let label = Rect::new(played.x, played.y, CAPTION_W, played.h);
        texts.push(Self::place(
            bold_text_in(ctx, "PLAYED", 9.0, dim),
            label,
            0.0,
        ));
        played.x += CAPTION_W;
        played.w -= CAPTION_W;
        let line = |k: usize| s.lines.get(k).cloned().unwrap_or_default();
        if s.heard {
            let note = Rect::new(played.x, played.y, 150.0, played.h);
            texts.push(Self::place(
                bold_text_in(ctx, &line(0), 15.0, pal.text),
                note,
                0.0,
            ));
            if s.diatonic {
                let rest = Rect::new(played.x + 150.0, played.y, played.w - 150.0, played.h);
                texts.push(Self::place(text_in(ctx, &s.key_line, 10.5, dim), rest, 0.0));
            }
        } else {
            let t = text_in(ctx, &line(MAX_VOICES + 1), 10.5, dim);
            texts.push(Self::place(t, played, 0.0));
        }

        for (v, column) in g.columns.iter().enumerate() {
            let on = v < s.count;
            let title = Rect::new(column.x, column.y, column.w, TITLE_H);
            let t = bold_text_in(
                ctx,
                &format!("VOICE {}", v + 1),
                9.0,
                if on { dim } else { dim.with_alpha(89) },
            );
            texts.push(Self::place(t, title, 0.5));
            if !on {
                continue;
            }
            let text = line(v + 1);
            let colour = if text == "off" { dim } else { pal.accent };
            let note = Rect::new(column.x, column.y + TITLE_H, column.w, NOTE_H);
            texts.push(Self::place(
                bold_text_in(ctx, &text, 14.0, colour),
                note,
                0.5,
            ));
        }
        self.texts = texts;

        for (id, r, voice) in &self.children {
            let hidden = voice.is_some_and(|v| v >= s.count);
            ctx.hide_child(*id, hidden);
            ctx.place_child(*id, if hidden { Rect::ZERO } else { *r });
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let g = Geometry::of(size);
        ctx.fill(Rect::new(0.0, 0.0, size.w, size.h), pal.panel);
        ctx.fill(g.state, pal.well);
        ctx.stroke(
            g.state,
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        for column in &g.columns[1..] {
            ctx.fill(Rect::new(column.x, column.y, 1.0, column.h), pal.divider);
        }
        for (t, at) in &self.texts {
            ctx.text(t, *at);
        }
    }
}
