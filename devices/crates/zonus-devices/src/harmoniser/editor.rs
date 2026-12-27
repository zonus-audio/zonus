//! The harmoniser's editor (C++ `HarmoniserView`): every control, and what each voice makes of the
//! note. MODE changes what a voice's number means (semitones in Fixed, scale steps in Diatonic), so
//! each interval reads out in its mode's unit and KEY and SCALE are greyed while Fixed ignores them.
//! A column per voice (interval, level, pan, the note it plays); VOICES says how many columns are
//! in use. The read-out is the tracker's, from the device's metering.
//!
//! It reads and edits the device only through its `EditorContext`.

use zonus_device_sdk::{EditorContext, EditorFactory, EditorHandle, Parent};
use zonus_device_ui::theme::ThemeFollower;
use zonus_ui::taffy::prelude::percent;
use zonus_ui::taffy::{Size as TaffySize, Style};
use zonus_ui::{
    Combo, ComboAction, Container, Knob, Rect, Size, Ui, ValueAction, WidgetId, WindowKey, tokens,
};
use zonus_ui_baseview::EditorApp;

use super::panel::{Geometry, Ground, SIZE, Shown};
use super::{
    CLARITY_SLOT, HZ_SLOT, INTERVAL_SLOT, KEY, KEY_LABELS, LEVELS, MAX_VOICES, MIX, MODE, OUTPUT,
    PANS, QUALITY, SCALE, STEPS, SURE_CLARITY, VOICES, is_diatonic, scale_of, voice_count,
    voice_db, voice_steps,
};
use crate::compressor::editor::db_label;
use crate::crossover::editor::pan_label;
use crate::editor_kit::{KnobItem, percent_of};
use crate::fm::widgets::{SegmentChosen, Segments};
use crate::knob_panel::{apply_action, knob_for, open_editor};
use crate::octaver::editor::hz_label;
use crate::pitch_tracker::note_name;

pub struct HarmoniserEditor;

pub static EDITOR: HarmoniserEditor = HarmoniserEditor;

impl EditorFactory for HarmoniserEditor {
    fn size(&self) -> (u32, u32) {
        SIZE
    }

    fn open(
        &self,
        context: EditorContext,
        parent: Parent,
        size: (u32, u32),
    ) -> Result<Box<dyn EditorHandle>, String> {
        open_editor(parent, size, move || HarmoniserApp::new(context))
    }
}

fn ordinal(n: i32) -> String {
    let (tens, ones) = (n % 100, n % 10);
    let suffix = if (11..=13).contains(&tens) {
        "th"
    } else {
        match ones {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        }
    };
    format!("{n}{suffix}")
}

fn semitone_label(st: i32) -> String {
    format!("{}{st} st", if st > 0 { "+" } else { "" })
}

/// What a voice's setting reads as: semitones in Fixed ("+4 st"), scale steps in Diatonic ("5th
/// up", "octave down").
pub fn voice_label(setting: f64, diatonic: bool) -> String {
    let s = setting.round() as i32;
    if !diatonic {
        return semitone_label(s);
    }
    if s == 0 {
        return "unison".into();
    }
    // Steps count from the note itself: two steps is a third.
    let n = s.abs() + 1;
    let name = if n % 7 == 1 {
        if n == 8 {
            "octave".to_string()
        } else {
            format!("{} octaves", (n - 1) / 7)
        }
    } else {
        ordinal(n)
    };
    format!("{name}{}", if s > 0 { " up" } else { " down" })
}

fn level_label(v: f64) -> String {
    if v <= -59.95 {
        "off".into()
    } else {
        db_label(v)
    }
}

fn fixed_label(v: f64) -> String {
    voice_label(v, false)
}

fn diatonic_label(v: f64) -> String {
    voice_label(v, true)
}

fn named(hz: f32) -> String {
    note_name(hz, 440.0).0
}

