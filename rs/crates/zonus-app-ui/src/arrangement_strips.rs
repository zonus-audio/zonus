//! The arrangement's strips: the lanes, with the playhead's layer (the ruler is
//! `arrangement_ruler.rs`, the header column `arrangement_headers.rs`). Each is as big as what it shows and paints the scene
//! `zonus-app-core::arrangement` made for it; each reports the wheel, and the ruler a click, as an
//! `ArrangementAction`. None of them scrolls itself.

use std::collections::HashMap;

#[path = "arrangement_blocks.rs"]
mod blocks;

use zonus_app_core::arrangement::LanesScene;
use zonus_app_core::clip_menu::MenuRow;
use zonus_app_core::grid_lines::GridLineKind;
use zonus_app_core::keys::Mods;
use zonus_ui::{
    Border, Colour, CursorIcon, EventCtx, LayoutCtx, PaintCtx, Phase, Point, PointerButton,
    PointerEvent, PointerKind, Rect, ScrollDelta, Size, TextLayout, TextStyle, Widget, WidgetCtx,
    WidgetState, tokens as ui_tokens,
};

use crate::colours::{brighter, with_alpha};
use crate::convert::mods;
use crate::theme::tokens as t;

/// Files from the OS over the lanes (`DroppedFiles`): where they are, gone, or dropped. Only a
/// drag holding something importable is taken.
#[derive(Clone, Debug, PartialEq)]
pub enum FileDropAction {
    Over {
        x: f32,
        y: f32,
        files: Vec<std::path::PathBuf>,
    },
    Leave,
    Drop {
        x: f32,
        y: f32,
        files: Vec<std::path::PathBuf>,
    },
}

/// The importable files a drag carries, if it carries any.
fn dropped_files(data: &zonus_ui::DragData) -> Option<&[std::path::PathBuf]> {
    let files = &data.get::<zonus_ui::DroppedFiles>()?.0;
    files
        .iter()
        .any(|f| zonus_app_core::import_flow::is_importable_file(f))
        .then_some(files.as_slice())
}

