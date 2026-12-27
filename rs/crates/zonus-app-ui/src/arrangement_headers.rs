//! The arrangement's header column: a row per lane with its rails, colour strip, folder glyph and
//! name, and its controls laid out by `TrackSlots` (C++ `TrackHeaderColumnPaint`, `paintSlots`,
//! `paintValueRow`). A press, a drag and a release are reported; what they do is the app's.

use std::collections::HashMap;

use zonus_app_core::arrangement::{HeaderMeter, HeaderRow, HeadersScene, RAIL};
use zonus_app_core::fader_look;
use zonus_app_core::header_values;
use zonus_app_core::track_slots::{Rect as SlotRect, Slot};
use zonus_ui::{
    Border, EventCtx, ImageId, PaintCtx, Phase, Point, PointerButton, PointerEvent, PointerKind,
    Rect, Size, TextLayout, Widget, WidgetCtx, WidgetState,
};

use crate::arrangement_strips::{
    ArrangementAction, Texts, colour, hline, silenced_veil, style, vline, wheel,
};
use crate::colours::{from_argb, with_alpha};
use crate::theme::tokens as t;

/// The header fader's height: its thumb as tall as the pads' row (18 px), and its scale's 7 above
/// it, within the knob's 28 px row.
const FADER_HEIGHT: f32 = 25.0;
/// Its thumb's.
const THUMB: f32 = 18.0;
/// The numbers in the order a row keeps them.
const VALUES: [Slot; 2] = [Slot::PanValue, Slot::GainValue];

/// The fader's band in a cell of its row, centred; the pan knob's ring takes the same height.
fn fader_band(a: Rect) -> Rect {
    let h = a.h.min(FADER_HEIGHT);
    Rect::new(a.x, (a.y + (a.h - h) / 2.0).round(), a.w, h)
}

// --- the header column ------------------------------------------------------------------------

#[derive(Default)]
pub struct Headers {
    scene: HeadersScene,
    names: Vec<TextLayout>,
    /// The disclosure glyphs by collapse state: ▾ expanded, ▸ small children, ▪ collapsed.
    folds: [Option<ImageId>; 3],
    /// The controls' captions, unlit and lit, by caption.
    captions: HashMap<(&'static str, bool), TextLayout>,
    held: bool,
    /// A track's name being typed over it.
    name: crate::name_field::NameField,
    /// A send cable's label and chip, laid out.
    cable_texts: (Option<TextLayout>, Option<TextLayout>),
    /// Each row's pan and dB, laid out, and what they were laid out from.
    values: Vec<[Option<TextLayout>; 2]>,
    value_texts: Texts,
    /// Each row's lost-channels marker text ("2 ch"), laid out.
    lost: Vec<Option<TextLayout>>,
    /// Where the markers were painted, with their tooltips.
    lost_marks: Vec<(Rect, String)>,
    /// A preset dropped on the column, until the app takes it.
    dropped: Option<zonus_app_core::preset_drag::PresetDrag>,
}

/// The controls' captions and their sizes (C++ `paintSlots`).
const CAPTIONS: [(&str, f32, bool); 11] = [
    ("I", 11.0, false),
    ("R", 11.0, false),
    ("M", 11.0, false),
    ("S", 11.0, false),
    ("FX", 11.0, true),
    // A frozen track's FX pad.
    ("\u{2744}", 11.0, true),
    ("S/R", 10.0, false),
    ("IN", 10.0, false),
    ("OUT", 10.0, false),
    ("VCA", 10.0, false),
    ("\u{d8}", 12.0, false),
];

/// A pip's lit colour, by its letter.
fn pip_lit(caption: &str) -> Option<&'static str> {
    match caption {
        "I" => Some(t::PIP_MONITOR),
        "R" => Some(t::PIP_ARM),
        "M" => Some(t::PIP_MUTE),
        "S" => Some(t::PIP_SOLO),
        _ => None,
    }
}

/// The name's size: 15 bold, a small row's 9 to 12 by its height (C++ `nameFont`).
fn name_size(row: &HeaderRow) -> f32 {
    if row.small {
        (row.height - 6.0).clamp(9.0, 12.0)
    } else {
        15.0
    }
}

fn rect_of(r: SlotRect) -> Rect {
    Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32)
}