/// What the mode means, under its switch.
pub fn mode_text(diatonic: bool) -> &'static str {
    if diatonic {
        "Intervals counted in the key, from the note heard. One note at a time."
    } else {
        "The same interval over every note, chords too."
    }
}

/// The C++ `HarmoniserView::readout` from the parameters `p`, the note heard (`hz`, when the tracker
/// is sure of it) and each voice's interval in use (`intervals`, the device's metering).
pub fn readout(p: &[f64], heard: Option<f32>, intervals: [i32; MAX_VOICES]) -> Vec<String> {
    let diatonic = is_diatonic(p);
    let count = voice_count(p);
    let mut out = Vec::with_capacity(MAX_VOICES + 2);
    out.push(heard.map_or_else(
        || "-".into(),
        |hz| format!("{}  {}", named(hz), hz_label(hz)),
    ));
    for v in 0..MAX_VOICES {
        if v >= count {
            out.push(String::new());
        } else if voice_db(p, v) <= -59.95 {
            out.push("off".into());
        } else {
            let st = if diatonic {
                intervals[v]
            } else {
                voice_steps(p, v)
            };
            let note = heard.map_or_else(
                || "-".into(),
                |hz| named(hz * 2.0f32.powf(st as f32 / 12.0)),
            );
            out.push(format!("{note}  {}", semitone_label(st)));
        }
    }
    out.push(match (heard.is_some(), diatonic) {
        (true, _) => String::new(),
        (false, true) => "No single note heard: the voices hold the last one.".into(),
        (false, false) => "No single note heard. Fixed shifts whatever is played.".into(),
    });
    out
}

/// A control bound to a parameter: the widget and the value last shown or sent.
#[derive(Clone, Copy, Debug)]
pub struct Bound {
    pub id: WidgetId,
    pub index: usize,
    pub shown: f64,
}

/// What a switch's segment `i` writes: the voices count from one.
fn segment_value(index: usize, i: usize) -> f64 {
    if index == VOICES {
        i as f64 + 1.0
    } else {
        i as f64
    }
}

fn segment_of(index: usize, v: f64) -> usize {
    let i = v.round().max(0.0) as usize;
    if index == VOICES {
        i.saturating_sub(1)
    } else {
        i
    }
}

pub struct HarmoniserApp {
    pub context: EditorContext,
    theme: ThemeFollower,
    ground: Option<WidgetId>,
    /// MODE, VOICES, SCALE and QUALITY.
    pub switches: Vec<Bound>,
    pub key: Option<Bound>,
    pub knobs: Vec<Bound>,
    /// The tracker as last shown: the note when it is sure of one.
    heard: Option<f32>,
    intervals: [i32; MAX_VOICES],
    /// The mode the controls were last given.
    diatonic: Option<bool>,
}

impl HarmoniserApp {
    pub fn new(context: EditorContext) -> Self {
        Self {
            context,
            theme: ThemeFollower::new(),
            ground: None,
            switches: Vec::new(),
            key: None,
            knobs: Vec::new(),
            heard: None,
            intervals: [0; MAX_VOICES],
            diatonic: None,
        }
    }

    fn values(&self) -> Vec<f64> {
        (0..self.context.params().len())
            .map(|i| self.context.value(i))
            .collect()
    }

    /// The control bound to parameter `index`: a knob, a switch or the key's list.
    pub fn control_for(&self, index: usize) -> Option<WidgetId> {
        self.knobs
            .iter()
            .chain(&self.switches)
            .chain(&self.key)
            .find(|b| b.index == index)
            .map(|b| b.id)
    }

    /// What the read-out says now (C++ `HarmoniserView::readout`).
    pub fn readout(&self) -> Vec<String> {
        readout(&self.values(), self.heard, self.intervals)
    }

    /// What the ground was last given.
    pub fn ground(&self) -> Option<WidgetId> {
        self.ground
    }

