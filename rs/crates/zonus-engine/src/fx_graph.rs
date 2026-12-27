//! A track's insert section (the C++ `engine/FxGraph`): a recursive tree of serial and parallel
//! containers over a flat list of devices.
//!
//! A SERIAL container chains its children; a PARALLEL one splits its input to every child and sums
//! their outputs. Leaves name a device by its flat index, the stable id the rest of the app uses.
//! The tree surgery is the model's (`zonus_model::fx_tree`); this holds the devices, their per-block
//! flags and the compiled schedule (`fx_plan.rs`), and runs it (`fx_process.rs`).
//!
//! **The render side only.** A device arrives as the audio-thread half of a plugin
//! (`PluginProcessor`) with the facts the schedule needs (`FxDeviceInfo`); the main-thread half
//! (`PluginInstance`) stays with whoever activated it, as `zonus-plugin-api` requires.
//!
//! The rules of the graph: inputs that meet are
//! summed, a node with no input hears silence, a bypassed node passes its input (MIDI included), and
//! every input arriving earlier than the latest at a node is delayed to match it, so parallel
//! branches line up (latency compensation).

use zonus_box::Uuid;
use zonus_model::fx_tree::{self, Node};
use zonus_model::project::fitting_buses;
use zonus_plugin_api::{
    AudioPortLayout, Event, EventKind, EventList, NotePorts, ParamId, PluginInstance,
    PluginProcessor,
};

use crate::buffer::AudioBuffer;
use crate::fx_plan::Plan;
use crate::types::ALL_CHANNELS;

/// Events a device can be handed in one block.
pub const EVENT_CAPACITY: usize = 2048;

/// What the schedule needs to know of a device, read off its instance on the main thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FxDeviceInfo {
    pub name: String,
    pub ports: AudioPortLayout,
    pub note_ports: NotePorts,
    /// Samples of delay it introduces.
    pub latency: u32,
    /// A stand-in for a device this machine cannot make: kept in the layout, pruned from what is
    /// heard (missing-devices-design §3).
    pub missing: bool,
}

impl FxDeviceInfo {
    pub fn of(instance: &dyn PluginInstance) -> Self {
        Self {
            name: instance.descriptor().name.clone(),
            ports: instance.audio_ports(),
            note_ports: instance.note_ports(),
            latency: instance.latency_frames(),
            missing: false,
        }
    }

    pub fn accepts_midi(&self) -> bool {
        self.note_ports.inputs > 0
    }
    pub fn produces_midi(&self) -> bool {
        self.note_ports.outputs > 0
    }
    /// How many sidechain inputs it declares (one per band for a dynamic EQ).
    pub fn sidechain_inputs(&self) -> usize {
        self.ports.inputs.iter().filter(|p| p.sidechain).count()
    }
}

/// A device ready to run: its processor, activated for this graph's rate and block, and its facts.
pub struct FxDevice {
    pub processor: Box<dyn PluginProcessor>,
    pub info: FxDeviceInfo,
}

pub(crate) struct Slot {
    pub(crate) processor: Box<dyn PluginProcessor>,
    pub(crate) info: FxDeviceInfo,
    pub(crate) box_id: Uuid,
    pub(crate) bypassed: bool,
    pub(crate) muted: bool,
    pub(crate) soloed: bool,
    pub(crate) mix: f32,
    /// The mix a control is dragging (NaN for none): read instead of `mix` until the next build,
    /// as a send's live gain is.
    pub(crate) mix_live: std::sync::Arc<crate::atomic::AtomicF32>,
    pub(crate) dry_muted: bool,
    pub(crate) channel_offset: i32,
    pub(crate) channel_count: i32,
    pub(crate) all_outputs: bool,
    /// The first feed slot it reads, or -1.
    pub(crate) sc_slot: i32,
    // Render state, sized in `prepare`.
    pub(crate) input: AudioBuffer,
    pub(crate) output: AudioBuffer,
    pub(crate) sidechain: AudioBuffer,
    pub(crate) events_in: EventList,
    pub(crate) events_out: EventList,
    /// Parameter changes queued for the next block.
    pub(crate) pending: EventList,
    /// `pending` holds values a rebuild took from the box: they reach the device even while it is
    /// bypassed. Automation, queued every block, does not set it.
    pub(crate) pending_from_box: bool,
    /// Its `process` calls' figures for the performance panel; kept with the slot across rebuilds.
    pub(crate) perf: std::sync::Arc<crate::perf::DevicePerf>,
    pub(crate) steady_time: u64,
}