impl Headers {
    /// One pad in `segments.len()` segments clipped out of one rounded rectangle, so the outer
    /// corners stay round and the joins square; the caption once per segment, in that segment's
    /// ink (C++ `paintSegmentedToggle`).
    fn segmented(
        &self,
        ctx: &mut PaintCtx,
        a: Rect,
        text: &'static str,
        segments: &[(bool, zonus_ui::Colour)],
        edge: zonus_ui::Colour,
    ) {
        let n = segments.len() as f32;
        // From the pad's own width, not accumulated, so no seam opens between two lit segments.
        let x = |i: usize| (a.x + a.w * i as f32 / n).round();
        let pad = colour(ctx, t::PAD);
        for (i, &(on, c)) in segments.iter().enumerate() {
            let seg = Rect::new(x(i), a.y, x(i + 1) - x(i), a.h);
            ctx.push_clip(seg, 0.0);
            ctx.rounded(a, 3.0, if on { c } else { pad });
            self.caption(ctx, text, on, a);
            ctx.pop_clip();
        }
        ctx.stroke(
            a,
            3.0,
            Border {
                width: 1.0,
                colour: edge,
            },
        );
        for i in 1..segments.len() {
            vline(ctx, x(i), a.y, a.y + a.h, edge);
        }
    }

    fn caption(&self, ctx: &mut PaintCtx, text: &'static str, on: bool, area: Rect) {
        if let Some(l) = self.captions.get(&(text, on)) {
            let p = Point::new(
                (area.x + (area.w - l.width()) / 2.0).round(),
                (area.y + (area.h - l.height()) / 2.0).round(),
            );
            ctx.text(l, p);
        }
    }

