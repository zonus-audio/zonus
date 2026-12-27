//! The mixer panel (the C++ `MixerView`): paints `MixerScene` in its skin (`mixer_paint`) -- the
//! header band, each strip's ground, folder band, name, pan knob, I/R/M/S buttons, fader, meter
//! with its scale and peak read-out, and the gain and pan read-outs -- and reports the pointer.
//! What a press does is the app's (`zonus-app-core::mixer::slot_at`).

use std::collections::HashMap;

use zonus_app_core::mixer::MixerScene;
use zonus_ui::{
    Colour, EventCtx, PaintCtx, Phase, Point, PointerButton, PointerEvent, PointerKind, Rect,
    ScrollDelta, Size, TextLayout, Widget, WidgetCtx,
};

use crate::arrangement_strips::style;
use crate::mixer_skin_theme::SkinColours;
use crate::theme::tokens as t;
use zonus_ui::readable_ink;

/// What the pointer did in the mixer, in the panel's pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MixerAction {
    Press {
        x: f32,
        y: f32,
        clicks: u8,
        /// The modifiers held, for the app to read its roles from.
        mods: zonus_app_core::keys::Mods,
    },
    Drag {
        x: f32,
        y: f32,
    },
    Release {
        x: f32,
        y: f32,
    },
    /// Sideways, in pixels.
    Scroll(f32),
    /// The scrollbar moved to this offset.
    ScrollTo(f32),
    Resized(Size),
    /// A right-click.
    Context {
        x: f32,
        y: f32,
    },
    /// An item of the menu it opened.
    Menu(u32),
    /// A preset from the browser over the strips at (x, y), or gone from them.
    PresetOver(Option<(f32, f32)>),
    /// A preset dropped at (x, y): `MixerPanel::take_dropped` hands it over.
    PresetDrop {
        x: f32,
        y: f32,
    },
}

type TextKey = (String, u32, bool, u32);

fn key(text: &str, size: f32, bold: bool, ink: Colour) -> TextKey {
    let ink = (u32::from(ink.r()) << 24)
        | (u32::from(ink.g()) << 16)
        | (u32::from(ink.b()) << 8)
        | u32::from(ink.alpha());
    (text.to_string(), size.to_bits(), bold, ink)
}

fn token(theme: &zonus_ui::Theme, name: &str) -> Colour {
    theme.colour(name, zonus_ui::WidgetState::default())
}

/// A lit pip's letter: whichever ink reads on its colour (yellow and gold take the dark one).
pub(crate) fn pip_ink(theme: &zonus_ui::Theme, lit: &str) -> Colour {
    readable_ink(
        token(theme, lit),
        token(theme, t::INK_DARK),
        token(theme, t::TEXT),
    )
}

pub(crate) const PIPS: [(&str, &str); 4] = [
    ("I", t::PIP_MONITOR),
    ("R", t::PIP_ARM),
    ("M", t::PIP_MUTE),
    ("S", t::PIP_SOLO),
];

#[derive(Default)]
pub struct MixerView {
    pub(crate) scene: MixerScene,
    /// Laid-out texts by (text, size, bold, colour).
    texts: HashMap<(String, u32, bool, u32), TextLayout>,
    size: Size,
    held: bool,
    /// A read-out being typed into.
    field: crate::name_field::NameField,
    /// The devices' mini graphs, drawn by the app from the engine's pixels.
    pub(crate) minis: HashMap<zonus_app_core::arrangement::Uuid, zonus_ui::ImageId>,
    /// A preset dropped, until the app takes it.
    dropped: Option<zonus_app_core::preset_drag::PresetDrag>,
}

impl MixerView {
    pub fn set_scene(&mut self, ctx: &mut WidgetCtx, scene: MixerScene) {
        if scene == self.scene {
            return;
        }
        let theme = ctx.theme().clone();
        let mut texts = HashMap::new();
        for (text, size, bold, ink) in crate::mixer_paint::texts(&theme, &scene) {
            let k = key(&text, size, bold, ink);
            if texts.contains_key(&k) {
                continue;
            }
            let l = match self.texts.remove(&k) {
                Some(l) => l,
                None => ctx.text_layout(&text, &style(size, bold, ink), None),
            };
            texts.insert(k, l);
        }
        self.texts = texts;
        self.scene = scene;
        ctx.request_paint();
    }

