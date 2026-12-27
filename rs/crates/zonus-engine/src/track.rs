//! A track (the C++ `engine/Track`, split along its seams): one unified audio/MIDI track with mixer
//! parameters, routing, and the clips, comps and freeze it plays. The live parameters are in
//! `track_params.rs`, the render in `track_render.rs`; the FX trees, automation and MIDI scheduling
//! arrive with their own steps.
//!
//! A master or a VCA master is an ordinary track with a flag, and what it may do is asked of its
//! capabilities (the model's `TrackCaps`) rather than of the flags.

use std::sync::Arc;

use zonus_box::Uuid;
use zonus_media::source::AudioSourcePtr;
use zonus_model::midi_clip::MidiClip;
use zonus_model::project::TrackCaps;
use zonus_model::timeline::DEFAULT_TRACK_HEIGHT_PX;

use crate::audio_clip::AudioClip;
use crate::automation::{
    AutomatedCc, AutomatedSend, AutomationBinding, AutomationLaneView, CcCapture,
};
use crate::buffer::AudioBuffer;
use crate::comp_group::CompGroup;
use crate::fx_graph::EVENT_CAPACITY;
use crate::midi_clip_plan::{ChaseScratch, ClipPlan};
use crate::track_fx::FxTreeSlot;
use crate::track_params::PREVIEW_CAPACITY;
use crate::track_params::{ANY_MIDI_SOURCE, TrackParams};
use crate::types::{MAX_TRACK_CHANNELS, MIN_TRACK_CHANNELS, SampleCount};
use crate::vca::VcaNode;
use zonus_plugin_api::{EventList, Transport as PluginTransport};

/// Where a send taps the signal. Persisted numbers, so the order cannot change.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SendTap {
    /// After the fader, post-pan.
    #[default]
    PostFader = 0,
    /// After the FX chain, before the fader.
    PreFader = 1,
    /// Before the FX chain entirely.
    PreFx = 2,
}

impl SendTap {
    pub fn from_i32(v: i32) -> Self {
        match v {
            1 => Self::PreFader,
            2 => Self::PreFx,
            _ => Self::PostFader,
        }
    }
}

/// A point on the channel path that a tree taps or returns to, ordered DOWNSTREAM, so a return
/// above its own tap (feedback) is a `<`. Deliberately not `SendTap`'s numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum PathPoint {
    #[default]
    PrePan = 0,
    PostPan = 1,
    PostFader = 2,
}

/// The path point a send's tap names: pre-FX and pre-fader both sit before pan.
pub fn point_of_send_tap(t: SendTap) -> PathPoint {
    if t == SendTap::PostFader {
        PathPoint::PostFader
    } else {
        PathPoint::PrePan
    }
}

/// A send to another track.
#[derive(Clone, Debug, PartialEq)]
pub struct Send {
    pub target: Uuid,
    pub gain: f32,
    /// -1 left .. 1 right.
    pub pan: f32,
    pub tap: SendTap,
    pub mute: bool,
    pub phase: bool,
    /// `src_count` channels from `src_first` (0 = all), onto the target from `dst_first`.
    pub src_first: i32,
    pub src_count: i32,
    pub dst_first: i32,
}

impl Default for Send {
    fn default() -> Self {
        Self {
            target: Uuid::nil(),
            gain: 1.0,
            pan: 0.0,
            tap: SendTap::PostFader,
            mute: false,
            phase: false,
            src_first: 0,
            src_count: 0,
            dst_first: 0,
        }
    }
}

/// A send to a hardware output bus, resolved to combined-output channels; additive to the parent
/// feed. A fixed array, so copying the list in a block does not allocate.
#[derive(Clone, Debug, PartialEq)]
pub struct HwSend {
    /// The bus's name, for display.
    pub bus: String,
    /// The bus's combined-output channels in order; the first `num_outputs` count, and none is an
    /// unbound bus, silent. One is a mono bus.
    pub outputs: [i32; MAX_TRACK_CHANNELS as usize],
    pub num_outputs: i32,
    pub src_first: i32,
    pub src_count: i32,
    pub dst_first: i32,
    pub gain: f32,
    pub pan: f32,
    pub tap: SendTap,
    pub mute: bool,
    pub phase: bool,
}

