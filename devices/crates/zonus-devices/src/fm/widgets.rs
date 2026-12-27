//! The widgets FM Six's editor draws itself: the algorithm as a diagram, the envelope as a curve,
//! and the voice-mode switch. Each is data in, pixels out: the editor decides what to show, the
//! widget decides how, and a click comes back as an action.
//!
//! The colours come from the theme the editor wears (`Palette`).

use zonus_ui::{
    Border, Colour, EventCtx, Key, KeyEvent, LayoutCtx, NamedKey, PaintCtx, Point, PointerButton,
    PointerEvent, PointerKind, Rect, Size, TextLayout, TextStyle, Widget, WidgetCtx, WidgetState,
    tokens,
};

use super::core::{self, NUM_OPERATORS};

/// FM Six's colours, from the theme it wears (`zonus-device-ui::theme`): the toolkit's tokens for
/// the parts the knob shares (the well, the lit ring as the accent and the selection), the panel,
/// the rules and the text styles; and the two roles an operator plays, one hue each across the
/// window (a carrier is heard, a modulator shapes another operator's tone), darkened on a light
/// theme until they read on its panel.
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    /// The wells: plots, cards' bars, unlit lamps and tiles.
    pub well: Colour,
    pub panel: Colour,
    pub divider: Colour,
    pub text: Colour,
    pub text_dim: Colour,
    pub accent: Colour,
    /// What is lit or chosen: the accent, as the knob's lit ring.
    pub marker: Colour,
    pub carrier: Colour,
    pub modulator: Colour,
}

/// The roles' hues as the dark reference draws them.
const CARRIER_HUE: Colour = Colour::rgb(0xE8915A);
const MODULATOR_HUE: Colour = Colour::rgb(0x6EA8FF);

/// `hue` darkened or lightened, a step at a time, until it stands 3:1 off `ground` (a mark, not
/// text): a role colour that reads on a dark panel and on a light one alike.
pub fn legible(hue: Colour, ground: Colour) -> Colour {
    let dark_ground = zonus_ui::contrast_ratio(Colour::rgb(0x000000), ground)
        < zonus_ui::contrast_ratio(Colour::rgb(0xFFFFFF), ground);
    let mut c = hue;
    for _ in 0..12 {
        if zonus_ui::contrast_ratio(c, ground) >= zonus_ui::UI_MINIMUM {
            break;
        }
        c = if dark_ground {
            c.brighter(0.15)
        } else {
            c.darker(0.15)
        };
    }
    c
}

impl Palette {
    pub fn of(theme: &zonus_ui::Theme) -> Palette {
        let s = WidgetState::default();
        let panel = theme.colour(tokens::PANEL, s);
        let accent = theme.colour(tokens::KNOB_RING_LIT, s);
        Palette {
            well: theme.colour(tokens::KNOB_WELL, s),
            panel,
            divider: theme.colour(tokens::TABLE_RULE, s),
            text: theme.text(tokens::TEXT_BODY, s).colour,
            text_dim: theme.text(tokens::CONTROL_DETAIL, s).colour,
            accent,
            marker: accent,
            carrier: legible(CARRIER_HUE, panel),
            modulator: legible(MODULATOR_HUE, panel),
        }
    }

    pub fn role(&self, carrier: bool) -> Colour {
        if carrier {
            self.carrier
        } else {
            self.modulator
        }
    }

    /// Text on a fill of `fill`: the theme's text or the panel's colour, whichever reads.
    pub fn ink_on(&self, fill: Colour) -> Colour {
        zonus_ui::readable_ink(fill, self.panel, self.text)
    }
}

/// A text layout in the theme's body style, `size` px, in `colour`.
pub(super) fn text_in(ctx: &mut LayoutCtx, text: &str, size: f32, colour: Colour) -> TextLayout {
    let style = TextStyle {
        size,
        colour,
        ..ctx.theme().text(tokens::TEXT_BODY, WidgetState::default())
    };
    ctx.text_layout(text, &style, None)
}

fn centred(ctx: &mut PaintCtx, layout: &TextLayout, within: Rect) {
    let at = Point::new(
        (within.x + (within.w - layout.width()) / 2.0).round(),
        (within.y + (within.h - layout.height()) / 2.0).round(),
    );
    ctx.text(layout, at);
}

// --- the algorithm -------------------------------------------------------------------------------

/// The user chose operator `n` (0..6) in the diagram.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OperatorChosen(pub usize);

