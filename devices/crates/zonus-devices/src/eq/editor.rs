//! The parametric EQ's editor (C++ `ParametricEQView`): the response over the input and output
//! spectra, every band a numbered point to drag (frequency and gain), the selected peak's two width
//! handles (its Q), the dashed curve with every band in circuit behind the real one while bypass,
//! solo or dynamics hold something out. Double-click the curve to add a band, right-click a point
//! to remove it, the wheel over a point narrows or widens it. Under it the band menu, its shape,
//! B(ypass), S(olo), DYN and what its detector listens to, + Add and Remove; then FREQ, GAIN and Q,
//! and the four dynamics knobs, all of the selected band.
//!
//! Every edit of more than one parameter (adding a band, demoting the other shelf) is one gesture
//! group, so the host keeps it as one undo step.

use std::time::Instant;

use zonus_device_sdk::{
    EditorContext, EditorFactory, EditorHandle, InputWatch, OUTPUT_FRAMES, OutputWatch, Parent,
};
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_device_ui::spectrum::Analyser;
use zonus_device_ui::theme::ThemeFollower;
use zonus_ui::taffy::prelude::{
    Display, FlexDirection, LengthPercentage, Rect as TaffyRect, length, percent,
};
use zonus_ui::taffy::{Dimension, Size as TaffySize, Style};
use zonus_ui::{
    Border, Button, ButtonAction, Colour, Combo, ComboAction, Container, CursorIcon, EventCtx,
    Knob, LayoutCtx, PaintCtx, Point, PointerButton, PointerEvent, PointerKind, Rect, ScrollDelta,
    Size, TextLayout, ToggleAction, Ui, ValueAction, Widget, WidgetCtx, WidgetId, WindowKey,
    tokens,
};
use zonus_ui_baseview::EditorApp;

use super::{
    BYPASS, DYN, DYN_ATTACK, DYN_RATIO, DYN_RELEASE, DYN_SLOT, DYN_SOURCE, DYN_THR, FREQ, GAIN,
    MAX_BANDS, MAX_HZ, MIN_HZ, ON, Q, SHAPES, SOLO, SOURCES, Shape, TYPE, band,
    bandwidth_octaves_to_q, is_active, is_on, magnitude_db, param, q_to_bandwidth_octaves,
    response_db, shape_of,
};
use crate::crossover::editor::{ACCENT_LIGHT, ARM_ORANGE, handle};
use crate::editor_kit::{Bound, KnobItem, PictureEdit};
use crate::filter::editor::{attack_label, release_label};
use crate::knob_panel::{apply_action, knob_for, open_editor};

const MAX_GAIN_DB: f32 = 24.0;
const SPEC_TOP: f32 = 0.0;
const SPEC_FLOOR: f32 = -96.0;
const GAP: f32 = 8.0;
const CONTROL_H: f32 = 26.0;
const GRAB_R: f32 = 12.0;
const WIDTH_GRAB_R: f32 = 9.0;
const FALL_DB_PER_SECOND: f32 = 45.0;
pub const SOLO_YELLOW: Colour = Colour::rgb(0xFFFF00);
const METER_LOW: Colour = Colour::rgb(0x4CC38A);
const GRID_HZ: [f32; 11] = [
    10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10_000.0, 20_000.0,
];

pub fn hz_label(v: f64) -> String {
    if v >= 10_000.0 {
        format!("{:.1} kHz", v / 1000.0)
    } else if v >= 1000.0 {
        format!("{:.2} kHz", v / 1000.0)
    } else {
        format!("{} Hz", v.round())
    }
}

fn gain_label(v: f64) -> String {
    format!("{}{v:.1} dB", if v > 0.0 { "+" } else { "" })
}

fn q_label(v: f64) -> String {
    format!("{v:.2}")
}

fn thr_label(v: f64) -> String {
    format!("{v:.1} dB")
}

fn ratio_label(v: f64) -> String {
    format!("{v:.1}:1")
}

const fn knob(
    what: usize,
    caption: &'static str,
    format: fn(f64) -> String,
    bipolar: bool,
) -> KnobItem {
    KnobItem {
        index: what,
        caption,
        format,
        bipolar,
    }
}

/// The seven knobs of the selected band, `index` being the parameter within a band's block.
const KNOBS: [KnobItem; 7] = [
    knob(FREQ, "FREQ", hz_label, false),
    knob(GAIN, "GAIN", gain_label, true),
    knob(Q, "Q", q_label, false),
    knob(DYN_THR, "DYN THR", thr_label, false),
    knob(DYN_RATIO, "DYN RAT", ratio_label, false),
    knob(DYN_ATTACK, "DYN ATT", attack_label, false),
    knob(DYN_RELEASE, "DYN REL", release_label, false),
];

pub struct EqEditor;

pub static EDITOR: EqEditor = EqEditor;

impl EditorFactory for EqEditor {
    fn size(&self) -> (u32, u32) {
        (640, 506)
    }

