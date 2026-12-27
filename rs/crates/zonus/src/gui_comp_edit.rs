//! A comp's splices and parts in the app (`comp_edit`): a splice grabbed and dragged in the lanes,
//! a phantom one removed by a double click, `[` `]` and 1..9 on the selected comp at the playhead.

use zonus_app_core::commands::{self, CommandId};
use zonus_app_core::comp_edit::{self as ce, SpliceDrag};
use zonus_app_core::comp_menus::{self as cm, CompMenuOutcome, CompMenuTarget};
use zonus_app_core::fold_resize::FoldResize;
use zonus_ui::{CursorIcon, Ui};

use super::ZonusApp;

/// The assign-take commands, take 1 first.
const ASSIGN: [CommandId; 9] = [
    commands::ASSIGN_TAKE1,
    commands::ASSIGN_TAKE2,
    commands::ASSIGN_TAKE3,
    commands::ASSIGN_TAKE4,
    commands::ASSIGN_TAKE5,
    commands::ASSIGN_TAKE6,
    commands::ASSIGN_TAKE7,
    commands::ASSIGN_TAKE8,
    commands::ASSIGN_TAKE9,
];

impl ZonusApp {
    /// A press on a splice: its drag begins, or a double click removes a phantom one. False off
    /// every splice.
    pub(crate) fn splice_press(&mut self, ui: &mut Ui, x: f32, y: f32, clicks: u8) -> bool {
        let p = &self.session.project;
        let Some(hit) = self.arrangement.splice_at(p, &self.view, x, y) else {
            return false;
        };
        if clicks >= 2 {
            if ce::remove_phantom_splice(&mut self.session.project, hit) {
                self.after_clip_edit(ui);
            }
            return true;
        }
        self.arrangement.splice_drag = Some(SpliceDrag::press(p, hit));
        true
    }

    /// The splice follows the pointer; false when none is held.
    pub(crate) fn splice_drag_to(&mut self, ui: &mut Ui, x: f32, command: bool) -> bool {
        let playhead = self.snap_playhead();
        let Some(mut d) = self.arrangement.splice_drag.take() else {
            return false;
        };
        d.drag_to(
            &self.arrangement,
            &self.session.project,
            &self.view,
            x,
            command,
            playhead,
        );
        self.arrangement.splice_drag = Some(d);
        self.show_arrangement(ui);
        true
    }

    /// The release: the moved splice as one undo step; false when none was held.
    pub(crate) fn splice_release(&mut self, ui: &mut Ui) -> bool {
        let Some(d) = self.arrangement.splice_drag.take() else {
            return false;
        };
        if d.release(&mut self.session.project) {
            self.after_clip_edit(ui);
        } else {
            self.show_arrangement(ui);
        }
        true
    }

    /// Over a splice the cursor says it moves; false off every splice.
    pub(crate) fn splice_hover(&mut self, ui: &mut Ui, x: f32, y: f32) -> bool {
        let p = &self.session.project;
        if self.arrangement.splice_at(p, &self.view, x, y).is_none() {
            return false;
        }
        if let Some(panel) = self.main_arrangement() {
            panel.set_lanes_cursor(ui, Some(CursorIcon::EwResize));
        }
        true
    }

    /// `[` `]` and 1..9 on the selected comp at the playhead, and Rename / Duplicate / Delete Comp
    /// on its active comp; false for any other command. True
    /// for one of them even when it changed nothing (nothing selected, the playhead outside).
    pub(crate) fn comp_command(&mut self, ui: &mut Ui, id: CommandId) -> bool {
        // The comp verbs act on the active comp of the one selected comp group, through its chip's.
        if let Some(verb) = match id {
            commands::RENAME_COMP => Some(cm::CHIP_RENAME),
            commands::DUPLICATE_COMP => Some(cm::CHIP_DUPLICATE),
            commands::DELETE_COMP => Some(cm::CHIP_DELETE),
            _ => None,
        } {
            if let [cg] = *self.view.selected_comps() {
                let index = self.session.project.active_comp(cg);
                let target = CompMenuTarget::Chip { comp: cg, index };
                match cm::perform(&mut self.session.project, target, verb) {
                    CompMenuOutcome::Edited => self.after_clip_edit(ui),
                    CompMenuOutcome::Rename => self.rename_chip(ui, cg, index),
                    CompMenuOutcome::Nothing => {}
                }
            }
            return true;
        }
        let playhead = self.audio.transport().position();
        let p = &mut self.session.project;
        let edited = match id {
            commands::NUDGE_SPLICE_LEFT => ce::nudge_splice(p, &self.view, playhead, -1),
            commands::NUDGE_SPLICE_RIGHT => ce::nudge_splice(p, &self.view, playhead, 1),
            _ => match ASSIGN.iter().position(|a| *a == id) {
                Some(take) => ce::assign_take(p, &self.view, playhead, take as i32),
                None => return false,
            },
        };
        if edited {
            self.after_clip_edit(ui);
        }
        true
    }

    /// A press on a take folder's bottom edge: its resize begins. False elsewhere.
    pub(crate) fn fold_press(&mut self, x: f32, y: f32, command: bool) -> bool {
        let p = &self.session.project;
        let Some(cg) = self.arrangement.fold_bottom_at(p, &self.view, x, y) else {
            return false;
        };
        self.arrangement.fold_resize = Some(FoldResize::press(&self.arrangement, cg, command, y));
        true
    }

    /// The fold's rows follow the pointer; false when none is held.
    pub(crate) fn fold_drag_to(&mut self, ui: &mut Ui, y: f32) -> bool {
        let Some(mut r) = self.arrangement.fold_resize.take() else {
            return false;
        };
        r.drag_to(&mut self.arrangement, &self.view, y);
        self.arrangement.fold_resize = Some(r);
        self.show_arrangement(ui);
        true
    }

    /// The release: the height kept (⌘: and the default new comps get); false when none was held.
    pub(crate) fn fold_release(&mut self, ui: &mut Ui) -> bool {
        let Some(r) = self.arrangement.fold_resize.take() else {
            return false;
        };
        if let Some(base) = r.release(&mut self.session.project) {
            self.model.settings.take_row_height = base;
            self.store_view_settings();
        }
        self.refresh_arrangement(ui);
        true
    }

    /// Esc during a fold resize: the rows as they were. True when one was under way.
    pub(crate) fn fold_cancel(&mut self) -> bool {
        if self.arrangement.fold_resize.take().is_none() {
            return false;
        }
        self.arrangement.refresh(&self.session.project, &self.view);
        true
    }

    /// Over a fold's bottom edge the cursor says it resizes.
    pub(crate) fn fold_hover(&mut self, ui: &mut Ui, x: f32, y: f32) -> bool {
        let p = &self.session.project;
        if self
            .arrangement
            .fold_bottom_at(p, &self.view, x, y)
            .is_none()
        {
            return false;
        }
        if let Some(panel) = self.main_arrangement() {
            panel.set_lanes_cursor(ui, Some(CursorIcon::NsResize));
        }
        true
    }
}
