//! The resonator's editor (C++ `ResonatorView`): the four peaks on a log-frequency axis, each
//! labelled with the note it rings at, over the input spectrum (filled) and the output's (a line),
//! each loop's own curve faint and the whole device's per channel. Drag a peak sideways to tune it
//! (in Chord mode: the root, all four together) and up or down for its level; a halo swells with
//! how hard each loop rings, a strip under each selector says the same, and one word says whether
//! anything is resonating, nothing is, or nothing is playing. The selector buttons choose the
//! resonator the upper knob row (and ON) edit; the lower row is the masters.

use std::rc::Rc;
use std::time::Instant;

use zonus_device_sdk::{EditorContext, InputWatch, OUTPUT_FRAMES, OutputWatch};
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_device_ui::spectrum::Analyser;
use zonus_ui::{
    Border, Button, Colour, CursorIcon, EventCtx, Knob, LayoutCtx, PaintCtx, Point, PointerButton,
    PointerEvent, PointerKind, Rect, Size, TextLayout, Ui, Widget, WidgetCtx,
};

use super::{
    CHORD, CHORD_NAMES, FB, IN_MODE, INPUT_SLOT, LOC, LVL, MFB, MIX, MODE, MODES, MPAN, MQ, OFF,
    ON, OUTPUT, PAN, Q, RESONATORS, RING_SLOT, ROOT, chord_mode, decay_seconds, filter_hz, is_on,
    level, loop_response, param, q_of, resonator_hz, response_db, root_hz, semitones,
};
use crate::compressor::editor::db_label;
use crate::compressor::gain_to_db;
use crate::crossover::editor::{handle, pan_label};
use crate::editor_kit::{KitApp, KitEditor, KnobItem, Layout, Picture, PictureEdit, TopItem};
use crate::ringmod::editor::percent_label;

const AXIS_LO: f32 = 20.0;
const AXIS_HI: f32 = 20_000.0;
const DB_TOP: f32 = 18.0;
const DB_FLOOR: f32 = -42.0;
const SPEC_TOP: f32 = 0.0;
const SPEC_FLOOR: f32 = -84.0;
/// Under this, on both meters, there is nothing there (-60 dBFS).
const SILENCE: f32 = 0.001;
const FALL_DB_PER_SECOND: f32 = 45.0;
/// The frequency scale under the plot and the level scale down its right edge.
const FREQ_AXIS_H: f32 = 13.0;
const DB_AXIS_W: f32 = 26.0;
/// Room above the plot for the strips under the selectors.
const STRIP_H: f32 = 5.0;
/// Where the selectors sit in the top row: after MODE, CHORD and INPUT and their gaps.
const SELECT_X: f32 = 86.0 + 5.0 + 110.0 + 5.0 + 92.0 + 12.0;
const SELECT_W: f32 = 26.0;
const SELECT_GAP: f32 = 3.0;

/// One colour per resonator (C++ `accentLight`, `marker`, `armOrange`, `loop`), so a peak, its
/// marker and its label are the same thing.
pub const COLOURS: [Colour; RESONATORS] = [
    Colour::rgb(0xB4D2F0),
    Colour::rgb(0x36C2A8),
    Colour::rgb(0xFFA500),
    Colour::rgb(0x9370DB),
];

/// A frequency as the editor writes it (C++ `hzLabel`).
pub fn hz_label(hz: f32) -> String {
    if hz >= 10_000.0 {
        format!("{} kHz", (hz / 1000.0).round())
    } else if hz >= 1000.0 {
        format!("{:.2} kHz", hz / 1000.0)
    } else {
        format!("{} Hz", hz.round())
    }
}

/// Scientific pitch ("A2", "C#4"; middle C is C4); "-" for no frequency.
pub fn note_name(hz: f32) -> String {
    crate::pitch_tracker::note_name(hz, 440.0).0
}

/// An interval as musicians say it: "+7 st", "-12 st", "+3.50 st".
pub fn interval_label(semitones: f32) -> String {
    let rounded = (semitones * 100.0).round() / 100.0;
    let body = if (rounded - rounded.round()).abs() < 0.005 {
        format!("{}", rounded.round() as i32)
    } else {
        format!("{rounded:.2}")
    };
    format!("{}{body} st", if rounded > 0.0 { "+" } else { "" })
}

/// How long a loop rings: "∞" past five minutes.
pub fn decay_label(seconds: f32) -> String {
    if seconds >= 300.0 {
        "\u{221e}".into()
    } else if seconds >= 1.0 {
        format!("{seconds:.2} s")
    } else {
        format!("{} ms", (seconds * 1000.0).round())
    }
}

