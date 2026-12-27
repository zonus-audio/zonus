//! The piano roll's view (the C++ `PianoRollPanel` as a component): paints
//! `zonus_app_core::piano_roll_scene::Scene` -- the strip, the grid, the notes, the lane -- and
//! holds the header's controls (grid, swing, velocity, rows, snap), the lane's picker and the
//! scroll bar, laid out as C++ `resized` lays them. It reports what was asked; the app carries it
//! out on `zonus_app_core::piano_roll`.

use std::collections::HashMap;

use zonus_app_core::piano_roll::{GRIDS, SWINGS};
use zonus_app_core::piano_roll_scene::{FRect, LaneMark, Scene};
use zonus_ui::{
    Action, Axis, Border, Button, ButtonAction, Colour, Combo, ComboAction, EventCtx, Label,
    LayoutCtx, PaintCtx, Phase, Point, PointerButton, PointerEvent, PointerKind, Rect, ScrollBar,
    ScrollBarAction, ScrollDelta, Size, Slider, TextLayout, ValueAction, ValueRange, Widget,
    WidgetCtx, WidgetId, WidgetState,
};

use crate::arrangement_strips::style;
use crate::colours::with_alpha;
use crate::piano_roll_theme::{tokens as pt, velocity_colour, velocity_slider_colours};
use crate::theme::tokens as t;

/// What the roll reports.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RollAction {
    /// Laid out this size: the app lays the parts out for it.
    Resized(Size),
    Grid(usize),
    Swing(usize),
    /// The new note's velocity.
    Velocity(i32),
    /// The rows taller, or shorter.
    Rows {
        taller: bool,
    },
    /// A snap switch, as it now stands.
    SnapGrid(bool),
    SnapNotes(bool),
    /// The lane picker: its menu opens under it.
    LanePicker,
    /// An item of a menu the roll opened.
    Menu(u32),
    /// The scroll bar moved to this many pixels of its content.
    Scrolled(f32),
    /// A press at (x, y) in the panel: the secondary button's, and the modifiers held.
    Press {
        x: f32,
        y: f32,
        secondary: bool,
        mods: zonus_app_core::keys::Mods,
    },
    /// The pointer moved with the press held, and the modifiers held now.
    Drag {
        x: f32,
        y: f32,
        mods: zonus_app_core::keys::Mods,
    },
    Release,
    /// The roll took (true) or lost the keyboard's focus: the Edit verbs follow it.
    Focus(bool),
    /// A turn of the wheel at (x, y) in the panel: pixels, or lines, and the modifiers held.
    Wheel {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
        lines: bool,
        mods: zonus_app_core::keys::Mods,
    },
}

/// The header's children, in C++ `resized`'s order with their widths and the gaps before them.
#[derive(Default)]
struct Header {
    grid_label: Option<WidgetId>,
    grid: Option<WidgetId>,
    swing_label: Option<WidgetId>,
    swing: Option<WidgetId>,
    vel_label: Option<WidgetId>,
    velocity: Option<WidgetId>,
    rows_label: Option<WidgetId>,
    shorter: Option<WidgetId>,
    taller: Option<WidgetId>,
    snap_label: Option<WidgetId>,
    snap_grid: Option<WidgetId>,
    snap_notes: Option<WidgetId>,
}

#[derive(Default)]
pub struct RollView {
    scene: Scene,
    header: Header,
    lane_button: Option<WidgetId>,
    scroll: Option<WidgetId>,
    texts: HashMap<(String, u32, u32), TextLayout>,
    size: Size,
    /// The snap switches as they stand: to the grid, to other notes.
    snap: (bool, bool),
    held: bool,
    hover: Option<Point>,
}

fn rect(r: FRect) -> Rect {
    Rect::new(r.x, r.y, r.w, r.h)
}

fn token(ctx: &PaintCtx, name: &str) -> Colour {
    ctx.colour(name, WidgetState::default())
}

impl RollView {
    pub fn set_scene(&mut self, ctx: &mut WidgetCtx, scene: Scene) {
        if scene == self.scene {
            return;
        }
        // The lane's picker and the scroll bar stand where the parts are: placed again when the
        // app has laid the parts out anew.
        let moved = (scene.lane, scene.grid) != (self.scene.lane, self.scene.grid);
        self.scene = scene;
        if moved {
            ctx.request_layout();
        }
        self.lay_texts(ctx);
        ctx.request_paint();
    }

