//! How the lanes strip paints a clip: its block, waveform, MIDI notes, name, gain line and fades,
//! a comp's disclosure triangle, and an open take folder around its takes (C++ `drawClip`,
//! `drawFades`, `paintComps`). The strip's own `paint` decides the order.

use std::collections::HashMap;
use zonus_app_core::arrangement::{ClipBox, ClipKind, CompBody, WaveDraw};
use zonus_app_core::arrangement_folder::FolderSummary;
use zonus_app_core::arrangement_folds::FoldDraw;
use zonus_app_core::frozen_lane::FrozenLane;

use zonus_ui::{
    Border, Colour, ImageId, PaintCtx, Point, Radii, Rect, TextLayout, WidgetCtx, WidgetState,
};

use crate::arrangement_strips::{HeadTexts, Lanes, Texts, colour, hline, vline};
use crate::colours::{brighter, darker, from_argb, mix, scaled, with_alpha, with_saturation};
use crate::spectro_images::{OWN, PictureKey};
use crate::theme::tokens as t;

/// A frozen block's texts after its badge, laid out: the folded channels' tile and the track's name.
#[derive(Default)]
pub(crate) struct FrozenTexts {
    pub folded: Option<TextLayout>,
    pub name: Option<TextLayout>,
}

/// A clip's header badges, laid out: its gain read-out and its tiles.
pub(crate) struct BadgeTexts {
    pub gain: Option<TextLayout>,
    pub tiles: Vec<TextLayout>,
}

impl Lanes {
    /// A clip's header badges laid out (C++ `paintClipHeader`): its gain, dimmer than its name,
    /// and a tile per switch that is on, each letter in its own ink; none for a comp result, whose
    /// header is its chips. Laid out through `old`, kept in `kept`.
    pub(crate) fn badge_texts(
        ctx: &mut WidgetCtx,
        c: &ClipBox,
        old: &mut Texts,
        kept: &mut Texts,
    ) -> Option<BadgeTexts> {
        let b = &c.badges;
        if c.kind == ClipKind::Comp || c.w <= 40.0 {
            return None;
        }
        let text = ctx.theme().colour(t::TEXT, WidgetState::default());
        let gain = (!b.gain.is_empty()).then(|| {
            let ink = with_alpha(text, if c.muted { 0.4 } else { 0.65 });
            old.lay(kept, ctx, &b.gain, (10.0, true, ink))
        });
        let mute = darker(ctx.theme().colour(t::PIP_MUTE, WidgetState::default()), 0.5);
        let accent = darker(ctx.theme().colour(t::ACCENT, WidgetState::default()), 0.4);
        let folded = format!("{} ch", b.folded);
        let tiles: Vec<(&str, Colour, bool)> = vec![
            ("R", Colour::rgb(0x96322d), b.reversed),
            ("L", Colour::rgb(0x285a96), b.looped),
            ("M", mute, b.muted),
            ("\u{d8}", Colour::rgb(0x5a4682), b.phase),
            (folded.as_str(), accent, b.folded > 0),
        ];
        let tiles = (tiles.into_iter().filter(|(_, _, on)| *on))
            .map(|(l, ink, _)| old.lay(kept, ctx, l, (9.0, true, ink)))
            .collect::<Vec<_>>();
        (gain.is_some() || !tiles.is_empty()).then_some(BadgeTexts { gain, tiles })
    }

    /// The badges after a clip's name, from strip x `x`, as far as the clip reaches: the gain,
    /// then the tiles at full strength even on a muted clip -- they are what says it is muted.
    fn paint_badges(ctx: &mut PaintCtx, c: &ClipBox, b: &BadgeTexts, mut x: f32, text: Colour) {
        let right = c.x + c.w - 4.0;
        if let Some(g) = &b.gain {
            ctx.text(g, Point::new(x, c.y + 2.0));
            x += g.width() + 8.0;
        }
        let face = with_alpha(brighter(text, 0.2), 0.9);
        for l in &b.tiles {
            let w = (l.width() + 6.0).max(12.0);
            if x + w > right {
                break;
            }
            let r = Rect::new(x, c.y + 1.5, w, 12.0);
            ctx.rounded(r, 3.0, face);
            ctx.text(
                l,
                Point::new(x + (w - l.width()) / 2.0, r.y + (12.0 - l.height()) / 2.0),
            );
            x += w + 2.0;
        }
    }

