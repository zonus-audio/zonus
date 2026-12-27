//! `Project`: the document behind an open project (the graph-side part of the C++ `model::Project`).
//!
//! P1 ports the document only: the graph, the root, the rate the document is read at, and the
//! operations that edit or read the graph. The runtime the C++ class also owns (tracks, clips, the
//! media library) is derived from the graph and comes with the engine (P2). This first slice holds
//! what the bundle needs to open and save a project; the editing operations of P1 step 4 join it.

mod automation;
mod automation_cc_write;
mod automation_lanes;
mod automation_write;
mod click;
mod clip_import;
mod clip_internal;
mod clip_loops;
mod clip_tempo;
mod clip_verbs;
mod clipboard;
mod clips;
mod comp_edits;
mod comps;
mod duplicate;
mod freeze;
mod fx;
mod fx_chains;
mod fx_device;
mod fx_native;
mod fx_roles;
mod instruments;
mod layouts;
mod markers;
mod media;
mod meter;
mod metronome;
mod midi_clips;
mod midi_files;
mod param_capture;
mod presets;
mod sends;
mod stretch;
mod take_import;
mod take_moves;
mod tempo;
mod track_edits;
mod track_props;
mod track_templates;
mod tracks;
mod view;
mod warp;

pub use automation_cc_write::{CC_HELD_FOR_MS, CcReading};
pub use click::CLICK_DEVICE_ID;
pub use clip_import::{ImportBatchResult, ImportDestination, ImportedFile};
pub use clip_internal::{
    WarpMarker, box_formants, box_stretch_ratio, box_transpose, markers_bend, read_warp_markers,
};
pub use clipboard::{AudioClipping, Clipping};
pub use clips::ClipInput;
pub use comps::RecordedTakeSpec;
pub use fx::{
    DeviceRuntime, FxPlacement, OutputBus, ParamAxis, PathPoint, ProcessorFacts, RunningState,
    SidechainInputFacts,
};
pub use fx_device::ALL_CHANNELS;
pub use fx_roles::{ChainRoles, IsInstrument};
pub use instruments::{
    InstrumentOutputs, OutputBusAt, fitting_buses, output_buses_of, output_buses_width,
};
pub use layouts::{MAX_MIXER_WIDTH, MIN_MIXER_WIDTH, TrackView};
pub use media::MediaPoolRow;
pub use metronome::MediaTarget;
pub use midi_clips::MidiClipPlacement;
pub use midi_files::{MidiDestination, MidiImportOptions, MidiImportQuestions, MidiImportResult};
pub use param_capture::DeviceEdit;
pub use sends::{SendChannels, SendControls, TrackHwSend, TrackSend};
pub(crate) use sends::{has_same as has_same_send, make_send};
pub use take_moves::TakeWindow;
pub use track_props::{MetronomeOverrides, ParentMapping, TrackNameError};
pub use track_templates::TemplateInsert;
pub use tracks::TrackCaps;
pub use view::{
    COLOUR_RANGE_MAX_HZ, COLOUR_RANGE_MIN_HZ, COLOUR_RANGE_MIN_OCTAVES, ColourHues, ColourRange,
    HueBrightness, SpectrogramRange, WaveformDisplay, clamped_colour_hues, clamped_colour_range,
    colour_hues_presets, colour_range_presets, describe_colour_hues, describe_colour_range,
};

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use zonus_box::{BoxData, BoxGraph, Notification, Uuid, Value};

use crate::marker_list::MarkerList;
use crate::media_index;
use crate::meter_map::MeterMap;
use crate::schema::{self, key, types};
use crate::tempo_map::{DEFAULT_BPM, TempoMap};
use crate::time::TimeConv;
use crate::timeline::{Comp, CompSegment, DEFAULT_COMP_XFADE_MS, TempoPoint};

/// The rate a project reads at before anything says otherwise (C++ `getSampleRate`'s default).
pub const DEFAULT_SAMPLE_RATE: f64 = 48000.0;

