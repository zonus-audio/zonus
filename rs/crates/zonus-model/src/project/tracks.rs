//! Tracks, the master, folders and track groups (VCA): the port of `ProjectTracks.cpp`.
//!
//! A track is addressed by its box id. The C++ runtime id is derived from the graph and arrives with
//! the engine (P2); the box id is what the document itself knows.

use std::collections::BTreeSet;

use zonus_box::{BoxData, Uuid, Value, uuid_from_str, uuid_to_string};

use super::Project;
use crate::schema::{self, key, types};

/// What a track may do, from what it is. One place to ask rather than `is_vca()` scattered through
/// every caller (C++ `engine::Track`'s capability methods, read off the box here).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackCaps {
    master: bool,
    vca: bool,
}

impl TrackCaps {
    /// From the two flags, as the engine's runtime track holds them.
    pub fn new(master: bool, vca: bool) -> Self {
        Self { master, vca }
    }

    pub fn of(track: &BoxData) -> Self {
        Self {
            master: track.get(key::IS_MASTER).to_bool(),
            // Absent on every track saved before groups existed, and absent means "ordinary".
            vca: track.has(key::IS_VCA) && track.get(key::IS_VCA).to_bool(),
        }
    }

    pub fn is_master(&self) -> bool {
        self.master
    }

    pub fn is_vca(&self) -> bool {
        self.vca
    }

    pub fn carries_audio(&self) -> bool {
        !self.vca
    }

    /// The master does not send to other tracks; a VCA has nothing to send.
    pub fn allows_sends(&self) -> bool {
        !self.master && !self.vca
    }

    /// Not a recording target.
    pub fn allows_arm(&self) -> bool {
        !self.master && !self.vca
    }

    pub fn allows_monitoring(&self) -> bool {
        !self.master && !self.vca
    }

    /// Solo is relative to the other tracks. A VCA CAN be soloed: that solos its members.
    pub fn allows_solo(&self) -> bool {
        !self.master
    }

    pub fn allows_pan(&self) -> bool {
        !self.master && !self.vca
    }

    pub fn allows_phase_invert(&self) -> bool {
        !self.master && !self.vca
    }

    /// The master sums the mix and plays no clips; a VCA has no signal path for one.
    pub fn allows_clips(&self) -> bool {
        !self.master && !self.vca
    }

    /// The master DOES take inserts; a VCA has no audio to insert into.
    pub fn allows_fx(&self) -> bool {
        !self.vca
    }

    /// The master IS the output; a folder relationship sums audio, and a VCA has none.
    pub fn can_have_parent(&self) -> bool {
        !self.master && !self.vca
    }

    /// Essential, always exactly one (a VCA is ordinary here).
    pub fn can_be_deleted(&self) -> bool {
        !self.master
    }

    /// Pinned FIRST: the arrangement's top row, and nothing moves above it.
    pub fn can_be_reordered(&self) -> bool {
        !self.master
    }

    /// Its name is fixed: "Master".
    pub fn can_be_renamed(&self) -> bool {
        !self.master
    }

    pub fn allows_hardware_output(&self) -> bool {
        !self.master && !self.vca
    }

    pub fn allows_vca_membership(&self) -> bool {
        !self.master
    }
}

impl Project {
    /// The tracks in the project's order: the root's track list, as far as it names boxes that
    /// exist (exactly the tracks the C++ runtime builds).
    pub fn tracks(&self) -> Vec<Uuid> {
        self.root_box()
            .map(|r| schema::child_ids(r, key::TRACKS))
            .unwrap_or_default()
            .into_iter()
            .filter(|id| self.graph.contains(*id))
            .collect()
    }

    pub fn num_tracks(&self) -> usize {
        self.tracks().len()
    }

    /// Whether any track records or listens to an input: armed or monitoring (C++
    /// `anyTrackWantsInput`). An input device is opened only while one does -- on macOS the first
    /// open is the microphone prompt.
    pub fn any_track_wants_input(&self) -> bool {
        self.tracks().into_iter().any(|t| {
            self.track_box(t)
                .is_some_and(|b| b.get(key::ARMED).to_bool() || b.get(key::MONITORING).to_bool())
        })
    }

    /// The track's box, when `id` is one of the project's tracks.
    pub fn track_box(&self, id: Uuid) -> Option<&BoxData> {
        self.tracks()
            .contains(&id)
            .then(|| self.graph.get_box(id))
            .flatten()
    }

    pub fn track_name(&self, id: Uuid) -> String {
        self.graph
            .get_box(id)
            .map(|b| b.get(key::NAME).to_text())
            .unwrap_or_default()
    }

    pub fn caps(&self, id: Uuid) -> Option<TrackCaps> {
        self.track_box(id).map(TrackCaps::of)
    }

