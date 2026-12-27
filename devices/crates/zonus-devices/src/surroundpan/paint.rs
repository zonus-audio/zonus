//! The Surround Pan's editor: the painting (C++ `SurroundPanViewPaint.cpp`). The state and the mouse
//! are in `editor.rs`.

use zonus_device_ui::parts::Palette;
use zonus_ui::{Border, Colour, LayoutCtx, PaintCtx, Point, Rect, TextLayout};

use super::super::DISTANCE;
use super::super::moves::LinkMode;
use super::super::panner::{self, MAX_SPEAKERS};
use super::{PUCK_RADIUS, RoomView, bold, distance_text, label, palette};
use crate::compressor::gain_to_db;

/// A value with a real minus.
fn signed(v: f32, decimals: usize) -> String {
    format!("{v:.decimals$}").replace('-', "\u{2212}")
}

/// Every text the paint draws, made at layout.
#[derive(Default)]
pub struct Texts {
    titles: Vec<TextLayout>,
    /// front (room); front, back, ear, top (side).
    room_front: Option<TextLayout>,
    side_words: Vec<TextLayout>,
    caption: Option<TextLayout>,
    no_top: Option<TextLayout>,
    /// Per loudspeaker: lit, unlit (the room); the meter's caption.
    speakers: Vec<(TextLayout, TextLayout, TextLayout)>,
    /// Per puck: selected, unselected, faint (the side view's others).
    numbers: Vec<(TextLayout, TextLayout, TextLayout)>,
    /// X, Y, Height: the name, the value.
    values: Vec<(TextLayout, TextLayout)>,
    heard_title: Option<TextLayout>,
    /// Where the selected input is heard, loudest first: the speaker, its gain, its name, its dB.
    heard: Vec<(usize, f32, TextLayout, TextLayout)>,
    out: Option<TextLayout>,
    distance: Option<TextLayout>,
}

impl Texts {
    pub fn build(v: &RoomView, ctx: &mut LayoutCtx) -> Texts {
        let pal = palette(ctx);
        let info = v.speakers().info();
        let i = v.selected.min(v.count() - 1);
        let p = v.pucks()[i];
        let mut t = Texts {
            titles: ["Top", "Side", &format!("Input {}", i + 1)]
                .iter()
                .map(|s| label(ctx, s, 11.0, pal.text_dim))
                .collect(),
            room_front: Some(label(ctx, "front", 10.0, pal.text_dim)),
            side_words: ["front", "back", "ear", "top"]
                .iter()
                .map(|s| label(ctx, s, 10.0, pal.text_dim))
                .collect(),
            caption: Some(label(
                ctx,
                "dashed = height layer \u{b7} size = level",
                9.5,
                pal.text_dim.with_alpha(160),
            )),
            no_top: Some(label(
                ctx,
                &format!("{} has no height layer", info.name),
                11.0,
                pal.text_dim,
            )),
            speakers: info
                .speakers
                .iter()
                .map(|s| {
                    (
                        label(ctx, s.name, 9.5, pal.text),
                        label(ctx, s.name, 9.5, pal.text_dim),
                        label(ctx, s.name, 9.0, pal.text_dim),
                    )
                })
                .collect(),
            numbers: (1..=super::MAX_INPUTS)
                .map(|n| {
                    let s = n.to_string();
                    (
                        bold(ctx, &s, 11.0, pal.panel),
                        bold(ctx, &s, 11.0, pal.text),
                        bold(ctx, &s, 11.0, pal.text_dim),
                    )
                })
                .collect(),
            values: [
                ("X", signed(p.x, 2)),
                ("Y", signed(p.y, 2)),
                ("Height", format!("{} %", (p.h * 100.0).round())),
            ]
            .iter()
            .map(|(n, val)| {
                (
                    label(ctx, n, 11.0, pal.text_dim),
                    label(ctx, val, 11.0, pal.text),
                )
            })
            .collect(),
            heard_title: Some(label(ctx, "Level to each speaker", 11.0, pal.text_dim)),
            heard: Vec::new(),
            out: Some(label(ctx, "Out", 11.0, pal.text_dim)),
            distance: Some(label(
                ctx,
                distance_text(v.params[DISTANCE].round() >= 1.0),
                10.0,
                pal.text_dim,
            )),
        };

        // Where it is heard: the loudspeakers it reaches, loudest first; the numbers the panning
        // law gives, so the panel says why the room lights up the way it does.
        let gains = panner::gains_for(
            v.speakers(),
            super::super::source_of(&v.params, i),
            super::super::settings_of(&v.params),
        );
        let mut order: Vec<usize> = (0..info.num_speakers()).collect();
        order.sort_by(|&a, &b| gains[b].total_cmp(&gains[a]));
        for s in order.into_iter().take(4) {
            if gains[s] < 0.01 {
                break;
            }
            let db = signed(gain_to_db(gains[s], -100.0), 1);
            t.heard.push((
                s,
                gains[s],
                label(ctx, info.speakers[s].name, 10.0, pal.text_dim),
                label(ctx, &format!("{db} dB"), 10.0, pal.text_dim),
            ));
        }
        t
    }
}

