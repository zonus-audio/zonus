//! The C++ editors' common shape, once: a row of lists and switches across the top, a picture that
//! takes what is left, and a row of knobs along the bottom, each knob in a cell of at most 104 px
//! with the row centred on what it uses (C++ `parts::knobRowCells`). A device names its controls
//! ([`Layout`]) and draws its picture ([`Picture`]); the app ([`KitApp`]) binds the controls to the
//! parameters both ways, follows the theme, and wakes when a parameter or a metering slot moves.
//!
//! It reads and edits the device only through its `EditorContext`.

use zonus_device_sdk::{EditorContext, EditorFactory, EditorHandle, Parent};
use zonus_device_ui::parts::{Palette, bold_text_in};
use zonus_device_ui::theme::ThemeFollower;
use zonus_ui::taffy::prelude::{
    AlignItems, Display, FlexDirection, JustifyContent, LengthPercentage, Rect as TaffyRect,
    length, percent,
};
use zonus_ui::taffy::{Dimension, Size as TaffySize, Style};
use zonus_ui::{
    Button, Combo, ComboAction, Container, Knob, LayoutCtx, PaintCtx, Point, Size, Slider,
    TextLayout, ToggleAction, Ui, ValueAction, ValueRange, Widget, WidgetCtx, WidgetId, WindowKey,
    tokens,
};
use zonus_ui_baseview::EditorApp;

use crate::knob_panel::{apply_action, knob_for, open_editor};

const TOP_H: f32 = 24.0;
/// The controls row between the picture and the knobs (C++ 22 px).
const CONTROLS_H: f32 = 22.0;
/// The widest a knob's cell grows (C++ `parts::maxKnobCell`).
const MAX_CELL: f32 = 104.0;

/// A control of the top row.
#[derive(Clone, Copy, Debug)]
pub enum TopItem {
    /// A list choosing parameter `index`'s value, `width` px, its first label the parameter's
    /// minimum (0 for a choice; the surround panner's Inputs counts from 1).
    Combo {
        index: usize,
        labels: &'static [&'static str],
        width: f32,
        tooltip: &'static str,
    },
    /// A button that latches parameter `index` on and off (C++ `TextButton` toggling).
    Switch {
        index: usize,
        label: &'static str,
        width: f32,
        tooltip: &'static str,
    },
    /// Room for a line of text the device's hook writes ([`KitApp::set_readout`]), the rest of
    /// the row.
    Readout,
    /// A button that does something rather than hold a value (the tone match's MATCH, CLEAR and
    /// FORGET): a press is kept for the device's hook ([`KitApp::take_pressed`]) under `id`.
    Action {
        id: u32,
        label: &'static str,
        width: f32,
        tooltip: &'static str,
    },
    /// A level bar of metering slot `slot` (a linear peak, -60 to 0 dB across), its caption under
    /// it: the vocoder's MODULATOR. At most `width` px, at least 70, in what the row has left.
    Meter {
        slot: usize,
        caption: &'static str,
        width: f32,
    },
    /// A horizontal slider bound to parameter `index`, taking what the row has left (the loudness
    /// meter's TARGET).
    Slider { index: usize, tooltip: &'static str },
    /// Parameter `index`'s value as text, `width` px, kept up to date (a C++ slider's text box).
    Value {
        index: usize,
        width: f32,
        format: fn(f64) -> String,
    },
    /// A caption, `width` px (the loudness meter's "Target").
    Label { text: &'static str, width: f32 },
    /// Space between controls.
    Gap(f32),
}

/// A knob of the bottom row.
#[derive(Clone, Copy, Debug)]
pub struct KnobItem {
    pub index: usize,
    pub caption: &'static str,
    pub format: fn(f64) -> String,
    pub bipolar: bool,
}

impl KnobItem {
    /// An empty cell, so the knobs of two rows stand in the same columns (the cab's second
    /// microphone under its first, C++ `row2.removeFromLeft (cell * 2)`).
    pub const SPACER: KnobItem = KnobItem {
        index: usize::MAX,
        caption: "",
        format: |_| String::new(),
        bipolar: false,
    };
}

/// What a device's editor is made of.
pub struct Layout {
    pub size: (u32, u32),
    pub top: &'static [TopItem],
    /// A row of lists and switches between the picture and the knobs (the compressor's SC EXT and
    /// SC LISTEN, the limiter's look-ahead and LINK); none when empty.
    pub controls: &'static [TopItem],
    /// Whether that row sits at the right (the compressor's) or the left (the limiter's).
    pub controls_right: bool,
    pub knobs: &'static [KnobItem],
    /// Rows of knobs above that one, top first (the vocoder's and the formant's one, the plex
    /// delay's two); none when empty.
    pub upper_knobs: &'static [&'static [KnobItem]],
    /// How far a knob sits in from each side of its cell (C++ `reduced (4, 0)` or `(3, 0)`).
    pub knob_inset: f32,
    /// The window's margin (C++ `getLocalBounds().reduced (10)`, the bit crusher's 8).
    pub margin: f32,
    /// The metering slots the picture reads; a move in any wakes the window.
    pub meters: usize,
}