    /// A folder lane's summary of what is inside it (C++ `paintFolderSummary`): a block in the
    /// folder's colour over each occupied stretch, the merged waveform inside it.
    pub(crate) fn paint_folder_summary(ctx: &mut PaintCtx, f: &FolderSummary) {
        let col = from_argb(f.colour);
        let ink = with_alpha(brighter(col, 0.7), f.wave_alpha);
        let (mid, half) = (f.y + f.h / 2.0, (f.h - 4.0).max(0.0) / 2.0);
        for &(x, w) in &f.blocks {
            let r = Rect::new(x, f.y, w, f.h);
            ctx.rounded(r, 3.0, with_alpha(col, f.block_alpha));
            ctx.stroke(
                r,
                3.0,
                Border {
                    width: 1.0,
                    colour: with_alpha(brighter(col, 0.3), f.block_alpha * 0.8),
                },
            );
            let first = ((x + 1.0 - f.wave_x).max(0.0)) as usize;
            let last = ((x + w - 1.0 - f.wave_x).max(0.0) as usize).min(f.wave.len());
            for i in first..last {
                let (mn, mx) = f.wave[i];
                let (top, bottom) = (mid - mx * half, mid - mn * half);
                ctx.fill(
                    Rect::new(f.wave_x + i as f32, top, 1.0, (bottom - top).max(1.0)),
                    ink,
                );
            }
        }
    }

    /// A frozen block's texts after its badge (C++ `drawFrozenLane`): "N ch" in the accent, as a
    /// folded clip's tile, and the track's name, muted. Laid out through `old`, kept in `kept`.
    pub(crate) fn frozen_texts(
        ctx: &mut WidgetCtx,
        f: &FrozenLane,
        old: &mut Texts,
        kept: &mut Texts,
    ) -> FrozenTexts {
        let ink = |ctx: &mut WidgetCtx, k| ctx.theme().colour(k, WidgetState::default());
        let mute = if f.muted { 0.45 } else { 1.0 };
        let accent = with_alpha(darker(ink(ctx, t::ACCENT), 0.4), mute);
        let muted = with_alpha(ink(ctx, t::TEXT_MUTED), 0.7);
        let folded = (f.folded > 0)
            .then(|| old.lay(kept, ctx, &format!("{} ch", f.folded), (9.0, true, accent)));
        let name = (!f.name.is_empty()).then(|| old.lay(kept, ctx, &f.name, (10.0, false, muted)));
        FrozenTexts { folded, name }
    }

    /// A frozen track's lane (C++ `drawFrozenLane`): one darkened, desaturated block over the
    /// capture -- "set" rather than a clip not yet selected -- its waveform, the badge with a
    /// folded block's channel count after it, and the track's name; all faint when the track is
    /// muted.
    pub(crate) fn paint_frozen_lane(
        ctx: &mut PaintCtx,
        f: &FrozenLane,
        badge: Option<&TextLayout>,
        texts: Option<&FrozenTexts>,
    ) {
        let col = from_argb(f.colour);
        let mute = if f.muted { 0.45 } else { 1.0 };
        let fill = crate::arrangement_grid_over::frozen_fill(f);
        let r = Rect::new(f.x, f.y, f.w, f.h);
        ctx.rounded(r, 4.0, with_alpha(fill, 0.85 * mute));
        ctx.stroke(
            Rect::new(f.x + 0.5, f.y + 0.5, f.w - 1.0, f.h - 1.0),
            4.0,
            Border {
                width: 1.0,
                colour: with_alpha(scaled(col, 1.0, 0.75), 0.55 * mute),
            },
        );
        let ink = with_alpha(brighter(col, 0.35), 0.55 * mute);
        let lanes = f.wave.lanes.max(1);
        let lane_h = f.wave_h / lanes as f32;
        ctx.push_clip(r, 4.0);
        for (i, col) in f.wave.cols.chunks(lanes).enumerate() {
            let x = f.wave_x + i as f32;
            for (lane, (mn, mx)) in col.iter().enumerate() {
                let mid = f.wave_y + (lane as f32 + 0.5) * lane_h;
                let half = lane_h * 0.5;
                let (top, bottom) = (mid - mx * half, mid - mn * half);
                ctx.fill(Rect::new(x, top, 1.0, (bottom - top).max(1.0)), ink);
            }
        }
        ctx.pop_clip();
        let folded = texts.and_then(|t| t.folded.as_ref());
        let folded_w = folded.map_or(0.0, |l| l.width().ceil() + 8.0);
        let badges_w = 64.0 + if folded_w > 0.0 { folded_w + 2.0 } else { 0.0 };
        if f.w > 64.0
            && let Some(b) = badge
        {
            let at = Rect::new(f.x + 4.0, f.y + 2.0, 58.0, 12.0);
            let window = colour(ctx, zonus_ui::tokens::WINDOW);
            ctx.rounded(at, 2.0, with_alpha(window, 0.65));
            let x = at.x + (at.w - b.width()) / 2.0;
            ctx.text(b, Point::new(x, at.y + (at.h - b.height()) / 2.0));
            if let Some(l) = folded.filter(|_| f.w > badges_w) {
                // C++ `paintClipFlag`: a light face with a faint edge, the count in the accent.
                let tile = Rect::new(at.x + at.w + 2.0, at.y, folded_w, at.h);
                let r = Rect::new(tile.x + 0.5, tile.y + 0.5, tile.w - 1.0, tile.h - 1.0);
                ctx.rounded(r, 3.0, with_alpha(colour(ctx, t::TEXT_BRIGHT), 0.9 * mute));
                ctx.stroke(
                    r,
                    3.0,
                    Border {
                        width: 1.0,
                        colour: with_alpha(window, 0.35 * mute),
                    },
                );
                let x = tile.x + (tile.w - l.width()) / 2.0;
                ctx.text(l, Point::new(x, tile.y + (tile.h - l.height()) / 2.0));
            }
        }
        if let Some(n) = texts.and_then(|t| t.name.as_ref())
            && f.w > badges_w + 66.0
        {
            let area = Rect::new(f.x + badges_w + 4.0, f.y + 2.0, f.w - badges_w - 4.0, 12.0);
            ctx.push_clip(area, 0.0);
            ctx.text(n, Point::new(area.x, area.y + (area.h - n.height()) / 2.0));
            ctx.pop_clip();
        }
    }