/// What the strips report.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ArrangementAction {
    /// The lanes strip's size changed: the viewport.
    Resized(Size),
    /// The S/R pad's open list reported something.
    SendList(crate::send_list::SendListEvent),
    /// The wheel, in pixels: positive shows what is further right or down.
    Scroll {
        dx: f32,
        dy: f32,
    },
    /// The wheel over any strip, in pixels (`dx`, `dy`, positive shows what is further right or
    /// down), the zoom factor its notches make, at (x, y) in the strip; the app reads `mods`
    /// through the wheel's roles: a zoom around the point, or a scroll.
    Wheel {
        dx: f32,
        dy: f32,
        zoom: f64,
        x: f32,
        y: f32,
        mods: Mods,
    },
    /// The ruler: a press at its x (a loop drag, or a click that locates), the drag, the
    /// release; `mods` are the modifiers held, for the app's roles. A move without a press, for
    /// the cursor.
    RulerPress {
        x: f32,
        y: f32,
        mods: Mods,
        /// 2 for a double click: the bar's meter menu.
        clicks: u8,
    },
    RulerDrag {
        x: f32,
        mods: Mods,
    },
    RulerRelease {
        x: f32,
        mods: Mods,
    },
    RulerHover {
        x: f32,
    },
    /// A press in the header column at x, y: on a control, or on the header body. `clicks` counts a
    /// double click; `mods` are the modifiers held.
    HeaderPress {
        x: f32,
        y: f32,
        clicks: u8,
        mods: Mods,
    },
    /// The pointer moved while the press is held.
    HeaderDrag {
        x: f32,
        y: f32,
    },
    /// A preset from the browser over the header column at (x, y), and whether it is a track
    /// template (it lands between tracks); None when it left.
    HeaderPresetOver(Option<(f32, f32, bool)>),
    /// A preset dropped on the header column at (x, y): `ArrangementPanel::take_header_preset`
    /// hands it over.
    HeaderPresetDrop {
        x: f32,
        y: f32,
    },
    /// The press let go; `mods` held (a send cable dropped may make pre-fader sends).
    HeaderRelease {
        x: f32,
        y: f32,
        mods: Mods,
    },
    /// The pointer over the header column with nothing held: the app picks the cursor.
    HeaderHover {
        x: f32,
        y: f32,
    },
    /// The header column's right edge pressed, dragged and let go, at window x: its width.
    ColumnPress {
        x: f32,
        clicks: u8,
    },
    ColumnDrag {
        x: f32,
    },
    ColumnRelease,
    /// A right-click in the header column.
    HeaderContext {
        x: f32,
        y: f32,
    },
    /// An item of a header column menu was chosen.
    HeaderMenu(u32),
    /// A right-click on the tempo lane at x, y.
    TempoContext {
        x: f32,
        y: f32,
    },
    /// A right-click on the marker lane at x.
    MarkerContext {
        x: f32,
    },
    /// An item of the tempo or marker lane's menu was chosen.
    TimelineMenu(u32),
    /// A right-click in the corner above the header column, at x, y: the layout menu.
    CornerContext {
        x: f32,
        y: f32,
    },
    /// The corner's hidden-tracks control: peek at them, or put them away again.
    CornerPeek,
    /// An item of the corner's layout menu was chosen.
    CornerMenu(u32),
    /// A press in the lanes at x, y, with `mods` held.
    LanePress {
        x: f32,
        y: f32,
        clicks: u8,
        mods: Mods,
    },
    /// The pointer moved while the press is held.
    LaneDrag {
        x: f32,
        y: f32,
        mods: Mods,
    },
    LaneRelease {
        x: f32,
        y: f32,
        mods: Mods,
    },
    /// A modifier pressed or let go while the press is held, the pointer still: a drag may change
    /// what it does (⌥ copies) before the pointer moves again.
    LaneModifiers {
        mods: Mods,
    },
    /// The pointer moved over the lanes with nothing held: the app picks the cursor.
    LaneHover {
        x: f32,
        y: f32,
    },
    /// The pointer left the lanes: the mouse line goes with it.
    LaneLeave,
    /// A right-click in the lanes: the app selects and builds the menu.
    LaneContext {
        x: f32,
        y: f32,
    },
    /// An item of the lanes' context menu was chosen.
    LaneMenu(u32),
    /// The pointer over the tempo lane with nothing held, or ⇧ pressed or let go there: the app
    /// picks the cursor.
    TempoHover {
        x: f32,
        y: f32,
    },
    /// The same over the marker lane, at its x.
    MarkerHover {
        x: f32,
    },
    /// A press in the tempo lane at its x, y.
    TempoPress {
        x: f32,
        y: f32,
        clicks: u8,
        mods: Mods,
    },
    TempoDrag {
        x: f32,
        y: f32,
        mods: Mods,
    },
    TempoRelease {
        mods: Mods,
    },
    /// A press in the marker lane at its x; `name` is the marker whose painted name it is on.
    MarkerPress {
        x: f32,
        clicks: u8,
        mods: Mods,
        name: Option<i32>,
    },
    MarkerDrag {
        x: f32,
        mods: Mods,
    },
    MarkerRelease {
        mods: Mods,
    },
    /// A right-click on comp `index`'s chip of comp group `comp`, at x, y in the lanes.
    CompChipContext {
        comp: zonus_app_core::arrangement::Uuid,
        index: i32,
        x: f32,
        y: f32,
    },
    /// A comp's chip was clicked: comp `index` of `comp`, or the "+" (`index` -1).
    CompChip {
        comp: zonus_app_core::arrangement::Uuid,
        index: i32,
    },
}

pub(crate) fn colour(ctx: &PaintCtx, token: &str) -> Colour {
    ctx.colour(token, WidgetState::default())
}

/// Over a track mute or solo keeps silent, in its lane, its header and its strip: the lanes'
/// ground, so its colours recede in every theme.
pub(crate) fn silenced_veil(ctx: &PaintCtx) -> Colour {
    with_alpha(colour(ctx, t::LANE), 0.5)
}

pub(crate) fn vline(ctx: &mut PaintCtx, x: f32, y0: f32, y1: f32, c: Colour) {
    ctx.fill(Rect::new(x.round(), y0, 1.0, (y1 - y0).max(0.0)), c);
}

