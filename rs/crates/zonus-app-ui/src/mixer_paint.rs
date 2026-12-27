//! The mixer's skins painted (C++ `ModernMixerSkin`, `AnalogMixerSkin`, `faderlook`, `meterlook`,
//! `knoblook` and `AnalogKnobLookAndFeel`): a strip's ground, name, knob, fader, meter and
//! read-outs from the numbers app-core worked out, in the skin's colours (`mixer_skin_theme`). Each
//! skin's painter differs only where the C++ skins differ; everything shared is drawn once.

use zonus_app_core::fader_look::FaderDraw;
use zonus_app_core::geometry::Rect as CoreRect;
use zonus_app_core::meter_look::{BarFill, CLIP_H, HOLD_H, MeterDraw};
use zonus_app_core::meter_style as ms;
use zonus_app_core::mixer::{MixerScene, StripDraw};
use zonus_app_core::mixer_cue::StripCue;
use zonus_app_core::mixer_skin::SkinLook;
use zonus_ui::{
    Border, Colour, FaderColours, FaderLook, FaderMark, KnobColours, Paint, PaintCtx, Point, Rect,
    Theme, WidgetState, readable_ink,
};

use crate::colours::{brighter, from_argb, with_alpha};
use crate::mixer::MixerView;
use crate::mixer_skin_theme::{Role, SkinColours};
use crate::theme::tokens as t;

/// Where the bar's gradient turns amber.
const AMBER_AT: f32 = 0.72;

/// Text sizes, as the C++ skins set them.
pub(crate) const NAME_PT: f32 = 11.0;
pub(crate) const BAND_PT: f32 = 9.0;
pub(crate) const HEADER_PT: f32 = 12.0;
pub(crate) const FADER_PT: f32 = 11.0;
pub(crate) const SCALE_PT: f32 = 10.0;
pub(crate) const PEAK_PT: f32 = 9.0;
pub(crate) const PIP_PT: f32 = 11.0;
/// A separator's caption (C++ `uiFont (10.0f, true)`).
pub(crate) const SEPARATOR_PT: f32 = 10.0;
/// The layout's name in the header (C++ `layoutNameFont`).
pub(crate) const LAYOUT_PT: f32 = 10.5;
pub(crate) const CABLE_PT: f32 = 10.0;

/// The gain read-out's size on `look`; the pan one is 10 on both.
pub(crate) fn gain_pt(look: SkinLook) -> f32 {
    match look {
        SkinLook::Modern => 10.0,
        SkinLook::Analog => 11.0,
    }
}

pub(crate) fn rect(r: CoreRect) -> Rect {
    Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32)
}

fn token(theme: &Theme, name: &str) -> Colour {
    theme.colour(name, zonus_ui::WidgetState::default())
}

/// The ink a name reads in on its tape: the darker or the lighter, by contrast (C++ `inkOn`).
pub(crate) fn ink_on(theme: &Theme, fill: Colour) -> Colour {
    readable_ink(fill, token(theme, t::INK_DARK), token(theme, t::TEXT))
}

