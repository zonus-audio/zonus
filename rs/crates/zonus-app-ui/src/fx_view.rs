//! The FX chain panel's graph (the C++ `FxChainPanel::paint`, `paintInsertPoints`,
//! `paintFrozenOverlay`): the shown tree as blocks, links and "+"s, with the marks of a drag and
//! the veils of a bypassed or frozen chain. It paints `zonus-app-core`'s `GraphScene` and reports
//! the pointer; what a press does is the app's (`fx_chain_panel::FxChainPanel`).

use zonus_app_core::fx_chain_panel::{BlockDraw, BlockEdge, FxScene};
use zonus_app_core::fx_graph_layout::{PLUS_R, badges};
use zonus_ui::{
    Border, Colour, EventCtx, LayoutCtx, PaintCtx, Phase, Point, PointerButton, PointerEvent,
    PointerKind, Rect, ScrollBarAction, ScrollDelta, Size, Theme, Widget, WidgetCtx, WidgetId,
};

use crate::colours::with_alpha;
use crate::fx_panel::{FxAction, colour, rect, token};
use crate::fx_theme::tokens as t;
use crate::text_cache::{TextCache, Wanted, wanted};

const FROZEN_WHY: &str = "This chain is in the render. Unfreeze the track to edit it.";
const FROZEN: &str = "\u{2744} Frozen";
const BYPASSED: &str = "FX BYPASSED";
const REMOVE: &str = "\u{2715} remove";

/// The badges' letters and lit colours, in drawing order: D | S | M | B.
const BADGES: [(&str, &str); 4] = [
    ("D", t::BADGE_DRY),
    ("S", t::BADGE_SOLO),
    ("M", t::BADGE_MUTE),
    ("B", t::BADGE_BYPASS),
];

/// `c` with its alpha multiplied by `a`.
pub(crate) fn faded(c: Colour, a: f32) -> Colour {
    with_alpha(c, f32::from(c.alpha()) / 255.0 * a)
}

/// How opaque a block is drawn: a dragged block fades; a muted or starved one greys out.
fn block_alpha(b: &BlockDraw) -> f32 {
    (if b.dragged { 0.35 } else { 1.0 }) * if b.dim { 0.5 } else { 1.0 }
}

fn name_ink(theme: &Theme, b: &BlockDraw) -> Colour {
    let ink = if b.bypassed || b.muted {
        t::TEXT_MUTED
    } else {
        t::TEXT
    };
    faded(token(theme, ink), block_alpha(b))
}

fn badge_inks(theme: &Theme, b: &BlockDraw) -> (Colour, Colour) {
    let a = block_alpha(b);
    (
        faded(token(theme, t::BADGE_INK), a),
        faded(token(theme, t::TEXT_MUTED), a),
    )
}

#[derive(Default)]
pub struct FxGraphView {
    scene: FxScene,
    texts: TextCache,
    held: bool,
    size: Option<Size>,
    /// The scrollbar beside the graph, placed here when the tree is taller than the panel.
    pub(crate) bar: Option<WidgetId>,
    /// The modifiers of a preset drag's last move (a drop carries none).
    drag_mods: zonus_ui::Modifiers,
    /// The block a dragged preset is over, outlined (C++ `presetHoverBlock`).
    preset_over: Option<Rect>,
}