pub(crate) fn hline(ctx: &mut PaintCtx, y: f32, x0: f32, x1: f32, c: Colour) {
    ctx.fill(Rect::new(x0, y.round(), (x1 - x0).max(0.0), 1.0), c);
}

pub(crate) fn style(size: f32, bold: bool, colour: Colour) -> TextStyle {
    TextStyle {
        size,
        weight: if bold { 700.0 } else { 400.0 },
        colour,
        ..TextStyle::default()
    }
}

/// The wheel over any of the strips, handed to the app with the modifiers held: what they mean
/// (a zoom, a sideways scroll) is the keymap's (`gestures::Held::wheel`).
pub(crate) fn wheel(ctx: &mut EventCtx, e: &PointerEvent, anchor: Point) {
    if ctx.phase() == Phase::Capture {
        return;
    }
    let PointerKind::Wheel { delta, .. } = e.kind else {
        return;
    };
    let (dx, dy) = match delta {
        ScrollDelta::Lines(x, y) => {
            let l = ctx
                .theme()
                .metric(ui_tokens::SCROLL_LINE, WidgetState::default());
            let l = if l > 0.0 { l } else { 40.0 };
            (x * l, y * l)
        }
        ScrollDelta::Pixels(x, y) => (x, y),
    };
    let notches = match delta {
        ScrollDelta::Lines(_, y) => f64::from(y),
        ScrollDelta::Pixels(_, y) => f64::from(y) / 40.0,
    };
    ctx.submit(ArrangementAction::Wheel {
        dx,
        dy,
        zoom: 1.25f64.powf(notches),
        x: anchor.x,
        y: anchor.y,
        mods: mods(&e.modifiers),
    });
    ctx.set_handled();
}

/// Clip names laid out, by the string, size, weight and colour they were laid out with.
#[derive(Default)]
pub(crate) struct Texts(HashMap<(String, u32, bool, u32), TextLayout>);

impl Texts {
    /// `text` laid out, taken from these when it was laid out before, and kept in `kept`.
    pub(crate) fn lay(
        &mut self,
        kept: &mut Texts,
        ctx: &mut WidgetCtx,
        text: &str,
        (size, bold, col): (f32, bool, Colour),
    ) -> TextLayout {
        let key = (text.to_string(), size.to_bits(), bold, col.0);
        let layout = match self.0.remove(&key) {
            Some(l) => l,
            None => ctx.text_layout(text, &style(size, bold, col), None),
        };
        kept.0.insert(key, layout.clone());
        layout
    }
}

pub use crate::arrangement_ruler::Ruler;

// --- the lanes -------------------------------------------------------------------------------

#[derive(Default)]
pub struct Lanes {
    pub(crate) scene: LanesScene,
    names: Texts,
    shown: Vec<Option<TextLayout>>,
    track_ghost_name: Option<TextLayout>,
    /// The name of the ghost aimed at each folder, as the scene's `folds`.
    pub(crate) fold_ghost_names: Vec<Option<TextLayout>>,
    size: Size,
    held: bool,
    /// The comp results' chips and take counts, laid out, by clip.
    heads: Vec<Option<HeadTexts>>,
    /// Each clip's header badges (its gain, its switches' tiles), laid out.
    badges: Vec<Option<crate::arrangement_clip_paint::BadgeTexts>>,
    /// Each clip's warp band texts (the rates), laid out with the scene.
    warps: Vec<Option<crate::arrangement_warp_paint::WarpTexts>>,
    /// A take row's "M", off and on.
    mute_ink: Option<[TextLayout; 4]>,
    /// Where the last paint put each comp chip: its comp, and which (-1 the "+", -2 the compact
    /// dropdown). A click is answered from what was drawn.
    chip_hits: Vec<(Rect, zonus_app_core::arrangement::Uuid, i32)>,
    /// A clip's name being typed over it.
    name: crate::name_field::NameField,
    /// A held drag at the strip's edge scrolls.
    edge: crate::edge_scroll::EdgeScroll,
    /// A recording as it runs, on each armed lane.
    live: Vec<zonus_app_core::record_live::LiveBlock>,
    /// The transport's loop glyph, drawn in a clip's loop switch.
    loop_icon: Option<zonus_ui::ImageId>,
    /// "❄ FROZEN", the badge on a frozen lane.
    frozen_badge: Option<TextLayout>,
    /// Each frozen block's channel tile and name, as the scene's `frozen`.
    frozen_texts: Vec<crate::arrangement_clip_paint::FrozenTexts>,
    /// "● Rec", the caption on a recording as it runs.
    rec_caption: Option<TextLayout>,
    /// "⊕ new take", on a folder's strip while a clip is aimed at it.
    new_take: Option<TextLayout>,
    /// "⊕ new track", in a clip drag's placeholder below the last track.
    new_track: Option<TextLayout>,
    /// The spectrograms' images, by waveform (`spectro_images`).
    images: std::collections::HashMap<crate::spectro_images::PictureKey, zonus_ui::ImageId>,
    /// A spectrogram's frequency labels: 100, 1k, 10k.
    freq_labels: Option<[TextLayout; 3]>,
    ghost_freq_labels: Option<[TextLayout; 3]>,
    /// Where the pointer last hovered, while it is over the lanes: a bare modifier change asks
    /// for the cursor there again.
    hover: Option<zonus_ui::Point>,
}

