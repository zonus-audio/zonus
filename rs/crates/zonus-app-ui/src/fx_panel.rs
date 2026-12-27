//! The FX chain panel in its dock panel (the C++ `FxChainPanel::resized` and its controls): the
//! title, the "FX" header with the chain's bypass, the tree bar with the shown tree's return level,
//! the graph, Edit and Remove, and the selected block's strip -- its name, its mix and its dry.
//! It shows `zonus-app-core`'s `FxScene` and reports what the user did as `FxAction`s; the app
//! answers through `fx_chain_panel::FxChainPanel`.

use zonus_app_core::fx_chain_panel::FxScene;
use zonus_app_core::fx_tree_bar::TREE_BAR_H;
use zonus_app_core::geometry::Rect as CoreRect;
use zonus_app_core::menu_rows::MenuRow;
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, ButtonAction, Colour, Combo, ComboAction, Container, Label, PaintCtx, Point,
    Rect, ScrollBar, Slider, Theme, ToggleAction, Ui, ValueAction, ValueRange, WidgetId,
    WidgetState,
};

use crate::arrangement::{fixed, grow, grow_row};
use crate::fx_theme::tokens as t;
use crate::fx_tree_bar_view::FxTreeBarView;
use crate::fx_view::FxGraphView;
use crate::menu_button::{MenuButton, MenuButtonAction};

/// What the user did in the FX panel.
#[derive(Clone, Debug, PartialEq)]
pub enum FxAction {
    /// A preset from the browser dropped on the graph, at (x, y), the modifiers held (the
    /// `preset.append` role is the app's to read).
    PresetDrop {
        x: i32,
        y: i32,
        entry: Box<zonus_app_core::preset_catalog::PresetEntry>,
        mods: zonus_app_core::keys::Mods,
    },
    /// The Preset button was pressed: its menu wanted (`FxPanel::show_preset_menu`).
    PresetMenu,
    /// An item of the Preset menu (`chain_presets::chain_pick`).
    PresetPick(u32),
    /// In the graph, in its pixels.
    Press {
        x: i32,
        y: i32,
        clicks: u8,
        popup: bool,
    },
    Drag {
        x: i32,
        y: i32,
    },
    /// The press ends, with the modifiers held (a copy is the `drag.copy` role's, read by the
    /// app).
    Release {
        x: i32,
        y: i32,
        mods: zonus_app_core::keys::Mods,
    },
    Hover {
        x: i32,
        y: i32,
    },
    Leave,
    /// Down, in pixels.
    Scroll(i32),
    ScrollTo(i32),
    /// The graph's size as laid out.
    GraphLaid {
        w: i32,
        h: i32,
    },
    /// In the tree bar, in its pixels.
    TreeBarPress {
        x: i32,
        y: i32,
        popup: bool,
    },
    /// The tree bar's row, and the width of each tree's label.
    TreeBarLaid {
        row: CoreRect,
        widths: Vec<i32>,
    },
    /// A tree menu's item.
    TreeMenu(u32),
    /// The shown tree's return level, as a gesture left it.
    TreeLevel(f32),
    ChainBypass(bool),
    Edit,
    Remove,
    /// Scan for Plug-ins, from a stand-in's strip.
    ScanPlugins,
    /// Choice `n` of the channel window picker (`FxChainPanel::choose_window`).
    Window(usize),
    /// The selected block's mix, as a gesture left it.
    Mix(f32),
    /// The selected block's mix while it is dragged: heard, not written.
    MixLive(f32),
    /// The shown tree's return level while it is dragged.
    TreeLevelLive(f32),
    DryMuted(bool),
}

pub(crate) fn token(theme: &Theme, name: &str) -> Colour {
    theme.colour(name, WidgetState::default())
}

pub(crate) fn colour(ctx: &PaintCtx, name: &str) -> Colour {
    ctx.colour(name, WidgetState::default())
}

pub(crate) fn rect(r: CoreRect) -> Rect {
    Rect::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32)
}

/// The panel's widgets.
pub struct FxPanel {
    title: WidgetId,
    bypass: WidgetId,
    tree_bar: WidgetId,
    preset: WidgetId,
    level: WidgetId,
    graph: WidgetId,
    scroll: WidgetId,
    edit: WidgetId,
    remove: WidgetId,
    caption: WidgetId,
    mix_label: WidgetId,
    mix: WidgetId,
    dry: WidgetId,
    scan: WidgetId,
    window: WidgetId,
}