impl FxGraphView {
    fn wanted(theme: &Theme, scene: &FxScene) -> Vec<Wanted> {
        let (muted, bright) = (token(theme, t::TEXT_MUTED), token(theme, t::TEXT_BRIGHT));
        let mut out = vec![
            wanted("in", 10.0, true, muted),
            wanted("out", 10.0, true, muted),
            wanted(BYPASSED, 13.0, true, token(theme, t::WARNING)),
            wanted(FROZEN, 12.0, true, bright),
            wanted(FROZEN_WHY, 10.5, false, muted),
            wanted(REMOVE, 10.0, true, token(theme, t::DANGER)),
        ];
        if let Some(e) = &scene.graph.empty_text {
            out.push(wanted(e, 12.0, false, token(theme, t::LINK)));
        }
        for b in &scene.graph.blocks {
            if let Some(m) = b.missing {
                let da = if b.dragged { 0.35 } else { 1.0 };
                out.push(wanted(&b.name, 11.0, true, faded(bright, da)));
                out.push(wanted(
                    m,
                    9.0,
                    true,
                    faded(token(theme, t::MISSING_TAG), da),
                ));
                continue;
            }
            out.push(wanted(&b.name, 11.0, true, name_ink(theme, b)));
            if let Some(ch) = &b.channels {
                out.push(wanted(ch, 9.0, true, faded(muted, block_alpha(b))));
            }
            let (lit, off) = badge_inks(theme, b);
            for (letter, _) in BADGES {
                out.push(wanted(letter, 9.0, true, lit));
                out.push(wanted(letter, 9.0, true, off));
            }
        }
        out
    }

    /// Shows `scene`, laying out the texts it draws.
    pub fn set_scene(&mut self, ctx: &mut WidgetCtx, scene: &FxScene) {
        if scene.graph == self.scene.graph
            && scene.chain_bypassed == self.scene.chain_bypassed
            && scene.frozen == self.scene.frozen
            && scene.has_track == self.scene.has_track
        {
            return;
        }
        let theme = ctx.theme().clone();
        self.texts.keep(ctx, Self::wanted(&theme, scene));
        // The grabbing hand while a block is dragged (C++ set it on the drag, reset on release).
        let dragging = scene.graph.blocks.iter().any(|b| b.dragged);
        ctx.set_cursor(dragging.then_some(zonus_ui::CursorIcon::Grabbing));
        let rebar = scene.graph.scroll.map(|s| s.bar) != self.scene.graph.scroll.map(|s| s.bar);
        self.scene = scene.clone();
        if rebar {
            ctx.request_layout();
        }
        ctx.request_paint();
    }

    /// The block a dragged preset is over, outlined.
    pub fn preset_over(&self) -> Option<Rect> {
        self.preset_over
    }

    /// Reports its size again at the next layout: a new model behind it knows none.
    pub fn report_again(&mut self, ctx: &mut WidgetCtx) {
        self.size = None;
        ctx.request_layout();
    }

    fn paint_insert_points(&self, ctx: &mut PaintCtx) {
        let (ground, accent, link) = (
            colour(ctx, t::GROUND),
            colour(ctx, t::ACCENT),
            colour(ctx, t::LINK),
        );
        let r = PLUS_R as f32;
        for ip in &self.scene.graph.inserts {
            // Faint until the pointer is on one: they sit on the signal path and there are as many
            // of them as the chain has seams, so at full strength they would read as part of the
            // graph rather than as somewhere to click. The link shows faintly through the disc for
            // the same reason.
            let b = ip.bounds;
            let (cx, cy) = ((b.x + b.w / 2) as f32, (b.y + b.h / 2) as f32);
            let circle = Rect::new(cx - r, cy - r, r * 2.0, r * 2.0);
            ctx.rounded(circle, r, faded(ground, if ip.hot { 1.0 } else { 0.7 }));
            let (ink, width, arm_w) = if ip.hot {
                (accent, 1.6, 1.6)
            } else {
                (faded(link, 0.4), 1.0, 1.2)
            };
            ctx.stroke(circle, r, Border { width, colour: ink });
            let arm = r - 2.5;
            ctx.line(
                Point::new(cx - arm, cy),
                Point::new(cx + arm, cy),
                arm_w,
                ink,
            );
            ctx.line(
                Point::new(cx, cy - arm),
                Point::new(cx, cy + arm),
                arm_w,
                ink,
            );
        }
    }

