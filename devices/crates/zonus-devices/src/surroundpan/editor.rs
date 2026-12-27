//! The Surround Pan's editor (C++ `SurroundPanView`): the room from
//! above with the loudspeakers and a puck per input to drag, the room from the side to lift the
//! selected puck between the layers, the selected input's numbers and where it is heard, and a meter
//! per output channel. Layout, Inputs and Link across the top with what the track gives the layout;
//! the LFE cut and the distance law under the picture; SPREAD, CENTER and LFE along the bottom.
//!
//! Every drag is written as the parameters themselves, through [`super::moves`], with the gesture of
//! every parameter it can touch open for the whole drag, so the host's undo takes a drag back as one
//! step however many pucks Link moved.
//!
//! One difference from the C++: its input panel types X, Y and Height into a box on a click, moved
//! by the same rules as a drag. Here they are three knobs after the room-wide ones, following the
//! selected input as the crossover's LEVEL and PAN follow its half; a knob moves its own input only.
//!
//! The meters are the device's peaks per loudspeaker since the editor last read them, read 30 times
//! a second (then cleared, [`READ_SIGNAL`]) and let fall by 0.85 a read, as the C++ timer does.

use std::time::{Duration, Instant};

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{
    EventCtx, Knob, LayoutCtx, PaintCtx, Point, PointerButton, PointerEvent, PointerKind, Rect,
    Size, TextLayout, Ui, Widget, WidgetCtx,
};

use super::moves::{self, LinkMode, Pucks};
use super::panner::{self, Layout as SpeakerLayout, MAX_SPEAKERS};
use super::{
    CENTER, DISTANCE, DISTANCE_LABELS, INPUTS, LAYOUT, LFE, LFE_CUT, LFE_CUT_LABELS, LINK,
    LINK_LABELS, MAX_INPUTS, PEAK_SLOTS, READ_SIGNAL, SPREAD, WIDTH_SLOT, in_h, in_x, in_y,
};
use crate::editor_kit::{KitApp, KitEditor, KnobItem, Layout, Picture, PictureEdit, TopItem};

#[path = "paint.rs"]
mod paint;

/// How near a press has to be to take a puck.
const PUCK_HIT: f32 = 13.0;
pub const PUCK_RADIUS: f32 = 10.0;
/// The meters' read, 30 times a second.
const TICK: Duration = Duration::from_millis(33);

const INPUT_LABELS: [&str; MAX_INPUTS] = ["1", "2", "3", "4", "5", "6", "7", "8"];

/// The knobs that follow the selected input, their place in the bottom row.
const X_KNOB: usize = 3;

pub fn spread_label(v: f64) -> String {
    format!("{}\u{b0}", v.round())
}

pub fn lfe_label(v: f64) -> String {
    if v <= -59.95 {
        "off".into()
    } else {
        crate::compressor::editor::db_label(v)
    }
}

fn axis_label(v: f64) -> String {
    format!("{v:.2}")
}

fn height_label(v: f64) -> String {
    format!("{}%", (v * 100.0).round())
}

const fn knob(index: usize, caption: &'static str, format: fn(f64) -> String) -> KnobItem {
    KnobItem {
        index,
        caption,
        format,
        bipolar: false,
    }
}

static LAYOUT_SPEC: Layout = Layout {
    size: (700, 580),
    top: &[
        TopItem::Label {
            text: "Layout",
            width: 46.0,
        },
        TopItem::Combo {
            index: LAYOUT,
            labels: &panner::LAYOUT_NAMES,
            width: 84.0,
            tooltip: "The loudspeakers the track feeds",
        },
        TopItem::Gap(16.0),
        TopItem::Label {
            text: "Inputs",
            width: 42.0,
        },
        TopItem::Combo {
            index: INPUTS,
            labels: &INPUT_LABELS,
            width: 54.0,
            tooltip: "How many of the track's channels are sources",
        },
        TopItem::Gap(16.0),
        TopItem::Label {
            text: "Link",
            width: 32.0,
        },
        TopItem::Combo {
            index: LINK,
            labels: &LINK_LABELS,
            width: 90.0,
            tooltip: "Drag one puck alone, all together (Link), or with its pair mirrored (Mirror)",
        },
        TopItem::Gap(12.0),
        TopItem::Readout,
    ],
    controls: &[
        TopItem::Label {
            text: "LFE cut",
            width: 56.0,
        },
        TopItem::Combo {
            index: LFE_CUT,
            labels: &LFE_CUT_LABELS,
            width: 86.0,
            tooltip: "The low-pass on the LFE send",
        },
        TopItem::Gap(16.0),
        TopItem::Label {
            text: "Distance",
            width: 56.0,
        },
        TopItem::Combo {
            index: DISTANCE,
            labels: &DISTANCE_LABELS,
            width: 96.0,
            tooltip: "How a puck's distance from the wall spreads it over the room",
        },
    ],
    controls_right: false,
    knobs: &[
        knob(SPREAD, "SPREAD", spread_label),
        knob(CENTER, "CENTER", crate::editor_kit::percent_of),
        knob(LFE, "LFE", lfe_label),
        knob(in_x(0), "X", axis_label),
        knob(in_y(0), "Y", axis_label),
        knob(in_h(0), "HEIGHT", height_label),
    ],
    upper_knobs: &[],
    knob_inset: 3.0,
    margin: 10.0,
    meters: MAX_SPEAKERS + 1,
};

