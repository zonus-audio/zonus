//! The routing matrix's look (the C++ `SendMatrixViewPaint.cpp` and `matrixgeom`'s painters, its
//! level area and pan bar made the send list's knobs),
//! turned into a list of steps once per scene: the view lays the texts out when the scene comes and
//! only replays the steps when it paints, so what is drawn is written down in one place.

use zonus_app_core::geometry::Rect as IRect;
use zonus_app_core::send_matrix::{self as sm, cell_buttons};
use zonus_app_core::send_matrix_scene::{Cell, OneSend, ParentCell, RowHead, Scene};
use zonus_ui::{Colour, Point, Rect, Theme, WidgetState};

use crate::colours::{from_argb, with_alpha};
use crate::theme::tokens as t;

/// Where a text sits in its box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Centre,
    Left,
    BottomLeft,
    TopLeft,
    /// Turned to read bottom to top, from the box's bottom, centred across it.
    Upward,
}

/// A text to lay out: what, its size, bold, its ink.
#[derive(Clone, Debug, PartialEq)]
pub struct TextSpec {
    pub text: String,
    pub size: f32,
    pub bold: bool,
    pub ink: Colour,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Fill(Rect, Colour),
    Rounded(Rect, f32, Colour),
    Stroke(Rect, f32, f32, Colour),
    Line(Point, Point, f32, Colour),
    /// A level knob at a share of its travel (0..1).
    LevelKnob(Rect, f32),
    /// A pan knob at -1..1.
    PanKnob(Rect, f32),
    /// `texts[index]` in its box, clipped to it.
    Text(usize, Rect, Align),
}

#[derive(Debug, Default)]
pub struct Steps {
    pub steps: Vec<Step>,
    pub texts: Vec<TextSpec>,
}

fn r(i: IRect) -> Rect {
    Rect::new(i.x as f32, i.y as f32, i.w as f32, i.h as f32)
}

fn reduced(a: Rect, dx: f32, dy: f32) -> Rect {
    Rect::new(
        a.x + dx,
        a.y + dy,
        (a.w - 2.0 * dx).max(0.0),
        (a.h - 2.0 * dy).max(0.0),
    )
}

/// The theme's colours the matrix draws in.
struct Ink {
    lane: Colour,
    divider: Colour,
    secondary: Colour,
    accent: Colour,
    accent_light: Colour,
    text: Colour,
    bright: Colour,
    brighter: Colour,
    badge: Colour,
    mute: Colour,
    remove: Colour,
    lost: Colour,
    lost_ink: Colour,
    /// The read-outs' wells under the knobs.
    well: Colour,
}

impl Ink {
    fn of(theme: &Theme) -> Self {
        let c = |token| theme.colour(token, WidgetState::default());
        Self {
            well: c(zonus_ui::tokens::KNOB_WELL),
            lane: c(t::LANE),
            divider: c(t::DIVIDER),
            secondary: c(t::TEXT_SECONDARY),
            accent: c(t::ACCENT),
            accent_light: c(t::ACCENT_LIGHT),
            text: c(t::TEXT),
            bright: c(t::TEXT_BRIGHT),
            brighter: c(t::TEXT_BRIGHTER),
            badge: c(t::MATRIX_BADGE),
            mute: c(t::SEND_MUTE),
            remove: c(t::RECORD),
            lost: c(t::LOST_CHANNELS),
            lost_ink: c(t::INK_DARK),
        }
    }
}

impl Steps {
    fn text(&mut self, text: &str, size: f32, bold: bool, ink: Colour, at: Rect, align: Align) {
        let spec = TextSpec {
            text: text.to_string(),
            size,
            bold,
            ink,
        };
        let i = match self.texts.iter().position(|s| *s == spec) {
            Some(i) => i,
            None => {
                self.texts.push(spec);
                self.texts.len() - 1
            }
        };
        self.steps.push(Step::Text(i, at, align));
    }