    fn paint_block(&self, ctx: &mut PaintCtx, b: &BlockDraw) {
        let r = rect(b.bounds);
        let theme = ctx.theme().clone();
        if let Some(what) = b.missing {
            // A device this machine cannot make: the missing look, its name and what is wrong, and
            // no badges -- nothing runs, so there is nothing for them to switch.
            let da = if b.dragged { 0.35 } else { 1.0 };
            crate::missing_mark::paint_body(ctx, r, 4.0, da);
            if b.selected {
                let accent = faded(colour(ctx, t::ACCENT), da);
                ctx.stroke(
                    r,
                    4.0,
                    Border {
                        width: 1.6,
                        colour: accent,
                    },
                );
            }
            let inner = Rect::new(r.x + 6.0, r.y + 2.0, r.w - 12.0, r.h - 4.0);
            let tag = faded(token(&theme, t::MISSING_TAG), da);
            let name_room = match self.texts.get(what, 9.0, true, tag) {
                Some(l) if inner.w >= l.width() + 6.0 + 40.0 => {
                    let tw = l.width() + 6.0;
                    let tr = Rect::new(inner.right() - tw, inner.y, tw, inner.h);
                    self.texts.draw(ctx, what, tr, 9.0, true, tag, false);
                    inner.w - tw
                }
                _ => inner.w,
            };
            let name = Rect::new(inner.x, inner.y, name_room, inner.h);
            let bright = faded(token(&theme, t::TEXT_BRIGHT), da);
            self.texts
                .draw(ctx, &b.name, name, 11.0, true, bright, false);
            return;
        }
        let a = block_alpha(b);
        let (ground, edge, width) = if b.selected {
            (t::BLOCK_SELECTED, t::ACCENT, 1.6)
        } else {
            (t::BLOCK, t::EDGE, 1.0)
        };
        ctx.rounded(r, 4.0, faded(colour(ctx, ground), a));
        let border = Border {
            width,
            colour: faded(colour(ctx, edge), a),
        };
        ctx.stroke(r, 4.0, border);
        // On a track wider than two, the channels it works on, left of its badges: a device on 3/4
        // looks exactly like one on 1/2 otherwise.
        let bd = badges(b.bounds);
        let mut name_room = 65.0;
        if let Some(ch) = &b.channels {
            let d = rect(bd.dry);
            let win = Rect::new(d.x - 35.0, d.y, 32.0, d.h);
            let muted = faded(token(&theme, t::TEXT_MUTED), a);
            self.texts.draw(ctx, ch, win, 9.0, true, muted, true);
            name_room += 35.0;
        }
        let name = Rect::new(
            r.x + 5.0,
            r.y + 2.0,
            (r.w - 10.0 - name_room).max(0.0),
            r.h - 4.0,
        );
        self.texts
            .draw(ctx, &b.name, name, 11.0, true, name_ink(&theme, b), false);

        // The left edge says one thing at a time: solo, then a starved block, then what it IS.
        let edge = match b.edge {
            BlockEdge::None => None,
            BlockEdge::Solo => Some(colour(ctx, t::BADGE_SOLO)),
            BlockEdge::Starved => Some(colour(ctx, t::WARNING)),
            BlockEdge::Instrument => Some(colour(ctx, t::MIDI)),
            BlockEdge::MidiFx => Some(faded(colour(ctx, t::MIDI), 0.55)),
        };
        if let Some(c) = edge {
            ctx.fill(Rect::new(r.x, r.y + 2.0, 3.0, r.h - 4.0), faded(c, a));
        }

        let lit = [b.dry_muted, b.soloed, b.muted, b.bypassed];
        let rects = [bd.dry, bd.solo, bd.mute, bd.bypass];
        let (ink_lit, ink_off) = badge_inks(&theme, b);
        for (i, (letter, on)) in BADGES.iter().enumerate() {
            let br = rect(rects[i]);
            let fill = colour(ctx, if lit[i] { on } else { t::EDGE });
            ctx.rounded(br, 2.5, faded(fill, a));
            let ink = if lit[i] { ink_lit } else { ink_off };
            self.texts.draw(ctx, letter, br, 9.0, true, ink, true);
        }
    }