    /// Opens the field over `rect` holding `text`.
    pub fn open_field(&mut self, ctx: &mut WidgetCtx, rect: Rect, text: &str) {
        self.field.open(ctx, rect, text);
    }

    /// Opens the menu `rows` at the panel's point `at`; the choice comes back as
    /// `MixerAction::Menu`.
    pub fn show_menu(
        &mut self,
        ctx: &mut WidgetCtx,
        rows: &[zonus_app_core::menu_rows::MenuRow],
        at: Point,
        icons: &crate::icons::MenuIcons,
    ) {
        crate::context_menu::show(ctx, rows, at, icons);
    }

    /// `text` as `set_scene` laid it out.
    pub(crate) fn text(
        &self,
        text: &str,
        size: f32,
        bold: bool,
        ink: Colour,
    ) -> Option<TextLayout> {
        self.texts.get(&key(text, size, bold, ink)).cloned()
    }

    /// `text` centred in `r`, clipped to it.
    pub(crate) fn centred(
        &mut self,
        ctx: &mut PaintCtx,
        text: &str,
        r: Rect,
        size: f32,
        bold: bool,
        ink: Colour,
    ) {
        let Some(l) = self.text(text, size, bold, ink) else {
            return;
        };
        ctx.push_clip(r, 0.0);
        ctx.text(
            &l,
            Point::new(
                (r.x + (r.w - l.width()) / 2.0).max(r.x),
                r.y + (r.h - l.height()) / 2.0,
            ),
        );
        ctx.pop_clip();
    }
}

impl Widget for MixerView {
    fn on_drag_over(
        &mut self,
        ctx: &mut EventCtx,
        over: &zonus_ui::DragOver,
    ) -> zonus_ui::DropEffect {
        if over
            .data
            .get::<zonus_app_core::preset_drag::PresetDrag>()
            .is_none()
        {
            return zonus_ui::DropEffect::None;
        }
        ctx.submit(MixerAction::PresetOver(Some((over.pos.x, over.pos.y))));
        over.proposed
    }

    fn on_drag_leave(&mut self, ctx: &mut EventCtx) {
        ctx.submit(MixerAction::PresetOver(None));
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
        ctx.submit(MixerAction::PresetDrop { x: pos.x, y: pos.y });
        true
    }

    fn tooltip_at(&self, p: Point) -> Option<String> {
        let (x, y) = (p.x as i32, p.y as i32);
        self.scene
            .tips
            .iter()
            .find(|(r, _)| r.contains(x, y))
            .map(|(_, t)| t.clone())
    }