    fn push(&mut self, s: Step) {
        self.steps.push(s);
    }
}

/// The steps that draw `scene` `w` by `h` in `theme`'s colours.
pub fn steps(theme: &Theme, scene: &Scene, w: f32, h: f32) -> Steps {
    let ink = Ink::of(theme);
    let mut s = Steps::default();
    s.push(Step::Fill(Rect::new(0.0, 0.0, w, h), ink.lane));
    headers(&mut s, &ink, scene, w, h);
    for (rect, head) in &scene.rows {
        row_head(&mut s, &ink, r(*rect), head, w);
    }
    for (rect, cell) in &scene.cells {
        let a = r(*rect);
        match cell {
            Cell::Parent(p) => parent(&mut s, &ink, a, p),
            Cell::Blocked => s.push(Step::Fill(a, ink.divider)),
            Cell::Empty => {
                s.push(Step::Stroke(a, 0.0, 1.0, with_alpha(ink.divider, 0.5)));
                s.text(
                    "+",
                    13.0,
                    false,
                    with_alpha(ink.secondary, 0.4),
                    a,
                    Align::Centre,
                );
            }
            Cell::One(one) => send(&mut s, &ink, *rect, one),
            Cell::Several { title, badges } => several(&mut s, &ink, a, title, badges),
        }
    }
    s
}

fn headers(s: &mut Steps, ink: &Ink, scene: &Scene, w: f32, h: f32) {
    let top = sm::COL_HEADER_H as f32;
    s.text(
        "source \u{2192} destination",
        10.0,
        false,
        ink.secondary,
        Rect::new(4.0, top - 18.0, sm::ROW_HEADER_W as f32 - 8.0, 14.0),
        Align::BottomLeft,
    );
    if let Some((x, cw)) = scene.parent {
        let a = Rect::new(x as f32, top - 20.0, cw as f32, 16.0);
        s.text("parent", 11.0, false, ink.accent, a, Align::Centre);
    }
    if let Some(x) = scene.hardware_x {
        // One caption over the whole group of output columns, and a line before them.
        let x = x as f32;
        let a = Rect::new(x, 2.0, (w - x).max(0.0), 12.0);
        s.text("hardware outputs", 10.0, false, ink.accent, a, Align::Left);
        let line = x - (sm::HARDWARE_GAP / 2) as f32;
        s.push(Step::Fill(
            Rect::new(line, 16.0, 1.0, (h - 16.0).max(0.0)),
            ink.accent,
        ));
    }
    // The names upright over their columns, reading bottom to top from 3 px above the grid (C++
    // `paintHeaders`' rotation(-halfPi)).
    for c in &scene.columns {
        let colour = if c.hardware {
            ink.accent_light
        } else {
            ink.bright
        };
        let a = Rect::new(c.x as f32, 17.0, c.w as f32, top - 20.0);
        s.text(&c.text, 11.0, false, colour, a, Align::Upward);
    }
}