    /// A clip's loop switch (C++ `drawLoopBadge`): lit in the clip's own colour when on, with the
    /// transport's loop glyph, so the switch on a clip and on the transport read alike.
    pub(crate) fn paint_loop_badge(
        ctx: &mut PaintCtx,
        c: &ClipBox,
        (x, y, w, h): (f32, f32, f32, f32),
        on: bool,
        glyph: Option<ImageId>,
    ) {
        let r = Rect::new(x + 0.5, y + 0.5, w - 1.0, h - 1.0);
        let fill = if on {
            with_alpha(brighter(from_argb(c.colour), 0.5), 0.85)
        } else {
            with_alpha(colour(ctx, t::PAD), 0.55)
        };
        ctx.rounded(r, 3.0, fill);
        let edge = colour(ctx, t::PAD_EDGE);
        ctx.stroke(
            r,
            3.0,
            Border {
                width: 1.0,
                colour: with_alpha(edge, if on { 0.9 } else { 0.5 }),
            },
        );
        if let Some(g) = glyph {
            let ink = if on {
                colour(ctx, zonus_ui::tokens::WINDOW)
            } else {
                colour(ctx, t::TEXT_SECONDARY)
            };
            ctx.icon(Rect::new(x + 3.0, y + 3.0, w - 6.0, h - 6.0), g, ink);
        }
    }

    /// What a clip's name strip says, in what colour: its name, dimmed when muted; for media
    /// that is gone, that it is (C++ `drawClip`'s missing branch), and neither the loop badge nor
    /// its seams go over that placeholder.
    pub(crate) fn clip_label(c: &ClipBox, text: Colour) -> (std::borrow::Cow<'_, str>, Colour) {
        if c.media_missing {
            return (format!("{}  -  media missing", c.name).into(), text);
        }
        let ink = with_alpha(text, if c.muted { 0.55 } else { 1.0 });
        (c.name.as_str().into(), ink)
    }