/// A device's picture: drawn from the device's parameters and metering, refreshed on each update.
pub trait Picture: Widget + Sized + 'static {
    fn new(device: &EditorContext) -> Self;
    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext);

    /// Whether it still moves with nothing new from the device (a meter falling back).
    fn busy(&self) -> bool {
        false
    }
}

/// What a picture's own gesture does to a parameter (a handle dragged on a curve): submitted as an
/// action, applied by the app as the host's gesture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PictureEdit {
    Begin(usize),
    Set(usize, f64),
    End(usize),
}

/// The editor, a `static` a device definition points at: its layout, its picture, and a hook run
/// after every update (what is enabled, what a read-out says).
pub struct KitEditor<P: Picture> {
    pub layout: &'static Layout,
    pub hook: Option<fn(&mut KitApp<P>, &mut Ui)>,
}

impl<P: Picture> EditorFactory for KitEditor<P> {
    fn size(&self) -> (u32, u32) {
        self.layout.size
    }

    fn open(
        &self,
        context: EditorContext,
        parent: Parent,
        size: (u32, u32),
    ) -> Result<Box<dyn EditorHandle>, String> {
        let (layout, hook) = (self.layout, self.hook);
        open_editor(parent, size, move || {
            KitApp::<P>::new(context, layout, hook)
        })
    }
}

/// A parameter's value shown as text: the widget, the parameter, its read-out.
type ValueText = (WidgetId, usize, fn(f64) -> String);

/// A control bound to a parameter: the widget, the parameter, the value last shown or sent.
#[derive(Clone, Copy, Debug)]
pub struct Bound {
    pub id: WidgetId,
    pub index: usize,
    pub shown: f64,
}

/// The widgets a test drives.
#[derive(Clone, Debug)]
pub struct Probe {
    pub top: Vec<WidgetId>,
    pub knobs: Vec<WidgetId>,
    pub picture: WidgetId,
    pub readout: Option<WidgetId>,
}

pub struct KitApp<P: Picture> {
    pub context: EditorContext,
    layout: &'static Layout,
    hook: Option<fn(&mut KitApp<P>, &mut Ui)>,
    theme: ThemeFollower,
    pub combos: Vec<Bound>,
    pub switches: Vec<Bound>,
    pub knobs: Vec<Bound>,
    pub sliders: Vec<Bound>,
    values: Vec<ValueText>,
    top_ids: Vec<WidgetId>,
    picture: Option<WidgetId>,
    readout: Option<WidgetId>,
    actions: Vec<(WidgetId, u32)>,
    pressed: Vec<u32>,
    bars: Vec<(WidgetId, usize)>,
    meters: Vec<f32>,
    picture_busy: bool,
    _marker: std::marker::PhantomData<P>,
}

impl<P: Picture> KitApp<P> {
    pub fn new(
        context: EditorContext,
        layout: &'static Layout,
        hook: Option<fn(&mut KitApp<P>, &mut Ui)>,
    ) -> Self {
        Self {
            context,
            layout,
            hook,
            theme: ThemeFollower::new(),
            combos: Vec::new(),
            switches: Vec::new(),
            knobs: Vec::new(),
            sliders: Vec::new(),
            values: Vec::new(),
            top_ids: Vec::new(),
            picture: None,
            readout: None,
            actions: Vec::new(),
            pressed: Vec::new(),
            bars: Vec::new(),
            meters: vec![0.0; layout.meters],
            picture_busy: false,
            _marker: std::marker::PhantomData,
        }
    }

    pub fn probe(&self) -> Option<Probe> {
        Some(Probe {
            top: self.top_ids.clone(),
            knobs: self.knobs.iter().map(|k| k.id).collect(),
            picture: self.picture?,
            readout: self.readout,
        })
    }

