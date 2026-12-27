//! The session's view state shared across panels (the C++ `ui::ViewState`): what is selected, the
//! zoom, the snap settings, the view modes. Never undoable -- selecting a track must not land on
//! the undo stack -- and announced through `changed`, so panels re-read it on the callback instead
//! of polling.
//!
//! Tracks are addressed by their box id, where C++ used the runtime track's `int` id (the P1
//! decision: the runtime id is derived, the document knows the box id).

use zonus_box::Uuid;
use zonus_model::meter_map::MeterMap;

use crate::signal::Signal;
use crate::snap_grid::SnapGrid;

/// Pixels per beat at zoom 1.
pub const BASE_PIXELS_PER_BEAT: f64 = 28.0;
pub const MIN_ZOOM: f64 = 0.25;
/// A resolution, not a taste: 28 x 1024 pixels a beat puts one sample under one pixel at 120 BPM
/// and 48 kHz, where an audio editor has to be able to get to.
pub const MAX_ZOOM: f64 = 1024.0;

/// Which view a "show hidden tracks" mode belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Arrangement,
    Mixer,
}

#[derive(Debug)]
pub struct ViewState {
    /// Announced after every change.
    pub changed: Signal,
    selected_track: Option<Uuid>,
    selected_tracks: Vec<Uuid>,
    selected_clips: Vec<Uuid>,
    selected_comps: Vec<Uuid>,
    selected_take: Option<Uuid>,
    selected_tempo_points: Vec<i32>,
    /// One lane's points at a time: selecting in another lane replaces the selection.
    selected_automation_lane: Option<Uuid>,
    selected_automation_points: Vec<i32>,
    selected_markers: Vec<i32>,
    zoom_x: f64,
    zoom_y: f64,
    show_hidden_arrangement: bool,
    show_hidden_mixer: bool,
    meter_map: MeterMap,
    snap_enabled: bool,
    snap_grid: SnapGrid,
    snap_targets: [bool; 4],
    magnetic_snap: bool,
    /// Hidden by default: the tempo map's bookkeeping, one per tempo point.
    generated_warp_visible: bool,
    grid_over_clips: bool,
    waveform_mono: bool,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            changed: Signal::default(),
            selected_track: None,
            selected_tracks: Vec::new(),
            selected_clips: Vec::new(),
            selected_comps: Vec::new(),
            selected_take: None,
            selected_tempo_points: Vec::new(),
            selected_automation_lane: None,
            selected_automation_points: Vec::new(),
            selected_markers: Vec::new(),
            zoom_x: 1.0,
            zoom_y: 1.0,
            show_hidden_arrangement: false,
            show_hidden_mixer: false,
            meter_map: MeterMap::default(),
            snap_enabled: true,
            snap_grid: SnapGrid::Beat,
            snap_targets: [true; 4],
            magnetic_snap: false,
            generated_warp_visible: false,
            grid_over_clips: true,
            waveform_mono: false,
        }
    }
}

fn toggle<T: PartialEq + Copy>(v: &mut Vec<T>, x: T) {
    if v.contains(&x) {
        v.retain(|y| *y != x);
    } else {
        v.push(x);
    }
}

impl ViewState {
    fn notify(&self) {
        self.changed.emit();
    }

    // --- tracks --------------------------------------------------------------------------------