fn root_label(v: f64) -> String {
    format!("{}  {}", hz_label(v as f32), note_name(v as f32))
}

fn times_label(v: f64) -> String {
    format!("{v:.2}x")
}

fn mq_label(v: f64) -> String {
    if (v - 1.0).abs() < 0.02 {
        "normal".into()
    } else {
        format!("{v:.2}{}", if v < 1.0 { " wide" } else { " tight" })
    }
}

fn mpan_label(v: f64) -> String {
    if v.abs() < 0.02 {
        "centred".into()
    } else {
        format!("{v:.2}{}", if v < 0.0 { "x rev" } else { "x" })
    }
}

fn manual_interval(v: f64) -> String {
    interval_label(v as f32)
}

fn plain_q(v: f64) -> String {
    format!("{v:.1}")
}

const fn knob(
    index: usize,
    caption: &'static str,
    format: fn(f64) -> String,
    bipolar: bool,
) -> KnobItem {
    KnobItem {
        index,
        caption,
        format,
        bipolar,
    }
}

/// The resonator row, bound to resonator 1 when built; the hook moves it to the chosen one.
const RES_KNOBS: [usize; 6] = [OFF, FB, LOC, Q, LVL, PAN];

const fn select(id: u32, label: &'static str) -> TopItem {
    TopItem::Action {
        id,
        label,
        width: SELECT_W,
        tooltip: "Edit this resonator with the upper knob row",
    }
}

static LAYOUT: Layout = Layout {
    size: (700, 400),
    top: &[
        TopItem::Combo {
            index: MODE,
            labels: &MODES,
            width: 86.0,
            tooltip: "Manual sets each resonator's interval by hand; Chord takes all four from a \
                      chord built on the root",
        },
        TopItem::Gap(5.0),
        TopItem::Combo {
            index: CHORD,
            labels: &CHORD_NAMES,
            width: 110.0,
            tooltip: "Which chord the four resonators are tuned to, built on the root",
        },
        TopItem::Gap(5.0),
        TopItem::Combo {
            index: IN_MODE,
            labels: &["Mono in", "Stereo in"],
            width: 92.0,
            tooltip: "Mono sums both inputs into all four resonators; Stereo feeds 1 and 2 from \
                      the left channel and 3 and 4 from the right",
        },
        TopItem::Gap(12.0),
        select(0, "1"),
        TopItem::Gap(SELECT_GAP),
        select(1, "2"),
        TopItem::Gap(SELECT_GAP),
        select(2, "3"),
        TopItem::Gap(SELECT_GAP),
        select(3, "4"),
        TopItem::Gap(SELECT_GAP + 6.0),
        TopItem::Switch {
            index: param(0, ON),
            label: "ON",
            width: 46.0,
            tooltip: "Switch this resonator out of the mix. Its loop keeps its state, so \
                      switching it back on rings from where it left off",
        },
    ],
    controls: &[],
    controls_right: false,
    knobs: &[
        knob(ROOT, "ROOT", root_label, false),
        knob(MFB, "M.FDBK", times_label, false),
        knob(MQ, "M.Q", mq_label, false),
        knob(MPAN, "M.PAN", mpan_label, true),
        knob(MIX, "MIX", percent_label, false),
        knob(OUTPUT, "OUTPUT", db_label, true),
    ],
    upper_knobs: &[&[
        knob(param(0, OFF), "INTERVAL", manual_interval, true),
        knob(param(0, FB), "FEEDBACK", times_label, false),
        knob(param(0, LOC), "LOCATION", times_label, false),
        knob(param(0, Q), "FILTER Q", plain_q, false),
        knob(param(0, LVL), "LEVEL", percent_label, false),
        knob(param(0, PAN), "PAN", pan_label, true),
    ]],
    knob_inset: 3.0,
    margin: 10.0,
    meters: RESONATORS + 1,
};

pub static EDITOR: KitEditor<ResonatorPlot> = KitEditor {
    layout: &LAYOUT,
    hook: Some(after_update),
};

/// A read-out of the whole device's values.
type Label = Rc<dyn Fn(&[f64]) -> String>;

