//! The multitap's editor (C++ `MultitapView`): the taps as stems on a field (across, the position
//! in periods 0 to 4x; up, the level), their pans as dots in a lane under it, the base period read
//! out; drag a tap for its position and level, its dot below for its pan; Cmd-click the field to add
//! a tap, Cmd-click a tap to remove it. The first three knobs edit the chosen tap.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{
    Border, Colour, EventCtx, Knob, LayoutCtx, PaintCtx, Point, PointerButton, PointerEvent,
    PointerKind, Rect, Size, TextLayout, Ui, Widget, WidgetCtx,
};

use super::{
    DIV, DMOD, FEEDBACK, HIGH_CUT, KNOWN_SLOT, LEVEL, LOW_CUT, MAX_POS, MAX_TAPS, MIN_POS, MIX,
    MS_SLOT, ON, PAN, POS, SYNC, TIME, base_ms, is_on, param,
};
use crate::crossover::editor::{ACCENT_LIGHT, ARM_ORANGE, pan_label};
use crate::delay::editor::{hz_label, ms_label};
use crate::delay::{DIVISIONS, MODIFIERS};
use crate::editor_kit::{
    KitApp, KitEditor, KnobItem, Layout, Picture, PictureEdit, TopItem, percent_of,
};
use crate::eq::editor::SOLO_YELLOW;

const HIT_PX: f32 = 8.0;
const PAN_H: f32 = 44.0;
const AXIS_H: f32 = 15.0;
/// A strip above the field for the hint, which the C++ wrote in the controls row: over the field it
/// ran through the taps' dots and labels.
const HINT_H: f32 = 14.0;

fn pos_label(v: f64) -> String {
    format!("{v:.2}\u{d7}")
}

fn lo_label(v: f64) -> String {
    if v <= 20.5 { "off".into() } else { hz_label(v) }
}

fn hi_label(v: f64) -> String {
    if v >= 19_900.0 {
        "off".into()
    } else {
        hz_label(v)
    }
}

fn level_label(v: f64) -> String {
    percent_of(v)
}

const fn knob(
    index: usize,
    caption: &'static str,
    format: fn(f64) -> String,
    bipolar: bool,
) -> KnobItem {
    KnobItem {
        index,
        caption,
        format,
        bipolar,
    }
}

static LAYOUT: Layout = Layout {
    size: (760, 408),
    top: &[],
    controls: &[
        TopItem::Combo {
            index: DIV,
            labels: &DIVISIONS,
            width: 66.0,
            tooltip: "The note value the base period lasts, while synced",
        },
        TopItem::Gap(4.0),
        TopItem::Combo {
            index: DMOD,
            labels: &MODIFIERS,
            width: 84.0,
            tooltip: "Dotted is one and a half of the note value; a triplet is two thirds of it",
        },
        TopItem::Gap(4.0),
        TopItem::Switch {
            index: SYNC,
            label: "SYNC",
            width: 62.0,
            tooltip: "Take the base period from the host tempo and a note value instead of the knob",
        },
    ],
    controls_right: true,
    upper_knobs: &[],
    knobs: &[
        knob(param(0, POS), "POS", pos_label, false),
        knob(param(0, LEVEL), "LEVEL", level_label, false),
        knob(param(0, PAN), "PAN", pan_label, true),
        knob(TIME, "TIME", ms_label, false),
        knob(FEEDBACK, "FEEDBACK", percent_of, false),
        knob(MIX, "MIX", percent_of, false),
        knob(LOW_CUT, "LO CUT", lo_label, false),
        knob(HIGH_CUT, "HI CUT", hi_label, false),
    ],
    knob_inset: 4.0,
    margin: 10.0,
    meters: 2,
};

pub static EDITOR: KitEditor<TapsView> = KitEditor {
    layout: &LAYOUT,
    hook: Some(after_update),
};