/// Every text a scene draws, with its size, weight and ink, so the view lays them out once.
pub(crate) fn texts(theme: &Theme, scene: &MixerScene) -> Vec<(String, f32, bool, Colour)> {
    let c = SkinColours::of(theme, scene.skin.id);
    let look = scene.skin.look;
    let mut out = vec![(
        scene.header_label.clone(),
        HEADER_PT,
        false,
        c.get(Role::HeaderText),
    )];
    // The separators' captions, turned in their columns.
    let sep_ink = token(theme, t::TEXT_SECONDARY);
    for (_, label, _) in &scene.separators {
        out.push((label.clone(), SEPARATOR_PT, true, sep_ink));
    }
    // The layout's name: the accent for a named one, muted for the default.
    let (_, name, named) = &scene.layout;
    let ink = token(theme, if *named { t::ACCENT } else { t::TEXT_MUTED });
    out.push((name.clone(), LAYOUT_PT, *named, ink));
    // A cable's label, as the header column lays it out (its chip rides the screen overlay).
    if let Some(cable) = &scene.cable {
        let ink = token(theme, t::TEXT);
        out.extend(cable.label.iter().map(|l| (l.clone(), CABLE_PT, true, ink)));
    }
    for (cap, lit) in crate::mixer::PIPS {
        out.push((cap.to_string(), PIP_PT, false, token(theme, t::PAD_INK)));
        out.push((
            cap.to_string(),
            PIP_PT,
            false,
            crate::mixer::pip_ink(theme, lit),
        ));
    }
    for s in &scene.strips {
        let name_ink = if is_cue_bus(s) {
            token(theme, t::ACCENT)
        } else if s.master {
            c.get(Role::MasterName)
        } else {
            ink_on(theme, from_argb(s.colour))
        };
        out.push((s.name.clone(), NAME_PT, true, name_ink));
        if let Some((col, Some(n))) = &s.band {
            out.push((n.clone(), BAND_PT, true, ink_on(theme, from_argb(*col))));
        }
        out.push((
            s.gain_label.clone(),
            gain_pt(look),
            false,
            c.get(Role::Readout),
        ));
        if let Some(p) = &s.pan_label {
            out.push((p.clone(), 10.0, false, c.get(Role::ReadoutDim)));
        }
        let peak = if s.meter.peak_clipped {
            c.get(Role::High)
        } else {
            c.get(Role::PeakInk)
        };
        out.push((s.meter.peak_label.clone(), PEAK_PT, false, peak));
        for m in &s.fader.marks {
            out.push((m.label.clone(), FADER_PT, true, c.get(Role::FaderText)));
        }
        for tk in &s.meter.ticks {
            out.push((tk.label.clone(), SCALE_PT, true, c.get(Role::ScaleText)));
        }
        out.extend(crate::mixer_paint_rows::row_texts(theme, s));
    }
    out
}

/// A horizontal line `w` thick from x0 to x1 at y, square-ended.
fn hline(ctx: &mut PaintCtx, x0: f32, x1: f32, y: f32, w: f32, c: Colour) {
    ctx.fill(Rect::new(x0, y - w / 2.0, x1 - x0, w), c);
}

/// The pan knob at `pan` (-1..1) in `a`: zonus-ui's compact knob, bipolar with its centre
/// marked. Modern draws it in the theme's knob tokens; an analog skin in its own colours, the cap
/// in the skin's colour and the ring lit in its legend ink.
pub(crate) fn paint_knob(ctx: &mut PaintCtx, c: &SkinColours, look: SkinLook, a: Rect, pan: f32) {
    let proportion = (pan.clamp(-1.0, 1.0) + 1.0) * 0.5;
    let knob = zonus_ui::KnobLook::COMPACT.bipolar();
    match look {
        SkinLook::Modern => {
            let b = Rect::new(a.x + 4.0, a.y + 4.0, a.w - 8.0, a.h - 8.0);
            zonus_ui::paint_knob(ctx, b, proportion, knob, WidgetState::default());
        }
        SkinLook::Analog => {
            let b = Rect::new(a.x + 3.0, a.y + 3.0, a.w - 6.0, a.h - 6.0);
            let (edge, cap) = (c.get(Role::KnobTrack), c.get(Role::KnobFill));
            let colours = KnobColours {
                ring: edge,
                lit: c.get(Role::KnobLit),
                gap: edge,
                cap: brighter(cap, 0.18),
                cap_shade: cap.darker(0.28),
                needle: c.get(Role::KnobPointer),
                detent_off: c.get(Role::KnobTick),
            };
            zonus_ui::paint_knob_in(ctx, b, proportion, knob, &colours);
        }
    }
}

impl MixerView {
    /// `text` right-aligned in `r`, centred on its height, never clipped (the numbers fit).
    fn right_aligned(
        &self,
        ctx: &mut PaintCtx,
        text: &str,
        r: Rect,
        size: f32,
        bold: bool,
        ink: Colour,
    ) {
        if let Some(l) = self.text(text, size, bold, ink) {
            ctx.text(
                &l,
                Point::new(r.x + r.w - l.width(), r.y + (r.h - l.height()) / 2.0),
            );
        }
    }