#[derive(Debug)]
pub struct Project {
    graph: BoxGraph,
    root: Uuid,
    /// The engine's rate once prepared; 0 before, when the document's own declaration is used.
    engine_rate: f64,
    /// Where this project's media and peak sidecars live: the bundle it was opened from or last
    /// saved to. `None` for a project that has never been on disk.
    media_dir: Option<PathBuf>,
    peaks_dir: Option<PathBuf>,
    /// The bundle's `freeze/` once the project has a folder (`freeze_files`).
    freeze_dir: Option<PathBuf>,
    /// Media the graph names that could not be found when the project was opened. While any are
    /// missing a save sweeps nothing: its keep-list would be short.
    missing_media: Vec<String>,
    /// Saves leave media nothing in this project names (`keep_unreferenced_media`).
    keep_unreferenced_media: bool,
    /// The project came with an undo history that was not taken (`set_history_refused`).
    history_refused: bool,
    /// The tempo map as of the last sync, and the sync it was built at. C++ rebuilt its live map
    /// on the sync after each commit, so inside an open transaction everything read the map from
    /// before it; this cache keeps exactly that.
    tempo_cache: RefCell<Option<(u64, TempoMap)>>,
    /// The meter map, cached the same way and for the same reason.
    meter_cache: RefCell<Option<(u64, MeterMap)>>,
    /// The marker list, cached the same way; also keyed by the rate it was read at, since markers
    /// are stored in seconds and read as samples.
    marker_cache: RefCell<Option<((u64, u64), MarkerList)>>,
    /// Every track's send list as the runtime holds it, cached per commit like the tempo map: the
    /// C++ cue and send-route checks read runtime tracks reconciled on the sync after a commit.
    sends_cache: RefCell<Option<(u64, sends::SendLists)>>,
    /// The runtime's devices, asked for their state before a device or its track goes.
    device_runtime: Option<Box<dyn DeviceRuntime>>,
    /// What this machine binds the bus names to; the app's, never saved.
    bus_bindings: Option<crate::bus_bindings::BusBindings>,
    /// The MIDI output ports open on this machine, as the app reports them (C++ resolves a track's
    /// output name to a port index); `None` until it does. Never saved.
    midi_outputs_open: Option<std::collections::BTreeSet<String>>,
    /// The built-in devices this session can make (C++ `createDevice`).
    device_catalog: Option<Box<dyn crate::devices::DeviceCatalog>>,
    /// The application's fader axis for gain lanes (C++ `setFaderRange`); none headless.
    fader_range: Option<crate::automation_curve::ValueRange>,
    /// Tracks whose freeze render exists, as the runtime reports it; with the `frozen` flag, what
    /// locks a track's edits.
    frozen_audio: std::collections::BTreeSet<Uuid>,
    /// Each media's length in engine-rate samples, by media name, as the runtime reports it: what
    /// the warp maps and a following comp's takes are measured against (C++ read it off the runtime
    /// source).
    media_lengths: std::collections::BTreeMap<String, i64>,
    /// Each running device's editor capture between batches (`capture_device_edits`), never saved.
    param_captures: std::collections::BTreeMap<Uuid, param_capture::ParamCapture>,
    /// Each media's channel count, by media name, as the runtime reports it (the media pool).
    media_channels: std::collections::BTreeMap<String, i32>,
    /// Whether a hosted plug-in's format declares it an instrument (C++ `pluginIsInstrument`); none
    /// headless, where a plug-in's role is guessed from its processor.
    plugin_is_instrument: Option<fx_roles::InstrumentQuery>,
    /// The automation write passes open now (session state: never saved, never undoable).
    write_passes: automation_write::WritePasses,
    cc_write_state: automation_cc_write::CcWriteState,
}

impl Default for Project {
    fn default() -> Self {
        Self::new()
    }
}