/// The tap knobs follow the chosen tap; the note value is live only while synced.
fn after_update(app: &mut KitApp<TapsView>, ui: &mut Ui) {
    let Some(probe) = app.probe() else { return };
    let chosen = ui
        .widget::<TapsView>(probe.picture)
        .and_then(TapsView::selected);
    for (k, what) in [(0, POS), (1, LEVEL), (2, PAN)] {
        let index = param(chosen.unwrap_or(0), what);
        let Some(bound) = app.knobs.get_mut(k) else {
            continue;
        };
        let rebind = bound.index != index;
        bound.index = index;
        let value = app.context.value(index);
        bound.shown = value;
        let name = app.context.params()[index].name;
        ui.with_widget::<Knob, _>(bound.id, |w, ctx| {
            if rebind {
                w.set_value(ctx, value);
                w.set_tooltip(ctx, name);
            }
            w.set_enabled(ctx, chosen.is_some());
        });
    }
    let synced = app.context.value(SYNC) >= 0.5;
    for index in [DIV, DMOD] {
        if let Some(id) = app.combo_of(index) {
            ui.with_widget::<zonus_ui::Combo, _>(id, |c, ctx| c.set_enabled(ctx, synced));
        }
    }
    if let Some(id) = app.knob_of(TIME) {
        ui.with_widget::<Knob, _>(id, |k, ctx| k.set_enabled(ctx, !synced));
    }
}