    /// The texts the scene draws, laid out once per scene.
    fn lay_texts(&mut self, ctx: &mut WidgetCtx) {
        let theme = ctx.theme().clone();
        let c = |n: &str| theme.colour(n, WidgetState::default());
        let mut want: Vec<(String, f32, Colour)> = Vec::new();
        let row_h = self.scene.keys.first().map_or(0.0, |k| k.rect.h);
        let key_pt = 10.0f32.min(row_h - 1.0).max(1.0);
        for k in &self.scene.keys {
            if let Some(l) = &k.label {
                want.push((l.clone(), key_pt, c(pt::KEY_INK)));
            }
        }
        want.push(("No MIDI clip selected".into(), 12.0, c(t::TEXT_MUTED)));
        if let Some(h) = self.scene.lane_hint {
            want.push((h.into(), 10.0, c(t::TEXT_MUTED)));
        }
        self.texts.clear();
        for (text, size, ink) in want {
            let k = (text.clone(), size.to_bits(), ink.0);
            let l = ctx.text_layout(&text, &style(size, false, ink), None);
            self.texts.insert(k, l);
        }
    }

    fn text(&self, text: &str, size: f32, ink: Colour) -> Option<&TextLayout> {
        self.texts.get(&(text.to_string(), size.to_bits(), ink.0))
    }

    fn paint_keys(&self, ctx: &mut PaintCtx) {
        let s = &self.scene;
        ctx.fill(rect(s.keys_area), token(ctx, pt::KEYS_GROUND));
        let row_h = s.keys.first().map_or(0.0, |k| k.rect.h);
        let key_pt = 10.0f32.min(row_h - 1.0).max(1.0);
        let ink = token(ctx, pt::KEY_INK);
        let accent = token(ctx, t::ACCENT);
        ctx.push_clip(rect(s.keys_area), 0.0);
        for k in &s.keys {
            let fill = if k.held {
                accent
            } else if k.black {
                token(ctx, pt::BLACK_KEY)
            } else {
                token(ctx, pt::WHITE_KEY)
            };
            let r = k.rect;
            let r = if k.black {
                FRect::new(r.x, r.y, r.w * 0.62, r.h)
            } else {
                FRect::new(r.x, r.y + 0.5, r.w, r.h - 1.0)
            };
            ctx.fill(rect(r), fill);
            if let Some(l) = k.label.as_ref().and_then(|l| self.text(l, key_pt, ink)) {
                let x = k.rect.right() - 4.0 - l.width();
                let y = k.rect.y + (k.rect.h - l.height()) / 2.0;
                ctx.text(l, Point::new(x.round(), y.round()));
            }
        }
        ctx.pop_clip();
        let seam = s.seam;
        ctx.fill(rect(seam), token(ctx, pt::SEAM));
        ctx.fill(
            Rect::new(seam.right() - 1.0, seam.y, 1.0, seam.h),
            token(ctx, pt::LINE_BEAT),
        );
    }

    fn paint_grid(&self, ctx: &mut PaintCtx) {
        let s = &self.scene;
        let g = s.grid;
        for r in &s.rows {
            if r.black {
                ctx.fill(Rect::new(g.x, r.y, g.w, r.h), token(ctx, pt::BLACK_ROW));
            }
            if r.c_line {
                ctx.fill(
                    Rect::new(g.x, r.y.round(), g.w, 1.0),
                    token(ctx, pt::LINE_BEAT),
                );
            }
        }
        for (x, beat) in &s.lines {
            let c = token(ctx, if *beat { pt::LINE_BEAT } else { pt::LINE });
            ctx.fill(Rect::new(x.round(), g.y, 1.0, g.h), c);
        }
        if let Some((xs, xe)) = s.window {
            let shade = with_alpha(token(ctx, pt::GROUND), 0.55);
            if xs > g.x {
                ctx.fill(Rect::new(g.x, g.y, xs - g.x, g.h), shade);
            }
            if xe < g.right() {
                ctx.fill(Rect::new(xe, g.y, g.right() - xe, g.h), shade);
            }
            let edge = with_alpha(token(ctx, t::ACCENT), 0.75);
            for x in [xs, xe] {
                ctx.fill(Rect::new(x.round(), g.y, 1.0, g.h), edge);
            }
            // Where each repeat of a looped clip begins: a dashed accent line.
            let loop_ink = with_alpha(token(ctx, t::ACCENT), 0.6);
            for x in &s.loop_edges {
                let mut y = g.y;
                while y < g.bottom() {
                    ctx.fill(Rect::new(x.round(), y, 1.0, 4.0), loop_ink);
                    y += 8.0;
                }
            }
        }
    }