fn row_head(s: &mut Steps, ink: &Ink, a: Rect, head: &RowHead, w: f32) {
    match head {
        RowHead::Group { label, colour } => {
            // A channel group under its track: indented, in the track's colour.
            let bar = Rect::new(a.x + 18.0, a.y + 6.0, 2.0, (a.h - 12.0).max(0.0));
            s.push(Step::Fill(bar, with_alpha(from_argb(*colour), 0.7)));
            let at = Rect::new(a.x + 26.0, a.y, (a.w - 26.0).max(0.0), a.h);
            s.text(label, 11.0, false, ink.secondary, at, Align::Left);
        }
        RowHead::Track {
            name,
            colour,
            channels,
            fold,
            lost,
        } => {
            s.push(Step::Fill(Rect::new(a.x, a.y, w, 1.0), ink.divider));
            s.push(Step::Fill(
                Rect::new(a.x, a.y, 4.0, a.h),
                from_argb(*colour),
            ));
            let mut x = a.x + 8.0;
            if let Some(open) = fold {
                let glyph = if *open { "\u{25be}" } else { "\u{25b8}" };
                let at = Rect::new(x, a.y, 12.0, a.h);
                s.text(glyph, 12.0, false, ink.accent, at, Align::Centre);
            }
            x += 14.0;
            let rest = (a.right() - x).max(0.0);
            let top_h = (a.h / 2.0).floor() + 4.0;
            let top = Rect::new(x, a.y, rest, top_h);
            s.text(name, 12.0, false, ink.text, top, Align::BottomLeft);
            let bottom = Rect::new(x, a.y + top_h + 2.0, 38.0, (a.h - top_h - 2.0).max(0.0));
            s.text(channels, 10.0, false, ink.secondary, bottom, Align::TopLeft);
            // Channels that do not arrive: an orange pill beside the width (C++ `lostChannels`).
            if let Some(n) = lost {
                let pill = Rect::new(x + 38.0, a.y + top_h + 2.0, 38.0, 13.0);
                s.push(Step::Rounded(pill, 3.0, ink.lost));
                s.text(n, 10.0, false, ink.lost_ink, pill, Align::Centre);
            }
        }
    }
}

fn parent(s: &mut Steps, ink: &Ink, a: Rect, p: &ParentCell) {
    s.push(Step::Stroke(a, 0.0, 1.0, with_alpha(ink.divider, 0.5)));
    match p {
        ParentCell::Here(label) => {
            // What the feed carries, where this row says it comes from.
            let b = reduced(a, 4.0, 14.0);
            s.push(Step::Rounded(b, 3.0, with_alpha(ink.accent, 0.18)));
            s.push(Step::Stroke(b, 3.0, 1.0, ink.accent));
            s.text(label, 10.0, false, ink.brighter, b, Align::Centre);
        }
        ParentCell::Off => {
            // A hollow dot: click to turn the feed on.
            let d = 10.0;
            let (cx, cy) = ((a.x + a.w / 2.0).floor(), (a.y + a.h / 2.0).floor());
            let dot = Rect::new(cx - d / 2.0, cy - d / 2.0, d, d);
            s.push(Step::Stroke(dot, d / 2.0, 1.5, ink.secondary));
        }
        ParentCell::Take => {
            s.text(
                "+",
                13.0,
                false,
                with_alpha(ink.secondary, 0.4),
                a,
                Align::Centre,
            );
        }
    }
}

/// A read-out's well in its label's box: 2 px in from either side, 14 px high, centred.
fn well(label: Rect) -> Rect {
    let h = label.h.min(14.0);
    Rect::new(
        label.x + 2.0,
        label.y + ((label.h - h) / 2.0).round(),
        (label.w - 4.0).max(0.0),
        h,
    )
}

fn send(s: &mut Steps, ink: &Ink, cell: IRect, one: &OneSend) {
    let b = cell_buttons(cell);
    // Its channels across the top: "3/4→1/2".
    s.push(Step::Fill(r(b.badge), ink.badge));
    let badge_ink = if one.routed {
        ink.accent_light
    } else {
        ink.secondary
    };
    s.text(
        &one.badge,
        10.0,
        false,
        badge_ink,
        r(b.badge),
        Align::Centre,
    );
    // The level and pan knobs (the send list's), their read-outs in wells under them; a muted
    // send's dB dim.
    s.push(Step::LevelKnob(r(b.level), one.level));
    s.push(Step::PanKnob(r(b.pan), one.pan));
    for label in [b.level_label, b.pan_label] {
        s.push(Step::Rounded(well(r(label)), 3.0, ink.well));
    }
    let db_ink = if one.mute {
        ink.secondary
    } else {
        ink.brighter
    };
    s.text(
        &one.db,
        10.0,
        false,
        db_ink,
        r(b.level_label),
        Align::Centre,
    );
    s.text(
        &one.pan_text,
        10.0,
        false,
        ink.secondary,
        r(b.pan_label),
        Align::Centre,
    );
    let tap = r(b.tap);
    button(s, ink, tap, one.tap != 0, ButtonKind::Tap);
    tap_icon(
        s,
        reduced(tap, 1.0, 1.0),
        one.tap,
        lit_ink(ink, one.tap != 0),
    );
    button(s, ink, r(b.mute), one.mute, ButtonKind::Mute);
    let m_ink = lit_ink(ink, one.mute);
    s.text("M", 9.5, true, m_ink, r(b.mute), Align::Centre);
    button(s, ink, r(b.phase), one.phase, ButtonKind::Phase);
    let p_ink = lit_ink(ink, one.phase);
    s.text("\u{d8}", 10.0, true, p_ink, r(b.phase), Align::Centre);
    let remove = r(b.remove);
    button(s, ink, remove, false, ButtonKind::Remove);
    x_icon(s, reduced(remove, 1.0, 1.0), ink.remove);
}

