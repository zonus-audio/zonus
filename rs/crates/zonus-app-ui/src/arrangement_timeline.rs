//! The strips under the ruler: the tempo lane and the marker lane (C++ `TempoLane::paint`,
//! `MarkerLane::paint`), and the corner captions beside them. Each paints its scene.

use zonus_app_core::arrangement::GridLine;
use zonus_app_core::arrangement_lanes::{MarkerMark, MarkerScene, TempoScene};
use zonus_app_core::grid_lines::GridLineKind;
use zonus_app_core::menu_rows::MenuRow;
use zonus_ui::{
    Border, Colour, CursorIcon, EventCtx, PaintCtx, Phase, Point, PointerButton, PointerEvent,
    PointerKind, Rect, Size, TextLayout, Widget, WidgetCtx, WidgetState,
};

use crate::arrangement_strips::{ArrangementAction, colour, hline, style, vline, wheel};
use crate::colours::{from_argb, with_alpha};
use crate::theme::tokens as t;

/// The background, the line along the top and the grid every timeline strip shares here.
fn backdrop(ctx: &mut PaintCtx, lines: &[GridLine]) {
    let Size { w, h } = ctx.size();
    ctx.fill(Rect::new(0.0, 0.0, w, h), colour(ctx, t::LANE));
    let (sub, beat, bar) = (
        colour(ctx, t::GRID_SUB),
        colour(ctx, t::GRID_BEAT),
        colour(ctx, t::GRID_BAR),
    );
    for l in lines {
        let c = match l.kind {
            GridLineKind::Sub => sub,
            GridLineKind::Beat => beat,
            GridLineKind::Bar => bar,
        };
        vline(ctx, l.x, 0.0, h, c);
    }
    hline(ctx, 0.0, 0.0, w, colour(ctx, t::RULER));
}

/// A tempo or marker lane's child action: its name field's, or its menu's choice.
pub(crate) fn timeline_action(
    ctx: &mut EventCtx,
    name: &mut crate::name_field::NameField,
    action: &zonus_ui::Action,
) -> bool {
    if name.take(ctx, action) {
        return true;
    }
    let Some(id) = crate::context_menu::chosen(action) else {
        return false;
    };
    ctx.submit(ArrangementAction::TimelineMenu(id));
    true
}

// --- the tempo lane --------------------------------------------------------------------------

#[derive(Default)]
pub struct TempoLane {
    scene: TempoScene,
    labels: Vec<TextLayout>,
    held: bool,
    /// Where the pointer is over the lane, while it is.
    hover: Option<Point>,
    /// A point's BPM being typed over its label.
    name: crate::name_field::NameField,
}

impl TempoLane {
    /// Opens the menu `rows` at the lane's point `at`; the choice comes back as
    /// `ArrangementAction::TimelineMenu`.
    pub fn show_menu(
        &mut self,
        ctx: &mut WidgetCtx,
        rows: &[MenuRow],
        at: Point,
        icons: &crate::icons::MenuIcons,
    ) {
        crate::context_menu::show(ctx, rows, at, icons);
    }

    /// Opens the field over `rect`, holding `text`.
    pub fn open_name(&mut self, ctx: &mut WidgetCtx, rect: Rect, text: &str) {
        self.name.open(ctx, rect, text);
    }

    /// The cursor over the lane, as the app decided from what is under the pointer.
    pub fn set_cursor(&mut self, ctx: &mut WidgetCtx, cursor: Option<CursorIcon>) {
        ctx.set_cursor(cursor);
    }

    pub fn set_scene(&mut self, ctx: &mut WidgetCtx, scene: TempoScene) {
        if scene == self.scene {
            return;
        }
        let ink = ctx
            .theme()
            .colour(t::TEXT_SECONDARY, WidgetState::default());
        self.labels = scene
            .dots
            .iter()
            .map(|d| ctx.text_layout(&d.label, &style(10.0, false, ink), None))
            .collect();
        self.scene = scene;
        ctx.request_paint();
    }
}