/// The taps' colours (C++ `tapColour`).
fn colour_of(t: usize, pal: &Palette) -> Colour {
    [
        pal.accent,
        pal.play,
        ARM_ORANGE,
        SOLO_YELLOW,
        Colour::rgb(0xE05A4F),
        pal.marker,
        ACCENT_LIGHT,
        Colour::rgb(0x4CC38A),
    ][t]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drag {
    Tap(usize),
    Pan(usize),
}

pub struct TapsView {
    params: Vec<f64>,
    ms: f32,
    known: bool,
    selected: Option<usize>,
    drag: Option<Drag>,
    labels: Vec<Option<TextLayout>>,
    texts: Vec<TextLayout>,
}

pub struct Areas {
    pub field: Rect,
    pub pan: Rect,
    pub axis: Rect,
}

impl TapsView {
    pub fn areas(size: Size) -> Areas {
        let axis = Rect::new(0.0, size.h - 4.0 - AXIS_H, size.w, AXIS_H);
        let pan = Rect::new(0.0, axis.y - PAN_H, size.w, PAN_H);
        let field = Rect::new(0.0, HINT_H, size.w, (pan.y - 3.0 - HINT_H).max(1.0));
        Areas { field, pan, axis }
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    fn x_for(r: Rect, pos: f32) -> f32 {
        r.x + (pos / MAX_POS).clamp(0.0, 1.0) * r.w
    }

    fn pos_for(r: Rect, x: f32) -> f32 {
        ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0) * MAX_POS
    }

    fn y_for_level(r: Rect, level: f32) -> f32 {
        r.y + r.h - level.clamp(0.0, 1.0) * r.h
    }

    fn y_for_pan(r: Rect, pan: f32) -> f32 {
        r.y + (pan.clamp(-1.0, 1.0) + 1.0) * 0.5 * r.h
    }

    fn at(&self, i: usize) -> f32 {
        self.params[i] as f32
    }

    /// Where tap `t`'s dot sits on the field, and in the pan lane.
    pub fn dots(&self, size: Size, t: usize) -> (Point, Point) {
        let a = Self::areas(size);
        let x = Self::x_for(a.field, self.at(param(t, POS)));
        (
            Point::new(x, Self::y_for_level(a.field, self.at(param(t, LEVEL)))),
            Point::new(x, Self::y_for_pan(a.pan, self.at(param(t, PAN)))),
        )
    }

    fn hit(&self, size: Size, p: Point, lane: bool) -> Option<usize> {
        (0..MAX_TAPS).filter(|t| is_on(&self.params, *t)).find(|t| {
            let (f, pn) = self.dots(size, *t);
            let d = if lane { pn } else { f };
            ((d.x - p.x).powi(2) + (d.y - p.y).powi(2)).sqrt() <= HIT_PX
        })
    }

    fn set(ctx: &mut EventCtx, index: usize, value: f64) {
        ctx.submit(PictureEdit::Begin(index));
        ctx.submit(PictureEdit::Set(index, value));
        ctx.submit(PictureEdit::End(index));
    }
}

impl Picture for TapsView {
    fn new(device: &EditorContext) -> Self {
        let params = crate::gate::values_of(device);
        let selected = (0..MAX_TAPS).find(|t| is_on(&params, *t));
        Self {
            params,
            ms: 0.0,
            known: true,
            selected,
            drag: None,
            labels: Vec::new(),
            texts: Vec::new(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        let ms = if device.sample_rate().is_some() {
            device.meter(MS_SLOT)
        } else {
            base_ms(&now, 120.0)
        };
        let known = device.meter(KNOWN_SLOT) > 0.5 || device.sample_rate().is_none();
        if now != self.params || (ms, known) != (self.ms, self.known) {
            self.params = now;
            (self.ms, self.known) = (ms, known);
            if self.selected.is_some_and(|t| !is_on(&self.params, t)) {
                self.selected = (0..MAX_TAPS).find(|t| is_on(&self.params, *t));
            }
            ctx.request_layout();
            ctx.request_paint();
        }
    }
}

impl Widget for TapsView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        let a = Self::areas(size);
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                if a.field.contains(p) {
                    let hit = self.hit(size, p, false);
                    if e.modifiers.command() {
                        if let Some(t) = hit {
                            Self::set(ctx, param(t, ON), 0.0);
                            if self.selected == Some(t) {
                                self.selected =
                                    (0..MAX_TAPS).find(|o| *o != t && is_on(&self.params, *o));
                            }
                        } else if let Some(free) = (0..MAX_TAPS).find(|t| !is_on(&self.params, *t))
                        {
                            let pos = Self::pos_for(a.field, p.x).max(MIN_POS);
                            let lvl = ((a.field.y + a.field.h - p.y) / a.field.h).clamp(0.0, 1.0);
                            Self::set(ctx, param(free, POS), f64::from(pos));
                            Self::set(ctx, param(free, LEVEL), f64::from(lvl));
                            Self::set(ctx, param(free, PAN), 0.0);
                            Self::set(ctx, param(free, ON), 1.0);
                            self.selected = Some(free);
                        }
                        ctx.set_handled();
                        ctx.request_paint();
                        return;
                    }
                    if let Some(t) = hit {
                        self.selected = Some(t);
                        self.drag = Some(Drag::Tap(t));
                        ctx.submit(PictureEdit::Begin(param(t, POS)));
                        ctx.submit(PictureEdit::Begin(param(t, LEVEL)));
                    }
                } else if a.pan.contains(p)
                    && let Some(t) = self.hit(size, p, true)
                {
                    self.selected = Some(t);
                    self.drag = Some(Drag::Pan(t));
                    ctx.submit(PictureEdit::Begin(param(t, PAN)));
                }
                if self.drag.is_some() {
                    ctx.capture_pointer();
                    ctx.set_handled();
                    ctx.request_paint();
                }
            }
            PointerKind::Move => match self.drag {
                Some(Drag::Tap(t)) => {
                    let pos = Self::pos_for(a.field, p.x).max(MIN_POS);
                    let lvl = ((a.field.y + a.field.h - p.y) / a.field.h.max(1.0)).clamp(0.0, 1.0);
                    ctx.submit(PictureEdit::Set(param(t, POS), f64::from(pos)));
                    ctx.submit(PictureEdit::Set(param(t, LEVEL), f64::from(lvl)));
                    ctx.set_handled();
                }
                Some(Drag::Pan(t)) => {
                    let pan = ((p.y - a.pan.y) / a.pan.h.max(1.0) * 2.0 - 1.0).clamp(-1.0, 1.0);
                    ctx.submit(PictureEdit::Set(param(t, PAN), f64::from(pan)));
                    ctx.set_handled();
                }
                None => {}
            },
            PointerKind::Up(PointerButton::Primary) => {
                if let Some(d) = self.drag.take() {
                    ctx.release_pointer();
                    match d {
                        Drag::Tap(t) => {
                            ctx.submit(PictureEdit::End(param(t, POS)));
                            ctx.submit(PictureEdit::End(param(t, LEVEL)));
                        }
                        Drag::Pan(t) => ctx.submit(PictureEdit::End(param(t, PAN))),
                    }
                    ctx.set_handled();
                }
            }
            _ => {}
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.labels = (0..MAX_TAPS)
            .map(|t| {
                is_on(&self.params, t).then(|| {
                    let ms = f64::from(self.ms * self.at(param(t, POS)));
                    text_in(ctx, &ms_label(ms), 8.5, pal.text_dim)
                })
            })
            .collect();
        let synced = self.params[SYNC] >= 0.5;
        let base = if synced && !self.known {
            "no host tempo".to_owned()
        } else {
            format!("1\u{d7} = {}", ms_label(f64::from(self.ms)))
        };
        let colour = if synced && !self.known {
            pal.marker
        } else {
            pal.text_dim
        };
        self.texts = vec![bold_text_in(ctx, &base, 9.0, colour)];
        for k in 0..=MAX_POS as usize {
            self.texts
                .push(text_in(ctx, &format!("{k}\u{d7}"), 9.0, pal.text_dim));
        }
        self.texts.push(text_in(
            ctx,
            "\u{2318}-click the field to add a tap  \u{b7}  \u{2318}-click a tap to remove  \u{b7}  drag below for pan",
            9.0,
            pal.text_dim,
        ));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let a = Self::areas(size);
        ctx.fill(a.field, pal.well);
        ctx.fill(a.pan, pal.well.darker(0.25));
        for k in 1..=MAX_POS as usize {
            let x = Self::x_for(a.field, k as f32).floor();
            ctx.fill(
                Rect::new(x, a.field.y, 1.0, a.pan.y + a.pan.h - a.field.y),
                pal.divider,
            );
        }
        ctx.fill(
            Rect::new(a.pan.x, Self::y_for_pan(a.pan, 0.0).floor(), a.pan.w, 1.0),
            pal.divider,
        );
        for t in (0..MAX_TAPS).filter(|t| is_on(&self.params, *t)) {
            let chosen = self.selected == Some(t);
            let c = colour_of(t, &pal);
            let (f, pn) = self.dots(size, t);
            let w = if chosen { 2.4 } else { 1.6 };
            ctx.fill(
                Rect::new(f.x - w / 2.0, f.y, w, a.field.y + a.field.h - f.y),
                c.with_alpha(if chosen { 230 } else { 140 }),
            );
            ctx.rounded(Rect::new(f.x - 5.0, f.y - 5.0, 10.0, 10.0), 5.0, c);
            ctx.fill(
                Rect::new(f.x.floor(), a.pan.y, 1.0, a.pan.h),
                c.with_alpha(89),
            );
            ctx.rounded(Rect::new(pn.x - 4.0, pn.y - 4.0, 8.0, 8.0), 4.0, c);
            if chosen {
                for (d, r) in [(f, 7.5), (pn, 6.5)] {
                    ctx.stroke(
                        Rect::new(d.x - r, d.y - r, 2.0 * r, 2.0 * r),
                        r,
                        Border {
                            width: 1.5,
                            colour: pal.text,
                        },
                    );
                }
            }
            if let Some(Some(l)) = self.labels.get(t) {
                ctx.text(l, Point::new(f.x + 7.0, f.y - 6.0));
            }
        }
        for r in [a.field, a.pan] {
            ctx.stroke(
                r,
                0.0,
                Border {
                    width: 1.0,
                    colour: pal.divider,
                },
            );
        }
        let n = MAX_POS as usize;
        for (k, t) in self.texts.iter().skip(1).take(n + 1).enumerate() {
            let x = Self::x_for(a.axis, k as f32);
            ctx.fill(Rect::new(x.floor(), a.axis.y, 1.0, 3.0), pal.text_dim);
            let left = match k {
                0 => x,
                _ if k == n => x - t.width(),
                _ => x - t.width() / 2.0,
            };
            ctx.text(t, Point::new(left.round(), a.axis.y + 3.0));
        }
        if let Some(base) = self.texts.first() {
            ctx.text(
                base,
                Point::new(a.axis.x + a.axis.w - base.width() - 40.0, a.axis.y + 2.0),
            );
        }
        if let Some(hint) = self.texts.last() {
            ctx.text(
                hint,
                Point::new(a.field.x + 2.0, ((HINT_H - hint.height()) / 2.0).round()),
            );
        }
    }
}