/// The algorithm as a diagram: boxes for the operators, lines for who modulates whom, filled boxes
/// for the carriers (what you hear), a loop on the feedback operator, the chosen operator outlined.
/// Drawn from `core::algorithm_layout`, the table the audio renders from, so it cannot disagree.
pub struct AlgorithmView {
    algorithm: i32,
    selected: usize,
    /// Per operator: whether it makes any sound at its level; a silent one is dimmed.
    audible: [bool; NUM_OPERATORS],
    title: Option<TextLayout>,
    digits: Vec<TextLayout>,
}

impl AlgorithmView {
    pub fn new(algorithm: i32, selected: usize, audible: [bool; NUM_OPERATORS]) -> Self {
        Self {
            algorithm,
            selected,
            audible,
            title: None,
            digits: Vec::new(),
        }
    }

    pub fn set(
        &mut self,
        ctx: &mut WidgetCtx,
        algorithm: i32,
        selected: usize,
        audible: [bool; NUM_OPERATORS],
    ) {
        if (algorithm, selected, audible) != (self.algorithm, self.selected, self.audible) {
            (self.algorithm, self.selected, self.audible) = (algorithm, selected, audible);
            ctx.request_layout();
            ctx.request_paint();
        }
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    /// Where operator `op`'s box lands in a diagram of `size`: one function for the drawing and the
    /// hit test, so a box is never somewhere it cannot be clicked.
    pub fn box_for(&self, op: usize, size: Size) -> Rect {
        let layout = core::algorithm_layout(self.algorithm);
        let columns = layout.iter().map(|p| p.column + 1).max().unwrap_or(1) as f32;
        let rows = layout.iter().map(|p| p.row + 1).max().unwrap_or(1) as f32;
        // Below the title, so a tall algorithm does not run into it.
        let plot = Rect::new(14.0, 24.0, size.w - 28.0, size.h - 32.0);
        let (cell_w, cell_h) = (plot.w / columns, plot.h / rows);
        let w = (cell_w - 10.0).min(56.0);
        let h = (cell_h - 10.0).min(34.0);
        let p = layout[op.min(NUM_OPERATORS - 1)];
        // Row 0 is the output row, drawn at the bottom: sound comes out of the bottom.
        Rect::new(
            plot.x + p.column as f32 * cell_w + (cell_w - w) * 0.5,
            plot.y + plot.h - (p.row + 1) as f32 * cell_h + (cell_h - h) * 0.5,
            w,
            h,
        )
    }
}

impl Widget for AlgorithmView {
    /// Laid-out text carries its colour: a new theme lays it out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    /// The arrows walk along the operators.
    fn on_key(&mut self, ctx: &mut EventCtx, e: &KeyEvent) {
        if !e.is_press() {
            return;
        }
        let next = match &e.key {
            Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown) => {
                (self.selected + 1) % NUM_OPERATORS
            }
            Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp) => {
                (self.selected + NUM_OPERATORS - 1) % NUM_OPERATORS
            }
            _ => return,
        };
        ctx.submit(OperatorChosen(next));
        ctx.set_handled();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.title = Some(text_in(
            ctx,
            &format!("ALGORITHM {}", self.algorithm),
            12.0,
            pal.text_dim,
        ));
        self.digits = (0..NUM_OPERATORS)
            .map(|op| {
                let colour = if self.audible[op] {
                    pal.text
                } else {
                    pal.text_dim.with_alpha(115)
                };
                text_in(ctx, &(op + 1).to_string(), 13.0, colour)
            })
            .collect();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        if e.kind != PointerKind::Down(PointerButton::Primary) {
            return;
        }
        let (p, size) = (ctx.local(e.pos), ctx.size());
        if let Some(op) = (0..NUM_OPERATORS).find(|op| self.box_for(*op, size).contains(p)) {
            ctx.submit(OperatorChosen(op));
            ctx.set_handled();
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        ctx.fill(ctx.bounds(), pal.panel);
        let a = core::algorithm(self.algorithm);
        let line = pal.text_dim.with_alpha(166);
        // The connections first, so a box is never drawn over by a line.
        for op in 0..NUM_OPERATORS {
            let to = self.box_for(op, size);
            for m in 0..NUM_OPERATORS {
                if a.modulators[op] & (1 << m) != 0 {
                    let from = self.box_for(m, size);
                    ctx.line(
                        Point::new(from.x + from.w / 2.0, from.y + from.h),
                        Point::new(to.x + to.w / 2.0, to.y),
                        1.4,
                        line,
                    );
                }
            }
        }
        // The feedback loop, drawn as the loop it is: out of the operator's right side and back into
        // its top; the one connection that is not between two boxes.
        {
            let b = self.box_for(a.feedback_op, size);
            let (p0, c, p2) = (
                Point::new(b.x + b.w, b.y + b.h / 2.0),
                Point::new(b.x + b.w + 16.0, b.y - 14.0),
                Point::new(b.x + b.w / 2.0, b.y - 2.0),
            );
            let points: Vec<Point> = (0..=12)
                .map(|i| {
                    let t = i as f32 / 12.0;
                    let u = 1.0 - t;
                    Point::new(
                        u * u * p0.x + 2.0 * u * t * c.x + t * t * p2.x,
                        u * u * p0.y + 2.0 * u * t * c.y + t * t * p2.y,
                    )
                })
                .collect();
            ctx.polyline(&points, 1.6, pal.marker);
        }
        for op in 0..NUM_OPERATORS {
            let b = self.box_for(op, size);
            let carrier = a.carriers & (1 << op) != 0;
            let selected = op == self.selected;
            // A carrier is filled and a modulator outlined, each in its role's colour: filled boxes are
            // what you hear.
            let role = pal.role(carrier);
            ctx.rounded(
                b,
                4.0,
                if carrier {
                    role.with_alpha(80)
                } else {
                    pal.well
                },
            );
            ctx.stroke(
                b,
                4.0,
                Border {
                    width: if selected { 2.4 } else { 1.2 },
                    colour: if selected {
                        pal.marker
                    } else {
                        role.with_alpha(170)
                    },
                },
            );
            if let Some(d) = self.digits.get(op) {
                centred(ctx, d, b);
            }
        }
        if let Some(t) = &self.title {
            ctx.text(t, Point::new(10.0, 6.0));
        }
    }
}