    /// The panel's ground and its header band (`paintPanelBackground`).
    pub(crate) fn paint_panel(&mut self, ctx: &mut PaintCtx, c: &SkinColours, size: Rect) {
        let header = rect(self.scene.header);
        ctx.fill(size, c.get(Role::Panel));
        if self.scene.skin.look == SkinLook::Analog {
            ctx.fill(header, c.get(Role::HeaderBand));
        }
        let label = self.scene.header_label.clone();
        if let Some(l) = self.text(&label, HEADER_PT, false, c.get(Role::HeaderText)) {
            ctx.text(
                &l,
                Point::new(header.x, header.y + (header.h - l.height()) / 2.0),
            );
        }
        let theme = ctx.theme().clone();
        let (slot, name, named) = self.scene.layout.clone();
        let ink = token(&theme, if named { t::ACCENT } else { t::TEXT_MUTED });
        if let Some(l) = self.text(&name, LAYOUT_PT, named, ink) {
            let s = rect(slot);
            ctx.push_clip(s, 0.0);
            ctx.text(
                &l,
                Point::new(s.x, (s.y + (s.h - l.height()) / 2.0).round()),
            );
            ctx.pop_clip();
        }
    }

    /// A layout's separator columns: the window's ground, a tinted bar and the caption turned to
    /// read bottom to top, centred (C++ `paintStrips`; a horizontal one would need a strip's width,
    /// the width this row exists not to take).
    pub(crate) fn paint_separators(&mut self, ctx: &mut PaintCtx) {
        let theme = ctx.theme().clone();
        let ground = token(&theme, t::INK_DARK);
        for (r, label, colour) in self.scene.separators.clone() {
            let col = rect(r);
            ctx.fill(col, ground);
            let tint = if colour != 0 {
                from_argb(colour)
            } else {
                token(&theme, t::PAD_EDGE)
            };
            let inset = (zonus_app_core::mixer_layouts::SEPARATOR_W / 2 - 1) as f32;
            let (top, bottom) = (col.y + 6.0, col.bottom() - 6.0);
            let bar = |ctx: &mut PaintCtx, from: f32, to: f32| {
                if to > from {
                    let w = (col.w - 2.0 * inset).max(1.0);
                    ctx.fill(Rect::new(col.x + inset, from, w, to - from), tint);
                }
            };
            let ink = token(&theme, t::TEXT_SECONDARY);
            let Some(l) = self.text(&label, SEPARATOR_PT, true, ink) else {
                bar(ctx, top, bottom);
                continue;
            };
            // The turned box is the layout's height wide and its width tall, centred. The bar
            // stops short of it on both sides: drawn through the caption, the two run together
            // (the person, 2026-10-23; C++ drew the caption over the bar).
            let origin = Point::new(
                (col.x + (col.w - l.height()) / 2.0).round(),
                (col.y + (col.h - l.width()) / 2.0).round(),
            );
            const GAP: f32 = 4.0;
            bar(ctx, top, origin.y - GAP);
            bar(ctx, origin.y + l.width() + GAP, bottom);
            ctx.text_turned(&l, origin, zonus_ui::TextTurn::CounterClockwise);
        }
    }