pub struct FxGraph {
    pub(crate) slots: Vec<Slot>,
    pub(crate) root: Node,
    /// The whole chain bypassed: read as each block starts, never wired (`process`).
    pub(crate) chain_bypassed: bool,
    /// Whether the last block was bypassed: a block that changes it crossfades.
    pub(crate) was_bypassed: bool,
    /// The input delayed by the chain's latency, what a bypass plays so the track keeps its
    /// timing; run every block, so it is warm when a bypass begins. Made with the plan.
    pub(crate) dry: crate::fx_plan::Conn,
    pub(crate) dry_out: AudioBuffer,
    pub(crate) sample_rate: f64,
    pub(crate) max_block: usize,
    pub(crate) channels: usize,
    pub(crate) channels_per_sidechain: usize,
    pub(crate) sidechain_slots: usize,
    pub(crate) plan: Plan,
    /// The chain's input, snapshotted at the start of a block.
    pub(crate) chain_in: AudioBuffer,
    /// Whether this block times each device's `process` (the performance panel is open).
    pub(crate) measure: bool,
    /// The plan's steps as a dag (a step after the steps it reads), and whether it has parallel
    /// branches for the block's other threads to help with (P-2).
    pub(crate) dag: crate::dag::Dag,
    pub(crate) branches: bool,
}

impl Default for FxGraph {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            root: Node::default(),
            chain_bypassed: false,
            was_bypassed: false,
            dry: crate::fx_plan::Conn::new(crate::fx_plan::Src::Input, 0, 0),
            dry_out: AudioBuffer::default(),
            sample_rate: 0.0,
            max_block: 0,
            channels: 2,
            channels_per_sidechain: 2,
            sidechain_slots: 0,
            plan: Plan::default(),
            chain_in: AudioBuffer::default(),
            measure: false,
            dag: crate::dag::Dag::default(),
            branches: false,
        }
    }
}

impl FxGraph {
    pub fn new() -> Self {
        Self::default()
    }

    /// Size everything for `channels` track channels plus `channels_per_sidechain` per feed, and
    /// compile the schedule. The processors were activated for the rate and block by their owner.
    pub fn prepare(
        &mut self,
        sample_rate: f64,
        max_block: usize,
        channels: usize,
        channels_per_sidechain: usize,
    ) {
        self.sample_rate = sample_rate;
        self.max_block = max_block.max(1);
        self.channels = channels.max(1);
        self.channels_per_sidechain = channels_per_sidechain.max(1);
        self.chain_in.set_size(self.channels, self.max_block);
        self.dry_out.set_size(self.channels, self.max_block);
        for i in 0..self.slots.len() {
            self.size_slot(i);
        }
        self.rewire();
    }

    pub fn is_prepared(&self) -> bool {
        self.sample_rate > 0.0
    }

    fn size_slot(&mut self, i: usize) {
        let (ch, n, per) = (self.channels, self.max_block, self.channels_per_sidechain);
        let s = &mut self.slots[i];
        s.input.set_size(ch, n);
        s.output.set_size(ch, n);
        s.sidechain.set_size(s.info.sidechain_inputs() * per, n);
    }

    /// Every device back to silence, delay lines included.
    pub fn reset(&mut self) {
        for s in &mut self.slots {
            s.processor.reset();
            s.input.clear();
            s.output.clear();
            s.sidechain.clear();
        }
        self.plan.clear_delays();
        self.dry
            .lines
            .iter_mut()
            .for_each(crate::fx_plan::DelayLine::clear);
    }