    /// The folder a track is nested under, nil at top level.
    pub fn parent_of(&self, id: Uuid) -> Uuid {
        let p = self
            .graph
            .get_box(id)
            .map(|b| b.get(key::PARENT).to_text())
            .unwrap_or_default();
        if p.is_empty() {
            Uuid::nil()
        } else {
            uuid_from_str(&p)
        }
    }

    /// A track is a folder iff another track's `parent` names it: derived, never stored.
    pub fn is_folder(&self, id: Uuid) -> bool {
        self.tracks()
            .iter()
            .any(|t| *t != id && self.parent_of(*t) == id)
    }

    /// Adds a track with its default FX tree under the root, as one undo step. An empty name takes
    /// the next default ("Track N").
    pub fn add_track(&mut self, name: &str, parent: Uuid) -> Uuid {
        let name = if name.is_empty() {
            self.next_default_name("Track")
        } else {
            name.to_string()
        };
        let root = self.root;
        schema::add_track(&mut self.graph, root, &name, parent)
    }

    /// `edit` with `count` new tracks added first (as Add Track adds them) and their rows below the
    /// view's `order` (empty: the project's own), all ONE undo step: a drag dropped below the last
    /// track that lands on tracks not there yet. `edit` gets the order with the new rows in it.
    pub fn with_new_tracks<R>(
        &mut self,
        count: usize,
        order: &[usize],
        edit: impl FnOnce(&mut Project, &[usize]) -> R,
    ) -> R {
        self.graph.begin_transaction();
        let mut rows: Vec<usize> = if order.is_empty() {
            (0..self.num_tracks()).collect()
        } else {
            order.to_vec()
        };
        for _ in 0..count {
            let t = self.add_track("", Uuid::nil());
            if let Some(i) = self.tracks().iter().position(|x| *x == t) {
                rows.push(i);
            }
        }
        let r = edit(self, &rows);
        self.graph.commit_transaction();
        r
    }

    /// The lowest unused "<series> N". The master is "Master", so it never counts, and a number
    /// already taken (after a delete) is skipped. VCAs run their own series, so neither leaves gaps
    /// in the other.
    pub(super) fn next_default_name(&self, series: &str) -> String {
        let taken: Vec<String> = self.tracks().iter().map(|t| self.track_name(*t)).collect();
        (1..)
            .map(|n| format!("{series} {n}"))
            .find(|c| !taken.contains(c))
            .expect("an unused name exists")
    }

    pub fn master_track(&self) -> Option<Uuid> {
        self.tracks()
            .into_iter()
            .find(|t| self.caps(*t).is_some_and(|c| c.is_master()))
    }

    /// Moves the master to the top of the track list. Setup, not an edit, and the saved history was
    /// recorded against the order this just changed: replayed onto it, an old reorder would quietly
    /// put the master back where it was. So the history goes, the same trade `ensure_master_track`
    /// makes when it creates one.
    fn keep_master_first(&mut self) {
        let Some(master) = self.master_track() else {
            return;
        };
        let Some(root) = self.root_box() else {
            return;
        };
        let mut ids = schema::child_ids(root, key::TRACKS);
        match ids.iter().position(|t| *t == master) {
            Some(at) if at > 0 => {
                ids.remove(at);
                ids.insert(0, master);
            }
            _ => return,
        }
        let root = self.root;
        let arr: Vec<Value> = ids.into_iter().map(|u| uuid_to_string(u).into()).collect();
        self.graph.transaction(|g| g.set(root, key::TRACKS, arr));
        self.graph.clear_history();
    }

    /// The master is track 0, always: the arrangement draws it as its top row, and the code that
    /// walks lanes in the project's order and the code that walks them in row order agree only if
    /// it is first in both. A project with none gets one (a top-level track flagged `isMaster`,
    /// feeding nothing since it IS the output), carrying any legacy root `masterGain` onto its fader;
    /// one whose master is not first gets it moved. Neither is undoable.
    ///
    /// The legacy key is not cleared: clearing it would be an edit on a project just loaded. Once
    /// the master exists nothing reads it again.
    pub fn ensure_master_track(&mut self) {
        let Some(root_box) = self.root_box() else {
            return;
        };
        if self.master_track().is_some() {
            self.keep_master_first();
            return;
        }
        let legacy_gain = root_box.get(key::MASTER_GAIN);
        let root = self.root;
        self.graph.transaction(|g| {
            let master = g.create_box(types::TRACK);
            schema::init_track_box(g, master, "Master", Uuid::nil());
            g.set(master, key::IS_MASTER, true);
            g.set(master, key::MASTER_SEND, false);
            if !legacy_gain.is_void() {
                g.set(master, key::GAIN, legacy_gain.to_double());
            }
            schema::append_child(g, root, key::TRACKS, master);
        });
        self.keep_master_first();
        self.graph.clear_history();
    }

