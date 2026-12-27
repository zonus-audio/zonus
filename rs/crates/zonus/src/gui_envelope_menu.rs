//! An envelope band's right-click menus in the app (`envelope_menu`): opened on what is under the
//! pointer, the choice applied, and a point's value typed beside it (`askForPointValue`).

use zonus_app_core::envelope_menu::{self, EnvelopeMenuKind};
use zonus_box::Uuid;
use zonus_ui::Ui;

use super::ZonusApp;
use super::clips::NameTarget;

impl ZonusApp {
    /// A right-click at (x, y) in the lanes: the menu of the band there, if one is. False when no
    /// band is under the pointer.
    pub(crate) fn envelope_context(&mut self, ui: &mut Ui, x: f32, y: f32) -> bool {
        if self.overlay_label_menu(ui, x, y) {
            return true;
        }
        let p = &self.session.project;
        let Some(band) = self.arrangement.envelope_at(p, &self.view, x, y) else {
            return false;
        };
        let kind = self
            .arrangement
            .envelope_menu_at(p, &mut self.view, band, x, y);
        self.show_envelope_menu(ui, band.lane, kind, x, y);
        true
    }

    /// A press of either button on an envelope's name plate over the clips: its lane's menu (C++
    /// `AutomationLane::mouseDown`, taken before the tool and the selection). False when no plate
    /// is under the pointer.
    pub(crate) fn overlay_label_menu(&mut self, ui: &mut Ui, x: f32, y: f32) -> bool {
        let Some(lane) = self
            .main_arrangement()
            .and_then(|panel| panel.overlay_label_at(ui, x, y))
        else {
            return false;
        };
        self.show_envelope_menu(ui, lane, EnvelopeMenuKind::Lane, x, y);
        true
    }

    fn show_envelope_menu(
        &mut self,
        ui: &mut Ui,
        lane: Uuid,
        kind: EnvelopeMenuKind,
        x: f32,
        y: f32,
    ) {
        let p = &self.session.project;
        let rows = envelope_menu::envelope_menu(p, &self.view, lane, kind);
        self.envelope_menu = Some((lane, kind));
        self.menu_hit = None;
        self.comp_menu = None;
        self.show_arrangement(ui);
        if let Some(panel) = self.main_arrangement() {
            panel.show_lanes_menu(ui, &rows, x, y);
        }
    }

    /// A choice from the band menu opened on `kind` in `lane`'s band.
    pub(crate) fn envelope_menu_choice(
        &mut self,
        ui: &mut Ui,
        lane: Uuid,
        kind: EnvelopeMenuKind,
        id: u32,
    ) {
        if let (envelope_menu::SET_VALUE, EnvelopeMenuKind::Point(i)) = (id, kind) {
            return self.open_envelope_value(ui, lane, i);
        }
        // The lane's colour chooser: the one the header block's menu opens.
        if id == zonus_app_core::header_menu::LANE_COLOUR_CUSTOM {
            return self.open_colour(ui, zonus_app_core::colour_pick::ColourTarget::Lane(lane));
        }
        let p = &mut self.session.project;
        let before = p.graph().history_mark();
        if envelope_menu::perform(p, &mut self.view, lane, kind, id) {
            self.after_automation_edit(ui, Some(before));
        } else {
            self.show_arrangement(ui);
        }
    }

    /// The field beside envelope point `index` of `lane`, holding its value.
    fn open_envelope_value(&mut self, ui: &mut Ui, lane: Uuid, index: usize) {
        let p = &self.session.project;
        let (Some((rect, text)), Some(pt)) = (
            self.arrangement
                .envelope_value_field(p, &self.view, lane, index),
            p.automation_points(lane).get(index).copied(),
        ) else {
            return;
        };
        self.begin_naming(NameTarget::EnvelopeValue {
            lane,
            index,
            pos: pt.pos,
        });
        self.show_arrangement(ui);
        if let Some(panel) = self.main_arrangement() {
            panel.open_lanes_field(ui, rect, &text);
        }
    }

    /// A value typed for the point the field was opened on: one undo step, or nothing.
    pub(crate) fn envelope_value_typed(
        &mut self,
        ui: &mut Ui,
        lane: Uuid,
        index: usize,
        pos: i64,
        text: &str,
    ) {
        let p = &mut self.session.project;
        let before = p.graph().history_mark();
        if envelope_menu::set_typed_value(p, lane, index, pos, text) {
            self.after_automation_edit(ui, Some(before));
        }
    }

    /// An envelope edit: the engine takes the lanes again (it plays them from what it was built
    /// with), then the arrangement shows them. A choice that changed only the view -- a selection,
    /// a height -- left the history where it was (`before`), and leaves the engine alone; None is
    /// an edit known to be one.
    pub(crate) fn after_automation_edit(
        &mut self,
        ui: &mut Ui,
        before: Option<zonus_box::HistoryMark>,
    ) {
        let now = self.session.project.graph().history_mark();
        if before != Some(now)
            && let Err(e) = self.adopt_engine()
        {
            eprintln!("zonus: {e}");
        }
        self.refresh_arrangement(ui);
    }
}
