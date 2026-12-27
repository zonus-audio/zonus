//! The delay's editor (C++ `DelayView`): the echo pattern of a hit on the left (above the centre
//! line the left side, below it the right; a hit on the right drawn faint behind), warmer as the
//! cuts close in; the first repeat a handle for the time, the second for the feedback; the time,
//! the note value and the tempo, and the tail, read out. SYNC, the note value and its modifier, and
//! the mode under it; six knobs.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{
    Border, Colour, CursorIcon, EventCtx, Knob, LayoutCtx, PaintCtx, Point, PointerButton,
    PointerEvent, PointerKind, Rect, Size, TextLayout, Ui, Widget, WidgetCtx,
};

use super::{
    BPM_SLOT, DIV, DIVISIONS, DMOD, FEEDBACK, HIGH_CUT, KNOWN_SLOT, LOW_CUT, MIX, MODE, MODES,
    MODIFIERS, MS_SLOT, OFFSET, SYNC, TIME, audible_passes, base_ms, tail_ms,
};
use crate::crossover::editor::{ACCENT_LIGHT, ARM_ORANGE, handle};
use crate::editor_kit::{
    KitApp, KitEditor, KnobItem, Layout, Picture, PictureEdit, TopItem, percent_of,
};

const GRAB_R: f32 = 11.0;
const MAX_TAPS: usize = 32;
const QUIET_TAP: f32 = 0.012;

pub fn ms_label(v: f64) -> String {
    if v >= 1000.0 {
        format!("{:.2} s", v / 1000.0)
    } else if v < 10.0 {
        format!("{v:.1} ms")
    } else {
        format!("{} ms", v.round())
    }
}

pub fn hz_label(v: f64) -> String {
    if v >= 1000.0 {
        format!("{:.1} kHz", v / 1000.0)
    } else {
        format!("{} Hz", v.round())
    }
}

fn offset_label(v: f64) -> String {
    format!("{v:.1}%")
}

fn low_cut_label(v: f64) -> String {
    if v <= 20.5 { "off".into() } else { hz_label(v) }
}

fn high_cut_label(v: f64) -> String {
    if v >= 19_500.0 {
        "off".into()
    } else {
        hz_label(v)
    }
}

/// A gridline step a musician reads, 1, 2 or 5 times a power of ten, closest to eight lines.
pub fn nice_step(span: f32) -> f32 {
    let rough = (span / 8.0).max(1.0);
    let mag = 10f32.powf(rough.log10().floor());
    let mut best = mag;
    for m in [2.0, 5.0, 10.0] {
        if (mag * m - rough).abs() < (best - rough).abs() {
            best = mag * m;
        }
    }
    best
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
    size: (580, 330),
    top: &[],
    controls: &[
        TopItem::Switch {
            index: SYNC,
            label: "SYNC",
            width: 58.0,
            tooltip: "Take the time from the host tempo and a note value instead of the knob",
        },
        TopItem::Gap(4.0),
        TopItem::Combo {
            index: DIV,
            labels: &DIVISIONS,
            width: 72.0,
            tooltip: "Note value one repeat lasts, while synced",
        },
        TopItem::Gap(4.0),
        TopItem::Combo {
            index: DMOD,
            labels: &MODIFIERS,
            width: 92.0,
            tooltip: "Dotted is one and a half of the note value; a triplet is two thirds of it",
        },
        // The rest of the 564 px row: the mode list at its right edge, as the C++ `removeFromRight`.
        TopItem::Gap(234.0),
        TopItem::Combo {
            index: MODE,
            labels: &MODES,
            width: 100.0,
            tooltip: "Ping-Pong crosses the feedback, so each repeat lands on the other side",
        },
    ],
    controls_right: false,
    upper_knobs: &[],
    knobs: &[
        knob(TIME, "TIME", ms_label, false),
        knob(FEEDBACK, "FDBK", percent_of, false),
        knob(MIX, "MIX", percent_of, false),
        knob(OFFSET, "OFFSET", offset_label, true),
        knob(LOW_CUT, "LO CUT", low_cut_label, false),
        knob(HIGH_CUT, "HI CUT", high_cut_label, false),
    ],
    knob_inset: 2.0,
    margin: 8.0,
    meters: 3,
};