    /// Nests a track under a folder, or takes it to the top level with a nil parent. The master and
    /// a VCA are never nested, and nothing is nested under them.
    pub fn set_track_parent(&mut self, track: Uuid, parent: Uuid) {
        let Some(caps) = self.caps(track) else {
            return;
        };
        if caps.is_master() || caps.is_vca() {
            return;
        }
        let parent = match self.graph.get_box(parent).map(TrackCaps::of) {
            Some(p) if p.is_master() || p.is_vca() => Uuid::nil(),
            _ => parent,
        };
        let value = if parent.is_nil() {
            String::new()
        } else {
            uuid_to_string(parent)
        };
        self.graph.set(track, key::PARENT, value);
    }

    /// Whether the track feeds the master, or its folder when it is in one. Absent is on.
    pub fn master_send(&self, track: Uuid) -> bool {
        self.track_box(track)
            .is_some_and(|b| !b.has(key::MASTER_SEND) || b.get(key::MASTER_SEND).to_bool())
    }

    pub fn set_master_send(&mut self, track: Uuid, enabled: bool) {
        if self.track_box(track).is_some() {
            self.graph.set(track, key::MASTER_SEND, enabled);
        }
    }

    // --- track groups (VCA) -------------------------------------------------------------------
    //
    // A VCA master is a Track that carries no audio: it controls its members' gain, mute and solo,
    // and nothing passes through it. Membership is stored on the MEMBER (`vcaMasters`), so the
    // master is not a second list that can disagree with the first. Every refusal lives here rather
    // than in the UI: there are several ways to reach an assignment, and a rule in one of them is
    // not a rule.

    /// Adds a VCA, as ONE undo step so an undone VCA leaves no half-track behind. No default FX
    /// tree: a VCA can never hold an insert.
    pub fn add_vca_track(&mut self, name: &str) -> Uuid {
        let name = if name.is_empty() {
            self.next_default_name("VCA")
        } else {
            name.to_string()
        };
        let root = self.root;
        self.graph.transaction(|g| {
            let t = schema::add_track_raw(g, root, &name, Uuid::nil(), false);
            g.set(t, key::IS_VCA, true);
            g.set(t, key::MASTER_SEND, false); // it feeds nothing: there is nothing to feed
            t
        })
    }

    /// The VCA masters a box names, as the runtime reads them: every non-nil id.
    fn raw_vca_masters(&self, track: Uuid) -> Vec<Uuid> {
        self.graph
            .get_box(track)
            .and_then(|b| b.get_ref(key::VCA_MASTERS))
            .and_then(Value::as_array)
            .unwrap_or(&[])
            .iter()
            .map(|v| uuid_from_str(&v.to_text()))
            .filter(|id| !id.is_nil())
            .collect()
    }

    /// Whether `vca` reaches `from` by walking upwards through `vcaMasters`. The `seen` set makes it
    /// terminate on a graph that is ALREADY cyclic, which this API cannot make but a hand-edited file
    /// can: a load path that hangs is worse than one that reports nothing.
    pub fn vca_controls_track(&self, vca: Uuid, from: Uuid) -> bool {
        if vca.is_nil() || from.is_nil() {
            return false;
        }
        let mut seen = BTreeSet::from([from]);
        let mut frontier = vec![from];
        while let Some(current) = frontier.pop() {
            if current == vca {
                return true;
            }
            if self.track_box(current).is_some() {
                for m in self.raw_vca_masters(current) {
                    if seen.insert(m) {
                        frontier.push(m);
                    }
                }
            }
        }
        false
    }

    /// Whether `track` may join `vca`, and if not, the sentence that says why.
    pub fn can_assign_to_vca(&self, track: Uuid, vca: Uuid) -> Result<(), String> {
        let Some(caps) = self.caps(track) else {
            return Err("That track is not in the project any more.".into());
        };
        if !self.caps(vca).is_some_and(|c| c.is_vca()) {
            return Err("That is not a VCA group.".into());
        }
        if track == vca {
            return Err("A VCA cannot control itself.".into());
        }
        // The master bus already has one fader for the whole mix, and a VCA over it would be a
        // second one with no way to tell which is which.
        if !caps.allows_vca_membership() {
            return Err("The master bus cannot join a VCA group. Use the master fader.".into());
        }
        // Nesting is allowed and cycles are not: the per-block resolve pass multiplies each member's
        // masters recursively, and a loop there is a hang. Cheaper to refuse it once, here.
        if self.vca_controls_track(track, vca) {
            return Err(format!(
                "\"{}\" is already controlled by \"{}\", so this would make a loop.",
                self.track_name(vca),
                self.track_name(track)
            ));
        }
        Ok(())
    }