/// A clip's name strip: 11 bold, dimmer when it is muted.
/// A comp header's texts: its chips' labels and its take count.
pub(crate) struct HeadTexts {
    pub chips: Vec<TextLayout>,
    pub takes: TextLayout,
    /// "▾ " and the active comp's label: the compact switcher when the chips do not fit.
    pub dropdown: TextLayout,
}

impl Lanes {
    /// The strip, with the loop glyph its clips' loop switches show.
    pub fn new(loop_icon: Option<zonus_ui::ImageId>) -> Self {
        Self {
            loop_icon,
            ..Default::default()
        }
    }

    /// A recording's blocks as they grow (empty when none runs): only they change.
    pub fn set_live(
        &mut self,
        ctx: &mut WidgetCtx,
        live: Vec<zonus_app_core::record_live::LiveBlock>,
    ) {
        if self.rec_caption.is_none() && !live.is_empty() {
            let rec = ctx.theme().colour(t::RECORD, WidgetState::default());
            self.rec_caption = Some(ctx.text_layout("\u{25cf} Rec", &style(11.0, true, rec), None));
        }
        if live != self.live {
            self.live = live;
            ctx.request_paint();
        }
    }

    /// The scene, and the images its spectrograms are drawn from (registered by the panel).
    pub fn set_scene(
        &mut self,
        ctx: &mut WidgetCtx,
        scene: LanesScene,
        images: std::collections::HashMap<crate::spectro_images::PictureKey, zonus_ui::ImageId>,
    ) {
        self.images = images;
        if self.freq_labels.is_none() {
            let ink = with_alpha(ctx.theme().colour(t::TEXT, WidgetState::default()), 0.55);
            self.freq_labels = Some(
                ["100", "1k", "10k"].map(|l| ctx.text_layout(l, &style(9.0, false, ink), None)),
            );
        }
        if scene == self.scene {
            return;
        }
        let ghosts = || {
            (scene.track_ghost.iter()).chain(scene.folds.iter().filter_map(|f| f.ghost.as_ref()))
        };
        if let Some(c) = ghosts().find(|c| c.wave.as_ref().is_some_and(|w| w.picture.is_some()))
            && self.ghost_freq_labels.is_none()
        {
            let ink = with_alpha(
                ctx.theme().colour(t::TEXT, WidgetState::default()),
                0.55 * c.opacity,
            );
            self.ghost_freq_labels = Some(
                ["100", "1k", "10k"].map(|l| ctx.text_layout(l, &style(9.0, false, ink), None)),
            );
        }
        let text = ctx.theme().colour(t::TEXT, WidgetState::default());
        // A name is laid out once and kept while it is on screen, so a scroll lays out only what
        // came into view.
        // lays nothing out.
        let mut kept = Texts::default();
        self.shown = scene
            .clips
            .iter()
            .map(|c| {
                let (label, col) = Self::clip_label(c, text);
                (c.w > 8.0 && !label.is_empty())
                    .then(|| self.names.lay(&mut kept, ctx, &label, (11.0, true, col)))
            })
            .collect();
        // A ghost's name takes its opacity, as the rest of it does.
        let mut ghost_name = |c: &zonus_app_core::arrangement::ClipBox| {
            let (label, ink) = Self::clip_label(c, text);
            (c.w > 8.0 && !label.is_empty()).then(|| {
                let ink = ink.with_alpha((f32::from(ink.alpha()) * c.opacity) as u8);
                self.names.lay(&mut kept, ctx, &label, (11.0, true, ink))
            })
        };
        self.track_ghost_name = scene.track_ghost.as_ref().and_then(&mut ghost_name);
        self.fold_ghost_names = (scene.folds.iter())
            .map(|f| f.ghost.as_ref().and_then(&mut ghost_name))
            .collect();
        self.badges = (scene.clips.iter())
            .map(|c| Self::badge_texts(ctx, c, &mut self.names, &mut kept))
            .collect();
        self.frozen_texts = (scene.frozen.iter())
            .map(|f| Self::frozen_texts(ctx, f, &mut self.names, &mut kept))
            .collect();
        self.warps = (scene.clips.iter())
            .map(|c| (c.warp.as_ref()).map(|b| crate::arrangement_warp_paint::warp_texts(ctx, b)))
            .collect();
        self.names = kept;
        let theme = ctx.theme().clone();
        let ink = |k| theme.colour(k, WidgetState::default());
        let (on, off, muted) = (
            ink(t::LANE_EDGE),
            ink(t::TEXT_SECONDARY),
            ink(t::TEXT_MUTED),
        );
        self.heads = scene
            .clips
            .iter()
            .map(|c| {
                c.comp.as_ref().map(|b| HeadTexts {
                    chips: b
                        .chips
                        .iter()
                        .map(|(label, active)| {
                            ctx.text_layout(
                                label,
                                &style(11.0, true, if *active { on } else { off }),
                                None,
                            )
                        })
                        .collect(),
                    takes: ctx.text_layout(
                        &format!("{} take{}", b.takes, if b.takes == 1 { "" } else { "s" }),
                        &style(10.0, false, muted),
                        None,
                    ),
                    dropdown: {
                        let active = b
                            .chips
                            .iter()
                            .find(|(_, a)| *a)
                            .map_or("", |(l, _)| l.as_str());
                        ctx.text_layout(&format!("\u{25be} {active}"), &style(11.0, true, on), None)
                    },
                })
            })
            .collect();
        if self.mute_ink.is_none() {
            let mut m = |l: &str, c| ctx.text_layout(l, &style(9.0, true, c), None);
            self.mute_ink = Some([m("M", muted), m("M", on), m("S", muted), m("S", on)]);
        }
        if self.new_take.is_none() {
            let label = ctx.text_layout("\u{2295} new take", &style(10.0, false, muted), None);
            self.new_take = Some(label);
        }
        if self.new_track.is_none() {
            let label = ctx.text_layout("\u{2295} new track", &style(10.0, false, muted), None);
            self.new_track = Some(label);
        }
        if self.frozen_badge.is_none() {
            let bright = with_alpha(ink(t::TEXT_BRIGHT), 0.85);
            let badge = ctx.text_layout("\u{2744} FROZEN", &style(9.5, true, bright), None);
            self.frozen_badge = Some(badge);
        }
        self.scene = scene;
        ctx.request_paint();
    }

