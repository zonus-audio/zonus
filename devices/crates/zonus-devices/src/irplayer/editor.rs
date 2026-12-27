//! The IR player's editor (C++ `IrView`): LOAD... and the file's name (or why it did not load)
//! across the top, the stored response drawn below with the window START and LENGTH leave shaded
//! and the rest dimmed, and the six knobs along the bottom.
//!
//! LOAD... opens the platform's dialog without blocking the host (`zonus_ui_baseview::pick_file`,
//! as FM Six's bank import does); the answer is picked up on the editor's next update, the file is
//! read and moved to the device's rate there, on the editor's thread, and written into the state's
//! `extra` (`EditorContext::set_extra`), which prepares it for the audio thread.
//! The picture redraws from the node, so what it shows is what the state carries.

use std::path::PathBuf;
use std::task::Poll;

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, text_in};
use zonus_ui::{LayoutCtx, PaintCtx, Point, Rect, Size, TextLayout, Ui, Widget, WidgetCtx, tokens};
use zonus_ui_baseview::PendingFile;

use super::impulse::{Impulse, KEY, Window};
use super::{HIGHCUT, LENGTH, LOWCUT, MIX, OUTPUT, START, load_file};
use crate::bitcrusher::editor::db_label;
use crate::editor_kit::{KitApp, KitEditor, KnobItem, Layout, Picture, TopItem, percent_of};

/// The LOAD... button's id.
pub const LOAD: u32 = 1;
/// What the top row says with nothing loaded.
pub const PROMPT: &str = "load a .wav or .aiff";
/// What the dialog offers. The reader goes by the content: an Apple `.SDIR` response is an AIFF (both
/// spellings, for a dialog that matches the case).
pub const FILE_TYPES: &[&str] = &["wav", "aiff", "aif", "sdir", "SDIR"];
/// What the picture says with nothing loaded.
pub const EMPTY: &str = "no impulse response loaded: the audio passes through untouched";

fn start_label(v: f64) -> String {
    format!("{:.1} ms", v as f32)
}

fn length_label(v: f64) -> String {
    format!("{} ms", (v as f32).round())
}

fn low_label(v: f64) -> String {
    format!("{} Hz", (v as f32).round())
}

fn high_label(v: f64) -> String {
    format!("{:.1} k", v as f32 / 1000.0)
}

const fn knob(index: usize, caption: &'static str, format: fn(f64) -> String) -> KnobItem {
    KnobItem {
        index,
        caption,
        format,
        bipolar: false,
    }
}

static LAYOUT: Layout = Layout {
    size: (620, 340),
    top: &[
        TopItem::Action {
            id: LOAD,
            label: "Load...",
            width: 90.0,
            tooltip: "Load an impulse response: its samples are kept in the project",
        },
        TopItem::Gap(10.0),
        TopItem::Readout,
    ],
    controls: &[],
    controls_right: false,
    upper_knobs: &[],
    knobs: &[
        knob(START, "START", start_label),
        knob(LENGTH, "LENGTH", length_label),
        knob(LOWCUT, "LOW CUT", low_label),
        knob(HIGHCUT, "HIGH CUT", high_label),
        knob(MIX, "MIX", percent_of),
        knob(OUTPUT, "OUTPUT", db_label),
    ],
    knob_inset: 2.0,
    margin: 12.0,
    meters: 0,
};

pub static EDITOR: KitEditor<IrPicture> = KitEditor {
    layout: &LAYOUT,
    hook: Some(after_update),
};

/// The response as the picture shows it: the first channel at its stored rate.
#[derive(Clone, Debug, Default)]
pub struct Shown {
    pub samples: Vec<f32>,
    pub rate: f64,
    pub channels: usize,
    pub name: String,
}

/// The stored response, and the dialog that loads the next one.
pub struct IrPicture {
    params: Vec<f64>,
    sr: f64,
    /// The node the picture was drawn from, to know when it changed.
    node: Option<zonus_device_sdk::json::Value>,
    shown: Option<Shown>,
    /// What the top row says: the response's name, or why a file did not load.
    message: String,
    alert: bool,
    dialog: Option<PendingFile>,
    texts: Vec<TextLayout>,
}