    /// The primary (focused) track.
    pub fn selected_track(&self) -> Option<Uuid> {
        self.selected_track
    }
    pub fn selected_tracks(&self) -> &[Uuid] {
        &self.selected_tracks
    }
    pub fn is_track_selected(&self, id: Uuid) -> bool {
        self.selected_tracks.contains(&id)
    }
    /// THE selected thing is this track: it alone, and no clip, comp or take besides.
    pub fn is_sole_selected_track(&self, id: Uuid) -> bool {
        self.selected_tracks == [id]
            && self.selected_clips.is_empty()
            && self.selected_comps.is_empty()
            && self.selected_take.is_none()
    }
    /// Single-select: replaces the selection (None clears it).
    pub fn select_track(&mut self, id: Option<Uuid>) {
        if self.selected_track == id && self.selected_tracks.as_slice() == id.as_slice() {
            return;
        }
        self.selected_track = id;
        self.selected_tracks = id.into_iter().collect();
        self.notify();
    }
    /// ⌘-click: add or remove; an added track becomes primary.
    pub fn toggle_track_selection(&mut self, id: Uuid) {
        if self.selected_tracks.contains(&id) {
            self.selected_tracks.retain(|t| *t != id);
            if self.selected_track == Some(id) {
                self.selected_track = self.selected_tracks.last().copied();
            }
        } else {
            self.selected_tracks.push(id);
            self.selected_track = Some(id);
        }
        self.notify();
    }
    /// ⇧-click range or a bulk set.
    pub fn set_selected_tracks(&mut self, ids: Vec<Uuid>, primary: Option<Uuid>) {
        self.selected_tracks = ids;
        self.selected_track = primary;
        self.notify();
    }
    /// From the primary track to `clicked` inclusive, in `order` (the order the clicked panel shows
    /// its tracks); just `clicked` when the primary is not in it.
    pub fn range_to_track(&self, order: &[Uuid], clicked: Uuid) -> Vec<Uuid> {
        let a = self
            .selected_track
            .and_then(|p| order.iter().position(|t| *t == p));
        let b = order.iter().position(|t| *t == clicked);
        match (a, b) {
            (Some(a), Some(b)) => order[a.min(b)..=a.max(b)].to_vec(),
            _ => vec![clicked],
        }
    }
    pub fn clear_track_selection(&mut self) {
        if self.selected_tracks.is_empty() && self.selected_track.is_none() {
            return;
        }
        self.selected_tracks.clear();
        self.selected_track = None;
        self.notify();
    }

    // --- clips, comps and takes (clips and comps may be selected together) -----------------------

    pub fn selected_clips(&self) -> &[Uuid] {
        &self.selected_clips
    }
    pub fn is_clip_selected(&self, id: Uuid) -> bool {
        self.selected_clips.contains(&id)
    }
    pub fn select_clip(&mut self, id: Uuid) {
        self.selected_clips = vec![id];
        self.selected_comps.clear();
        self.selected_take = None;
        self.notify();
    }
    /// Keeps any comps: a mixed selection.
    pub fn add_clip_to_selection(&mut self, id: Uuid) {
        if !self.selected_clips.contains(&id) {
            self.selected_clips.push(id);
            self.notify();
        }
    }
    pub fn toggle_clip_selection(&mut self, id: Uuid) {
        toggle(&mut self.selected_clips, id);
        self.notify();
    }
    pub fn clear_clip_selection(&mut self) {
        if !self.selected_clips.is_empty() || self.selected_take.is_some() {
            self.selected_clips.clear();
            self.selected_take = None;
            self.notify();
        }
    }
    /// Replace (the clips a split or a duplicate made).
    pub fn select_clips(&mut self, ids: Vec<Uuid>) {
        self.selected_clips = ids;
        self.selected_comps.clear();
        self.selected_take = None;
        self.notify();
    }

    pub fn selected_comps(&self) -> &[Uuid] {
        &self.selected_comps
    }
    pub fn is_comp_selected(&self, id: Uuid) -> bool {
        self.selected_comps.contains(&id)
    }
    pub fn select_comp(&mut self, id: Uuid) {
        if self.selected_comps == [id] && self.selected_clips.is_empty() {
            return;
        }
        self.selected_comps = vec![id];
        self.selected_clips.clear();
        self.selected_take = None;
        self.notify();
    }
    pub fn toggle_comp_selection(&mut self, id: Uuid) {
        toggle(&mut self.selected_comps, id);
        self.notify();
    }
    pub fn select_comps(&mut self, ids: Vec<Uuid>) {
        self.selected_comps = ids;
        self.selected_clips.clear();
        self.selected_take = None;
        self.notify();
    }
    pub fn clear_comp_selection(&mut self) {
        if !self.selected_comps.is_empty() || self.selected_take.is_some() {
            self.selected_comps.clear();
            self.selected_take = None;
            self.notify();
        }
    }

