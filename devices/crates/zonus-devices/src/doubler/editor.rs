//! The doubler's editor (C++ `DoublerView`): the field, across the pan and down the delay, the
//! window a double lives in (11 to 38 ms, "comb" above it, "slapback" below) shaded; each clone a
//! marker at its pan and its delay now, with the range it wanders shown, the dry a marker at the
//! top; drag a marker across to place it. The clone count and LOCK under it; five knobs.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{
    Border, CursorIcon, EventCtx, LayoutCtx, PaintCtx, Point, PointerButton, PointerEvent,
    PointerKind, Rect, Size, TextLayout, Widget, WidgetCtx,
};

use super::{
    DAMP, DELAY_SLOT, DETUNE, DRY, DRY_PAN, DUBS, EFFECT, LOCK, LOCKED_SLOT, MAX_DELAY_MS,
    MAX_VOICES, MIN_DELAY_MS, TIGHTNESS, active_voices, drift_range_ms, pan,
};
use crate::crossover::editor::ACCENT_LIGHT;
use crate::editor_kit::{KitEditor, KnobItem, Layout, Picture, PictureEdit, TopItem, percent_of};

const GRAB_R: f32 = 13.0;
const AXIS_TOP_MS: f32 = -2.5;
pub const DUB_LABELS: [&str; 3] = ["1 dub", "2 dubs", "3 dubs"];

fn detune_label(v: f64) -> String {
    if v <= 0.05 {
        "off".into()
    } else {
        format!("{v:.1} ct")
    }
}

fn damp_label(v: f64) -> String {
    if v <= 0.005 {
        "off".into()
    } else {
        percent_of(v)
    }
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
    size: (580, 316),
    top: &[],
    controls: &[
        TopItem::Combo {
            index: DUBS,
            labels: &DUB_LABELS,
            width: 86.0,
            tooltip: "How many clones play against the dry",
        },
        // The rest of the 564 px row: LOCK at its right edge, as the C++ `removeFromRight`.
        TopItem::Gap(414.0),
        TopItem::Switch {
            index: LOCK,
            label: "LOCK",
            width: 64.0,
            tooltip: "On an attack every clone picks somewhere new and holds still, so the attacks \
                      stay together while the sustain spreads",
        },
    ],
    controls_right: false,
    upper_knobs: &[],
    knobs: &[
        knob(TIGHTNESS, "TIGHT", percent_of),
        knob(DETUNE, "DETUNE", detune_label),
        knob(EFFECT, "EFFECT", percent_of),
        knob(DRY, "DRY", percent_of),
        knob(DAMP, "DAMP", damp_label),
    ],
    knob_inset: 2.0,
    margin: 8.0,
    meters: MAX_VOICES + 1,
};

pub static EDITOR: KitEditor<FieldView> = KitEditor {
    layout: &LAYOUT,
    hook: None,
};

pub struct FieldView {
    params: Vec<f64>,
    shown: [f32; MAX_VOICES],
    locked: bool,
    hovered: Option<usize>,
    dragging: Option<usize>,
    labels: Vec<TextLayout>,
    texts: Vec<TextLayout>,
}

impl FieldView {
    fn inner(size: Size) -> Rect {
        Rect::new(2.0, 2.0, size.w - 4.0, size.h - 6.0)
    }

    fn x_for(r: Rect, pan: f32) -> f32 {
        r.x + (pan.clamp(-1.0, 1.0) + 1.0) * 0.5 * r.w
    }

    fn y_for(r: Rect, ms: f32) -> f32 {
        r.y + (ms - AXIS_TOP_MS) / (MAX_DELAY_MS + 3.0 - AXIS_TOP_MS) * r.h
    }

    /// The pan parameter of marker `m` (the clones, then the dry).
    pub fn param_of(m: usize) -> usize {
        if m == MAX_VOICES { DRY_PAN } else { pan(m) }
    }

    /// Where marker `m` sits.
    pub fn marker(&self, size: Size, m: usize) -> Point {
        let r = Self::inner(size);
        if m == MAX_VOICES {
            return Point::new(
                Self::x_for(r, self.params[DRY_PAN] as f32),
                Self::y_for(r, 0.0),
            );
        }
        Point::new(
            Self::x_for(r, self.params[pan(m)] as f32),
            Self::y_for(r, self.shown[m].clamp(0.0, MAX_DELAY_MS)),
        )
    }

    fn marker_at(&self, size: Size, p: Point) -> Option<usize> {
        (0..active_voices(&self.params))
            .chain(std::iter::once(MAX_VOICES))
            .find(|m| {
                let c = self.marker(size, *m);
                ((c.x - p.x).powi(2) + (c.y - p.y).powi(2)).sqrt() <= GRAB_R
            })
    }
}