    pub(crate) fn paint_clip(
        ctx: &mut PaintCtx,
        c: &ClipBox,
        // Its name, and what its header shows after the name.
        (name, badges): (Option<&TextLayout>, Option<&BadgeTexts>),
        head: Option<&HeadTexts>,
        // The accent, the MIDI notes' colour, the text colour.
        inks: (Colour, Colour, Colour),
        // The clip's index in the scene, the spectrograms' images by waveform, and their
        // frequency labels (100, 1k, 10k).
        (index, images, labels): (
            usize,
            &HashMap<PictureKey, ImageId>,
            Option<&[TextLayout; 3]>,
        ),
    ) -> Vec<(Rect, i32)> {
        let mut chips = Vec::new();
        let (accent, note, text) = inks;
        let opacity = c.opacity.clamp(0.0, 1.0);
        let rect = Rect::new(c.x, c.y, c.w, c.h.max(1.0));
        // Media that is gone: an empty box the right size saying why, hatched so it cannot pass
        // for audio that merely renders quietly -- never the clip's fill.
        if c.media_missing {
            crate::missing_mark::paint_body(ctx, rect, 4.0, opacity);
            if let Some(l) = name {
                let area = Rect::new(rect.x + 6.0, rect.y, (rect.w - 12.0).max(0.0), rect.h);
                ctx.push_clip(area, 0.0);
                ctx.text(l, Point::new(area.x, rect.y + (rect.h - l.height()) / 2.0));
                ctx.pop_clip();
            }
            return chips;
        }
        let base = Self::clip_base(c);
        let (fill, edge, radius) = match c.kind {
            ClipKind::Comp => (
                with_alpha(base, 0.45 * opacity),
                brighter(base, 0.4).with_alpha((255.0 * opacity) as u8),
                4.0,
            ),
            ClipKind::Midi => (
                with_alpha(base, 0.28 * opacity),
                base.with_alpha((255.0 * opacity) as u8),
                3.0,
            ),
            ClipKind::Audio => (
                with_alpha(base, (if c.muted { 0.4 } else { 0.8 }) * opacity),
                with_alpha(
                    brighter(base, 0.4),
                    (if c.muted { 0.6 } else { 1.0 }) * opacity,
                ),
                4.0,
            ),
        };
        if c.spectral_body && c.kind == ClipKind::Audio {
            // A waveform with colours of its own clashes with a body in the clip colour, so the
            // body is a dark ground and the colour keeps the name strip and the left edge
            // (spectral-waveforms-design §3.3).
            let ground = colour(ctx, t::LANE_ODD);
            ctx.rounded(
                rect,
                radius,
                with_alpha(ground, (if c.muted { 0.6 } else { 1.0 }) * opacity),
            );
            let strip = Rect::new(rect.x, rect.y, rect.w, rect.h.min(15.0));
            let top = Radii {
                top_left: radius,
                top_right: radius,
                ..Radii::ZERO
            };
            ctx.rounded(strip, top, fill);
            if rect.h > 8.0 {
                ctx.fill(Rect::new(rect.x, rect.y + 4.0, 2.0, rect.h - 8.0), fill);
            }
        } else {
            ctx.rounded(rect, radius, fill);
        }
        let ink = with_alpha(
            brighter(base, 0.7),
            (if c.muted { 0.45 } else { 0.9 }) * opacity,
        );
        if let Some(w) = &c.wave {
            Self::paint_wave(
                ctx,
                w,
                c,
                ink,
                images.get(&(index, OWN)).copied(),
                (text, labels),
            );
        }
        if let Some(b) = &c.comp {
            for (part, w) in b.parts.iter().enumerate() {
                let image = images.get(&(index, part)).copied();
                Self::paint_wave(ctx, w, c, ink, image, (text, labels));
            }
            // Faint splice lines, as in the folder.
            for &x in &b.splices {
                if x > c.x && x < c.x + c.w {
                    vline(ctx, x, c.y + 2.0, c.y + c.h - 2.0, with_alpha(text, 0.10));
                }
            }
        }
        for &(x0, x1, y) in &c.notes {
            ctx.fill(Rect::new(x0, y, x1 - x0, 2.0), note);
        }
        Self::paint_loop_ground(ctx, &c.loop_edges, rect);
        let border = if c.kind == ClipKind::Midi && c.selected {
            2.5
        } else {
            1.0
        };
        ctx.stroke(
            rect,
            radius,
            Border {
                width: border,
                colour: edge,
            },
        );
        if let Some((dx, dy, open)) = c.disclosure {
            Self::paint_disclosure(ctx, dx, dy, open, text);
        }
        if let Some(name) = name {
            // Pinned to the strip's left edge while the clip's own runs off it, so its name stays;
            // after a comp's disclosure triangle.
            let x = match c.disclosure {
                Some((dx, ..)) => dx + 22.0,
                None => c.x.max(0.0) + 4.0,
            };
            ctx.push_clip(Rect::new(c.x, c.y, c.w, c.h.min(15.0)), 0.0);
            ctx.text(name, Point::new(x, c.y + 1.0));
            if let Some(b) = badges {
                Self::paint_badges(ctx, c, b, x + name.width() + 4.0, text);
            }
            ctx.pop_clip();
            if let (Some(b), Some(h)) = (&c.comp, head) {
                chips =
                    Self::paint_comp_head(ctx, c, b, h, x + name.width().min(120.0) + 6.0, text);
            }
        }
        if c.selected && c.kind != ClipKind::Midi {
            ctx.stroke(
                rect,
                radius,
                Border {
                    width: 2.0,
                    colour: accent,
                },
            );
        }
        // The gain line (C++ `clipGainLineY`), faint at unity.
        let (gy, alpha) = c.gain_line;
        if c.w > 4.0 && gy >= rect.y && gy <= rect.y + rect.h {
            ctx.fill(
                Rect::new(c.x + 2.0, gy.round(), c.w - 4.0, 1.0),
                with_alpha(text, alpha * opacity),
            );
        }
        Self::paint_fades(ctx, c, rect, text, opacity);
        chips
    }