/// The selectors choose; the resonator row and ON follow the choice; four read-outs say what the
/// device runs rather than what the knob holds.
fn after_update(app: &mut KitApp<ResonatorPlot>, ui: &mut Ui) {
    let Some(probe) = app.probe() else { return };
    if let Some(&pick) = app.take_pressed().last() {
        ui.with_widget::<ResonatorPlot, _>(probe.picture, |p, ctx| p.select(ctx, pick as usize));
    }
    let selected = ui
        .widget::<ResonatorPlot>(probe.picture)
        .map_or(0, ResonatorPlot::selected);
    for r in 0..RESONATORS {
        if let Some(id) = app.action_of(r as u32) {
            let face = (r == selected).then(|| "zonus.marker".to_owned());
            ui.with_widget::<Button, _>(id, |b, ctx| b.set_face_token(ctx, face));
        }
    }
    let on = param(selected, ON);
    if let Some(bound) = app.switches.first_mut()
        && bound.index != on
    {
        bound.index = on;
        let value = app.context.value(on);
        bound.shown = value;
        ui.with_widget::<Button, _>(bound.id, |b, ctx| b.set_on(ctx, value >= 0.5));
    }
    for (k, what) in RES_KNOBS.iter().enumerate() {
        let index = param(selected, *what);
        let Some(bound) = app.knobs.get_mut(k) else {
            continue;
        };
        if bound.index != index {
            bound.index = index;
            let value = app.context.value(index);
            bound.shown = value;
            let name = app.context.params()[index].name;
            ui.with_widget::<Knob, _>(bound.id, |w, ctx| {
                w.set_value(ctx, value);
                w.set_tooltip(ctx, name);
            });
        }
    }
    let p: Vec<f64> = (0..app.context.params().len())
        .map(|i| app.context.value(i))
        .collect();
    let chord = chord_mode(&p);
    let r = selected;
    // Each read-out is a function of the knob's value with the rest of the device as it is now.
    let readouts: [(usize, Label); 4] = [
        (
            OFF,
            if chord {
                Rc::new(move |q| format!("{} (chord)", interval_label(semitones(q, r))))
            } else {
                Rc::new(move |q| interval_label(q[param(r, OFF)] as f32))
            },
        ),
        (FB, Rc::new(move |q| decay_label(decay_seconds(q, r)))),
        (
            LOC,
            Rc::new(move |q| {
                let v = q[param(r, LOC)] as f32;
                if v < 0.005 {
                    "fundamental".into()
                } else {
                    format!("{v:.2} oct  {}", hz_label(filter_hz(q, r)))
                }
            }),
        ),
        (
            Q,
            Rc::new(move |q| {
                let (v, eff) = (q[param(r, Q)] as f32, q_of(q, r));
                if (eff - v).abs() > 0.05 {
                    format!("{v:.1}  ({eff:.1})")
                } else {
                    format!("{v:.1}")
                }
            }),
        ),
    ];
    for (what, label) in readouts {
        let index = param(r, what);
        let Some(id) = app.knob_of(index) else {
            continue;
        };
        let want = label(&p);
        ui.with_widget::<Knob, _>(id, |k, ctx| {
            if k.shown() != want {
                let (snapshot, label) = (p.clone(), label.clone());
                k.set_format(ctx, move |v| {
                    let mut q = snapshot.clone();
                    q[index] = v;
                    label(&q)
                });
            }
        });
    }
}

/// The plot: what each loop and the device would do, what is going through, and the peaks.
pub struct ResonatorPlot {
    params: Vec<f64>,
    ring: [f32; RESONATORS],
    input_level: f32,
    selected: usize,
    hovered: Option<usize>,
    dragging: bool,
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
    notes: Vec<(TextLayout, TextLayout)>,
    hint: Option<TextLayout>,
    state: Option<TextLayout>,
    why: Option<TextLayout>,
}

impl ResonatorPlot {
    fn plot(size: Size) -> Rect {
        Rect::new(
            0.0,
            STRIP_H,
            (size.w - DB_AXIS_W).max(1.0),
            (size.h - STRIP_H - FREQ_AXIS_H).max(1.0),
        )
    }

    fn x_for(g: Rect, hz: f32) -> f32 {
        let t = (hz.clamp(AXIS_LO, AXIS_HI).log10() - AXIS_LO.log10())
            / (AXIS_HI.log10() - AXIS_LO.log10());
        g.x + t * g.w
    }

    fn hz_for(g: Rect, x: f32) -> f32 {
        let t = ((x - g.x) / g.w.max(1.0)).clamp(0.0, 1.0);
        10.0f32.powf(AXIS_LO.log10() + t * (AXIS_HI.log10() - AXIS_LO.log10()))
    }

