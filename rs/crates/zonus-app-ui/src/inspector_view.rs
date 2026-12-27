//! The Inspector panel (C++ `InspectorPanel`): the rows of what is selected, as
//! `zonus-app-core`'s `inspector::scene` says -- a row is shown when its value is there -- and the
//! edits made in them. A slider's or a fade's value is committed once, when it is let go.

use zonus_app_core::inspector::{
    Fade, InspectorEdit, InspectorScene, WAVEFORMS, track_width_choices, track_width_label,
};
use zonus_app_core::strip_math::{
    fader_mid_gain, fader_top_gain, gain_db_label, pan_label, parse_db_to_gain, parse_pan_label,
    parse_width_label, width_label,
};
use zonus_ui::taffy::prelude::*;
use zonus_ui::{
    Action, Button, Colour, ColourAction, ColourSwatch, Combo, ComboAction, Container, FieldAction,
    Label, NumberAction, NumberEntry, Slider, TextField, ToggleAction, Ui, ValueAction, ValueRange,
    WidgetId,
};

use crate::arrangement::{grow, grow_row};
use crate::fx_theme::tokens as t;
use crate::menu_button::{MenuButton, MenuButtonAction};
use crate::presets_tab_view::set_hidden;

/// The fade shapes, the clip menu's own list (C++ `kFadeCurveNames`).
use zonus_app_core::clip_menu::FADE_SHAPES as CURVES;
const RATINGS: [&str; 6] = [
    "No rating",
    "\u{2605}",
    "\u{2605}\u{2605}",
    "\u{2605}\u{2605}\u{2605}",
    "\u{2605}\u{2605}\u{2605}\u{2605}",
    "\u{2605}\u{2605}\u{2605}\u{2605}\u{2605}",
];

pub struct InspectorView {
    summary: WidgetId,
    summary_text: WidgetId,
    rows: Rows,
    name: WidgetId,
    colour: WidgetId,
    gain: WidgetId,
    gain_label: WidgetId,
    mute: WidgetId,
    phase: WidgetId,
    pan: WidgetId,
    pan_label: WidgetId,
    width: WidgetId,
    width_label: WidgetId,
    channels: WidgetId,
    solo: WidgetId,
    reverse: WidgetId,
    fade_in: (WidgetId, WidgetId),
    fade_out: (WidgetId, WidgetId),
    comp: WidgetId,
    rating: WidgetId,
    input: WidgetId,
    output: WidgetId,
    channel_mode: WidgetId,
    waveform: WidgetId,
    colours: WidgetId,
    /// A clip's Normalize, beside its gain.
    normalize: WidgetId,
    /// The Pan and Width captions, which say "1/2" on a track wider than two.
    pair_captions: (WidgetId, WidgetId),
    /// The fades as last shown, for an edit of one half.
    fades: std::cell::Cell<(Fade, Fade)>,
    /// The widths the channels picker shows, by item.
    widths: std::cell::RefCell<Vec<i32>>,
    /// The track's solo-safe as last shown, for a right click's toggle.
    solo_safe: std::cell::Cell<bool>,
}

/// The rows, by what they hold, to show and hide.
struct Rows {
    name: WidgetId,
    colour: WidgetId,
    gain: WidgetId,
    flags: WidgetId,
    pan: WidgetId,
    width: WidgetId,
    channels: WidgetId,
    solo: WidgetId,
    reverse: WidgetId,
    fade_in: WidgetId,
    fade_out: WidgetId,
    comp: WidgetId,
    rating: WidgetId,
    routing: WidgetId,
    channel_mode: WidgetId,
    waveform: WidgetId,
    colours: WidgetId,
}

fn row(h: f32) -> Style {
    Style {
        align_items: AlignItems::CENTER,
        gap: zonus_ui::taffy::Size {
            width: length(6.0),
            height: length(0.0),
        },
        flex_shrink: 0.0,
        ..grow_row(Some(h))
    }
}

fn fixed(w: f32, h: f32) -> Style {
    Style {
        size: zonus_ui::taffy::Size {
            width: length(w),
            height: length(h),
        },
        flex_shrink: 0.0,
        ..Style::DEFAULT
    }
}

fn caption(ui: &mut Ui, parent: WidgetId, text: &str) -> Option<WidgetId> {
    ui.add_child_styled(
        parent,
        Label::new(text).with_token(t::SMALL),
        fixed(60.0, 20.0),
    )
}

