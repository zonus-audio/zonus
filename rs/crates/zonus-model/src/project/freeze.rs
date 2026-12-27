//! Freezing a track, graph side (`canFreezeTrack` and `restoreFrozenTracks` of
//! `ProjectTrackProps.cpp`).
//!
//! A freeze is a render of a track's clips through its chain, kept in the bundle's `freeze/`; the
//! render and its file are the runtime's (P2). What the document holds is the `frozen` flag, and
//! what it decides is whether a track can be frozen and what to do with a flag whose render is gone.

use zonus_box::Uuid;

use super::Project;
use crate::schema::key;

impl Project {
    /// The project's id: its root box (what an unsaved project's freeze cache is filed under).
    pub fn project_id(&self) -> Uuid {
        self.root_box().map_or(Uuid::nil(), |r| r.id())
    }

    /// Whether a track can be frozen, or why not. A freeze is captured just before the fader, where
    /// a folder's children and every send aimed at the track are already summed in: freezing one
    /// would bake them in, and they would then play a second time on top of it.
    pub fn can_freeze_track(&self, track: Uuid) -> Result<(), String> {
        let Some(caps) = self.caps(track) else {
            return Err("That track is not in the project any more.".into());
        };
        if caps.is_master() {
            return Err("The master bus cannot be frozen. Export the mix instead.".into());
        }
        if caps.is_vca() {
            return Err(
                "A VCA group has no audio to freeze. Freeze the tracks it controls instead.".into(),
            );
        }
        let name = self.track_name(track);
        for other in self.tracks() {
            if other == track {
                continue;
            }
            if self.parent_of(other) == track {
                return Err(format!(
                    "\"{name}\" is a folder. Freeze the tracks inside it instead."
                ));
            }
            if self.sends(other).iter().any(|s| s.target == track) {
                return Err(format!(
                    "\"{name}\" receives a send from \"{}\", so freezing it would record that send \
                     and then play it again.",
                    self.track_name(other)
                ));
            }
        }
        Ok(())
    }

    /// After opening: each track whose `frozen` flag is on gets its render back if the runtime
    /// has one (`has_render`), and is unfrozen if not -- a track claiming to be frozen with nothing
    /// behind the claim. The repair is a view property: a fix made while opening is nothing the
    /// user did, and an undo of it would freeze the track again with no audio. Returns how many
    /// tracks were restored.
    pub fn restore_frozen_tracks(&mut self, has_render: impl Fn(Uuid) -> bool) -> i32 {
        if self.project_id().is_nil() {
            return 0;
        }
        let mut restored = 0;
        for t in self.tracks() {
            let frozen = self
                .track_box(t)
                .is_some_and(|b| b.get(key::FROZEN).to_bool());
            if !frozen {
                continue;
            }
            if has_render(t) {
                self.note_frozen_audio(t, true);
                restored += 1;
            } else {
                self.graph.set_view_property(t, key::FROZEN, false);
                self.note_frozen_audio(t, false);
            }
        }
        restored
    }
}