impl Project {
    /// A new, empty project: a root box and no tracks. Creating the root is itself undoable, as in
    /// C++, so a fresh project already has a history.
    pub fn new() -> Self {
        let mut graph = BoxGraph::new();
        let root = schema::create_root(&mut graph, "Untitled", 120.0);
        graph.take_notifications();
        Self {
            graph,
            root,
            engine_rate: 0.0,
            media_dir: None,
            peaks_dir: None,
            freeze_dir: None,
            missing_media: Vec::new(),
            keep_unreferenced_media: false,
            history_refused: false,
            tempo_cache: RefCell::new(None),
            meter_cache: RefCell::new(None),
            marker_cache: RefCell::new(None),
            sends_cache: RefCell::new(None),
            device_runtime: None,
            bus_bindings: None,
            midi_outputs_open: None,
            device_catalog: None,
            fader_range: None,
            frozen_audio: Default::default(),
            media_lengths: Default::default(),
            param_captures: Default::default(),
            media_channels: Default::default(),
            plugin_is_instrument: None,
            write_passes: Default::default(),
            cc_write_state: Default::default(),
        }
    }

    pub fn graph(&self) -> &BoxGraph {
        &self.graph
    }

    /// The graph, for edits. Every edit is an undoable step or part of one.
    pub fn graph_mut(&mut self) -> &mut BoxGraph {
        &mut self.graph
    }

    /// The notifications queued since they were last taken (see `zonus_box::BoxGraph`).
    pub fn take_notifications(&mut self) -> Vec<Notification> {
        self.graph.take_notifications()
    }

    pub fn root(&self) -> Uuid {
        self.root
    }

    /// The root box. `None` only when the root itself has been undone away (undoing a fresh
    /// project's creation); everything reading it then answers its default.
    pub fn root_box(&self) -> Option<&BoxData> {
        self.graph.get_box(self.root)
    }

    pub(crate) fn root_value(&self, key: &str) -> Value {
        self.root_box().map(|r| r.get(key)).unwrap_or_default()
    }

    /// The engine's rate from now on (C++ `prepareForEngine`, without the runtime half).
    pub fn prepare_for_engine(&mut self, sample_rate: f64) {
        self.engine_rate = sample_rate;
    }

    /// The project's declared rate: the root's `sampleRate`, 48 kHz for a project from before it.
    pub fn sample_rate(&self) -> f64 {
        match self.root_value(key::SAMPLE_RATE) {
            Value::Void => DEFAULT_SAMPLE_RATE,
            v => v.to_double(),
        }
    }

    /// Seconds to samples at the rate the runtime uses: the engine's once prepared, the declared
    /// one before.
    pub fn time_conv(&self) -> TimeConv {
        TimeConv::new(if self.engine_rate > 0.0 {
            self.engine_rate
        } else {
            self.sample_rate()
        })
    }

    /// Replaces the whole document with a serialised graph (C++ `loadGraphFromVar`). False when the
    /// value is not a graph or has no root box; the project is then left with whatever loaded.
    pub fn load_graph_from_value(&mut self, graph: &Value) -> bool {
        let ok = self.graph.from_value(graph);
        let root = self
            .graph
            .boxes_of_type(types::ROOT)
            .next()
            .map(BoxData::id);
        if let Some(r) = root {
            self.root = r;
        }
        ok && root.is_some()
    }

    /// The project's tempo map as of the last committed change (see `tempo_cache`).
    pub fn tempo_map(&self) -> TempoMap {
        let now = self.graph.sync_count();
        if let Some((at, map)) = self.tempo_cache.borrow().as_ref()
            && *at == now
        {
            return map.clone();
        }
        let map = self.read_tempo_map();
        *self.tempo_cache.borrow_mut() = Some((now, map.clone()));
        map
    }

    /// The tempo points on the root as they are stored. A project from before the tempo map has a
    /// legacy scalar `tempo` (or nothing), which reads as one point.
    fn read_tempo_map(&self) -> TempoMap {
        let Some(root) = self.root_box() else {
            return TempoMap::default();
        };
        let get = |v: &Value, k: &str, d: Value| {
            v.as_object().and_then(|o| o.get(k)).cloned().unwrap_or(d)
        };
        let mut pts: Vec<TempoPoint> = root
            .get(key::TEMPO_POINTS)
            .as_array()
            .unwrap_or(&[])
            .iter()
            .map(|v| TempoPoint {
                beat: get(v, "beat", 0.0.into()).to_double(),
                bpm: get(v, "bpm", DEFAULT_BPM.into()).to_double(),
                ramp: get(v, "ramp", true.into()).to_bool(), // older files (no "ramp") ramp
            })
            .collect();
        if pts.is_empty() {
            let bpm = root
                .get_ref(key::TEMPO)
                .map_or(DEFAULT_BPM, Value::to_double);
            pts.push(TempoPoint {
                beat: 0.0,
                bpm,
                ramp: true,
            });
        }
        TempoMap::new(pts).with_beat_offset(root.get(key::GRID_BEAT_OFFSET).to_double())
    }

