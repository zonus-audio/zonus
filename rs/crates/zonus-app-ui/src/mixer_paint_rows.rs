//! The strip's rows between its buttons and its fader, painted (C++ `sendpaint`, `trackio`'s pads,
//! `MixerView::paintInsertColumn`, the VCA slot, the master's monitor section): Ø, the FX pad, the
//! routing pads, the insert and send positions, the VCA slot, MONO and DIM, the correlation meter,
//! the loudness and the master's OUT. These are the app's controls, not the skin's, so they take
//! the app's colours on every skin, as the C++ buttons and pads did.
//!
//! Every text is described once, by a `*_text` function the scene's text list and the painter both
//! call, so what is laid out and what is drawn cannot drift apart.

use zonus_app_core::mixer::{FxPad, StripDraw};
use zonus_app_core::mixer_columns::{InsertCell, InsertRole, SendKind, SendLook};
use zonus_app_core::mixer_cue::StripCue;
use zonus_app_core::mixer_send_layout::{self as sg};
use zonus_ui::{Border, Colour, PaintCtx, Point, Rect, Theme};

use crate::colours::with_alpha;
use crate::fx_theme::tokens as fxt;
use crate::mixer::MixerView;
use crate::mixer_paint::rect;
use crate::mixer_skin_theme::tokens as mt;
use crate::theme::tokens as t;

type Text = (String, f32, bool, Colour);

fn token(theme: &Theme, name: &str) -> Colour {
    theme.colour(name, zonus_ui::WidgetState::default())
}

/// A pad's ink: dark on a lit fill, light on the unlit pad (`sendpaint::padInk`).
fn pad_ink(theme: &Theme, on: bool) -> Colour {
    token(theme, if on { t::PAD_INK_LIT } else { t::PAD_INK })
}

/// The insert header's ink size: fixed, sized to the 18 px pad.
const INSERT_PT: f32 = 12.0;
const PAD_PT: f32 = 10.0;
const ROUTING_PT: f32 = 9.5;
const MONITOR_PT: f32 = 10.0;

fn insert_text(theme: &Theme, cell: &InsertCell) -> Option<Text> {
    match cell {
        InsertCell::Empty => None,
        InsertCell::More(n) => Some((format!("+{n} more"), INSERT_PT, true, pad_ink(theme, true))),
        InsertCell::Device {
            label,
            missing: true,
            ..
        } => Some((
            label.clone(),
            INSERT_PT,
            true,
            token(theme, fxt::TEXT_BRIGHT),
        )),
        InsertCell::Device { label, starved, .. } => {
            Some((label.clone(), INSERT_PT, true, pad_ink(theme, !starved)))
        }
    }
}

/// What a missing device's position says is wrong, in the tag colour (C++ `paintLabel`'s tag).
const MISSING: &str = "missing";
const MISSING_PT: f32 = 10.0;

/// The send position's texts: its "+N more", or its tag, name and dB.
fn send_texts(theme: &Theme, s: &SendLook) -> Vec<Text> {
    match s.kind {
        SendKind::Empty => Vec::new(),
        SendKind::More => vec![(
            format!("+{} more", s.more),
            PAD_PT,
            true,
            pad_ink(theme, true),
        )],
        SendKind::Send => {
            let muted = token(theme, t::TEXT_MUTED);
            let mut out = vec![
                (
                    s.name.clone(),
                    10.5,
                    false,
                    if s.muted {
                        muted
                    } else {
                        token(theme, t::TEXT_BRIGHT)
                    },
                ),
                (
                    s.db.clone(),
                    9.5,
                    false,
                    if s.muted {
                        muted
                    } else {
                        token(theme, t::TEXT_SECONDARY)
                    },
                ),
            ];
            if s.muted || !s.tag.is_empty() {
                let (tag, ink) = if s.muted {
                    ("M".to_string(), token(theme, t::INK_DARK))
                } else {
                    (s.tag.clone(), token(theme, t::TEXT_BRIGHT))
                };
                out.push((tag, 9.0, true, ink));
            }
            out
        }
    }
}