    /// Append a device as a new serial slot at the top level; `box_id` ties it to its Device box.
    pub fn add_effect(&mut self, device: FxDevice, box_id: Uuid) {
        self.slots.push(Slot {
            processor: device.processor,
            info: device.info,
            box_id,
            bypassed: false,
            muted: false,
            soloed: false,
            mix: 1.0,
            mix_live: std::sync::Arc::new(crate::atomic::AtomicF32::new(f32::NAN)),
            perf: std::sync::Arc::default(),
            dry_muted: false,
            channel_offset: 0,
            channel_count: 0,
            all_outputs: false,
            sc_slot: -1,
            input: AudioBuffer::default(),
            output: AudioBuffer::default(),
            sidechain: AudioBuffer::default(),
            events_in: EventList::with_capacity(EVENT_CAPACITY),
            events_out: EventList::with_capacity(EVENT_CAPACITY),
            pending: EventList::with_capacity(EVENT_CAPACITY),
            pending_from_box: false,
            steady_time: 0,
        });
        let i = self.slots.len() - 1;
        fx_tree::append_device(&mut self.root, i as i32);
        if self.is_prepared() {
            self.size_slot(i);
        }
        self.rewire();
    }

    /// Remove device `index`, handing its processor back for its owner to deactivate.
    pub fn remove_effect(&mut self, index: usize) -> Option<Box<dyn PluginProcessor>> {
        if index >= self.slots.len() {
            return None;
        }
        fx_tree::detach_device(&mut self.root, index as i32);
        let slot = self.slots.remove(index);
        fx_tree::reindex_after_removal(&mut self.root, index as i32);
        fx_tree::normalize(&mut self.root, true);
        self.rewire();
        Some(slot.processor)
    }

    /// Swap in a processor re-activated for the device at `index` (a new rate or block size, a
    /// restart the plugin asked for), returning the old one for deactivation.
    pub fn replace_processor(
        &mut self,
        index: usize,
        device: FxDevice,
    ) -> Option<Box<dyn PluginProcessor>> {
        let slot = self.slots.get_mut(index)?;
        let old = std::mem::replace(&mut slot.processor, device.processor);
        slot.info = device.info;
        if self.is_prepared() {
            self.size_slot(index);
        }
        self.rewire();
        Some(old)
    }

    pub fn num_effects(&self) -> usize {
        self.slots.len()
    }
    pub fn device_info(&self, index: usize) -> Option<&FxDeviceInfo> {
        self.slots.get(index).map(|s| &s.info)
    }
    /// Does anything in the chain listen to MIDI?
    pub fn any_effect_accepts_midi(&self) -> bool {
        self.slots.iter().any(|s| s.info.accepts_midi())
    }
    /// The Device box of each device, in flat-index order.
    pub fn device_box_ids(&self) -> Vec<Uuid> {
        self.slots.iter().map(|s| s.box_id).collect()
    }
    pub fn index_for_box_id(&self, id: Uuid) -> i32 {
        if id.is_nil() {
            return -1;
        }
        self.slots
            .iter()
            .position(|s| s.box_id == id)
            .map_or(-1, |i| i as i32)
    }

    /// Queue a parameter change for device `index`'s next block.
    pub fn queue_param(&mut self, index: usize, id: ParamId, value: f64) -> bool {
        self.slots.get_mut(index).is_some_and(|s| {
            s.pending.push(Event {
                time: 0,
                kind: EventKind::ParamValue { id, value },
            })
        })
    }

    /// As `queue_param`, for a value read off the device's box: a bypassed device takes it too.
    pub(crate) fn queue_box_param(&mut self, index: usize, id: ParamId, value: f64) {
        if self.queue_param(index, id, value) {
            self.slots[index].pending_from_box = true;
        }
    }

    pub fn layout(&self) -> &Node {
        &self.root
    }
    /// Replace the layout (load), completed as the model completes it.
    pub fn set_layout(&mut self, tree: &Node) {
        self.root = tree.clone();
        fx_tree::complete(&mut self.root, self.slots.len() as i32);
        self.rewire();
    }