impl Default for HwSend {
    fn default() -> Self {
        Self {
            bus: String::new(),
            outputs: [0; MAX_TRACK_CHANNELS as usize],
            num_outputs: 0,
            src_first: 0,
            src_count: 0,
            dst_first: 0,
            gain: 1.0,
            pan: 0.0,
            tap: SendTap::PostFader,
            mute: false,
            phase: false,
        }
    }
}

/// Which view a track is hidden in: hiding never changes what is heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Arrangement,
    Mixer,
}

pub struct Track {
    id: i32,
    name: String,
    box_id: Uuid,
    parent_box_id: Uuid,
    folder: bool,
    master: bool,
    vca: bool,
    num_channels: i32,
    /// Display only; the resolved channels are in the params.
    input_bus_name: String,
    midi_source_name: String,
    midi_output_name: String,
    pub(crate) sends: Vec<Send>,
    pub(crate) hw_sends: Vec<HwSend>,
    vca_masters: Vec<Uuid>,
    colour: u32,
    height_px: i32,
    collapse_state: i32,
    hidden_in_arrangement: bool,
    hidden_in_mixer: bool,
    mixer_width: i32,
    pub(crate) params: Arc<TrackParams>,
    pub(crate) clips: Vec<AudioClip>,
    pub(crate) midi_clips: Vec<MidiClip>,
    /// Each MIDI clip compiled; see track_midi.rs.
    pub(crate) midi_plans: Vec<ClipPlan>,
    pub(crate) chase_scratch: ChaseScratch,
    pub(crate) midi_active_last_block: bool,
    /// The editor's audition, from the message thread (`TrackParams::preview_note_on`).
    pub(crate) preview_rx: rtrb::Consumer<[u8; 3]>,
    /// The Note Off owed for an audition that reached the MIDI stream.
    pub(crate) preview_sounding: Option<[u8; 3]>,
    /// A release inherited from the track this one replaced.
    pub(crate) preview_release: Option<[u8; 3]>,
    pub(crate) comp_groups: Vec<CompGroup>,
    pub(crate) frozen_audio: Option<AudioSourcePtr>,
    // Render state, sized in `prepare`; see track_render.rs.
    pub(crate) prepared_block: usize,
    pub(crate) comp_scratch: AudioBuffer,
    pub(crate) pre_fx_buffer: AudioBuffer,
    pub(crate) fx_running: bool,
    pub(crate) sample_rate: f64,
    /// Tree 0 is the default insert chain; see track_fx.rs.
    pub(crate) fx_trees: Vec<FxTreeSlot>,
    pub(crate) divert_scratch: AudioBuffer,
    pub(crate) sidechain_buffer: AudioBuffer,
    pub(crate) sidechain_sources: Vec<Uuid>,
    pub(crate) sidechain_taps: Vec<SendTap>,
    /// What the banks below pre-pan are handed: the clips' MIDI is behind them.
    pub(crate) no_midi: EventList,
    /// The musical position the plugins see this block; the engine sets it.
    pub(crate) fx_transport: PluginTransport,
    // Automation; see track_automation.rs.
    pub(crate) automation: Vec<AutomationBinding>,
    pub(crate) automation_lane_views: Vec<AutomationLaneView>,
    pub(crate) auto_sends: Vec<AutomatedSend>,
    pub(crate) auto_ccs: Vec<AutomatedCc>,
    /// What was last sent per controller, so a held envelope is silent on the wire; -1 never.
    pub(crate) last_sent_cc: [i32; 128],
    pub(crate) cc_filter_scratch: EventList,
    pub(crate) cc_captures: Vec<CcCapture>,
    /// The track's own sample clock, for how long ago a controller moved.
    pub(crate) live_clock: i64,
    pub(crate) last_applied_gain: Option<f32>,
    pub(crate) last_pan: Option<(f32, f32)>,
    pub(crate) last_width: Option<f32>,
    /// Its task's figures for the performance panel (`perf.rs`), and whether this block measures
    /// its devices.
    pub(crate) perf: Arc<crate::perf::TrackPerf>,
    pub(crate) measure: bool,
    /// Which of its lanes `resolve_automation` resolves: all of them, or one side of a track
    /// rendered ahead (`anticipation.rs`).
    pub(crate) automation_scope: AutomationScope,
    /// A solo silences the track this block, its FX tails with it (`Track::resolve_solo_cut`).
    pub(crate) solo_cut: bool,
    /// Played by hand since a solo silenced it: heard until the solo ends or it renders ahead.
    pub(crate) played_by_hand: bool,
}