    /// I R M S, the FX pad, the routing pads, the pan knob, the fader and Ø (C++ `paintSlots`,
    /// `paintValueRow`).
    fn paint_controls(&self, ctx: &mut PaintCtx, r: &HeaderRow, values: &[Option<TextLayout>; 2]) {
        let s = &r.slots;
        let st = &r.state;
        let off = colour(ctx, t::PIP_OFF);
        let edge = colour(ctx, t::PAD_EDGE);
        let pips = [
            (Slot::Monitor, st.monitoring, t::PIP_MONITOR, "I"),
            (Slot::Arm, st.armed, t::PIP_ARM, "R"),
            (Slot::Mute, st.muted, t::PIP_MUTE, "M"),
            (Slot::Solo, st.soloed, t::PIP_SOLO, "S"),
        ];
        for (slot, on, token, text) in pips {
            let a = s.get(slot);
            if a.is_empty() {
                continue;
            }
            let a = rect_of(a);
            ctx.rounded(a, 3.0, if on { colour(ctx, token) } else { off });
            self.caption(ctx, text, on, a);
        }
        if st.solo_safe && !s.get(Slot::Solo).is_empty() {
            let ring = colour(ctx, t::PIP_MONITOR);
            ctx.stroke(
                rect_of(s.get(Slot::Solo)),
                3.0,
                Border {
                    width: 1.5,
                    colour: ring,
                },
            );
        }

        // FX: what is in the chain, and the switch that runs it, as one pad split down the middle.
        let fx = s.get(Slot::Fx);
        if !fx.is_empty() {
            let a = rect_of(fx);
            let half = (a.w / 2.0).floor();
            let pad = colour(ctx, t::PAD);
            // The most restrictive fact wins (C++ `fxPadState`): frozen, an open panel, effects.
            let on = crate::fx_pad_paint::colour(ctx.theme(), &r.fx);
            ctx.rounded(a, 3.0, pad);
            ctx.push_clip(Rect::new(a.x, a.y, half, a.h), 0.0);
            let shown = r.fx.lit;
            ctx.rounded(a, 3.0, if shown { on } else { pad });
            ctx.pop_clip();
            ctx.push_clip(Rect::new(a.x + half, a.y, a.w - half, a.h), 0.0);
            ctx.rounded(
                a,
                3.0,
                if st.fx_bypassed {
                    colour(ctx, t::FX_BYPASSED)
                } else {
                    pad
                },
            );
            ctx.pop_clip();
            ctx.stroke(
                a,
                3.0,
                Border {
                    width: 1.0,
                    colour: edge,
                },
            );
            vline(ctx, a.x + half, a.y, a.y + a.h, edge);
            let fx_half = Rect::new(a.x, a.y, half, a.h);
            self.caption(ctx, crate::fx_pad_paint::glyph(&r.fx), shown, fx_half);
            if r.fx.missing {
                crate::fx_pad_paint::missing_dot(ctx, fx_half);
            }
            // The power switch: a small ring.
            let d = 7.0;
            let c = Rect::new(
                a.x + half + (a.w - half - d) / 2.0,
                a.y + (a.h - d) / 2.0,
                d,
                d,
            );
            let ink = colour(
                ctx,
                if st.fx_bypassed {
                    t::PAD_INK_LIT
                } else {
                    t::PAD_INK
                },
            );
            ctx.stroke(
                c,
                d / 2.0,
                Border {
                    width: 1.2,
                    colour: ink,
                },
            );
            if st.always_live {
                crate::fx_pad_paint::always_live_ring(ctx, a);
            }
        }

        // The routing pads (C++ `paintRoutingPads`): left arrives, right leaves, in all three.
        let lit = |token: &str| colour(ctx, token);
        let rt = st.routing;
        let (leaves, arrives, midi) = (lit(t::ROUTE_LEAVES), lit(t::ACCENT), lit(t::MIDI));
        let pads = [
            (
                Slot::SendsReceives,
                "S/R",
                vec![(rt.sends, leaves), (rt.receives, arrives)],
            ),
            (
                Slot::Input,
                "IN",
                vec![(rt.audio_in, arrives), (rt.midi_in, midi)],
            ),
            // Three: a track's audio and its MIDI leave independently.
            (
                Slot::Output,
                "OUT",
                vec![
                    (rt.parent_bus, lit(t::ROUTE_PARENT)),
                    (rt.hw_sends, leaves),
                    (rt.midi_out, midi),
                ],
            ),
            (Slot::Vca, "VCA", vec![(rt.vca, lit(t::VCA_ON))]),
        ];
        for (slot, text, segments) in pads {
            let a = s.get(slot);
            if !a.is_empty() {
                self.segmented(ctx, rect_of(a), text, &segments, edge);
            }
        }

        // Pan: zonus-ui's compact knob, its ring as tall as the fader beside it, lowered so its
        // default's dot (the square's top edge) is level with the top of the fader's 0 dB mark
        // (the band's top).
        let pan = s.get(Slot::Pan);
        if !pan.is_empty() {
            let band = fader_band(rect_of(pan));
            let c = band.x + band.w / 2.0;
            let ring = Rect::new(c - band.h / 2.0, band.y, band.h, band.h);
            let square = zonus_ui::knob_rect_for_ring(ring);
            let square = Rect::new(square.x, band.y, square.w, square.h);
            crate::strip_paint::paint_knob(ctx, square, st.pan);
        }

        // The fader: zonus-ui's slider, its fill in the pan knob's lit colour, the mixer's dB
        // marks above it (the side of the knob's default dot) and 0 dB marked as its default.
        let fader = s.get(Slot::Fader);
        if !fader.is_empty() {
            let area = fader_band(rect_of(fader));
            let marks = fader_look::mark_proportions();
            let look = zonus_ui::SliderLook {
                scale: &marks,
                default: Some(fader_look::gain_proportion(1.0)),
                before: true,
            };
            zonus_ui::paint_slider(
                ctx,
                area,
                zonus_ui::Axis::Horizontal,
                fader_look::gain_proportion(st.gain),
                look,
                WidgetState::default(),
            );
        }

        // The numbers, level with the fader's groove: centred in their cells, so a sign or a digit
        // more moves neither the fader nor the number beside it far.
        for (slot, text) in VALUES.into_iter().zip(values) {
            let a = s.get(slot);
            if let Some(l) = text
                && !a.is_empty()
            {
                let band = fader_band(rect_of(a));
                let middle = band.y + band.h - THUMB / 2.0;
                let at = Point::new(
                    (band.x + (band.w - l.width()) / 2.0).round(),
                    (middle - l.height() / 2.0).round(),
                );
                ctx.text(l, at);
            }
        }

        // Ø.
        let phase = s.get(Slot::Phase);
        if !phase.is_empty() {
            let a = rect_of(phase);
            let (w, h) = (a.w.min(22.0), a.h.min(20.0));
            let b = Rect::new(a.x + (a.w - w) / 2.0, a.y + (a.h - h) / 2.0, w, h);
            let fill = if st.phase {
                colour(ctx, t::ACCENT)
            } else {
                off
            };
            ctx.rounded(b, 3.0, fill);
            self.caption(ctx, "\u{d8}", false, b);
        }
    }

