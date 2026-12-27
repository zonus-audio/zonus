//! The routing matrix's tooltips (C++ `SendMatrixView::getTooltip`): a row's fold, the parent
//! column, an empty cell, several sends in one, and each of one send's buttons. The level and the
//! pan are knobs here with read-outs under them (C++ had a bar), so their hints say so.

use zonus_model::project::Project;

use crate::send_matrix::{ColumnKind, ROW_HEADER_W, cell_buttons};
use crate::send_matrix_edit::{MatrixEdit, values};

impl MatrixEdit {
    /// What the pointer at (x, y) is over, as a tooltip; None where there is nothing to say.
    pub fn tooltip_at(&self, p: &Project, x: i32, y: i32) -> Option<String> {
        let row = self.grid().row_at(y)?;
        let r = &self.rows()[row];
        if x < ROW_HEADER_W {
            if r.group.is_some() || !r.expandable {
                return None;
            }
            return Some(if r.expanded {
                "Click to fold its channels away".into()
            } else {
                "Click to show a row for each of its channels".into()
            });
        }
        let col = self.grid().column_at(x)?;
        if self.grid().columns[col].kind == ColumnKind::Parent {
            return Some(match r.group {
                None => "Feed to the parent on / off - right-click for its channels".into(),
                Some(_) => format!(
                    "Feed the parent from {} - right-click for more",
                    r.channels.label
                ),
            });
        }
        if self.is_blocked(row, col) {
            return None;
        }
        let sends = self.sends_in(p, row, col);
        match sends.as_slice() {
            [] => {
                return Some(match r.group {
                    Some(_) => format!("Click to send {}", r.channels.label),
                    None => "Click to send all its channels".into(),
                });
            }
            [_] => {}
            many => {
                let what = if r.group.is_none() && r.expandable && !r.expanded {
                    "show a row per channel group"
                } else {
                    "pick one"
                };
                return Some(format!(
                    "{} sends - click to {what}, right-click to edit",
                    many.len()
                ));
            }
        }
        let (_, _, tap, mute, phase) = values(p, sends[0])?;
        let b = cell_buttons(self.grid().cell_bounds(row, col));
        let text = if b.badge.contains(x, y) {
            "Channels it takes, and where they land - click or right-click to change".into()
        } else if b.tap.contains(x, y) {
            let name = ["post-fader", "pre-fader", "pre-FX"][tap.clamp(0, 2) as usize];
            format!("Tap: {name} (click to cycle)")
        } else if b.mute.contains(x, y) {
            if mute {
                "Muted (click to unmute)"
            } else {
                "Mute send"
            }
            .into()
        } else if b.phase.contains(x, y) {
            if phase {
                "Phase inverted (click for normal)"
            } else {
                "Invert phase"
            }
            .into()
        } else if b.remove.contains(x, y) {
            "Remove send".into()
        } else if b.pan.contains(x, y) || b.pan_label.contains(x, y) {
            "Pan - drag the knob / click the read-out to type / cmd-click centre".into()
        } else if b.level.contains(x, y) || b.level_label.contains(x, y) {
            "Level (dB) - drag / wheel / click the read-out to type / cmd-click reset".into()
        } else {
            return None;
        };
        Some(text)
    }
}