impl IrPicture {
    /// What the picture shows now.
    pub fn shown(&self) -> Option<&Shown> {
        self.shown.as_ref()
    }

    /// What the top row says, and whether it is a failure.
    pub fn message(&self) -> (&str, bool) {
        (&self.message, self.alert)
    }

    /// Waits for `answer` (a dialog's, or a test's) and loads the file it names.
    pub fn choose(&mut self, answer: PendingFile) {
        self.dialog = Some(answer);
    }

    /// Opens the platform's dialog, unless one is open.
    pub fn open_dialog(&mut self) {
        if self.dialog.as_ref().is_some_and(PendingFile::is_open) {
            return;
        }
        let dialog = zonus_ui::FileDialog::new()
            .title("Load an impulse response")
            .filter("Impulse response", FILE_TYPES);
        self.choose(zonus_ui_baseview::pick_file(&dialog));
    }

    /// The file at `path` loaded into the device: read, moved to its rate, written into the state.
    pub fn load(&mut self, device: &EditorContext, path: &std::path::Path) {
        let sr = device.sample_rate().unwrap_or(48_000.0);
        match load_file(path, sr) {
            Ok(imp) => {
                device.set_extra(KEY, imp.to_value());
                (self.message, self.alert) = (imp.name, false);
            }
            Err(e) => (self.message, self.alert) = (e, true),
        }
    }

    /// The window START and LENGTH leave of what is shown, at its stored rate (C++ `drawImpulse`).
    pub fn window(&self) -> Option<Window> {
        let s = self.shown.as_ref()?;
        Window::new(
            s.samples.len(),
            s.rate,
            self.params[START] as f32,
            self.params[LENGTH] as f32,
        )
    }

    /// The line over the picture: how much is loaded, how much is in use, the channels.
    pub fn caption(&self) -> Option<String> {
        let (s, w) = (self.shown.as_ref()?, self.window()?);
        let ms = |n: usize| (n as f64 * 1000.0 / s.rate).round();
        Some(format!(
            "{} ms loaded  \u{b7}  {} ms in use  \u{b7}  {} {}  \u{b7}  carried inside the project, \
             not referenced",
            ms(s.samples.len()),
            ms(w.take),
            s.channels,
            if s.channels == 1 {
                "channel"
            } else {
                "channels"
            }
        ))
    }

    fn read_node(&mut self, device: &EditorContext) -> bool {
        let node = device.extra(KEY);
        if node == self.node {
            return false;
        }
        self.shown = node
            .as_ref()
            .and_then(Impulse::from_value)
            .map(|imp| Shown {
                rate: if imp.rate > 0.0 { imp.rate } else { self.sr },
                channels: imp.channels.len(),
                name: imp.name.clone(),
                samples: imp.channels.into_iter().next().unwrap_or_default(),
            });
        self.node = node;
        if !self.alert || self.shown.is_some() {
            self.message = self
                .shown
                .as_ref()
                .map_or(PROMPT.to_owned(), |s| s.name.clone());
            self.alert = false;
        }
        true
    }

    fn take_answer(&mut self) -> Option<Option<PathBuf>> {
        match self.dialog.as_mut()?.poll() {
            Poll::Ready(answer) => {
                self.dialog = None;
                Some(answer)
            }
            Poll::Pending => None,
        }
    }