// --- the envelope --------------------------------------------------------------------------------

/// A point of the envelope was taken, moved or let go.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EnvelopeDrag {
    Begin(usize),
    /// Stage, and where the pointer is in the picture: `x` 0..1 left to right, `loud` 0..1 bottom to top.
    Move {
        stage: usize,
        x: f32,
        loud: f32,
    },
    End(usize),
}

/// How near, in pixels, a press must be to take a point.
const GRAB: f32 = 10.0;

/// An operator's envelope as a curve of loudness over time, with where the key comes up and four
/// points to drag: where each stage ends.
pub struct EnvelopeView {
    /// Attenuation per point, `0` loudest.
    trace: Vec<i32>,
    title: String,
    /// Where the key comes up, as a fraction of the picture.
    release_at: f32,
    /// The four stage points as fractions of the picture.
    handles: Vec<(f32, f32)>,
    dragging: Option<usize>,
    /// The point the keyboard moves.
    key_stage: usize,
    /// The other operators' envelopes, drawn faint behind this one, each in its role's colour
    /// (whether it is a carrier; the palette gives the colour).
    others: Vec<(Vec<i32>, bool)>,
    /// Whether this operator is a carrier: its curve is in its role's colour.
    carrier: bool,
    /// The stages in time and decibels, under the picture.
    summary: String,
    title_layout: Option<TextLayout>,
    key_up: Option<TextLayout>,
    summary_layout: Option<TextLayout>,
}

impl EnvelopeView {
    pub fn new(trace: Vec<i32>, title: String, release_at: f32) -> Self {
        Self {
            trace,
            title,
            release_at,
            handles: Vec::new(),
            dragging: None,
            key_stage: 0,
            others: Vec::new(),
            carrier: true,
            summary: String::new(),
            title_layout: None,
            key_up: None,
            summary_layout: None,
        }
    }

    /// What surrounds the curve: the other operators' envelopes, the curve's colour and the line of
    /// stage times and levels.
    pub fn set_context(
        &mut self,
        ctx: &mut WidgetCtx,
        others: Vec<(Vec<i32>, bool)>,
        carrier: bool,
        summary: String,
    ) {
        if others != self.others || carrier != self.carrier || summary != self.summary {
            self.others = others;
            self.carrier = carrier;
            self.summary = summary;
            ctx.request_layout();
            ctx.request_paint();
        }
    }

    /// The other operators' traces and the stage line, for a test.
    pub fn context(&self) -> (&[(Vec<i32>, bool)], &str) {
        (&self.others, &self.summary)
    }