/// A read-out's text, set only when it differs (never under the person's typing).
fn set_field(ui: &mut Ui, id: WidgetId, text: &str) {
    ui.with_widget::<TextField, _>(id, |f, ctx| {
        if f.text() != text {
            f.set_text(ctx, text);
        }
    });
}

fn ms_label(v: f64) -> String {
    format!("{v:.0} ms")
}

impl InspectorView {
    /// The panel inside `parent` (the dock's panel), which becomes a column.
    pub fn build(ui: &mut Ui, parent: WidgetId) -> Option<Self> {
        ui.set_style(
            parent,
            Style {
                display: Display::Flex,
                flex_direction: FlexDirection::Column,
                padding: zonus_ui::taffy::Rect::length(8.0),
                gap: zonus_ui::taffy::Size {
                    width: length(0.0),
                    height: length(6.0),
                },
                ..grow()
            },
        );
        let summary = ui.add_child_styled(parent, Container::new().clipped(), row(20.0))?;
        let summary_text = ui.add_child(summary, Label::new("").with_token(t::SMALL))?;
        let r_name = ui.add_child_styled(parent, Container::new().clipped(), row(24.0))?;
        caption(ui, r_name, "Name")?;
        let name = ui.add_child_styled(r_name, TextField::new(""), grow())?;
        let r_colour = ui.add_child_styled(parent, Container::new().clipped(), row(22.0))?;
        caption(ui, r_colour, "Colour")?;
        let colour = ui.add_child_styled(
            r_colour,
            ColourSwatch::new(Colour::rgb(0x808080)),
            fixed(40.0, 18.0),
        )?;
        let r_gain = ui.add_child_styled(parent, Container::new().clipped(), row(22.0))?;
        caption(ui, r_gain, "Gain")?;
        let gain = ui.add_child_styled(
            r_gain,
            // The fader law the mixer's faders use (C++ `setFaderRange`): -8 dB half way along,
            // the top at +6 dB, a dB-like taper between.
            Slider::horizontal(
                "Gain",
                ValueRange::new(0.0, f64::from(fader_top_gain()), 1.0)
                    .with_mid(f64::from(fader_mid_gain())),
                1.0,
            ),
            // Narrowing to nothing rather than its own width: the row's buttons keep their room.
            Style {
                min_size: zonus_ui::taffy::Size {
                    width: length(0.0),
                    height: auto(),
                },
                ..grow()
            },
        )?;
        // Typed into as C++'s read-outs were: dB, C / L## / R##, a percentage.
        let gain_label = ui.add_child_styled(r_gain, TextField::new(""), fixed(64.0, 20.0))?;
        // A clip's gain set so it peaks at 0 dBFS (C++ the Inspector's Normalize).
        let normalize = ui.add_child_styled(
            r_gain,
            Button::new("Normalize")
                .compact()
                .with_tooltip("Set the clip's gain so it peaks at 0 dBFS"),
            fixed(76.0, 20.0),
        )?;
        let r_flags = ui.add_child_styled(parent, Container::new().clipped(), row(24.0))?;
        let mute = ui.add_child_styled(
            r_flags,
            Button::new("Mute").compact().latching(false),
            fixed(64.0, 22.0),
        )?;
        let phase = ui.add_child_styled(
            r_flags,
            Button::new("\u{d8} Phase").compact().latching(false),
            fixed(72.0, 22.0),
        )?;
        let r_pan = ui.add_child_styled(parent, Container::new().clipped(), row(22.0))?;
        let pan_caption = caption(ui, r_pan, "Pan")?;
        let pan = ui.add_child_styled(
            r_pan,
            Slider::horizontal("Pan", ValueRange::new(-1.0, 1.0, 0.0), 0.0),
            grow(),
        )?;
        // Typed into as C++'s read-outs were: dB, C / L## / R##, a percentage.
        let pan_l = ui.add_child_styled(r_pan, TextField::new(""), fixed(64.0, 20.0))?;
        let r_width = ui.add_child_styled(parent, Container::new().clipped(), row(22.0))?;
        let width_caption = caption(ui, r_width, "Width")?;
        let width = ui.add_child_styled(
            r_width,
            Slider::horizontal("Width", ValueRange::new(0.0, 2.0, 1.0), 1.0),
            grow(),
        )?;
        // Typed into as C++'s read-outs were: dB, C / L## / R##, a percentage.
        let width_l = ui.add_child_styled(r_width, TextField::new(""), fixed(64.0, 20.0))?;
        let r_channels = ui.add_child_styled(parent, Container::new().clipped(), row(24.0))?;
        caption(ui, r_channels, "Channels")?;
        let channels = ui.add_child_styled(
            r_channels,
            Combo::new(&["2 (stereo)"], 0).with_label("Channels"),
            grow(),
        )?;
        let r_solo = ui.add_child_styled(parent, Container::new().clipped(), row(24.0))?;
        let solo = ui.add_child_styled(
            r_solo,
            // A right click makes the track solo-safe (C++ `onToggleSafe`).
            Button::new("Solo")
                .compact()
                .latching(false)
                .reports_secondary()
                .with_tooltip("Solo; a right click keeps the track out of solo (solo-safe)"),
            fixed(64.0, 22.0),
        )?;
        let r_reverse = ui.add_child_styled(parent, Container::new().clipped(), row(24.0))?;
        let reverse = ui.add_child_styled(
            r_reverse,
            Button::new("Reverse").compact().latching(false),
            fixed(80.0, 22.0),
        )?;
        let fade_row = |ui: &mut Ui, label: &str| -> Option<(WidgetId, WidgetId, WidgetId)> {
            let r = ui.add_child_styled(parent, Container::new().clipped(), row(24.0))?;
            caption(ui, r, label)?;
            let ms = ui.add_child_styled(
                r,
                NumberEntry::new(0.0, 0.0, 60000.0)
                    .with_drag_step(1.0)
                    .with_format(ms_label),
                fixed(90.0, 22.0),
            )?;
            let curve = ui.add_child_styled(
                r,
                Combo::new(&CURVES, 0).with_label(format!("{label} curve")),
                grow(),
            )?;
            Some((r, ms, curve))
        };
        let (r_fin, fin_ms, fin_curve) = fade_row(ui, "Fade in")?;
        let (r_fout, fout_ms, fout_curve) = fade_row(ui, "Fade out")?;
        let r_comp = ui.add_child_styled(parent, Container::new().clipped(), row(24.0))?;
        caption(ui, r_comp, "Comp")?;
        let comp = ui.add_child_styled(r_comp, Combo::new(&["A"], 0), grow())?;
        let r_rating = ui.add_child_styled(parent, Container::new().clipped(), row(24.0))?;
        caption(ui, r_rating, "Rating")?;
        let rating = ui.add_child_styled(r_rating, Combo::new(&RATINGS, 0), grow())?;
        let r_routing = ui.add_child_styled(parent, Container::new().clipped(), row(24.0))?;
        let input = MenuButton::add(ui, r_routing, "Input", grow())?;
        let output = MenuButton::add(ui, r_routing, "Output", grow())?;
        let r_channels_mode = ui.add_child_styled(parent, Container::new().clipped(), row(24.0))?;
        caption(ui, r_channels_mode, "Channels")?;
        let channel_mode =
            ui.add_child_styled(r_channels_mode, Combo::new(&["Stereo"], 0), grow())?;
        let r_wave = ui.add_child_styled(parent, Container::new().clipped(), row(24.0))?;
        caption(ui, r_wave, "Waveform")?;
        let waveform = ui.add_child_styled(r_wave, Combo::new(&WAVEFORMS, 0), grow())?;
        let r_colours = ui.add_child_styled(parent, Container::new().clipped(), row(24.0))?;
        let colours = ui.add_child_styled(
            r_colours,
            Button::new("Waveform colours\u{2026}").compact(),
            grow(),
        )?;
        Some(Self {
            summary,
            summary_text,
            rows: Rows {
                name: r_name,
                colour: r_colour,
                gain: r_gain,
                flags: r_flags,
                pan: r_pan,
                width: r_width,
                channels: r_channels,
                solo: r_solo,
                reverse: r_reverse,
                fade_in: r_fin,
                fade_out: r_fout,
                comp: r_comp,
                rating: r_rating,
                routing: r_routing,
                channel_mode: r_channels_mode,
                waveform: r_wave,
                colours: r_colours,
            },
            name,
            colour,
            gain,
            gain_label,
            mute,
            phase,
            pan,
            pan_label: pan_l,
            width,
            width_label: width_l,
            channels,
            solo,
            reverse,
            fade_in: (fin_ms, fin_curve),
            fade_out: (fout_ms, fout_curve),
            comp,
            rating,
            normalize,
            pair_captions: (pan_caption, width_caption),
            input,
            output,
            channel_mode,
            waveform,
            colours,
            fades: std::cell::Cell::new(Default::default()),
            widths: Default::default(),
            solo_safe: Default::default(),
        })
    }