    /// A take inside a comp folder: a focus of its own, exclusive with clips and comps.
    pub fn selected_take(&self) -> Option<Uuid> {
        self.selected_take
    }
    pub fn is_take_selected(&self, id: Uuid) -> bool {
        self.selected_take == Some(id)
    }
    pub fn select_take(&mut self, id: Uuid) {
        if self.selected_take == Some(id)
            && self.selected_clips.is_empty()
            && self.selected_comps.is_empty()
        {
            return;
        }
        self.selected_take = Some(id);
        self.selected_clips.clear();
        self.selected_comps.clear();
        self.notify();
    }
    pub fn clear_take_selection(&mut self) {
        if self.selected_take.take().is_some() {
            self.notify();
        }
    }
    /// Everything (replacing the whole project).
    pub fn clear_all_selection(&mut self) {
        self.clear_track_selection();
        self.clear_clip_selection();
        self.clear_comp_selection();
        self.clear_take_selection();
    }
    /// Clips and comps at once (the rubber band).
    pub fn set_selection(&mut self, clips: Vec<Uuid>, comps: Vec<Uuid>) {
        self.selected_clips = clips;
        self.selected_comps = comps;
        self.selected_take = None;
        self.notify();
    }

    // --- points and markers (indices, valid until the next edit of that list) ------------------

    pub fn selected_automation_lane(&self) -> Option<Uuid> {
        self.selected_automation_lane
    }
    pub fn selected_automation_points(&self) -> &[i32] {
        &self.selected_automation_points
    }
    pub fn is_automation_point_selected(&self, lane: Uuid, idx: i32) -> bool {
        self.selected_automation_lane == Some(lane)
            && self.selected_automation_points.contains(&idx)
    }
    pub fn select_automation_points(&mut self, lane: Uuid, indices: Vec<i32>) {
        self.selected_automation_lane = Some(lane);
        self.selected_automation_points = indices;
        self.notify();
    }
    pub fn select_automation_point(&mut self, lane: Uuid, idx: i32) {
        self.select_automation_points(lane, if idx >= 0 { vec![idx] } else { Vec::new() });
    }
    pub fn clear_automation_point_selection(&mut self) {
        if self.selected_automation_points.is_empty() && self.selected_automation_lane.is_none() {
            return;
        }
        self.selected_automation_points.clear();
        self.selected_automation_lane = None;
        self.notify();
    }

    pub fn selected_tempo_points(&self) -> &[i32] {
        &self.selected_tempo_points
    }
    pub fn is_tempo_point_selected(&self, idx: i32) -> bool {
        self.selected_tempo_points.contains(&idx)
    }
    pub fn select_tempo_point(&mut self, idx: i32) {
        self.selected_tempo_points = if idx >= 0 { vec![idx] } else { Vec::new() };
        self.notify();
    }
    pub fn toggle_tempo_point_selection(&mut self, idx: i32) {
        toggle(&mut self.selected_tempo_points, idx);
        self.notify();
    }
    pub fn select_tempo_points(&mut self, indices: Vec<i32>) {
        self.selected_tempo_points = indices;
        self.notify();
    }
    pub fn clear_tempo_point_selection(&mut self) {
        if !self.selected_tempo_points.is_empty() {
            self.selected_tempo_points.clear();
            self.notify();
        }
    }

    pub fn selected_markers(&self) -> &[i32] {
        &self.selected_markers
    }
    pub fn is_marker_selected(&self, idx: i32) -> bool {
        self.selected_markers.contains(&idx)
    }
    pub fn select_marker(&mut self, idx: i32) {
        self.selected_markers = if idx >= 0 { vec![idx] } else { Vec::new() };
        self.notify();
    }
    pub fn toggle_marker_selection(&mut self, idx: i32) {
        toggle(&mut self.selected_markers, idx);
        self.notify();
    }
    pub fn select_markers(&mut self, indices: Vec<i32>) {
        self.selected_markers = indices;
        self.notify();
    }
    pub fn clear_marker_selection(&mut self) {
        if !self.selected_markers.is_empty() {
            self.selected_markers.clear();
            self.notify();
        }
    }

    // --- zoom and the grid ---------------------------------------------------------------------

