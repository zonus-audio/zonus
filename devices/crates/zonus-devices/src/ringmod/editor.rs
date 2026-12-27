//! The ring modulator's editor (C++ `RingModView`): what the device does to the spectrum, and the
//! carrier that does it.
//!
//! Everything the device is happens in the spectrum: a 440 Hz partial against a 100 Hz carrier
//! leaves as 340 and 540, which no waveform shows and input against output shows at once. So the
//! plot is the input's spectrum filled and the output's over it, with the carrier's frequency
//! marked (every output partial is an input partial plus or minus it). Under it a strip draws the
//! carrier's shape from [`super::carrier`], the function the audio runs, with a marker riding its
//! phase; then the carrier list and four knobs.
//!
//! It reads and edits the device only through its `EditorContext`.

use std::time::Instant;

use zonus_device_sdk::{
    EditorContext, EditorFactory, EditorHandle, InputWatch, OUTPUT_FRAMES, OutputWatch, Parent,
};
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_device_ui::spectrum::{Analyser, FLOOR_DB, LogAxis};
use zonus_device_ui::theme::ThemeFollower;
use zonus_ui::taffy::prelude::{
    AlignItems, Display, FlexDirection, JustifyContent, LengthPercentage, Rect as TaffyRect,
    length, percent,
};
use zonus_ui::taffy::{Size as TaffySize, Style};
use zonus_ui::{
    Border, Combo, ComboAction, Container, Knob, LayoutCtx, PaintCtx, Point, Rect, Size,
    TextLayout, Ui, ValueAction, Widget, WidgetCtx, WidgetId, WindowKey, tokens,
};
use zonus_ui_baseview::EditorApp;

use super::{DEPTH, FREQ, MAX_HZ, MIN_HZ, MIX, PHASE_SLOT, SHAPE, SHAPES, SPREAD, Shape, carrier};
use crate::knob_panel::{apply_action, knob_for, open_editor};

pub const WIDTH: u32 = 640;
pub const HEIGHT: u32 = 320;
const MARGIN: f32 = 10.0;
/// The carrier strip's height.
const CARRIER_H: f32 = 52.0;
/// A knob's cell across the row (C++ `parts::maxKnobCell`), the knob 4 px in from each side.
const KNOB_CELL: f32 = 104.0;

const AXIS: LogAxis = LogAxis::new(30.0, 18_000.0);
const SPEC_TOP_DB: f32 = 0.0;
const SPEC_FLOOR_DB: f32 = -84.0;
const GRID_HZ: [f32; 3] = [100.0, 1000.0, 10_000.0];
/// How fast the spectrum falls: 1.5 dB an update at the C++ editor's 30 updates a second.
const FALL_DB_PER_SECOND: f32 = 45.0;
/// Two cycles of the carrier across its strip.
const CYCLES: f32 = 2.0;

/// A frequency as the editor writes it.
pub fn hz_label(hz: f64) -> String {
    if hz >= 10_000.0 {
        format!("{} kHz", (hz / 1000.0).round())
    } else if hz >= 1000.0 {
        format!("{:.2} kHz", hz / 1000.0)
    } else if hz >= 10.0 {
        format!("{} Hz", hz.round())
    } else {
        format!("{hz:.1} Hz")
    }
}

/// Depth named for its two ends, which are two effects: "50%" would not say which one plays.
pub fn depth_label(v: f64) -> String {
    if v > 0.98 {
        "ring".into()
    } else if v < 0.02 {
        "off".into()
    } else {
        format!("{}% (AM)", (v * 100.0).round())
    }
}

/// Width as the carrier's phase offset between the channels.
pub fn width_label(v: f64) -> String {
    if v < 0.02 {
        "mono".into()
    } else {
        format!("{}°", (v * 180.0).round())
    }
}

pub fn percent_label(v: f64) -> String {
    format!("{}%", (v * 100.0).round())
}