    fn hovered_notes(&self, at: Point) -> (Option<usize>, Option<usize>) {
        (
            self.scene.velocity_at(at.x, at.y).map(|m| m.note),
            self.scene.note_at(at.x, at.y).map(|n| n.index),
        )
    }

    fn paint_notes(&self, ctx: &mut PaintCtx, hovered_velocity: Option<usize>) {
        let ground = token(ctx, pt::GROUND);
        let accent = token(ctx, t::ACCENT);
        let white = token(ctx, t::TEXT_BRIGHT);
        for n in &self.scene.notes {
            let r = rect(n.rect);
            let fill = velocity_colour(n.velocity);
            let highlighted = n.picked || hovered_velocity == Some(n.index);
            if !n.sounds {
                ctx.rounded(r, 2.0, with_alpha(fill, 0.22));
                ctx.stroke(
                    r,
                    2.0,
                    Border {
                        width: if highlighted { 2.0 } else { 1.0 },
                        colour: if highlighted {
                            white
                        } else {
                            with_alpha(fill, 0.65)
                        },
                    },
                );
                continue;
            }
            ctx.rounded(r, 2.0, fill);
            if let Some((y, thick)) = n.velocity_line {
                let ink = with_alpha(Colour::rgb(0x000000), 0.55);
                ctx.fill(
                    Rect::new(r.x + 1.0, y - 0.5, (r.w - 2.0).max(0.0), thick),
                    ink,
                );
            }
            let (edge, width) = if highlighted {
                (white, 2.0)
            } else {
                (crate::colours::brighter(fill, 0.45), 1.0)
            };
            ctx.stroke(
                r,
                2.0,
                Border {
                    width,
                    colour: edge,
                },
            );
            if let Some(cx) = n.cut_x {
                ctx.fill(
                    Rect::new(cx, r.y, r.right() - cx, r.h),
                    with_alpha(ground, 0.6),
                );
                ctx.fill(Rect::new(cx - 0.75, r.y, 1.5, r.h), with_alpha(accent, 0.8));
            }
        }
    }

    fn paint_lane(&self, ctx: &mut PaintCtx, hovered_note: Option<usize>) {
        let s = &self.scene;
        let l = s.lane;
        ctx.fill(rect(l), token(ctx, pt::LANE_GROUND));
        ctx.fill(Rect::new(l.x, l.y, l.w, 1.0), token(ctx, pt::LINE_BEAT));
        let accent = token(ctx, t::ACCENT);
        let white = token(ctx, t::TEXT_BRIGHT);
        ctx.push_clip(rect(l), 0.0);
        for m in &s.lane_marks {
            match *m {
                LaneMark::Velocity(m) => {
                    let highlighted = m.picked || hovered_note == Some(m.note);
                    ctx.fill(
                        Rect::new(m.x - 0.5, m.y, 1.0, l.bottom() - m.y),
                        with_alpha(
                            velocity_colour(m.value),
                            if highlighted { 0.95 } else { 0.55 },
                        ),
                    );
                }
                LaneMark::Point { x, y, .. } => {
                    ctx.fill(
                        Rect::new(x - 0.5, y, 1.0, l.bottom() - y),
                        with_alpha(accent, 0.45),
                    );
                    ctx.rounded(Rect::new(x - 2.5, y - 2.5, 5.0, 5.0), 2.5, accent);
                }
            }
        }
        // Draw heads above all stems. The scene orders selected heads last.
        for mark in &s.lane_marks {
            let LaneMark::Velocity(m) = *mark else {
                continue;
            };
            if m.picked || hovered_note == Some(m.note) {
                ctx.rounded(Rect::new(m.x - 3.5, m.y - 3.5, 7.0, 7.0), 3.5, white);
            }
            ctx.rounded(
                Rect::new(m.x - 2.5, m.y - 2.5, 5.0, 5.0),
                2.5,
                velocity_colour(m.value),
            );
        }
        ctx.pop_clip();
        if let Some(h) = s.lane_hint {
            let ink = token(ctx, t::TEXT_MUTED);
            if let Some(t) = self.text(h, 10.0, ink) {
                ctx.text(
                    t,
                    Point::new(l.x + 6.0, (l.y + (l.h - t.height()) / 2.0).round()),
                );
            }
        }
    }
}

