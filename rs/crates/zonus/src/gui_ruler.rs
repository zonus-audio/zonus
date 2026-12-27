//! The ruler in the app (`ruler_edit`, `ruler_meter`): a drag sets the loop region live on the
//! transport and keeps it in the project on the release, a click locates, a loop edge shows the
//! resize cursor; a bar's double click opens its meter menu, and a plain click on a painted
//! signature types it; and the loop and punch regions the lanes shade.

use zonus_app_core::ruler_edit::{RulerGesture, RulerRelease};
use zonus_app_core::ruler_meter::{self as rm, MeterChoice};
use zonus_ui::{CursorIcon, Ui};

use super::ZonusApp;
use super::clips::NameTarget;

impl ZonusApp {
    /// The loop region while looping is on, in samples.
    pub(crate) fn looped_samples(&self) -> Option<(i64, i64)> {
        let t = self.audio.transport();
        t.is_looping().then(|| (t.loop_start(), t.loop_end()))
    }

    /// The punch region while punching is on, in samples.
    pub(crate) fn punch_samples(&self) -> Option<(i64, i64)> {
        let t = self.audio.transport();
        t.is_punch_enabled().then(|| (t.punch_in(), t.punch_out()))
    }

    /// A press on the ruler: the meter menu on a double click, else a loop drag or a click,
    /// noting a plain press on a painted signature.
    pub(crate) fn ruler_press(
        &mut self,
        ui: &mut Ui,
        (x, y): (f32, f32),
        command: bool,
        plain: bool,
        clicks: u8,
    ) {
        if clicks >= 2 {
            self.ruler_gesture = None;
            self.ruler_meter_press = None;
            return self.open_meter_menu(ui, x, y);
        }
        let h = self.ruler_height(ui);
        self.ruler_meter_press = plain
            .then(|| rm::label_at(&self.arrangement, &self.view, x, y, h))
            .flatten();
        let looped = self.looped_samples();
        self.ruler_gesture = Some(RulerGesture::press(
            &self.arrangement,
            &self.session.project,
            &self.view,
            x,
            command,
            looped,
        ));
    }

    pub(crate) fn ruler_drag(&mut self, ui: &mut Ui, x: f32, command: bool) {
        let Some(mut g) = self.ruler_gesture.take() else {
            return;
        };
        let region = g.drag_to(
            &self.arrangement,
            &self.session.project,
            &self.view,
            x,
            command,
        );
        self.ruler_gesture = Some(g);
        if let Some((start, end)) = region {
            let t = self.audio.transport();
            t.set_loop(start, end);
            t.set_loop_enabled(end > start);
            self.show_arrangement(ui);
        }
    }

    pub(crate) fn ruler_release(&mut self, ui: &mut Ui, x: f32, command: bool) {
        let Some(g) = self.ruler_gesture.take() else {
            return;
        };
        match g.release(
            &self.arrangement,
            &self.session.project,
            &self.view,
            x,
            command,
        ) {
            RulerRelease::Loop { start, end, on } => {
                let t = self.audio.transport().clone();
                t.set_loop(start, end);
                t.set_loop_enabled(on);
                // Kept with the project, as a view property: no undo step.
                self.session.store_regions(&t);
                self.show_arrangement(ui);
            }
            // A click on a painted signature was about the signature: the playhead stays.
            RulerRelease::Locate(_) if self.ruler_meter_press.is_some() => {
                if let Some(bar) = self.ruler_meter_press.take() {
                    self.open_meter_field(ui, bar);
                }
            }
            RulerRelease::Locate(at) => {
                self.locate(ui, at);
                self.show_arrangement(ui);
            }
        }
        self.ruler_meter_press = None;
    }

    fn ruler_height(&self, ui: &Ui) -> f32 {
        self.main_arrangement()
            .and_then(|p| ui.rect(p.ruler))
            .map_or(0.0, |r| r.h)
    }

    /// The meter menu of the bar under x, at the press.
    fn open_meter_menu(&mut self, ui: &mut Ui, x: f32, y: f32) {
        let bar = rm::bar_at_x(&self.arrangement, &self.view, f64::from(x));
        let rows = rm::meter_menu(&self.view, bar);
        self.ruler_menu_bar = Some(bar);
        if let Some(panel) = self.main_arrangement() {
            panel.show_ruler_menu(ui, &rows, x, y);
        }
    }

    /// A choice from `bar`'s meter menu: one undo step, or Custom's field.
    pub(crate) fn ruler_meter_choice(&mut self, ui: &mut Ui, bar: i32, id: u32) {
        match rm::choice(&self.view, bar, id) {
            MeterChoice::Custom => self.open_meter_field(ui, bar),
            c => {
                if rm::apply(&mut self.session.project, bar, c) {
                    self.after_tempo_edit(ui);
                }
            }
        }
    }

    /// The field over `bar`'s signature, holding the one in force there.
    fn open_meter_field(&mut self, ui: &mut Ui, bar: i32) {
        let h = self.ruler_height(ui);
        let rect = rm::label_rect(&self.arrangement, &self.view, bar, h);
        let text = rm::text(rm::meter_of(&self.view, bar));
        self.begin_naming(NameTarget::Meter(bar));
        if let Some(panel) = self.main_arrangement() {
            panel.open_ruler_field(ui, (rect.0, rect.1, rect.2.max(56.0), rect.3), &text);
        }
    }

    /// A signature typed at `bar`: "7/8" sets it as one undo step; anything else changes nothing.
    pub(crate) fn meter_typed(&mut self, ui: &mut Ui, bar: i32, text: &str) {
        if rm::typed(&mut self.session.project, bar, text) {
            self.after_tempo_edit(ui);
        }
    }

    /// Over a loop edge the cursor says it resizes.
    pub(crate) fn ruler_hover(&mut self, ui: &mut Ui, x: f32) {
        let looped = self.looped_samples();
        let edge = self
            .arrangement
            .loop_edge_at(&self.session.project, &self.view, x, looped);
        let cursor = (edge != 0).then_some(CursorIcon::EwResize);
        if let Some(panel) = self.main_arrangement() {
            panel.set_ruler_cursor(ui, cursor);
        }
    }
}