    pub fn set(
        &mut self,
        ctx: &mut WidgetCtx,
        trace: Vec<i32>,
        title: String,
        handles: Vec<(f32, f32)>,
    ) {
        if trace != self.trace || title != self.title || handles != self.handles {
            self.trace = trace;
            self.title = title;
            self.handles = handles;
            ctx.request_layout();
            ctx.request_paint();
        }
    }

    /// The drawn trace and the four points, for a test.
    pub fn shown(&self) -> (&[i32], &[(f32, f32)]) {
        (&self.trace, &self.handles)
    }

    fn plot(size: Size) -> Rect {
        Rect::new(14.0, 20.0, size.w - 28.0, size.h - 40.0)
    }

    fn handle_at(&self, p: Point, size: Size) -> Option<usize> {
        let plot = Self::plot(size);
        self.handles.iter().position(|(x, loud)| {
            let c = Point::new(plot.x + plot.w * x, plot.y + plot.h * (1.0 - loud));
            (c.x - p.x).hypot(c.y - p.y) <= GRAB
        })
    }
}

impl Widget for EnvelopeView {
    /// Laid-out text carries its colour: a new theme lays it out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn accepts_focus(&self) -> bool {
        true
    }

    /// Left and right pick a point; up and down move it in level, shift with left and right in
    /// time. Each press is one drag of the point, so it is one undo step as a mouse drag is.
    fn on_key(&mut self, ctx: &mut EventCtx, e: &KeyEvent) {
        if !e.is_press() || self.handles.is_empty() {
            return;
        }
        const STEP: f32 = 0.02;
        let last = self.handles.len() - 1;
        self.key_stage = self.key_stage.min(last);
        let (x, loud) = self.handles[self.key_stage];
        let (dx, dl) = match (&e.key, e.modifiers.shift) {
            (Key::Named(NamedKey::ArrowRight), false) => {
                self.key_stage = (self.key_stage + 1).min(last);
                ctx.request_paint();
                ctx.set_handled();
                return;
            }
            (Key::Named(NamedKey::ArrowLeft), false) => {
                self.key_stage = self.key_stage.saturating_sub(1);
                ctx.request_paint();
                ctx.set_handled();
                return;
            }
            (Key::Named(NamedKey::ArrowRight), true) => (STEP, 0.0),
            (Key::Named(NamedKey::ArrowLeft), true) => (-STEP, 0.0),
            (Key::Named(NamedKey::ArrowUp), _) => (0.0, STEP),
            (Key::Named(NamedKey::ArrowDown), _) => (0.0, -STEP),
            _ => return,
        };
        let stage = self.key_stage;
        ctx.submit(EnvelopeDrag::Begin(stage));
        ctx.submit(EnvelopeDrag::Move {
            stage,
            x: x + dx,
            loud: (loud + dl).clamp(0.0, 1.0),
        });
        ctx.submit(EnvelopeDrag::End(stage));
        ctx.set_handled();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.title_layout = Some(text_in(ctx, &self.title, 12.0, pal.text_dim));
        self.key_up = Some(text_in(ctx, "key up", 12.0, pal.text_dim));
        self.summary_layout = Some(text_in(ctx, &self.summary, 11.0, pal.text_dim));
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        let plot = Self::plot(size);
        match e.kind {
            PointerKind::Down(PointerButton::Primary) => {
                if let Some(stage) = self.handle_at(p, size) {
                    self.dragging = Some(stage);
                    ctx.capture_pointer();
                    ctx.submit(EnvelopeDrag::Begin(stage));
                    ctx.set_handled();
                    ctx.request_paint();
                }
            }
            PointerKind::Move => {
                if let Some(stage) = self.dragging {
                    ctx.submit(EnvelopeDrag::Move {
                        stage,
                        x: (p.x - plot.x) / plot.w,
                        loud: (plot.y + plot.h - p.y) / plot.h,
                    });
                    ctx.set_handled();
                }
            }
            PointerKind::Up(PointerButton::Primary) => {
                if let Some(stage) = self.dragging.take() {
                    ctx.release_pointer();
                    ctx.submit(EnvelopeDrag::End(stage));
                    ctx.set_handled();
                    ctx.request_paint();
                }
            }
            _ => {}
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        ctx.fill(ctx.bounds(), pal.panel);
        if self.trace.len() > 1 {
            let plot = Self::plot(size);
            ctx.fill(Rect::new(plot.x, plot.y + plot.h, plot.w, 1.0), pal.divider);
            let release_x = plot.x + plot.w * self.release_at;
            ctx.fill(
                Rect::new(release_x.floor(), plot.y, 1.0, plot.h),
                pal.divider,
            );
            // Attenuation upwards is quieter, so the picture is flipped: height reads as loudness.
            let curve = |trace: &[i32]| -> Vec<Point> {
                let last = (trace.len().max(2) - 1) as f32;
                trace
                    .iter()
                    .enumerate()
                    .map(|(i, att)| {
                        let loud = 1.0 - *att as f32 / core::LOG_MAX as f32;
                        Point::new(
                            plot.x + plot.w * i as f32 / last,
                            plot.y + plot.h - plot.h * loud,
                        )
                    })
                    .collect()
            };
            for (trace, carrier) in &self.others {
                let colour = pal.role(*carrier);
                if trace.len() > 1 {
                    ctx.polyline(&curve(trace), 1.0, colour.with_alpha(85));
                }
            }
            ctx.polyline(&curve(&self.trace), 2.0, pal.role(self.carrier));
            if let Some(k) = &self.key_up {
                ctx.text(k, Point::new(release_x + 4.0, plot.y));
            }
            for (n, (x, loud)) in self.handles.iter().enumerate() {
                let c = Point::new(plot.x + plot.w * x, plot.y + plot.h * (1.0 - loud));
                let r = Rect::new(c.x - 4.5, c.y - 4.5, 9.0, 9.0);
                let lit = self.dragging == Some(n) || (ctx.has_focus() && n == self.key_stage);
                ctx.rounded(r, 4.5, if lit { pal.marker } else { pal.text });
                ctx.stroke(
                    r,
                    4.5,
                    Border {
                        width: 1.5,
                        colour: if lit { pal.text } else { pal.marker },
                    },
                );
            }
        }
        if let Some(t) = &self.title_layout {
            ctx.text(t, Point::new(10.0, 4.0));
        }
        if let Some(s) = &self.summary_layout {
            ctx.text(s, Point::new(10.0, size.h - s.height() - 3.0));
        }
        ctx.stroke(
            ctx.bounds(),
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
    }
}

// --- a choice among a few ------------------------------------------------------------------------

/// Segment `n` of a `Segments` was chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentChosen(pub usize);

/// A row of segments, one lit, under a caption: a choice among a few (a wave, a mode, a curve).
pub struct Segments {
    caption: &'static str,
    labels: &'static [&'static str],
    selected: usize,
    /// Greyed and deaf while off: a choice that does not apply says so (the harmoniser's SCALE in
    /// Fixed).
    enabled: bool,
    caption_layout: Option<TextLayout>,
    layouts: Vec<TextLayout>,
}