impl Widget for RollView {
    fn accepts_focus(&self) -> bool {
        true
    }

    fn on_focus(&mut self, ctx: &mut EventCtx, focused: bool) {
        ctx.submit(RollAction::Focus(focused));
    }

    fn on_hover(&mut self, ctx: &mut EventCtx, hovered: bool) {
        if !hovered && self.hover.take().is_some() {
            ctx.request_paint();
        }
    }

    fn shows_focus_ring(&self) -> bool {
        false
    }

    fn on_capture_lost(&mut self, ctx: &mut EventCtx) {
        if std::mem::take(&mut self.held) {
            ctx.submit(RollAction::Release);
        }
    }

    /// A new theme: the laid-out texts carry the old one's inks.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        self.lay_texts(ctx);
        ctx.request_paint();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        if ctx.phase() == Phase::Capture {
            return;
        }
        let at = ctx.local(e.pos);
        let mods = crate::convert::mods(&e.modifiers);
        match e.kind {
            PointerKind::Down(b @ (PointerButton::Primary | PointerButton::Secondary))
                if !self.held =>
            {
                // The note verbs are keys, and keys need the focus (the `pianoRoll` context).
                ctx.request_focus();
                let secondary = b == PointerButton::Secondary;
                if !secondary {
                    self.hover = None;
                    self.held = true;
                    ctx.capture_pointer();
                    ctx.request_paint();
                }
                ctx.submit(RollAction::Press {
                    x: at.x,
                    y: at.y,
                    secondary,
                    mods,
                });
                ctx.set_handled();
                return;
            }
            PointerKind::Move if !self.held => {
                let before = self.hover.map(|p| self.hovered_notes(p));
                self.hover = Some(at);
                if before != Some(self.hovered_notes(at)) {
                    ctx.request_paint();
                }
                use zonus_app_core::piano_roll_scene::{RollCursor as C, cursor_at};
                let icon = match cursor_at(&self.scene, at.x, at.y) {
                    C::Default => None,
                    C::Key => Some(zonus_ui::CursorIcon::Pointer),
                    C::Note => Some(zonus_ui::CursorIcon::Grab),
                    C::Edge => Some(zonus_ui::CursorIcon::EwResize),
                    C::VelocityLine => Some(zonus_ui::CursorIcon::NsResize),
                };
                ctx.set_cursor(icon);
            }
            PointerKind::Move if self.held => {
                ctx.submit(RollAction::Drag {
                    x: at.x,
                    y: at.y,
                    mods,
                });
                return;
            }
            PointerKind::Up(PointerButton::Primary) if self.held => {
                self.held = false;
                ctx.release_pointer();
                ctx.submit(RollAction::Release);
                return;
            }
            _ => {}
        }
        if let PointerKind::Wheel { delta, .. } = e.kind {
            let (dx, dy, lines) = match delta {
                ScrollDelta::Lines(x, y) => (x, y, true),
                ScrollDelta::Pixels(x, y) => (x, y, false),
            };
            ctx.submit(RollAction::Wheel {
                x: at.x,
                y: at.y,
                dx,
                dy,
                lines,
                mods: crate::convert::mods(&e.modifiers),
            });
            ctx.set_handled();
        }
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &Action) -> bool {
        let h = &self.header;
        let src = Some(action.source);
        let report = if let Some(ComboAction::Selected(i)) = action.get::<ComboAction>() {
            if src == h.grid {
                RollAction::Grid(*i)
            } else if src == h.swing {
                RollAction::Swing(*i)
            } else {
                return false;
            }
        } else if let Some(ValueAction::Committed(v) | ValueAction::Changed(v)) =
            action.get::<ValueAction>()
        {
            RollAction::Velocity(v.round() as i32)
        } else if action.get::<ButtonAction>().is_some() {
            if src == h.shorter {
                RollAction::Rows { taller: false }
            } else if src == h.taller {
                RollAction::Rows { taller: true }
            } else if src == self.lane_button {
                RollAction::LanePicker
            } else if src == h.snap_grid || src == h.snap_notes {
                // A latching button turns on and off with each press.
                if src == h.snap_grid {
                    self.snap.0 = !self.snap.0;
                    RollAction::SnapGrid(self.snap.0)
                } else {
                    self.snap.1 = !self.snap.1;
                    RollAction::SnapNotes(self.snap.1)
                }
            } else {
                return false;
            }
        } else if let Some(ScrollBarAction::Scrolled(o)) = action.get::<ScrollBarAction>() {
            RollAction::Scrolled(*o)
        } else if let Some(id) = crate::context_menu::chosen(action) {
            RollAction::Menu(id)
        } else {
            return false;
        };
        ctx.submit(report);
        true
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, size: Size) {
        if size != self.size {
            self.size = size;
            ctx.submit(RollAction::Resized(size));
        }
        // The header, as C++ `resized`: (child, width, gap after).
        let h = &self.header;
        let row: [(Option<WidgetId>, f32, f32); 12] = [
            (h.grid_label, 34.0, 0.0),
            (h.grid, 110.0, 8.0),
            (h.swing_label, 38.0, 0.0),
            (h.swing, 104.0, 12.0),
            (h.vel_label, 52.0, 0.0),
            (h.velocity, 150.0, 12.0),
            (h.rows_label, 36.0, 0.0),
            (h.shorter, 22.0, 0.0),
            (h.taller, 22.0, 12.0),
            (h.snap_label, 36.0, 0.0),
            (h.snap_grid, 44.0, 0.0),
            (h.snap_notes, 50.0, 0.0),
        ];
        let mut x = 6.0;
        for (id, w, gap) in row {
            if let Some(id) = id {
                ctx.place_child(id, Rect::new(x, 2.0, w, 20.0));
            }
            x += w + gap;
        }
        let s = &self.scene;
        if let Some(b) = self.lane_button {
            let l = s.lane;
            ctx.place_child(b, Rect::new(2.0, l.y + 3.0, 55.0, 20.0));
        }
        if let Some(sb) = self.scroll {
            let g = s.grid;
            ctx.place_child(sb, Rect::new(g.x, size.h - 10.0, g.w, 10.0));
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let Size { w, h } = ctx.size();
        ctx.fill(Rect::new(0.0, 0.0, w, h), token(ctx, pt::GROUND));
        if self.scene.empty {
            let ink = token(ctx, t::TEXT_MUTED);
            if let Some(l) = self.text("No MIDI clip selected", 12.0, ink) {
                let p = Point::new(
                    ((w - l.width()) / 2.0).round(),
                    ((h - l.height()) / 2.0).round(),
                );
                ctx.text(l, p);
            }
            return;
        }
        self.paint_keys(ctx);
        let (hovered_velocity, hovered_note) =
            self.hover.map_or((None, None), |at| self.hovered_notes(at));
        self.paint_lane(ctx, hovered_velocity.or(hovered_note));
        let g = rect(self.scene.grid);
        ctx.push_clip(g, 0.0);
        self.paint_grid(ctx);
        self.paint_notes(ctx, hovered_velocity);
        if let Some(m) = self.scene.marquee {
            let accent = token(ctx, t::ACCENT);
            ctx.fill(rect(m), with_alpha(accent, 0.18));
            ctx.stroke(
                rect(m),
                0.0,
                Border {
                    width: 1.0,
                    colour: accent,
                },
            );
        }
        if let Some(x) = self.scene.cursor_x {
            let ink = with_alpha(token(ctx, t::TEXT_BRIGHT), 0.9);
            ctx.fill(Rect::new(x.round(), g.y, 1.0, g.h), ink);
        }
        ctx.pop_clip();
    }
}

