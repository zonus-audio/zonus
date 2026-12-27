//! The take folder's right-click menus in the app (`comp_menus`): a take's in its row, a comp's on
//! its chip; the choice applied (the engine takes the comps again), or the name field opened.

use zonus_app_core::arrangement_naming as naming;
use zonus_app_core::comp_menus::{self as cm, CompMenuOutcome, CompMenuTarget};
use zonus_app_core::take_edit::TakeEditKind;
use zonus_box::Uuid;
use zonus_ui::Ui;

use super::ZonusApp;
use super::clips::NameTarget;

impl ZonusApp {
    /// A right-click at (x, y) in the lanes on a take in an open folder: its menu. False when no
    /// take is there.
    pub(crate) fn take_context(&mut self, ui: &mut Ui, x: f32, y: f32) -> bool {
        let p = &self.session.project;
        let Some(hit) = self.arrangement.take_edit_at(p, &self.view, x, y, false) else {
            return false;
        };
        let zone = hit
            .kind
            .filter(|k| matches!(k, TakeEditKind::FadeIn | TakeEditKind::FadeOut));
        self.open_comp_menu(
            ui,
            CompMenuTarget::Take {
                comp: hit.comp,
                take: hit.take,
                zone,
            },
            x,
            y,
        );
        true
    }

    /// A right-click on comp `index`'s chip of `comp`, at (x, y) in the lanes; the compact
    /// switcher (-2) answers with its own menu.
    pub(crate) fn chip_context(&mut self, ui: &mut Ui, comp: Uuid, index: i32, x: f32, y: f32) {
        let target = if index == -2 {
            CompMenuTarget::Dropdown { comp }
        } else {
            CompMenuTarget::Chip { comp, index }
        };
        self.open_comp_menu(ui, target, x, y);
    }

    /// A click on the compact switcher: its menu, under it.
    pub(crate) fn chip_dropdown(&mut self, ui: &mut Ui, comp: Uuid) {
        let at = self
            .main_arrangement()
            .and_then(|panel| panel.chip_rect(ui, comp, -2))
            .map_or((0.0, 0.0), |r| (r.0, r.1 + r.3));
        self.open_comp_menu(ui, CompMenuTarget::Dropdown { comp }, at.0, at.1);
    }

    /// The name field over comp `index`'s chip.
    pub(crate) fn rename_chip(&mut self, ui: &mut Ui, comp: Uuid, index: i32) {
        self.open_comp_name(ui, CompMenuTarget::Chip { comp, index });
    }

    fn open_comp_menu(&mut self, ui: &mut Ui, target: CompMenuTarget, x: f32, y: f32) {
        let rows = cm::comp_menu(&self.session.project, target);
        self.comp_menu = Some(target);
        self.menu_hit = None;
        self.envelope_menu = None;
        if let Some(panel) = self.main_arrangement() {
            panel.show_lanes_menu(ui, &rows, x, y);
        }
    }

    /// A choice from the menu opened on `target`.
    pub(crate) fn comp_menu_choice(&mut self, ui: &mut Ui, target: CompMenuTarget, id: u32) {
        match cm::perform(&mut self.session.project, target, id) {
            CompMenuOutcome::Edited => self.after_clip_edit(ui),
            CompMenuOutcome::Rename => self.open_comp_name(ui, target),
            CompMenuOutcome::Nothing => {}
        }
    }

    /// The name field over a take's name in its row, or over a comp's chip.
    pub(crate) fn open_comp_name(&mut self, ui: &mut Ui, target: CompMenuTarget) {
        let p = &self.session.project;
        let (name_target, rect, text) = match target {
            CompMenuTarget::Take { take, .. } => {
                let Some(rect) = self.arrangement.take_name_rect(p, &self.view, take) else {
                    return;
                };
                let text = p
                    .graph()
                    .get_box(take)
                    .map(|b| b.get(zonus_model::schema::key::NAME).to_text())
                    .unwrap_or_default();
                let t = naming::Target {
                    kind: naming::Kind::Take,
                    id: take,
                    index: None,
                };
                (t, rect, text)
            }
            CompMenuTarget::Dropdown { .. } => return,
            CompMenuTarget::Chip { comp, index } => {
                let Some(rect) = self.main_arrangement().and_then(|panel| {
                    // Compact, the switcher stands for the active chip.
                    panel
                        .chip_rect(ui, comp, index)
                        .or_else(|| panel.chip_rect(ui, comp, -2))
                }) else {
                    return;
                };
                // A chip is narrow: the field is wide enough to type a name in.
                let rect = (rect.0, rect.1, rect.2.max(80.0), rect.3);
                let t = naming::Target {
                    kind: naming::Kind::CompChip,
                    id: comp,
                    index: usize::try_from(index).ok(),
                };
                (t, rect, cm::comp_label(p, comp, index))
            }
        };
        self.begin_naming(NameTarget::Lanes(name_target));
        if let Some(panel) = self.main_arrangement() {
            panel.open_lanes_field(ui, rect, &text);
        }
    }
}