    fn valid_move(&self, moved: i32, anchor: i32) -> bool {
        let n = self.slots.len() as i32;
        moved != anchor && (0..n).contains(&moved) && (0..n).contains(&anchor)
    }
    pub fn move_serial_after(&mut self, moved: i32, anchor: i32) {
        if self.valid_move(moved, anchor) {
            fx_tree::move_serial_after(&mut self.root, moved, anchor);
            self.rewire();
        }
    }
    pub fn move_parallel(&mut self, moved: i32, anchor: i32) {
        if self.valid_move(moved, anchor) {
            fx_tree::move_parallel(&mut self.root, moved, anchor);
            self.rewire();
        }
    }
    pub fn move_stage_before(&mut self, moved: i32, anchor: i32) {
        if self.valid_move(moved, anchor) {
            fx_tree::move_stage_before(&mut self.root, moved, anchor);
            self.rewire();
        }
    }
    pub fn move_stage_after(&mut self, moved: i32, anchor: i32) {
        if self.valid_move(moved, anchor) {
            fx_tree::move_stage_after(&mut self.root, moved, anchor);
            self.rewire();
        }
    }
    pub fn place_at_branch_end(&mut self, moved: i32, anchor: i32) {
        if self.valid_move(moved, anchor) {
            fx_tree::place_at_branch_end(&mut self.root, moved, anchor);
            self.rewire();
        }
    }

    /// The whole insert section bypassed: the input passes, delayed by the chain's latency, and no
    /// device runs. Heard from the next block, which crossfades; nothing is rewired, so the audio
    /// thread may set it (the track does each block, from its parameters).
    pub fn set_chain_bypassed(&mut self, b: bool) {
        self.chain_bypassed = b;
    }
    pub fn is_chain_bypassed(&self) -> bool {
        self.chain_bypassed
    }

    /// Bypass passes the input; it keeps the device in the schedule, latency included.
    pub fn set_bypassed(&mut self, index: usize, b: bool) {
        if let Some(s) = self.slots.get_mut(index) {
            s.bypassed = b;
        }
    }
    pub fn is_bypassed(&self, index: usize) -> bool {
        self.slots.get(index).is_some_and(|s| s.bypassed)
    }
    /// A muted device outputs nothing: silence downstream, or nothing added to a parallel sum.
    pub fn set_muted(&mut self, index: usize, m: bool) {
        if let Some(s) = self.slots.get_mut(index) {
            s.muted = m;
            self.rewire();
        }
    }
    pub fn is_muted(&self, index: usize) -> bool {
        self.slots.get(index).is_some_and(|s| s.muted)
    }
    /// A soloed device silences the sibling branches of every parallel split above it.
    pub fn set_soloed(&mut self, index: usize, s: bool) {
        if let Some(slot) = self.slots.get_mut(index) {
            slot.soloed = s;
            self.rewire();
        }
    }
    pub fn is_soloed(&self, index: usize) -> bool {
        self.slots.get(index).is_some_and(|s| s.soloed)
    }
    /// Wet/dry: 1 fully processed, 0 the input.
    pub fn set_mix(&mut self, index: usize, wet: f32) {
        if let Some(s) = self.slots.get_mut(index) {
            s.mix = wet.clamp(0.0, 1.0);
        }
    }
    pub fn mix(&self, index: usize) -> f32 {
        self.slots.get(index).map_or(1.0, |s| s.mix)
    }
    /// Mute the dry half of the blend, so `mix` is a plain level for the wet: what stops parallel
    /// branches each carrying their own copy of the dry signal.
    pub fn set_dry_muted(&mut self, index: usize, m: bool) {
        if let Some(s) = self.slots.get_mut(index) {
            s.dry_muted = m;
        }
    }
    pub fn is_dry_muted(&self, index: usize) -> bool {
        self.slots.get(index).is_some_and(|s| s.dry_muted)
    }
    /// The first track channel the device processes on a track wider than it.
    pub fn set_channel_offset(&mut self, index: usize, first: i32) {
        if let Some(s) = self.slots.get_mut(index) {
            s.channel_offset = first.max(0);
        }
    }
    pub fn channel_offset(&self, index: usize) -> i32 {
        self.slots.get(index).map_or(0, |s| s.channel_offset)
    }
    /// 0 for its window of two, `ALL_CHANNELS` for the whole track, or n.
    pub fn set_channel_count(&mut self, index: usize, count: i32) {
        if let Some(s) = self.slots.get_mut(index) {
            s.channel_count = count;
        }
    }
    pub fn channel_count(&self, index: usize) -> i32 {
        self.slots.get(index).map_or(0, |s| s.channel_count)
    }
    /// Write every output port end to end from the window's first channel (a multi-out instrument).
    pub fn set_all_outputs(&mut self, index: usize, on: bool) {
        if let Some(s) = self.slots.get_mut(index) {
            s.all_outputs = on;
        }
    }
    pub fn uses_all_outputs(&self, index: usize) -> bool {
        self.slots.get(index).is_some_and(|s| s.all_outputs)
    }

