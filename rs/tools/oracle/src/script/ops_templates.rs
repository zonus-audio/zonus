//! The `templates` ops of the script runner: a template written from tracks and inserted again,
//! or a literal template inserted.

use zonus_box::Value;

use super::*;

impl Runner {
    /// Runs `op` if it is one of these; `Ok(false)` when it is not.
    pub(super) fn run_templates(&mut self, name: &str, op: &Value) -> Result<bool, String> {
        if name != "copyTemplate" && name != "insertTemplate" {
            return Ok(false);
        }
        let tpl = if name == "copyTemplate" {
            let tracks = self.tracks(op, "tracks")?;
            self.p
                .track_template_to_value(&tracks, &text(op, "name"), &[])
        } else {
            op.get("template").clone()
        };
        let res = if op.has_property("after") {
            let after = self.track(op, "after")?;
            match self.p.insertion_point_after(after) {
                Some((at, parent)) => self.p.insert_track_template(&tpl, at, parent),
                None => self.p.insert_track_template(&tpl, -1, Uuid::nil()),
            }
        } else {
            let parent = self.box_arg(op, "parent")?;
            self.p
                .insert_track_template(&tpl, i64::from(int(op, "at")), parent)
        };
        if let Some(first) = res.tracks.first() {
            self.bind(op, *first);
        }
        Ok(true)
    }
}