/// Which envelopes a track resolves. A track rendered ahead is two: the shell in the callback
/// resolves the mixer's at the position heard, the real track the chain's at the position it
/// renders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AutomationScope {
    #[default]
    All,
    Mixer,
    Chain,
}

impl Track {
    pub fn new(id: i32, name: impl Into<String>) -> Self {
        let (preview_tx, preview_rx) = rtrb::RingBuffer::new(PREVIEW_CAPACITY);
        let params = TrackParams::default();
        params.set_preview_sender(preview_tx);
        Self {
            id,
            name: name.into(),
            box_id: Uuid::nil(),
            parent_box_id: Uuid::nil(),
            folder: false,
            master: false,
            vca: false,
            num_channels: MIN_TRACK_CHANNELS,
            input_bus_name: String::new(),
            midi_source_name: String::new(),
            midi_output_name: String::new(),
            sends: Vec::new(),
            hw_sends: Vec::new(),
            vca_masters: Vec::new(),
            colour: 0xff56_72a2, // RGB 86, 114, 162
            height_px: DEFAULT_TRACK_HEIGHT_PX,
            collapse_state: 0,
            hidden_in_arrangement: false,
            hidden_in_mixer: false,
            mixer_width: 0,
            params: Arc::new(params),
            clips: Vec::new(),
            midi_clips: Vec::new(),
            midi_plans: Vec::new(),
            chase_scratch: ChaseScratch::default(),
            midi_active_last_block: false,
            preview_rx,
            preview_sounding: None,
            preview_release: None,
            comp_groups: Vec::new(),
            frozen_audio: None,
            prepared_block: 0,
            comp_scratch: AudioBuffer::default(),
            pre_fx_buffer: AudioBuffer::default(),
            fx_running: true,
            sample_rate: 44100.0,
            fx_trees: vec![FxTreeSlot::new(
                Uuid::nil(),
                PathPoint::PrePan,
                PathPoint::PrePan,
                1.0,
            )],
            divert_scratch: AudioBuffer::default(),
            sidechain_buffer: AudioBuffer::default(),
            sidechain_sources: Vec::new(),
            sidechain_taps: Vec::new(),
            no_midi: EventList::with_capacity(EVENT_CAPACITY),
            fx_transport: PluginTransport::default(),
            automation: Vec::new(),
            automation_lane_views: Vec::new(),
            auto_sends: Vec::new(),
            auto_ccs: Vec::new(),
            last_sent_cc: [-1; 128],
            cc_filter_scratch: EventList::with_capacity(EVENT_CAPACITY),
            cc_captures: Vec::new(),
            live_clock: 0,
            last_applied_gain: None,
            last_pan: None,
            last_width: None,
            perf: Arc::default(),
            measure: false,
            automation_scope: AutomationScope::All,
            solo_cut: false,
            played_by_hand: false,
        }
    }

    /// What stands in the callback for this track while it is rendered ahead: its ids, routing,
    /// sends and mixer lanes, sharing its parameters and figures, with no clips and no FX -- the
    /// pull brings what its chain rendered. Allocates: message thread.
    pub(crate) fn shell(&self, sample_rate: f64, max_block: usize) -> Track {
        let mut s = Track::new(self.id, self.name.clone());
        s.box_id = self.box_id;
        s.parent_box_id = self.parent_box_id;
        s.folder = self.folder;
        s.master = self.master;
        s.vca = self.vca;
        s.num_channels = self.num_channels;
        s.midi_source_name = self.midi_source_name.clone();
        s.midi_output_name = self.midi_output_name.clone();
        s.sends = self.sends.clone();
        s.hw_sends = self.hw_sends.clone();
        s.vca_masters = self.vca_masters.clone();
        s.params = Arc::clone(&self.params);
        s.perf = Arc::clone(&self.perf);
        s.fx_trees.clear();
        s.automation_scope = AutomationScope::Mixer;
        s.set_automation(self.automation.clone());
        s.prepare(sample_rate, max_block);
        s
    }

    /// The fader's ramps from where `from` left them, so a track handed between the callback and
    /// the render-ahead side does not step.
    pub(crate) fn take_fader_state(&mut self, from: &Track) {
        self.last_applied_gain = from.last_applied_gain;
        self.last_pan = from.last_pan;
        self.last_width = from.last_width;
    }

