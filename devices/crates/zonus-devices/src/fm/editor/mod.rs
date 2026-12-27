//! FM Six's editor: the sound's name and the preset tools across the top, a preset browser that can be
//! folded away on the left, and on the right the algorithm, the envelopes, the output, all six
//! operators side by side, the chosen operator's knobs, the modulation, the filter, the effects and
//! the performance settings on tabs, and four macro knobs.
//!
//! What it shows is drawn from the functions the audio path calls (the diagram from the algorithm
//! table, the envelope from the real generator, the scaling and velocity curves from their own
//! functions), so no picture can drift from the sound. A click on an operator's box chooses the
//! operator the knobs edit; a point of the envelope can be dragged; the macros move many parameters at
//! once from where they were.
//!
//! It reads and edits the device only through its `EditorContext`.

use std::collections::HashMap;

use zonus_device_sdk::presets::PresetInfo;
use zonus_device_sdk::{
    EditorContext, EditorFactory, EditorHandle, OUTPUT_FRAMES, OutputWatch, Parent,
};
use zonus_ui::taffy::prelude::{
    AlignItems, Dimension, Display, FlexDirection, JustifyContent, LengthPercentage,
    Rect as TaffyRect, length, percent,
};
use zonus_ui::taffy::{Size as TaffySize, Style};
use zonus_ui::{
    Button, ButtonAction, Combo, ComboAction, Container, FieldAction, FieldOptions, Knob, Label,
    List, ListAction, NumberAction, NumberEntry, Size, Tabs, TabsAction, TextField, ToggleAction,
    Ui, ValueAction, ValueRange, WidgetId, WindowKey, tokens,
};
use zonus_ui_baseview::EditorApp;

use super::browser::{Browser, Category, Source};
use super::cards::{CardInfo, CardToggle, OperatorCards};
use super::chain::{ChainAction, ChainRow, ChainView};
use super::core::NUM_OPERATORS;
use super::device::build_config;
use super::envelope::{
    EnvelopeParams, envelope_span_seconds, level_scaling_offset, rate_scaling_factor,
    trace_envelope,
};
use super::envelope_edit::{self, Frame};
use super::lane::{LaneAction, LaneCell, LaneView};
use super::modulation::{self as modn, Matrix};
use super::modzone::{ModChip, ModDropped, ModZone, Ring, dial_centre, source_colour};
use super::pads::{AlgoGrid, MorphPad, PadDrag};
use super::params::{self as p, PARAMS};
use super::scope::{self, ScopeView};
use super::spectrum::{self, SpectrumView};
use super::title::{PresetTitle, SectionHeading};
use super::voice::Voice;
use super::waves::{self, WaveChosen, WavePicker};
use super::widgets::{
    AlgorithmView, CurveView, EnvelopeDrag, EnvelopeView, OperatorChosen, SegmentChosen, Segments,
};
use super::{randomise, sysex};
use crate::knob_panel::{apply_action, knob_for, open_editor};

mod actions;
mod browser;
mod build;
mod build_pages;
mod view;

use view::{destination_of, eg_stage, grid_param, level_text};

pub const WIDTH: u32 = 1180;
pub const HEIGHT: u32 = 850;
const MARGIN: f32 = 10.0;
const BROWSER_W: f32 = 260.0;
const HEADER_H: f32 = 34.0;
/// The title of a sound that is no preset.
const UNSAVED: &str = "Unsaved sound";
/// Where the key comes up in the envelope's picture: two thirds, so the release has a third to itself.
const RELEASE_AT: f64 = 0.66;
const TRACE_POINTS: usize = 320;

/// The editor, a `static` the device definition points at.
pub struct FmSixEditor;

pub static EDITOR: FmSixEditor = FmSixEditor;

impl EditorFactory for FmSixEditor {
    fn size(&self) -> (u32, u32) {
        (WIDTH, HEIGHT)
    }

    fn open(
        &self,
        context: EditorContext,
        parent: Parent,
        size: (u32, u32),
    ) -> Result<Box<dyn EditorHandle>, String> {
        open_editor(parent, size, move || FmSixApp::new(context))
    }
}

/// Which parameter of the chosen operator: one in the operator's block of the legacy list, or one of
/// the Rust-only per-operator groups (`first + operator`).
#[derive(Clone, Copy, Debug)]
enum OpParam {
    Legacy(usize),
    Group(usize),
}