    pub fn new(folds: [Option<ImageId>; 3]) -> Self {
        Self {
            folds,
            ..Self::default()
        }
    }

    /// Opens the menu `rows` at the column's point `at`; the choice comes back as
    /// `ArrangementAction::HeaderMenu`.
    pub fn show_menu(
        &mut self,
        ctx: &mut WidgetCtx,
        rows: &[zonus_app_core::menu_rows::MenuRow],
        at: Point,
        icons: &crate::icons::MenuIcons,
    ) {
        crate::context_menu::show(ctx, rows, at, icons);
    }

    /// The cursor over the column, as the app decided from what is under the pointer.
    pub fn set_cursor(&mut self, ctx: &mut WidgetCtx, cursor: Option<zonus_ui::CursorIcon>) {
        ctx.set_cursor(cursor);
    }

    /// Opens the field for a track's name over `rect`.
    pub fn open_name(&mut self, ctx: &mut WidgetCtx, rect: Rect, text: &str) {
        self.name.open(ctx, rect, text);
    }

    /// The preset dropped on the column, taken by the app.
    pub fn take_dropped(&mut self) -> Option<zonus_app_core::preset_drag::PresetDrag> {
        self.dropped.take()
    }

    pub fn set_scene(&mut self, ctx: &mut WidgetCtx, scene: HeadersScene) {
        if scene == self.scene {
            return;
        }
        let theme = ctx.theme().clone();
        let text = theme.colour(t::TEXT, WidgetState::default());
        let accent = theme.colour(t::ACCENT, WidgetState::default());
        if self.captions.is_empty() {
            let (ink, lit, text) = (
                theme.colour(t::PAD_INK, WidgetState::default()),
                theme.colour(t::PAD_INK_LIT, WidgetState::default()),
                theme.colour(t::TEXT, WidgetState::default()),
            );
            let dark = theme.colour(t::INK_DARK, WidgetState::default());
            for (caption, size, bold) in CAPTIONS {
                // The pips' letters and Ø: white while off; lit, whichever ink reads on the pip's
                // colour -- C++ drew them white on the yellow and gold pips too, unreadable.
                let pip = caption.chars().count() == 1;
                for on in [false, true] {
                    let c = match (pip, on) {
                        (true, false) => text,
                        (true, true) => pip_lit(caption).map_or(text, |token| {
                            zonus_ui::readable_ink(
                                theme.colour(token, WidgetState::default()),
                                dark,
                                text,
                            )
                        }),
                        (false, true) => lit,
                        (false, false) => ink,
                    };
                    let l = ctx.text_layout(caption, &style(size, bold, c), None);
                    self.captions.insert((caption, on), l);
                }
            }
        }
        self.cable_texts = match &scene.cable {
            Some(c) => {
                let st = style(10.0, true, text);
                let label = c.label.as_deref().map(|l| ctx.text_layout(l, &st, None));
                (label, Some(ctx.text_layout(&c.chip, &st, None)))
            }
            None => (None, None),
        };
        self.names = scene
            .rows
            .iter()
            .map(|r| {
                let c = if r.folder.is_some() { accent } else { text };
                ctx.text_layout(&r.name, &style(name_size(r), true, c), None)
            })
            .collect();
        let mut kept = Texts::default();
        self.values = (scene.rows.iter())
            .map(|r| {
                VALUES.map(|slot| {
                    (!r.slots.get(slot).is_empty()).then(|| {
                        let number = header_values::label(&r.state, slot);
                        (self.value_texts).lay(&mut kept, ctx, &number, (10.0, false, text))
                    })
                })
            })
            .collect();
        self.value_texts = kept;
        let dark = theme.colour(t::INK_DARK, WidgetState::default());
        self.lost = (scene.rows.iter())
            .map(|r| {
                let (n, _) = r.lost.as_ref()?;
                Some(ctx.text_layout(&format!("{n} ch"), &style(10.0, true, dark), None))
            })
            .collect();
        self.scene = scene;
        ctx.request_paint();
    }
}

impl Headers {
    /// Channels that do not arrive (multichannel-design §4.5, C++ `lostChannelsBadge`): "N ch" at
    /// the end of the name's cell, amber like every other "this will not do what you think". Where
    /// it was painted.
    fn paint_lost_mark(ctx: &mut PaintCtx, name: SlotRect, text: &TextLayout) -> Rect {
        let w = (text.width() + 8.0).min(name.w as f32);
        let r = Rect::new(
            name.right() as f32 - w,
            name.y as f32 + (name.h as f32 - 14.0) / 2.0,
            w,
            14.0,
        );
        ctx.rounded(r, 3.0, colour(ctx, t::LOST_CHANNELS));
        let at = Point::new(
            r.x + (w - text.width()) / 2.0,
            r.y + (14.0 - text.height()) / 2.0,
        );
        ctx.text(text, at);
        r
    }
}