    fn paint_response(&self, ctx: &mut PaintCtx, pal: &Palette, r: Rect) {
        ctx.fill(r, pal.well);
        let (Some(s), Some(w)) = (&self.shown, self.window()) else {
            if let Some(t) = self.texts.first() {
                ctx.text(
                    t,
                    Point::new(
                        r.x + (r.w - t.width()) / 2.0,
                        r.y + (r.h - t.height()) / 2.0,
                    ),
                );
            }
            return;
        };
        let n = s.samples.len().max(1);
        let x_at = |i: usize| r.x + i as f32 / n as f32 * r.w;
        let raised = ctx
            .theme()
            .colour(tokens::BUTTON_TOP, Default::default())
            .with_alpha(153);
        let (a, b) = (x_at(w.from), x_at(w.from + w.take));
        ctx.fill(Rect::new(a, r.y, (b - a).max(1.0), r.h), raised);
        let mid = r.y + r.h / 2.0;
        let half = r.h * 0.46;
        let peak = s.samples.iter().fold(1.0e-6f32, |m, v| m.max(v.abs()));
        let width = r.w.max(1.0) as usize;
        for px in 0..width {
            let from = px * n / width;
            let to = ((px + 1) * n / width).max(from + 1).min(n);
            let (mut lo, mut hi) = (0.0f32, 0.0f32);
            for v in &s.samples[from.min(n)..to.max(from.min(n))] {
                lo = lo.min(*v);
                hi = hi.max(*v);
            }
            let inside = from >= w.from && from < w.from + w.take;
            let colour = if inside {
                pal.accent
            } else {
                pal.faint.with_alpha(89)
            };
            let x = r.x + px as f32 + 0.5;
            ctx.line(
                Point::new(x, mid - hi / peak * half),
                Point::new(x, mid - lo / peak * half + 1.0),
                1.0,
                colour,
            );
        }
        if let Some(t) = self.texts.get(1) {
            ctx.text(t, Point::new(r.x + 6.0, r.y + 4.0));
        }
    }
}

impl Picture for IrPicture {
    fn new(device: &EditorContext) -> Self {
        let mut p = Self {
            params: crate::gate::values_of(device),
            sr: device.sample_rate().unwrap_or(48_000.0),
            node: None,
            shown: None,
            message: PROMPT.to_owned(),
            alert: false,
            dialog: None,
            texts: Vec::new(),
        };
        // `None` against `None` reads as unchanged: read the node once to begin with.
        p.node = Some(true.into());
        p.read_node(device);
        p
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let answer = self.take_answer();
        if let Some(Some(path)) = &answer {
            self.load(device, path);
        }
        let now = crate::gate::values_of(device);
        let sr = device.sample_rate().unwrap_or(48_000.0);
        // The node is copied out of the state (megabytes for a long response) only on an update
        // that is not the open dialog's polling: when the editor opens, after a file is chosen, and
        // on any change that woke it. The SDK says nothing when a host's state load changes the node
        // alone; that shows at the editor's next update.
        let polling = self.dialog.is_some() && answer.is_none();
        let changed = !polling && self.read_node(device);
        if changed || now != self.params || sr != self.sr {
            self.params = now;
            self.sr = sr;
            ctx.request_layout();
            ctx.request_paint();
        }
    }

    /// While a dialog is open: its answer is looked for on every update.
    fn busy(&self) -> bool {
        self.dialog.is_some()
    }
}

impl Widget for IrPicture {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        self.texts = vec![
            text_in(ctx, EMPTY, 13.0, pal.text_dim),
            text_in(ctx, &self.caption().unwrap_or_default(), 10.0, pal.text_dim),
        ];
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let size = ctx.size();
        self.paint_response(ctx, &pal, Rect::new(0.0, 0.0, size.w, size.h));
    }
}

/// LOAD... pressed, and the top row's text.
fn after_update(app: &mut KitApp<IrPicture>, ui: &mut Ui) {
    let Some(picture) = app.probe().map(|p| p.picture) else {
        return;
    };
    if app.take_pressed().contains(&LOAD) {
        ui.with_widget::<IrPicture, _>(picture, |p, _| p.open_dialog());
    }
    let said = ui
        .widget::<IrPicture>(picture)
        .map(|p| (p.message.clone(), p.alert));
    if let Some((text, alert)) = said {
        app.set_readout(ui, &text, alert);
    }
}
