//! The knob panel: a device whose editor is a row of knobs, one per parameter (C++
//! `KnobPanelView`). It reads and edits the device only through its [`EditorContext`], so the same
//! panel serves every device that lists its knobs. The helpers every editor of ours is built from
//! (`open_editor`, `knob_for`, `apply_action`) are `zonus-device-ui`'s, re-exported here.

use zonus_device_sdk::{EditorContext, EditorFactory, EditorHandle, Parent};
pub(crate) use zonus_device_ui::editor::{apply_action, format_for, knob_for, open_editor};
use zonus_ui::taffy::prelude::{
    AlignContent, AlignItems, Dimension, Display, FlexDirection, FlexWrap, JustifyContent,
    LengthPercentage, Rect, length, percent,
};
use zonus_ui::taffy::{Size as TaffySize, Style};
use zonus_ui::{
    Combo, ComboAction, Container, Knob, Label, Size, Ui, ValueAction, WidgetId, WindowKey, tokens,
};
use zonus_ui_baseview::EditorApp;

/// One knob of the panel.
pub struct KnobSpec {
    /// The parameter's stable key.
    pub key: &'static str,
    /// The caption under the knob.
    pub caption: &'static str,
    /// The read-out of a value; the plain number when `None`.
    pub format: Option<fn(f64) -> String>,
    /// A typed read-out as a value.
    pub parse: Option<fn(&str) -> Option<f64>>,
    /// The arc grows out from the middle (unity, centre).
    pub bipolar: bool,
    /// A choice drawn as a list over its caption rather than as a knob (C++ `KnobPanelView::choice`):
    /// turning a pot to pick a word was reported as a mistake. The items are the parameter's own
    /// labels, in its order, or `format` of each index when that is given (a label too long for the
    /// cell); `parse` and `bipolar` do not apply.
    pub choice: bool,
    /// When it applies, from the device's values: greyed (not hidden) while it does not, as the C++
    /// `Spec::enabledWhen` (the metronome's Tempo-only and MIDI-only controls). Always when `None`.
    pub enabled_when: Option<fn(&EditorContext) -> bool>,
}

impl KnobSpec {
    /// A choice parameter's cell: a list of its labels (or of `format` of each index) over its
    /// caption.
    pub const fn choice(
        key: &'static str,
        caption: &'static str,
        format: Option<fn(f64) -> String>,
    ) -> Self {
        Self {
            key,
            caption,
            format,
            parse: None,
            bipolar: false,
            choice: true,
            enabled_when: None,
        }
    }

    /// The same cell, greyed while `when` says it does not apply.
    pub const fn when(mut self, when: fn(&EditorContext) -> bool) -> Self {
        self.enabled_when = Some(when);
        self
    }
}

/// The knobs, in order.
pub struct KnobPanel {
    pub knobs: &'static [KnobSpec],
}

const GAP: u32 = 8;
/// One cell: a knob with a little air around it (C++ `DeviceKnob::idealWidth() + 20`; the height is
/// the Rust knob's 94 + 8, taller than the C++ cell's 79, which two rows of it did not fit).
const CELL_W: u32 = 84;
const CELL_H: u32 = 102;
/// The knob's own width; the rest of its cell is margin, so a row wraps after five as in C++.
const KNOB_W: f32 = 64.0;
/// A choice's cell, lined up with a knob's: the list (C++ at most 24 high) across the knob's face,
/// the caption in the knob caption's place under it.
const LIST_TOP: f32 = 36.0;
const LIST_H: f32 = 24.0;
const CAPTION_H: f32 = 18.0;
const MAX_COLUMNS: usize = 5;
const MIN_WIDTH: u32 = 240;

impl KnobPanel {
    /// The panel's size for its knobs: up to five a row, never narrower than 240.
    pub fn panel_size(count: usize) -> (u32, u32) {
        let count = count.max(1);
        let cols = count.min(MAX_COLUMNS) as u32;
        let rows = count.div_ceil(MAX_COLUMNS) as u32;
        (
            (cols * CELL_W + GAP * 2).max(MIN_WIDTH),
            rows * CELL_H + GAP * 2,
        )
    }

    /// The panel's app for `context`, to run in a window or in a test.
    pub fn app(&self, context: EditorContext) -> PanelApp {
        PanelApp::new(context, self.knobs)
    }
}

impl EditorFactory for KnobPanel {
    fn size(&self) -> (u32, u32) {
        Self::panel_size(self.knobs.len())
    }

    fn open(
        &self,
        context: EditorContext,
        parent: Parent,
        size: (u32, u32),
    ) -> Result<Box<dyn EditorHandle>, String> {
        let knobs = self.knobs;
        open_editor(parent, size, move || PanelApp::new(context, knobs))
    }
}