    /// The colour a clip is drawn in: its own, or the track's; washed out when muted.
    pub(crate) fn clip_base(c: &ClipBox) -> Colour {
        let own = from_argb(c.colour);
        if c.muted {
            with_saturation(own, 0.2)
        } else {
            own
        }
    }

    /// A looped clip's repeats on a slightly darker ground: the same clip again, not a second one.
    fn paint_loop_ground(ctx: &mut PaintCtx, edges: &[f32], rect: Rect) {
        let Some(&first) = edges.first() else {
            return;
        };
        let right = rect.x + rect.w;
        let first = first.round().clamp(rect.x, right);
        if first < right - 1.0 {
            let shade = with_alpha(Colour::BLACK, 0.16);
            ctx.fill(Rect::new(first, rect.y, right - first, rect.h), shade);
        }
    }

    /// A looped clip's seams, over the grid drawn over the clips (a loop of a bar falls on the bar
    /// lines): hairlines, the original's end brighter -- where the part recorded ends is what they
    /// are for -- and a notch on the top edge at each, which no grid line has.
    /// How wide the clip's edge is drawn: a selected MIDI clip's own edge, a selected clip's
    /// accent ring, else the plain edge (`paint_clip`).
    fn edge_width(c: &ClipBox) -> f32 {
        match (c.selected, c.kind) {
            (true, ClipKind::Midi) => 2.5,
            (true, _) => 2.0,
            _ => 1.0,
        }
    }

    pub(crate) fn paint_loop_seams(ctx: &mut PaintCtx, c: &ClipBox) {
        let (rect, base) = (Rect::new(c.x, c.y, c.w, c.h.max(1.0)), Self::clip_base(c));
        let right = rect.x + rect.w;
        for (i, &x) in c.loop_edges.iter().enumerate() {
            let x = x.round();
            if x <= rect.x + 1.0 || x >= right - 1.0 {
                continue;
            }
            let original = i == 0;
            let ink = if original {
                with_alpha(brighter(base, 0.9), 0.55)
            } else {
                with_alpha(brighter(base, 0.8), 0.40)
            };
            // Half a point: one device pixel on a 2x screen.
            let w = 0.5;
            ctx.fill(Rect::new(x, rect.y, w, rect.h), ink);
            // The notch: a small triangle pointing down, 7 points wide and 3.5 deep (the person's
            // size, 2026-10-27), half-point rows, from under the clip's edge: a selected clip's
            // ring is 2 points and hid a notch drawn on the edge itself.
            let top = rect.y + Self::edge_width(c);
            let mid = x + w / 2.0;
            for row in 0..7 {
                let half = 3.5 - row as f32 * 0.5;
                let r = Rect::new(mid - half, top + row as f32 * 0.5, half * 2.0, 0.5);
                ctx.fill(r, ink);
            }
        }
    }

    /// One waveform, a column per pixel, each channel's min to max around its middle
    /// (`paintWaveform`), inside the clip: in `ink`, in each column's own colour when coloured by
    /// frequency (the ink's alpha still says muted), or as its spectrogram's `image` with the
    /// frequency ticks at the clip's left edge.
    fn paint_wave(
        ctx: &mut PaintCtx,
        w: &WaveDraw,
        c: &ClipBox,
        ink: Colour,
        image: Option<ImageId>,
        ticks: (Colour, Option<&[TextLayout; 3]>),
    ) {
        let lanes = w.wave.lanes.max(1);
        let lane_h = w.h / lanes as f32;
        ctx.push_clip(Rect::new(c.x, w.y, c.w, w.h), 0.0);
        if let (Some(id), Some((p, range))) = (image, &w.picture) {
            ctx.image(Rect::new(w.x, w.y, p.width as f32, w.h), id);
            Self::paint_frequency_ticks(
                ctx,
                w,
                c,
                *range,
                lanes,
                f32::from(ink.alpha()) / 255.0,
                ticks,
            );
            ctx.pop_clip();
            return;
        }
        let coloured = w.wave.colours.len() == w.wave.cols.len();
        for (i, col) in w.wave.cols.chunks(lanes).enumerate() {
            let x = w.x + i as f32;
            for (lane, (mn, mx)) in col.iter().enumerate() {
                let mid = w.y + (lane as f32 + 0.5) * lane_h;
                let half = lane_h * 0.5;
                let (top, bottom) = (mid - mx * half, mid - mn * half);
                let ink = if coloured {
                    from_argb(w.wave.colours[i * lanes + lane]).with_alpha(ink.alpha())
                } else {
                    ink
                };
                ctx.fill(Rect::new(x, top, 1.0, (bottom - top).max(1.0)), ink);
            }
        }
        ctx.pop_clip();
    }

