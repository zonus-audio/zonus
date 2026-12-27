//! The Inspector, wired (C++ `InspectorPanel` in `MainComponent`): it follows the selection and the
//! project, shows `inspector::scene`, and makes its edits through `inspector::apply`, one undo step
//! each. The model is `zonus-app-core`'s `inspector`.

use zonus_app_core::inspector::{Inspected, InspectorEdit, apply, inspected, scene, take_place};
use zonus_app_core::routing_menus;
use zonus_app_ui::menu_button::MenuButtonAction;
use zonus_box::{HistoryMark, Uuid};
use zonus_ui::Ui;

use super::super::ZonusApp;

/// What the Inspector last showed.
#[derive(Default)]
pub struct InspectorState {
    shown: Option<(HistoryMark, Inspected, Option<zonus_ui::WidgetId>)>,
    /// The "Other..." width prompt open, and the tracks it sets (the Inspector's track, or a
    /// header menu's).
    width_prompt: Option<(zonus_ui::WidgetId, Vec<Uuid>)>,
    /// The colour picker open on a track's or a clip's colour: set live, one undo step.
    colour_pick: Option<zonus_app_core::colour_pick::ColourPick>,
}

impl ZonusApp {
    fn inspector_view(&self) -> Option<&zonus_app_ui::inspector_view::InspectorView> {
        self.views[..]
            .get(self.main_view().unwrap_or(usize::MAX))
            .and_then(|(_, v)| v.inspector.as_ref())
    }

    /// The Inspector as the selection and the project are now; nothing when that has not changed.
    pub(crate) fn follow_inspector(&mut self, ui: &mut Ui) {
        let Some(view) = self.inspector_view() else {
            return;
        };
        let what = inspected(&self.view, &self.session.project);
        let mark = self.session.project.graph().history_mark();
        let key = (mark, what, Some(view_id(view)));
        if self.fx.inspector.shown == Some(key) {
            return;
        }
        self.fx.inspector.shown = Some(key);
        let busses = self.audio_settings.input_busses.clone();
        let mut s = scene(&self.session.project, &self.view, what, &busses);
        // A take's solo auditions its lane: transient, the engine's (C++ `toggleLaneSolo`).
        if let Inspected::Take(t) = what
            && let Some((group, lane)) = take_place(&self.session.project, t)
        {
            s.soloed = Some(self.audio.handle.is_lane_soloed(group, lane));
        }
        if let Some(view) = self.inspector_view() {
            view.show(ui, &s);
        }
    }