/// A control that applies only sometimes: its widget, whether it is a list (else a knob), the
/// test, and whether it is enabled now.
struct Conditional {
    id: WidgetId,
    list: bool,
    when: fn(&EditorContext) -> bool,
    enabled: bool,
}

/// The panel's content and its link to the device.
pub struct PanelApp {
    context: EditorContext,
    specs: &'static [KnobSpec],
    /// Per knob: the widget, the parameter's index and the value last shown or sent.
    knobs: Vec<(WidgetId, usize, f64)>,
    /// Per choice, the same for its list.
    combos: Vec<(WidgetId, usize, f64)>,
    /// The controls that apply only sometimes.
    conditional: Vec<Conditional>,
    /// The host's theme in Zonus, the person's own choice elsewhere.
    theme: zonus_device_ui::theme::ThemeFollower,
}

impl PanelApp {
    fn new(context: EditorContext, specs: &'static [KnobSpec]) -> Self {
        Self {
            context,
            specs,
            knobs: Vec::new(),
            combos: Vec::new(),
            conditional: Vec::new(),
            theme: zonus_device_ui::theme::ThemeFollower::new(),
        }
    }

    /// The list choosing parameter `index`, when the panel draws it as one.
    pub fn combo_of(&self, index: usize) -> Option<WidgetId> {
        self.combos.iter().find(|c| c.1 == index).map(|c| c.0)
    }

    /// The parameters the panel's knobs and lists edit, by index.
    pub fn bound(&self) -> Vec<usize> {
        self.knobs.iter().chain(&self.combos).map(|k| k.1).collect()
    }

    /// Greys or enables each control that applies only sometimes, as the device's values say now;
    /// every one of them when `force` (the first time).
    fn follow_conditions(&mut self, ui: &mut Ui, force: bool) {
        for c in &mut self.conditional {
            let on = (c.when)(&self.context);
            if on == c.enabled && !force {
                continue;
            }
            c.enabled = on;
            if c.list {
                ui.with_widget::<Combo, _>(c.id, |w, ctx| w.set_enabled(ctx, on));
            } else {
                ui.with_widget::<Knob, _>(c.id, |w, ctx| w.set_enabled(ctx, on));
            }
        }
    }

    /// Whether the control `id` is enabled now.
    pub fn is_enabled(&self, id: WidgetId) -> bool {
        self.conditional
            .iter()
            .find(|c| c.id == id)
            .is_none_or(|c| c.enabled)
    }

    /// The knob editing parameter `index`, when the panel draws it as one.
    pub fn knob_of(&self, index: usize) -> Option<WidgetId> {
        self.knobs.iter().find(|k| k.1 == index).map(|k| k.0)
    }

    /// The controls (knobs first, then lists) whose parameter is not the value they last showed or
    /// sent, and what it is now.
    fn moved(&self) -> impl Iterator<Item = (usize, f64)> + '_ {
        self.knobs
            .iter()
            .chain(&self.combos)
            .enumerate()
            .filter_map(|(n, (_, index, shown))| {
                let now = self.context.value(*index);
                (now != *shown).then_some((n, now))
            })
    }

    /// A choice's cell: the list across where a knob's face would be and the caption under it, as
    /// a knob's, so a mixed row lines up; as wide as the cell, for the labels.
    fn add_choice(&mut self, ui: &mut Ui, root: WidgetId, spec: &KnobSpec, index: usize) {
        let column = Style {
            display: Display::Flex,
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::CENTER,
            size: TaffySize {
                width: length(CELL_W as f32 - 4.0),
                height: length(CELL_H as f32 - 8.0),
            },
            margin: Rect {
                left: length(2.0),
                right: length(2.0),
                top: length(4.0),
                bottom: length(4.0),
            },
            ..Style::DEFAULT
        };
        let Some(col) = ui.add_child_styled(root, Container::new(), column) else {
            return;
        };
        let p = self.context.params()[index];
        let value = self.context.value(index);
        let items: Vec<String> = match spec.format {
            Some(f) => (0..p.labels.len()).map(|i| f(i as f64)).collect(),
            None => p.labels.iter().map(|l| (*l).to_owned()).collect(),
        };
        let items: Vec<&str> = items.iter().map(String::as_str).collect();
        let list = Combo::new(&items, value.round().max(0.0) as usize)
            .with_tooltip(p.name)
            .with_label(p.name);
        let list_style = Style {
            size: TaffySize {
                width: percent(1.0),
                height: length(LIST_H),
            },
            margin: Rect {
                left: length(0.0),
                right: length(0.0),
                top: length(LIST_TOP),
                bottom: length(0.0),
            },
            ..Style::DEFAULT
        };
        if let Some(id) = ui.add_child_styled(col, list, list_style) {
            self.combos.push((id, index, value));
            if let Some(when) = spec.enabled_when {
                self.conditional.push(Conditional {
                    id,
                    list: true,
                    when,
                    enabled: true,
                });
            }
        }
        let below = CELL_H as f32 - 8.0 - LIST_TOP - LIST_H - CAPTION_H;
        let caption = Style {
            size: TaffySize {
                width: Dimension::auto(),
                height: length(CAPTION_H),
            },
            margin: Rect {
                left: length(0.0),
                right: length(0.0),
                top: length(below),
                bottom: length(0.0),
            },
            ..Style::DEFAULT
        };
        let label = Label::new(spec.caption).with_token(tokens::CONTROL_DETAIL);
        ui.add_child_styled(col, label, caption);
    }
}