/// A knob of the row: its parameter, its caption, its read-out.
type KnobRow = (usize, &'static str, fn(f64) -> String);

/// The editor, a `static` the device definition points at.
pub struct RingModEditor;

pub static EDITOR: RingModEditor = RingModEditor;

impl EditorFactory for RingModEditor {
    fn size(&self) -> (u32, u32) {
        (WIDTH, HEIGHT)
    }

    fn open(
        &self,
        context: EditorContext,
        parent: Parent,
        size: (u32, u32),
    ) -> Result<Box<dyn EditorHandle>, String> {
        open_editor(parent, size, move || RingModApp::new(context))
    }
}

// --- the spectrum ----------------------------------------------------------------------------------

/// The input's spectrum filled, the output's over it, the carrier's frequency marked.
pub struct SpectrumPlot {
    input: Analyser,
    output: Analyser,
    rate: f64,
    carrier_hz: f32,
    grid: Vec<TextLayout>,
    title: Option<TextLayout>,
}

impl Default for SpectrumPlot {
    fn default() -> Self {
        Self {
            input: Analyser::new(),
            output: Analyser::new(),
            rate: 48_000.0,
            carrier_hz: 220.0,
            grid: Vec::new(),
            title: None,
        }
    }
}

impl SpectrumPlot {
    /// The newest input and output frames, folded into the two curves.
    pub fn feed(
        &mut self,
        ctx: &mut WidgetCtx,
        input: &[f32],
        output: &[f32],
        rate: f64,
        fall_db: f32,
    ) {
        self.input.update_falling(input, fall_db);
        self.output.update_falling(output, fall_db);
        self.rate = rate;
        ctx.request_paint();
    }

    pub fn set_carrier(&mut self, ctx: &mut WidgetCtx, hz: f32) {
        if hz != self.carrier_hz {
            self.carrier_hz = hz;
            ctx.request_paint();
        }
    }

    /// The two curves' levels at `hz`, dBFS: (input, output).
    pub fn levels_at(&self, hz: f32) -> (f32, f32) {
        (
            self.input.level_db_at(hz, self.rate),
            self.output.level_db_at(hz, self.rate),
        )
    }

    pub fn carrier_hz(&self) -> f32 {
        self.carrier_hz
    }

    fn y_for_db(db: f32, top: f32, bottom: f32) -> f32 {
        top + ((SPEC_TOP_DB - db) / (SPEC_TOP_DB - SPEC_FLOOR_DB)).clamp(0.0, 1.0) * (bottom - top)
    }
}

impl Widget for SpectrumPlot {
    /// Laid-out text carries its colour: a new theme lays it out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.grid = GRID_HZ
            .iter()
            .map(|hz| text_in(ctx, &hz_label(f64::from(*hz)), 10.0, pal.text_dim))
            .collect();
        self.title = Some(bold_text_in(ctx, "in / out", 10.0, pal.text_dim));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let plot = ctx.bounds();
        ctx.fill(plot, pal.well);
        let (top, bottom) = (0.0, size.h);
        let x_for = |hz: f32| plot.x + AXIS.proportion(hz) * plot.w;
        for hz in GRID_HZ {
            let x = x_for(hz).round();
            ctx.fill(Rect::new(x, top, 1.0, size.h), pal.divider.with_alpha(128));
        }

        // One column a pixel: the input filled up from the bottom, the output as a line.
        let columns = size.w.max(1.0) as usize;
        let mut out = Vec::with_capacity(columns + 1);
        let faint = pal.faint.with_alpha(56);
        for px in 0..=columns {
            let t = px as f32 / size.w.max(1.0);
            let hz = AXIS.hz_at(t);
            let (i, o) = self.levels_at(hz);
            let x = plot.x + px as f32;
            let yi = Self::y_for_db(i, top, bottom);
            if i > FLOOR_DB && yi < bottom {
                ctx.fill(Rect::new(x, yi, 1.0, bottom - yi), faint);
            }
            out.push(Point::new(x, Self::y_for_db(o, top, bottom)));
        }
        ctx.polyline(&out, 1.4, pal.accent.with_alpha(230));

        if self.carrier_hz >= AXIS.lo {
            let x = x_for(self.carrier_hz).round();
            ctx.fill(Rect::new(x, top, 1.0, size.h), pal.marker.with_alpha(180));
        }

        ctx.stroke(
            plot,
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        for (hz, label) in GRID_HZ.iter().zip(&self.grid) {
            let x = x_for(*hz) - label.width() / 2.0;
            ctx.text(label, Point::new(x.round(), bottom - label.height() - 1.0));
        }
        if let Some(t) = &self.title {
            ctx.text(t, Point::new(6.0, 3.0));
        }
    }
}

// --- the carrier -------------------------------------------------------------------------------------

/// Two cycles of the carrier, drawn by the audio's own function, its phase marked, its frequency
/// named.
pub struct CarrierStrip {
    shape: Shape,
    hz: f64,
    phase: f32,
    caption: String,
    caption_layout: Option<TextLayout>,
}

impl Default for CarrierStrip {
    fn default() -> Self {
        Self {
            shape: Shape::Sine,
            hz: 220.0,
            phase: 0.0,
            caption: Self::caption_for(220.0),
            caption_layout: None,
        }
    }
}

impl CarrierStrip {
    fn caption_for(hz: f64) -> String {
        format!("CARRIER  {}", hz_label(hz))
    }

    pub fn set(&mut self, ctx: &mut WidgetCtx, shape: Shape, hz: f64) {
        if shape != self.shape {
            self.shape = shape;
            ctx.request_paint();
        }
        if hz != self.hz {
            self.hz = hz;
            let caption = Self::caption_for(hz);
            if caption != self.caption {
                self.caption = caption;
                ctx.request_layout();
            }
            ctx.request_paint();
        }
    }

    /// Where the marker rides; moved only when it moved enough to see.
    pub fn set_phase(&mut self, ctx: &mut WidgetCtx, phase: f32) {
        if (phase - self.phase).abs() > 0.004 {
            self.phase = phase;
            ctx.request_paint();
        }
    }

    pub fn shape(&self) -> Shape {
        self.shape
    }

    pub fn phase(&self) -> f32 {
        self.phase
    }

    pub fn caption(&self) -> &str {
        &self.caption
    }

    /// The wave as drawn across `width` pixels: the phase increment handed to the carrier is the
    /// drawn one, so the picture is band-limited exactly as much as the drawing needs.
    pub fn trace(shape: Shape, width: f32) -> Vec<f32> {
        let w = width.max(1.0);
        let inc = CYCLES / w;
        (0..=width.max(0.0) as usize)
            .map(|px| carrier(shape, px as f32 / w * CYCLES, inc))
            .collect()
    }
}

impl Widget for CarrierStrip {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.caption_layout = Some(bold_text_in(ctx, &self.caption, 10.0, pal.text_dim));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        ctx.fill(ctx.bounds(), pal.well);
        let (top, bottom) = (3.0, size.h - 3.0);
        let (mid, amp) = ((top + bottom) / 2.0, (bottom - top) / 2.0);
        let wave: Vec<Point> = Self::trace(self.shape, size.w)
            .iter()
            .enumerate()
            .map(|(px, v)| Point::new(px as f32, mid - v.clamp(-1.0, 1.0) * amp))
            .collect();
        ctx.polyline(&wave, 1.5, pal.play);
        let x = (self.phase / CYCLES * size.w).round();
        ctx.fill(
            Rect::new(x, top, 1.0, bottom - top),
            pal.marker.with_alpha(204),
        );
        ctx.stroke(
            ctx.bounds(),
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        if let Some(t) = &self.caption_layout {
            ctx.text(t, Point::new(5.0, 2.0));
        }
    }
}

// --- the window -------------------------------------------------------------------------------------

/// The widgets a test drives.
#[derive(Clone, Debug)]
pub struct Probe {
    pub shape: WidgetId,
    pub plot: WidgetId,
    pub carrier: WidgetId,
    /// FREQ, DEPTH, WIDTH, MIX.
    pub knobs: Vec<WidgetId>,
}

pub struct RingModApp {
    context: EditorContext,
    theme: ThemeFollower,
    /// The device copies its input and output for the spectrum while these live.
    _input: InputWatch,
    _output: OutputWatch,
    /// Per knob: the widget, its parameter, the value last shown or sent.
    knobs: Vec<(WidgetId, usize, f64)>,
    shape: Option<(WidgetId, f64)>,
    plot: Option<WidgetId>,
    carrier: Option<WidgetId>,
    /// The frames the input and output rings had when the spectrum was last drawn.
    seen: (u64, u64),
    analysed: Option<Instant>,
    in_frames: Vec<f32>,
    out_frames: Vec<f32>,
}

impl RingModApp {
    pub fn new(context: EditorContext) -> Self {
        Self {
            _input: context.watch_input(),
            _output: context.watch_output(),
            context,
            theme: ThemeFollower::new(),
            knobs: Vec::new(),
            shape: None,
            plot: None,
            carrier: None,
            seen: (0, 0),
            analysed: None,
            in_frames: vec![0.0; OUTPUT_FRAMES],
            out_frames: vec![0.0; OUTPUT_FRAMES],
        }
    }

    pub fn probe(&self) -> Option<Probe> {
        Some(Probe {
            shape: self.shape?.0,
            plot: self.plot?,
            carrier: self.carrier?,
            knobs: self.knobs.iter().map(|k| k.0).collect(),
        })
    }

    fn rings(&self) -> (u64, u64) {
        (self.context.input(&mut []), self.context.output(&mut []))
    }

    /// The parameters the window shows that are not what it last showed.
    fn moved(&self) -> bool {
        self.knobs
            .iter()
            .any(|(_, i, shown)| self.context.value(*i) != *shown)
            || self
                .shape
                .is_some_and(|(_, shown)| self.context.value(SHAPE) != shown)
    }

    /// The pictures from the parameters and the audio now.
    fn refresh(&mut self, ui: &mut Ui) {
        let hz = self
            .context
            .value(FREQ)
            .clamp(f64::from(MIN_HZ), f64::from(MAX_HZ));
        let shape = Shape::from_value(self.context.value(SHAPE));
        let phase = self.context.meter(PHASE_SLOT);
        if let Some(id) = self.carrier {
            ui.with_widget::<CarrierStrip, _>(id, |w, ctx| {
                w.set(ctx, shape, hz);
                w.set_phase(ctx, phase);
            });
        }
        let Some(plot) = self.plot else { return };
        ui.with_widget::<SpectrumPlot, _>(plot, |w, ctx| w.set_carrier(ctx, hz as f32));
        let rings = self.rings();
        if rings == self.seen {
            return;
        }
        self.seen = rings;
        self.context.input(&mut self.in_frames);
        self.context.output(&mut self.out_frames);
        let now = Instant::now();
        let elapsed = self
            .analysed
            .map_or(0.0, |t| now.duration_since(t).as_secs_f32().min(0.25));
        self.analysed = Some(now);
        let rate = self.context.sample_rate().unwrap_or(48_000.0);
        let (input, output) = (&self.in_frames, &self.out_frames);
        ui.with_widget::<SpectrumPlot, _>(plot, |w, ctx| {
            w.feed(ctx, input, output, rate, elapsed * FALL_DB_PER_SECOND)
        });
    }
}

fn column(gap: f32) -> Style {
    Style {
        display: Display::Flex,
        flex_direction: FlexDirection::Column,
        gap: TaffySize {
            width: length(0.0),
            height: length(gap),
        },
        padding: TaffyRect::<LengthPercentage> {
            left: length(MARGIN),
            right: length(MARGIN),
            top: length(MARGIN),
            bottom: length(MARGIN),
        },
        size: TaffySize {
            width: percent(1.0),
            height: percent(1.0),
        },
        ..Style::DEFAULT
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

impl EditorApp for RingModApp {
    fn build(&mut self, ui: &mut Ui, size: Size, scale: f32) -> WindowKey {
        self.theme.apply(ui, &self.context);
        let key = ui.add_window(Container::with_background(tokens::PANEL), size, scale);
        let root = ui.root(key).expect("the window just added");
        ui.set_style(root, column(6.0));

        // The carrier's shape, across the top.
        let top = ui.add_child_styled(
            root,
            Container::new(),
            Style {
                display: Display::Flex,
                ..fixed(None, 24.0)
            },
        );
        if let Some(top) = top {
            let shape = self.context.value(SHAPE);
            let combo = Combo::new(&SHAPES, shape.round().max(0.0) as usize)
                .with_tooltip(
                    "A sine puts two sidebands around every partial; a square or a saw put a fan \
                     of them, because the carrier itself has harmonics",
                )
                .with_label("Carrier");
            if let Some(id) = ui.add_child_styled(top, combo, fixed(Some(110.0), 24.0)) {
                self.shape = Some((id, shape));
            }
        }

        // The pictures take what the controls leave.
        self.plot = ui.add_child_styled(
            root,
            SpectrumPlot::default(),
            Style {
                flex_grow: 1.0,
                flex_shrink: 1.0,
                min_size: TaffySize {
                    width: length(0.0),
                    height: length(40.0),
                },
                ..Style::DEFAULT
            },
        );
        self.carrier = ui.add_child_styled(root, CarrierStrip::default(), fixed(None, CARRIER_H));

        let row = ui.add_child_styled(
            root,
            Container::new(),
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Row,
                justify_content: JustifyContent::CENTER,
                align_items: AlignItems::FLEX_START,
                margin: TaffyRect {
                    left: length(0.0),
                    right: length(0.0),
                    top: length(2.0),
                    bottom: length(0.0),
                },
                flex_shrink: 0.0,
                ..Style::DEFAULT
            },
        );
        let specs: [KnobRow; 4] = [
            (FREQ, "FREQ", hz_label),
            (DEPTH, "DEPTH", depth_label),
            (SPREAD, "WIDTH", width_label),
            (MIX, "MIX", percent_label),
        ];
        if let Some(row) = row {
            for (index, caption, format) in specs {
                let knob = knob_for(&self.context, index, caption).with_format(format);
                let style = Style {
                    size: TaffySize {
                        width: length(KNOB_CELL - 8.0),
                        height: zonus_ui::taffy::Dimension::auto(),
                    },
                    margin: TaffyRect {
                        left: length(4.0),
                        right: length(4.0),
                        top: length(0.0),
                        bottom: length(0.0),
                    },
                    ..Style::DEFAULT
                };
                if let Some(id) = ui.add_child_styled(row, knob, style) {
                    self.knobs.push((id, index, self.context.value(index)));
                }
            }
        }
        self.refresh(ui);
        key
    }

    fn update(&mut self, ui: &mut Ui, _: WindowKey) {
        self.theme.apply(ui, &self.context);
        for action in ui.take_actions() {
            let source = action.source;
            if let Some(n) = self.knobs.iter().position(|k| k.0 == source) {
                if let Some(a) = action.get::<ValueAction>() {
                    let index = self.knobs[n].1;
                    apply_action(&self.context, index, a);
                    self.knobs[n].2 = self.context.value(index);
                }
            } else if let Some(ComboAction::Selected(i)) = action.get::<ComboAction>()
                && let Some((id, shown)) = self.shape.as_mut()
                && *id == source
            {
                self.context.begin(SHAPE);
                self.context.set(SHAPE, *i as f64);
                self.context.end(SHAPE);
                *shown = self.context.value(SHAPE);
            }
        }
        // What moved elsewhere: the host's automation, a preset, a loaded state.
        for k in &mut self.knobs {
            let now = self.context.value(k.1);
            if now != k.2 {
                ui.with_widget::<Knob, _>(k.0, |w, ctx| w.set_value(ctx, now));
                k.2 = now;
            }
        }
        if let Some((id, shown)) = self.shape.as_mut() {
            let now = self.context.value(SHAPE);
            if now != *shown {
                let i = now.round().max(0.0) as usize;
                ui.with_widget::<Combo, _>(*id, |w, ctx| w.set_selected(ctx, i));
                *shown = now;
            }
        }
        self.refresh(ui);
    }

    /// The carrier's marker moves only while audio runs, which the rings already tell.
    fn poll(&mut self) -> bool {
        self.moved() || self.rings() != self.seen || self.theme.due(&self.context)
    }
}
