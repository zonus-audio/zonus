//! The formant filter's editor (C++ `FormantView`): the sweep source and the three vowels across
//! the top; the bank's response where the morph is now, each peak marked with its frequency; under
//! it the vowel track, the morph a handle dragged while the source is Manual; then two rows of
//! knobs. The detector's banner shows over the plot while it listens elsewhere.
//!
//! Beyond the C++ view, which left the detector's parameters to nothing: SC EXT and SC LISTEN in a
//! row under the track and SC HP among the knobs, so every parameter has a control.

use zonus_device_sdk::EditorContext;
use zonus_device_ui::parts::{Palette, bold_text_in, text_in};
use zonus_ui::{
    Border, CursorIcon, EventCtx, Knob, LayoutCtx, PaintCtx, Point, PointerButton, PointerEvent,
    PointerKind, Rect, Size, TextLayout, Ui, Widget, WidgetCtx,
};

use super::{
    ATTACK, CONTROL, DEPTH, FORMANTS, MIX, MORPH_SLOT, OUTPUT, RATE, RELEASE, RESO, SC_EXT,
    SC_FREQ, SC_LISTEN, SENS, SOURCE, V1, V2, V3, VOWEL_NAMES, VOWELS, formants_at, resonance_to_q,
    response_db, vowels,
};
use crate::compressor::editor::db_label;
use crate::crossover::editor::{ACCENT_LIGHT, handle};
use crate::dynamics::detector;
use crate::editor_kit::{
    KitApp, KitEditor, KnobItem, Layout, Picture, PictureEdit, TopItem, hertz_2, percent_of,
};
use crate::filter::{SOURCES, Source, source_of};
use crate::vocoder::editor::ms_label;

const AXIS_LO: f32 = 80.0;
const AXIS_HI: f32 = 8000.0;
const DB_TOP: f32 = 18.0;
const DB_FLOOR: f32 = -42.0;
const TRACK_H: f32 = 26.0;
const SCALE_H: f32 = 13.0;

fn hz_label(hz: f32) -> String {
    if hz >= 1000.0 {
        format!("{:.1} kHz", hz / 1000.0)
    } else {
        format!("{} Hz", hz.round())
    }
}

fn reso_label(v: f64) -> String {
    if v < 0.02 {
        "open".into()
    } else {
        format!("Q {:.1}", resonance_to_q(v as f32))
    }
}