    fn open(
        &self,
        context: EditorContext,
        parent: Parent,
        size: (u32, u32),
    ) -> Result<Box<dyn EditorHandle>, String> {
        open_editor(parent, size, move || EqApp::new(context))
    }
}

/// What the plot asks of the app beyond a parameter's gesture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EqAction {
    Select(Option<usize>),
    Add { hz: f32, db: f32 },
    Remove(usize),
}

/// The widgets a test drives.
#[derive(Clone, Debug)]
pub struct EqProbe {
    pub plot: WidgetId,
    pub band_menu: WidgetId,
    pub type_menu: WidgetId,
    pub bypass: WidgetId,
    pub solo: WidgetId,
    pub dynamic: WidgetId,
    pub source: WidgetId,
    pub add: WidgetId,
    pub remove: WidgetId,
    pub knobs: Vec<WidgetId>,
}

pub struct EqApp {
    pub context: EditorContext,
    theme: ThemeFollower,
    probe: Option<EqProbe>,
    pub knobs: Vec<Bound>,
    selected: Option<usize>,
    /// The band menu's entries: the slots switched on, in slot order.
    menu_slots: Vec<usize>,
    shown: Vec<f64>,
    meters: [f32; MAX_BANDS],
    rings: u64,
}

impl EqApp {
    pub fn new(context: EditorContext) -> Self {
        let shown = crate::gate::values_of(&context);
        let selected = (0..MAX_BANDS).find(|b| is_on(&shown, *b));
        Self {
            context,
            theme: ThemeFollower::new(),
            probe: None,
            knobs: Vec::new(),
            selected,
            menu_slots: Vec::new(),
            shown,
            meters: [0.0; MAX_BANDS],
            rings: 0,
        }
    }

