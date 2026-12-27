//! The mouse line and the commands that act where a cursor is (C++ `ArrangementView` "at the
//! mouse cursor", `PlayheadOverlay`'s mouse line): a dashed line under the pointer across the
//! lanes, kept at the pointer's screen x -- a scroll moves the timeline under it, not the line --
//! and gone when the pointer leaves; Add Marker at Playhead / at Mouse Cursor, Add Region from
//! Mouse to Playhead, Add Tempo Point and Add Time Signature at Mouse Cursor.

use zonus_app_core::at_cursor;
use zonus_app_core::commands::{self, CommandId};
use zonus_ui::Ui;

use super::ZonusApp;

impl ZonusApp {
    /// The pointer over the lanes at viewport x, or gone from them.
    pub(crate) fn set_mouse_line(&mut self, ui: &mut Ui, x: Option<f32>) {
        if x == self.mouse_x {
            return;
        }
        self.mouse_x = x;
        if let Some(panel) = self.main_arrangement() {
            panel.show_mouse_line(ui, x);
        }
    }

    /// A cursor command carried out; false for any other.
    pub(crate) fn cursor_command(&mut self, ui: &mut Ui, id: CommandId) -> bool {
        let playhead = self.audio.transport().position();
        let mouse = at_cursor::mouse_sample(
            &self.arrangement,
            &self.session.project,
            &self.view,
            self.mouse_x,
        );
        let p = &mut self.session.project;
        let edited = match id {
            commands::ADD_MARKER_AT_PLAYHEAD => {
                at_cursor::add_marker(p, &mut self.view, playhead);
                true
            }
            commands::ADD_MARKER_AT_MOUSE => mouse.is_some_and(|at| {
                at_cursor::add_marker(p, &mut self.view, at);
                true
            }),
            commands::ADD_REGION_MOUSE_TO_PLAYHEAD => {
                mouse.is_some_and(|at| at_cursor::add_region(p, &mut self.view, at, playhead))
            }
            commands::ADD_TEMPO_POINT_AT_MOUSE => mouse.is_some_and(|at| {
                at_cursor::add_tempo_point(p, at);
                true
            }),
            commands::ADD_METER_POINT_AT_MOUSE => mouse.is_some_and(|at| {
                at_cursor::add_meter_point(p, at);
                true
            }),
            _ => return false,
        };
        if edited {
            // Tempo and meter move the timeline under the engine; a marker only the view.
            if matches!(
                id,
                commands::ADD_TEMPO_POINT_AT_MOUSE | commands::ADD_METER_POINT_AT_MOUSE
            ) {
                self.after_tempo_edit(ui);
            } else {
                self.refresh_arrangement(ui);
            }
        }
        true
    }
}