    /// Not clamped: a peak past the top leaves the box rather than lying along it.
    fn y_for(g: Rect, db: f32) -> f32 {
        g.y + (DB_TOP - db) / (DB_TOP - DB_FLOOR) * g.h
    }

    fn db_for(g: Rect, y: f32) -> f32 {
        DB_TOP - ((y - g.y) / g.h.max(1.0)).clamp(0.0, 1.0) * (DB_TOP - DB_FLOOR)
    }

    fn spec_y(g: Rect, db: f32) -> f32 {
        g.y + ((SPEC_TOP - db) / (SPEC_TOP - SPEC_FLOOR)).clamp(0.0, 1.0) * g.h
    }

    /// Where resonator `r`'s peak sits: its frequency, and its level (a loop's peak is unity).
    pub fn marker(&self, g: Rect, r: usize) -> Point {
        let db = gain_to_db(level(&self.params, r), DB_FLOOR).clamp(DB_FLOOR, DB_TOP);
        Point::new(
            Self::x_for(g, resonator_hz(&self.params, r)),
            Self::y_for(g, db),
        )
    }

    fn marker_at(&self, g: Rect, p: Point) -> Option<usize> {
        let mut best = None;
        let mut best_d = 14.0f32;
        for r in 0..RESONATORS {
            let m = self.marker(g, r);
            let d = ((m.x - p.x).powi(2) + (m.y - p.y).powi(2)).sqrt();
            if d < best_d {
                best_d = d;
                best = Some(r);
            }
        }
        best
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    pub fn select(&mut self, ctx: &mut WidgetCtx, r: usize) {
        if r < RESONATORS && r != self.selected {
            self.selected = r;
            ctx.request_layout();
            ctx.request_paint();
        }
    }

    /// The parameters a drag of the selected peak writes: its tuning (the root in Chord mode) and
    /// its level.
    fn dragged(&self) -> [usize; 2] {
        let tune = if chord_mode(&self.params) {
            ROOT
        } else {
            param(self.selected, OFF)
        };
        [tune, param(self.selected, LVL)]
    }

    fn apply_drag(&self, ctx: &mut EventCtx, g: Rect, p: Point) {
        let r = self.selected;
        let hz = Self::hz_for(g, p.x);
        let [tune, lvl] = self.dragged();
        if tune == ROOT {
            // The chord owns the intervals, so what moves is the root they are measured from.
            let root = (hz / 2.0f32.powf(semitones(&self.params, r) / 12.0)).clamp(20.0, 2000.0);
            ctx.submit(PictureEdit::Set(ROOT, f64::from(root)));
        } else {
            let st = 12.0 * (hz.max(1.0) / root_hz(&self.params)).log2();
            ctx.submit(PictureEdit::Set(tune, f64::from(st.clamp(-24.0, 36.0))));
        }
        // Silence at the plot's floor. The C++ passed 0 dB as `decibelsToGain`'s minus infinity,
        // which made every level under the 0 dB line silence: a drag down muted the peak.
        let db = Self::db_for(g, p.y);
        let gain = if db <= DB_FLOOR {
            0.0
        } else {
            10.0f32.powf(db / 20.0).min(1.0)
        };
        ctx.submit(PictureEdit::Set(lvl, f64::from(gain)));
    }

    /// The loudest loop's ring and whether anything is playing, as the one word the plot says.
    pub fn state(&self) -> &'static str {
        let ringing = self.ring.iter().any(|v| *v > SILENCE);
        if self.input_level <= SILENCE {
            "NO INPUT"
        } else if ringing {
            "RESONATING"
        } else {
            "NOT RESONATING"
        }
    }

    fn ring_fraction(v: f32) -> f32 {
        ((gain_to_db(v, -60.0) + 60.0) / 60.0).clamp(0.0, 1.0)
    }
}