    /// A new theme: every laid-out text carries the old one's ink.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        let theme = ctx.theme().clone();
        self.texts.clear();
        for (text, size, bold, ink) in crate::mixer_paint::texts(&theme, &self.scene) {
            let k = key(&text, size, bold, ink);
            if let std::collections::hash_map::Entry::Vacant(e) = self.texts.entry(k) {
                e.insert(ctx.text_layout(&text, &style(size, bold, ink), None));
            }
        }
        ctx.request_paint();
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &zonus_ui::Action) -> bool {
        if self.field.take(ctx, action) {
            return true;
        }
        let Some(id) = crate::context_menu::chosen(action) else {
            return false;
        };
        ctx.submit(MixerAction::Menu(id));
        true
    }

    fn layout(&mut self, ctx: &mut zonus_ui::LayoutCtx, size: Size) {
        self.field.place(ctx);
        if size != self.size {
            self.size = size;
            ctx.submit(MixerAction::Resized(size));
        }
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        if ctx.phase() == Phase::Capture {
            return;
        }
        let at = ctx.local(e.pos);
        if self.field.contains(at) {
            return;
        }
        match e.kind {
            PointerKind::Down(PointerButton::Secondary) if !self.held => {
                ctx.submit(MixerAction::Context { x: at.x, y: at.y });
            }
            PointerKind::Down(PointerButton::Primary) => {
                self.held = true;
                ctx.capture_pointer();
                ctx.submit(MixerAction::Press {
                    x: at.x,
                    y: at.y,
                    clicks: e.click_count,
                    mods: crate::convert::mods(&e.modifiers),
                });
            }
            PointerKind::Move if self.held => {
                ctx.submit(MixerAction::Drag { x: at.x, y: at.y });
            }
            PointerKind::Up(PointerButton::Primary) if self.held => {
                self.held = false;
                ctx.release_pointer();
                ctx.submit(MixerAction::Release { x: at.x, y: at.y });
            }
            PointerKind::Wheel { delta, .. } => {
                let (dx, dy) = match delta {
                    ScrollDelta::Lines(x, y) => (x * 40.0, y * 40.0),
                    ScrollDelta::Pixels(x, y) => (x, y),
                };
                // Sideways is the only way a mixer scrolls: a vertical wheel scrolls it too.
                let d = if dx.abs() > dy.abs() { dx } else { dy };
                ctx.submit(MixerAction::Scroll(-d));
            }
            _ => return,
        }
        ctx.set_handled();
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let Size { w, h } = ctx.size();
        let theme = ctx.theme().clone();
        let colours = SkinColours::of(&theme, self.scene.skin.id);
        self.paint_panel(ctx, &colours, Rect::new(0.0, 0.0, w, h));
        let top = self.scene.header.h as f32;
        let strips = std::mem::take(&mut self.scene.strips);
        ctx.push_clip(Rect::new(0.0, top, w, (h - top).max(0.0)), 0.0);
        for s in &strips {
            self.paint_skinned_strip(ctx, &colours, s);
        }
        self.paint_separators(ctx);
        // A send cable in the air: over the strips, every one saying whether it takes it.
        if let Some(cable) = self.scene.cable.clone() {
            let ink = theme.colour(crate::theme::tokens::TEXT, zonus_ui::WidgetState::default());
            let pt = crate::mixer_paint::CABLE_PT;
            let label = cable
                .label
                .as_ref()
                .and_then(|l| self.text(l, pt, true, ink));
            crate::cable_paint::paint_targets(ctx, &cable, w, label.as_ref());
        }
        // The strip a preset from the browser would land on.
        if let Some(m) = self.scene.preset_target {
            let accent = theme.colour(
                crate::theme::tokens::ACCENT,
                zonus_ui::WidgetState::default(),
            );
            let r = Rect::new(
                m.x as f32 + 1.0,
                m.y as f32 + 1.0,
                m.w as f32 - 2.0,
                m.h as f32 - 2.0,
            );
            ctx.stroke(
                r,
                0.0,
                zonus_ui::Border {
                    width: 2.0,
                    colour: accent,
                },
            );
        }
        // Where a strip dragged by its name would land, over the strips.
        if let Some(m) = self.scene.reorder_marker {
            let accent = theme.colour(
                crate::theme::tokens::ACCENT,
                zonus_ui::WidgetState::default(),
            );
            ctx.fill(
                Rect::new(m.x as f32, m.y as f32, m.w as f32, m.h as f32),
                accent,
            );
        }
        ctx.pop_clip();
        self.scene.strips = strips;
    }
}

/// The mixer in its dock panel: the strips, and under them a scrollbar spanning the strips' area
/// alone -- the master's column has none under it (C++ `tracksVp`).
pub struct MixerPanel {
    pub view: zonus_ui::WidgetId,
    bar: zonus_ui::WidgetId,
    left: zonus_ui::WidgetId,
    right: zonus_ui::WidgetId,
    /// The mini graphs' images.
    minis: std::cell::RefCell<crate::mixer_minis::MiniCache>,
}