    pub fn zoom_x(&self) -> f64 {
        self.zoom_x
    }
    pub fn zoom_y(&self) -> f64 {
        self.zoom_y
    }
    pub fn pixels_per_beat(&self) -> f64 {
        BASE_PIXELS_PER_BEAT * self.zoom_x
    }
    pub fn set_zoom_x(&mut self, z: f64) {
        let z = z.clamp(MIN_ZOOM, MAX_ZOOM);
        if !approximately_equal(z, self.zoom_x) {
            self.zoom_x = z;
            self.notify();
        }
    }
    pub fn set_zoom_y(&mut self, z: f64) {
        let z = z.clamp(MIN_ZOOM, MAX_ZOOM);
        if !approximately_equal(z, self.zoom_y) {
            self.zoom_y = z;
            self.notify();
        }
    }

    pub fn meter_map(&self) -> &MeterMap {
        &self.meter_map
    }
    /// Only when it is a DIFFERENT grid: the reconcile hands it over on every graph change, and ten
    /// views repaint on the announcement.
    pub fn set_meter_map(&mut self, m: MeterMap) {
        if self.meter_map.has_same_shape_as(&m) {
            return;
        }
        self.meter_map = m;
        self.notify();
    }

    /// "Show hidden tracks", per view: a view mode, not project state.
    pub fn is_showing_hidden(&self, v: View) -> bool {
        match v {
            View::Arrangement => self.show_hidden_arrangement,
            View::Mixer => self.show_hidden_mixer,
        }
    }
    pub fn set_showing_hidden(&mut self, v: View, on: bool) {
        let f = match v {
            View::Arrangement => &mut self.show_hidden_arrangement,
            View::Mixer => &mut self.show_hidden_mixer,
        };
        if *f != on {
            *f = on;
            self.notify();
        }
    }

    /// Global snap; every drag XORs it with ⌘ held.
    pub fn is_snap_enabled(&self) -> bool {
        self.snap_enabled
    }
    pub fn set_snap_enabled(&mut self, on: bool) {
        if self.snap_enabled != on {
            self.snap_enabled = on;
            self.notify();
        }
    }
    pub fn snap_grid(&self) -> SnapGrid {
        self.snap_grid
    }
    pub fn set_snap_grid(&mut self, g: SnapGrid) {
        if self.snap_grid != g {
            self.snap_grid = g;
            self.notify();
        }
    }
    /// The grid step in quarter-note beats at `beat`.
    pub fn snap_step_at(&self, beat: f64) -> f64 {
        self.snap_grid.step_in_beats(&self.meter_map, beat)
    }
    pub fn snap_to_grid(&self) -> bool {
        self.snap_targets[0]
    }
    /// Other clips' edges.
    pub fn snap_to_events(&self) -> bool {
        self.snap_targets[1]
    }
    pub fn snap_to_markers(&self) -> bool {
        self.snap_targets[2]
    }
    pub fn snap_to_playhead(&self) -> bool {
        self.snap_targets[3]
    }
    pub fn set_snap_targets(&mut self, grid: bool, events: bool, markers: bool, playhead: bool) {
        self.snap_targets = [grid, events, markers, playhead];
        self.notify();
    }
    pub fn is_magnetic_snap(&self) -> bool {
        self.magnetic_snap
    }
    pub fn set_magnetic_snap(&mut self, on: bool) {
        if self.magnetic_snap != on {
            self.magnetic_snap = on;
            self.notify();
        }
    }

    pub fn show_generated_warp(&self) -> bool {
        self.generated_warp_visible
    }
    pub fn set_show_generated_warp(&mut self, show: bool) {
        if self.generated_warp_visible != show {
            self.generated_warp_visible = show;
            self.notify();
        }
    }
    pub fn is_waveform_mono(&self) -> bool {
        self.waveform_mono
    }
    pub fn set_waveform_mono(&mut self, mono: bool) {
        if self.waveform_mono != mono {
            self.waveform_mono = mono;
            self.notify();
        }
    }
    /// The bar/beat grid faintly over the clips too: a preference, persisted in `UiSettings`.
    pub fn is_grid_over_clips(&self) -> bool {
        self.grid_over_clips
    }
    pub fn set_grid_over_clips(&mut self, on: bool) {
        if self.grid_over_clips != on {
            self.grid_over_clips = on;
            self.notify();
        }
    }
}

/// Equal within a relative epsilon, or both tiny.
fn approximately_equal(a: f64, b: f64) -> bool {
    let diff = (a - b).abs();
    diff <= f64::MIN_POSITIVE || diff <= f64::EPSILON * a.abs().max(b.abs())
}