fn centred(ctx: &mut PaintCtx, t: &TextLayout, c: Point) {
    ctx.text(
        t,
        Point::new(
            (c.x - t.width() / 2.0).round(),
            (c.y - t.height() / 2.0).round(),
        ),
    );
}

fn disc(c: Point, r: f32) -> Rect {
    Rect::new(c.x - r, c.y - r, 2.0 * r, 2.0 * r)
}

fn ring(ctx: &mut PaintCtx, c: Point, r: f32, width: f32, colour: Colour) {
    ctx.stroke(disc(c, r), r, Border { width, colour });
}

/// A dashed circle: `dash` px drawn, `dash + 1` left.
fn dashed_ring(ctx: &mut PaintCtx, c: Point, r: f32, width: f32, dash: f32, colour: Colour) {
    let around = std::f32::consts::TAU * r;
    let period = 2.0 * dash + 1.0;
    let n = (around / period).floor().max(1.0) as usize;
    let step = std::f32::consts::TAU / n as f32;
    let on = step * dash / period;
    for k in 0..n {
        let a0 = k as f32 * step;
        let pts: Vec<Point> = (0..=3)
            .map(|j| {
                let a = a0 + on * j as f32 / 3.0;
                Point::new(c.x + r * a.cos(), c.y + r * a.sin())
            })
            .collect();
        ctx.polyline(&pts, width, colour);
    }
}

fn dashed_line(ctx: &mut PaintCtx, a: Point, b: Point, on: f32, off: f32, colour: Colour) {
    let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
    if len <= 0.0 {
        return;
    }
    let (ux, uy) = ((b.x - a.x) / len, (b.y - a.y) / len);
    let mut d = 0.0;
    while d < len {
        let e = (d + on).min(len);
        ctx.line(
            Point::new(a.x + ux * d, a.y + uy * d),
            Point::new(a.x + ux * e, a.y + uy * e),
            1.0,
            colour,
        );
        d += on + off;
    }
}

fn frame(ctx: &mut PaintCtx, r: Rect, title: Option<&TextLayout>) {
    let pal = Palette::of(ctx.theme());
    ctx.rounded(r, 6.0, pal.well.with_alpha(140));
    ctx.stroke(
        r,
        6.0,
        Border {
            width: 1.0,
            colour: pal.divider,
        },
    );
    if let Some(t) = title {
        ctx.text(t, Point::new(r.x + 8.0, r.y + 4.0));
    }
}

pub fn paint(v: &RoomView, ctx: &mut PaintCtx) {
    let a = RoomView::areas(ctx.size());
    paint_room(v, ctx, a.room);
    paint_side(v, ctx, a.side);
    paint_input(v, ctx, a.input);
    paint_meters(v, ctx, a.meters);
}