const CAPTION_H: f32 = 16.0;
/// What a disabled choice keeps of its colours (C++ `withMultipliedAlpha (0.45f)`).
const DISABLED_ALPHA: u8 = 115;

impl Segments {
    pub fn new(caption: &'static str, labels: &'static [&'static str], selected: usize) -> Self {
        Self {
            caption,
            labels,
            selected,
            enabled: true,
            caption_layout: None,
            layouts: Vec::new(),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, ctx: &mut WidgetCtx, enabled: bool) {
        if enabled != self.enabled {
            self.enabled = enabled;
            ctx.request_layout();
            ctx.request_paint();
        }
    }

    /// `c`, faded when the choice is off.
    fn shade(&self, c: Colour) -> Colour {
        if self.enabled {
            c
        } else {
            c.with_alpha(DISABLED_ALPHA)
        }
    }

    pub fn set(&mut self, ctx: &mut WidgetCtx, selected: usize) {
        if selected != self.selected {
            self.selected = selected;
            ctx.request_layout();
            ctx.request_paint();
        }
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The well the choices sit in: everything under the caption.
    fn well(&self, size: Size) -> Rect {
        let top = if self.caption.is_empty() {
            0.0
        } else {
            CAPTION_H
        };
        Rect::new(0.0, top, size.w, (size.h - top).max(1.0))
    }

    /// Choice `i` inside the well: 3 px in from its edge, 2 px apart.
    fn segment(&self, i: usize, size: Size) -> Rect {
        let (pad, gap) = (3.0, 2.0);
        let well = self.well(size);
        let n = self.labels.len().max(1) as f32;
        let w = ((well.w - 2.0 * pad - gap * (n - 1.0)) / n).max(1.0);
        Rect::new(
            well.x + pad + i as f32 * (w + gap),
            well.y + pad,
            w,
            (well.h - 2.0 * pad).max(1.0),
        )
    }
}

impl Widget for Segments {
    /// Laid-out text carries its colour: a new theme lays it out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn accepts_focus(&self) -> bool {
        self.enabled
    }

    /// The arrows step through the choices, stopping at either end.
    fn on_key(&mut self, ctx: &mut EventCtx, e: &KeyEvent) {
        if !e.is_press() || !self.enabled {
            return;
        }
        let last = self.labels.len().saturating_sub(1);
        let next = match &e.key {
            Key::Named(NamedKey::ArrowRight | NamedKey::ArrowDown) => (self.selected + 1).min(last),
            Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowUp) => self.selected.saturating_sub(1),
            Key::Named(NamedKey::Home) => 0,
            Key::Named(NamedKey::End) => last,
            _ => return,
        };
        ctx.set_handled();
        if next != self.selected {
            ctx.submit(SegmentChosen(next));
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.caption_layout = Some(text_in(ctx, self.caption, 12.0, self.shade(pal.text_dim)));
        self.layouts = self
            .labels
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let ink = if i == self.selected {
                    pal.ink_on(pal.accent)
                } else {
                    pal.text_dim
                };
                text_in(ctx, l, 12.0, self.shade(ink))
            })
            .collect();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        if e.kind != PointerKind::Down(PointerButton::Primary) || !self.enabled {
            return;
        }
        let (p, size) = (ctx.local(e.pos), ctx.size());
        if let Some(i) = (0..self.labels.len()).find(|i| self.segment(*i, size).contains(p)) {
            ctx.submit(SegmentChosen(i));
            ctx.set_handled();
        }
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        if let Some(c) = &self.caption_layout {
            let at = Point::new(((size.w - c.width()) / 2.0).round(), 0.0);
            ctx.text(c, at);
        }
        // After the component design: the choices in one well, the chosen one filled in the
        // knobs' blue.
        let n = self.labels.len();
        ctx.rounded(self.well(size), 4.0, pal.well);
        for i in 0..n {
            let r = self.segment(i, size);
            if i == self.selected {
                ctx.rounded(r, 3.0, self.shade(pal.accent));
            }
            if let Some(l) = self.layouts.get(i) {
                centred(ctx, l, r);
            }
        }
    }
}