    pub fn assign_to_vca(&mut self, track: Uuid, vca: Uuid) {
        if self.can_assign_to_vca(track, vca).is_err() {
            return;
        }
        let vca_str = uuid_to_string(vca);
        let mut arr: Vec<Value> = self
            .graph
            .get_box(track)
            .and_then(|b| b.get_ref(key::VCA_MASTERS))
            .and_then(Value::as_array)
            .map(<[Value]>::to_vec)
            .unwrap_or_default();
        if arr.iter().any(|v| v.to_text() == vca_str) {
            return; // already a member: not a second copy, or the contribution would be squared
        }
        arr.push(vca_str.into());
        self.graph.set(track, key::VCA_MASTERS, arr);
    }

    pub fn remove_from_vca(&mut self, track: Uuid, vca: Uuid) {
        if self.track_box(track).is_none() {
            return;
        }
        let Some(arr) = self
            .graph
            .get_box(track)
            .and_then(|b| b.get_ref(key::VCA_MASTERS))
            .and_then(Value::as_array)
        else {
            return;
        };
        let vca_str = uuid_to_string(vca);
        let remaining: Vec<Value> = arr
            .iter()
            .filter(|v| v.to_text() != vca_str)
            .cloned()
            .collect();
        if remaining.len() != arr.len() {
            self.graph.set(track, key::VCA_MASTERS, remaining);
        }
    }

    pub fn remove_from_all_vcas(&mut self, track: Uuid) {
        let Some(b) = self.track_box(track) else {
            return;
        };
        if !b.has(key::VCA_MASTERS)
            || b.get(key::VCA_MASTERS)
                .as_array()
                .is_some_and(<[Value]>::is_empty)
        {
            return;
        }
        self.graph.set(track, key::VCA_MASTERS, Vec::<Value>::new());
    }

    /// The VCAs controlling `track`. A stale id naming no VCA is skipped, not reported.
    pub fn vca_masters_of(&self, track: Uuid) -> Vec<Uuid> {
        if self.track_box(track).is_none() {
            return Vec::new();
        }
        self.raw_vca_masters(track)
            .into_iter()
            .filter(|m| self.caps(*m).is_some_and(|c| c.is_vca()))
            .collect()
    }

    /// The tracks a VCA controls directly, in track order: a scan, not a second stored list, so it
    /// cannot disagree with the first.
    pub fn vca_members_of(&self, vca: Uuid) -> Vec<Uuid> {
        if !self.caps(vca).is_some_and(|c| c.is_vca()) {
            return Vec::new();
        }
        self.tracks()
            .into_iter()
            .filter(|t| *t != vca && self.raw_vca_masters(*t).contains(&vca))
            .collect()
    }

    pub fn can_coalesce_vca(&self, vca: Uuid) -> Result<(), String> {
        if !self.caps(vca).is_some_and(|c| c.is_vca()) {
            return Err("That is not a VCA group.".into());
        }
        if self.vca_members_of(vca).is_empty() {
            return Err("This group controls no tracks.".into());
        }
        if (self.track_gain(vca) - 1.0).abs() < 1.0e-6 {
            return Err(
                "The group fader is already at unity - there is nothing to bake in.".into(),
            );
        }
        Ok(())
    }

    /// The loudest member gain baking the group in would leave, in the runtime's float.
    pub fn peak_gain_after_coalesce(&self, vca: Uuid) -> f32 {
        if !self.caps(vca).is_some_and(|c| c.is_vca()) {
            return 0.0;
        }
        let g = self.track_gain(vca);
        self.vca_members_of(vca)
            .into_iter()
            .map(|m| self.track_gain(m) * g)
            .fold(0.0, f32::max)
    }

    /// Bakes the group fader into its members and frees it, as ONE undo step. Members are read
    /// before anything is written: a member that is itself a VCA has its own gain multiplied, and
    /// its members follow it because they read that gain, so nesting needs no second pass. The
    /// product is taken in float, as the C++ runtime gains are.
    pub fn coalesce_vca(&mut self, vca: Uuid) {
        if self.can_coalesce_vca(vca).is_err() {
            return;
        }
        let g = self.track_gain(vca);
        let updates: Vec<(Uuid, f32)> = self
            .vca_members_of(vca)
            .into_iter()
            .map(|m| (m, self.track_gain(m) * g))
            .collect();
        self.graph.transaction(|gr| {
            for (m, gain) in updates {
                gr.set(m, key::GAIN, f64::from(gain));
            }
            gr.set(vca, key::GAIN, 1.0);
        });
    }
}