    /// The tracker's note when it is sure of one, and the voices' intervals, from the metering.
    fn tracked(&self) -> (Option<f32>, [i32; MAX_VOICES]) {
        let hz = self.context.meter(HZ_SLOT);
        let heard = (self.context.meter(CLARITY_SLOT) > SURE_CLARITY && hz > 20.0).then_some(hz);
        let intervals =
            std::array::from_fn(|v| self.context.meter(INTERVAL_SLOT + v).round() as i32);
        (heard, intervals)
    }

    /// Whether the tracker moved enough to redraw: heard or lost, half a hertz, an interval.
    fn tracker_moved(&self) -> bool {
        let (heard, intervals) = self.tracked();
        let moved = match (heard, self.heard) {
            (Some(a), Some(b)) => (a - b).abs() >= 0.5,
            (None, None) => false,
            _ => true,
        };
        moved || intervals != self.intervals
    }

    /// `widget` on the ground at `r`, hidden past the voices in use when it is `voice`'s.
    fn place(
        &self,
        ui: &mut Ui,
        widget: impl zonus_ui::Widget,
        r: Rect,
        voice: Option<usize>,
    ) -> Option<WidgetId> {
        let ground = self.ground?;
        let id = ui.add_child(ground, widget)?;
        ui.with_widget::<Ground, _>(ground, |g, ctx| g.adopt(ctx, id, r, voice));
        Some(id)
    }

    fn add_knob(&mut self, ui: &mut Ui, item: KnobItem, r: Rect, voice: Option<usize>) {
        let mut knob = knob_for(&self.context, item.index, item.caption).with_format(item.format);
        if item.bipolar {
            knob = knob.bipolar();
        }
        if let Some(id) = self.place(ui, knob, r, voice) {
            self.knobs.push(Bound {
                id,
                index: item.index,
                shown: self.context.value(item.index),
            });
        }
    }

    fn add_switch(&mut self, ui: &mut Ui, index: usize, labels: &'static [&'static str], r: Rect) {
        let v = self.context.value(index);
        let seg = Segments::new("", labels, segment_of(index, v));
        if let Some(id) = self.place(ui, seg, r, None) {
            self.switches.push(Bound {
                id,
                index,
                shown: v,
            });
        }
    }

    fn write(&self, index: usize, value: f64) {
        self.context.begin(index);
        self.context.set(index, value);
        self.context.end(index);
    }

    /// Brings every control to its parameter, the columns to VOICES, the units to MODE, and the
    /// ground to the read-out.
    fn refresh(&mut self, ui: &mut Ui) {
        for k in &mut self.knobs {
            let now = self.context.value(k.index);
            if now != k.shown {
                ui.with_widget::<Knob, _>(k.id, |w, ctx| w.set_value(ctx, now));
                k.shown = now;
            }
        }
        for s in &mut self.switches {
            let now = self.context.value(s.index);
            if now != s.shown {
                let i = segment_of(s.index, now);
                ui.with_widget::<Segments, _>(s.id, |w, ctx| w.set(ctx, i));
                s.shown = now;
            }
        }
        if let Some(k) = &mut self.key {
            let now = self.context.value(k.index);
            if now != k.shown {
                let i = now.round().max(0.0) as usize;
                ui.with_widget::<Combo, _>(k.id, |w, ctx| w.set_selected(ctx, i));
                k.shown = now;
            }
        }

        let p = self.values();
        let diatonic = is_diatonic(&p);
        if self.diatonic != Some(diatonic) {
            self.diatonic = Some(diatonic);
            // A control that does nothing says so: Fixed never asks what key it is in.
            if let Some(k) = self.key {
                ui.with_widget::<Combo, _>(k.id, |w, ctx| w.set_enabled(ctx, diatonic));
            }
            if let Some(s) = self.switches.iter().find(|s| s.index == SCALE) {
                ui.with_widget::<Segments, _>(s.id, |w, ctx| w.set_enabled(ctx, diatonic));
            }
            let format = if diatonic {
                diatonic_label
            } else {
                fixed_label
            };
            for k in self.knobs.iter().filter(|k| STEPS.contains(&k.index)) {
                ui.with_widget::<Knob, _>(k.id, |w, ctx| w.set_format(ctx, format));
            }
        }
        let count = voice_count(&p);
        (self.heard, self.intervals) = self.tracked();
        let scale = if scale_of(&p) == super::Scale::Major {
            "major"
        } else {
            "minor"
        };
        let key = KEY_LABELS[(p[KEY] as f32).clamp(0.0, 11.0) as usize];
        let shown = Shown {
            diatonic,
            count,
            key_line: format!("in {key} {scale}"),
            heard: self.heard.is_some(),
            lines: readout(&p, self.heard, self.intervals),
            mode_text: mode_text(diatonic).into(),
        };
        if let Some(g) = self.ground {
            ui.with_widget::<Ground, _>(g, |w, ctx| w.set(ctx, shown));
        }
    }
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