    /// Opens the context menu `rows` at the strip's point `at`; the choice comes back as
    /// `ArrangementAction::LaneMenu`.
    pub fn show_menu(
        &mut self,
        ctx: &mut WidgetCtx,
        rows: &[MenuRow],
        at: Point,
        icons: &crate::icons::MenuIcons,
    ) {
        crate::context_menu::show(ctx, rows, at, icons);
    }

    /// Opens the field for a clip's name over `rect`.
    pub fn open_name(&mut self, ctx: &mut WidgetCtx, rect: Rect, text: &str) {
        self.name.open(ctx, rect, text);
    }

    /// Where comp `index`'s chip of `comp` was last painted.
    pub fn chip_rect(&self, comp: zonus_app_core::arrangement::Uuid, index: i32) -> Option<Rect> {
        self.chip_hits
            .iter()
            .find(|(_, c, i)| *c == comp && *i == index)
            .map(|(r, ..)| *r)
    }

    /// The cursor over the lanes, as the app decided from what is under the pointer.
    pub fn set_cursor(&mut self, ctx: &mut WidgetCtx, cursor: Option<CursorIcon>) {
        ctx.set_cursor(cursor);
    }
}

impl Widget for Lanes {
    /// Leaving the lanes takes the mouse line with it: a line left where the pointer last was
    /// lies about where it is.
    fn on_hover(&mut self, ctx: &mut EventCtx, hovered: bool) {
        if !hovered {
            self.hover = None;
            ctx.submit(ArrangementAction::LaneLeave);
        }
    }