    /// A widget of the panel's, telling one panel from another made later.
    pub fn summary_id(&self) -> WidgetId {
        self.summary
    }

    pub fn show(&self, ui: &mut Ui, s: &InspectorScene) {
        let r = &self.rows;
        let summary = s.summary.clone().unwrap_or_default();
        ui.with_widget::<Label, _>(self.summary_text, |l, ctx| l.set_text(ctx, summary));
        set_hidden(ui, self.summary, s.summary.is_none());
        set_hidden(ui, r.name, s.name.is_none());
        if let Some(n) = &s.name {
            ui.with_widget::<TextField, _>(self.name, |f, ctx| f.set_text(ctx, n));
        }
        set_hidden(ui, r.colour, s.colour.is_none());
        if let Some(c) = s.colour {
            let c = crate::colours::from_argb(c);
            ui.with_widget::<ColourSwatch, _>(self.colour, |w, ctx| w.set_colour(ctx, c));
        }
        set_hidden(ui, r.gain, s.gain.is_none());
        if let Some(g) = s.gain {
            ui.with_widget::<Slider, _>(self.gain, |w, ctx| w.set_value(ctx, f64::from(g)));
            let text = gain_db_label(g);
            set_field(ui, self.gain_label, &text);
        }
        set_hidden(ui, r.flags, s.muted.is_none());
        for (id, on) in [(self.mute, s.muted), (self.phase, s.phase)] {
            if let Some(on) = on {
                ui.with_widget::<Button, _>(id, |b, ctx| b.set_on(ctx, on));
            }
        }
        set_hidden(ui, r.pan, s.pan.is_none());
        if let Some(p) = s.pan {
            ui.with_widget::<Slider, _>(self.pan, |w, ctx| w.set_value(ctx, f64::from(p)));
            let text = pan_label(p);
            set_field(ui, self.pan_label, &text);
        }
        for (id, word) in [
            (self.pair_captions.0, "Pan"),
            (self.pair_captions.1, "Width"),
        ] {
            let text = if s.pair_note {
                format!("{word} 1/2")
            } else {
                word.to_string()
            };
            ui.with_widget::<Label, _>(id, |l, ctx| l.set_text(ctx, text));
        }
        set_hidden(ui, r.width, s.width.is_none());
        if let Some(w) = s.width {
            ui.with_widget::<Slider, _>(self.width, |x, ctx| x.set_value(ctx, f64::from(w)));
            let text = width_label(w);
            set_field(ui, self.width_label, &text);
        }
        set_hidden(ui, r.channels, s.channels.is_none());
        if let Some(n) = s.channels {
            // The model's widths, then "Other..." for a typed one (C++ `trackWidthChoices`).
            let widths = track_width_choices(n);
            let mut items: Vec<String> = widths.iter().map(|w| track_width_label(*w)).collect();
            items.push("Other\u{2026}".into());
            let at = widths.iter().position(|w| *w == n).unwrap_or(0);
            let refs: Vec<&str> = items.iter().map(String::as_str).collect();
            let locked = s.channels_locked;
            ui.with_widget::<Combo, _>(self.channels, |c, ctx| {
                c.set_items(ctx, &refs, at);
                c.set_enabled(ctx, !locked);
            });
            self.widths.replace(widths);
        }
        set_hidden(ui, r.solo, s.soloed.is_none());
        if let Some(on) = s.soloed {
            self.solo_safe.set(s.solo_safe == Some(true));
            let label = if s.solo_safe == Some(true) {
                "Solo (safe)"
            } else {
                "Solo"
            };
            ui.with_widget::<Button, _>(self.solo, |b, ctx| {
                b.set_on(ctx, on);
                b.set_label(ctx, label);
            });
        }
        set_hidden(ui, r.reverse, s.reversed.is_none());
        if let Some(on) = s.reversed {
            ui.with_widget::<Button, _>(self.reverse, |b, ctx| b.set_on(ctx, on));
        }
        let mut fades = self.fades.get();
        for (row, (ms, curve), fade, slot) in [
            (r.fade_in, self.fade_in, s.fade_in, 0),
            (r.fade_out, self.fade_out, s.fade_out, 1),
        ] {
            set_hidden(ui, row, fade.is_none());
            if let Some(f) = fade {
                if slot == 0 {
                    fades.0 = f;
                } else {
                    fades.1 = f;
                }
                ui.with_widget::<NumberEntry, _>(ms, |n, ctx| n.set_value(ctx, f.ms));
                let i = f.curve.clamp(0, CURVES.len() as i32 - 1) as usize;
                ui.with_widget::<Combo, _>(curve, |c, ctx| c.set_selected(ctx, i));
            }
        }
        self.fades.set(fades);
        set_hidden(ui, r.comp, s.comps.is_none());
        if let Some((labels, i)) = &s.comps {
            let items: Vec<&str> = labels.iter().map(String::as_str).collect();
            let i = *i;
            ui.with_widget::<Combo, _>(self.comp, |c, ctx| c.set_items(ctx, &items, i));
        }
        set_hidden(ui, r.routing, s.routing.is_none());
        if let Some((i, o)) = &s.routing {
            for (id, label) in [(self.input, i.clone()), (self.output, o.clone())] {
                if let Some(b) = MenuButton::button(ui, id) {
                    ui.with_widget::<Button, _>(b, |b, ctx| b.set_label(ctx, label));
                }
            }
        }
        set_hidden(ui, r.channel_mode, s.channel_mode.is_none());
        if let Some((labels, at)) = &s.channel_mode {
            let items: Vec<&str> = labels.iter().map(String::as_str).collect();
            let at = at.unwrap_or(0);
            ui.with_widget::<Combo, _>(self.channel_mode, |c, ctx| c.set_items(ctx, &items, at));
        }
        set_hidden(ui, r.waveform, s.waveform.is_none());
        if let Some(i) = s.waveform {
            let items: Vec<&str> = s.waveforms.iter().map(String::as_str).collect();
            ui.with_widget::<Combo, _>(self.waveform, |c, ctx| c.set_items(ctx, &items, i));
        }
        set_hidden(
            ui,
            self.normalize,
            !matches!(s.inspected, zonus_app_core::inspector::Inspected::Clip(_)),
        );
        // A clip's or a clip-holding track's coloured waveform: its range and hues.
        set_hidden(ui, r.colours, !s.colours_editor);
        set_hidden(ui, r.rating, s.rating.is_none());
        if let Some(n) = s.rating {
            let i = n.clamp(0, 5) as usize;
            ui.with_widget::<Combo, _>(self.rating, |c, ctx| c.set_selected(ctx, i));
        }
    }