impl OpParam {
    fn index(self, op: usize) -> usize {
        match self {
            OpParam::Legacy(what) => p::op(op, what),
            OpParam::Group(first) => first + op,
        }
    }
}

/// What a widget of the window is for.
#[derive(Clone, Copy, Debug)]
enum Role {
    Knob,
    Choice,
    Combo,
    Number,
    Force,
    Tabs,
    Search,
    Name,
    Categories,
    Presets,
    Button(Tool),
    Grid,
    Morph,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tool {
    Previous,
    Next,
    Favourite,
    Init,
    Save,
    Delete,
    Load,
    Randomise,
    Compare,
    Copy,
    Paste,
    /// Fold the browser away or bring it back.
    Browser,
    /// Keep the effects, or the arpeggiator, when another preset is chosen.
    LockFx,
    LockArp,
    /// Take the morph's set as it is now into corner B, C or D.
    StoreCorner(usize),
}

/// A knob or a segment row and where it points.
struct Slot {
    id: WidgetId,
    target: Target,
    shown: f64,
    /// The tab it is on; None outside the tabs.
    tab: Option<usize>,
}

#[derive(Clone, Copy)]
enum Target {
    Fixed(usize),
    Operator(OpParam),
}

impl Target {
    fn index(self, op: usize) -> usize {
        match self {
            Target::Fixed(i) => i,
            Target::Operator(o) => o.index(op),
        }
    }
}

const TABS: [&str; 8] = [
    "Operator",
    "Modulation",
    "Filter",
    "Effects",
    "Play",
    "Matrix",
    "Arp",
    "Morph",
];

/// A tab's parameters, in the order they sit.
const OPERATOR_KNOBS: [(OpParam, &str); 19] = [
    (OpParam::Legacy(p::LEVEL), "LEVEL"),
    (OpParam::Legacy(p::COARSE), "COARSE"),
    (OpParam::Legacy(p::FINE), "FINE"),
    (OpParam::Legacy(p::DETUNE), "DETUNE"),
    (OpParam::Legacy(p::EG), "R1 ATK"),
    (OpParam::Legacy(p::EG + 1), "L1"),
    (OpParam::Legacy(p::EG + 2), "R2"),
    (OpParam::Legacy(p::EG + 3), "L2"),
    (OpParam::Legacy(p::EG + 4), "R3"),
    (OpParam::Legacy(p::EG + 5), "L3"),
    (OpParam::Legacy(p::EG + 6), "R4 REL"),
    (OpParam::Legacy(p::EG + 7), "L4"),
    (OpParam::Legacy(p::RATE_SCALING), "RATE SC"),
    (OpParam::Legacy(p::VELOCITY_SENS), "VEL"),
    (OpParam::Legacy(p::BREAK_POINT), "BREAK"),
    (OpParam::Legacy(p::LEFT_DEPTH), "L DEPTH"),
    (OpParam::Legacy(p::RIGHT_DEPTH), "R DEPTH"),
    (OpParam::Group(p::OP1_AMS), "LFO AMP"),
    (OpParam::Group(p::OP1_FIXHZ), "FIXED Hz"),
];

fn column(gap: f32) -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        gap: TaffySize {
            width: length(0.0),
            height: length(gap),
        },
        ..Style::DEFAULT
    }
}