/// Every text the rows of `s` draw.
pub(crate) fn row_texts(theme: &Theme, s: &StripDraw) -> Vec<Text> {
    let mut out = Vec::new();
    out.push(("\u{d8}".into(), 11.0, false, token(theme, t::PAD_INK)));
    out.push((
        "\u{d8}".into(),
        11.0,
        false,
        crate::mixer::pip_ink(theme, t::ACCENT),
    ));
    for half in [8.0, 9.0, 10.0, 11.0] {
        for on in [false, true] {
            out.push((
                crate::fx_pad_paint::glyph(&s.fx).into(),
                half,
                true,
                pad_ink(theme, on),
            ));
        }
    }
    for cap in ["S/R", "IN", "OUT"] {
        for on in [false, true] {
            out.push((cap.into(), ROUTING_PT, true, pad_ink(theme, on)));
        }
    }
    out.extend(s.inserts.iter().filter_map(|c| insert_text(theme, c)));
    if (s.inserts.iter()).any(|c| matches!(c, InsertCell::Device { missing: true, .. })) {
        out.push((
            MISSING.into(),
            MISSING_PT,
            true,
            token(theme, fxt::MISSING_TAG),
        ));
    }
    for l in &s.sends {
        out.extend(send_texts(theme, l));
    }
    if let Some((label, lit)) = &s.vca_label {
        out.push((label.clone(), PAD_PT, true, pad_ink(theme, *lit)));
    }
    // A cue mix: the strip's tap where OUT is, a dash when it is not in the mix.
    if let Some(StripCue::Send { tap }) = &s.cue {
        out.push((
            cue_tap_text(tap),
            PAD_PT,
            true,
            pad_ink(theme, tap.is_some()),
        ));
    }
    if s.master {
        for word in ["MONO", "DIM", "M", "S"] {
            for on in [false, true] {
                out.push((word.into(), MONITOR_PT, false, monitor_ink(theme, on)));
            }
        }
        out.push((
            s.loudness.0.clone(),
            9.5,
            false,
            token(theme, t::TEXT_MUTED),
        ));
        out.push((
            s.loudness.1.clone(),
            9.5,
            false,
            token(theme, t::TEXT_BRIGHT),
        ));
        out.push((s.out_label.clone(), PAD_PT, true, pad_ink(theme, true)));
    }
    out
}

fn monitor_ink(theme: &Theme, on: bool) -> Colour {
    token(theme, if on { t::INK_DARK } else { t::PAD_INK })
}

impl MixerView {
    fn pad(&self, ctx: &mut PaintCtx, r: Rect, on: bool, colour: Colour) {
        let rf = Rect::new(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0);
        let fill = if on {
            colour
        } else {
            token(ctx.theme(), t::PAD)
        };
        ctx.rounded(rf, 3.0, fill);
        let edge = token(ctx.theme(), t::PAD_EDGE);
        ctx.stroke(
            rf,
            3.0,
            Border {
                width: 1.0,
                colour: edge,
            },
        );
    }

    /// A pad with a glyph on it (`sendpaint::paintGlyphToggle`).
    fn glyph_toggle(
        &mut self,
        ctx: &mut PaintCtx,
        r: Rect,
        text: Option<&Text>,
        on: bool,
        colour: Colour,
        elide: bool,
    ) {
        self.pad(ctx, r, on, colour);
        if let Some((s, size, bold, ink)) = text {
            let area = if elide {
                Rect::new(r.x + 3.0, r.y, r.w - 6.0, r.h)
            } else {
                r
            };
            self.centred(ctx, s, area, *size, *bold, *ink);
        }
    }

    /// One pad in N segments under one caption, each lit on its own (`paintSegmentedToggle`).
    fn segmented(
        &mut self,
        ctx: &mut PaintCtx,
        r: Rect,
        caption: &str,
        segments: &[(bool, Colour)],
    ) {
        if r.w <= 0.0 || segments.is_empty() {
            return;
        }
        let n = segments.len();
        let rf = Rect::new(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0);
        let edge_x = |i: usize| (r.x + (r.w * i as f32 / n as f32).round()).round();
        let pad = token(ctx.theme(), t::PAD);
        let theme = ctx.theme().clone();
        for (i, (on, colour)) in segments.iter().enumerate() {
            let seg = Rect::new(edge_x(i), r.y, edge_x(i + 1) - edge_x(i), r.h);
            ctx.push_clip(seg, 0.0);
            ctx.rounded(rf, 3.0, if *on { *colour } else { pad });
            ctx.pop_clip();
        }
        let edge = token(&theme, t::PAD_EDGE);
        ctx.stroke(
            rf,
            3.0,
            Border {
                width: 1.0,
                colour: edge,
            },
        );
        for i in 1..n {
            ctx.fill(Rect::new(edge_x(i) - 0.5, rf.y, 1.0, rf.h), edge);
        }
        for (i, (on, _)) in segments.iter().enumerate() {
            let seg = Rect::new(edge_x(i), r.y, edge_x(i + 1) - edge_x(i), r.h);
            ctx.push_clip(seg, 0.0);
            if let Some(l) = self.text(caption, ROUTING_PT, true, pad_ink(&theme, *on)) {
                ctx.text(
                    &l,
                    Point::new(
                        r.x + (r.w - l.width()) / 2.0,
                        r.y + (r.h - l.height()) / 2.0,
                    ),
                );
            }
            ctx.pop_clip();
        }
    }