impl Picture for FieldView {
    fn new(device: &EditorContext) -> Self {
        Self {
            params: crate::gate::values_of(device),
            shown: [16.0, 24.5, 31.0],
            locked: false,
            hovered: None,
            dragging: None,
            labels: Vec::new(),
            texts: Vec::new(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        let shown: [f32; MAX_VOICES] = if device.sample_rate().is_some() {
            std::array::from_fn(|v| device.meter(DELAY_SLOT + v))
        } else {
            self.shown
        };
        let locked = device.meter(LOCKED_SLOT) > 0.5;
        if now != self.params
            || locked != self.locked
            || shown
                .iter()
                .zip(&self.shown)
                .any(|(a, b)| (a - b).abs() > 0.01)
        {
            self.params = now;
            self.shown = shown;
            self.locked = locked;
            ctx.request_layout();
            ctx.request_paint();
        }
    }
}

impl Widget for FieldView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        let r = Self::inner(size);
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                if let Some(m) = self.marker_at(size, p) {
                    self.dragging = Some(m);
                    ctx.capture_pointer();
                    ctx.submit(PictureEdit::Begin(Self::param_of(m)));
                    ctx.set_handled();
                    ctx.request_paint();
                }
            }
            PointerKind::Move => {
                if let Some(m) = self.dragging {
                    let pan = ((p.x - r.x) / r.w.max(1.0) * 2.0 - 1.0).clamp(-1.0, 1.0);
                    ctx.submit(PictureEdit::Set(Self::param_of(m), f64::from(pan)));
                    ctx.set_handled();
                } else {
                    let m = self.marker_at(size, p);
                    if m != self.hovered {
                        self.hovered = m;
                        ctx.set_cursor(m.map(|_| CursorIcon::EwResize));
                        ctx.request_paint();
                    }
                }
            }
            PointerKind::Up(PointerButton::Primary) => {
                if let Some(m) = self.dragging.take() {
                    ctx.release_pointer();
                    ctx.submit(PictureEdit::End(Self::param_of(m)));
                    ctx.set_handled();
                    ctx.request_paint();
                }
            }
            _ => {}
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.labels = (0..MAX_VOICES)
            .map(|v| text_in(ctx, &format!("{:.1} ms", self.shown[v]), 8.5, pal.text_dim))
            .collect();
        self.texts = vec![
            text_in(ctx, "comb", 8.5, pal.text_dim),
            text_in(ctx, "slapback", 8.5, pal.text_dim),
            bold_text_in(ctx, "L", 9.0, pal.text_dim),
            bold_text_in(ctx, "R", 9.0, pal.text_dim),
            bold_text_in(ctx, "dry", 8.5, pal.play),
        ];
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let area = Rect::new(0.0, 0.0, size.w, size.h - 2.0);
        let r = Self::inner(size);
        ctx.fill(area, pal.well);
        let (y_min, y_max) = (Self::y_for(r, MIN_DELAY_MS), Self::y_for(r, MAX_DELAY_MS));
        ctx.fill(Rect::new(area.x, y_min, area.w, y_max - y_min), pal.divider);
        let cx = Self::x_for(r, 0.0).floor();
        ctx.fill(Rect::new(cx, area.y, 1.0, area.h), pal.divider);
        let range = drift_range_ms(&self.params);
        for v in 0..active_voices(&self.params) {
            let at = self.marker(size, v);
            let top = Self::y_for(r, (self.shown[v] - range).max(MIN_DELAY_MS));
            let bottom = Self::y_for(r, (self.shown[v] + range).min(MAX_DELAY_MS));
            ctx.fill(
                Rect::new(at.x - 5.0, top, 10.0, (bottom - top).max(2.0)),
                pal.accent.with_alpha(46),
            );
            let c = if self.locked {
                pal.marker
            } else {
                ACCENT_LIGHT
            };
            ctx.rounded(Rect::new(at.x - 6.0, at.y - 6.0, 12.0, 12.0), 6.0, c);
            if self.hovered == Some(v) || self.dragging == Some(v) {
                ctx.stroke(
                    Rect::new(at.x - 8.0, at.y - 8.0, 16.0, 16.0),
                    8.0,
                    Border {
                        width: 1.5,
                        colour: pal.text,
                    },
                );
            }
            if let Some(t) = self.labels.get(v) {
                ctx.text(t, Point::new(at.x + 9.0, at.y - 6.0));
            }
        }
        let d = self.marker(size, MAX_VOICES);
        ctx.rounded(Rect::new(d.x - 6.0, d.y - 6.0, 12.0, 12.0), 6.0, pal.play);
        if self.hovered == Some(MAX_VOICES) || self.dragging == Some(MAX_VOICES) {
            ctx.stroke(
                Rect::new(d.x - 8.0, d.y - 8.0, 16.0, 16.0),
                8.0,
                Border {
                    width: 1.5,
                    colour: pal.text,
                },
            );
        }
        ctx.stroke(
            area,
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        if let [comb, slap, l, rr, dry] = &self.texts[..] {
            ctx.text(comb, Point::new(area.x + 4.0, y_min - 12.0));
            ctx.text(slap, Point::new(area.x + 4.0, y_max + 1.0));
            ctx.text(l, Point::new(area.x + 4.0, area.y + area.h - 13.0));
            ctx.text(
                rr,
                Point::new(area.x + area.w - 4.0 - rr.width(), area.y + area.h - 13.0),
            );
            ctx.text(dry, Point::new(d.x + 9.0, d.y - 6.0));
        }
    }
}