    /// The knob for parameter `index`, when the row has one.
    pub fn knob_of(&self, index: usize) -> Option<WidgetId> {
        self.knobs.iter().find(|k| k.index == index).map(|k| k.id)
    }

    /// The action buttons pressed since the last call, by their `TopItem::Action` id.
    pub fn take_pressed(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.pressed)
    }

    /// The action button `id`'s widget.
    pub fn action_of(&self, id: u32) -> Option<WidgetId> {
        self.actions.iter().find(|(_, a)| *a == id).map(|(w, _)| *w)
    }

    pub fn combo_of(&self, index: usize) -> Option<WidgetId> {
        self.combos.iter().find(|k| k.index == index).map(|k| k.id)
    }

    /// What the top row's read-out says.
    pub fn set_readout(&self, ui: &mut Ui, text: &str, alert: bool) {
        if let Some(id) = self.readout {
            ui.with_widget::<Readout, _>(id, |r, ctx| r.set(ctx, text, alert));
        }
    }

    fn meters_now(&self) -> Vec<f32> {
        (0..self.layout.meters)
            .map(|i| self.context.meter(i))
            .collect()
    }

    fn moved(&self) -> bool {
        self.combos
            .iter()
            .chain(&self.switches)
            .chain(&self.knobs)
            .chain(&self.sliders)
            .any(|b| self.context.value(b.index) != b.shown)
    }

    fn sync_controls(&mut self, ui: &mut Ui) {
        for k in &mut self.knobs {
            let now = self.context.value(k.index);
            if now != k.shown {
                ui.with_widget::<Knob, _>(k.id, |w, ctx| w.set_value(ctx, now));
                k.shown = now;
            }
        }
        for c in &mut self.combos {
            let now = self.context.value(c.index);
            if now != c.shown {
                let i = (now - self.context.params()[c.index].min).round().max(0.0) as usize;
                ui.with_widget::<Combo, _>(c.id, |w, ctx| w.set_selected(ctx, i));
                c.shown = now;
            }
        }
        for k in &mut self.sliders {
            let now = self.context.value(k.index);
            if now != k.shown {
                ui.with_widget::<Slider, _>(k.id, |w, ctx| w.set_value(ctx, now));
                k.shown = now;
            }
        }
        for (id, index, format) in &self.values {
            let text = format(self.context.value(*index));
            ui.with_widget::<Readout, _>(*id, |r, ctx| r.set(ctx, &text, false));
        }
        for s in &mut self.switches {
            let now = self.context.value(s.index);
            if now != s.shown {
                ui.with_widget::<Button, _>(s.id, |w, ctx| w.set_on(ctx, now >= 0.5));
                s.shown = now;
            }
        }
    }

    fn refresh(&mut self, ui: &mut Ui) {
        self.meters = self.meters_now();
        for (id, slot) in &self.bars {
            let v = self.context.meter(*slot);
            ui.with_widget::<LevelBar, _>(*id, |b, ctx| b.set(ctx, v));
        }
        if let Some(id) = self.picture {
            let context = &self.context;
            ui.with_widget::<P, _>(id, |p, ctx| p.refresh(ctx, context));
        }
        if let Some(hook) = self.hook {
            hook(self, ui);
        }
        // After the hook, which may have set the picture going (the IR player's dialog opened
        // from its LOAD... press).
        if let Some(id) = self.picture {
            self.picture_busy = ui.widget::<P>(id).is_some_and(Picture::busy);
        }
    }

    /// A row of lists, switches, gaps and a read-out (the controls row's height when `controls`),
    /// at the right when `right`.
    fn add_row(
        &mut self,
        ui: &mut Ui,
        root: WidgetId,
        items: &'static [TopItem],
        controls: bool,
        right: bool,
    ) {
        let height = if controls { CONTROLS_H } else { TOP_H };
        let Some(row) = ui.add_child_styled(
            root,
            Container::new(),
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                justify_content: if right {
                    JustifyContent::FLEX_END
                } else {
                    JustifyContent::FLEX_START
                },
                ..fixed(None, height)
            },
        ) else {
            return;
        };
        for item in items {
            match *item {
                TopItem::Combo {
                    index,
                    labels,
                    width,
                    tooltip,
                } => {
                    let shown = self.context.value(index);
                    let first = self.context.params()[index].min;
                    let combo = Combo::new(labels, (shown - first).round().max(0.0) as usize)
                        .with_tooltip(tooltip)
                        .with_label(self.context.params()[index].name);
                    if let Some(id) = ui.add_child_styled(row, combo, fixed(Some(width), height)) {
                        self.combos.push(Bound { id, index, shown });
                        self.top_ids.push(id);
                    }
                }
                TopItem::Switch {
                    index,
                    label,
                    width,
                    tooltip,
                } => {
                    let shown = self.context.value(index);
                    let button = Button::new(label)
                        .latching(shown >= 0.5)
                        .on_token("zonus.marker")
                        .with_tooltip(tooltip);
                    if let Some(id) = ui.add_child_styled(row, button, fixed(Some(width), height)) {
                        self.switches.push(Bound { id, index, shown });
                        self.top_ids.push(id);
                    }
                }
                TopItem::Action {
                    id,
                    label,
                    width,
                    tooltip,
                } => {
                    let button = Button::new(label).with_tooltip(tooltip);
                    if let Some(w) = ui.add_child_styled(row, button, fixed(Some(width), height)) {
                        self.actions.push((w, id));
                        self.top_ids.push(w);
                    }
                }
                TopItem::Meter {
                    slot,
                    caption,
                    width,
                } => {
                    let style = Style {
                        flex_grow: 1.0,
                        min_size: TaffySize {
                            width: length(70.0),
                            height: length(height),
                        },
                        max_size: TaffySize {
                            width: length(width),
                            height: length(height),
                        },
                        ..fixed(Some(width), height)
                    };
                    if let Some(w) = ui.add_child_styled(row, LevelBar::new(caption), style) {
                        self.bars.push((w, slot));
                    }
                }
                TopItem::Readout => {
                    self.readout = ui.add_child_styled(
                        row,
                        Readout::default(),
                        Style {
                            flex_grow: 1.0,
                            size: TaffySize {
                                width: Dimension::auto(),
                                height: length(height),
                            },
                            ..Style::DEFAULT
                        },
                    );
                }
                TopItem::Slider { index, tooltip } => {
                    let p = self.context.params()[index];
                    let shown = self.context.value(index);
                    let range = ValueRange::new(p.min, p.max, p.default);
                    let slider = Slider::horizontal(p.name, range, shown).with_tooltip(tooltip);
                    let style = Style {
                        flex_grow: 1.0,
                        size: TaffySize {
                            width: Dimension::auto(),
                            height: length(height),
                        },
                        ..Style::DEFAULT
                    };
                    if let Some(id) = ui.add_child_styled(row, slider, style) {
                        self.sliders.push(Bound { id, index, shown });
                        self.top_ids.push(id);
                    }
                }
                TopItem::Value {
                    index,
                    width,
                    format,
                } => {
                    let mut value = Readout::default();
                    value.text = format(self.context.value(index));
                    if let Some(id) = ui.add_child_styled(row, value, fixed(Some(width), height)) {
                        self.values.push((id, index, format));
                    }
                }
                TopItem::Label { text, width } => {
                    let label = Caption { text, layout: None };
                    ui.add_child_styled(row, label, fixed(Some(width), height));
                }
                TopItem::Gap(w) => {
                    ui.add_child_styled(row, Container::new(), fixed(Some(w), height));
                }
            }
        }
    }

    /// A row of knobs, each in a cell of at most `MAX_CELL`, centred on what it uses; `below` px of
    /// room under it.
    fn add_knobs(
        &mut self,
        ui: &mut Ui,
        root: WidgetId,
        size: Size,
        items: &'static [KnobItem],
        below: f32,
    ) {
        let count = items.len().max(1) as f32;
        let cell = MAX_CELL
            .min((size.w - 2.0 * self.layout.margin) / count)
            .floor();
        let Some(row) = ui.add_child_styled(
            root,
            Container::new(),
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::FLEX_START,
                flex_shrink: 0.0,
                margin: TaffyRect {
                    left: length(0.0),
                    right: length(0.0),
                    top: length(0.0),
                    bottom: length(below),
                },
                ..Style::DEFAULT
            },
        ) else {
            return;
        };
        let inset = self.layout.knob_inset;
        for item in items {
            if item.index == usize::MAX {
                ui.add_child_styled(row, Container::new(), fixed(Some(cell), 1.0));
                continue;
            }
            let mut knob =
                knob_for(&self.context, item.index, item.caption).with_format(item.format);
            if item.bipolar {
                knob = knob.bipolar();
            }
            let style = Style {
                size: TaffySize {
                    width: length(cell - 2.0 * inset),
                    height: Dimension::auto(),
                },
                margin: TaffyRect {
                    left: length(inset),
                    right: length(inset),
                    top: length(0.0),
                    bottom: length(0.0),
                },
                ..Style::DEFAULT
            };
            if let Some(id) = ui.add_child_styled(row, knob, style) {
                self.knobs.push(Bound {
                    id,
                    index: item.index,
                    shown: self.context.value(item.index),
                });
            }
        }
    }

    /// Sets parameter `index` to `value` as one gesture.
    fn write(&self, index: usize, value: f64) {
        self.context.begin(index);
        self.context.set(index, value);
        self.context.end(index);
    }
}