    pub fn undo(&mut self) {
        self.graph.undo();
    }

    pub fn redo(&mut self) {
        self.graph.redo();
    }

    pub fn clear_undo_history(&mut self) {
        self.graph.clear_history();
    }

    /// Sets a view property on the root: saved, announced, never undoable.
    pub fn set_view_property(&mut self, key: &str, value: impl Into<Value>) {
        let root = self.root;
        self.graph.set_view_property(root, key, value);
    }

    pub fn view_property(&self, key: &str) -> Value {
        self.root_value(key)
    }

    // --- media ----------------------------------------------------------------------------------

    pub fn media_dir(&self) -> Option<&Path> {
        self.media_dir.as_deref()
    }

    pub fn peaks_dir(&self) -> Option<&Path> {
        self.peaks_dir.as_deref()
    }

    /// Where media resolves from now on: the bundle just opened or saved.
    pub fn set_media_folders(&mut self, media: &Path, peaks: &Path) {
        self.media_dir = Some(media.to_path_buf());
        self.peaks_dir = Some(peaks.to_path_buf());
    }

    /// The bundle's freeze folder; none until the project is saved or opened from a folder, when
    /// freezes go to the application-data fallback (`freeze_files`).
    pub fn freeze_dir(&self) -> Option<&Path> {
        self.freeze_dir.as_deref()
    }

    pub fn set_freeze_dir(&mut self, dir: Option<&Path>) {
        self.freeze_dir = dir.map(Path::to_path_buf);
    }

    /// While `on`, a save sweeps no media out of the bundle: something outside the project still
    /// names files in it (a state kept for recovery after a crash).
    pub fn keep_unreferenced_media(&mut self, on: bool) {
        self.keep_unreferenced_media = on;
    }

    pub(crate) fn keeps_unreferenced_media(&self) -> bool {
        self.keep_unreferenced_media || self.history_refused
    }

    /// Whether the undo history found on opening was refused (damaged, or of another state of the
    /// document). Recordings only it named are then unknown here, so no save of this session sweeps
    /// them: the person may still put back the file that belongs to that history.
    pub(crate) fn set_history_refused(&mut self, refused: bool) {
        self.history_refused = refused;
    }

    pub fn missing_media(&self) -> &[String] {
        &self.missing_media
    }

    /// Notes which of the media the graph's clips and takes name are not in the media folder.
    pub fn recount_missing_media(&mut self) {
        let dir = self.media_dir.clone();
        let mut missing = Vec::new();
        for b in self.graph.boxes_of_type(types::AUDIO_CLIP) {
            let name = b.get(key::MEDIA).to_text();
            let found = dir.as_ref().is_some_and(|d| d.join(&name).is_file());
            if !name.is_empty() && !found && !missing.contains(&name) {
                missing.push(name);
            }
        }
        self.missing_media = missing;
    }