pub static EDITOR: KitEditor<RoomView> = KitEditor {
    layout: &LAYOUT_SPEC,
    hook: Some(after_update),
};

/// The bus's width as the device last saw it: 6 (the width it is made with) before it has run.
pub fn bus_width(device: &EditorContext) -> usize {
    match device.meter(WIDTH_SLOT) {
        w if w >= 1.0 => w as usize,
        _ => 6,
    }
}

/// The header's account of the track: "track 6 ch · out 1–6", or what is missing; and whether it
/// is missing something.
pub fn status_text(layout: SpeakerLayout, width: usize) -> (String, bool) {
    let info = layout.info();
    let n = info.num_speakers();
    if width < n {
        (
            format!("{} needs {n} channels, the track has {width}", info.name),
            true,
        )
    } else {
        (format!("track {width} ch \u{b7} out 1\u{2013}{n}"), false)
    }
}

/// What the Distance switch says its choice does.
pub fn distance_text(focused: bool) -> &'static str {
    if focused {
        "Near the wall a point; the room fills in towards the middle."
    } else {
        "The room fills in step by step with the distance from the wall."
    }
}

/// X, Y and HEIGHT follow the selected input; the header says what the track gives the layout.
fn after_update(app: &mut KitApp<RoomView>, ui: &mut Ui) {
    let Some(probe) = app.probe() else { return };
    let selected = ui
        .widget::<RoomView>(probe.picture)
        .map_or(0, RoomView::selected);
    for (k, index) in [
        (X_KNOB, in_x(selected)),
        (X_KNOB + 1, in_y(selected)),
        (X_KNOB + 2, in_h(selected)),
    ] {
        let Some(bound) = app.knobs.get_mut(k) else {
            continue;
        };
        if bound.index != index {
            bound.index = index;
            let value = app.context.value(index);
            bound.shown = value;
            let name = app.context.params()[index].name;
            ui.with_widget::<Knob, _>(bound.id, |w, ctx| {
                w.set_value(ctx, value);
                w.set_tooltip(ctx, name);
            });
        }
    }
    let (text, short) = status_text(
        super::layout_of(&[app.context.value(LAYOUT)]),
        bus_width(&app.context),
    );
    app.set_readout(ui, &text, short);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Area {
    Room,
    Side,
}

/// The picture's panels, in its own coordinates.
#[derive(Clone, Copy, Debug)]
pub struct Areas {
    pub room: Rect,
    pub side: Rect,
    pub input: Rect,
    pub meters: Rect,
}

/// The room, the side view, the input panel and the meters.
pub struct RoomView {
    params: Vec<f64>,
    selected: usize,
    drag: Option<Area>,
    /// Puck centre minus where it was taken: no jump, the puck keeps where it was held.
    grab: Point,
    open: Vec<usize>,
    /// The meters, as drawn.
    levels: [f32; MAX_SPEAKERS],
    last_tick: Option<Instant>,
    texts: paint::Texts,
}

impl RoomView {
    pub fn areas(size: Size) -> Areas {
        let room_w = (size.w / 2.0).min(size.h).floor();
        let room = Rect::new(0.0, 0.0, room_w, size.h);
        let x = room_w + 10.0;
        let w = (size.w - x).max(1.0);
        let side_h = (size.h * 0.36).max(120.0).min(size.h);
        let side = Rect::new(x, 0.0, w, side_h);
        let meters_h = (size.h * 0.24).clamp(60.0, 96.0);
        let meters = Rect::new(x, size.h - meters_h, w, meters_h);
        let input_y = side_h + 8.0;
        let input = Rect::new(x, input_y, w, (meters.y - 8.0 - input_y).max(1.0));
        Areas {
            room,
            side,
            input,
            meters,
        }
    }

    /// The room, -1..1 on both axes.
    pub fn room_square(room: Rect) -> Rect {
        let a = Rect::new(room.x + 14.0, room.y + 24.0, room.w - 28.0, room.h - 48.0);
        let side = a.w.min(a.h).max(1.0);
        Rect::new(
            a.x + (a.w - side) / 2.0,
            a.y + (a.h - side) / 2.0,
            side,
            side,
        )
    }

    /// Front..back across, ear..top up.
    pub fn side_lane(side: Rect) -> Rect {
        Rect::new(
            side.x + 26.0,
            side.y + 30.0,
            (side.w - 60.0).max(1.0),
            (side.h - 56.0).max(1.0),
        )
    }

    pub fn room_to_screen(sq: Rect, x: f32, y: f32) -> Point {
        Point::new(
            sq.x + sq.w / 2.0 + x * sq.w * 0.5,
            sq.y + sq.h / 2.0 - y * sq.h * 0.5,
        )
    }

    fn screen_to_room(sq: Rect, p: Point) -> (f32, f32) {
        (
            (p.x - (sq.x + sq.w / 2.0)) / (sq.w * 0.5),
            ((sq.y + sq.h / 2.0) - p.y) / (sq.h * 0.5),
        )
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn levels(&self) -> &[f32; MAX_SPEAKERS] {
        &self.levels
    }

    fn speakers(&self) -> SpeakerLayout {
        super::layout_of(&self.params)
    }

    fn count(&self) -> usize {
        super::inputs_of(&self.params)
    }

    fn link(&self) -> LinkMode {
        LinkMode::of(self.params[LINK].round() as i32)
    }

    pub fn pucks(&self) -> Pucks {
        std::array::from_fn(|i| moves::Puck {
            x: self.params[in_x(i)] as f32,
            y: self.params[in_y(i)] as f32,
            h: self.params[in_h(i)] as f32,
        })
    }

    /// Where input `i`'s puck is drawn in the top view, in the picture.
    pub fn puck_in_room(&self, size: Size, i: usize) -> Point {
        let p = self.pucks()[i.min(MAX_INPUTS - 1)];
        Self::room_to_screen(Self::room_square(Self::areas(size).room), p.x, p.y)
    }

    /// And in the side view.
    pub fn puck_in_side(&self, size: Size, i: usize) -> Point {
        let p = self.pucks()[i.min(MAX_INPUTS - 1)];
        let lane = Self::side_lane(Self::areas(size).side);
        Point::new(
            lane.x + (1.0 - p.y) * 0.5 * lane.w,
            lane.y + lane.h - p.h * lane.h,
        )
    }

    fn puck_at(&self, size: Size, p: Point, side: bool) -> Option<usize> {
        let count = self.count();
        let at = |i: usize| {
            let c = if side {
                self.puck_in_side(size, i)
            } else {
                self.puck_in_room(size, i)
            };
            ((c.x - p.x).powi(2) + (c.y - p.y).powi(2)).sqrt() <= PUCK_HIT
        };
        // The selected one is drawn on top, so it is taken first.
        if self.selected < count && at(self.selected) {
            return Some(self.selected);
        }
        (0..count).rev().find(|&i| at(i))
    }

    /// The parameters a drag of puck `i` can move: its own, its partner's under Mirror, every
    /// puck's under Link. `height` picks h over x and y.
    fn touched(&self, i: usize, height: bool) -> Vec<usize> {
        let count = self.count();
        let of = |k: usize| -> Vec<usize> {
            if height {
                vec![in_h(k)]
            } else {
                vec![in_x(k), in_y(k)]
            }
        };
        match self.link() {
            LinkMode::Link => (0..count).flat_map(of).collect(),
            LinkMode::Mirror => {
                let mut v = of(i);
                if let Some(p) = moves::partner_of(i, count) {
                    v.extend(of(p));
                }
                v
            }
            LinkMode::Off => of(i),
        }
    }

    /// `to` written where it differs from what is there: the parameters of the pucks that moved.
    fn write(&mut self, ctx: &mut EventCtx, to: &Pucks) {
        let from = self.pucks();
        for i in 0..MAX_INPUTS {
            for (index, a, b) in [
                (in_x(i), from[i].x, to[i].x),
                (in_y(i), from[i].y, to[i].y),
                (in_h(i), from[i].h, to[i].h),
            ] {
                if (a - b).abs() > 1.0e-6 {
                    let v = f64::from(b);
                    ctx.submit(PictureEdit::Set(index, v));
                    // As the device will hold it, so the next move of this drag starts from it.
                    self.params[index] = v as f32 as f64;
                }
            }
        }
    }

    fn end_gestures(&mut self, ctx: &mut EventCtx) {
        for index in self.open.drain(..) {
            ctx.submit(PictureEdit::End(index));
        }
    }

    fn drag_to(&mut self, ctx: &mut EventCtx, size: Size, at: Point) {
        let p = Point::new(at.x + self.grab.x, at.y + self.grab.y);
        let (count, selected, mode) = (self.count(), self.selected, self.link());
        let to = match self.drag {
            Some(Area::Room) => {
                let sq = Self::room_square(Self::areas(size).room);
                let (x, y) = Self::screen_to_room(sq, p);
                moves::drag(self.pucks(), count, selected, x, y, mode)
            }
            Some(Area::Side) => {
                let lane = Self::side_lane(Self::areas(size).side);
                let h = (lane.y + lane.h - p.y) / lane.h;
                moves::lift(self.pucks(), count, selected, h, mode)
            }
            None => return,
        };
        self.write(ctx, &to);
        ctx.request_layout();
        ctx.request_paint();
    }

    /// One read of the device's meters, as the C++ timer reads them 30 times a second.
    fn read_meters(&mut self, device: &EditorContext) -> bool {
        let n = self.speakers().info().num_speakers();
        let mut moving = false;
        for s in 0..MAX_SPEAKERS {
            let peak = if s < n {
                device.meter(PEAK_SLOTS + s)
            } else {
                0.0
            };
            let l = &mut self.levels[s];
            let next = peak.max(*l * 0.85); // a fall a meter can be read by
            moving |= next > 1.0e-4 || *l > 1.0e-4;
            *l = if next > 1.0e-4 { next } else { 0.0 };
        }
        device.signal(READ_SIGNAL);
        moving
    }
}

impl Picture for RoomView {
    fn new(device: &EditorContext) -> Self {
        Self {
            params: crate::gate::values_of(device),
            selected: 0,
            drag: None,
            grab: Point::new(0.0, 0.0),
            open: Vec::new(),
            levels: [0.0; MAX_SPEAKERS],
            last_tick: None,
            texts: paint::Texts::default(),
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        if now != self.params && self.drag.is_none() {
            self.params = now;
            self.selected = self.selected.min(self.count() - 1);
            ctx.request_layout();
            ctx.request_paint();
        }
        let t = ctx.now();
        let last = *self.last_tick.get_or_insert(t);
        if t.saturating_duration_since(last) >= TICK {
            self.last_tick = Some(t);
            if self.read_meters(device) {
                ctx.request_paint();
            }
        }
    }

    fn busy(&self) -> bool {
        // The meters fall while something was heard; in silence they hold still.
        self.levels.iter().any(|&l| l > 0.0)
    }
}

impl Widget for RoomView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        let areas = Self::areas(size);
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                let has_top = self.speakers().info().has_top();
                let taken = if areas.room.contains(p) {
                    self.puck_at(size, p, false).map(|i| (i, Area::Room))
                } else if areas.side.contains(p) && has_top {
                    self.puck_at(size, p, true).map(|i| (i, Area::Side))
                } else {
                    None
                };
                let Some((i, area)) = taken else { return };
                self.selected = i;
                let c = match area {
                    Area::Room => self.puck_in_room(size, i),
                    Area::Side => self.puck_in_side(size, i),
                };
                self.grab = Point::new(c.x - p.x, c.y - p.y);
                self.drag = Some(area);
                // Every gesture opens before any value moves and closes after the last: the host
                // groups the edits of one gesture, and a drag that moved eight pucks is one step.
                self.end_gestures(ctx);
                self.open = self.touched(i, area == Area::Side);
                for &index in &self.open {
                    ctx.submit(PictureEdit::Begin(index));
                }
                ctx.capture_pointer();
                ctx.set_handled();
                ctx.request_layout();
                ctx.request_paint();
            }
            PointerKind::Move => {
                if self.drag.is_some() {
                    self.drag_to(ctx, size, p);
                    ctx.set_handled();
                }
            }
            PointerKind::Up(PointerButton::Primary) => {
                if self.drag.take().is_some() {
                    self.end_gestures(ctx);
                    ctx.release_pointer();
                    ctx.set_handled();
                    ctx.request_paint();
                }
            }
            _ => {}
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        self.texts = paint::Texts::build(self, ctx);
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        paint::paint(self, ctx);
    }
}

/// The texts the paint needs, made where text is laid out.
fn label(ctx: &mut LayoutCtx, text: &str, size: f32, colour: zonus_ui::Colour) -> TextLayout {
    text_in(ctx, text, size, colour)
}

fn bold(ctx: &mut LayoutCtx, text: &str, size: f32, colour: zonus_ui::Colour) -> TextLayout {
    bold_text_in(ctx, text, size, colour)
}

fn palette(ctx: &LayoutCtx) -> Palette {
    Palette::of(ctx.theme())
}