fn fixed(width: Option<f32>, height: f32) -> Style {
    Style {
        size: TaffySize {
            width: width.map_or(percent(1.0), length),
            height: length(height),
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

impl<P: Picture> EditorApp for KitApp<P> {
    fn build(&mut self, ui: &mut Ui, size: Size, scale: f32) -> WindowKey {
        self.theme.apply(ui, &self.context);
        let key = ui.add_window(Container::with_background(tokens::PANEL), size, scale);
        let root = ui.root(key).expect("the window just added");
        ui.set_style(
            root,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                gap: TaffySize {
                    width: length(0.0),
                    height: length(6.0),
                },
                padding: TaffyRect::<LengthPercentage> {
                    left: length(self.layout.margin),
                    right: length(self.layout.margin),
                    top: length(self.layout.margin),
                    bottom: length(self.layout.margin),
                },
                size: TaffySize {
                    width: percent(1.0),
                    height: percent(1.0),
                },
                ..Style::DEFAULT
            },
        );

        if !self.layout.top.is_empty() {
            self.add_row(ui, root, self.layout.top, false, false);
        }

        let picture = P::new(&self.context);
        self.picture = ui.add_child_styled(
            root,
            picture,
            Style {
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_size: TaffySize {
                    width: length(0.0),
                    height: length(30.0),
                },
                margin: TaffyRect {
                    left: length(0.0),
                    right: length(0.0),
                    top: length(0.0),
                    bottom: length(2.0),
                },
                ..Style::DEFAULT
            },
        );

        if !self.layout.controls.is_empty() {
            self.add_row(
                ui,
                root,
                self.layout.controls,
                true,
                self.layout.controls_right,
            );
        }

        for row in self.layout.upper_knobs {
            self.add_knobs(ui, root, size, row, 6.0);
        }
        self.add_knobs(ui, root, size, self.layout.knobs, 0.0);
        self.refresh(ui);
        key
    }

    fn update(&mut self, ui: &mut Ui, _: WindowKey) {
        self.theme.apply(ui, &self.context);
        for action in ui.take_actions() {
            let source = action.source;
            if let Some(n) = self.knobs.iter().position(|k| k.id == source) {
                if let Some(a) = action.get::<ValueAction>() {
                    let index = self.knobs[n].index;
                    apply_action(&self.context, index, a);
                    self.knobs[n].shown = self.context.value(index);
                }
            } else if let Some(n) = self.sliders.iter().position(|k| k.id == source) {
                if let Some(a) = action.get::<ValueAction>() {
                    let index = self.sliders[n].index;
                    apply_action(&self.context, index, a);
                    self.sliders[n].shown = self.context.value(index);
                }
            } else if let Some(n) = self.combos.iter().position(|c| c.id == source) {
                if let Some(ComboAction::Selected(i)) = action.get::<ComboAction>() {
                    let index = self.combos[n].index;
                    let first = self.context.params()[index].min;
                    self.write(index, first + *i as f64);
                    self.combos[n].shown = self.context.value(index);
                }
            } else if Some(source) == self.picture
                && let Some(e) = action.get::<PictureEdit>()
            {
                match *e {
                    PictureEdit::Begin(i) => self.context.begin(i),
                    PictureEdit::Set(i, v) => self.context.set(i, v),
                    PictureEdit::End(i) => self.context.end(i),
                }
            } else if let Some((_, id)) = self.actions.iter().find(|(w, _)| *w == source) {
                if action.get::<zonus_ui::ButtonAction>().is_some() {
                    self.pressed.push(*id);
                }
            } else if let Some(n) = self.switches.iter().position(|s| s.id == source)
                && let Some(ToggleAction::Changed(on)) = action.get::<ToggleAction>()
            {
                let index = self.switches[n].index;
                self.write(index, if *on { 1.0 } else { 0.0 });
                self.switches[n].shown = self.context.value(index);
            }
        }
        self.sync_controls(ui);
        self.refresh(ui);
    }

    fn poll(&mut self) -> bool {
        self.moved()
            || self.meters_now() != self.meters
            || self.picture_busy
            || self.theme.due(&self.context)
    }
}

/// A line of text at the right of the top row, bright, or in the marker's colour as a warning
/// (C++: the tremolo's rate, or "no host tempo").
#[derive(Default)]
pub struct Readout {
    text: String,
    alert: bool,
    layout: Option<TextLayout>,
}

impl Readout {
    pub fn set(&mut self, ctx: &mut WidgetCtx, text: &str, alert: bool) {
        if text != self.text || alert != self.alert {
            self.text = text.to_owned();
            self.alert = alert;
            ctx.request_layout();
            ctx.request_paint();
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn alert(&self) -> bool {
        self.alert
    }
}

impl Widget for Readout {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        let colour = if self.alert { pal.marker } else { pal.text };
        self.layout = Some(bold_text_in(ctx, &self.text, 11.0, colour));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let size = ctx.size();
        if let Some(t) = &self.layout {
            let at = Point::new(
                (size.w - t.width()).round(),
                ((size.h - t.height()) / 2.0).round(),
            );
            ctx.text(t, at);
        }
    }
}

/// A caption in the controls row, left and dimmed (C++: a painted label beside a control).
pub struct Caption {
    text: &'static str,
    layout: Option<TextLayout>,
}

impl Widget for Caption {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.layout = Some(zonus_device_ui::parts::text_in(
            ctx,
            self.text,
            11.0,
            pal.text_dim,
        ));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let size = ctx.size();
        if let Some(t) = &self.layout {
            ctx.text(t, Point::new(0.0, ((size.h - t.height()) / 2.0).round()));
        }
    }
}

/// A horizontal level bar over its caption (C++: the vocoder's modulator meter): a linear peak,
/// -60 dB at the left and 0 dB at the right.
pub struct LevelBar {
    caption: &'static str,
    level: f32,
    text: Option<TextLayout>,
}

impl LevelBar {
    pub fn new(caption: &'static str) -> Self {
        Self {
            caption,
            level: 0.0,
            text: None,
        }
    }

    pub fn set(&mut self, ctx: &mut WidgetCtx, level: f32) {
        if level != self.level {
            let lit = |v: f32| v > 0.001;
            if lit(level) != lit(self.level) {
                ctx.request_layout();
            }
            self.level = level;
            ctx.request_paint();
        }
    }

    pub fn level(&self) -> f32 {
        self.level
    }

    fn fraction(&self) -> f32 {
        ((crate::compressor::gain_to_db(self.level, -60.0) + 60.0) / 60.0).clamp(0.0, 1.0)
    }
}

impl Widget for LevelBar {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        let colour = if self.fraction() > 0.0 {
            pal.text_dim
        } else {
            pal.text_dim.with_alpha(150)
        };
        self.text = Some(bold_text_in(ctx, self.caption, 8.5, colour));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let bar = zonus_ui::Rect::new(0.0, 2.0, size.w, (size.h - 14.0).max(4.0));
        ctx.fill(bar, pal.well);
        let t = self.fraction();
        if t > 0.0 {
            ctx.fill(
                zonus_ui::Rect::new(1.0, bar.y + 1.0, (t * (bar.w - 2.0)).round(), bar.h - 2.0),
                pal.play,
            );
        }
        ctx.stroke(
            bar,
            0.0,
            zonus_ui::Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        if let Some(t) = &self.text {
            ctx.text(t, Point::new(0.0, bar.y + bar.h + 1.0));
        }
    }
}

/// A percentage of 0..1, rounded (the C++ read-outs' `roundToInt (v * 100) + "%"`).
pub fn percent_of(v: f64) -> String {
    format!("{}%", (v * 100.0).round())
}

/// A rate with two decimals.
pub fn hertz_2(v: f64) -> String {
    format!("{v:.2} Hz")
}