impl Widget for TempoLane {
    /// The theme changed: the text laid out in the old one's colours is laid out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        let scene = std::mem::take(&mut self.scene);
        self.set_scene(ctx, scene);
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &zonus_ui::Action) -> bool {
        timeline_action(ctx, &mut self.name, action)
    }

    fn layout(&mut self, ctx: &mut zonus_ui::LayoutCtx, _size: Size) {
        self.name.place(ctx);
    }

    fn on_hover(&mut self, ctx: &mut EventCtx, hovered: bool) {
        if !hovered {
            self.hover = None;
            ctx.set_cursor(None);
        }
    }

    /// ⇧ pressed or let go with the pointer still: the cursor is asked for again where it is, so
    /// the point tool's shows at once (C++ `modifierKeysChanged`).
    fn on_modifiers(&mut self, ctx: &mut EventCtx, _modifiers: zonus_ui::Modifiers) {
        if ctx.phase() == Phase::Capture {
            return;
        }
        if let Some(at) = self.hover.filter(|_| !self.held) {
            ctx.submit(ArrangementAction::TempoHover { x: at.x, y: at.y });
        }
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let local = ctx.local(e.pos);
        if self.name.contains(local) {
            return;
        }
        if ctx.phase() != Phase::Capture {
            let mods = crate::convert::mods(&e.modifiers);
            match e.kind {
                PointerKind::Move if !self.held => {
                    self.hover = Some(local);
                    ctx.submit(ArrangementAction::TempoHover {
                        x: local.x,
                        y: local.y,
                    });
                }
                PointerKind::Down(PointerButton::Secondary) if !self.held => {
                    ctx.submit(ArrangementAction::TempoContext {
                        x: local.x,
                        y: local.y,
                    });
                    ctx.set_handled();
                    return;
                }
                PointerKind::Down(PointerButton::Primary) => {
                    self.held = true;
                    ctx.capture_pointer();
                    ctx.submit(ArrangementAction::TempoPress {
                        x: local.x,
                        y: local.y,
                        clicks: e.click_count,
                        mods,
                    });
                    ctx.set_handled();
                    return;
                }
                PointerKind::Move if self.held => {
                    ctx.submit(ArrangementAction::TempoDrag {
                        x: local.x,
                        y: local.y,
                        mods,
                    });
                    ctx.set_handled();
                    return;
                }
                PointerKind::Up(PointerButton::Primary) if self.held => {
                    self.held = false;
                    ctx.release_pointer();
                    ctx.submit(ArrangementAction::TempoRelease { mods });
                    ctx.set_handled();
                    return;
                }
                _ => {}
            }
        }
        wheel(ctx, e, local);
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let Size { w, h } = ctx.size();
        ctx.push_clip(Rect::new(0.0, 0.0, w, h), 0.0);
        backdrop(ctx, &self.scene.lines);
        let accent = colour(ctx, t::ACCENT);
        let points: Vec<Point> = self
            .scene
            .curve
            .iter()
            .map(|&(x, y)| Point::new(x, y + 0.5))
            .collect();
        ctx.polyline(&points, 1.5, accent);
        let hot = colour(ctx, t::TEXT);
        for (d, label) in self.scene.dots.iter().zip(&self.labels) {
            let c = if d.selected { hot } else { accent };
            let r = Rect::new(d.x - 4.0, d.y - 4.0, 8.0, 8.0);
            ctx.rounded(r, if d.step { 0.0 } else { 4.0 }, c);
            ctx.push_clip(Rect::new(d.label_at.0, d.label_at.1, 36.0, 12.0), 0.0);
            ctx.text(
                label,
                Point::new(d.label_at.0, d.label_at.1 + (12.0 - label.height()) / 2.0),
            );
            ctx.pop_clip();
        }
        ctx.pop_clip();
    }
}

// --- the marker lane -------------------------------------------------------------------------

#[derive(Default)]
pub struct MarkerLane {
    scene: MarkerScene,
    labels: Vec<TextLayout>,
    held: bool,
    /// Where the pointer is over the lane, while it is.
    hover: Option<Point>,
    /// A marker's name being typed over it.
    name: crate::name_field::NameField,
}

impl MarkerLane {
    /// Opens the menu `rows` at the lane's point `at`; the choice comes back as
    /// `ArrangementAction::TimelineMenu`.
    pub fn show_menu(
        &mut self,
        ctx: &mut WidgetCtx,
        rows: &[MenuRow],
        at: Point,
        icons: &crate::icons::MenuIcons,
    ) {
        crate::context_menu::show(ctx, rows, at, icons);
    }