fn row(gap: f32) -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Row,
        align_items: AlignItems::CENTER,
        gap: TaffySize {
            width: length(gap),
            height: length(0.0),
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

fn sized(width: f32, height: f32) -> Style {
    Style {
        size: TaffySize {
            width: length(width),
            height: length(height),
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

fn grow() -> Style {
    Style {
        flex_grow: 1.0,
        flex_basis: Dimension::length(0.0),
        ..Style::DEFAULT
    }
}

/// A style that also takes its share of the space left along its parent's axis.
trait Grown {
    fn grown(self) -> Self;
}

impl Grown for Style {
    fn grown(self) -> Self {
        Style {
            flex_grow: 1.0,
            flex_basis: Dimension::length(0.0),
            ..self
        }
    }
}

pub struct FmSixApp {
    context: EditorContext,
    /// The host's theme in Zonus, the person's own choice elsewhere.
    theme: zonus_device_ui::theme::ThemeFollower,
    /// The bank import's file dialog while it is open, and its answer once `poll` took it.
    bank_dialog: Option<zonus_ui_baseview::PendingFile>,
    bank_answer: Option<Option<std::path::PathBuf>>,
    roles: HashMap<WidgetId, Role>,
    slots: Vec<Slot>,
    selected_op: usize,
    tab: usize,
    tab_boxes: Vec<WidgetId>,
    /// The tab whose page is being built.
    building_tab: Option<usize>,
    // The pictures.
    diagram: Option<WidgetId>,
    envelope: Option<WidgetId>,
    key_curve: Option<WidgetId>,
    velocity_curve: Option<WidgetId>,
    cards: Option<WidgetId>,
    title: Option<WidgetId>,
    /// The browser's column, and whether it is out.
    browser_box: Option<WidgetId>,
    browser_open: bool,
    /// The knobs that apply only to a ratio (coarse, fine, detune) and only to a fixed frequency:
    /// the chosen operator's mode shows one set and hides the other.
    ratio_only: Vec<WidgetId>,
    fixed_only: Vec<WidgetId>,
    /// What the frequency knobs were last shown for: the operator, and whether it was fixed.
    frequency_shown: Option<(usize, bool)>,
    /// The live output: its widget, the frames read into it, and how many the device had put out
    /// when they were read. The watch keeps the audio thread copying while the editor is open.
    scope: Option<WidgetId>,
    spectrum: Option<WidgetId>,
    scope_buf: Vec<f32>,
    scope_seen: u64,
    _watch: OutputWatch,
    /// What the pictures were last drawn from.
    drawn: Vec<f64>,
    // The browser.
    browser: Browser,
    category: Category,
    search: String,
    shown: Vec<usize>,
    current: Option<usize>,
    categories_list: Option<WidgetId>,
    presets_heading: Option<WidgetId>,
    presets_list: Option<WidgetId>,
    name_field: Option<WidgetId>,
    status: Option<WidgetId>,
    status_text: String,
    // Macros, the matrix by dragging, A/B, solo, copy.
    macro_knobs: Vec<WidgetId>,
    /// The pages the sources can be dropped on, and the rings it draws.
    zone: Option<WidgetId>,
    /// What modulates the control last taken hold of: its parameter, and the line that says so.
    touched: Option<usize>,
    info: Option<WidgetId>,
    /// The parameter a number field's drag is changing, between its first change and its commit.
    number_gesture: Option<usize>,
    /// The effects page: the chain, each module's controls, and the module shown.
    chain: Option<WidgetId>,
    fx_pages: Vec<WidgetId>,
    fx_selected: usize,
    /// The arpeggiator's lane.
    lane: Option<WidgetId>,
    /// Whether choosing a preset leaves the effects, and the arpeggiator, as they are.
    lock_fx: bool,
    lock_arp: bool,
    /// The custom algorithm's grid, the morph's pad.
    algo_grid: Option<WidgetId>,
    morph_pad: Option<WidgetId>,
    /// The operator's wave, drawn.
    wave_picker: Option<WidgetId>,
    force: f64,
    compare: [Option<Vec<f64>>; 2],
    compare_on: usize,
    solo: Option<(usize, Vec<f64>)>,
    clipboard: Option<Vec<(OpParam, f64)>>,
    /// A drag of an envelope point: the operator, the stage, and the picture's frame and the
    /// envelope when it began. The frame stays for the whole drag, so the picture does not rescale
    /// under the pointer, and every move is worked out from where the drag began.
    drag_base: Option<(usize, usize, Frame, EnvelopeParams)>,
    /// The span the envelope's picture is drawn to, for which operator: kept while the envelope
    /// still fits it well, so an edit does not rescale the picture and seem to move the other points.
    shown_span: Option<(usize, f64)>,
    seed: u32,
    /// The title while no preset is the current one.
    unnamed: String,
}

impl FmSixApp {
    pub fn new(context: EditorContext) -> Self {
        let browser = Browser::new(
            context.device_id(),
            context.factory_presets(),
            context.user_presets(),
        );
        let shown = browser.filter(&Category::All, "");
        let watch = context.watch_output();
        Self {
            theme: zonus_device_ui::theme::ThemeFollower::new(),
            bank_dialog: None,
            bank_answer: None,
            context,
            roles: HashMap::new(),
            slots: Vec::new(),
            selected_op: 0,
            tab: 0,
            tab_boxes: Vec::new(),
            building_tab: None,
            diagram: None,
            envelope: None,
            key_curve: None,
            velocity_curve: None,
            cards: None,
            title: None,
            browser_box: None,
            browser_open: true,
            ratio_only: Vec::new(),
            fixed_only: Vec::new(),
            frequency_shown: None,
            scope: None,
            spectrum: None,
            scope_buf: vec![0.0; OUTPUT_FRAMES],
            scope_seen: 0,
            _watch: watch,
            drawn: Vec::new(),
            browser,
            category: Category::All,
            search: String::new(),
            shown,
            current: None,
            categories_list: None,
            presets_heading: None,
            presets_list: None,
            name_field: None,
            status: None,
            status_text: String::new(),
            macro_knobs: Vec::new(),
            zone: None,
            touched: None,
            info: None,
            number_gesture: None,
            chain: None,
            fx_pages: Vec::new(),
            fx_selected: 0,
            lane: None,
            lock_fx: false,
            lock_arp: false,
            algo_grid: None,
            morph_pad: None,
            wave_picker: None,
            force: 0.3,
            compare: [None, None],
            compare_on: 0,
            solo: None,
            clipboard: None,
            drag_base: None,
            shown_span: None,
            seed: 0x2545_F491,
            unnamed: UNSAVED.into(),
        }
    }

    fn values(&self) -> Vec<f64> {
        (0..p::COUNT).map(|i| self.context.value(i)).collect()
    }

    /// Sets parameters as one gesture each, so the host records and can undo them.
    fn write(&self, changes: &[(usize, f64)]) {
        for (i, v) in changes {
            if (self.context.value(*i) - PARAMS[*i].sanitise(*v)).abs() > f64::EPSILON {
                self.context.begin(*i);
                self.context.set(*i, *v);
                self.context.end(*i);
            }
        }
    }

    fn say(&mut self, ui: &mut Ui, text: impl Into<String>) {
        self.status_text = text.into();
        if let Some(id) = self.status {
            let t = self.status_text.clone();
            ui.with_widget::<Label, _>(id, |l, ctx| l.set_text(ctx, t));
        }
    }
}

impl EditorApp for FmSixApp {
    fn build(&mut self, ui: &mut Ui, size: Size, scale: f32) -> WindowKey {
        // The host's theme in Zonus, the person's own choice elsewhere: every picture of FM Six's
        // takes its colours from it (`widgets::Palette`).
        self.theme.apply(ui, &self.context);
        let key = ui.add_window(Container::with_background(tokens::PANEL), size, scale);
        let root = ui.root(key).expect("the window just added");
        ui.set_style(
            root,
            Style {
                size: TaffySize {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                padding: TaffyRect::<LengthPercentage> {
                    left: length(MARGIN),
                    right: length(MARGIN),
                    top: length(MARGIN),
                    bottom: length(MARGIN),
                },
                ..column(MARGIN)
            },
        );
        self.build_header(ui, root);
        let Some(body) = ui.add_child_styled(
            root,
            Container::new(),
            Style {
                flex_grow: 1.0,
                flex_basis: Dimension::length(0.0),
                align_items: AlignItems::STRETCH,
                size: TaffySize {
                    width: percent(1.0),
                    height: Dimension::auto(),
                },
                ..row(MARGIN)
            },
        ) else {
            return key;
        };
        self.build_browser(ui, body);
        let Some(main) = ui.add_child_styled(
            body,
            Container::new(),
            Style {
                flex_grow: 1.0,
                size: TaffySize {
                    width: Dimension::auto(),
                    height: Dimension::auto(),
                },
                ..column(MARGIN)
            },
        ) else {
            return key;
        };
        self.build_pictures(ui, main);
        self.build_cards(ui, main);
        self.build_tabs(ui, main);
        self.build_perform(ui, main);
        self.rebuild_categories(ui);
        self.refresh(ui);
        key
    }

    fn update(&mut self, ui: &mut Ui, _: WindowKey) {
        self.theme.apply(ui, &self.context);
        let answer = self.bank_answer.take().or_else(|| self.poll_bank_dialog());
        if let Some(Some(path)) = answer {
            self.import_bank_file(ui, &path);
        }
        for action in ui.take_actions() {
            let source = action.source;
            let role = self.roles.get(&source).copied();
            if let Some(a) = action.get::<OperatorChosen>() {
                self.selected_op = a.0.min(NUM_OPERATORS - 1);
                self.retarget(ui);
            } else if let Some(d) = action.get::<ModDropped>() {
                self.mod_dropped(ui, *d);
            } else if let Some(ComboAction::Selected(i)) = action.get::<ComboAction>() {
                if let Some(slot) = self.slots.iter_mut().find(|s| s.id == source) {
                    let index = slot.target.index(self.selected_op);
                    self.context.begin(index);
                    self.context.set(index, *i as f64);
                    self.context.end(index);
                    slot.shown = self.context.value(index);
                }
            } else if let Some(n) = action.get::<NumberAction>() {
                self.number_action(source, n);
            } else if let Some(WaveChosen(w)) = action.get::<WaveChosen>() {
                self.write(&waves::changes_for(self.selected_op, *w));
                ui.with_widget::<WavePicker, _>(source, |p, ctx| p.set(ctx, *w));
            } else if let Some(d) = action.get::<PadDrag>() {
                self.pad_drag(role, *d);
            } else if let Some(l) = action.get::<LaneAction>() {
                self.lane_action(*l);
            } else if let Some(c) = action.get::<ChainAction>() {
                self.chain_action(ui, *c);
            } else if let Some(t) = action.get::<CardToggle>() {
                self.card_toggle(*t);
            } else if let Some(d) = action.get::<EnvelopeDrag>() {
                self.envelope_drag(*d);
            } else if let Some(SegmentChosen(i)) = action.get::<SegmentChosen>() {
                if let Some(slot) = self.slots.iter_mut().find(|s| s.id == source) {
                    let index = slot.target.index(self.selected_op);
                    self.context.begin(index);
                    self.context.set(index, *i as f64);
                    self.context.end(index);
                    slot.shown = self.context.value(index);
                    // The row lights what the device now holds: it does not light itself, and
                    // `shown` is current, so the catch-up below would not either.
                    let lit = slot.shown.round().max(0.0) as usize;
                    ui.with_widget::<Segments, _>(source, |s, ctx| s.set(ctx, lit));
                }
            } else if let Some(a) = action.get::<ValueAction>() {
                self.value_action(role, source, a);
            } else if let Some(TabsAction::Selected(t)) = action.get::<TabsAction>() {
                self.show_tab(ui, *t);
            } else if let Some(ButtonAction::Pressed { .. }) = action.get::<ButtonAction>() {
                if let Some(Role::Button(tool)) = role {
                    self.tool(ui, tool);
                }
            } else if let Some(ToggleAction::Changed(on)) = action.get::<ToggleAction>() {
                match role {
                    Some(Role::Button(Tool::Browser)) if *on != self.browser_open => {
                        self.toggle_browser(ui)
                    }
                    Some(Role::Button(Tool::LockFx)) => self.lock_fx = *on,
                    Some(Role::Button(Tool::LockArp)) => self.lock_arp = *on,
                    _ => {}
                }
            } else if let Some(a) = action.get::<ListAction>() {
                self.list_action(ui, role, a);
            } else if let Some(FieldAction::Edited(text) | FieldAction::Committed { text, .. }) =
                action.get::<FieldAction>()
                && let Some(Role::Search) = role
            {
                self.search = text.clone();
                self.refilter(ui);
            }
        }
        // What moved elsewhere (the host's automation, a state or a preset the host loaded).
        let op = self.selected_op;
        for slot in &mut self.slots {
            let now = self.context.value(slot.target.index(op));
            if now != slot.shown {
                let id = slot.id;
                let at = now.round().max(0.0) as usize;
                if ui.widget::<Knob>(id).is_some() {
                    ui.with_widget::<Knob, _>(id, |k, ctx| k.set_value(ctx, now));
                } else if ui.widget::<NumberEntry>(id).is_some() {
                    ui.with_widget::<NumberEntry, _>(id, |e, ctx| e.set_value(ctx, now));
                } else if ui.widget::<Combo>(id).is_some() {
                    ui.with_widget::<Combo, _>(id, |c, ctx| c.set_selected(ctx, at));
                } else {
                    ui.with_widget::<Segments, _>(id, |s, ctx| s.set(ctx, at));
                }
                slot.shown = now;
            }
        }
        if self.signature() != self.drawn {
            self.refresh(ui);
        }
        self.refresh_title(ui);
        self.refresh_rings(ui);
        self.refresh_scope(ui);
    }

    fn poll(&mut self) -> bool {
        // A dialog's answer wakes the window; `update` imports it.
        if let Some(answer) = self.poll_bank_dialog() {
            self.bank_answer = Some(answer);
            return true;
        }
        let op = self.selected_op;
        self.slots
            .iter()
            .any(|s| self.context.value(s.target.index(op)) != s.shown)
            || self.signature() != self.drawn
            // The device played since the scope was drawn.
            || self.context.output(&mut []) != self.scope_seen
            || self.theme.due(&self.context)
    }
}

/// The widgets a test drives, by what they are.
pub struct Probe {
    pub diagram: WidgetId,
    pub chain: WidgetId,
    pub lane: WidgetId,
    pub zone: WidgetId,
    pub cards: WidgetId,
    pub title: WidgetId,
    pub envelope: WidgetId,
    pub scope: WidgetId,
    pub name_field: WidgetId,
    pub presets_list: WidgetId,
    pub operator_knobs: Vec<WidgetId>,
    pub macro_knobs: Vec<WidgetId>,
    pub selected_operator: usize,
    pub tab: usize,
    /// The effects module whose controls are shown.
    pub fx_selected: usize,
    /// Every parameter a control of the window edits (each operator's, for every operator), by
    /// index, sorted: the knobs and choices, and the operators' mutes on their cards.
    pub params_on_screen: Vec<usize>,
    /// The knobs and choices of a tab, by its index.
    pub tab_controls: Vec<Vec<WidgetId>>,
}

impl FmSixApp {
    /// Where the widgets are, for a test that drives the window with pointer events.
    #[doc(hidden)]
    /// The status line's text: what the editor said last (an import's count, a save).
    pub fn status(&self) -> &str {
        &self.status_text
    }

    pub fn probe(&self) -> Option<Probe> {
        Some(Probe {
            diagram: self.diagram?,
            chain: self.chain?,
            lane: self.lane?,
            zone: self.zone?,
            cards: self.cards?,
            title: self.title?,
            envelope: self.envelope?,
            scope: self.scope?,
            name_field: self.name_field?,
            presets_list: self.presets_list?,
            operator_knobs: self
                .slots
                .iter()
                .filter(|s| {
                    matches!(s.target, Target::Operator(_))
                        && self
                            .roles
                            .get(&s.id)
                            .is_some_and(|r| matches!(r, Role::Knob))
                })
                .map(|s| s.id)
                .collect(),
            macro_knobs: self.macro_knobs.clone(),
            selected_operator: self.selected_op,
            tab: self.tab,
            fx_selected: self.fx_selected,
            params_on_screen: {
                let mut on: Vec<usize> = self
                    .slots
                    .iter()
                    .flat_map(|s| match s.target {
                        Target::Fixed(i) => vec![i],
                        Target::Operator(o) => (0..NUM_OPERATORS).map(|n| o.index(n)).collect(),
                    })
                    .chain(self.cards.map_or(Vec::new(), |_| {
                        (0..NUM_OPERATORS).map(|n| p::OP1_MUTE + n).collect()
                    }))
                    // The wave picker sets both of an operator's wave parameters.
                    .chain(self.wave_picker.map_or(Vec::new(), |_| {
                        (0..NUM_OPERATORS)
                            .flat_map(|n| [p::OP1_WAVE + n, p::OP1_WAVEX + n])
                            .collect()
                    }))
                    // The grid sets the custom algorithm; the corners are stored from the set.
                    .chain(self.algo_grid.map_or(Vec::new(), |_| {
                        (p::CUSTOM1..p::CUSTOM_OUT1 + NUM_OPERATORS).collect()
                    }))
                    .chain(
                        self.morph_pad
                            .map_or(Vec::new(), |_| (p::MORPH_X..p::MPE).collect()),
                    )
                    // The lane sets its steps.
                    .chain(
                        self.lane
                            .map_or(Vec::new(), |_| (p::ARP_STEP1..p::PHASE_D_END).collect()),
                    )
                    // The chain sets the slots and the places.
                    .chain(self.chain.map_or(Vec::new(), |_| {
                        (0..p::FX_MODULES)
                            .flat_map(|m| [p::FX_SLOT1 + m, p::FX_BUS1 + m])
                            .collect()
                    }))
                    .collect();
                on.sort_unstable();
                on.dedup();
                on
            },
            tab_controls: (0..TABS.len())
                .map(|t| {
                    self.slots
                        .iter()
                        .filter(|s| s.tab == Some(t))
                        .map(|s| s.id)
                        .collect()
                })
                .collect(),
        })
    }
}