fn depth_label(v: f64) -> String {
    if v < 0.02 {
        "off".into()
    } else {
        percent_of(v)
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

static LAYOUT: Layout = Layout {
    size: (680, 422),
    top: &[
        TopItem::Combo {
            index: SOURCE,
            labels: &SOURCES,
            width: 94.0,
            tooltip: "What moves the morph. The guide expects a pedal or an LFO on this control, \
                      and a formant filter that never moves is a novelty",
        },
        TopItem::Gap(10.0),
        TopItem::Combo {
            index: V1,
            labels: &VOWEL_NAMES,
            width: 150.0,
            tooltip: "The vowel at the anticlockwise end of the morph",
        },
        TopItem::Gap(4.0),
        TopItem::Combo {
            index: V2,
            labels: &VOWEL_NAMES,
            width: 150.0,
            tooltip: "...at noon",
        },
        TopItem::Gap(4.0),
        TopItem::Combo {
            index: V3,
            labels: &VOWEL_NAMES,
            width: 150.0,
            tooltip: "...and fully clockwise",
        },
    ],
    controls: &[
        TopItem::Switch {
            index: SC_EXT,
            label: "SC EXT",
            width: 70.0,
            tooltip: "Follow the sidechain input's level instead of the signal passing through \
                      (the envelope source only)",
        },
        TopItem::Gap(4.0),
        TopItem::Switch {
            index: SC_LISTEN,
            label: "SC LISTEN",
            width: 86.0,
            tooltip: "Monitor what the detector hears, so you can set the high-pass by ear",
        },
    ],
    controls_right: true,
    upper_knobs: &[&[
        knob(CONTROL, "CONTROL", percent_of, false),
        knob(RESO, "RESONANCE", reso_label, false),
        knob(DEPTH, "DEPTH", depth_label, false),
        knob(RATE, "RATE", hertz_2, false),
        knob(SENS, "SENS", db_label, true),
    ]],
    knobs: &[
        knob(ATTACK, "ATTACK", ms_label, false),
        knob(RELEASE, "RELEASE", ms_label, false),
        knob(MIX, "MIX", percent_of, false),
        knob(OUTPUT, "OUTPUT", db_label, true),
        knob(SC_FREQ, "SC HP", detector::hz_label, false),
    ],
    knob_inset: 3.0,
    margin: 10.0,
    meters: 1,
};

pub static EDITOR: KitEditor<VowelView> = KitEditor {
    layout: &LAYOUT,
    hook: Some(after_update),
};

/// CONTROL reads as the vowel it is nearest (C++: the name, two spaces, the position).
fn after_update(app: &mut KitApp<VowelView>, ui: &mut Ui) {
    let v = vowels(&crate::gate::values_of(&app.context));
    if let Some(id) = app.knob_of(CONTROL) {
        ui.with_widget::<Knob, _>(id, |k, ctx| {
            k.set_format(ctx, move |t| {
                let which = if t < 0.25 {
                    0
                } else if t < 0.75 {
                    1
                } else {
                    2
                };
                format!("{}  {}%", VOWELS[v[which]].name, (t * 100.0).round())
            });
        });
    }
}

/// The plot, the track and the banner.
pub struct VowelView {
    params: Vec<f64>,
    morph: f32,
    rate: f64,
    dragging: bool,
    peak_labels: Vec<TextLayout>,
    scale: Vec<(TextLayout, f32)>,
    names: Vec<TextLayout>,
    driven: Option<TextLayout>,
    banner: Option<(TextLayout, bool)>,
}

pub struct Areas {
    pub plot: Rect,
    pub track: Rect,
}

impl VowelView {
    pub fn areas(size: Size) -> Areas {
        // C++: the track 26 px above the knobs' room, the scale's 13 px between it and the plot.
        let track = Rect::new(0.0, size.h - 4.0 - TRACK_H, size.w, TRACK_H);
        let plot = Rect::new(0.0, 0.0, size.w, (track.y - 10.0 - SCALE_H).max(1.0));
        Areas { plot, track }
    }

    fn x_for(r: Rect, hz: f32) -> f32 {
        let t = (hz.clamp(AXIS_LO, AXIS_HI).log10() - AXIS_LO.log10())
            / (AXIS_HI.log10() - AXIS_LO.log10());
        r.x + t * r.w
    }

    fn hz_for(r: Rect, x: f32) -> f32 {
        let t = ((x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
        10f32.powf(AXIS_LO.log10() + t * (AXIS_HI.log10() - AXIS_LO.log10()))
    }

    fn y_for(r: Rect, db: f32) -> f32 {
        r.y + (DB_TOP - db) / (DB_TOP - DB_FLOOR) * r.h
    }

    fn x_for_morph(track: Rect, t: f32) -> f32 {
        track.x + t.clamp(0.0, 1.0) * track.w
    }

    pub fn morph(&self) -> f32 {
        self.morph
    }

    fn manual(&self) -> bool {
        source_of(self.params[SOURCE]) == Source::Manual
    }

    fn drag_to(&self, ctx: &mut EventCtx, track: Rect, p: Point) {
        let t = ((p.x - track.x) / track.w.max(1.0)).clamp(0.0, 1.0);
        ctx.submit(PictureEdit::Set(CONTROL, f64::from(t)));
    }
}

impl Picture for VowelView {
    fn new(device: &EditorContext) -> Self {
        let params = crate::gate::values_of(device);
        Self {
            morph: params[CONTROL] as f32,
            params,
            rate: device.sample_rate().unwrap_or(48_000.0),
            dragging: false,
            peak_labels: Vec::new(),
            scale: Vec::new(),
            names: Vec::new(),
            driven: None,
            banner: None,
        }
    }

    fn refresh(&mut self, ctx: &mut WidgetCtx, device: &EditorContext) {
        let now = crate::gate::values_of(device);
        if now != self.params {
            self.params = now;
            ctx.request_layout();
            ctx.request_paint();
        }
        let m = device.meter(MORPH_SLOT);
        // Before the device has run, the knob is where the morph is.
        let m = if device.sample_rate().is_some() {
            m
        } else {
            self.params[CONTROL] as f32
        };
        if (m - self.morph).abs() > 0.0015 {
            self.morph = m;
            ctx.request_layout();
            ctx.request_paint();
        }
        self.rate = device.sample_rate().unwrap_or(48_000.0);
    }
}

impl Widget for VowelView {
    fn theme_changed(&mut self, ctx: &mut WidgetCtx) {
        ctx.request_layout();
    }

    fn on_pointer(&mut self, ctx: &mut EventCtx, e: &PointerEvent) {
        let (p, size) = (ctx.local(e.pos), ctx.size());
        let track = Self::areas(size).track;
        let near = Rect::new(track.x, track.y - 6.0, track.w, track.h + 12.0);
        match e.kind {
            PointerKind::Down(PointerButton::Primary) if self.manual() && near.contains(p) => {
                self.dragging = true;
                ctx.capture_pointer();
                ctx.submit(PictureEdit::Begin(CONTROL));
                self.drag_to(ctx, track, p);
                ctx.set_handled();
                ctx.request_paint();
            }
            PointerKind::Move => {
                if self.dragging {
                    self.drag_to(ctx, track, p);
                    ctx.set_handled();
                } else {
                    ctx.set_cursor(
                        (self.manual() && near.contains(p)).then_some(CursorIcon::EwResize),
                    );
                }
            }
            PointerKind::Up(PointerButton::Primary) if self.dragging => {
                self.dragging = false;
                ctx.release_pointer();
                ctx.submit(PictureEdit::End(CONTROL));
                ctx.set_handled();
                ctx.request_paint();
            }
            _ => {}
        }
    }

    fn layout(&mut self, ctx: &mut LayoutCtx, _: Size) {
        let pal = Palette::of(ctx.theme());
        let peaks = formants_at(vowels(&self.params), self.morph);
        self.peak_labels = (0..FORMANTS)
            .map(|i| {
                bold_text_in(
                    ctx,
                    &format!("F{}  {}", i + 1, hz_label(peaks[i])),
                    8.5,
                    pal.marker,
                )
            })
            .collect();
        self.scale = [100.0f32, 500.0, 1000.0, 5000.0]
            .iter()
            .map(|hz| (text_in(ctx, &hz_label(*hz), 8.5, pal.text_dim), *hz))
            .collect();
        self.names = vowels(&self.params)
            .iter()
            .map(|v| bold_text_in(ctx, VOWELS[*v].name, 9.5, pal.text_dim))
            .collect();
        let driven = match source_of(self.params[SOURCE]) {
            Source::Manual => "drag",
            Source::Lfo => "driven by the LFO",
            Source::Envelope => "driven by the envelope",
        };
        self.driven = Some(text_in(ctx, driven, 8.5, pal.text_dim));
        let (listen, ext) = (self.params[SC_LISTEN] >= 0.5, self.params[SC_EXT] >= 0.5);
        self.banner = (listen || ext).then(|| {
            let text = if listen {
                "SIDECHAIN LISTEN \u{2014} monitoring the detector, not the output"
            } else {
                "EXTERNAL SIDECHAIN \u{2014} the detector is listening to another track"
            };
            (bold_text_in(ctx, text, 10.5, pal.panel), listen)
        });
    }

    fn paint(&mut self, ctx: &mut PaintCtx) {
        let pal = Palette::of(ctx.theme());
        let Areas { plot, track } = Self::areas(ctx.size());
        let frame = |ctx: &mut PaintCtx, r: Rect| {
            ctx.stroke(
                r,
                0.0,
                Border {
                    width: 1.0,
                    colour: pal.divider,
                },
            );
        };
        ctx.fill(plot, pal.well);
        for hz in [100.0f32, 200.0, 500.0, 1000.0, 2000.0, 5000.0] {
            let x = Self::x_for(plot, hz).floor();
            ctx.fill(
                Rect::new(x, plot.y, 1.0, plot.h),
                pal.divider.with_alpha(102),
            );
        }
        for db in [12.0f32, 0.0, -12.0, -24.0] {
            let y = Self::y_for(plot, db).floor();
            ctx.fill(
                Rect::new(plot.x, y, plot.w, 1.0),
                pal.divider.with_alpha(102),
            );
        }
        ctx.push_clip(plot, 0.0);
        let curve: Vec<Point> = (0..=plot.w as usize)
            .step_by(2)
            .map(|px| {
                let x = plot.x + px as f32;
                let db = response_db(&self.params, self.morph, Self::hz_for(plot, x), self.rate);
                Point::new(x, Self::y_for(plot, db))
            })
            .collect();
        ctx.polyline(&curve, 3.4, pal.accent.with_alpha(64));
        ctx.polyline(&curve, 1.6, pal.accent);
        let peaks = formants_at(vowels(&self.params), self.morph);
        for (i, hz) in peaks.iter().enumerate() {
            let x = Self::x_for(plot, *hz);
            ctx.fill(
                Rect::new(x.floor(), plot.y, 1.0, plot.h),
                pal.marker.with_alpha(140),
            );
            if let Some(t) = self.peak_labels.get(i) {
                ctx.text(
                    t,
                    Point::new(
                        (x - t.width() / 2.0).round(),
                        plot.y + 4.0 + i as f32 * 11.0,
                    ),
                );
            }
        }
        ctx.pop_clip();
        frame(ctx, plot);
        for (t, hz) in &self.scale {
            let x = Self::x_for(plot, *hz);
            ctx.text(
                t,
                Point::new((x - t.width() / 2.0).round(), plot.y + plot.h + 2.0),
            );
        }
        if let Some((b, listening)) = &self.banner {
            let band = Rect::new(plot.x + 1.0, plot.y + 1.0, plot.w - 2.0, 16.0);
            let c = if *listening {
                pal.accent.with_alpha(191)
            } else {
                pal.marker.with_alpha(179)
            };
            ctx.fill(band, c);
            ctx.text(
                b,
                Point::new(
                    (band.x + (band.w - b.width()) / 2.0).round(),
                    (band.y + (band.h - b.height()) / 2.0).round(),
                ),
            );
        }

        ctx.fill(track, pal.well);
        frame(ctx, track);
        let mid = (track.y + track.h / 2.0).floor();
        ctx.fill(
            Rect::new(track.x + 2.0, mid, track.w - 4.0, 1.0),
            pal.divider,
        );
        for (i, t) in self.names.iter().enumerate() {
            let x = Self::x_for_morph(track, 0.5 * i as f32);
            ctx.fill(
                Rect::new(x.floor(), track.y + 3.0, 1.0, track.h - 6.0),
                pal.divider,
            );
            let left = match i {
                0 => x + 2.0,
                2 => x - 2.0 - t.width(),
                _ => x - t.width() / 2.0,
            };
            ctx.text(t, Point::new(left.round(), track.y + 2.0));
        }
        let colour = if self.manual() {
            ACCENT_LIGHT
        } else {
            pal.play
        };
        handle(
            ctx,
            Point::new(Self::x_for_morph(track, self.morph), mid),
            self.dragging,
            colour,
            6.0,
        );
        if let Some(t) = &self.driven {
            ctx.text(
                t,
                Point::new(
                    track.x + track.w - 5.0 - t.width(),
                    track.y + track.h - 2.0 - t.height(),
                ),
            );
        }
    }
}