    pub fn probe(&self) -> Option<EqProbe> {
        self.probe.clone()
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    /// Several parameters as one gesture group (C++ `setParamsGrouped`).
    fn write(&self, edits: &[(usize, f64)]) {
        for (i, _) in edits {
            self.context.begin(*i);
        }
        for (i, v) in edits {
            self.context.set(*i, *v);
        }
        for (i, _) in edits {
            self.context.end(*i);
        }
    }

    fn values(&self) -> Vec<f64> {
        crate::gate::values_of(&self.context)
    }

    fn select(&mut self, b: Option<usize>) {
        let p = self.values();
        self.selected = b.filter(|b| *b < MAX_BANDS && is_on(&p, *b));
    }

    fn add_band(&mut self, hz: f32, db: f32) {
        let p = self.values();
        let Some(slot) = (0..MAX_BANDS).find(|b| !is_on(&p, *b)) else {
            return;
        };
        self.write(&[
            (param(slot, ON), 1.0),
            (param(slot, TYPE), Shape::Peak as i32 as f64),
            (param(slot, FREQ), f64::from(hz)),
            (param(slot, GAIN), f64::from(db)),
            (param(slot, Q), 1.0),
        ]);
        self.select(Some(slot));
    }

    fn remove_band(&mut self, b: usize) {
        if !is_on(&self.values(), b) {
            return;
        }
        self.write(&[(param(b, ON), 0.0)]);
        let p = self.values();
        self.selected = (0..MAX_BANDS).find(|s| is_on(&p, *s));
    }

    /// A band becomes `shape`; a shelf another band held makes that one a peak (at most one of
    /// each shelf).
    pub fn set_shape(&mut self, b: usize, shape: Shape) {
        let p = self.values();
        if shape_of(p[param(b, TYPE)]) == shape {
            return;
        }
        let mut edits = vec![(param(b, TYPE), shape as i32 as f64)];
        if shape != Shape::Peak
            && let Some(other) = (0..MAX_BANDS)
                .find(|o| *o != b && is_on(&p, *o) && shape_of(p[param(*o, TYPE)]) == shape)
        {
            edits.push((param(other, TYPE), Shape::Peak as i32 as f64));
        }
        self.write(&edits);
    }

    /// Menus, switches and knobs follow the device and the selection (C++ `refreshControls`).
    fn sync(&mut self, ui: &mut Ui) {
        let Some(probe) = self.probe.clone() else {
            return;
        };
        let p = self.values();
        self.menu_slots = (0..MAX_BANDS).filter(|b| is_on(&p, *b)).collect();
        if self.selected.is_some_and(|b| !is_on(&p, b)) {
            self.selected = self.menu_slots.first().copied();
        }
        let labels: Vec<String> = self
            .menu_slots
            .iter()
            .map(|b| {
                format!(
                    "{} \u{b7} {}  {}",
                    b + 1,
                    SHAPES[shape_of(p[param(*b, TYPE)]) as usize],
                    hz_label(p[param(*b, FREQ)])
                )
            })
            .collect();
        let mut items: Vec<&str> = labels.iter().map(String::as_str).collect();
        let placeholder = if self.menu_slots.is_empty() {
            "no bands"
        } else {
            "select a band"
        };
        let at = match self
            .selected
            .and_then(|s| self.menu_slots.iter().position(|b| *b == s))
        {
            Some(i) => i,
            None => {
                items.push(placeholder);
                items.len() - 1
            }
        };
        ui.with_widget::<Combo, _>(probe.band_menu, |c, ctx| c.set_items(ctx, &items, at));
        let sel = self.selected;
        let on = |k: usize| sel.is_some_and(|b| p[param(b, k)] as f32 > 0.5);
        let dynamic = on(DYN);
        ui.with_widget::<Combo, _>(probe.type_menu, |c, ctx| {
            c.set_selected(ctx, sel.map_or(1, |b| shape_of(p[param(b, TYPE)]) as usize));
            c.set_enabled(ctx, sel.is_some());
        });
        for (id, k) in [
            (probe.bypass, BYPASS),
            (probe.solo, SOLO),
            (probe.dynamic, DYN),
        ] {
            ui.with_widget::<Button, _>(id, |w, ctx| {
                w.set_on(ctx, on(k));
                w.set_enabled(ctx, sel.is_some());
            });
        }
        ui.with_widget::<Combo, _>(probe.source, |c, ctx| {
            c.set_selected(
                ctx,
                sel.map_or(0, |b| p[param(b, DYN_SOURCE)].round() as usize),
            );
            c.set_enabled(ctx, sel.is_some() && dynamic);
        });
        ui.with_widget::<Button, _>(probe.remove, |w, ctx| w.set_enabled(ctx, sel.is_some()));
        let free = (0..MAX_BANDS).any(|b| !is_on(&p, b));
        ui.with_widget::<Button, _>(probe.add, |w, ctx| w.set_enabled(ctx, free));
        let slot = sel.unwrap_or(0);
        for (k, item) in KNOBS.iter().enumerate() {
            let index = param(slot, item.index);
            let Some(bound) = self.knobs.get_mut(k) else {
                continue;
            };
            let value = p[index];
            let enabled = sel.is_some() && (k < 3 || dynamic);
            let rebind = bound.index != index;
            bound.index = index;
            let name = self.context.params()[index].name;
            ui.with_widget::<Knob, _>(bound.id, |w, ctx| {
                if rebind || value != bound.shown {
                    w.set_value(ctx, value);
                }
                if rebind {
                    w.set_tooltip(ctx, name);
                }
                w.set_enabled(ctx, enabled);
            });
            bound.shown = value;
        }
        ui.with_widget::<EqPlot, _>(probe.plot, |plot, ctx| plot.set_selected(ctx, sel));
        self.shown = p;
    }
}

/// A control of the controls row, `width` px with a pixel's margin (C++ `reduced (1)`).
fn put<W: Widget>(ui: &mut Ui, row: WidgetId, w: W, width: f32) -> WidgetId {
    ui.add_child_styled(row, w, cell(width, CONTROL_H, 1.0))
        .expect("a control")
}

fn row_style(height: f32) -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Row,
        size: TaffySize {
            width: percent(1.0),
            height: length(height),
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

fn cell(width: f32, height: f32, margin: f32) -> Style {
    Style {
        size: TaffySize {
            width: length(width - 2.0 * margin),
            height: length(height - 2.0 * margin),
        },
        margin: TaffyRect {
            left: length(margin),
            right: length(margin),
            top: length(margin),
            bottom: length(margin),
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

impl EditorApp for EqApp {
    fn build(&mut self, ui: &mut Ui, size: Size, scale: f32) -> WindowKey {
        self.theme.apply(ui, &self.context);
        let key = ui.add_window(Container::with_background(tokens::PANEL), size, scale);
        let root = ui.root(key).expect("the window just added");
        ui.set_style(
            root,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                padding: TaffyRect::<LengthPercentage> {
                    left: length(GAP),
                    right: length(GAP),
                    top: length(GAP),
                    bottom: length(GAP),
                },
                size: TaffySize {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                ..Style::DEFAULT
            },
        );
        let plot = ui
            .add_child_styled(
                root,
                EqPlot::new(&self.context, self.selected),
                Style {
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    min_size: TaffySize {
                        width: length(0.0),
                        height: length(40.0),
                    },
                    margin: TaffyRect {
                        left: length(0.0),
                        right: length(0.0),
                        top: length(0.0),
                        bottom: length(GAP),
                    },
                    ..Style::DEFAULT
                },
            )
            .expect("the plot");
        let row = ui
            .add_child_styled(root, Container::new(), row_style(CONTROL_H))
            .expect("the controls row");
        let gap = |ui: &mut Ui, width: f32| {
            ui.add_child_styled(row, Container::new(), cell(width, CONTROL_H, 0.0));
        };
        let band_menu = put(
            ui,
            row,
            Combo::new(&["select a band"], 0).with_tooltip("Which band the controls below edit"),
            190.0,
        );
        gap(ui, 4.0);
        let type_menu = put(
            ui,
            row,
            Combo::new(&SHAPES, 1)
                .with_tooltip("Filter shape of the selected band (only one of each shelf)")
                .with_label("Band Type"),
            110.0,
        );
        gap(ui, 4.0);
        let bypass = put(
            ui,
            row,
            Button::new("B")
                .latching(false)
                .on_token("zonus.marker")
                .with_tooltip("Bypass this band: it stays on the curve but stops being applied"),
            30.0,
        );
        let solo = put(
            ui,
            row,
            Button::new("S")
                .latching(false)
                .on_token("zonus.marker")
                .with_tooltip(
                    "Solo this band: while anything is soloed, only soloed bands are applied",
                ),
            30.0,
        );
        gap(ui, 4.0);
        let dynamic = put(
            ui,
            row,
            Button::new("DYN")
                .latching(false)
                .on_token("zonus.marker")
                .with_tooltip(
                    "Make this band dynamic: its gain follows the level in its own frequency \
                     region, so it only acts when that region gets loud",
                ),
            44.0,
        );
        let source = put(
            ui,
            row,
            Combo::new(&SOURCES, 0).with_tooltip(
                "What this band's detector listens to: the signal passing through (Int), or one \
                 of the sidechain feeds - route those next to the presets",
            ),
            66.0,
        );
        ui.add_child_styled(
            row,
            Container::new(),
            Style {
                flex_grow: 1.0,
                ..Style::DEFAULT
            },
        );
        let add_b = put(
            ui,
            row,
            Button::new("+ Add")
                .with_tooltip("Add a band (or double-click the curve where you want it)"),
            62.0,
        );
        gap(ui, 4.0);
        let remove = put(
            ui,
            row,
            Button::new("Remove")
                .with_tooltip("Remove the selected band (or right-click its point)"),
            74.0,
        );
        let inner = size.w - 2.0 * GAP;
        let slot = self.selected.unwrap_or(0);
        let mut ids = Vec::new();
        for (r, range) in [(0usize, 0..3usize), (1, 3..7)] {
            let row = ui
                .add_child_styled(
                    root,
                    Container::new(),
                    Style {
                        display: Display::Flex,
                        flex_direction: FlexDirection::Row,
                        flex_shrink: 0.0,
                        ..Style::DEFAULT
                    },
                )
                .expect("a knob row");
            let w = (inner / if r == 0 { 3.0 } else { 4.0 }).floor();
            for k in range {
                let item = KNOBS[k];
                let index = param(slot, item.index);
                let mut knob =
                    knob_for(&self.context, index, item.caption).with_format(item.format);
                if item.bipolar {
                    knob = knob.bipolar();
                }
                let id = ui
                    .add_child_styled(
                        row,
                        knob,
                        Style {
                            size: TaffySize {
                                width: length(w - 4.0),
                                height: Dimension::auto(),
                            },
                            margin: TaffyRect {
                                left: length(2.0),
                                right: length(2.0),
                                top: length(3.0),
                                bottom: length(3.0),
                            },
                            ..Style::DEFAULT
                        },
                    )
                    .expect("a knob");
                self.knobs.push(Bound {
                    id,
                    index,
                    shown: self.context.value(index),
                });
                ids.push(id);
            }
        }
        self.probe = Some(EqProbe {
            plot,
            band_menu,
            type_menu,
            bypass,
            solo,
            dynamic,
            source,
            add: add_b,
            remove,
            knobs: ids,
        });
        self.sync(ui);
        key
    }

    fn update(&mut self, ui: &mut Ui, _: WindowKey) {
        self.theme.apply(ui, &self.context);
        let Some(probe) = self.probe.clone() else {
            return;
        };
        for action in ui.take_actions() {
            let source = action.source;
            if let Some(n) = self.knobs.iter().position(|k| k.id == source) {
                if let Some(a) = action.get::<ValueAction>() {
                    let index = self.knobs[n].index;
                    apply_action(&self.context, index, a);
                    self.knobs[n].shown = self.context.value(index);
                }
            } else if source == probe.plot {
                if let Some(e) = action.get::<PictureEdit>() {
                    match *e {
                        PictureEdit::Begin(i) => self.context.begin(i),
                        PictureEdit::Set(i, v) => self.context.set(i, v),
                        PictureEdit::End(i) => self.context.end(i),
                    }
                } else if let Some(a) = action.get::<EqAction>() {
                    match *a {
                        EqAction::Select(b) => self.select(b),
                        EqAction::Add { hz, db } => self.add_band(hz, db),
                        EqAction::Remove(b) => self.remove_band(b),
                    }
                }
            } else if source == probe.band_menu {
                if let Some(ComboAction::Selected(i)) = action.get::<ComboAction>()
                    && let Some(b) = self.menu_slots.get(*i).copied()
                {
                    self.select(Some(b));
                }
            } else if source == probe.type_menu {
                if let Some(ComboAction::Selected(i)) = action.get::<ComboAction>()
                    && let Some(b) = self.selected
                {
                    self.set_shape(b, shape_of(*i as f64));
                }
            } else if source == probe.source {
                if let Some(ComboAction::Selected(i)) = action.get::<ComboAction>()
                    && let Some(b) = self.selected
                {
                    self.write(&[(param(b, DYN_SOURCE), *i as f64)]);
                }
            } else if let Some((_, what)) = [
                (probe.bypass, BYPASS),
                (probe.solo, SOLO),
                (probe.dynamic, DYN),
            ]
            .into_iter()
            .find(|(id, _)| *id == source)
            {
                if let Some(ToggleAction::Changed(on)) = action.get::<ToggleAction>()
                    && let Some(b) = self.selected
                {
                    self.write(&[(param(b, what), if *on { 1.0 } else { 0.0 })]);
                }
            } else if source == probe.add {
                if action.get::<ButtonAction>().is_some() {
                    self.add_band(1000.0, 0.0);
                }
            } else if source == probe.remove
                && action.get::<ButtonAction>().is_some()
                && let Some(b) = self.selected
            {
                self.remove_band(b);
            }
        }
        self.sync(ui);
        self.meters = std::array::from_fn(|b| self.context.meter(DYN_SLOT + b));
        self.rings = self.context.input(&mut []) + self.context.output(&mut []);
        let context = &self.context;
        ui.with_widget::<EqPlot, _>(probe.plot, |plot, ctx| plot.refresh(ctx, context));
    }

    fn poll(&mut self) -> bool {
        self.values() != self.shown
            || std::array::from_fn::<f32, MAX_BANDS, _>(|b| self.context.meter(DYN_SLOT + b))
                != self.meters
            || self.context.input(&mut []) + self.context.output(&mut []) != self.rings
            || self.theme.due(&self.context)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grab {
    Point(usize),
    WidthLeft(usize),
    WidthRight(usize),
}

/// The plot: the spectra, the grid, the curves and the points.
pub struct EqPlot {
    params: Vec<f64>,
    pull: [f32; MAX_BANDS],
    selected: Option<usize>,
    hover: Option<Grab>,
    drag: Option<Grab>,
    rate: f64,
    _input: InputWatch,
    _output: OutputWatch,
    seen: (u64, u64),
    analysed: Option<Instant>,
    frames: (Vec<f32>, Vec<f32>),
    input: Analyser,
    output: Analyser,
    hz_labels: Vec<(TextLayout, f32)>,
    db_labels: Vec<(TextLayout, f32)>,
    numbers: Vec<(TextLayout, TextLayout)>,
    empty: Option<TextLayout>,
}

impl EqPlot {
    fn new(device: &EditorContext, selected: Option<usize>) -> Self {
        Self {
            params: crate::gate::values_of(device),
            pull: [0.0; MAX_BANDS],
            selected,
            hover: None,
            drag: None,
            rate: device.sample_rate().unwrap_or(48_000.0),
            _input: device.watch_input(),
            _output: device.watch_output(),
            seen: (0, 0),
            analysed: None,
            frames: (vec![0.0; OUTPUT_FRAMES], vec![0.0; OUTPUT_FRAMES]),
            input: Analyser::new(),
            output: Analyser::new(),
            hz_labels: Vec::new(),
            db_labels: Vec::new(),
            numbers: Vec::new(),
            empty: None,
        }
    }

    fn set_selected(&mut self, ctx: &mut WidgetCtx, b: Option<usize>) {
        if b != self.selected {
            self.selected = b;
            ctx.request_paint();
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        if now != self.params {
            self.params = now;
            ctx.request_layout();
            ctx.request_paint();
        }
        let pull: [f32; MAX_BANDS] = std::array::from_fn(|b| device.meter(DYN_SLOT + b));
        if pull != self.pull {
            self.pull = pull;
            ctx.request_paint();
        }
        let rings = (device.input(&mut []), device.output(&mut []));
        if rings != self.seen {
            self.seen = rings;
            device.input(&mut self.frames.0);
            device.output(&mut self.frames.1);
            let now = Instant::now();
            let fall = self
                .analysed
                .map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.25))
                * FALL_DB_PER_SECOND;
            self.analysed = Some(now);
            self.input.update_falling(&self.frames.0, fall);
            self.output.update_falling(&self.frames.1, fall);
            self.rate = device.sample_rate().unwrap_or(48_000.0);
            ctx.request_paint();
        }
    }

    pub fn selected(&self) -> Option<usize> {
        self.selected
    }

    fn x_for(r: Rect, hz: f32) -> f32 {
        let t = (hz.clamp(MIN_HZ, MAX_HZ).ln() - MIN_HZ.ln()) / (MAX_HZ.ln() - MIN_HZ.ln());
        r.x + t * r.w
    }

    fn hz_for(r: Rect, x: f32) -> f32 {
        let t = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
        (MIN_HZ.ln() + t * (MAX_HZ.ln() - MIN_HZ.ln())).exp()
    }

    fn y_for(r: Rect, db: f32) -> f32 {
        r.y + (MAX_GAIN_DB - db) / (2.0 * MAX_GAIN_DB) * r.h
    }

    fn db_for(r: Rect, y: f32) -> f32 {
        (MAX_GAIN_DB - (y - r.y) / r.h.max(1.0) * 2.0 * MAX_GAIN_DB)
            .clamp(-MAX_GAIN_DB, MAX_GAIN_DB)
    }

    fn spec_y(r: Rect, db: f32) -> f32 {
        r.y + ((SPEC_TOP - db) / (SPEC_TOP - SPEC_FLOOR)).clamp(0.0, 1.0) * r.h
    }

    /// Where band `b`'s point sits, kept 7 px inside the plot.
    pub fn band_pos(&self, r: Rect, b: usize) -> Point {
        let s = band(&self.params, b);
        Point::new(
            Self::x_for(r, s.freq_hz).clamp(r.x + 7.0, r.x + r.w - 7.0),
            Self::y_for(r, s.gain_db).clamp(r.y + 7.0, r.y + r.h - 7.0),
        )
    }

    fn has_width_handles(&self, b: usize) -> bool {
        is_on(&self.params, b) && shape_of(self.params[param(b, TYPE)]) == Shape::Peak
    }

    /// A peak's width handle: `side` -1 at its low edge, +1 at its high one, at half its gain.
    pub fn width_pos(&self, r: Rect, b: usize, side: f32) -> Point {
        let s = band(&self.params, b);
        let half = q_to_bandwidth_octaves(s.q) * 0.5;
        let edge = s.freq_hz * 2.0f32.powf(side * half);
        Point::new(
            Self::x_for(r, edge.clamp(MIN_HZ, MAX_HZ)),
            Self::y_for(r, s.gain_db * 0.5).clamp(r.y, r.y + r.h),
        )
    }

    fn grab_at(&self, r: Rect, p: Point) -> Option<Grab> {
        if !r.contains(p) {
            return None;
        }
        let dist = |a: Point| ((a.x - p.x).powi(2) + (a.y - p.y).powi(2)).sqrt();
        if let Some(b) = self.selected.filter(|b| self.has_width_handles(*b)) {
            if dist(self.width_pos(r, b, -1.0)) <= WIDTH_GRAB_R {
                return Some(Grab::WidthLeft(b));
            }
            if dist(self.width_pos(r, b, 1.0)) <= WIDTH_GRAB_R {
                return Some(Grab::WidthRight(b));
            }
        }
        let mut best = None;
        let mut best_d = GRAB_R;
        for b in (0..MAX_BANDS).filter(|b| is_on(&self.params, *b)) {
            let d = dist(self.band_pos(r, b));
            if d <= best_d {
                best_d = d;
                best = Some(Grab::Point(b));
            }
        }
        best
    }

    fn grabbed_params(g: Grab) -> Vec<usize> {
        match g {
            Grab::Point(b) => vec![param(b, FREQ), param(b, GAIN)],
            Grab::WidthLeft(b) | Grab::WidthRight(b) => vec![param(b, Q)],
        }
    }

    fn drag_to(&self, ctx: &mut EventCtx, r: Rect, p: Point) {
        match self.drag {
            Some(Grab::Point(b)) => {
                let hz = Self::hz_for(r, p.x);
                let db = Self::db_for(r, p.y);
                ctx.submit(PictureEdit::Set(param(b, FREQ), f64::from(hz)));
                ctx.submit(PictureEdit::Set(param(b, GAIN), f64::from(db)));
            }
            Some(Grab::WidthLeft(b) | Grab::WidthRight(b)) => {
                let centre = self.params[param(b, FREQ)] as f32;
                let edge = Self::hz_for(r, p.x).clamp(MIN_HZ, MAX_HZ);
                let half = (edge.max(1.0) / centre.max(1.0)).log2().abs();
                let q = bandwidth_octaves_to_q((half * 2.0).max(0.05));
                ctx.submit(PictureEdit::Set(param(b, Q), f64::from(q)));
            }
            None => {}
        }
    }

    fn any_out_of_circuit(&self) -> bool {
        (0..MAX_BANDS).any(|b| is_on(&self.params, b) && !is_active(&self.params, b))
    }

    fn any_dynamic(&self) -> bool {
        (0..MAX_BANDS)
            .any(|b| is_active(&self.params, b) && self.params[param(b, DYN)] as f32 > 0.5)
    }

    /// The live magnitude of band `b` (its dynamic pull included), 0 out of circuit.
    fn band_live_db(&self, b: usize, hz: f32) -> f32 {
        if !is_active(&self.params, b) {
            return 0.0;
        }
        let mut s = band(&self.params, b);
        if self.params[param(b, DYN)] as f32 > 0.5 {
            s.gain_db += self.pull[b];
        }
        magnitude_db(&s, hz, self.rate)
    }
}

impl Widget for EqPlot {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        let r = Rect::new(0.0, 0.0, size.w, size.h);
        match e.kind {
            PointerKind::Down(PointerButton::Secondary) => {
                if let Some(Grab::Point(b)) = self.grab_at(r, p) {
                    ctx.submit(EqAction::Remove(b));
                    ctx.set_handled();
                }
            }
            PointerKind::Down(PointerButton::Primary) => {
                let grab = self.grab_at(r, p);
                if e.click_count >= 2 && grab.is_none() && r.contains(p) {
                    ctx.submit(EqAction::Add {
                        hz: Self::hz_for(r, p.x),
                        db: Self::db_for(r, p.y),
                    });
                    ctx.set_handled();
                    return;
                }
                let Some(g) = grab else { return };
                if let Grab::Point(b) = g
                    && Some(b) != self.selected
                {
                    self.selected = Some(b);
                    ctx.submit(EqAction::Select(Some(b)));
                }
                self.drag = Some(g);
                for i in Self::grabbed_params(g) {
                    ctx.submit(PictureEdit::Begin(i));
                }
                ctx.capture_pointer();
                ctx.set_handled();
                ctx.request_paint();
            }
            PointerKind::Move => {
                if self.drag.is_some() {
                    self.drag_to(ctx, r, p);
                    ctx.set_handled();
                } else {
                    let g = self.grab_at(r, p);
                    if g != self.hover {
                        self.hover = g;
                        ctx.set_cursor(match g {
                            Some(Grab::Point(_)) => Some(CursorIcon::Grab),
                            Some(_) => Some(CursorIcon::EwResize),
                            None => None,
                        });
                        ctx.request_paint();
                    }
                }
            }
            PointerKind::Up(PointerButton::Primary) => {
                if let Some(g) = self.drag.take() {
                    ctx.release_pointer();
                    for i in Self::grabbed_params(g) {
                        ctx.submit(PictureEdit::End(i));
                    }
                    ctx.set_handled();
                    ctx.request_paint();
                }
            }
            PointerKind::Wheel { delta, .. } => {
                let b = match self.drag.or_else(|| self.grab_at(r, p)) {
                    Some(Grab::Point(b) | Grab::WidthLeft(b) | Grab::WidthRight(b)) => b,
                    None => return,
                };
                // About a tenth a notch.
                let dy = match delta {
                    ScrollDelta::Lines(_, y) => y * 0.1,
                    ScrollDelta::Pixels(_, y) => y / 100.0,
                };
                let q = self.params[param(b, Q)] as f32 * (1.0 + dy.clamp(-0.5, 0.5) * 2.0);
                let i = param(b, Q);
                ctx.submit(PictureEdit::Begin(i));
                ctx.submit(PictureEdit::Set(i, f64::from(q)));
                ctx.submit(PictureEdit::End(i));
                ctx.set_handled();
            }
            _ => {}
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.hz_labels = [100.0f32, 1000.0, 10_000.0]
            .iter()
            .map(|hz| {
                (
                    text_in(ctx, &hz_label(f64::from(*hz)), 9.0, pal.text_dim),
                    *hz,
                )
            })
            .collect();
        self.db_labels = [-24.0f32, -12.0, 12.0, 24.0]
            .iter()
            .map(|db| {
                let t = format!("{}{}", if *db > 0.0 { "+" } else { "" }, *db as i32);
                (text_in(ctx, &t, 9.0, pal.text_dim), *db)
            })
            .collect();
        self.numbers = (1..=MAX_BANDS)
            .map(|k| {
                (
                    bold_text_in(ctx, &k.to_string(), 8.5, pal.panel),
                    bold_text_in(ctx, &k.to_string(), 8.5, ACCENT_LIGHT),
                )
            })
            .collect();
        self.empty = (!(0..MAX_BANDS).any(|b| is_on(&self.params, b))).then(|| {
            text_in(
                ctx,
                "No bands: double-click the curve to add one",
                11.0,
                pal.text_dim,
            )
        });
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let r = Rect::new(0.0, 0.0, size.w, size.h);
        let bottom = r.y + r.h;
        ctx.fill(r, pal.well);
        ctx.push_clip(r, 0.0);
        let mut out = Vec::with_capacity(r.w as usize + 1);
        for px in 0..=r.w as usize {
            let x = r.x + px as f32;
            let hz = Self::hz_for(r, x);
            let yi = Self::spec_y(r, self.input.level_db_at(hz, self.rate));
            if yi < bottom {
                ctx.fill(Rect::new(x, yi, 1.0, bottom - yi), pal.faint.with_alpha(56));
            }
            out.push(Point::new(
                x,
                Self::spec_y(r, self.output.level_db_at(hz, self.rate)),
            ));
        }
        ctx.polyline(&out, 1.0, METER_LOW.with_alpha(140));
        let nyquist = (self.rate * 0.5) as f32;
        if nyquist < MAX_HZ {
            let x = Self::x_for(r, nyquist);
            ctx.fill(
                Rect::new(x, r.y, r.x + r.w - x, r.h),
                pal.panel.with_alpha(140),
            );
        }
        for hz in GRID_HZ {
            let x = Self::x_for(r, hz).floor();
            ctx.fill(Rect::new(x, r.y, 1.0, r.h), pal.divider);
        }
        for db in [-24.0f32, -12.0, 0.0, 12.0, 24.0] {
            let y = Self::y_for(r, db).floor();
            ctx.fill(Rect::new(r.x, y, r.w, 1.0), pal.divider);
        }
        ctx.fill(
            Rect::new(r.x, Self::y_for(r, 0.0).floor(), r.w, 1.0),
            pal.faint.with_alpha(110),
        );
        let last = ((Self::x_for(r, nyquist) - r.x).round().max(0.0) as usize).min(r.w as usize);
        let curve = |f: &dyn Fn(f32) -> f32| -> Vec<Point> {
            (0..=last)
                .map(|px| {
                    let x = r.x + px as f32;
                    Point::new(x, Self::y_for(r, f(Self::hz_for(r, x))))
                })
                .collect()
        };
        if self.any_out_of_circuit() || self.any_dynamic() {
            let full = curve(&|hz| response_db(&self.params, hz, self.rate, false, None));
            // Dashed: 5 on, 4 off, measured along x.
            for seg in full.chunks(9) {
                let on = &seg[..seg.len().min(6)];
                if on.len() > 1 {
                    ctx.polyline(on, 1.4, pal.text_dim.with_alpha(217));
                }
            }
        }
        for b in 0..MAX_BANDS {
            if !is_active(&self.params, b) || (self.params[param(b, GAIN)] as f32).abs() < 0.05 {
                continue;
            }
            let pts = curve(&|hz| self.band_live_db(b, hz));
            let chosen = Some(b) == self.selected;
            let c = if chosen {
                ACCENT_LIGHT.with_alpha(140)
            } else {
                pal.accent.with_alpha(71)
            };
            ctx.polyline(&pts, 1.0, c);
        }
        let sum = curve(&|hz| response_db(&self.params, hz, self.rate, true, Some(&self.pull)));
        ctx.polyline(&sum, 2.0, ACCENT_LIGHT);
        if let Some(b) = self.selected.filter(|b| self.has_width_handles(*b)) {
            let (l, rr) = (self.width_pos(r, b, -1.0), self.width_pos(r, b, 1.0));
            ctx.line(l, rr, 1.0, ACCENT_LIGHT.with_alpha(89));
            let active = |g: Grab| self.hover == Some(g) || self.drag == Some(g);
            handle(ctx, l, active(Grab::WidthLeft(b)), pal.accent, 4.0);
            handle(ctx, rr, active(Grab::WidthRight(b)), pal.accent, 4.0);
        }
        for b in (0..MAX_BANDS).filter(|b| is_on(&self.params, *b)) {
            let c = self.band_pos(r, b);
            let chosen = Some(b) == self.selected;
            let live =
                chosen || self.hover == Some(Grab::Point(b)) || self.drag == Some(Grab::Point(b));
            let active = is_active(&self.params, b);
            let tint = if self.params[param(b, BYPASS)] as f32 > 0.5 {
                ARM_ORANGE
            } else if self.params[param(b, SOLO)] as f32 > 0.5 {
                SOLO_YELLOW
            } else if active {
                ACCENT_LIGHT
            } else {
                pal.text_dim
            };
            handle(ctx, c, live && active, tint, if chosen { 6.0 } else { 5.0 });
            if let Some((dark, light)) = self.numbers.get(b) {
                let t = if live && active { dark } else { light };
                ctx.text(
                    t,
                    Point::new(
                        (c.x - t.width() / 2.0).round(),
                        (c.y - t.height() / 2.0).round(),
                    ),
                );
            }
        }
        ctx.pop_clip();
        ctx.stroke(
            r,
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        for (t, hz) in &self.hz_labels {
            let x = Self::x_for(r, *hz);
            ctx.text(t, Point::new((x - t.width() / 2.0).round(), bottom - 12.0));
        }
        for (t, db) in &self.db_labels {
            ctx.text(
                t,
                Point::new(r.x + 3.0, (Self::y_for(r, *db) - 11.0).round()),
            );
        }
        if let Some(t) = &self.empty {
            ctx.text(
                t,
                Point::new(
                    ((r.w - t.width()) / 2.0).round(),
                    ((r.h - t.height()) / 2.0).round(),
                ),
            );
        }
    }
}