    /// One strip, as its skin draws it.
    pub(crate) fn paint_skinned_strip(
        &mut self,
        ctx: &mut PaintCtx,
        c: &SkinColours,
        s: &StripDraw,
    ) {
        let look = self.scene.skin.look;
        let r = &s.rects;
        let body = rect(r.strip.reduced(1, 1));
        let track = from_argb(s.colour);
        match (look, s.master) {
            (SkinLook::Modern, false) => {
                ctx.fill(body, c.get(Role::Strip));
                if s.selected {
                    ctx.stroke(
                        body,
                        0.0,
                        Border {
                            width: 1.0,
                            colour: c.get(Role::StripEdge),
                        },
                    );
                }
            }
            (SkinLook::Modern, true) => ctx.fill(body, c.get(Role::Master)),
            (SkinLook::Analog, false) => {
                ctx.fill(body, c.get(Role::Strip));
                let (edge, w) = if s.selected {
                    (brighter(track, 0.3), 2.0)
                } else {
                    (c.get(Role::StripEdge), 1.0)
                };
                ctx.stroke(
                    body,
                    0.0,
                    Border {
                        width: w,
                        colour: edge,
                    },
                );
                ctx.fill(Rect::new(body.x, body.y, body.w, 3.0), track);
            }
            (SkinLook::Analog, true) => {
                ctx.fill(body, c.get(Role::Master));
                ctx.stroke(
                    body,
                    0.0,
                    Border {
                        width: 1.0,
                        colour: c.get(Role::StripEdge),
                    },
                );
                ctx.fill(
                    Rect::new(body.x, body.y, body.w, 3.0),
                    c.get(Role::MasterTop),
                );
            }
        }
        // One veil, two reasons: a hidden strip peeked at, and, lighter, one not in the cue mix (a
        // strip that is both reads as more removed than either).
        let veil = ctx
            .theme()
            .colour(t::INK_DARK, zonus_ui::WidgetState::default());
        if s.hidden {
            ctx.fill(body, with_alpha(veil, 0.55));
        }
        if matches!(s.cue, Some(StripCue::Send { tap: None })) {
            ctx.fill(body, with_alpha(veil, 0.38));
        }
        // The master's selection is the accent on every skin (`MixerView::paint`); a cue bus in
        // the column is framed in it, 2 px.
        if is_cue_bus(s) {
            let accent = ctx
                .theme()
                .colour(t::ACCENT, zonus_ui::WidgetState::default());
            ctx.stroke(
                body,
                0.0,
                Border {
                    width: 2.0,
                    colour: accent,
                },
            );
        } else if s.master && s.selected {
            let accent = ctx
                .theme()
                .colour(t::ACCENT, zonus_ui::WidgetState::default());
            ctx.stroke(
                body,
                0.0,
                Border {
                    width: 1.0,
                    colour: accent,
                },
            );
        }
        self.paint_band(ctx, s);
        self.paint_name(ctx, c, look, s);
        // Under the controls: they still work, and the lit M or S says why.
        if s.silenced {
            ctx.fill(body, crate::arrangement_strips::silenced_veil(ctx));
        }
        if !r.pan.is_empty() {
            paint_knob(ctx, c, look, rect(r.pan), s.pan);
        }
        self.paint_pips(ctx, s);
        self.paint_rows(ctx, s);
        self.paint_fader(ctx, c, &s.fader, r.fader);
        self.paint_meter(ctx, c, &s.meter);
        self.paint_readouts(ctx, c, look, s);
    }

    /// The folder band: the outermost folder's colour, its name where its run begins.
    fn paint_band(&mut self, ctx: &mut PaintCtx, s: &StripDraw) {
        let Some((col, name)) = &s.band else {
            return;
        };
        let band = rect(s.rects.band);
        let fill = from_argb(*col);
        let strip = Rect::new(band.x, band.y, band.w, band.h - 2.0);
        ctx.fill(strip, fill);
        if let Some(n) = name {
            let ink = ink_on(ctx.theme(), fill);
            if let Some(l) = self.text(n, BAND_PT, true, ink) {
                ctx.push_clip(strip, 0.0);
                ctx.text(
                    &l,
                    Point::new(band.x + 3.0, strip.y + (strip.h - l.height()) / 2.0),
                );
                ctx.pop_clip();
            }
        }
    }

    /// The name on its tape: Modern rounds it, the analog skins edge it.
    fn paint_name(&mut self, ctx: &mut PaintCtx, c: &SkinColours, look: SkinLook, s: &StripDraw) {
        let area = rect(s.rects.name);
        let tape = Rect::new(area.x + 1.0, area.y, area.w - 2.0, area.h);
        let ink = if is_cue_bus(s) {
            // A cue mix names its bus in the accent where the eye looks for the master.
            ctx.theme()
                .colour(t::ACCENT, zonus_ui::WidgetState::default())
        } else if s.master {
            c.get(Role::MasterName)
        } else {
            let fill = from_argb(s.colour);
            match look {
                SkinLook::Modern => ctx.rounded(tape, 3.0, fill),
                SkinLook::Analog => {
                    ctx.fill(tape, fill);
                    ctx.stroke(
                        tape,
                        0.0,
                        Border {
                            width: 1.0,
                            colour: c.get(Role::NameEdge),
                        },
                    );
                }
            }
            ink_on(ctx.theme(), fill)
        };
        let inner = Rect::new(area.x + 3.0, area.y, area.w - 6.0, area.h);
        self.centred(ctx, &s.name.clone(), inner, NAME_PT, true, ink);
    }