    fn paint_graph(&self, ctx: &mut PaintCtx, visible: Rect) {
        let g = &self.scene.graph;
        let muted = colour(ctx, t::TEXT_MUTED);
        if let Some(e) = &g.empty_text {
            let link = colour(ctx, t::LINK);
            let r = Rect::new(visible.x + 4.0, visible.y + 4.0, visible.w - 8.0, 18.0);
            self.texts.draw(ctx, e, r, 12.0, false, link, false);
            if !self.scene.frozen {
                self.paint_insert_points(ctx);
            }
            return;
        }
        if let Some((inc, outc)) = g.caps {
            self.texts
                .draw(ctx, "in", rect(inc), 10.0, true, muted, true);
            self.texts
                .draw(ctx, "out", rect(outc), 10.0, true, muted, true);
        }
        // Parallel containers' outlines (nested ones nest visibly).
        let edge = faded(colour(ctx, t::EDGE), 0.5);
        for c in &g.containers {
            let r = rect(*c);
            let r = Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h - 2.0);
            ctx.stroke(
                r,
                5.0,
                Border {
                    width: 1.0,
                    colour: edge,
                },
            );
        }
        let link = colour(ctx, t::LINK);
        for ((x0, y0), (x1, y1)) in &g.connectors {
            let (a, b) = (
                Point::new(*x0 as f32, *y0 as f32),
                Point::new(*x1 as f32, *y1 as f32),
            );
            ctx.line(a, b, 1.4, link);
        }
        for b in &g.blocks {
            self.paint_block(ctx, b);
        }
        self.paint_insert_points(ctx);
        if let Some(r) = g.removing {
            let (danger, rr) = (colour(ctx, t::DANGER), rect(r));
            ctx.stroke(
                rr,
                4.0,
                Border {
                    width: 2.0,
                    colour: danger,
                },
            );
            if let Some(l) = self.texts.get(REMOVE, 10.0, true, danger) {
                let w = l.width();
                let tr = Rect::new(rr.right() - 5.0 - w, rr.y, w, rr.h);
                self.texts.draw(ctx, REMOVE, tr, 10.0, true, danger, false);
            }
        } else if let Some(m) = g.drop_marker {
            ctx.fill(rect(m), colour(ctx, t::ACCENT));
        }
    }

    fn paint_veils(&self, ctx: &mut PaintCtx, visible: Rect) {
        // The whole chain bypassed: the graph dimmed and labelled, so no FX reads as active.
        if self.scene.chain_bypassed && self.scene.graph.empty_text.is_none() {
            ctx.fill(visible, colour(ctx, t::VEIL));
            let warn = colour(ctx, t::WARNING);
            self.texts
                .draw(ctx, BYPASSED, visible, 13.0, true, warn, true);
        }
        // Last, and over the bypass label too: frozen is the stronger statement, because bypass is
        // something you can still change from here and this is not. Hatched so it cannot be
        // mistaken for a chain that merely happens to be dim, and SAYING why, with the way out.
        if !self.scene.frozen {
            return;
        }
        ctx.fill(visible, colour(ctx, t::FROZEN_VEIL));
        let hatch = colour(ctx, t::FROZEN_HATCH);
        let mut x = visible.x - visible.h;
        while x < visible.right() {
            let (a, b) = (
                Point::new(x, visible.bottom()),
                Point::new(x + visible.h, visible.y),
            );
            ctx.line(a, b, 1.0, hatch);
            x += 11.0;
        }
        let cy = visible.y + visible.h / 2.0;
        let label = Rect::new(
            visible.x + 8.0,
            cy - 18.0,
            (visible.w - 16.0).max(0.0),
            36.0,
        );
        ctx.rounded(label, 4.0, colour(ctx, t::FROZEN_LABEL));
        let (bright, muted) = (colour(ctx, t::TEXT_BRIGHT), colour(ctx, t::TEXT_MUTED));
        let (top, bottom) = (
            Rect::new(label.x, label.y, label.w, 19.0),
            Rect::new(label.x, label.y + 18.0, label.w, 18.0),
        );
        self.texts.draw(ctx, FROZEN, top, 12.0, true, bright, true);
        self.texts
            .draw(ctx, FROZEN_WHY, bottom, 10.5, false, muted, true);
    }
}