impl EditorApp for HarmoniserApp {
    fn build(&mut self, ui: &mut Ui, size: Size, scale: f32) -> WindowKey {
        self.theme.apply(ui, &self.context);
        let key = ui.add_window(Container::with_background(tokens::PANEL), size, scale);
        let root = ui.root(key).expect("the window just added");
        let g = Geometry::of(size);
        let fill = Style {
            size: TaffySize {
                width: percent(1.0),
                height: percent(1.0),
            },
            ..Style::DEFAULT
        };
        self.ground = ui.add_child_styled(root, Ground::default(), fill);

        self.add_switch(ui, MODE, &super::MODE_LABELS, g.mode);
        let v = self.context.value(KEY);
        let list = Combo::new(&KEY_LABELS, v.round().max(0.0) as usize)
            .with_tooltip("Key")
            .with_label("Key");
        if let Some(id) = self.place(ui, list, g.key, None) {
            self.key = Some(Bound {
                id,
                index: KEY,
                shown: v,
            });
        }
        self.add_switch(ui, SCALE, &super::SCALE_LABELS, g.scale);
        // The latency is what the setting buys and costs, so it is what the buttons say.
        self.add_switch(ui, QUALITY, &["30 ms", "60 ms", "120 ms"], g.quality);
        self.add_switch(ui, VOICES, &["1", "2", "3", "4"], g.voices);

        for v in 0..MAX_VOICES {
            let on = Some(v);
            // The interval's middle is the note itself.
            self.add_knob(
                ui,
                knob(STEPS[v], "INTERVAL", fixed_label, true),
                g.interval[v],
                on,
            );
            self.add_knob(
                ui,
                knob(LEVELS[v], "LEVEL", level_label, false),
                g.level[v],
                on,
            );
            self.add_knob(ui, knob(PANS[v], "PAN", pan_label, true), g.pan[v], on);
        }
        self.add_knob(ui, knob(MIX, "MIX", percent_of, false), g.mix, None);
        self.add_knob(ui, knob(OUTPUT, "OUTPUT", db_label, true), g.output, None);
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
            } else if let Some(n) = self.switches.iter().position(|s| s.id == source) {
                if let Some(SegmentChosen(i)) = action.get::<SegmentChosen>() {
                    let index = self.switches[n].index;
                    self.write(index, segment_value(index, *i));
                }
            } else if self.key.is_some_and(|k| k.id == source)
                && let Some(ComboAction::Selected(i)) = action.get::<ComboAction>()
            {
                self.write(KEY, *i as f64);
            }
        }
        self.refresh(ui);
    }

    fn poll(&mut self) -> bool {
        let moved = |b: &Bound| self.context.value(b.index) != b.shown;
        self.knobs.iter().any(moved)
            || self.switches.iter().any(moved)
            || self.key.as_ref().is_some_and(moved)
            || self.tracker_moved()
            || self.theme.due(&self.context)
    }
}