impl Widget for Headers {
    /// The theme changed: the text laid out in the old one's colours is laid out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        self.captions.clear();
        self.value_texts = Texts::default();
        let scene = std::mem::take(&mut self.scene);
        self.set_scene(ctx, scene);
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &zonus_ui::Action) -> bool {
        if self.name.take(ctx, action) {
            return true;
        }
        let Some(id) = crate::context_menu::chosen(action) else {
            return false;
        };
        ctx.submit(ArrangementAction::HeaderMenu(id));
        true
    }

    fn layout(&mut self, ctx: &mut zonus_ui::LayoutCtx, _size: zonus_ui::Size) {
        self.name.place(ctx);
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let local = ctx.local(e.pos);
        if self.name.contains(local) {
            return;
        }
        if ctx.phase() != Phase::Capture {
            match e.kind {
                PointerKind::Down(PointerButton::Secondary) if !self.held => {
                    ctx.submit(ArrangementAction::HeaderContext {
                        x: local.x,
                        y: local.y,
                    });
                    ctx.set_handled();
                    return;
                }
                PointerKind::Down(PointerButton::Primary) => {
                    self.held = true;
                    ctx.capture_pointer();
                    ctx.submit(ArrangementAction::HeaderPress {
                        x: local.x,
                        y: local.y,
                        clicks: e.click_count,
                        mods: crate::convert::mods(&e.modifiers),
                    });
                    ctx.set_handled();
                    return;
                }
                PointerKind::Move if self.held => {
                    ctx.submit(ArrangementAction::HeaderDrag {
                        x: local.x,
                        y: local.y,
                    });
                    ctx.set_handled();
                    return;
                }
                PointerKind::Move => {
                    ctx.submit(ArrangementAction::HeaderHover {
                        x: local.x,
                        y: local.y,
                    });
                }
                PointerKind::Up(PointerButton::Primary) if self.held => {
                    self.held = false;
                    ctx.release_pointer();
                    ctx.submit(ArrangementAction::HeaderRelease {
                        x: local.x,
                        y: local.y,
                        mods: crate::convert::mods(&e.modifiers),
                    });
                    ctx.set_handled();
                    return;
                }
                _ => {}
            }
        }
        wheel(ctx, e, local);
    }

    fn on_capture_lost(&mut self, _: &mut EventCtx) {
        self.held = false;
    }

    fn on_drag_over(
        &mut self,
        ctx: &mut EventCtx,
        over: &zonus_ui::DragOver,
    ) -> zonus_ui::DropEffect {
        let Some(preset) = over.data.get::<zonus_app_core::preset_drag::PresetDrag>() else {
            return zonus_ui::DropEffect::None;
        };
        let template = preset.is_track_template();
        let at = (over.pos.x, over.pos.y, template);
        ctx.submit(ArrangementAction::HeaderPresetOver(Some(at)));
        over.proposed
    }

    fn on_drag_leave(&mut self, ctx: &mut EventCtx) {
        ctx.submit(ArrangementAction::HeaderPresetOver(None));
    }

    fn on_drop(
        &mut self,
        ctx: &mut EventCtx,
        data: &zonus_ui::DragData,
        pos: Point,
        _: zonus_ui::DropEffect,
    ) -> bool {
        let Some(d) = data.get::<zonus_app_core::preset_drag::PresetDrag>() else {
            return false;
        };
        self.dropped = Some(d.clone());
        ctx.submit(ArrangementAction::HeaderPresetDrop { x: pos.x, y: pos.y });
        true
    }

    /// A lost-channels marker's why, or S/R's half: the same words the mixer strip's pad says.
    fn tooltip_at(&self, p: Point) -> Option<String> {
        let mark = self.lost_marks.iter().find(|(r, _)| r.contains(p));
        if let Some((_, why)) = mark {
            return Some(why.clone());
        }
        let (x, y) = (p.x.floor() as i32, p.y.floor() as i32);
        self.scene.rows.iter().find_map(|r| {
            let pad = r.slots.get(Slot::SendsReceives);
            if !pad.is_empty() && pad.contains(x, y) {
                let receive = p.x >= (pad.x + pad.w / 2) as f32;
                return Some(zonus_app_core::mixer_tips::pad_tooltip(receive).to_string());
            }
            let value = |s| {
                let a = r.slots.get(s);
                !a.is_empty() && a.contains(x, y)
            };
            if value(Slot::GainValue) {
                return Some("Volume in dB: click to type".into());
            }
            if value(Slot::PanValue) {
                return Some("Pan: click to type (L25, C, R30)".into());
            }
            // The FX pad names the devices this machine could not make.
            let fx = r.slots.get(Slot::Fx);
            (!fx.is_empty() && fx.contains(x, y))
                .then(|| r.fx_tip.clone())
                .flatten()
        })
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let Size { w, h } = ctx.size();
        self.lost_marks.clear();
        ctx.push_clip(Rect::new(0.0, 0.0, w, h), 0.0);
        ctx.fill(Rect::new(0.0, 0.0, w, h), colour(ctx, t::LANE));
        let veil = silenced_veil(ctx);
        let (panel, row_c, selected, edge) = (
            colour(ctx, t::HEADER),
            colour(ctx, t::HEADER_ROW),
            colour(ctx, t::HEADER_SELECTED),
            colour(ctx, t::LANE_EDGE),
        );
        for (i, r) in self.scene.rows.iter().enumerate() {
            ctx.push_clip(Rect::new(0.0, r.y, w, r.height), 0.0);
            ctx.fill(Rect::new(0.0, r.y, w, r.height), panel);
            ctx.fill(
                Rect::new(0.0, r.y, w, r.height),
                if r.selected { selected } else { row_c },
            );
            for (x, c) in &r.rails {
                ctx.fill(Rect::new(*x, r.y, RAIL, r.height), from_argb(*c));
            }
            let strip = if r.selected { 8.0 } else { RAIL };
            ctx.fill(
                Rect::new(r.indent, r.y, strip, r.height),
                from_argb(r.colour),
            );
            let name = &self.names[i];
            if r.small {
                let y = r.y + (r.height - name.height()) / 2.0;
                ctx.text(name, Point::new(r.indent + 10.0, y));
                if r.silenced {
                    ctx.fill(Rect::new(0.0, r.y, w, r.height), veil);
                }
            } else {
                let mut x = r.indent + 14.0;
                if let Some(state) = r.folder {
                    if let Some(img) = self.folds[state.clamp(0, 2) as usize] {
                        let accent = colour(ctx, t::ACCENT);
                        ctx.icon(Rect::new(x - 2.0, r.y + 9.0, 14.0, 14.0), img, accent);
                    }
                    x += 16.0;
                }
                // In the name's own cell when the controls are laid out, so it stops where I R M S
                // start; centred on the row's line.
                let n = r.slots.get(Slot::Name);
                let n_right = match (self.lost.get(i).and_then(Option::as_ref), &r.lost) {
                    (Some(text), Some((_, why))) if !n.is_empty() => {
                        let mark = Self::paint_lost_mark(ctx, n, text);
                        self.lost_marks.push((mark, why.clone()));
                        mark.x - 4.0
                    }
                    _ => n.right() as f32,
                };
                let (nx, ny) = if n.is_empty() {
                    (x, r.y + 6.0)
                } else {
                    (
                        x.max(n.x as f32),
                        n.y as f32 + (n.h as f32 - name.height()) / 2.0,
                    )
                };
                if n.is_empty() {
                    ctx.text(name, Point::new(nx, ny));
                } else {
                    ctx.push_clip(
                        Rect::new(nx, n.y as f32, (n_right - nx).max(0.0), n.h as f32),
                        0.0,
                    );
                    ctx.text(name, Point::new(nx, ny));
                    ctx.pop_clip();
                }
                // Under the controls: they still work, and the lit M or S says why.
                if r.silenced {
                    ctx.fill(Rect::new(0.0, r.y, w, r.height), veil);
                }
                self.paint_controls(ctx, r, &self.values[i]);
                if r.peeked {
                    ctx.fill(
                        Rect::new(0.0, r.y, w, r.height - 1.0),
                        colour(ctx, t::PEEK_DIM),
                    );
                    let y = ny + name.height() / 2.0;
                    let strike = colour(ctx, t::PEEK_STRIKE);
                    ctx.fill(Rect::new(nx, y, name.width().min(120.0), 1.5), strike);
                }
            }
            hline(ctx, r.y + r.height - 1.0, 0.0, w, edge);
            ctx.pop_clip();
        }
        // The add-track button: an outline, so it reads as an affordance rather than a switch that
        // is on (C++ `paintAddButton`).
        if let Some((x, y, bw, bh)) = self.scene.add_button {
            let r = Rect::new(x, y, bw, bh);
            ctx.rounded(r, 6.0, with_alpha(colour(ctx, t::HEADER_ROW), 0.6));
            ctx.stroke(
                r,
                6.0,
                Border {
                    width: 1.5,
                    colour: colour(ctx, t::PAD_EDGE),
                },
            );
            let (cx, cy, arm) = (x + bw / 2.0, y + bh / 2.0, bw * 0.28);
            let ink = colour(ctx, t::TEXT_MUTED);
            ctx.line(Point::new(cx - arm, cy), Point::new(cx + arm, cy), 2.0, ink);
            ctx.line(Point::new(cx, cy - arm), Point::new(cx, cy + arm), 2.0, ink);
        }
        // The track a preset in the air would land on.
        if let Some(r) =
            (self.scene.preset_hover).and_then(|id| self.scene.rows.iter().find(|r| r.id == id))
        {
            let ring = Border {
                width: 2.0,
                colour: colour(ctx, t::ACCENT),
            };
            ctx.stroke(
                Rect::new(1.0, r.y + 1.0, w - 2.0, r.height - 2.0),
                0.0,
                ring,
            );
        }
        // Where a dragged track would land, indented to the depth it would land at.
        if let Some((y, x0)) = self.scene.drop_line {
            let accent = colour(ctx, t::ACCENT);
            ctx.fill(Rect::new(x0, (y - 1.0).max(0.0), w - x0, 3.0), accent);
        }
        if let Some(c) = &self.scene.cable {
            // The cable itself rides the screen overlay (lane J's `CableOverlay`).
            let (label, _) = &self.cable_texts;
            crate::cable_paint::paint_targets(ctx, c, w, label.as_ref());
        }
        ctx.pop_clip();
    }
}