    /// FX and its power switch as one pad (`sendpaint::paintFxPad`); stacked on a strip, side by
    /// side on the master's row.
    fn fx_pad(&mut self, ctx: &mut PaintCtx, r: Rect, fx: &FxPad, vertical: bool) {
        if r.w <= 0.0 {
            return;
        }
        let theme = ctx.theme().clone();
        let (fx_half, power) = if vertical {
            let h = (r.h / 2.0).floor();
            (
                Rect::new(r.x, r.y, r.w, h),
                Rect::new(r.x, r.y + h, r.w, r.h - h),
            )
        } else {
            let w = (r.w / 2.0).floor();
            (
                Rect::new(r.x, r.y, w, r.h),
                Rect::new(r.x + w, r.y, r.w - w, r.h),
            )
        };
        let rf = Rect::new(r.x + 0.5, r.y + 0.5, r.w - 1.0, r.h - 1.0);
        let colour = crate::fx_pad_paint::colour(&theme, fx);
        let pad = token(&theme, t::PAD);
        ctx.push_clip(fx_half, 0.0);
        ctx.rounded(rf, 3.0, if fx.lit { colour } else { pad });
        ctx.pop_clip();
        ctx.push_clip(power, 0.0);
        ctx.rounded(
            rf,
            3.0,
            if fx.bypassed {
                token(&theme, t::FX_BYPASSED)
            } else {
                pad
            },
        );
        ctx.pop_clip();
        let edge = token(&theme, t::PAD_EDGE);
        ctx.stroke(
            rf,
            3.0,
            Border {
                width: 1.0,
                colour: edge,
            },
        );
        if vertical {
            ctx.fill(Rect::new(rf.x, power.y, rf.w, 1.0), edge);
        } else {
            ctx.fill(Rect::new(power.x, rf.y, 1.0, rf.h), edge);
        }
        let size = (fx_half.h - 4.0).clamp(8.0, 11.0).floor();
        self.centred(
            ctx,
            crate::fx_pad_paint::glyph(fx),
            fx_half,
            size,
            true,
            pad_ink(&theme, fx.lit),
        );
        if fx.missing {
            crate::fx_pad_paint::missing_dot(ctx, fx_half);
        }
        power_glyph(ctx, power, pad_ink(&theme, fx.bypassed));
    }