    /// ⇧ pressed or let go with the pointer still: the cursor is asked for again where it is, so
    /// the point tool's shows at once (C++ `modifierKeysChanged`). While a press is held, the drag
    /// is told instead.
    fn on_modifiers(&mut self, ctx: &mut EventCtx, modifiers: zonus_ui::Modifiers) {
        if ctx.phase() == Phase::Capture {
            return;
        }
        if self.held {
            ctx.submit(ArrangementAction::LaneModifiers {
                mods: mods(&modifiers),
            });
            return;
        }
        if let Some(at) = self.hover {
            ctx.submit(ArrangementAction::LaneHover { x: at.x, y: at.y });
        }
    }

    /// The theme changed: the text laid out in the old one's colours is laid out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        self.names = Texts::default();
        self.mute_ink = None;
        self.frozen_badge = None;
        self.rec_caption = None;
        self.new_take = None;
        self.new_track = None;
        self.freq_labels = None;
        self.ghost_freq_labels = None;
        let scene = std::mem::take(&mut self.scene);
        let images = std::mem::take(&mut self.images);
        self.set_scene(ctx, scene, images);
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let local = ctx.local(e.pos);
        if self.name.contains(local) {
            return;
        }
        if ctx.phase() != Phase::Capture {
            // A comp's chip, answered from where the last paint drew it.
            if e.kind == PointerKind::Down(PointerButton::Primary)
                && let Some(&(_, comp, index)) =
                    self.chip_hits.iter().find(|(r, ..)| r.contains(local))
            {
                ctx.submit(ArrangementAction::CompChip { comp, index });
                ctx.set_handled();
                return;
            }
            // A comp's chip, right-clicked: its own menu ("+" has none).
            if e.kind == PointerKind::Down(PointerButton::Secondary)
                && !self.held
                && let Some(&(_, comp, index)) = self
                    .chip_hits
                    .iter()
                    .find(|(r, _, i)| (*i >= 0 || *i == -2) && r.contains(local))
            {
                ctx.submit(ArrangementAction::CompChipContext {
                    comp,
                    index,
                    x: local.x,
                    y: local.y,
                });
                ctx.set_handled();
                return;
            }
            let mods = mods(&e.modifiers);
            match e.kind {
                PointerKind::Down(PointerButton::Secondary) if !self.held => {
                    ctx.submit(ArrangementAction::LaneContext {
                        x: local.x,
                        y: local.y,
                    });
                    ctx.set_handled();
                    return;
                }
                PointerKind::Down(PointerButton::Primary) => {
                    self.held = true;
                    ctx.capture_pointer();
                    ctx.submit(ArrangementAction::LanePress {
                        x: local.x,
                        y: local.y,
                        clicks: e.click_count,
                        mods,
                    });
                    ctx.set_handled();
                    return;
                }
                PointerKind::Move => {
                    self.hover = (!self.held).then_some(local);
                    ctx.submit(if self.held {
                        ArrangementAction::LaneDrag {
                            x: local.x,
                            y: local.y,
                            mods,
                        }
                    } else {
                        ArrangementAction::LaneHover {
                            x: local.x,
                            y: local.y,
                        }
                    });
                    if self.held {
                        self.edge.moved(ctx, local, mods);
                        ctx.set_handled();
                        return;
                    }
                }
                PointerKind::Up(PointerButton::Primary) if self.held => {
                    self.held = false;
                    self.edge.stop(ctx);
                    ctx.release_pointer();
                    ctx.submit(ArrangementAction::LaneRelease {
                        x: local.x,
                        y: local.y,
                        mods,
                    });
                    ctx.set_handled();
                    return;
                }
                _ => {}
            }
        }
        wheel(ctx, e, local);
    }

    fn on_timer(&mut self, ctx: &mut EventCtx, timer: zonus_ui::TimerId) {
        if self.held {
            self.edge.tick(ctx, timer);
        }
    }

    fn on_child_action(&mut self, ctx: &mut EventCtx, action: &zonus_ui::Action) -> bool {
        if self.name.take(ctx, action) {
            return true;
        }
        let Some(id) = crate::context_menu::chosen(action) else {
            return false;
        };
        ctx.submit(ArrangementAction::LaneMenu(id));
        true
    }

    fn on_drag_over(
        &mut self,
        ctx: &mut EventCtx,
        over: &zonus_ui::DragOver,
    ) -> zonus_ui::DropEffect {
        let Some(files) = dropped_files(over.data) else {
            return zonus_ui::DropEffect::None;
        };
        ctx.submit(FileDropAction::Over {
            x: over.pos.x,
            y: over.pos.y,
            files: files.to_vec(),
        });
        over.proposed
    }

    fn on_drag_leave(&mut self, ctx: &mut EventCtx) {
        ctx.submit(FileDropAction::Leave);
    }

    fn on_drop(
        &mut self,
        ctx: &mut EventCtx,
        data: &zonus_ui::DragData,
        pos: Point,
        _: zonus_ui::DropEffect,
    ) -> bool {
        let Some(files) = dropped_files(data) else {
            return false;
        };
        ctx.submit(FileDropAction::Drop {
            x: pos.x,
            y: pos.y,
            files: files.to_vec(),
        });
        true
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, size: Size) {
        self.name.place(ctx);
        if size != self.size {
            self.size = size;
            ctx.submit(ArrangementAction::Resized(size));
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let Size { w, h } = ctx.size();
        ctx.push_clip(Rect::new(0.0, 0.0, w, h), 0.0);
        ctx.fill(Rect::new(0.0, 0.0, w, h), colour(ctx, t::LANE));
        let (even, odd, edge) = (
            colour(ctx, t::LANE_EVEN),
            colour(ctx, t::LANE_ODD),
            colour(ctx, t::LANE_EDGE),
        );
        for b in &self.scene.bands {
            ctx.fill(
                Rect::new(0.0, b.y, w, b.height),
                if b.even { even } else { odd },
            );
        }
        let (sub, beat, bar) = (
            colour(ctx, t::GRID_SUB),
            colour(ctx, t::GRID_BEAT),
            colour(ctx, t::GRID_BAR),
        );
        for l in &self.scene.lines {
            let c = match l.kind {
                GridLineKind::Sub => sub,
                GridLineKind::Beat => beat,
                GridLineKind::Bar => bar,
            };
            vline(ctx, l.x, 0.0, h, c);
        }
        for b in &self.scene.bands {
            hline(ctx, b.y + b.height - 1.0, 0.0, w, edge);
        }
        let accent = colour(ctx, t::ACCENT);
        let note = brighter(accent, 0.6);
        let text = colour(ctx, t::TEXT);
        for f in &self.scene.folder_summaries {
            Self::paint_folder_summary(ctx, f);
        }
        for (i, f) in self.scene.frozen.iter().enumerate() {
            let texts = self.frozen_texts.get(i);
            Self::paint_frozen_lane(ctx, f, self.frozen_badge.as_ref(), texts);
        }
        for f in &self.scene.folds {
            Self::paint_fold_ground(ctx, f);
        }
        self.paint_blocks(ctx, accent, note, text);
        // The punch and loop regions, over everything but what is being done now.
        let regions = [
            (self.scene.punch_band, t::RECORD),
            (self.scene.loop_band, t::LOOP),
        ];
        for (band, token) in regions {
            if let Some((a, b)) = band {
                let c = colour(ctx, token);
                let h = ctx.size().h;
                ctx.fill(Rect::new(a, 0.0, b - a, h), with_alpha(c, 0.10));
                vline(ctx, a, 0.0, h, c);
                vline(ctx, b, 0.0, h, c);
            }
        }
        for (k, f) in self.scene.folds.iter().enumerate() {
            Self::paint_fold_over(ctx, f, self.mute_ink.as_ref(), self.new_take.as_ref());
            self.paint_fold_ghost(ctx, k, (accent, note, text));
        }
        let veil = silenced_veil(ctx);
        for &(y, height) in &self.scene.silenced {
            ctx.fill(Rect::new(0.0, y, w, height - 1.0), veil);
        }
        crate::live_paint::paint_live(ctx, &self.live, self.rec_caption.as_ref());
        let width = ctx.size().w;
        crate::new_track_paint::paint_new_tracks(
            ctx,
            &self.scene.new_tracks,
            width,
            self.new_track.as_ref(),
        );
        // Where dragged audio files would land (C++ `fileDragActive`).
        if let Some((x, y, w, h)) = self.scene.drop_outline {
            let r = Rect::new(x, y, w, h);
            ctx.rounded(r, 4.0, with_alpha(accent, 0.15));
            ctx.stroke(
                r,
                4.0,
                Border {
                    width: 1.5,
                    colour: accent,
                },
            );
        }
        if let Some((x, y, w, h)) = self.scene.marquee {
            let r = Rect::new(x, y, w, h);
            ctx.fill(r, with_alpha(accent, 0.15));
            ctx.stroke(
                r,
                0.0,
                Border {
                    width: 1.0,
                    colour: with_alpha(accent, 0.6),
                },
            );
        }
        ctx.pop_clip();
    }
}