    /// Where a spectrogram's 100 Hz, 1 kHz and 10 kHz sit, at the clip's left edge: a tick per
    /// lane, the label on the top one when it is tall enough.
    fn paint_frequency_ticks(
        ctx: &mut PaintCtx,
        w: &WaveDraw,
        c: &ClipBox,
        (lo, hi): (f64, f64),
        lanes: usize,
        alpha: f32,
        (text, labels): (Colour, Option<&[TextLayout; 3]>),
    ) {
        if c.x + 40.0 <= w.x {
            return;
        }
        let lane_h = w.h / lanes as f32;
        let ink = with_alpha(text, 0.55 * alpha);
        for (k, hz) in [100.0, 1000.0, 10000.0].into_iter().enumerate() {
            if hz <= lo || hz >= hi {
                continue;
            }
            let frac = (1.0 - (hz / lo).ln() / (hi / lo).ln()) as f32;
            for lane in 0..lanes {
                let y = w.y + (lane as f32 + frac) * lane_h;
                ctx.fill(Rect::new(c.x + 2.0, y, 5.0, 1.0), ink);
                if let Some(l) = labels.filter(|_| lane == 0 && lane_h >= 30.0) {
                    ctx.text(&l[k], Point::new(c.x + 9.0, y - 6.0));
                }
            }
        }
    }

    /// A comp header after its name (C++ `compChipsFor`): a chip per comp -- the playing one in
    /// the comp's colour -- the "+" that adds one, and how many takes it has. Clipped to the block.
    /// Where each chip went, for the click (-1 the "+"), as far as it is inside the block.
    fn paint_comp_head(
        ctx: &mut PaintCtx,
        c: &ClipBox,
        b: &CompBody,
        h: &HeadTexts,
        x: f32,
        text: Colour,
    ) -> Vec<(Rect, i32)> {
        let mut hits = Vec::new();
        let inside = |r: Rect| r.x >= c.x.max(0.0) && r.x + r.w <= c.x + c.w;
        let raised = colour(ctx, t::HEADER_ROW);
        let lit = brighter(from_argb(c.colour), 0.35);
        let (y, ch) = (c.y + 1.0, 15.0);
        ctx.push_clip(Rect::new(c.x, c.y, c.w, c.h.min(17.0)), 0.0);
        let mut at = x;
        let right = c.x + c.w;
        let widths: Vec<f32> = h
            .chips
            .iter()
            .map(|l| (l.width() + 10.0).max(18.0))
            .collect();
        let all: f32 = widths.iter().map(|w| w + 3.0).sum();
        let compact = at + all + 16.0 > right;
        if !compact {
            for (((_, active), label), w) in b.chips.iter().zip(&h.chips).zip(&widths) {
                let w = *w;
                let fill = if *active {
                    lit
                } else {
                    with_alpha(raised, 0.75)
                };
                ctx.rounded(Rect::new(at, y, w, ch), 3.0, fill);
                if inside(Rect::new(at, y, w, ch)) {
                    hits.push((Rect::new(at, y, w, ch), hits.len() as i32));
                }
                ctx.text(
                    label,
                    Point::new(
                        at + (w - label.width()) / 2.0,
                        y + (ch - label.height()) / 2.0,
                    ),
                );
                at += w + 3.0;
            }
        } else {
            // Too many to fit: one compact "▾ active" switcher, if even that fits (C++
            // `compChipsFor`).
            let w = (h.dropdown.width() + 14.0).max(30.0);
            if at + w + 3.0 + 16.0 > right {
                ctx.pop_clip();
                return hits;
            }
            let r = Rect::new(at, y, w, ch);
            ctx.rounded(r, 3.0, lit);
            hits.push((r, -2));
            ctx.text(
                &h.dropdown,
                Point::new(
                    at + (w - h.dropdown.width()) / 2.0,
                    y + (ch - h.dropdown.height()) / 2.0,
                ),
            );
            at += w + 3.0;
        }
        // "+": a new comp.
        ctx.rounded(Rect::new(at, y, 16.0, ch), 3.0, with_alpha(raised, 0.75));
        if inside(Rect::new(at, y, 16.0, ch)) {
            hits.push((Rect::new(at, y, 16.0, ch), -1));
        }
        ctx.fill(
            Rect::new(at + 4.0, y + 7.0, 8.0, 1.0),
            with_alpha(text, 0.7),
        );
        ctx.fill(
            Rect::new(at + 7.5, y + 3.5, 1.0, 8.0),
            with_alpha(text, 0.7),
        );
        at += 16.0 + 8.0;
        // The take count only beside the full strip of chips.
        if !compact {
            ctx.text(&h.takes, Point::new(at, y + (ch - h.takes.height()) / 2.0));
        }
        ctx.pop_clip();
        hits
    }

