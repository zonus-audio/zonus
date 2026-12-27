//! How tracks are shown: named layouts, visibility, height, mixer width and folder collapse (the
//! view half of `ProjectTrackProps.cpp`).
//!
//! Two kinds of change land differently. A layout's CONTENT (its rows, their order, its separators)
//! is undoable: in the default layout the same drag is `move_track`, which always was. WHICH layout
//! is active, and a track's height, width, visibility and collapse, are view properties: looking
//! somewhere else is not an edit to the music.

use zonus_box::Uuid;

use super::Project;
use super::track_props::accepted_name;
use crate::schema::key;
use crate::track_layouts::{self, Entry, Layout, Scope};

/// The narrowest and widest a mixer strip may be set to (0 is the skin's default).
pub const MIN_MIXER_WIDTH: i32 = 48;
pub const MAX_MIXER_WIDTH: i32 = 260;

/// The two views a track can be hidden in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackView {
    Arrangement,
    Mixer,
}

impl TrackView {
    fn hidden_key(self) -> &'static str {
        match self {
            TrackView::Mixer => key::HIDDEN_IN_MIXER,
            TrackView::Arrangement => key::HIDDEN_IN_ARRANGEMENT,
        }
    }
}

fn active_key(scope: Scope) -> &'static str {
    match scope {
        Scope::Mixer => key::ACTIVE_LAYOUT_MIXER,
        Scope::Arrangement => key::ACTIVE_LAYOUT_ARRANGE,
    }
}

impl Project {
    fn is_master_track(&self, track: Uuid) -> bool {
        self.caps(track).is_some_and(|c| c.is_master())
    }

    /// Whether the track is hidden in a view; absent is visible.
    pub fn is_track_hidden_in(&self, track: Uuid, view: TrackView) -> bool {
        self.track_box(track)
            .is_some_and(|b| b.get(view.hidden_key()).to_bool())
    }

    /// The track's mixer strip width; 0 is the skin's default.
    pub fn track_mixer_width(&self, track: Uuid) -> i32 {
        self.track_box(track)
            .map_or(0, |b| b.get(key::MIXER_WIDTH).to_int())
    }

    // --- per-track view state ------------------------------------------------------------------

    /// Persisted, never undoable, clamped to 40..600 px.
    pub fn set_track_height(&mut self, track: Uuid, px: i32) {
        if self.track_box(track).is_some() {
            self.graph
                .set_view_property(track, key::HEIGHT_PX, px.clamp(40, 600));
        }
    }

    /// Persisted, never undoable; 0 (or less) is the skin's default and passes unclamped.
    pub fn set_track_mixer_width(&mut self, track: Uuid, px: i32) {
        let v = if px <= 0 {
            0
        } else {
            px.clamp(MIN_MIXER_WIDTH, MAX_MIXER_WIDTH)
        };
        if self.track_box(track).is_some() {
            self.graph.set_view_property(track, key::MIXER_WIDTH, v);
        }
    }

    /// Persisted, never undoable: hiding a track is not an edit to the music.
    pub fn set_track_hidden(&mut self, track: Uuid, view: TrackView, hidden: bool) {
        if self.track_box(track).is_some() {
            self.graph
                .set_view_property(track, view.hidden_key(), hidden);
        }
    }

    pub fn set_tracks_hidden(&mut self, tracks: &[Uuid], view: TrackView, hidden: bool) {
        for &t in tracks {
            self.set_track_hidden(t, view, hidden);
        }
    }

    /// Hidden tracks in a view, the master never counted.
    pub fn num_hidden_tracks(&self, view: TrackView) -> usize {
        self.tracks()
            .into_iter()
            .filter(|t| !self.is_master_track(*t) && self.is_track_hidden_in(*t, view))
            .count()
    }

    /// A folder's display state, 0..2. Persisted, never undoable.
    pub fn set_track_collapse(&mut self, track: Uuid, state: i32) {
        if self.track_box(track).is_some() {
            self.graph
                .set_view_property(track, key::FOLDER_COLLAPSE, state.clamp(0, 2));
        }
    }

    // --- named layouts -------------------------------------------------------------------------

    /// Every track but the master (pinned, never a row in a layout), in the project's order.
    pub fn track_box_ids_in_order(&self) -> Vec<Uuid> {
        self.tracks()
            .into_iter()
            .filter(|t| !self.is_master_track(*t))
            .collect()
    }

    /// Every named layout; one without a name is not one.
    pub fn track_layouts(&self) -> Vec<Layout> {
        self.view_property(key::TRACK_LAYOUTS)
            .as_array()
            .unwrap_or(&[])
            .iter()
            .map(track_layouts::from_value)
            .filter(|l| !l.name.is_empty())
            .collect()
    }

    pub fn track_layouts_of(&self, scope: Scope) -> Vec<Layout> {
        self.track_layouts()
            .into_iter()
            .filter(|l| l.scope == scope)
            .collect()
    }

    pub fn active_track_layout_name(&self, scope: Scope) -> String {
        self.view_property(active_key(scope)).to_text()
    }