// --- the playhead -----------------------------------------------------------------------------

/// The playhead's line over a strip, as a layer of its own: it moves thirty times a second while
/// the transport runs, and the strip under it is not drawn again for that. Never hit.
#[derive(Default)]
pub struct Playhead {
    x: Option<f32>,
    /// Recording: the line in the record colour (C++ `PlayheadOverlay::setPlayheadX`).
    recording: bool,
    /// The mouse line's x (C++ `PlayheadOverlay::setMouseX`), drawn under the playhead.
    mouse: Option<f32>,
}

impl Playhead {
    pub fn set_mouse_x(&mut self, ctx: &mut WidgetCtx, x: Option<f32>) {
        let x = x.map(f32::round);
        if x != self.mouse {
            self.mouse = x;
            ctx.request_paint();
        }
    }

    pub fn set_x(&mut self, ctx: &mut WidgetCtx, x: Option<f32>, recording: bool) {
        let x = x.map(f32::round);
        if (x, recording) != (self.x, self.recording) {
            (self.x, self.recording) = (x, recording);
            ctx.request_paint();
        }
    }

    pub fn is_recording(&self) -> bool {
        self.recording
    }
}

impl Widget for Playhead {
    fn hit_test(&self, _: Point, _: Size) -> bool {
        false
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let h = ctx.size().h;
        // Under the playhead, where they meet the playhead is the one that matters; dashed as well
        // as dimmer, because a dimmer line alone would read as a disabled playhead.
        if let Some(x) = self.mouse {
            let ink = with_alpha(colour(ctx, t::TEXT), 0.35);
            let mut y = 0.0;
            while y < h {
                ctx.fill(Rect::new(x, y, 1.0, 3.0f32.min(h - y)), ink);
                y += 6.0;
            }
        }
        if let Some(x) = self.x {
            let ink = if self.recording {
                t::RECORD
            } else {
                t::PLAYHEAD
            };
            vline(ctx, x, 0.0, h, colour(ctx, ink));
        }
    }
}

/// Its children one over the other, each over the whole of it: a strip and its playhead.
#[derive(Default)]
pub struct Stack;

impl Widget for Stack {}

impl crate::name_field::NameOwner for Lanes {
    fn name_field(&mut self) -> &mut crate::name_field::NameField {
        &mut self.name
    }
}