/// The roll in its dock panel.
pub struct PianoRollPanel {
    pub view: WidgetId,
    /// The header's Velocity slider.
    velocity: Option<WidgetId>,
}

impl PianoRollPanel {
    pub fn build(ui: &mut zonus_ui::Ui, parent: WidgetId) -> Option<Self> {
        let view = ui.add_child_styled(parent, RollView::default(), crate::arrangement::grow())?;
        let label = |ui: &mut zonus_ui::Ui, s: &str| ui.add_child(view, Label::new(s));
        let grids: Vec<&str> = GRIDS.iter().map(|g| g.0).collect();
        let swings: Vec<&str> = SWINGS.iter().map(|s| s.0).collect();
        let header = Header {
            grid_label: label(ui, "Grid"),
            grid: ui.add_child(
                view,
                Combo::new(&grids, zonus_app_core::piano_roll::DEFAULT_GRID),
            ),
            swing_label: label(ui, "Swing"),
            swing: ui.add_child(view, Combo::new(&swings, 0)),
            vel_label: label(ui, "Velocity"),
            velocity: ui.add_child(
                view,
                Slider::horizontal("Velocity", ValueRange::new(1.0, 127.0, 100.0), 100.0)
                    .with_colours(velocity_slider_colours(100)),
            ),
            rows_label: label(ui, "Rows"),
            shorter: ui.add_child(view, Button::new("-").compact()),
            taller: ui.add_child(view, Button::new("+").compact()),
            snap_label: label(ui, "Snap"),
            snap_grid: ui.add_child(view, Button::new("Grid").compact().latching(true)),
            snap_notes: ui.add_child(view, Button::new("Notes").compact().latching(false)),
        };
        let velocity = header.velocity;
        let lane_button = ui.add_child(view, Button::new("Vel").compact().opens_menu());
        let scroll = ui.add_child(view, ScrollBar::new(Axis::Horizontal));
        ui.with_widget::<RollView, _>(view, |w, _| {
            w.snap = (true, false);
            w.header = header;
            w.lane_button = lane_button;
            w.scroll = scroll;
        });
        Some(Self { view, velocity })
    }