fn lit_ink(ink: &Ink, on: bool) -> Colour {
    if on { ink.brighter } else { ink.secondary }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonKind {
    Tap,
    Mute,
    Phase,
    Remove,
}

/// A mini-button's pad, tinted by its state.
fn button(s: &mut Steps, ink: &Ink, a: Rect, on: bool, kind: ButtonKind) {
    let f = reduced(a, 1.0, 1.0);
    let bg = match kind {
        ButtonKind::Mute if on => ink.mute,
        ButtonKind::Phase if on => ink.accent,
        ButtonKind::Tap if on => with_alpha(ink.accent, 0.5),
        _ => with_alpha(ink.divider, 0.55),
    };
    s.push(Step::Rounded(f, 2.0, bg));
    s.push(Step::Stroke(f, 2.0, 0.5, ink.divider));
}

/// A fader whose knob shows the tap: bottom post-fader, middle pre-fader, top pre-FX.
fn tap_icon(s: &mut Steps, a: Rect, tap: i32, c: Colour) {
    let cx = a.x + a.w / 2.0;
    s.push(Step::Line(
        Point::new(cx, a.y + 3.0),
        Point::new(cx, a.bottom() - 3.0),
        1.1,
        c,
    ));
    let (kw, kh) = (7.0, 2.6);
    let ky = match tap {
        2 => a.y + 3.5,
        1 => a.y + a.h / 2.0 - kh / 2.0,
        _ => a.bottom() - 3.5 - kh,
    };
    s.push(Step::Fill(Rect::new(cx - kw / 2.0, ky, kw, kh), c));
}

fn x_icon(s: &mut Steps, a: Rect, c: Colour) {
    let b = reduced(a, a.w * 0.30, a.h * 0.28);
    let (l, t, rr, bt) = (b.x, b.y, b.right(), b.bottom());
    s.push(Step::Line(Point::new(l, t), Point::new(rr, bt), 1.4, c));
    s.push(Step::Line(Point::new(l, bt), Point::new(rr, t), 1.4, c));
}

fn several(s: &mut Steps, ink: &Ink, a: Rect, title: &str, badges: &[String]) {
    // Several sends from this row's channels to one place: how many, and what each takes.
    s.push(Step::Fill(a, with_alpha(ink.accent, 0.14)));
    s.push(Step::Stroke(a, 0.0, 1.0, with_alpha(ink.accent, 0.6)));
    let mut area = reduced(a, 3.0, 3.0);
    let head = Rect::new(area.x, area.y, area.w, 14.0);
    s.text(title, 11.0, false, ink.brighter, head, Align::Centre);
    area = Rect::new(area.x, area.y + 14.0, area.w, (area.h - 14.0).max(0.0));
    for b in badges {
        if area.h < 11.0 {
            break;
        }
        let line = Rect::new(area.x, area.y, area.w, 11.0);
        s.text(b, 9.5, false, ink.accent_light, line, Align::Centre);
        area = Rect::new(area.x, area.y + 11.0, area.w, area.h - 11.0);
    }
}