fn paint_room(v: &RoomView, ctx: &mut PaintCtx, room: Rect) {
    let pal = Palette::of(ctx.theme());
    let t = &v.texts;
    frame(ctx, room, t.titles.first());
    let info = v.speakers().info();
    let sq = RoomView::room_square(room);
    let centre = Point::new(sq.x + sq.w / 2.0, sq.y + sq.h / 2.0);
    // Inside the room's front-left corner: above the middle, where the C++ puts it, the centre
    // loudspeaker covers it.
    if let Some(f) = &t.room_front {
        ctx.text(f, Point::new(sq.x + 4.0, sq.y + 3.0));
    }
    ctx.stroke(
        sq,
        0.0,
        Border {
            width: 1.0,
            colour: pal.divider,
        },
    );
    dashed_ring(ctx, centre, sq.w / 2.0, 1.0, 3.0, pal.divider);
    if info.has_top() {
        dashed_ring(ctx, centre, sq.w * 0.3, 1.0, 2.0, pal.divider);
    }

    // The loudspeakers, each as large as what it is being sent: the room shows where the sound is.
    for (s, spk) in info.speakers.iter().enumerate() {
        if spk.layer < 0 {
            continue; // the LFE has no place in the room
        }
        let az = spk.azimuth * std::f32::consts::PI / 180.0;
        let ring_r = if spk.layer == 1 { 0.6 } else { 1.0 };
        let c = RoomView::room_to_screen(sq, -az.sin() * ring_r, az.cos() * ring_r);
        let level = v.levels[s].clamp(0.0, 1.0);
        let r = if spk.layer == 1 { 8.0 } else { 9.0 } + 7.0 * level.sqrt();
        let lit = level > 0.02;
        if spk.layer == 0 {
            ctx.rounded(disc(c, r), r, pal.well);
            if level > 0.0 {
                ctx.rounded(disc(c, r), r, pal.accent.with_alpha((level * 115.0) as u8));
            }
        }
        let edge = if lit {
            pal.accent
        } else {
            pal.faint.with_alpha(178)
        };
        if spk.layer == 1 {
            dashed_ring(ctx, c, r, 1.0, 2.0, edge);
        } else {
            ring(ctx, c, r, 1.2, edge);
        }
        if let Some((on, off, _)) = t.speakers.get(s) {
            centred(ctx, if lit { on } else { off }, c);
        }
    }

    // What moves together: every puck under Link, each pair under Mirror.
    let count = v.count();
    let size = ctx.size();
    let mode = v.link();
    for i in 0..count.saturating_sub(1) {
        let joined = mode == LinkMode::Link || (mode == LinkMode::Mirror && i % 2 == 0);
        if joined {
            dashed_line(
                ctx,
                v.puck_in_room(size, i),
                v.puck_in_room(size, i + 1),
                3.0,
                3.0,
                pal.accent.with_alpha(153),
            );
        }
    }

    // The pucks, the selected one last so it is on top.
    let draw = |ctx: &mut PaintCtx, i: usize| {
        let sel = i == v.selected;
        let c = v.puck_in_room(size, i);
        ctx.rounded(
            disc(c, PUCK_RADIUS),
            PUCK_RADIUS,
            if sel { pal.text } else { pal.panel },
        );
        ring(ctx, c, PUCK_RADIUS, 1.5, pal.text);
        if let Some((s, n, _)) = t.numbers.get(i) {
            centred(ctx, if sel { s } else { n }, c);
        }
    };
    for i in (0..count).filter(|&i| i != v.selected) {
        draw(ctx, i);
    }
    if v.selected < count {
        draw(ctx, v.selected);
    }
    if let Some(c) = &t.caption {
        ctx.text(
            c,
            Point::new(room.x + 8.0, room.y + room.h - 4.0 - c.height()),
        );
    }
}

fn paint_side(v: &RoomView, ctx: &mut PaintCtx, side: Rect) {
    let pal = Palette::of(ctx.theme());
    let t = &v.texts;
    frame(ctx, side, t.titles.get(1));
    let info = v.speakers().info();
    let lane = RoomView::side_lane(side);
    let top = info.has_top();
    let bottom = lane.y + lane.h;
    let right = lane.x + lane.w;
    let x_for = |y: f32| lane.x + (1.0 - y) * 0.5 * lane.w;

    if let [front, back, ear, top_word] = &t.side_words[..] {
        ctx.text(front, Point::new(lane.x - 10.0, bottom + 8.0));
        ctx.text(back, Point::new(right + 10.0 - back.width(), bottom + 8.0));
        ctx.text(ear, Point::new(right + 6.0, bottom - ear.height() / 2.0));
        if top {
            ctx.text(
                top_word,
                Point::new(right + 6.0, lane.y - top_word.height() / 2.0),
            );
        }
    }
    ctx.fill(Rect::new(lane.x, bottom.floor(), lane.w, 1.0), pal.divider);
    if top {
        dashed_line(
            ctx,
            Point::new(lane.x, lane.y),
            Point::new(right, lane.y),
            3.0,
            3.0,
            pal.divider,
        );
    }

    // The loudspeakers as seen from the side: where they are front to back, on their layer.
    for spk in info.speakers.iter().filter(|s| s.layer >= 0) {
        let ring_r = if spk.layer == 1 { 0.6 } else { 1.0 };
        let y = (spk.azimuth * std::f32::consts::PI / 180.0).cos() * ring_r;
        let c = Point::new(x_for(y), if spk.layer == 1 { lane.y } else { bottom });
        let colour = pal.faint.with_alpha(178);
        if spk.layer == 1 {
            dashed_ring(ctx, c, 6.0, 1.0, 2.0, colour);
        } else {
            ring(ctx, c, 6.0, 1.0, colour);
        }
    }

    if !top && let Some(n) = &t.no_top {
        centred(
            ctx,
            n,
            Point::new(lane.x + lane.w / 2.0, lane.y + lane.h * 0.3),
        );
    }

    // The other pucks faint, the selected one (drawn last, on top) with its height drawn up from
    // the ear line.
    let count = v.count();
    let size = ctx.size();
    let sel = v.selected.min(count - 1);
    for i in (0..count).filter(|&i| i != sel).chain([sel]) {
        let selected = i == sel;
        let c = v.puck_in_side(size, i);
        if selected {
            dashed_line(
                ctx,
                Point::new(c.x, bottom),
                Point::new(c.x, c.y + PUCK_RADIUS),
                2.0,
                3.0,
                pal.text_dim.with_alpha(204),
            );
        }
        ctx.rounded(
            disc(c, PUCK_RADIUS),
            PUCK_RADIUS,
            if selected {
                pal.text
            } else {
                pal.panel.with_alpha(204)
            },
        );
        ring(
            ctx,
            c,
            PUCK_RADIUS,
            1.2,
            if selected { pal.text } else { pal.text_dim },
        );
        if let Some((s, _, f)) = t.numbers.get(i) {
            centred(ctx, if selected { s } else { f }, c);
        }
    }
}