    /// The rows of strip `s` its skin does not draw.
    pub(crate) fn paint_rows(&mut self, ctx: &mut PaintCtx, s: &StripDraw) {
        let theme = ctx.theme().clone();
        let r = &s.rects;
        if !r.phase.is_empty() {
            let b = rect(r.phase);
            let on = s.phase;
            let fill = if on {
                token(&theme, t::ACCENT)
            } else {
                token(&theme, t::PIP_OFF)
            };
            ctx.rounded(b, 3.0, fill);
            let ink = if on {
                crate::mixer::pip_ink(&theme, t::ACCENT)
            } else {
                token(&theme, t::PAD_INK)
            };
            self.centred(ctx, "\u{d8}", b, 11.0, false, ink);
        }
        if !r.fx.is_empty() {
            self.fx_pad(ctx, rect(r.fx), &s.fx, !s.master);
            if s.always_live {
                let p = rect(r.fx);
                let ring = Rect::new(p.x + 0.5, p.y + 0.5, p.w - 1.0, p.h - 1.0);
                crate::fx_pad_paint::always_live_ring(ctx, ring);
            }
        }
        if !r.width.is_empty() {
            let colours = crate::mixer_skin_theme::SkinColours::of(&theme, self.scene.skin.id);
            let row = rect(r.width);
            crate::mixer_paint::paint_knob(
                ctx,
                &colours,
                self.scene.skin.look,
                row,
                s.width * 2.0 - 1.0,
            );
        }
        let rt = s.routing;
        let (leaves, arrives, midi) = (
            token(&theme, t::ROUTE_LEAVES),
            token(&theme, t::ACCENT),
            token(&theme, t::MIDI),
        );
        if !r.sends_pad.is_empty() {
            let (a, b) = (r.sends_pad, r.receives_pad);
            let sr = rect(zonus_app_core::geometry::Rect::new(
                a.x,
                a.y,
                b.right() - a.x,
                a.h,
            ));
            self.segmented(
                ctx,
                sr,
                "S/R",
                &[(rt.sends, leaves), (rt.receives, arrives)],
            );
            self.segmented(
                ctx,
                rect(r.in_pad),
                "IN",
                &[(rt.audio_in, arrives), (rt.midi_in, midi)],
            );
        }
        if s.master {
            if !r.out_pad.is_empty() {
                let text = (s.out_label.clone(), PAD_PT, true, pad_ink(&theme, true));
                self.glyph_toggle(ctx, rect(r.out_pad), Some(&text), true, leaves, false);
            }
        } else if let (Some(StripCue::Send { tap }), false) = (&s.cue, r.out_pad.is_empty()) {
            // In a cue mix OUT is this send's tap: the strip feeds the bus, not the master.
            let text = (
                cue_tap_text(tap),
                PAD_PT,
                true,
                pad_ink(&theme, tap.is_some()),
            );
            let accent = token(&theme, t::ACCENT);
            self.glyph_toggle(
                ctx,
                rect(r.out_pad),
                Some(&text),
                tap.is_some(),
                accent,
                false,
            );
        } else if !r.out_pad.is_empty() {
            let parent = token(&theme, t::ROUTE_PARENT);
            self.segmented(
                ctx,
                rect(r.out_pad),
                "OUT",
                &[
                    (rt.parent_bus, parent),
                    (rt.hw_sends, leaves),
                    (rt.midi_out, midi),
                ],
            );
        }
        self.paint_inserts(ctx, s);
        for (slot, look) in r.sends.iter().zip(&s.sends) {
            self.send_slot(ctx, rect(*slot), look);
        }
        if let Some((label, lit)) = &s.vca_label {
            let text = (label.clone(), PAD_PT, true, pad_ink(&theme, *lit));
            let vca = token(&theme, t::VCA_ON);
            self.glyph_toggle(ctx, rect(r.vca_slot), Some(&text), *lit, vca, false);
        }
        if s.master {
            self.paint_monitor(ctx, s);
        }
    }

    fn paint_inserts(&mut self, ctx: &mut PaintCtx, s: &StripDraw) {
        let theme = ctx.theme().clone();
        let accent = token(&theme, t::ACCENT);
        for (slot, cell) in s.rects.inserts.iter().zip(&s.inserts) {
            let mut r = rect(*slot);
            let text = insert_text(&theme, cell);
            match cell {
                InsertCell::Empty => self.glyph_toggle(ctx, r, None, false, accent, false),
                InsertCell::More(_) => {
                    self.glyph_toggle(ctx, r, text.as_ref(), true, accent, false)
                }
                InsertCell::Device {
                    depth,
                    role,
                    starved,
                    missing,
                    ..
                } => {
                    // A device in a parallel branch is indented, its branch's letter before it.
                    if *depth > 0 {
                        let d = (10 * depth).min(slot.w / 3) as f32;
                        r = Rect::new(r.x + d, r.y, r.w - d, r.h);
                    }
                    // A device this machine cannot make wears the missing look, as its block in
                    // the FX panel does.
                    if *missing {
                        self.missing_cell(ctx, r, text.as_ref());
                        continue;
                    }
                    let midi = token(&theme, t::MIDI);
                    let colour = match role {
                        InsertRole::Instrument => midi,
                        InsertRole::MidiFx => with_alpha(midi, 0.55),
                        InsertRole::Audio => accent,
                    };
                    self.glyph_toggle(ctx, r, text.as_ref(), !starved, colour, true);
                }
            }
        }
        // The devices' own miniatures, as pixels they drew (C++ `paintInsertColumn`): the ground
        // first, so a device that has drawn nothing yet leaves a dark well, not the strip.
        let well = token(&theme, t::INK_DARK);
        for (r, device) in &s.minis {
            let r = rect(*r);
            ctx.fill(r, well);
            if let Some(id) = self.minis.get(device) {
                ctx.image(r, *id);
            }
        }
    }

