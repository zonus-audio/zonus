//! The `clipboard` ops of the script runner: duplicate, and copy-then-paste in one op (the
//! clipboard itself is not in the document).

use zonus_box::{Uuid, Value};

use super::*;

impl Runner {
    fn track_index_of(&self, track: Uuid) -> Option<usize> {
        self.p.tracks().iter().position(|t| *t == track)
    }

    /// Runs `op` if it is one of these; `Ok(false)` when it is not.
    pub(super) fn run_clipboard(&mut self, name: &str, op: &Value) -> Result<bool, String> {
        match name {
            "duplicateClips" => {
                let clips = self.box_list(op, "clips")?;
                let made = self.p.duplicate_clips(&clips);
                if let Some(first) = made.first() {
                    self.bind(op, *first);
                }
            }
            "copyPaste" => {
                let order: Vec<usize> = self
                    .box_list(op, "order")?
                    .into_iter()
                    .map(|b| {
                        self.track_index_of(b)
                            .ok_or("copyPaste: an order entry is not a track")
                    })
                    .collect::<Result<_, _>>()?;
                let clips = self.box_list(op, "clips")?;
                let set = self.p.snapshot_clips(&clips, &order);
                let anchor = self.box_arg(op, "anchor")?;
                let anchor = self
                    .track_index_of(anchor)
                    .ok_or("copyPaste: the anchor is not a track")?;
                let made =
                    self.p
                        .paste_clips(anchor, i64_(op, "at"), &set, int(op, "ripple"), &order);
                if let Some(first) = made.first() {
                    self.bind(op, *first);
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