    /// I, R, M and S: the app's buttons on every skin, as C++'s TextButtons are.
    fn paint_pips(&mut self, ctx: &mut PaintCtx, s: &StripDraw) {
        let off = ctx
            .theme()
            .colour(t::PIP_OFF, zonus_ui::WidgetState::default());
        for (i, (cap, lit)) in crate::mixer::PIPS.iter().enumerate() {
            let b = s.rects.buttons[i];
            if b.is_empty() {
                continue;
            }
            let b = rect(b);
            let on = s.switches[i];
            let theme = ctx.theme().clone();
            ctx.rounded(b, 3.0, if on { token(&theme, lit) } else { off });
            let ink = if on {
                crate::mixer::pip_ink(&theme, lit)
            } else {
                token(&theme, t::PAD_INK)
            };
            self.centred(ctx, cap, b, PIP_PT, false, ink);
        }
        // Solo-safe: a thin ring inside S, following its corner (C++ `SoloButton::paintButton`).
        let solo = s.rects.buttons[3];
        if s.solo_safe && !solo.is_empty() {
            let r = rect(solo);
            let ring = Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0);
            let colour = token(&ctx.theme().clone(), t::PIP_SOLO);
            ctx.stroke(ring, 2.0, Border { width: 1.0, colour });
        }
    }

    /// The fader: zonus-ui's console fader (`paint_fader`, the C++ `faderlook::drawVerticalFader`)
    /// with the dB marks left of the cap, 0 dB its default and a VCA's second mark. Modern draws it
    /// in the theme's fader tokens, its groove lit to the level heard and 0 dB lit on the value in
    /// the knob's lit ring; an analog skin in its own colours, unlit, as a console's.
    fn paint_fader(&mut self, ctx: &mut PaintCtx, c: &SkinColours, f: &FaderDraw, area: CoreRect) {
        let ink = c.get(Role::FaderText);
        let labels: Vec<Option<zonus_ui::TextLayout>> = f
            .marks
            .iter()
            .map(|m| self.text(&m.label, FADER_PT, true, ink))
            .collect();
        let scale: Vec<FaderMark> = f
            .marks
            .iter()
            .zip(&labels)
            .map(|(m, l)| FaderMark {
                proportion: m.proportion,
                label: l.as_ref(),
            })
            .collect();
        let modern = self.scene.skin.look == SkinLook::Modern;
        let look = FaderLook {
            scale: &scale,
            default: f.unity(),
            second: f.heard,
            fill: modern,
        };
        let r = rect(area);
        if modern {
            zonus_ui::paint_fader(ctx, r, f.proportion, look, WidgetState::default());
        } else {
            let unity = c.get(Role::UnityTick);
            let colours = FaderColours {
                groove: c.get(Role::Groove),
                groove_edge: c.get(Role::GrooveEdge),
                fill: unity,
                tick: c.get(Role::Tick),
                detent_off: unity,
                cap: c.get(Role::Cap),
                cap_edge: c.get(Role::CapEdge),
                index: c.get(Role::Index),
            };
            zonus_ui::paint_fader_in(ctx, r, f.proportion, look, &colours);
        }
    }

    /// The scale, the bars, the gain-reduction lane and the held peak (`meterlook`).
    fn paint_meter(&mut self, ctx: &mut PaintCtx, c: &SkinColours, m: &MeterDraw) {
        if m.scale.h < 20 {
            return;
        }
        let scale_ink = c.get(Role::ScaleText);
        let right = (m.scale.x + m.scale.w) as f32;
        for tk in &m.ticks {
            hline(ctx, right - 3.0, right, tk.y as f32, 1.0, scale_ink);
            self.right_aligned(
                ctx,
                &tk.label,
                rect(tk.label_rect),
                SCALE_PT,
                true,
                scale_ink,
            );
        }
        let (trough, low, mid, high) = (
            c.get(Role::Trough),
            c.get(Role::Low),
            c.get(Role::Mid),
            c.get(Role::High),
        );
        let zone = |norm: f32| [low, mid, high][ms::zone(norm)];
        for b in &m.bars {
            let r = rect(b.rect);
            ctx.fill(r, trough);
            match &b.fill {
                BarFill::Bar { filled } => {
                    paint_gradient_bar(ctx, r, *filled as f32, [low, mid, high]);
                    if let Some(y) = b.hold_y {
                        ctx.fill(
                            Rect::new(r.x, y as f32, r.w, HOLD_H as f32),
                            c.get(Role::Hold),
                        );
                    }
                }
                BarFill::Led { segments, hold } => {
                    for sg in segments {
                        let z = zone(sg.norm);
                        ctx.fill(rect(sg.rect), if sg.lit { z } else { with_alpha(z, 0.13) });
                    }
                    if let Some(h) = hold {
                        ctx.fill(rect(h.rect), brighter(zone(h.norm), 0.5));
                    }
                }
            }
            if let Some(y) = b.overlay_y {
                ctx.fill(
                    Rect::new(r.x, y as f32, r.w, 1.0),
                    with_alpha(c.get(Role::Hold), 0.85),
                );
            }
            if b.clip {
                ctx.fill(Rect::new(r.x, r.y, r.w, CLIP_H as f32), high);
            }
        }
        if let Some(gr) = m.gr {
            let lane = rect(gr.rect);
            ctx.fill(lane, trough);
            if gr.filled > 0 {
                ctx.fill(Rect::new(lane.x, lane.y, lane.w, gr.filled as f32), mid);
            }
        }
        let ink = if m.peak_clipped {
            high
        } else {
            c.get(Role::PeakInk)
        };
        self.centred(
            ctx,
            &m.peak_label.clone(),
            rect(m.peak),
            PEAK_PT,
            false,
            ink,
        );
    }

    /// The gain read-out over the pan one, or the gain alone (`paintReadouts`).
    fn paint_readouts(
        &mut self,
        ctx: &mut PaintCtx,
        c: &SkinColours,
        look: SkinLook,
        s: &StripDraw,
    ) {
        if s.rects.readouts.is_empty() {
            return;
        }
        let (gain, pan) =
            zonus_app_core::mixer::readout_halves(s.rects.readouts, s.pan_label.is_some());
        self.centred(
            ctx,
            &s.gain_label.clone(),
            rect(gain),
            gain_pt(look),
            false,
            c.get(Role::Readout),
        );
        if let Some(p) = &s.pan_label {
            self.centred(
                ctx,
                &p.clone(),
                rect(pan),
                10.0,
                false,
                c.get(Role::ReadoutDim),
            );
        }
    }
}