    /// Opens the field over `rect`, holding `text`.
    pub fn open_name(&mut self, ctx: &mut WidgetCtx, rect: Rect, text: &str) {
        self.name.open(ctx, rect, text);
    }

    /// The cursor over the lane, as the app decided from what is under the pointer.
    pub fn set_cursor(&mut self, ctx: &mut WidgetCtx, cursor: Option<CursorIcon>) {
        ctx.set_cursor(cursor);
    }

    /// Where marker `m`'s name is drawn in a lane `size` big: a region's along its body, a flag's
    /// to its right (`labelArea`).
    fn label_area(m: &MarkerMark, size: Size) -> Rect {
        if m.region {
            Rect::new(m.x0 + 5.0, 0.0, (m.x1 - m.x0 - 8.0).max(0.0), size.h)
        } else {
            let w = (size.w - m.x0 - 14.0).max(0.0);
            Rect::new(m.x0 + 12.0, 0.0, w, size.h.min(14.0))
        }
    }

    /// The marker whose name, as far as its text reaches, is under `p` (`nameArea`).
    fn name_at(&self, p: Point, size: Size) -> Option<i32> {
        let marks = self.scene.marks.iter().zip(&self.labels);
        marks
            .filter(|(m, label)| {
                let a = Self::label_area(m, size);
                Rect::new(a.x, a.y, a.w.min(label.width() + 2.0), a.h).contains(p)
            })
            .map(|(m, _)| m.index)
            .last()
    }

    pub fn set_scene(&mut self, ctx: &mut WidgetCtx, scene: MarkerScene) {
        if scene == self.scene {
            return;
        }
        let theme = ctx.theme().clone();
        let (text, secondary, bright) = (
            theme.colour(t::TEXT, WidgetState::default()),
            theme.colour(t::TEXT_SECONDARY, WidgetState::default()),
            theme.colour(t::TEXT_BRIGHT, WidgetState::default()),
        );
        self.labels = scene
            .marks
            .iter()
            .map(|m| {
                let c = match (m.selected, m.region) {
                    (true, _) => text,
                    (false, true) => bright,
                    (false, false) => secondary,
                };
                ctx.text_layout(&m.name, &style(10.0, false, c), None)
            })
            .collect();
        self.scene = scene;
        ctx.request_paint();
    }
}

