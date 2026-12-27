//! A send cable in the air over the whole screen (C++ drags one image over every window, and the
//! track header column and the mixer are both drop targets): pulled from a header's S/R or a
//! strip's, it can land on a header or on a strip. The cable is held by the view it was pulled from,
//! in that view's pixels; the other view holds the same cable moved by the two views' offset, so
//! each outlines its targets and the track under the pointer lights in both. The cable itself and
//! its chip hang in zonus-ui's screen overlay, over every window and the desktop.

use zonus_app_ui::cable_paint::CableOverlay;
use zonus_box::Uuid;
use zonus_ui::Ui;

use super::ZonusApp;

/// The views a cable crosses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CableView {
    Headers,
    Mixer,
}

impl CableView {
    fn other(self) -> Self {
        match self {
            CableView::Headers => CableView::Mixer,
            CableView::Mixer => CableView::Headers,
        }
    }
}

impl ZonusApp {
    /// Where `view` sits on the screen, and how big it is: its window's position plus its place in
    /// that window. A floating mixer is still the main view's panel, but the dock has put its widget
    /// in a window of its own, so the window is asked of the widget (a headless window has no
    /// position, and every view is then where its window puts it).
    pub(crate) fn cable_view_rect(&self, ui: &Ui, view: CableView) -> Option<zonus_ui::Rect> {
        let id = match view {
            CableView::Headers => {
                self.views[self.main_view()?]
                    .1
                    .arrangement
                    .as_ref()?
                    .headers
            }
            CableView::Mixer => self.views[self.main_view()?].1.mixer.as_ref()?.view,
        };
        let r = ui.rect(id)?;
        let at = ui
            .window_of(id)
            .and_then(|w| ui.window_position(w))
            .unwrap_or_default();
        Some(zonus_ui::Rect::new(at.x + r.x, at.y + r.y, r.w, r.h))
    }

    /// The track a cable would land on at screen point (wx, wy): a header's or a strip's.
    fn cable_target_at(&self, ui: &Ui, wx: f32, wy: f32) -> Option<Uuid> {
        let inside = |r: zonus_ui::Rect| wx >= r.x && wy >= r.y && wx < r.x + r.w && wy < r.y + r.h;
        if let Some(r) = self
            .cable_view_rect(ui, CableView::Headers)
            .filter(|r| inside(*r))
        {
            let lane = self.arrangement.lane_at(wy - r.y)?;
            return Some(self.arrangement.rows.tracks[lane.index].id);
        }
        let r = self
            .cable_view_rect(ui, CableView::Mixer)
            .filter(|r| inside(*r))?;
        self.mixer
            .strip_track_at((wx - r.x) as i32, (wy - r.y) as i32)
    }

    fn cable_of(&mut self, view: CableView) -> &mut Option<zonus_app_core::send_cable::CableDrag> {
        match view {
            CableView::Headers => &mut self.arrangement.cable,
            CableView::Mixer => &mut self.mixer.cable,
        }
    }

    /// The pointer at (x, y) in `from`'s pixels, a cable pulled from it armed: it follows, over
    /// whichever view's track is under it, and the other view shows the same cable. False when no
    /// cable is armed there.
    pub(crate) fn cable_follow(&mut self, ui: &mut Ui, from: CableView, x: f32, y: f32) -> bool {
        let Some(origin) = self.cable_view_rect(ui, from) else {
            return false;
        };
        let hover = self.cable_target_at(ui, origin.x + x, origin.y + y);
        let Some(mut c) = self.cable_of(from).take() else {
            return false;
        };
        c.drag_to(&self.session.project, x, y, hover);
        if c.started {
            // The cable itself over the whole screen, from where it was pulled to the pointer.
            let from = zonus_ui::Point::new(origin.x + c.from.0, origin.y + c.from.1);
            let to = zonus_ui::Point::new(origin.x + x, origin.y + y);
            if ui
                .with_screen_overlay(|o: &mut CableOverlay| o.to = to)
                .is_none()
            {
                let chip = Some(CableOverlay::chip_layout(ui, &c.chip));
                ui.show_screen_overlay(CableOverlay {
                    from,
                    to,
                    receive: c.source.receive,
                    chip,
                });
            }
        }
        let mirrored = self.cable_view_rect(ui, from.other()).and_then(|o| {
            c.started
                .then(|| c.moved_by(origin.x - o.x, origin.y - o.y))
        });
        *self.cable_of(from.other()) = mirrored;
        *self.cable_of(from) = Some(c);
        self.show_arrangement(ui);
        self.show_mixer(ui);
        true
    }

    /// The press let go at (x, y) in `from`'s pixels with a cable in the air: dropped on the track
    /// under it, whichever view it is in (`alt`: pre-fader), one undo step. `None` when no cable
    /// was armed there; `Some(false)` when it never moved (the caller's click).
    pub(crate) fn cable_drop(
        &mut self,
        ui: &mut Ui,
        from: CableView,
        x: f32,
        y: f32,
        alt: bool,
    ) -> Option<bool> {
        let origin = self.cable_view_rect(ui, from)?;
        let c = self.cable_of(from).take()?;
        ui.hide_screen_overlay();
        *self.cable_of(from.other()) = None;
        if !c.started {
            // Put back for the caller, which knows what its click does.
            *self.cable_of(from) = Some(c);
            return Some(false);
        }
        let target = self.cable_target_at(ui, origin.x + x, origin.y + y);
        let made = target.map_or(0, |t| c.source.drop_on(&mut self.session.project, t, alt));
        if made > 0 {
            // The sends are built into the engine's tracks.
            if let Err(e) = self.adopt_engine() {
                eprintln!("zonus: {e}");
            }
            self.refresh_arrangement(ui);
        } else {
            self.show_arrangement(ui);
            self.show_mixer(ui);
        }
        Some(true)
    }
}