fn paint_input(v: &RoomView, ctx: &mut PaintCtx, r: Rect) {
    let pal = Palette::of(ctx.theme());
    let t = &v.texts;
    frame(ctx, r, t.titles.get(2));
    // Three boxes, each with room on its left for its name ("Height" the widest).
    let w = 64.0f32.min(((r.w - 30.0 - 2.0 * 50.0 - 8.0) / 3.0).max(30.0));
    for (k, (name, value)) in t.values.iter().enumerate() {
        let b = Rect::new(r.x + 30.0 + k as f32 * (w + 50.0), r.y + 26.0, w, 18.0);
        ctx.text(
            name,
            Point::new(b.x - 4.0 - name.width(), b.y + (b.h - name.height()) / 2.0),
        );
        ctx.rounded(b, 3.0, pal.well);
        centred(ctx, value, Point::new(b.x + b.w / 2.0, b.y + b.h / 2.0));
    }
    let mut y = r.y + 54.0;
    if let Some(h) = &t.heard_title {
        ctx.text(h, Point::new(r.x + 10.0, y));
        y += 17.0;
    }
    let room_for = ((r.y + r.h - 18.0 - y) / 16.0).max(0.0) as usize;
    for (_, gain, name, db) in t.heard.iter().take(room_for) {
        let row = Rect::new(r.x + 10.0, y, r.w - 20.0, 16.0);
        ctx.text(
            name,
            Point::new(row.x, row.y + (row.h - name.height()) / 2.0),
        );
        ctx.text(
            db,
            Point::new(
                row.x + row.w - db.width(),
                row.y + (row.h - db.height()) / 2.0,
            ),
        );
        let bar_w = row.w - 28.0 - 62.0;
        ctx.rounded(
            Rect::new(row.x + 28.0, row.y + 5.0, (bar_w * gain).round(), 6.0),
            2.0,
            pal.accent,
        );
        y += 16.0;
    }
    if let Some(d) = &t.distance {
        ctx.text(d, Point::new(r.x + 10.0, r.y + r.h - 4.0 - d.height()));
    }
}

fn paint_meters(v: &RoomView, ctx: &mut PaintCtx, area: Rect) {
    let pal = Palette::of(ctx.theme());
    let t = &v.texts;
    if let Some(o) = &t.out {
        ctx.text(o, Point::new(area.x, area.y + 4.0));
    }
    let x0 = area.x + 30.0;
    let n = v.speakers().info().num_speakers().min(MAX_SPEAKERS);
    let step = ((area.w - 30.0) / n.max(1) as f32)
        .clamp(14.0, 26.0)
        .floor();
    let bars = Rect::new(x0, area.y + 6.0, area.w - 30.0, (area.h - 24.0).max(1.0));
    for s in 0..n {
        let col = Rect::new(x0 + s as f32 * step, bars.y, 10.0, bars.h);
        let db = gain_to_db(v.levels[s], -60.0);
        let frac = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
        ctx.fill(col, pal.well);
        let lit = (frac * col.h).round();
        if lit > 0.0 {
            ctx.fill(
                Rect::new(col.x, col.y + col.h - lit, col.w, lit),
                pal.accent,
            );
        }
        if let Some((_, _, name)) = t.speakers.get(s) {
            ctx.text(
                name,
                Point::new(
                    (col.x + col.w / 2.0 - name.width() / 2.0).round(),
                    col.y + col.h + 3.0,
                ),
            );
        }
    }
}