impl Picture for ResonatorPlot {
    fn new(device: &EditorContext) -> Self {
        Self {
            params: crate::gate::values_of(device),
            ring: [0.0; RESONATORS],
            input_level: 0.0,
            selected: 0,
            hovered: None,
            dragging: false,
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
            notes: Vec::new(),
            hint: None,
            state: None,
            why: None,
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        if now != self.params {
            self.params = now;
            ctx.request_layout();
            ctx.request_paint();
        }
        let ring: [f32; RESONATORS] = std::array::from_fn(|r| device.meter(RING_SLOT + r));
        let input = device.meter(INPUT_SLOT);
        if ring != self.ring || input != self.input_level {
            let was = self.state();
            self.ring = ring;
            self.input_level = input;
            if self.state() != was {
                ctx.request_layout();
            }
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
}

impl Widget for ResonatorPlot {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        let g = Self::plot(size);
        match e.kind {
            PointerKind::Down(PointerButton::Primary) if g.contains(p) => {
                let Some(hit) = self.marker_at(g, p) else {
                    return;
                };
                ctx.set_handled();
                if hit != self.selected {
                    self.selected = hit;
                    ctx.request_layout();
                }
                self.dragging = true;
                for index in self.dragged() {
                    ctx.submit(PictureEdit::Begin(index));
                }
                self.apply_drag(ctx, g, p);
                ctx.capture_pointer();
                ctx.request_paint();
            }
            PointerKind::Move => {
                if self.dragging {
                    self.apply_drag(ctx, g, p);
                    ctx.set_handled();
                    return;
                }
                let was = self.hovered;
                self.hovered = if g.contains(p) {
                    self.marker_at(g, p)
                } else {
                    None
                };
                ctx.set_cursor(self.hovered.map(|_| CursorIcon::Grab));
                if self.hovered != was {
                    ctx.request_paint();
                }
            }
            PointerKind::Up(PointerButton::Primary) if self.dragging => {
                self.dragging = false;
                ctx.release_pointer();
                for index in self.dragged() {
                    ctx.submit(PictureEdit::End(index));
                }
                ctx.set_handled();
            }
            _ => {}
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.hz_labels = [50.0f32, 100.0, 500.0, 1000.0, 5000.0, 10_000.0]
            .iter()
            .map(|hz| (text_in(ctx, &hz_label(*hz), 9.5, pal.text_dim), *hz))
            .collect();
        self.db_labels = [12.0f32, 0.0, -12.0, -24.0]
            .iter()
            .map(|db| {
                (
                    text_in(ctx, &format!("{}", *db as i32), 9.5, pal.text_dim),
                    *db,
                )
            })
            .collect();
        self.notes = (0..RESONATORS)
            .map(|r| {
                let name = note_name(resonator_hz(&self.params, r));
                let c = COLOURS[r].with_alpha(if is_on(&self.params, r) { 255 } else { 89 });
                (
                    text_in(ctx, &name, 10.0, c),
                    bold_text_in(ctx, &name, 10.0, c),
                )
            })
            .collect();
        self.hint = Some(bold_text_in(
            ctx,
            if chord_mode(&self.params) {
                "drag a peak: sideways moves the ROOT, up and down its level"
            } else {
                "drag a peak: sideways to tune it, up and down for its level"
            },
            10.0,
            pal.text_dim,
        ));
        let state = self.state();
        let colour = match state {
            "NO INPUT" => pal.text_dim,
            "RESONATING" => Colour::rgb(0x32CD32),
            _ => Colour::rgb(0xC87832),
        };
        self.state = Some(bold_text_in(ctx, state, 10.0, colour));
        self.why = (state == "NOT RESONATING" && self.params[MIX] > 0.01).then(|| {
            text_in(
                ctx,
                "nothing in the input reaches the loops",
                9.5,
                pal.text_dim,
            )
        });
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        let g = Self::plot(size);
        let p = &self.params;
        ctx.fill(g, pal.well);
        for hz in [50.0, 100.0, 500.0, 1000.0, 5000.0, 10_000.0] {
            let x = Self::x_for(g, hz).round();
            ctx.fill(Rect::new(x, g.y, 1.0, g.h), pal.divider.with_alpha(115));
        }
        for db in [12.0f32, 0.0, -12.0, -24.0, -36.0] {
            let y = Self::y_for(g, db).round();
            let a = if db == 0.0 { 230 } else { 115 };
            ctx.fill(Rect::new(g.x, y, g.w, 1.0), pal.divider.with_alpha(a));
        }
        ctx.push_clip(g, 0.0);
        // Behind everything: what is going through, so the model can be checked against it.
        let bottom = g.y + g.h;
        let mut out = Vec::new();
        for px in 0..=g.w as usize {
            let x = g.x + px as f32;
            let hz = Self::hz_for(g, x);
            let yi = Self::spec_y(g, self.input.level_db_at(hz, self.rate));
            if yi < bottom {
                ctx.fill(Rect::new(x, yi, 1.0, bottom - yi), pal.faint.with_alpha(46));
            }
            out.push(Point::new(
                x,
                Self::spec_y(g, self.output.level_db_at(hz, self.rate)),
            ));
        }
        ctx.polyline(&out, 1.1, Colour::rgb(0x32CD32).with_alpha(140));
        // Each loop's own curve, scaled by its level, so a peak traces to what makes it.
        let xs: Vec<f32> = (0..=g.w as usize)
            .step_by(2)
            .map(|px| g.x + px as f32)
            .collect();
        for r in (0..RESONATORS).filter(|r| is_on(p, *r)) {
            let lvl_db = gain_to_db(level(p, r), -120.0);
            let own: Vec<Point> = xs
                .iter()
                .map(|&x| {
                    let (re, im) = loop_response(p, r, f64::from(Self::hz_for(g, x)), self.rate);
                    let db = gain_to_db((re * re + im * im).sqrt() as f32, -120.0) + lvl_db;
                    Point::new(x, Self::y_for(g, db))
                })
                .collect();
            let (a, w) = if r == self.selected {
                (140, 1.4)
            } else {
                (56, 1.0)
            };
            ctx.polyline(&own, w, COLOURS[r].with_alpha(a));
        }
        // What comes out, per channel.
        let curve = |ch: usize| -> Vec<Point> {
            xs.iter()
                .map(|&x| {
                    Point::new(
                        x,
                        Self::y_for(g, response_db(p, Self::hz_for(g, x), ch, self.rate)),
                    )
                })
                .collect()
        };
        let (left, right) = (curve(0), curve(1));
        ctx.polyline(&right, 1.2, pal.text.with_alpha(89));
        ctx.polyline(&left, 1.6, pal.text.with_alpha(230));
        for r in 0..RESONATORS {
            let m = self.marker(g, r);
            let on = is_on(p, r);
            let c = COLOURS[r].with_alpha(if on { 255 } else { 89 });
            ctx.fill(
                Rect::new(m.x.round(), g.y, 1.0, g.h),
                COLOURS[r].with_alpha(if on { 89 } else { 38 }),
            );
            // A halo that swells with how hard the loop rings.
            let ring = Self::ring_fraction(self.ring[r]);
            if ring > 0.0 {
                let rad = 7.0 + ring * 13.0;
                let a = ((0.10 + 0.30 * ring) * 255.0) as u8;
                ctx.rounded(
                    Rect::new(m.x - rad, m.y - rad, 2.0 * rad, 2.0 * rad),
                    rad,
                    c.with_alpha(a),
                );
            }
            let picked = r == self.selected;
            handle(
                ctx,
                m,
                picked || self.hovered == Some(r),
                c,
                if picked { 6.0 } else { 4.5 },
            );
            if let Some((plain, bold)) = self.notes.get(r) {
                let t = if picked { bold } else { plain };
                ctx.text(t, Point::new((m.x - t.width() / 2.0).round(), m.y - 21.0));
            }
        }
        ctx.pop_clip();
        ctx.stroke(
            g,
            0.0,
            Border {
                width: 1.0,
                colour: pal.divider,
            },
        );
        for (t, hz) in &self.hz_labels {
            let x = Self::x_for(g, *hz);
            ctx.text(
                t,
                Point::new((x - t.width() / 2.0).round(), g.y + g.h + 2.0),
            );
        }
        for (t, db) in &self.db_labels {
            let y = Self::y_for(g, *db);
            ctx.text(
                t,
                Point::new(g.x + g.w + 3.0, (y - t.height() / 2.0).round()),
            );
        }
        if let Some(t) = &self.hint {
            ctx.text(t, Point::new(g.x + 6.0, g.y + 4.0));
        }
        if let Some(t) = &self.state {
            ctx.text(t, Point::new(g.x + g.w - 6.0 - t.width(), g.y + 4.0));
        }
        if let Some(t) = &self.why {
            ctx.text(t, Point::new(g.x + g.w - 6.0 - t.width(), g.y + 16.0));
        }
        // A strip under each selector: which loops are ringing, without reading the plot.
        for r in 0..RESONATORS {
            let x = SELECT_X + r as f32 * (SELECT_W + SELECT_GAP);
            let strip = Rect::new(x, 0.0, SELECT_W, 3.0);
            ctx.fill(strip, pal.panel.with_alpha(255));
            ctx.fill(strip, pal.divider);
            let ring = Self::ring_fraction(self.ring[r]);
            if ring > 0.0 {
                let w = (ring * SELECT_W).round().max(1.0);
                ctx.fill(Rect::new(x, 0.0, w, 3.0), COLOURS[r]);
            }
        }
    }
}