// --- a curve to look at ----------------------------------------------------------------------------

/// A small graph of a function across its range: how key level scaling bends an operator along the
/// keyboard, how a velocity curve shapes the touch. Data in, pixels out.
pub struct CurveView {
    title: String,
    /// Samples left to right, 0..1 bottom to top.
    points: Vec<f32>,
    /// A guide line, 0..1, drawn dim (the level at no scaling).
    baseline: Option<f32>,
    title_layout: Option<TextLayout>,
}

impl CurveView {
    pub fn new(title: &str, points: Vec<f32>, baseline: Option<f32>) -> Self {
        Self {
            title: title.into(),
            points,
            baseline,
            title_layout: None,
        }
    }

    pub fn set(&mut self, ctx: &mut WidgetCtx, points: Vec<f32>) {
        if points != self.points {
            self.points = points;
            ctx.request_paint();
        }
    }
}

impl Widget for CurveView {
    /// Laid-out text carries its colour: a new theme lays it out again.
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.title_layout = Some(text_in(ctx, &self.title, 11.0, pal.text_dim));
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        ctx.fill(ctx.bounds(), pal.panel);
        let plot = Rect::new(6.0, 16.0, size.w - 12.0, size.h - 22.0);
        if let Some(b) = self.baseline {
            ctx.fill(
                Rect::new(plot.x, plot.y + plot.h * (1.0 - b), plot.w, 1.0),
                pal.divider,
            );
        }
        if self.points.len() > 1 {
            let last = (self.points.len() - 1) as f32;
            let pts: Vec<Point> = self
                .points
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    Point::new(
                        plot.x + plot.w * i as f32 / last,
                        plot.y + plot.h * (1.0 - v.clamp(0.0, 1.0)),
                    )
                })
                .collect();
            ctx.polyline(&pts, 1.5, pal.accent);
        }
        if let Some(t) = &self.title_layout {
            ctx.text(t, Point::new(6.0, 1.0));
        }
        ctx.stroke(
            ctx.bounds(),
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
    }
}