    /// The colour swatch's picker: its colour while it is picked (false) or as it closes (true).
    pub fn colour_picked(&self, action: &Action) -> Option<(u32, bool)> {
        if action.source != self.colour {
            return None;
        }
        match action.get::<ColourAction>()? {
            ColourAction::Changed(c) => Some((crate::colours::to_argb(*c), false)),
            ColourAction::Committed(c) => Some((crate::colours::to_argb(*c), true)),
        }
    }

    /// Whether `action` is the Normalize button's press.
    pub fn normalize_pressed(&self, action: &Action) -> bool {
        action.source == self.normalize && action.get::<zonus_ui::ButtonAction>().is_some()
    }

    /// Whether `action` is the Waveform colours button's press; the button, to anchor the editor.
    pub fn colours_pressed(&self, action: &Action) -> Option<WidgetId> {
        (action.source == self.colours && action.get::<zonus_ui::ButtonAction>().is_some())
            .then_some(self.colours)
    }

    /// The Gain slider.
    pub fn gain_slider(&self) -> WidgetId {
        self.gain
    }

    /// The Gain read-out, typed into.
    pub fn gain_field(&self) -> WidgetId {
        self.gain_label
    }

    /// A slider's value while it drags (Gain, Pan or Width), for the engine; the commit comes
    /// from `on_action` on the release.
    pub fn live_value(&self, action: &Action) -> Option<InspectorEdit> {
        let Some(ValueAction::Changed(v)) = action.get::<ValueAction>() else {
            return None;
        };
        let v = *v as f32;
        match action.source {
            s if s == self.gain => Some(InspectorEdit::Gain(v)),
            s if s == self.pan => Some(InspectorEdit::Pan(v)),
            s if s == self.width => Some(InspectorEdit::Width(v)),
            _ => None,
        }
    }