    /// The header's Velocity slider.
    pub fn velocity_slider(&self) -> Option<WidgetId> {
        self.velocity
    }

    /// The Velocity slider takes the colour of `velocity`, the new note's (C++
    /// `tintVelocitySlider`). The slider repaints only when the colours differ.
    pub fn tint_velocity_slider(&self, ui: &mut zonus_ui::Ui, velocity: i32) {
        let Some(slider) = self.velocity else {
            return;
        };
        ui.with_widget::<Slider, _>(slider, |s, ctx| {
            s.set_colours(ctx, velocity_slider_colours(velocity))
        });
    }

    pub fn show(&self, ui: &mut zonus_ui::Ui, scene: Scene, scroll: (f32, f32, f32)) {
        let label = scene.lane_label.clone();
        let ids = ui.with_widget::<RollView, _>(self.view, |w, ctx| {
            w.set_scene(ctx, scene);
            (w.scroll, w.lane_button)
        });
        let Some((sb, lane)) = ids else {
            return;
        };
        if let Some(b) = lane {
            ui.with_widget::<Button, _>(b, |b, ctx| b.set_label(ctx, label));
        }
        if let Some(sb) = sb {
            let (content, visible, offset) = scroll;
            ui.with_widget::<ScrollBar, _>(sb, |b, ctx| {
                b.set_metrics(ctx, content, visible, offset)
            });
        }
    }

    /// The lane picker's menu, under it.
    pub fn show_lane_menu(
        &self,
        ui: &mut zonus_ui::Ui,
        rows: &[zonus_app_core::menu_rows::MenuRow],
        icons: &crate::icons::MenuIcons,
    ) {
        let Some(at) = ui.with_widget::<RollView, _>(self.view, |w, _| w.scene.lane) else {
            return;
        };
        ui.with_widget::<RollView, _>(self.view, |_, ctx| {
            crate::context_menu::show(ctx, rows, Point::new(2.0, at.y + 23.0), icons);
        });
    }

    /// The grid's menu `rows` at the panel's point (x, y).
    pub fn show_menu_at(
        &self,
        ui: &mut zonus_ui::Ui,
        rows: &[zonus_app_core::menu_rows::MenuRow],
        x: f32,
        y: f32,
        icons: &crate::icons::MenuIcons,
    ) {
        ui.with_widget::<RollView, _>(self.view, |_, ctx| {
            crate::context_menu::show(ctx, rows, Point::new(x, y), icons);
        });
    }

    /// Whether the roll has the keyboard's focus (its `pianoRoll` context).
    pub fn focused(&self, ui: &zonus_ui::Ui) -> bool {
        ui.window_of(self.view)
            .and_then(|w| ui.focused(w))
            .is_some_and(|f| f == self.view)
    }

    pub fn on_action(&self, action: &Action) -> Option<RollAction> {
        if action.source != self.view {
            return None;
        }
        action.get::<RollAction>().copied()
    }
}