/// The bar's fill, `filled` px up from the bottom: green at the bottom through amber at 72 % to red
/// at the top, a gradient over the whole bar so a colour belongs to a level, not to the fill.
fn paint_gradient_bar(ctx: &mut PaintCtx, bar: Rect, filled: f32, [low, mid, high]: [Colour; 3]) {
    if filled <= 0.0 {
        return;
    }
    let bottom = bar.y + bar.h;
    let knee = bottom - AMBER_AT * bar.h;
    let lower = filled.min(AMBER_AT * bar.h);
    ctx.rounded(
        Rect::new(bar.x, bottom - lower, bar.w, lower),
        0.0,
        Paint::Linear {
            from: Point::new(bar.x, bottom),
            to: Point::new(bar.x, knee),
            start: low,
            end: mid,
        },
    );
    if filled > lower {
        ctx.rounded(
            Rect::new(bar.x, bottom - filled, bar.w, filled - lower),
            0.0,
            Paint::Linear {
                from: Point::new(bar.x, knee),
                to: Point::new(bar.x, bar.y),
                start: mid,
                end: high,
            },
        );
    }
}

/// The master column showing a cue bus.
pub(crate) fn is_cue_bus(s: &StripDraw) -> bool {
    matches!(s.cue, Some(StripCue::Bus))
}