impl MixerPanel {
    /// The panel inside `parent`, which becomes a flex column.
    pub fn build(ui: &mut zonus_ui::Ui, parent: zonus_ui::WidgetId) -> Option<Self> {
        use crate::arrangement::{fixed, grow, grow_row};
        use zonus_ui::taffy::prelude::*;
        let thickness = ui
            .theme()
            .metric(
                zonus_ui::tokens::SCROLL_SIZE,
                zonus_ui::WidgetState::default(),
            )
            .max(8.0);
        ui.set_style(
            parent,
            zonus_ui::taffy::Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                ..zonus_ui::taffy::Style::DEFAULT
            },
        );
        let view = ui.add_child_styled(parent, MixerView::default(), grow())?;
        let row = ui.add_child_styled(
            parent,
            zonus_ui::Container::new(),
            grow_row(Some(thickness)),
        )?;
        let filler = || fixed(length(0.0), percent(1.0));
        let left = ui.add_child_styled(
            row,
            zonus_ui::Container::with_background(t::HEADER),
            filler(),
        )?;
        let bar = ui.add_child_styled(
            row,
            zonus_ui::ScrollBar::new(zonus_ui::Axis::Horizontal),
            grow(),
        )?;
        let right = ui.add_child_styled(
            row,
            zonus_ui::Container::with_background(t::HEADER),
            filler(),
        )?;
        Some(Self {
            view,
            bar,
            left,
            right,
            minis: Default::default(),
        })
    }

    /// The strips, and the bar's range over the strips' area.
    /// The devices whose mini graph has a picture now.
    /// The preset dropped on the strips, taken.
    pub fn take_dropped(
        &self,
        ui: &mut zonus_ui::Ui,
    ) -> Option<zonus_app_core::preset_drag::PresetDrag> {
        ui.with_widget::<MixerView, _>(self.view, |w, _| w.dropped.take())
            .flatten()
    }

    pub fn mini_devices(&self) -> Vec<zonus_app_core::arrangement::Uuid> {
        self.minis.borrow().devices()
    }

    /// The mini graphs' pictures: the ones `wants` names, drawn by `render` where they must be.
    pub fn set_minis(
        &self,
        ui: &mut zonus_ui::Ui,
        wants: &[crate::mixer_minis::MiniWant],
        render: &mut dyn FnMut(zonus_app_core::arrangement::Uuid, u32, u32) -> Option<Vec<u8>>,
    ) {
        let minis = self.minis.borrow_mut().update(ui, wants, render);
        ui.with_widget::<MixerView, _>(self.view, |w, ctx| {
            let minis: HashMap<_, _> = minis.into_iter().collect();
            if minis != w.minis {
                w.minis = minis;
                ctx.request_paint();
            }
        });
    }

    pub fn show(&self, ui: &mut zonus_ui::Ui, scene: MixerScene, m: &zonus_app_core::mixer::Mixer) {
        use crate::arrangement::fixed;
        use zonus_ui::taffy::prelude::*;
        ui.with_widget::<MixerView, _>(self.view, |w, ctx| w.set_scene(ctx, scene));
        let master = m.master_width() as f32;
        let (l, r) = if m.options.master_on_left {
            (master, 0.0)
        } else {
            (0.0, master)
        };
        ui.set_style(self.left, fixed(length(l), percent(1.0)));
        ui.set_style(self.right, fixed(length(r), percent(1.0)));
        let (cw, vw, x) = (
            m.content_width() as f32,
            m.strips_width() as f32,
            m.scroll_x as f32,
        );
        ui.with_widget::<zonus_ui::ScrollBar, _>(self.bar, |b, ctx| b.set_metrics(ctx, cw, vw, x));
    }

    /// The send or receive list of an S/R pad or a send position, opened under `pad` (in the
    /// strips' pixels). Its presses come back as the header list's do (`ArrangementAction::SendList`).
    pub fn open_send_list(
        &self,
        ui: &mut zonus_ui::Ui,
        list: zonus_app_core::send_list::SendList,
        pad: Rect,
    ) -> Option<zonus_ui::WidgetId> {
        let origin = ui.rect(self.view)?.origin();
        let popup = ui.open_popup(
            self.view,
            crate::send_list::SendListPopup::default(),
            pad.translate(origin),
            zonus_ui::Placement::Below,
        )?;
        ui.with_widget::<crate::send_list::SendListPopup, _>(popup, |w, ctx| w.set_list(ctx, list));
        Some(popup)
    }

    /// An action of the panel's: the strips' own, or the bar's.
    pub fn on_action(&self, action: &zonus_ui::Action) -> Option<MixerAction> {
        if let Some(a) = action.get::<MixerAction>() {
            return Some(*a);
        }
        match (action.get::<zonus_ui::ScrollBarAction>()?, action.source) {
            (zonus_ui::ScrollBarAction::Scrolled(o), s) if s == self.bar => {
                Some(MixerAction::ScrollTo(*o))
            }
            _ => None,
        }
    }
}