    /// A missing device's position (C++ `missingmark::paintBody` and `paintLabel`): hatched, its
    /// name on the left and "missing" on the right when there is room for both, else the name.
    fn missing_cell(&mut self, ctx: &mut PaintCtx, r: Rect, name: Option<&Text>) {
        crate::missing_mark::paint_body(ctx, r, 3.0, 1.0);
        let theme = ctx.theme().clone();
        let inner = Rect::new(r.x + 4.0, r.y, r.w - 8.0, r.h);
        let tag_ink = token(&theme, fxt::MISSING_TAG);
        let mut room = inner.w;
        if let Some(tag) = self.text(MISSING, MISSING_PT, true, tag_ink) {
            let tw = tag.width() + 6.0;
            if inner.w >= tw + 40.0 {
                let at = Point::new(
                    inner.right() - tag.width(),
                    r.y + (r.h - tag.height()) / 2.0,
                );
                ctx.text(&tag, at);
                room -= tw;
            }
        }
        if let Some((s, size, bold, ink)) = name
            && let Some(l) = self.text(s, *size, *bold, *ink)
        {
            ctx.push_clip(Rect::new(inner.x, r.y, room, r.h), 0.0);
            ctx.text(&l, Point::new(inner.x, r.y + (r.h - l.height()) / 2.0));
            ctx.pop_clip();
        }
    }

    /// One send position (`sendpaint::paintSendSlot`).
    fn send_slot(&mut self, ctx: &mut PaintCtx, r: Rect, look: &SendLook) {
        let theme = ctx.theme().clone();
        let leaves = token(&theme, t::ROUTE_LEAVES);
        let texts = send_texts(&theme, look);
        let core =
            zonus_app_core::geometry::Rect::new(r.x as i32, r.y as i32, r.w as i32, r.h as i32);
        if look.kind == SendKind::More {
            self.glyph_toggle(ctx, r, texts.first(), true, token(&theme, t::ACCENT), false);
            ctx.fill(
                Rect::new(r.x, r.y + 2.0, sg::EDGE_W as f32, r.h - 4.0),
                leaves,
            );
            return;
        }
        self.pad(ctx, r, false, leaves);
        let tag_chars = if look.muted {
            1
        } else {
            look.tag.chars().count() as i32
        };
        let parts = sg::parts_of(core, sg::tag_width_for(tag_chars));
        let edge = rect(parts.edge.reduced(0, 2));
        if look.kind == SendKind::Empty {
            ctx.fill(edge, with_alpha(leaves, 0.35));
            return;
        }
        let muted = token(&theme, t::TEXT_MUTED);
        ctx.fill(edge, if look.muted { muted } else { leaves });
        if !parts.tag.is_empty() {
            let chip = rect(parts.tag);
            let fill = token(
                &theme,
                if look.muted {
                    t::SEND_MUTE
                } else {
                    t::PAD_EDGE
                },
            );
            ctx.rounded(chip, 2.0, fill);
            if let Some((tag, size, bold, ink)) = texts.get(2) {
                self.centred(ctx, tag, chip, *size, *bold, *ink);
            }
        }
        if let Some((name, size, bold, ink)) = texts.first() {
            let area = rect(parts.name);
            if let Some(l) = self.text(name, *size, *bold, *ink) {
                ctx.push_clip(area, 0.0);
                ctx.text(&l, Point::new(area.x, area.y + (area.h - l.height()) / 2.0));
                ctx.pop_clip();
            }
        }
        if !parts.db.is_empty()
            && let Some((db, size, bold, ink)) = texts.get(1)
            && let Some(l) = self.text(db, *size, *bold, *ink)
        {
            let area = rect(parts.db);
            ctx.text(
                &l,
                Point::new(
                    area.x + area.w - l.width(),
                    area.y + (area.h - l.height()) / 2.0,
                ),
            );
        }
        let bar = rect(parts.bar);
        ctx.fill(bar, token(&theme, mt::GROOVE));
        let fill = sg::bar_fill(&parts.bar, look.level) as f32;
        ctx.fill(
            Rect::new(bar.x, bar.y, fill, bar.h),
            if look.muted { muted } else { leaves },
        );
        let unity = sg::bar_fill(&parts.bar, look.unity) as f32;
        ctx.fill(
            Rect::new(bar.x + unity, bar.y - 2.0, 1.0, bar.h + 2.0),
            token(&theme, t::TEXT_SECONDARY),
        );
    }