impl Widget for MarkerLane {
    /// The theme changed: the text laid out in the old one's colours is laid out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        let scene = std::mem::take(&mut self.scene);
        self.set_scene(ctx, scene);
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &zonus_ui::Action) -> bool {
        timeline_action(ctx, &mut self.name, action)
    }

    fn layout(&mut self, ctx: &mut zonus_ui::LayoutCtx, _size: Size) {
        self.name.place(ctx);
    }

    fn on_hover(&mut self, ctx: &mut EventCtx, hovered: bool) {
        if !hovered {
            self.hover = None;
            ctx.set_cursor(None);
        }
    }

    /// ⇧ pressed or let go with the pointer still: the cursor is asked for again where it is.
    fn on_modifiers(&mut self, ctx: &mut EventCtx, _modifiers: zonus_ui::Modifiers) {
        if ctx.phase() == Phase::Capture {
            return;
        }
        if let Some(at) = self.hover.filter(|_| !self.held) {
            ctx.submit(ArrangementAction::MarkerHover { x: at.x });
        }
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let local = ctx.local(e.pos);
        if self.name.contains(local) {
            return;
        }
        if ctx.phase() != Phase::Capture {
            let mods = crate::convert::mods(&e.modifiers);
            match e.kind {
                PointerKind::Move if !self.held => {
                    self.hover = Some(local);
                    ctx.submit(ArrangementAction::MarkerHover { x: local.x });
                }
                PointerKind::Down(PointerButton::Secondary) if !self.held => {
                    ctx.submit(ArrangementAction::MarkerContext { x: local.x });
                    ctx.set_handled();
                    return;
                }
                PointerKind::Down(PointerButton::Primary) => {
                    self.held = true;
                    ctx.capture_pointer();
                    let name = self.name_at(local, ctx.size());
                    ctx.submit(ArrangementAction::MarkerPress {
                        x: local.x,
                        clicks: e.click_count,
                        mods,
                        name,
                    });
                    ctx.set_handled();
                    return;
                }
                PointerKind::Move if self.held => {
                    ctx.submit(ArrangementAction::MarkerDrag { x: local.x, mods });
                    ctx.set_handled();
                    return;
                }
                PointerKind::Up(PointerButton::Primary) if self.held => {
                    self.held = false;
                    ctx.release_pointer();
                    ctx.submit(ArrangementAction::MarkerRelease { mods });
                    ctx.set_handled();
                    return;
                }
                _ => {}
            }
        }
        wheel(ctx, e, local);
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let Size { w, h } = ctx.size();
        ctx.push_clip(Rect::new(0.0, 0.0, w, h), 0.0);
        backdrop(ctx, &self.scene.lines);
        let default = colour(ctx, t::MARKER);
        let colour_of = |c: u32| if c == 0 { default } else { from_argb(c) };
        // The regions first, so a point marker inside one stays on top.
        for (m, label) in self.scene.marks.iter().zip(&self.labels) {
            if !m.region {
                continue;
            }
            let c = colour_of(m.colour);
            let band = Rect::new(m.x0, 1.0, (m.x1 - m.x0).max(2.0), h - 2.0);
            let area = Self::label_area(m, Size { w, h });
            ctx.rounded(
                band,
                3.0,
                with_alpha(c, if m.selected { 0.40 } else { 0.26 }),
            );
            ctx.stroke(
                band,
                3.0,
                Border {
                    width: if m.selected { 1.6 } else { 1.0 },
                    colour: with_alpha(c, if m.selected { 1.0 } else { 0.85 }),
                },
            );
            ctx.push_clip(area, 0.0);
            ctx.text(
                label,
                Point::new(area.x, ((h - label.height()) / 2.0).round()),
            );
            ctx.pop_clip();
        }
        for (m, label) in self.scene.marks.iter().zip(&self.labels) {
            if m.region {
                continue;
            }
            let c = with_alpha(colour_of(m.colour), if m.selected { 1.0 } else { 0.85 });
            ctx.fill(
                Rect::new(m.x0, 0.0, if m.selected { 2.0 } else { 1.0 }, h),
                c,
            );
            // The pennant: a triangle 9 px out at its middle, one row at a time.
            for row in 0..8 {
                let y = 1.0 + row as f32;
                let reach = 9.0 * (1.0 - ((y - 5.0).abs() / 4.0));
                if reach > 0.0 {
                    ctx.fill(Rect::new(m.x0, y, reach, 1.0), c);
                }
            }
            let area = Self::label_area(m, Size { w, h });
            ctx.push_clip(area, 0.0);
            ctx.text(
                label,
                Point::new(area.x, ((area.h - label.height()) / 2.0).round()),
            );
            ctx.pop_clip();
        }
        ctx.pop_clip();
    }
}

// --- the corner captions ---------------------------------------------------------------------

/// "Tempo" or "Markers" in the corner beside its lane, muted, 11 px, 8 px in.
pub struct Caption {
    text: &'static str,
    layout: Option<TextLayout>,
}

impl Caption {
    pub fn new(text: &'static str) -> Self {
        Self { text, layout: None }
    }
}

impl Widget for Caption {
    /// The theme changed: the text laid out in the old one's colours is laid out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        self.layout = None;
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut zonus_ui::LayoutCtx, _: Size) {
        if self.layout.is_none() {
            let c: Colour = ctx.theme().colour(t::TEXT_MUTED, WidgetState::default());
            self.layout = Some(ctx.text_layout(self.text, &style(11.0, false, c), None));
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let Size { w, h } = ctx.size();
        ctx.fill(Rect::new(0.0, 0.0, w, h), colour(ctx, t::LANE));
        hline(ctx, 0.0, 0.0, w, colour(ctx, t::RULER));
        if let Some(l) = &self.layout {
            ctx.text(l, Point::new(8.0, ((h - l.height()) / 2.0).round()));
        }
    }
}

impl crate::name_field::NameOwner for MarkerLane {
    fn name_field(&mut self) -> &mut crate::name_field::NameField {
        &mut self.name
    }
}