impl EditorApp for PanelApp {
    fn build(&mut self, ui: &mut Ui, size: Size, scale: f32) -> WindowKey {
        self.theme.apply(ui, &self.context);
        let flow = Style {
            display: Display::Flex,
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::Wrap,
            justify_content: JustifyContent::CENTER,
            align_items: AlignItems::CENTER,
            align_content: AlignContent::CENTER,
            padding: Rect::<LengthPercentage> {
                left: length(GAP as f32),
                right: length(GAP as f32),
                top: length(GAP as f32),
                bottom: length(GAP as f32),
            },
            size: TaffySize {
                width: percent(1.0),
                height: percent(1.0),
            },
            ..Style::DEFAULT
        };
        let key = ui.add_window(Container::with_background(tokens::PANEL), size, scale);
        let root = ui.root(key).expect("the window just added");
        ui.set_style(root, flow);
        for spec in self.specs {
            let Some(index) = self.context.index_of(spec.key) else {
                continue;
            };
            let cell = Style {
                size: TaffySize {
                    width: length(KNOB_W),
                    height: Dimension::auto(),
                },
                margin: Rect {
                    left: length((CELL_W as f32 - KNOB_W) / 2.0),
                    right: length((CELL_W as f32 - KNOB_W) / 2.0),
                    top: length(4.0),
                    bottom: length(4.0),
                },
                ..Style::DEFAULT
            };
            if spec.choice {
                self.add_choice(ui, root, spec, index);
                continue;
            }
            let mut knob = knob_for(&self.context, index, spec.caption);
            if spec.bipolar {
                knob = knob.bipolar();
            }
            if let Some(format) = spec.format {
                knob = knob.with_format(format);
            }
            if let Some(parse) = spec.parse {
                knob = knob.with_parse(parse);
            }
            let value = self.context.value(index);
            if let Some(id) = ui.add_child_styled(root, knob, cell) {
                self.knobs.push((id, index, value));
                if let Some(when) = spec.enabled_when {
                    self.conditional.push(Conditional {
                        id,
                        list: false,
                        when,
                        enabled: true,
                    });
                }
            }
        }
        self.follow_conditions(ui, true);
        key
    }

    fn update(&mut self, ui: &mut Ui, _: WindowKey) {
        self.theme.apply(ui, &self.context);
        // What the user did: a gesture's start, its values, its end.
        for action in ui.take_actions() {
            if let Some(n) = self.combos.iter().position(|c| c.0 == action.source) {
                if let Some(ComboAction::Selected(i)) = action.get::<ComboAction>() {
                    let index = self.combos[n].1;
                    self.context.begin(index);
                    self.context.set(index, *i as f64);
                    self.context.end(index);
                    self.combos[n].2 = self.context.value(index);
                }
                continue;
            }
            let Some(n) = self
                .knobs
                .iter()
                .position(|(id, _, _)| *id == action.source)
            else {
                continue;
            };
            let index = self.knobs[n].1;
            if let Some(a) = action.get::<ValueAction>() {
                apply_action(&self.context, index, a);
                // What the device holds is what it rounded the knob's value to.
                self.knobs[n].2 = self.context.value(index);
            }
        }
        // What moved elsewhere (the host's automation, a loaded state).
        let moved: Vec<(usize, f64)> = self.moved().collect();
        let knobs = self.knobs.len();
        for (n, value) in moved {
            if n < knobs {
                let id = self.knobs[n].0;
                ui.with_widget::<Knob, _>(id, |k, ctx| k.set_value(ctx, value));
                self.knobs[n].2 = value;
            } else {
                let c = &mut self.combos[n - knobs];
                let i = value.round().max(0.0) as usize;
                ui.with_widget::<Combo, _>(c.0, |w, ctx| w.set_selected(ctx, i));
                c.2 = value;
            }
        }
        self.follow_conditions(ui, false);
    }

    fn poll(&mut self) -> bool {
        self.moved().next().is_some() || self.theme.due(&self.context)
    }
}