fn column() -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        padding: Rect_::length(6.0),
        gap: zonus_ui::taffy::Size {
            width: length(0.0),
            height: length(4.0),
        },
        ..Style::DEFAULT
    }
}

type Rect_ = zonus_ui::taffy::Rect<LengthPercentage>;

/// A row `height` high, its children in a line with `gap` between them.
fn row(height: f32) -> Style {
    Style {
        align_items: AlignItems::CENTER,
        gap: zonus_ui::taffy::Size {
            width: length(4.0),
            height: length(0.0),
        },
        ..grow_row(Some(height))
    }
}

/// A button as high as the C++ panel's: its own width, `h` high.
fn high(h: f32) -> Style {
    Style {
        size: zonus_ui::taffy::Size {
            width: auto(),
            height: length(h),
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

/// A slider as slight as the C++ panel's: 12 px high, its thumb as small, `w` wide or growing.
fn slim(w: Option<f32>) -> Style {
    let h = length(12.0);
    match w {
        Some(w) => fixed(length(w), h),
        // Narrowing to nothing rather than to the slider's own width: the strip's buttons keep
        // their room in a narrow panel.
        None => Style {
            size: zonus_ui::taffy::Size {
                width: auto(),
                height: h,
            },
            min_size: zonus_ui::taffy::Size {
                width: length(0.0),
                height: auto(),
            },
            ..grow()
        },
    }
}

impl FxPanel {
    /// The panel inside `parent`, which becomes a column.
    pub fn build(ui: &mut Ui, parent: WidgetId) -> Option<Self> {
        ui.set_style(parent, column());
        let title = ui.add_child_styled(parent, Label::new("").with_token(t::TITLE), row(24.0))?;

        let header = ui.add_child_styled(parent, Container::new(), row(20.0))?;
        ui.add_child_styled(header, Label::new("FX").with_token(t::HEADING), grow())?;
        let preset = MenuButton::add_tipped(
            ui,
            header,
            "Preset",
            Some("Save / load this FX chain as a preset"),
            high(20.0),
        )?;
        let bypass = ui.add_child_styled(
            header,
            Button::new("Bypass")
                .compact()
                .latching(false)
                .on_token(t::BADGE_BYPASS)
                .with_tooltip("Bypass the whole FX chain"),
            high(20.0),
        )?;

        let bar_row = ui.add_child_styled(parent, Container::new(), row(TREE_BAR_H as f32))?;
        // As high as its row: a row centres its children, which gives a widget that does not
        // measure itself no height at all.
        let full_height = Style {
            size: zonus_ui::taffy::Size {
                width: auto(),
                height: percent(1.0),
            },
            ..grow()
        };
        let tree_bar = ui.add_child_styled(bar_row, FxTreeBarView::default(), full_height)?;
        ui.add_child(bar_row, Label::new("Return").with_token(t::SMALL))?;
        let level_range = ValueRange::new(0.0, 1.0, 1.0);
        let level = ui.add_child_styled(
            bar_row,
            Slider::horizontal("Return", level_range, 1.0).with_tooltip(
                "How much of this tree comes back onto the channel. Not a dry/wet: the tap takes \
                 the signal off the path, so there is no dry beside it",
            ),
            slim(Some(70.0)),
        )?;

        let graph = ui.add_child_styled(parent, FxGraphView::default(), grow())?;
        let scroll = ui.add_child(graph, ScrollBar::new(zonus_ui::Axis::Vertical))?;
        ui.with_widget::<FxGraphView, _>(graph, |g, _| g.bar = Some(scroll));

        let actions = ui.add_child_styled(parent, Container::new(), row(24.0))?;
        let edit = ui.add_child_styled(actions, Button::new("Edit").compact(), high(24.0))?;
        let remove = ui.add_child_styled(
            actions,
            Button::new("Remove").compact().face_token(t::DANGER),
            high(24.0),
        )?;

        // The selected block's name on a line of its own: a narrow panel has no room beside its
        // controls, and the toolkit's label wraps rather than eliding (C++ elided it in place).
        let caption =
            ui.add_child_styled(parent, Label::new("").with_token(t::CAPTION), row(18.0))?;
        let strip = ui.add_child_styled(parent, Container::new(), row(22.0))?;
        // Which of a wide track's channels the device works on, left of the mix as C++ lays it.
        let window = ui.add_child_styled(
            strip,
            Combo::new(&[""], 0).with_label("Channels").with_tooltip(
                "Which of the track's channels this device processes: all of them, or two. Every \
                 other channel passes it untouched.",
            ),
            fixed(length(72.0), length(20.0)),
        )?;
        crate::presets_tab_view::set_hidden(ui, window, true);
        let mix_label = ui.add_child(strip, Label::new("Mix").with_token(t::SMALL))?;
        let mix = ui.add_child_styled(
            strip,
            Slider::horizontal("Mix", ValueRange::new(0.0, 1.0, 1.0), 1.0)
                .with_tooltip("Dry / wet mix of this block"),
            slim(None),
        )?;
        let dry = ui.add_child_styled(
            strip,
            // Lit in the send blue, as the block's D badge: the same flag, two faces.
            Button::new("Dry")
                .compact()
                .latching(false)
                .on_token(t::BADGE_DRY)
                .with_tooltip(
                    "Mute the DRY signal: MIX becomes a wet level, and the device's own Dry / Mix \
                     knob goes fully wet (it comes back when you turn this off). For parallel \
                     branches, where every branch would otherwise pass its own dry through and \
                     you would hear the input several times over.",
                ),
            high(20.0),
        )?;
        // In their place for a plug-in not installed: the scan that brings it back.
        let scan = ui.add_child_styled(
            strip,
            Button::new("Scan for Plug-ins").compact().with_tooltip(
                "Look for plug-ins installed since the last scan. A device that is found \
                     comes back with the settings it had.",
            ),
            high(20.0),
        )?;
        crate::presets_tab_view::set_hidden(ui, scan, true);
        Some(Self {
            title,
            bypass,
            tree_bar,
            preset,
            level,
            graph,
            scroll,
            edit,
            remove,
            caption,
            mix_label,
            mix,
            dry,
            scan,
            window,
        })
    }

    /// The graph's widget, where its pixels are.
    pub fn graph(&self) -> WidgetId {
        self.graph
    }

    /// The block a dragged preset is over, outlined in the graph.
    pub fn preset_over(&self, ui: &mut Ui) -> Option<Rect> {
        ui.with_widget::<FxGraphView, _>(self.graph, |v, _| v.preset_over())
            .flatten()
    }

    /// The tree bar's widget.
    pub fn tree_bar(&self) -> WidgetId {
        self.tree_bar
    }

    /// The panel shown again with a new model behind it (a track's panel reopened): its views
    /// report their sizes again, since theirs have not changed and they would not otherwise.
    pub fn report_sizes_again(&self, ui: &mut Ui) {
        ui.with_widget::<FxGraphView, _>(self.graph, |w, ctx| w.report_again(ctx));
        ui.with_widget::<FxTreeBarView, _>(self.tree_bar, |w, ctx| w.report_again(ctx));
    }

    /// Shows `scene`.
    pub fn show(&self, ui: &mut Ui, scene: &FxScene) {
        let frozen = scene.frozen;
        ui.with_widget::<Label, _>(self.title, |w, ctx| w.set_text(ctx, scene.title.as_str()));
        ui.with_widget::<Button, _>(self.bypass, |w, ctx| {
            w.set_on(ctx, scene.chain_bypassed);
            w.set_enabled(ctx, scene.has_track && !frozen);
        });
        // No track: no chain to bypass or save (C++ hides them); frozen: no preset to load.
        crate::presets_tab_view::set_hidden(ui, self.bypass, !scene.has_track);
        crate::presets_tab_view::set_hidden(ui, self.preset, !scene.has_track);
        if let Some(b) = MenuButton::button(ui, self.preset) {
            ui.with_widget::<Button, _>(b, |w, ctx| w.set_enabled(ctx, !frozen));
        }
        ui.with_widget::<FxTreeBarView, _>(self.tree_bar, |w, ctx| w.set_scene(ctx, scene));
        let level = f64::from(scene.tree_level);
        ui.with_widget::<Slider, _>(self.level, |w, ctx| {
            w.set_value(ctx, level);
            w.set_enabled(ctx, !frozen);
        });
        ui.with_widget::<FxGraphView, _>(self.graph, |w, ctx| w.set_scene(ctx, scene));
        if let Some(s) = scene.graph.scroll {
            let (c, v, o) = (s.content as f32, s.visible as f32, s.offset as f32);
            ui.with_widget::<ScrollBar, _>(self.scroll, |b, ctx| b.set_metrics(ctx, c, v, o));
        }
        for b in [self.edit, self.remove] {
            ui.with_widget::<Button, _>(b, |w, ctx| w.set_enabled(ctx, scene.can_edit));
            crate::presets_tab_view::set_hidden(ui, b, !scene.has_blocks);
        }
        let strip = &scene.strip;
        let caption_token = if strip.missing {
            t::CAPTION_MISSING
        } else {
            t::CAPTION
        };
        ui.with_widget::<Label, _>(self.caption, |w, ctx| {
            w.set_text(ctx, strip.caption.as_str());
            w.set_token(ctx, caption_token);
        });
        let running = strip.mix.is_some() && !frozen;
        let mix = f64::from(strip.mix.unwrap_or(1.0));
        ui.with_widget::<Slider, _>(self.mix, |w, ctx| {
            w.set_value(ctx, mix);
            // Frozen, or nothing running selected: every control that would change it is dead.
            w.set_enabled(ctx, running);
        });
        ui.with_widget::<Button, _>(self.dry, |w, ctx| {
            w.set_on(ctx, strip.dry_muted);
            w.set_enabled(ctx, running);
        });
        // A stand-in has no mix and no dry; a plug-in among them offers the scan instead.
        for id in [self.mix_label, self.mix, self.dry] {
            crate::presets_tab_view::set_hidden(ui, id, strip.missing);
        }
        crate::presets_tab_view::set_hidden(ui, self.scan, !strip.scan);
        crate::presets_tab_view::set_hidden(ui, self.window, strip.window.is_none() || frozen);
        if let Some(w) = &strip.window {
            // A setting the engine runs otherwise is shown as its own row, chosen.
            let mut items: Vec<&str> = w.labels.iter().map(String::as_str).collect();
            let chosen = w.chosen.unwrap_or_else(|| {
                items.push(w.text.as_str());
                items.len() - 1
            });
            ui.with_widget::<Combo, _>(self.window, |c, ctx| {
                c.set_items(ctx, &items, chosen);
                c.set_enabled(ctx, !frozen);
            });
        }
    }

    /// The strip's Scan for Plug-ins button.
    pub fn scan_button(&self) -> WidgetId {
        self.scan
    }

    /// Opens tree `index`'s menu at the tree bar's point (x, y).
    pub fn show_tree_menu(&self, ui: &mut Ui, rows: &[MenuRow], x: i32, y: i32) {
        let at = Point::new(x as f32, y as f32);
        ui.with_widget::<FxTreeBarView, _>(self.tree_bar, |w, ctx| w.show_menu(ctx, rows, at));
    }

    /// The Preset button's menu, `rows` (`chain_presets::chain_menu`).
    pub fn show_preset_menu(&self, ui: &mut Ui, rows: &[MenuRow]) {
        MenuButton::open(ui, self.preset, rows);
    }

    /// An action of the panel's, if `action` is one.
    pub fn on_action(&self, action: &Action) -> Option<FxAction> {
        // Only this panel's own: every FX panel (the docked one, each track's) reports the same
        // actions.
        if let Some(a) = action.get::<FxAction>() {
            let own = action.source == self.graph || action.source == self.tree_bar;
            return own.then(|| a.clone());
        }
        let s = action.source;
        if s == self.preset
            && let Some(a) = action.get::<MenuButtonAction>()
        {
            return Some(match a {
                MenuButtonAction::Open => FxAction::PresetMenu,
                MenuButtonAction::Chosen(id) => FxAction::PresetPick(*id),
            });
        }
        if let Some(ComboAction::Selected(i)) = action.get::<ComboAction>() {
            return (s == self.window).then_some(FxAction::Window(*i));
        }
        if let Some(ToggleAction::Changed(on)) = action.get::<ToggleAction>() {
            return match s {
                s if s == self.bypass => Some(FxAction::ChainBypass(*on)),
                s if s == self.dry => Some(FxAction::DryMuted(*on)),
                _ => None,
            };
        }
        if let Some(ValueAction::Changed(v)) = action.get::<ValueAction>() {
            return match s {
                s if s == self.mix => Some(FxAction::MixLive(*v as f32)),
                s if s == self.level => Some(FxAction::TreeLevelLive(*v as f32)),
                _ => None,
            };
        }
        if let Some(ValueAction::Committed(v)) = action.get::<ValueAction>() {
            return match s {
                s if s == self.mix => Some(FxAction::Mix(*v as f32)),
                s if s == self.level => Some(FxAction::TreeLevel(*v as f32)),
                _ => None,
            };
        }
        if action.get::<ButtonAction>().is_some() {
            return match s {
                s if s == self.edit => Some(FxAction::Edit),
                s if s == self.remove => Some(FxAction::Remove),
                s if s == self.scan => Some(FxAction::ScanPlugins),
                _ => None,
            };
        }
        None
    }
}