    /// How many track channels device `index` works on: its window (two, the track if narrower, or
    /// the count it was given, within what its main ports carry), or with all outputs every output
    /// port that fits.
    pub fn device_width(&self, index: usize) -> i32 {
        self.slots
            .get(index)
            .map_or(2, |s| slot_width(s, self.channels as i32))
    }

    /// How many separate sidechain feeds the chain takes.
    pub fn num_sidechain_slots(&self) -> usize {
        self.sidechain_slots
    }
    pub fn channels_per_sidechain(&self) -> usize {
        self.channels_per_sidechain
    }
    /// The first feed slot device `index` reads, or -1; its inputs run consecutively from there.
    pub fn sidechain_slot_for_effect(&self, index: usize) -> i32 {
        self.slots.get(index).map_or(-1, |s| s.sc_slot)
    }
    pub fn num_sidechain_inputs_for_effect(&self, index: usize) -> usize {
        self.slots
            .get(index)
            .map_or(0, |s| s.info.sidechain_inputs())
    }

    /// The delay the chain introduces: the longest path, as the schedule compensates it.
    pub fn latency_samples(&self) -> usize {
        self.plan.latency
    }

    /// Re-lay the sidechain slots and compile the schedule. Allocates: never on the audio thread.
    pub(crate) fn rewire(&mut self) {
        let mut next = 0i32;
        for s in &mut self.slots {
            let k = s.info.sidechain_inputs() as i32;
            s.sc_slot = if k > 0 { next } else { -1 };
            next += k;
        }
        self.sidechain_slots = next as usize;
        self.plan = Plan::compile(self);
        self.dry =
            crate::fx_plan::Conn::new(crate::fx_plan::Src::Input, self.plan.latency, self.channels);
        self.lay_out_steps();
    }
}

/// The main window's width for a slot on a track `track` wide. Runs every block: allocates
/// nothing.
pub(crate) fn slot_width(s: &Slot, track: i32) -> i32 {
    let outs = &s.info.ports.outputs;
    if s.all_outputs && outs.len() > 1 {
        // Every output port that fits, end to end: the rule "Create Tracks for Instrument Outputs"
        // routes by, so the chain writes exactly the channels those tracks hear (C++ `outputBusesOf`
        // in the wrapper's `prepareToPlay`). One port alone is the window below.
        let (buses, width) = fitting_buses(outs.iter().map(|p| p.channels as i32), track)
            .fold((0, 0), |(n, _), (_, first, count)| (n + 1, first + count));
        if buses > 1 && width <= track {
            return width;
        }
    }
    let window = crate::types::device_window_width(track, s.channel_count);
    let main = s
        .info
        .ports
        .outputs
        .iter()
        .find(|p| p.main)
        .or(s.info.ports.outputs.first())
        .map_or(2, |p| p.channels as i32);
    // A device asked for more than its main port carries runs on what it carries; its window of two
    // otherwise (ALL_CHANNELS is a request, not a promise).
    if s.channel_count == ALL_CHANNELS || window > 2 {
        window.min(main.max(1))
    } else {
        window
    }
}

impl FxGraph {
    /// The steps as a dag, after the plan was compiled: each step after the steps whose output or
    /// MIDI it reads. Allocates: message thread.
    fn lay_out_steps(&mut self) {
        let steps = &self.plan.steps;
        let mut step_of = vec![usize::MAX; self.slots.len()];
        for (k, s) in steps.iter().enumerate() {
            step_of[s.slot] = k;
        }
        let step_of = &step_of;
        let edges = || {
            steps.iter().enumerate().flat_map(move |(k, s)| {
                s.sources
                    .iter()
                    .map(|c| c.src)
                    .chain(s.midi)
                    .filter_map(move |src| match src {
                        crate::fx_plan::Src::Slot(j) => Some((step_of[j], k)),
                        crate::fx_plan::Src::Input => None,
                    })
            })
        };
        let n = edges().count();
        let mut dag = crate::dag::Dag::with_capacity(steps.len(), n);
        dag.set_edges(steps.len(), edges);
        self.branches = dag.has_branches();
        self.dag = dag;
    }
}