    /// A five-pointed star in `rect`: outlined, or bold when it is on.
    fn paint_star(ctx: &mut PaintCtx, rect: (f32, f32, f32, f32), ink: Colour, on: bool) {
        let (x, y, w, h) = rect;
        let (cx, cy) = (x + w / 2.0, y + h / 2.0 + 0.5);
        let (outer, inner) = (w * 0.48, w * 0.2);
        let points: Vec<Point> = (0..=10)
            .map(|i| {
                let a = std::f32::consts::PI * (i as f32 / 5.0) - std::f32::consts::FRAC_PI_2;
                let r = if i % 2 == 0 { outer } else { inner };
                Point::new(cx + r * a.cos(), cy + r * a.sin())
            })
            .collect();
        ctx.polyline(&points, if on { 2.2 } else { 1.0 }, ink);
    }

    /// A comp's disclosure triangle in its 18 x 16 box at (dx, dy): pointing down while its folder
    /// is open, right while it is shut (C++ `paintComps`).
    pub(crate) fn paint_disclosure(ctx: &mut PaintCtx, dx: f32, dy: f32, open: bool, ink: Colour) {
        let cy = dy + 8.0;
        if open {
            // (dx+3, cy-3), (dx+13, cy-3), (dx+8, cy+4): rows narrowing to the point.
            for row in 0..7 {
                let half = 5.0 * (1.0 - row as f32 / 7.0);
                ctx.fill(
                    Rect::new(dx + 8.0 - half, cy - 3.0 + row as f32, 2.0 * half, 1.0),
                    ink,
                );
            }
        } else {
            // (dx+4, cy-5), (dx+4, cy+5), (dx+12, cy): columns narrowing to the point.
            for col in 0..8 {
                let half = 5.0 * (1.0 - col as f32 / 8.0);
                ctx.fill(
                    Rect::new(dx + 4.0 + col as f32, cy - half, 1.0, 2.0 * half),
                    ink,
                );
            }
        }
    }

    /// An open take folder's ground, under its takes.
    pub(crate) fn paint_fold_ground(ctx: &mut PaintCtx, f: &FoldDraw) {
        ctx.fill(Rect::new(f.x, f.y, f.w, f.h), colour(ctx, t::HEADER));
    }