    pub fn id(&self) -> i32 {
        self.id
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn set_name(&mut self, n: impl Into<String>) {
        self.name = n.into();
    }
    pub fn box_id(&self) -> Uuid {
        self.box_id
    }
    pub fn set_box_id(&mut self, b: Uuid) {
        self.box_id = b;
    }
    pub fn parent_box_id(&self) -> Uuid {
        self.parent_box_id
    }
    pub fn set_parent_box_id(&mut self, p: Uuid) {
        self.parent_box_id = p;
    }
    pub fn is_folder(&self) -> bool {
        self.folder
    }
    pub fn set_folder(&mut self, f: bool) {
        self.folder = f;
    }
    pub fn is_master(&self) -> bool {
        self.master
    }
    pub fn set_master(&mut self, m: bool) {
        self.master = m;
    }
    pub fn is_vca(&self) -> bool {
        self.vca
    }
    pub fn set_vca(&mut self, v: bool) {
        self.vca = v;
    }
    /// What the track may do, from what it is.
    pub fn caps(&self) -> TrackCaps {
        TrackCaps::new(self.master, self.vca)
    }

    /// The live parameters, shared with the message thread.
    pub fn params(&self) -> &Arc<TrackParams> {
        &self.params
    }

    /// The VCA masters controlling this track, by box id. A stale id is kept and skipped, so undoing
    /// a VCA's deletion brings the membership back.
    pub fn set_vca_masters(&mut self, m: Vec<Uuid>) {
        self.vca_masters = m;
    }
    pub fn vca_masters(&self) -> &[Uuid] {
        &self.vca_masters
    }

    /// How many channels the track carries; `prepare` follows a change.
    pub fn set_num_channels(&mut self, n: i32) {
        self.num_channels = n.clamp(MIN_TRACK_CHANNELS, MAX_TRACK_CHANNELS);
    }
    pub fn num_channels(&self) -> i32 {
        self.num_channels
    }

    pub fn set_sends(&mut self, s: Vec<Send>) {
        self.sends = s;
    }
    pub fn sends(&self) -> &[Send] {
        &self.sends
    }
    /// A send's gain during a drag; the commit goes to the graph on mouse-up.
    pub fn set_send_gain_live(&mut self, index: usize, linear: f32) {
        if let Some(s) = self.sends.get_mut(index) {
            s.gain = linear;
        }
    }
    pub fn set_send_pan_live(&mut self, index: usize, pan: f32) {
        if let Some(s) = self.sends.get_mut(index) {
            s.pan = pan.clamp(-1.0, 1.0);
        }
    }
    pub fn set_hw_sends(&mut self, s: Vec<HwSend>) {
        self.hw_sends = s;
    }
    pub fn hw_sends(&self) -> &[HwSend] {
        &self.hw_sends
    }
    pub fn set_hw_send_gain_live(&mut self, index: usize, linear: f32) {
        if let Some(s) = self.hw_sends.get_mut(index) {
            s.gain = linear;
        }
    }
    pub fn set_hw_send_pan_live(&mut self, index: usize, pan: f32) {
        if let Some(s) = self.hw_sends.get_mut(index) {
            s.pan = pan.clamp(-1.0, 1.0);
        }
    }

    pub fn colour(&self) -> u32 {
        self.colour
    }
    pub fn set_colour(&mut self, argb: u32) {
        self.colour = argb;
    }
    pub fn is_hidden_in(&self, v: View) -> bool {
        match v {
            View::Mixer => self.hidden_in_mixer,
            View::Arrangement => self.hidden_in_arrangement,
        }
    }
    pub fn set_hidden_in(&mut self, v: View, h: bool) {
        match v {
            View::Mixer => self.hidden_in_mixer = h,
            View::Arrangement => self.hidden_in_arrangement = h,
        }
    }
    /// 0 is the skin's default.
    pub fn mixer_width(&self) -> i32 {
        self.mixer_width
    }
    pub fn set_mixer_width(&mut self, px: i32) {
        self.mixer_width = px;
    }
    pub fn height(&self) -> i32 {
        self.height_px
    }
    pub fn set_height(&mut self, px: i32) {
        self.height_px = px;
    }
    /// 0 expanded, 1 small children, 2 collapsed.
    pub fn collapse_state(&self) -> i32 {
        self.collapse_state
    }
    pub fn set_collapse_state(&mut self, s: i32) {
        self.collapse_state = s;
    }

    pub fn set_input_bus_name(&mut self, n: impl Into<String>) {
        self.input_bus_name = n.into();
    }
    pub fn input_bus_name(&self) -> &str {
        &self.input_bus_name
    }
    /// The MIDI source by name; the engine resolves it into the params' index. Empty is any.
    pub fn set_midi_source_name(&mut self, n: impl Into<String>) {
        self.midi_source_name = n.into();
    }
    pub fn midi_source_name(&self) -> &str {
        &self.midi_source_name
    }
    /// Where the track's MIDI leaves, by name; empty is no output.
    pub fn set_midi_output_name(&mut self, n: impl Into<String>) {
        self.midi_output_name = n.into();
    }
    pub fn midi_output_name(&self) -> &str {
        &self.midi_output_name
    }

    /// Whether this track hears MIDI source `source` now: routed to it, and armed or monitoring.
    pub fn wants_midi_from(&self, source: i32) -> bool {
        let p = &self.params;
        self.caps().allows_monitoring()
            && (p.is_armed() || p.is_monitoring())
            && self.listens_to_midi_from(source)
    }
    /// Whether the routing includes `source`, arm and monitoring aside (a knob writing a lane).
    pub fn listens_to_midi_from(&self, source: i32) -> bool {
        if !self.caps().allows_monitoring() {
            return false;
        }
        let want = self.params.midi_source_index();
        want == ANY_MIDI_SOURCE || want == source
    }

    pub fn add_clip(&mut self, clip: AudioClip) {
        self.clips.push(clip);
    }
    pub fn clips(&self) -> &[AudioClip] {
        &self.clips
    }
    pub fn clips_mut(&mut self) -> &mut Vec<AudioClip> {
        &mut self.clips
    }
    pub fn num_clips(&self) -> usize {
        self.clips.len()
    }
    pub fn add_comp_group(&mut self, g: CompGroup) {
        self.comp_groups.push(g);
    }
    pub fn clear_comp_groups(&mut self) {
        self.comp_groups.clear();
    }
    pub fn take_all_comp_groups(&mut self) -> Vec<CompGroup> {
        std::mem::take(&mut self.comp_groups)
    }
    pub fn comp_groups(&self) -> &[CompGroup] {
        &self.comp_groups
    }
    pub fn comp_groups_mut(&mut self) -> &mut [CompGroup] {
        &mut self.comp_groups
    }

    /// The freeze capture, which replaces the clips and the chain while enabled; it begins at the
    /// track's first sound, `start_sample`.
    pub fn set_frozen_audio(&mut self, audio: Option<AudioSourcePtr>, start_sample: SampleCount) {
        self.frozen_audio = audio;
        self.params
            .frozen_start
            .store(start_sample.max(0), std::sync::atomic::Ordering::Relaxed);
    }
    pub fn frozen_audio(&self) -> Option<&AudioSourcePtr> {
        self.frozen_audio.as_ref()
    }
    pub fn is_frozen(&self) -> bool {
        self.params.is_frozen_enabled() && self.frozen_audio.is_some()
    }
    pub fn frozen_length(&self) -> SampleCount {
        self.frozen_audio
            .as_ref()
            .map_or(0, |a| a.len() as SampleCount)
    }
    pub fn frozen_end(&self) -> SampleCount {
        self.params.frozen_start() + self.frozen_length()
    }

    /// The musical position handed to every plugin on the track this block.
    pub fn set_fx_transport(&mut self, t: PluginTransport) {
        self.fx_transport = t;
    }

    /// The pre-FX snapshot a pre-FX send taps.
    pub fn pre_fx_buffer(&self) -> &AudioBuffer {
        &self.pre_fx_buffer
    }

    /// Its task's figures for the performance panel.
    pub fn perf(&self) -> &Arc<crate::perf::TrackPerf> {
        &self.perf
    }
}

impl VcaNode for Track {
    fn is_vca(&self) -> bool {
        self.vca
    }
    fn vca_masters(&self) -> &[Uuid] {
        &self.vca_masters
    }
    fn effective_gain(&self) -> f32 {
        self.params.effective_gain()
    }
    fn is_muted(&self) -> bool {
        self.params.is_muted()
    }
    fn is_soloed(&self) -> bool {
        self.params.is_soloed()
    }
}
