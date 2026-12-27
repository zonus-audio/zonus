//! The `layouts` ops of the script runner: named track layouts, how each track is shown, and the
//! frozen flags' repair.

use zonus_box::{Object, Value, uuid_to_string};
use zonus_model::project::TrackView;
use zonus_model::track_layouts::{self, Scope};

use super::*;

fn scope(op: &Value) -> Scope {
    Scope::from_name(&text(op, "scope"))
}

impl Runner {
    /// Runs `op` if it is one of these; `Ok(false)` when it is not.
    pub(super) fn run_layouts(&mut self, name: &str, op: &Value) -> Result<bool, String> {
        match name {
            "setTrackHeight" => {
                let t = self.track(op, "track")?;
                self.p.set_track_height(t, int(op, "px"));
            }
            "setTrackMixerWidth" => {
                let t = self.track(op, "track")?;
                self.p.set_track_mixer_width(t, int(op, "px"));
            }
            "setTrackCollapse" => {
                let t = self.track(op, "track")?;
                self.p.set_track_collapse(t, int(op, "state"));
            }
            "setTracksHidden" => {
                let ts = self.box_list(op, "tracks")?;
                let view = if text(op, "view") == "mixer" {
                    TrackView::Mixer
                } else {
                    TrackView::Arrangement
                };
                self.p.set_tracks_hidden(&ts, view, flag(op, "value"));
            }
            "saveTrackLayout" => {
                // The entries name tracks by script name; the layout stores their box ids.
                let mut entries = Vec::new();
                for e in op.get("entries").as_array().unwrap_or(&[]) {
                    let mut o = Object::new();
                    for (k, v) in e.as_object().into_iter().flat_map(|o| o.iter()) {
                        o = o.with(k, v.clone());
                    }
                    if e.has_property("track") {
                        o = o.with("track", uuid_to_string(self.box_arg(e, "track")?));
                    }
                    entries.push(Value::from(o));
                }
                let l = Object::new()
                    .with("scope", op.get("scope").clone())
                    .with("name", op.get("name").clone())
                    .with("entries", entries);
                self.p
                    .save_track_layout(&track_layouts::from_value(&l.into()));
            }
            "captureTrackLayout" => {
                let l = self.p.capture_track_layout(scope(op), &text(op, "name"));
                self.p.save_track_layout(&l);
            }
            "setActiveTrackLayout" => self.p.set_active_track_layout(scope(op), &text(op, "name")),
            "removeTrackLayout" => self.p.remove_track_layout(scope(op), &text(op, "name")),
            "renameTrackLayout" => {
                self.p
                    .rename_track_layout(scope(op), &text(op, "from"), &text(op, "to"));
            }
            // No renders exist for a script's project: every frozen flag is repaired.
            "restoreFrozenTracks" => {
                self.p.restore_frozen_tracks(|_| false);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