    /// The Input button.
    pub fn input_button(&self) -> WidgetId {
        self.input
    }

    /// The routing buttons' presses and their menus' items: (input?, what).
    pub fn routing_action(&self, action: &Action) -> Option<(bool, MenuButtonAction)> {
        let a = action.get::<MenuButtonAction>()?;
        match action.source {
            s if s == self.input => Some((true, a.clone())),
            s if s == self.output => Some((false, a.clone())),
            _ => None,
        }
    }

    /// A routing button's menu shown.
    pub fn show_routing_menu(
        &self,
        ui: &mut Ui,
        input: bool,
        rows: &[zonus_app_core::menu_rows::MenuRow],
    ) {
        MenuButton::open(ui, if input { self.input } else { self.output }, rows);
    }

    /// The edit `action` makes, if it is the Inspector's.
    pub fn on_action(&self, action: &Action) -> Option<InspectorEdit> {
        let s = action.source;
        if s == self.solo
            && let Some(zonus_ui::ButtonAction::SecondaryPressed) =
                action.get::<zonus_ui::ButtonAction>()
        {
            return Some(InspectorEdit::SoloSafe(!self.solo_safe.get()));
        }
        if let Some(FieldAction::Committed { text, .. }) = action.get::<FieldAction>() {
            return match s {
                s if s == self.name => Some(InspectorEdit::Name(text.trim().to_string())),
                s if s == self.gain_label => parse_db_to_gain(text).map(InspectorEdit::Gain),
                s if s == self.pan_label => parse_pan_label(text).map(InspectorEdit::Pan),
                s if s == self.width_label => parse_width_label(text).map(InspectorEdit::Width),
                _ => None,
            };
        }
        if let Some(ColourAction::Committed(c)) = action.get::<ColourAction>() {
            return (s == self.colour).then(|| InspectorEdit::Colour(crate::colours::to_argb(*c)));
        }
        if let Some(ValueAction::Committed(v)) = action.get::<ValueAction>() {
            let v = *v as f32;
            return match s {
                s if s == self.gain => Some(InspectorEdit::Gain(v)),
                s if s == self.pan => Some(InspectorEdit::Pan(v)),
                s if s == self.width => Some(InspectorEdit::Width(v)),
                _ => None,
            };
        }
        if let Some(ToggleAction::Changed(on)) = action.get::<ToggleAction>() {
            return match s {
                s if s == self.mute => Some(InspectorEdit::Muted(*on)),
                s if s == self.phase => Some(InspectorEdit::Phase(*on)),
                s if s == self.solo => Some(InspectorEdit::Soloed(*on)),
                s if s == self.reverse => Some(InspectorEdit::Reversed(*on)),
                _ => None,
            };
        }
        let (fin, fout) = self.fades.get();
        if let Some(NumberAction::Committed(v)) = action.get::<NumberAction>() {
            return match s {
                s if s == self.fade_in.0 => Some(InspectorEdit::FadeIn(Fade { ms: *v, ..fin })),
                s if s == self.fade_out.0 => Some(InspectorEdit::FadeOut(Fade { ms: *v, ..fout })),
                _ => None,
            };
        }
        if let Some(ComboAction::Selected(i)) = action.get::<ComboAction>() {
            let i = *i;
            return match s {
                s if s == self.channels => {
                    let widths = self.widths.borrow();
                    Some(widths.get(i).map_or(InspectorEdit::ChannelsOther, |w| {
                        InspectorEdit::Channels(*w)
                    }))
                }
                s if s == self.fade_in.1 => Some(InspectorEdit::FadeIn(Fade {
                    curve: i as i32,
                    ..fin
                })),
                s if s == self.fade_out.1 => Some(InspectorEdit::FadeOut(Fade {
                    curve: i as i32,
                    ..fout
                })),
                s if s == self.comp => Some(InspectorEdit::Comp(i)),
                s if s == self.rating => Some(InspectorEdit::Rating(i as i32)),
                s if s == self.channel_mode => Some(InspectorEdit::ChannelMode(i)),
                s if s == self.waveform => Some(InspectorEdit::Waveform(i)),
                _ => None,
            };
        }
        None
    }
}