    /// The media names on the graph's clip and take boxes (not the history's).
    pub fn graph_media_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for b in self.graph.boxes_of_type(types::AUDIO_CLIP) {
            let n = b.get(key::MEDIA).to_text();
            if !n.is_empty() && !names.contains(&n) {
                names.push(n);
            }
        }
        names
    }

    /// Every media name the project still needs: on a clip or take box, or anywhere an undo or a
    /// redo can bring back. What a save keeps a file for.
    pub fn referenced_media_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        let mut add = |v: &Value| {
            let n = v.to_text();
            if !n.is_empty() && !names.contains(&n) {
                names.push(n);
            }
        };
        for b in self.graph.boxes_of_type(types::AUDIO_CLIP) {
            add(&b.get(key::MEDIA));
        }
        self.graph.for_each_history_value(key::MEDIA, &mut add);
        names
    }

    /// Drops what the media index knows about media the project no longer names. A view property,
    /// so a save stays no edit.
    pub fn prune_media_index(&mut self, keep: &[String]) {
        let index = media_index::read_index(&self.view_property(key::MEDIA_INDEX));
        if index.is_empty() {
            return;
        }
        let kept = media_index::pruned(&index, keep);
        if kept.len() != index.len() {
            self.set_view_property(key::MEDIA_INDEX, media_index::write_index(&kept));
        }
    }

    // --- comps ----------------------------------------------------------------------------------

    pub fn take_ids(&self, comp_group: Uuid) -> Vec<Uuid> {
        self.graph
            .get_box(comp_group)
            .map(|cg| schema::child_ids(cg, key::TAKES))
            .unwrap_or_default()
    }

    /// A take's lane, or -1 when it does not say (the caller falls back to its index).
    pub fn take_lane(&self, take: Uuid) -> i32 {
        self.graph
            .get_box(take)
            .and_then(|b| b.get_ref(key::TAKE_LANE))
            .map_or(-1, Value::to_int)
    }

    /// A comp group's comps in samples. Both segment edges are POSITIONS, converted independently,
    /// which keeps consecutive segments sharing a boundary sample after any change of rate. A legacy
    /// single-comp box reads as one comp.
    pub fn comps(&self, comp_group: Uuid) -> Vec<Comp> {
        let Some(cg) = self.graph.get_box(comp_group) else {
            return Vec::new();
        };
        let tc = self.time_conv();
        let read_segments = |v: &Value| -> Vec<CompSegment> {
            v.as_array()
                .unwrap_or(&[])
                .iter()
                .map(|sv| CompSegment {
                    from: tc.to_samples(sv.get("fromSec").to_double()),
                    to: tc.to_samples(sv.get("toSec").to_double()),
                    lane: sv.get("take").to_int(),
                })
                .collect()
        };
        match cg
            .get_ref(key::COMPS)
            .and_then(Value::as_array)
            .filter(|a| !a.is_empty())
        {
            Some(arr) => arr
                .iter()
                .map(|cv| Comp {
                    name: cv.get("name").to_text(),
                    segments: read_segments(cv.get("comp")),
                    xfade: tc.to_samples(cv.get("xfadeSec").to_double()),
                })
                .collect(),
            None => vec![Comp {
                name: String::new(),
                segments: read_segments(&cg.get(key::COMP)),
                xfade: crate::boxtime::xfade(cg, &tc),
            }],
        }
    }

    pub fn active_comp(&self, comp_group: Uuid) -> i32 {
        let Some(cg) = self.graph.get_box(comp_group) else {
            return 0;
        };
        let last = (self.comps(comp_group).len() as i32 - 1).max(0);
        cg.get(key::ACTIVE_COMP).to_int().clamp(0, last)
    }

    /// Writes comps and the active index, with no transaction of its own.
    pub fn write_comps_raw(&mut self, comp_group: Uuid, comps: &[Comp], active: i32) {
        let tc = self.time_conv();
        schema::write_comps_onto(&mut self.graph, comp_group, &tc, comps, active);
    }

    /// The crossfade a NEW comp boundary gets, in ms: the root's setting, clamped to 0..200.
    pub fn comp_xfade_ms(&self) -> f64 {
        match self.root_value(key::COMP_XFADE_MS) {
            Value::Void => DEFAULT_COMP_XFADE_MS,
            v => v.to_double().clamp(0.0, 200.0),
        }
    }
}

/// A crossfade in ms as samples (C++ `CompGroup::xfadeSamples`). Zero stays zero, a deliberate hard
/// cut, and anything else is at least one sample; truncated, not rounded.
pub fn comp_xfade_samples(ms: f64, sample_rate: f64) -> i64 {
    if ms <= 0.0 {
        return 0;
    }
    (ms * 0.001 * sample_rate.max(1.0)).max(1.0) as i64
}