pub static EDITOR: KitEditor<PatternView> = KitEditor {
    layout: &LAYOUT,
    hook: Some(after_update),
};

/// While synced the time knob is not the answer: it reads the resolved time, and the note value is
/// enabled; otherwise the other way round.
fn after_update(app: &mut KitApp<PatternView>, ui: &mut Ui) {
    let synced = app.context.value(SYNC) >= 0.5;
    let now = f64::from(app.context.meter(MS_SLOT));
    if let Some(id) = app.knob_of(TIME) {
        ui.with_widget::<Knob, _>(id, |k, ctx| {
            k.set_enabled(ctx, !synced);
            if synced && now > 0.0 {
                k.set_format(ctx, move |_| ms_label(now));
            } else {
                k.set_format(ctx, ms_label);
            }
        });
    }
    for index in [DIV, DMOD] {
        if let Some(id) = app.combo_of(index) {
            ui.with_widget::<zonus_ui::Combo, _>(id, |c, ctx| c.set_enabled(ctx, synced));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Time,
    Feedback,
}

/// The echo pattern.
pub struct PatternView {
    params: Vec<f64>,
    ms: f32,
    bpm: f32,
    known: bool,
    hovered: Option<Handle>,
    dragging: Option<Handle>,
    texts: Vec<TextLayout>,
}

#[derive(Clone, Copy)]
struct Tap {
    ms: f32,
    amp: f32,
    right: bool,
}

impl PatternView {
    fn left_ms(&self) -> f32 {
        if self.params[SYNC] >= 0.5 && self.ms > 0.0 {
            self.ms
        } else {
            base_ms(&self.params, 120.0)
        }
    }

    fn right_ms(&self) -> f32 {
        self.left_ms() * (1.0 + (self.params[OFFSET] as f32).clamp(-50.0, 50.0) * 0.01)
    }

    fn ping_pong(&self) -> bool {
        self.params[MODE] >= 0.5
    }

    fn span_ms(&self) -> f32 {
        let taps = audible_passes(
            self.params[FEEDBACK] as f32,
            self.params[MIX] as f32,
            QUIET_TAP,
            MAX_TAPS as i32,
        )
        .max(2);
        let step = self.left_ms().max(self.right_ms()).max(1.0);
        (step * (taps as f32 + 0.6)).max(60.0)
    }

    fn interior(size: Size) -> Rect {
        Rect::new(2.0, 2.0, size.w - 4.0, size.h - 4.0)
    }

    fn x_for(&self, r: Rect, ms: f32) -> f32 {
        r.x + ms / self.span_ms() * r.w
    }

    fn taps(&self, hit_on_left: bool) -> Vec<Tap> {
        let (tl, tr) = (self.left_ms().max(1.0), self.right_ms().max(1.0));
        let fb = self.params[FEEDBACK] as f32;
        let span = self.span_ms();
        let (mut t, mut amp) = (0.0f32, self.params[MIX] as f32);
        let mut right = !hit_on_left;
        let mut out = Vec::new();
        for _ in 0..MAX_TAPS {
            t += if right { tr } else { tl };
            if t > span || amp < QUIET_TAP {
                break;
            }
            out.push(Tap { ms: t, amp, right });
            amp *= fb;
            if self.ping_pong() {
                right = !right;
            }
        }
        out
    }

    /// Where handle `h` sits in a picture of `size`.
    pub fn handle_pos(&self, size: Size, h: Handle) -> Point {
        let r = Self::interior(size);
        let (centre, half) = (r.y + r.h / 2.0, r.h / 2.0);
        let mix = self.params[MIX] as f32;
        match h {
            Handle::Time => Point::new(
                self.x_for(r, self.left_ms()),
                centre - half * mix.clamp(0.0, 1.0),
            ),
            Handle::Feedback => {
                let t2 = if self.ping_pong() {
                    self.left_ms() + self.right_ms()
                } else {
                    self.left_ms() * 2.0
                };
                let a2 = (mix * self.params[FEEDBACK] as f32).clamp(0.0, 1.0);
                let y = if self.ping_pong() {
                    centre + half * a2
                } else {
                    centre - half * a2
                };
                Point::new(self.x_for(r, t2), y)
            }
        }
    }

    fn handle_at(&self, size: Size, p: Point) -> Option<Handle> {
        [Handle::Feedback, Handle::Time].into_iter().find(|h| {
            !(*h == Handle::Time && self.params[SYNC] >= 0.5) && {
                let c = self.handle_pos(size, *h);
                ((c.x - p.x).powi(2) + (c.y - p.y).powi(2)).sqrt() <= GRAB_R
            }
        })
    }

    fn param(h: Handle) -> usize {
        match h {
            Handle::Time => TIME,
            Handle::Feedback => FEEDBACK,
        }
    }

    fn drag_value(&self, size: Size, h: Handle, p: Point) -> f64 {
        let r = Self::interior(size);
        match h {
            Handle::Time => f64::from(((p.x - r.x) / r.w.max(1.0) * self.span_ms()).max(1.0)),
            Handle::Feedback => {
                let half = (r.h / 2.0).max(1.0);
                let rel = (p.y - (r.y + r.h / 2.0)).abs() / half;
                let wet = (self.params[MIX] as f32).max(0.05);
                f64::from((rel / wet).clamp(0.0, 0.95))
            }
        }
    }
}

impl Picture for PatternView {
    fn new(device: &EditorContext) -> Self {
        Self {
            params: crate::gate::values_of(device),
            ms: 0.0,
            bpm: 120.0,
            known: true,
            hovered: None,
            dragging: None,
            texts: Vec::new(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        let meters = (
            device.meter(MS_SLOT),
            device.meter(BPM_SLOT),
            device.meter(KNOWN_SLOT) > 0.5 || device.sample_rate().is_none(),
        );
        if now != self.params || meters != (self.ms, self.bpm, self.known) {
            self.params = now;
            (self.ms, self.bpm, self.known) = meters;
            ctx.request_layout();
            ctx.request_paint();
        }
    }
}

impl Widget for PatternView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                if let Some(h) = self.handle_at(size, p) {
                    self.dragging = Some(h);
                    ctx.capture_pointer();
                    ctx.submit(PictureEdit::Begin(Self::param(h)));
                    ctx.set_handled();
                    ctx.request_paint();
                }
            }
            PointerKind::Move => {
                if let Some(h) = self.dragging {
                    ctx.submit(PictureEdit::Set(
                        Self::param(h),
                        self.drag_value(size, h, p),
                    ));
                    ctx.set_handled();
                } else {
                    let h = self.handle_at(size, p);
                    if h != self.hovered {
                        self.hovered = h;
                        ctx.set_cursor(match h {
                            Some(Handle::Time) => Some(CursorIcon::EwResize),
                            Some(Handle::Feedback) => Some(CursorIcon::NsResize),
                            None => None,
                        });
                        ctx.request_paint();
                    }
                }
            }
            PointerKind::Up(PointerButton::Primary) => {
                if let Some(h) = self.dragging.take() {
                    ctx.release_pointer();
                    ctx.submit(PictureEdit::End(Self::param(h)));
                    ctx.set_handled();
                    ctx.request_paint();
                }
            }
            _ => {}
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        let synced = self.params[SYNC] >= 0.5;
        let mut readout = ms_label(f64::from(self.left_ms()));
        if synced {
            readout += &format!("  {}", DIVISIONS[(self.params[DIV] as usize).min(5)]);
            let m = self.params[DMOD] as usize;
            if m > 0 {
                readout += &format!(" {}", MODIFIERS[m.min(2)].to_lowercase());
            }
            readout += &if self.known {
                format!("  @ {:.1} BPM", self.bpm)
            } else {
                "  (no host tempo - assuming 120)".to_owned()
            };
        }
        let tail = tail_ms(self.left_ms(), &self.params);
        readout += &format!("   tail {}", ms_label(tail));
        let colour = if synced && !self.known {
            ARM_ORANGE
        } else {
            pal.text
        };
        self.texts = vec![
            bold_text_in(ctx, &readout, 10.0, colour),
            bold_text_in(ctx, "L", 9.0, pal.text_dim),
            bold_text_in(ctx, "R", 9.0, pal.text_dim),
            text_in(
                ctx,
                &format!("{} ms", self.span_ms().round()),
                9.0,
                pal.text_dim,
            ),
        ];
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let area = Rect::new(0.0, 0.0, size.w, size.h);
        let r = Self::interior(size);
        ctx.fill(area, pal.well);
        let span = self.span_ms();
        let step = nice_step(span);
        let mut t = step;
        while t <= span {
            let x = self.x_for(r, t).floor();
            ctx.fill(Rect::new(x, area.y, 1.0, area.h), pal.divider);
            t += step;
        }
        let (centre, half) = (r.y + r.h / 2.0, r.h / 2.0);
        ctx.fill(
            Rect::new(area.x, centre.floor(), area.w, 1.0),
            pal.faint.with_alpha(153),
        );
        let lc = self.params[LOW_CUT] as f32;
        let hc = self.params[HIGH_CUT] as f32;
        let filtered = ((lc - 20.0) / 900.0 + (19_500.0 - hc) / 14_000.0).clamp(0.0, 1.0);
        let warm = mix_colour(ACCENT_LIGHT, ARM_ORANGE, filtered * 0.7);
        for (left, faint) in [(false, true), (true, false)] {
            for tap in self.taps(left) {
                let x = self.x_for(r, tap.ms);
                let h = half * tap.amp.clamp(0.0, 1.0);
                let bar = if tap.right {
                    Rect::new(x - 1.5, centre, 3.0, h)
                } else {
                    Rect::new(x - 1.5, centre - h, 3.0, h)
                };
                let c = if tap.right { pal.marker } else { warm };
                ctx.fill(bar, c.with_alpha(if faint { 71 } else { 230 }));
            }
        }
        for h in [Handle::Time, Handle::Feedback] {
            if h == Handle::Time && self.params[SYNC] >= 0.5 {
                continue;
            }
            let active = self.hovered == Some(h) || self.dragging == Some(h);
            handle(ctx, self.handle_pos(size, h), active, pal.accent, 5.0);
        }
        ctx.stroke(
            area,
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        if let [readout, l, rr, span_t] = &self.texts[..] {
            ctx.text(readout, Point::new(area.x + 6.0, area.y + 3.0));
            ctx.text(l, Point::new(area.x + 4.0, area.y + 16.0));
            ctx.text(rr, Point::new(area.x + 4.0, area.y + area.h - 14.0));
            ctx.text(
                span_t,
                Point::new(
                    area.x + area.w - 4.0 - span_t.width(),
                    area.y + area.h - 13.0,
                ),
            );
        }
    }
}

/// `a` moved `t` of the way to `b`.
pub fn mix_colour(a: Colour, b: Colour, t: f32) -> Colour {
    let t = t.clamp(0.0, 1.0);
    let ch =
        |x: u8, y: u8| u32::from((f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8);
    Colour::rgba(
        ch(a.r(), b.r()) << 24
            | ch(a.g(), b.g()) << 16
            | ch(a.b(), b.b()) << 8
            | ch(a.alpha(), b.alpha()),
    )
}