    /// An edit of the Inspector's; whether `action` was one.
    pub(crate) fn inspector_action(&mut self, ui: &mut Ui, action: &zonus_ui::Action) -> bool {
        if let Some((argb, done)) = self.inspector_view().and_then(|v| v.colour_picked(action))
            && self.inspector_colour(ui, argb, done)
        {
            return true;
        }
        if self
            .inspector_view()
            .is_some_and(|v| v.normalize_pressed(action))
        {
            if let Inspected::Clip(c) = inspected(&self.view, &self.session.project) {
                self.normalize_clips(ui, &[c]);
                self.fx_edited(ui);
            }
            return true;
        }
        if let Some(button) = self
            .inspector_view()
            .and_then(|v| v.colours_pressed(action))
        {
            use zonus_app_core::waveform_colours::ColoursTarget;
            let target = match inspected(&self.view, &self.session.project) {
                Inspected::Track(t) => ColoursTarget::Tracks(vec![t]),
                Inspected::Clip(c) => ColoursTarget::Clips(vec![c]),
                _ => return true,
            };
            let at = ui.rect(button).unwrap_or_default();
            // Under the button, in the window's coordinates.
            let at = zonus_ui::Rect::new(at.x, at.y + at.h, 1.0, 1.0);
            self.open_colours_at(ui, button, at, target);
            return true;
        }
        if let Some((input, a)) = self.inspector_view().and_then(|v| v.routing_action(action)) {
            self.inspector_routing(ui, input, a);
            return true;
        }
        if let Some(edit) = self.inspector_view().and_then(|v| v.live_value(action)) {
            self.inspector_live(edit);
            return true;
        }
        let Some(edit) = self.inspector_view().and_then(|v| v.on_action(action)) else {
            return false;
        };
        let what = inspected(&self.view, &self.session.project);
        if let (InspectorEdit::Soloed(_), Inspected::Take(t)) = (&edit, what) {
            if let Some((group, lane)) = take_place(&self.session.project, t)
                && let Err(e) = self.audio.handle.toggle_lane_solo(group, lane)
            {
                self.status(ui, &e);
            }
            // The row's S in the open folder says the same.
            if let Some((group, _)) = take_place(&self.session.project, t) {
                let soloed = self.audio.handle.soloed_lanes(group);
                self.arrangement.lane_solos.insert(group, soloed);
                self.show_arrangement(ui);
            }
            // Nothing in the project changed: shown again all the same.
            self.fx.inspector.shown = None;
            self.follow_inspector(ui);
            return true;
        }
        if edit == InspectorEdit::ChannelsOther {
            self.ask_track_width(ui, what);
            return true;
        }
        // Solo with the exclusive role's modifier held solos this track alone, as the header's
        // S does (C++ `onExclusive`).
        if let (InspectorEdit::Soloed(_), Inspected::Track(t)) = (&edit, what) {
            let mods = zonus_app_ui::convert::mods(&ui.modifiers());
            if self
                .held(mods)
                .is(zonus_app_core::keymap_defaults::role::SOLO_EXCLUSIVE)
            {
                self.session.project.set_track_solo_exclusive(t);
                self.fx_edited(ui);
                return true;
            }
        }
        if apply(&mut self.session.project, what, edit) {
            self.fx_edited(ui);
        }
        true
    }

    /// A track's or a clip's colour as its picker moves (C++ `previewColour`): set live, every
    /// change folded into one undo step (lane A's `ColourPick`). False for a selection with no
    /// colour (a take).
    pub(crate) fn inspector_colour(&mut self, ui: &mut Ui, argb: u32, done: bool) -> bool {
        use zonus_app_core::colour_pick::{ColourPick, ColourTarget};
        let target = match inspected(&self.view, &self.session.project) {
            Inspected::Track(t) => ColourTarget::Track(t),
            Inspected::Clip(c) => ColourTarget::Clip(c),
            Inspected::Comp(g) => ColourTarget::Comp(g),
            _ => return false,
        };
        let pick = match self.fx.inspector.colour_pick {
            Some(p) if p.target == target => p,
            // Started on what the swatch showed (a clip with none shows its track's).
            _ => {
                let what = inspected(&self.view, &self.session.project);
                let busses = self.audio_settings.input_busses.clone();
                let shown = scene(&self.session.project, &self.view, what, &busses).colour;
                ColourPick::begin(&self.session.project, target, shown.unwrap_or(0))
            }
        };
        pick.changed(&mut self.session.project, argb);
        self.fx.inspector.colour_pick = (!done).then_some(pick);
        self.refresh_arrangement(ui);
        self.show_mixer(ui);
        true
    }

    /// "Other..." in the channels picker: a width typed into a prompt (C++ `promptChannelCount`).
    fn ask_track_width(&mut self, ui: &mut Ui, what: Inspected) {
        let Inspected::Track(t) = what else {
            return;
        };
        let Some(view) = self.inspector_view() else {
            return;
        };
        let at_id = view.summary_id();
        let at = ui.rect(at_id).unwrap_or_default();
        let anchor = zonus_ui::Rect::new(at.x, at.y, at.w, 0.0);
        self.ask_tracks_width(ui, at_id, anchor, vec![t]);
    }