    /// MONO, DIM, the correlation meter and the loudness (`MixerView::paint`'s master section).
    fn paint_monitor(&mut self, ctx: &mut PaintCtx, s: &StripDraw) {
        let theme = ctx.theme().clone();
        let r = &s.rects;
        // A cue bus in the column: its M and S where MONO and DIM are.
        let bus = crate::mixer_paint::is_cue_bus(s);
        let words = if bus {
            [
                (r.mono, "M", s.mono, t::PIP_MUTE),
                (r.dim, "S", s.dim, t::PIP_SOLO),
            ]
        } else {
            [
                (r.mono, "MONO", s.mono, t::ACCENT),
                (r.dim, "DIM", s.dim, t::PIP_MUTE),
            ]
        };
        for (b, word, on, lit) in words {
            if b.is_empty() {
                continue;
            }
            let b = rect(b);
            let fill = if on {
                token(&theme, lit)
            } else {
                token(&theme, t::PIP_OFF)
            };
            ctx.rounded(b, 3.0, fill);
            self.centred(ctx, word, b, MONITOR_PT, false, monitor_ink(&theme, on));
        }
        if bus && !r.correlation.is_empty() {
            // The correlation measures the main output; the bus's pan stands there instead.
            // Over the correlation and the loudness, both blank in a cue mix.
            let skin = self.scene.skin;
            let knob = zonus_app_core::mixer_cue::cue_pan_rect(r, skin.metrics.pan_h);
            let colours = crate::mixer_skin_theme::SkinColours::of(&theme, skin.id);
            crate::mixer_paint::paint_knob(ctx, &colours, skin.look, rect(knob), s.pan);
        } else if !r.correlation.is_empty() {
            let colours = crate::mixer_skin_theme::SkinColours::of(&theme, self.scene.skin.id);
            correlation(ctx, rect(r.correlation), s.correlation, &colours);
        }
        if !r.loudness.is_empty() {
            let a = rect(r.loudness);
            let half = (a.h / 2.0).floor();
            let (m, i) = &s.loudness;
            self.centred(
                ctx,
                m,
                Rect::new(a.x, a.y, a.w, half),
                9.5,
                false,
                token(&theme, t::TEXT_MUTED),
            );
            self.centred(
                ctx,
                i,
                Rect::new(a.x, a.y + half, a.w, a.h - half),
                9.5,
                false,
                token(&theme, t::TEXT_BRIGHT),
            );
        }
    }
}

/// The power symbol: a ring open at the top with a stroke through the gap (`drawPowerGlyph`).
fn power_glyph(ctx: &mut PaintCtx, r: Rect, ink: Colour) {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let radius = (r.w.min(r.h) * 0.26).max(3.0);
    let pi = std::f32::consts::PI;
    let n = 24;
    let points: Vec<Point> = (0..=n)
        .map(|i| {
            let a = pi * 0.22 + (pi * 1.78 - pi * 0.22) * i as f32 / n as f32;
            Point::new(cx + radius * a.sin(), cy - radius * a.cos())
        })
        .collect();
    ctx.polyline(&points, 1.4, ink);
    ctx.fill(
        Rect::new(cx - 0.7, cy - radius * 1.35, 1.4, radius * 1.25),
        ink,
    );
}

/// The phase correlation, filled from the centre toward -1 (left) or +1 (right), red when out of
/// phase, amber near 0, green in phase (`meterlook::drawCorrelation`).
fn correlation(ctx: &mut PaintCtx, a: Rect, corr: f32, c: &crate::mixer_skin_theme::SkinColours) {
    use crate::mixer_skin_theme::Role;
    ctx.fill(a, c.get(Role::Trough));
    let cx = a.x + a.w / 2.0;
    let half = a.w * 0.5 - 2.0;
    let v = corr.clamp(-1.0, 1.0);
    let x = cx + v * half;
    let zone = if v < -0.1 {
        c.get(Role::High)
    } else if v < 0.3 {
        c.get(Role::Mid)
    } else {
        c.get(Role::Low)
    };
    let (from, to) = if x >= cx { (cx, x) } else { (x, cx) };
    ctx.fill(Rect::new(from, a.y + 1.0, to - from, a.h - 2.0), zone);
    let line = c.get(Role::ScaleText);
    ctx.fill(Rect::new(cx - 0.5, a.y, 1.0, a.h), line);
    ctx.stroke(
        a,
        0.0,
        Border {
            width: 1.0,
            colour: with_alpha(line, 0.4),
        },
    );
}

/// A cue strip's tap pad: the tap, or a dash for a track not in the mix (no send, no tap).
fn cue_tap_text(tap: &Option<String>) -> String {
    tap.clone().unwrap_or_else(|| "\u{2013}".into())
}