// --- the meters -------------------------------------------------------------------------------

/// The header column's meters and MIDI lights, on a layer of their own over it: they move thirty
/// times a second while the transport runs, and the headers under them are not drawn again for
/// that (C++ `MeterStrip`). Never hit.
#[derive(Default)]
pub struct HeaderMeters {
    meters: Vec<HeaderMeter>,
}

impl HeaderMeters {
    pub fn set_meters(&mut self, ctx: &mut WidgetCtx, meters: Vec<HeaderMeter>) {
        if meters != self.meters {
            self.meters = meters;
            ctx.request_paint();
        }
    }
}

impl Widget for HeaderMeters {
    fn hit_test(&self, _: Point, _: Size) -> bool {
        false
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let Size { w, h } = ctx.size();
        ctx.push_clip(Rect::new(0.0, 0.0, w, h), 0.0);
        let (trough, low, mid, high, midi, off) = (
            colour(ctx, t::METER_TROUGH),
            colour(ctx, t::METER_LOW),
            colour(ctx, t::METER_MID),
            colour(ctx, t::METER_HIGH),
            colour(ctx, t::MIDI),
            colour(ctx, t::PIP_OFF),
        );
        for m in &self.meters {
            if m.h > 0.0 {
                let n = m.bars.len().max(1) as f32;
                let gap = if m.bars.len() <= 2 { 2.0 } else { 1.0 };
                let bar_w = ((m.w - gap * (n - 1.0)) / n).floor().max(1.0);
                for (i, &(norm, clip)) in m.bars.iter().enumerate() {
                    let x = m.x + i as f32 * (bar_w + gap);
                    crate::strip_paint::paint_bar(
                        ctx,
                        Rect::new(x, m.y, bar_w, m.h),
                        norm,
                        clip,
                        [trough, low, mid, high],
                    );
                }
            }
            let (dx, dy) = m.midi_at;
            ctx.rounded(
                Rect::new(dx, dy, 8.0, 5.0),
                2.0,
                if m.midi { midi } else { off },
            );
        }
        ctx.pop_clip();
    }
}

impl crate::name_field::NameOwner for Headers {
    fn name_field(&mut self) -> &mut crate::name_field::NameField {
        &mut self.name
    }
}