    /// The active layout, or `None` for the default -- also when the active name no longer
    /// resolves: an empty mixer is a much worse failure than a forgotten choice.
    pub fn active_track_layout(&self, scope: Scope) -> Option<Layout> {
        let name = self.active_track_layout_name(scope);
        if name.is_empty() {
            return None;
        }
        self.track_layouts_of(scope)
            .into_iter()
            .find(|l| l.name == name)
    }

    /// Which layout a view reads. A view property.
    pub fn set_active_track_layout(&mut self, scope: Scope, name: &str) {
        self.set_view_property(active_key(scope), name);
    }

    /// The undoable half: the stored list itself.
    fn write_track_layouts(&mut self, all: &[Layout]) {
        let arr: Vec<_> = all.iter().map(track_layouts::to_value).collect();
        let root = self.root;
        self.graph.set(root, key::TRACK_LAYOUTS, arr);
    }

    /// Stores a layout, replacing one of the same scope and name. "" names the default layout,
    /// which is the project and cannot be overwritten.
    pub fn save_track_layout(&mut self, l: &Layout) {
        if l.name.is_empty() {
            return;
        }
        let mut all = self.track_layouts();
        match all
            .iter_mut()
            .find(|e| e.scope == l.scope && e.name == l.name)
        {
            Some(e) => *e = l.clone(),
            None => all.push(l.clone()),
        }
        self.write_track_layouts(&all);
    }

    /// Removes a layout; a view reading it goes back to the default.
    pub fn remove_track_layout(&mut self, scope: Scope, name: &str) {
        let kept: Vec<Layout> = self
            .track_layouts()
            .into_iter()
            .filter(|e| !(e.scope == scope && e.name == name))
            .collect();
        self.write_track_layouts(&kept);
        if self.active_track_layout_name(scope) == name {
            self.set_active_track_layout(scope, "");
        }
    }

    /// Renames a layout: trimmed, never empty, never a name another layout of the scope has
    /// (layouts are found by name). An active layout is followed.
    pub fn rename_track_layout(&mut self, scope: Scope, from: &str, typed: &str) -> bool {
        let Some(to) = accepted_name(typed) else {
            return false;
        };
        if to == from {
            return false;
        }
        let mut all = self.track_layouts();
        if all.iter().any(|e| e.scope == scope && e.name == to) {
            return false;
        }
        let was_active = self.active_track_layout_name(scope) == from;
        for e in &mut all {
            if e.scope == scope && e.name == from {
                e.name = to.clone();
            }
        }
        self.write_track_layouts(&all);
        if was_active {
            self.set_active_track_layout(scope, &to);
        }
        true
    }

    /// The project as it stands, as a layout: every track but the master, its visibility in the
    /// scope's view and, for the mixer, its width.
    pub fn capture_track_layout(&self, scope: Scope, name: &str) -> Layout {
        let view = match scope {
            Scope::Mixer => TrackView::Mixer,
            Scope::Arrangement => TrackView::Arrangement,
        };
        Layout {
            scope,
            name: name.to_string(),
            entries: self
                .track_box_ids_in_order()
                .into_iter()
                .map(|t| {
                    let width = if scope == Scope::Mixer {
                        self.track_mixer_width(t)
                    } else {
                        0
                    };
                    Entry::track(t, !self.is_track_hidden_in(t, view), width)
                })
                .collect(),
        }
    }

    /// The mixer's rows: the active mixer layout resolved, or the project's own tracks.
    pub fn mixer_rows(&self) -> Vec<Entry> {
        match self.active_track_layout(Scope::Mixer) {
            Some(mix) => track_layouts::reconcile(&mix, &self.track_box_ids_in_order()),
            None => self
                .track_box_ids_in_order()
                .into_iter()
                .map(|t| {
                    Entry::track(
                        t,
                        !self.is_track_hidden_in(t, TrackView::Mixer),
                        self.track_mixer_width(t),
                    )
                })
                .collect(),
        }
    }

    /// The arrangement's rows as indices into `tracks()`: the master's lane first when it is shown,
    /// then the active layout's tracks (separators skipped: a lane is a track) or the project's
    /// order. A track the layout missed is appended -- a track with no row has vanished, the one
    /// outcome this must never produce -- except the master, whose row is decided first.
    pub fn arrangement_row_order(&self) -> Vec<usize> {
        let tracks = self.tracks();
        let mut rows = Vec::new();
        let show_master = self.view_property(key::VIEW_SHOW_MASTER_LANE);
        if !show_master.is_void()
            && show_master.to_bool()
            && let Some(i) = tracks.iter().position(|t| self.is_master_track(*t))
        {
            rows.push(i);
        }
        let not_master = |i: &usize| !self.is_master_track(tracks[*i]);
        let Some(active) = self.active_track_layout(Scope::Arrangement) else {
            rows.extend((0..tracks.len()).filter(not_master));
            return rows;
        };
        for e in track_layouts::reconcile(&active, &self.track_box_ids_in_order()) {
            if e.is_separator() {
                continue;
            }
            if let Some(i) = tracks.iter().position(|t| *t == e.track) {
                rows.push(i);
            }
        }
        for i in (0..tracks.len()).filter(not_master) {
            if !rows.contains(&i) {
                rows.push(i);
            }
        }
        rows
    }
}