    /// Over its takes: what the comp does not use dimmed, the row seams, the splices down the
    /// rows, and the strip where a new row would go (C++ `paintComps`' fold).
    pub(crate) fn paint_fold_over(
        ctx: &mut PaintCtx,
        f: &FoldDraw,
        mute_ink: Option<&[TextLayout; 4]>,
        new_take: Option<&TextLayout>,
    ) {
        let (window, text, accent, muted) = (
            colour(ctx, t::LANE_EDGE),
            colour(ctx, t::TEXT),
            colour(ctx, t::ACCENT),
            colour(ctx, t::TEXT_MUTED),
        );
        ctx.push_clip(Rect::new(f.x, f.y, f.w, f.h), 0.0);
        let dim = with_alpha(window, 0.60);
        for &(x, y, w, h) in &f.dims {
            ctx.fill(Rect::new(x, y, w, h), dim);
        }
        if let Some((x, y, w, h)) = f.swipe {
            ctx.fill(Rect::new(x, y, w, h), with_alpha(accent, 0.35));
        }
        let r = |(x, y, w, h): (f32, f32, f32, f32)| Rect::new(x, y, w, h);
        let (raised, divider, orange, yellow, solo) = (
            colour(ctx, t::HEADER_ROW),
            colour(ctx, t::DIVIDER),
            colour(ctx, t::PIP_MUTE),
            colour(ctx, t::PIP_MONITOR),
            colour(ctx, t::PIP_SOLO),
        );
        for c in &f.controls {
            ctx.rounded(r(c.frame), 3.0, with_alpha(raised, 0.9));
            // M and S: lit when on, each its letter in the middle (ink 0/1 for M, 2/3 for S).
            for (rect, on, lit, ink) in [
                (c.mute, c.muted, orange, usize::from(c.muted)),
                (c.solo, c.soloed, solo, 2 + usize::from(c.soloed)),
            ] {
                ctx.rounded(r(rect), 2.0, if on { lit } else { divider });
                if let Some(m) = mute_ink.map(|m| &m[ink]) {
                    let (x, y, w, h) = rect;
                    ctx.text(
                        m,
                        Point::new(x + (w - m.width()) / 2.0, y + (h - m.height()) / 2.0),
                    );
                }
            }
            Self::paint_star(
                ctx,
                c.star,
                if c.starred { yellow } else { muted },
                c.starred,
            );
        }
        for &(y, h) in &f.rows {
            hline(ctx, y + h - 1.0, f.x, f.x + f.w, window);
        }
        let lanes_bottom = f.strip.0;
        for &x in &f.splices {
            vline(ctx, x, f.y, lanes_bottom, with_alpha(text, 0.10));
        }
        let (sy, sh) = f.strip;
        // Lit while a clip or a take is aimed at the folder.
        ctx.fill(
            Rect::new(f.x, sy, f.w, sh),
            mix(
                colour(ctx, t::HEADER),
                accent,
                if f.aimed { 0.35 } else { 0.12 },
            ),
        );
        hline(ctx, sy, f.x, f.x + f.w, window);
        // The "new row" mark, in the middle of the strip's visible part: "⊕ new take" while aimed
        // at, none under the ghost of a take about to land on it.
        let mid = (f.x.max(0.0) + (f.x + f.w)) / 2.0;
        match (f.aimed, new_take) {
            (true, _) if f.ghost_in_strip => {}
            (true, Some(label)) => ctx.text(
                label,
                Point::new(mid - label.width() / 2.0, sy + (sh - label.height()) / 2.0),
            ),
            _ => {
                ctx.fill(Rect::new(mid - 4.0, sy + sh / 2.0 - 0.5, 8.0, 1.0), muted);
                ctx.fill(Rect::new(mid - 0.5, sy + sh / 2.0 - 4.0, 1.0, 8.0), muted);
            }
        }
        ctx.pop_clip();
    }

    /// The fades over a clip (C++ `drawFadeShading`, `drawFades`): shaded, their curves, and a
    /// grip at each upper corner even with no fade, so the gesture can be found.
    pub(crate) fn paint_fades(
        ctx: &mut PaintCtx,
        c: &ClipBox,
        rect: Rect,
        text: Colour,
        opacity: f32,
    ) {
        let shade = with_alpha(Colour::rgb(0x000000), 0.16 * opacity);
        let (fi, fo) = (
            c.fades.0.round().clamp(0.0, rect.w),
            c.fades.1.round().clamp(0.0, rect.w),
        );
        if fi > 0.0 {
            ctx.fill(Rect::new(rect.x, rect.y, fi, rect.h), shade);
        }
        if fo > 0.0 {
            ctx.fill(Rect::new(rect.x + rect.w - fo, rect.y, fo, rect.h), shade);
        }
        let ink = with_alpha(text, 0.9 * opacity);
        for path in &c.fade_paths {
            let points: Vec<Point> = path.iter().map(|&(x, y)| Point::new(x, y)).collect();
            ctx.polyline(&points, 1.5, ink);
        }
        // A right triangle 9 px a leg: in the corner while the fade is shorter than a leg, then at
        // the fade's boundary, its right angle there.
        let grip = with_alpha(text, 0.5 * opacity);
        let top = rect.y + 0.5;
        let leg = 9.0;
        let mut triangle = |hx: f32, towards: f32| {
            for row in 0..leg as i32 {
                let w = leg - row as f32;
                let x = if towards > 0.0 { hx } else { hx - w };
                ctx.fill(Rect::new(x, top + row as f32, w, 1.0), grip);
            }
        };
        let hx = (rect.x + fi).clamp(rect.x, rect.x + rect.w);
        triangle(hx, if fi <= leg { 1.0 } else { -1.0 });
        let hx = (rect.x + rect.w - fo).clamp(rect.x, rect.x + rect.w);
        triangle(hx, if fo <= leg { -1.0 } else { 1.0 });
    }
}