impl Widget for FxGraphView {
    /// A click focuses the graph, so ⌘C / ⌘V reach its block (the `fxChain` context).
    fn accepts_focus(&self) -> bool {
        true
    }

    fn shows_focus_ring(&self) -> bool {
        false
    }

    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        // Laid-out text carries its colour: lay the scene's texts out again in the new inks.
        let theme = ctx.theme().clone();
        self.texts.keep(ctx, Self::wanted(&theme, &self.scene));
        ctx.request_paint();
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &zonus_ui::Action) -> bool {
        if Some(action.source) != self.bar {
            return false;
        }
        if let Some(ScrollBarAction::Scrolled(o)) = action.get::<ScrollBarAction>() {
            ctx.submit(FxAction::ScrollTo(o.round() as i32));
        }
        true
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, size: Size) {
        if let Some(bar) = self.bar {
            let r = self
                .scene
                .graph
                .scroll
                .map_or(Rect::default(), |s| rect(s.bar));
            ctx.place_child(bar, r);
        }
        if self.size != Some(size) {
            self.size = Some(size);
            ctx.submit(FxAction::GraphLaid {
                w: size.w as i32,
                h: size.h as i32,
            });
        }
    }

    /// A preset from the browser is taken: the "+" under it lights, as a hover does.
    fn on_drag_over(
        &mut self,
        ctx: &mut EventCtx,
        over: &zonus_ui::DragOver,
    ) -> zonus_ui::DropEffect {
        // Only where there is a track to take it.
        if !self.scene.has_track
            || over
                .data
                .get::<zonus_app_core::preset_drag::PresetDrag>()
                .is_none()
        {
            return zonus_ui::DropEffect::None;
        }
        self.drag_mods = over.modifiers;
        let (x, y) = (over.pos.x.round() as i32, over.pos.y.round() as i32);
        ctx.submit(FxAction::Hover { x, y });
        // The block it would land on, outlined: a "+" lights by itself, a block did not.
        let on = (self.scene.graph.blocks.iter())
            .map(|b| rect(b.bounds))
            .find(|r| r.contains(over.pos));
        if on != self.preset_over {
            self.preset_over = on;
            ctx.request_paint();
        }
        zonus_ui::DropEffect::Copy
    }

    fn on_drag_leave(&mut self, ctx: &mut EventCtx) {
        if self.preset_over.take().is_some() {
            ctx.request_paint();
        }
        ctx.submit(FxAction::Leave);
    }

    fn on_drop(
        &mut self,
        ctx: &mut EventCtx,
        data: &zonus_ui::DragData,
        pos: zonus_ui::Point,
        _effect: zonus_ui::DropEffect,
    ) -> bool {
        let Some(d) = data.get::<zonus_app_core::preset_drag::PresetDrag>() else {
            return false;
        };
        if self.preset_over.take().is_some() {
            ctx.request_paint();
        }
        ctx.submit(FxAction::PresetDrop {
            x: pos.x.round() as i32,
            y: pos.y.round() as i32,
            entry: Box::new(d.entry.clone()),
            mods: crate::convert::mods(&self.drag_mods),
        });
        true
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        if ctx.phase() == Phase::Capture {
            return;
        }
        let at = ctx.local(e.pos);
        let (x, y) = (at.x.round() as i32, at.y.round() as i32);
        match e.kind {
            PointerKind::Down(button @ (PointerButton::Primary | PointerButton::Secondary)) => {
                let me = ctx.id();
                ctx.focus_widget(me);
                let popup = button == PointerButton::Secondary;
                if !popup {
                    self.held = true;
                    ctx.capture_pointer();
                }
                let clicks = e.click_count;
                ctx.submit(FxAction::Press {
                    x,
                    y,
                    clicks,
                    popup,
                });
            }
            PointerKind::Move if self.held => ctx.submit(FxAction::Drag { x, y }),
            PointerKind::Move => ctx.submit(FxAction::Hover { x, y }),
            PointerKind::Up(PointerButton::Primary) if self.held => {
                self.held = false;
                ctx.release_pointer();
                let mods = crate::convert::mods(&e.modifiers);
                ctx.submit(FxAction::Release { x, y, mods });
            }
            PointerKind::Wheel { delta, .. } => {
                let dy = match delta {
                    ScrollDelta::Lines(_, y) => y * 40.0,
                    ScrollDelta::Pixels(_, y) => y,
                };
                ctx.submit(FxAction::Scroll(-dy.round() as i32));
            }
            _ => return,
        }
        ctx.set_handled();
    }

    fn on_hover(&mut self, ctx: &mut EventCtx, hovered: bool) {
        if !hovered {
            ctx.submit(FxAction::Leave);
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let Size { w, h } = ctx.size();
        ctx.fill(Rect::new(0.0, 0.0, w, h), colour(ctx, t::GROUND));
        if !self.scene.has_track {
            return;
        }
        let scroll_w = self.scene.graph.scroll.map_or(0.0, |s| s.bar.w as f32);
        let visible = Rect::new(0.0, 0.0, (w - scroll_w).max(0.0), h);
        ctx.push_clip(visible, 0.0);
        self.paint_graph(ctx, visible);
        if let Some(r) = self.preset_over {
            let accent = colour(ctx, t::ACCENT);
            ctx.stroke(
                r,
                4.0,
                Border {
                    width: 2.0,
                    colour: accent,
                },
            );
        }
        self.paint_veils(ctx, visible);
        ctx.pop_clip();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zonus_app_core::fx_chain_panel::BlockDraw;
    use zonus_app_core::geometry::Rect as CoreRect;
    use zonus_ui::{Container, Ui};

    /// A live theme switch lays the texts out again in the new theme's inks (lane I's report:
    /// the laid-out text kept the old theme's colours).
    #[test]
    fn a_theme_switch_lays_the_texts_out_in_the_new_inks() {
        let mut ui = Ui::new(std::time::Instant::now());
        ui.set_theme(crate::theme::zonus_theme());
        let win = ui.add_window(Container::new(), Size::new(300.0, 200.0), 1.0);
        let root = ui.root(win).unwrap();
        let view = ui.add_child(root, FxGraphView::default()).unwrap();
        let scene = FxScene {
            has_track: true,
            graph: zonus_app_core::fx_chain_panel::GraphScene {
                blocks: vec![BlockDraw {
                    name: "Compressor".into(),
                    bounds: CoreRect::new(10, 10, 200, 24),
                    ..BlockDraw::default()
                }],
                ..Default::default()
            },
            ..FxScene::default()
        };
        ui.with_widget::<FxGraphView, _>(view, |w, ctx| w.set_scene(ctx, &scene));
        let ink = Colour::rgb(0x123456);
        ui.set_theme(crate::theme::zonus_theme().with_colour(t::TEXT, ink));
        let laid = ui
            .with_widget::<FxGraphView, _>(view, |w, _| {
                w.texts.get("Compressor", 11.0, true, ink).is_some()
            })
            .unwrap();
        assert!(
            laid,
            "the block's name laid out in the new theme's text ink"
        );
    }
}
