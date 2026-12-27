//! Laid-out texts kept by (text, size, weight, ink): a view lays out what its scene draws when the
//! scene arrives (paint has no text system), keeps what it already had, and drops the rest.

use std::collections::HashMap;

use zonus_ui::{Colour, PaintCtx, Point, Rect, TextLayout, WidgetCtx};

use crate::arrangement_strips::style;

type Key = (String, u32, bool, u32);

fn key(text: &str, size: f32, bold: bool, ink: Colour) -> Key {
    let ink = (u32::from(ink.r()) << 24)
        | (u32::from(ink.g()) << 16)
        | (u32::from(ink.b()) << 8)
        | u32::from(ink.alpha());
    (text.to_string(), size.to_bits(), bold, ink)
}

/// One text a scene draws.
pub(crate) struct Wanted {
    pub text: String,
    pub size: f32,
    pub bold: bool,
    pub ink: Colour,
}

pub(crate) fn wanted(text: &str, size: f32, bold: bool, ink: Colour) -> Wanted {
    Wanted {
        text: text.to_string(),
        size,
        bold,
        ink,
    }
}

#[derive(Default)]
pub(crate) struct TextCache {
    texts: HashMap<Key, TextLayout>,
}

impl TextCache {
    /// Exactly the texts `list` names, laid out.
    pub fn keep(&mut self, ctx: &mut WidgetCtx, list: Vec<Wanted>) {
        let mut texts = HashMap::new();
        for w in list {
            let k = key(&w.text, w.size, w.bold, w.ink);
            if texts.contains_key(&k) {
                continue;
            }
            let l = self
                .texts
                .remove(&k)
                .unwrap_or_else(|| ctx.text_layout(&w.text, &style(w.size, w.bold, w.ink), None));
            texts.insert(k, l);
        }
        self.texts = texts;
    }

    pub fn get(&self, text: &str, size: f32, bold: bool, ink: Colour) -> Option<&TextLayout> {
        self.texts.get(&key(text, size, bold, ink))
    }

    /// `text` in `r`, clipped to it, vertically centred: centred across, or from its left edge.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        ctx: &mut PaintCtx,
        text: &str,
        r: Rect,
        size: f32,
        bold: bool,
        ink: Colour,
        centred: bool,
    ) {
        let Some(l) = self.get(text, size, bold, ink) else {
            return;
        };
        let x = if centred {
            (r.x + (r.w - l.width()) / 2.0).max(r.x)
        } else {
            r.x
        };
        ctx.push_clip(r, 0.0);
        ctx.text(l, Point::new(x, r.y + (r.h - l.height()) / 2.0));
        ctx.pop_clip();
    }
}