    /// A width typed for `tracks` in a prompt under `anchor` of widget `at` (C++
    /// `promptChannelCount`): the Inspector's Other..., and a track header menu's.
    pub(crate) fn ask_tracks_width(
        &mut self,
        ui: &mut Ui,
        at: zonus_ui::WidgetId,
        anchor: zonus_ui::Rect,
        tracks: Vec<Uuid>,
    ) {
        let Some(&first) = tracks.first() else {
            return;
        };
        let p = &self.session.project;
        let title = if tracks.len() > 1 {
            "Channels of the selected tracks".to_string()
        } else {
            format!("Channels of \"{}\"", p.track_name(first))
        };
        let current = p.track_channels(first).to_string();
        let prompt = zonus_ui::Prompt::new(title, "2 to 64", current);
        if let Some(id) = ui.open_popup(at, prompt, anchor, zonus_ui::Placement::Below) {
            self.fx.inspector.width_prompt = Some((id, tracks));
        }
    }

    /// The width prompt's answer; whether `action` was it. A text that is not a width from 2 to
    /// 64 changes nothing.
    pub(crate) fn inspector_prompt_action(
        &mut self,
        ui: &mut Ui,
        action: &zonus_ui::Action,
    ) -> bool {
        let Some((id, tracks)) = self.fx.inspector.width_prompt.clone() else {
            return false;
        };
        if action.source != id {
            return false;
        }
        let Some(p) = action.get::<zonus_ui::PromptAction>() else {
            return false;
        };
        self.fx.inspector.width_prompt = None;
        if let zonus_ui::PromptAction::Committed(typed) = p {
            use zonus_model::timeline::{MAX_TRACK_CHANNELS, MIN_TRACK_CHANNELS};
            let n = zonus_model::channel_choices::channel_count_from_text(
                typed,
                MIN_TRACK_CHANNELS,
                MAX_TRACK_CHANNELS,
            );
            if n > 0 {
                self.session.project.set_tracks_channels(&tracks, n);
                self.fx_edited(ui);
            }
        }
        true
    }
}

fn view_id(view: &zonus_app_ui::inspector_view::InspectorView) -> zonus_ui::WidgetId {
    view.summary_id()
}

impl ZonusApp {
    /// A track's slider value while it drags, onto the engine only (as the mixer's fader); the
    /// release commits it. A clip's gain has no live value in the engine and waits for the release.
    fn inspector_live(&mut self, edit: InspectorEdit) {
        let Inspected::Track(track) = inspected(&self.view, &self.session.project) else {
            return;
        };
        let Some(p) = self.audio.handle.track_params(track) else {
            return;
        };
        match edit {
            InspectorEdit::Gain(v) => p.set_gain(v),
            InspectorEdit::Pan(v) => p.set_pan(v),
            InspectorEdit::Width(v) => p.set_width(v),
            _ => {}
        }
    }

    /// The Inspector's Input and Output buttons: the routing panel's menus (lane J's
    /// `routing_menus`), and their items done on the inspected track.
    fn inspector_routing(&mut self, ui: &mut Ui, input: bool, a: MenuButtonAction) {
        let Inspected::Track(track) = inspected(&self.view, &self.session.project) else {
            return;
        };
        let l = self.routing_lists();
        match a {
            MenuButtonAction::Open => {
                let p = &self.session.project;
                let rows = if input {
                    routing_menus::input_menu(p, track, &l.in_busses, &l.sources)
                } else {
                    routing_menus::output_menu(p, track, &l.out_busses, &l.ports)
                };
                if let Some(v) = self.inspector_view() {
                    v.show_routing_menu(ui, input, &rows);
                }
            }
            MenuButtonAction::Chosen(id) => {
                let p = &mut self.session.project;
                if routing_menus::perform(
                    p,
                    track,
                    id,
                    &l.in_busses,
                    &l.sources,
                    &l.out_busses,
                    &l.ports,
                ) {
                    self.fx_edited(ui);
                }
            }
        }
    }
}
