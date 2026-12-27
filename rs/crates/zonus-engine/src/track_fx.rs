//! A track's FX trees (the tree half of the C++ `engine::Track`; fx-graph-design § the tap↔return
//! model). Tree 0 is the default insert chain and always exists; every further tree is anchored at
//! a TAP and a RETURN on the channel path (pre-pan, post-pan, post-fader).
//!
//! At each path point the bank there runs: the trees tapping HERE divert the signal (take it off the
//! path), each runs its chain on a copy, and every tree RETURNING here is summed back at its wet
//! level. So a tree returning where it tapped is a plain insert, and one returning further down
//! makes the signal skip the stages between. Trees sharing a tap are held back to the slowest of
//! them, so their sum is a mix and not a comb filter.

use zonus_box::Uuid;
use zonus_plugin_api::{EventList, PluginProcessor};

use crate::buffer::AudioBuffer;
use crate::fx_graph::{FxDevice, FxGraph};
use crate::track::{PathPoint, SendTap, Track};

/// The longest a tree is held back: an unbounded delay is an unbounded allocation, and a chain
/// reporting seconds of latency is a broken plugin rather than a case to serve.
pub const MAX_ALIGN_SAMPLES: usize = 1 << 15;

/// One FX tree on the track.
pub struct FxTreeSlot {
    pub(crate) graph: FxGraph,
    pub(crate) box_id: Uuid,
    pub(crate) tap: PathPoint,
    pub(crate) ret: PathPoint,
    pub(crate) enabled: bool,
    pub(crate) wet: f32,
    /// The return level a control is dragging (NaN for none), until the next build.
    pub(crate) wet_live: std::sync::Arc<crate::atomic::AtomicF32>,
    /// The wet envelope's two ends this block, when one is in force.
    pub(crate) auto_wet: Option<(f32, f32)>,
    /// Its output, alive for the whole block: a tree returning further down leaves it here.
    pub(crate) out: AudioBuffer,
    pub(crate) align_samples: usize,
    pub(crate) align_buffer: AudioBuffer,
    pub(crate) align_write: usize,
    /// Its run of the track's sidechain feed, in slots.
    pub(crate) sc_base: usize,
    pub(crate) sc_count: usize,
}

impl FxTreeSlot {
    pub(crate) fn new(box_id: Uuid, tap: PathPoint, ret: PathPoint, wet: f32) -> Self {
        Self {
            graph: FxGraph::new(),
            box_id,
            tap,
            ret,
            enabled: true,
            wet: wet.clamp(0.0, 1.0),
            wet_live: std::sync::Arc::new(crate::atomic::AtomicF32::new(f32::NAN)),
            auto_wet: None,
            out: AudioBuffer::default(),
            align_samples: 0,
            align_buffer: AudioBuffer::default(),
            align_write: 0,
            sc_base: 0,
            sc_count: 0,
        }
    }
}

impl Track {
    /// A device into the default tree, as a new top-level serial slot.
    pub fn add_effect(&mut self, device: FxDevice, device_box_id: Uuid) {
        self.fx_trees[0].graph.add_effect(device, device_box_id);
        self.refresh_sidechain_slots();
        self.refresh_fx_tree_alignment();
    }

    /// Remove device `index` of the default tree; its processor goes back to its owner.
    pub fn remove_effect(&mut self, index: usize) -> Option<Box<dyn PluginProcessor>> {
        let p = self.fx_trees[0].graph.remove_effect(index);
        self.refresh_sidechain_slots();
        self.refresh_fx_tree_alignment();
        p
    }

    pub fn num_effects(&self) -> usize {
        self.fx_trees[0].graph.num_effects()
    }
    pub fn num_fx_trees(&self) -> usize {
        self.fx_trees.len()
    }
    /// Tree `index`'s graph; tree 0 is the default insert chain.
    pub fn fx_tree_graph(&self, index: usize) -> Option<&FxGraph> {
        self.fx_trees.get(index).map(|t| &t.graph)
    }
    /// Whether the whole chain's last block was bypassed: what the block that switches crossfades
    /// from. Handed between the callback and the render-ahead side with the track, which renders
    /// blocks the callback may drop (`AheadStage::take_back`).
    pub(crate) fn chain_was_bypassed(&self) -> bool {
        self.fx_trees.first().is_some_and(|t| t.graph.was_bypassed)
    }
    pub(crate) fn set_chain_was_bypassed(&mut self, b: bool) {
        if let Some(t) = self.fx_trees.first_mut() {
            t.graph.was_bypassed = b;
        }
    }
    /// Editing a tree's graph directly: call `refresh_sidechain_slots` and
    /// `refresh_fx_tree_alignment` once its devices are in.
    pub fn fx_tree_graph_mut(&mut self, index: usize) -> Option<&mut FxGraph> {
        self.fx_trees.get_mut(index).map(|t| &mut t.graph)
    }

    /// Append a tree; its index, or -1 when its return is above its tap (feedback).
    pub fn add_fx_tree(&mut self, box_id: Uuid, tap: PathPoint, ret: PathPoint, wet: f32) -> i32 {
        if ret < tap {
            return -1;
        }
        let mut slot = FxTreeSlot::new(box_id, tap, ret, wet);
        if self.prepared_block > 0 {
            let ch = self.num_channels() as usize;
            slot.graph
                .prepare(self.sample_rate, self.prepared_block, ch, 2);
            slot.out.set_size(ch, self.prepared_block);
        }
        self.fx_trees.push(slot);
        self.refresh_sidechain_slots();
        (self.fx_trees.len() - 1) as i32
    }

    /// Every tree but the default one goes.
    pub fn clear_extra_fx_trees(&mut self) {
        self.fx_trees.truncate(1);
        self.refresh_sidechain_slots();
    }

    /// Drop one tree; the default tree stays (every tree-unaware accessor points at it).
    pub fn remove_fx_tree(&mut self, index: usize) {
        if index == 0 || index >= self.fx_trees.len() {
            return;
        }
        self.fx_trees.remove(index);
        self.refresh_sidechain_slots();
    }

    pub fn fx_tree_index_for_box_id(&self, id: Uuid) -> i32 {
        if id.is_nil() {
            return -1;
        }
        self.fx_trees
            .iter()
            .position(|t| t.box_id == id)
            .map_or(-1, |i| i as i32)
    }
    pub fn set_fx_tree_box_id(&mut self, index: usize, id: Uuid) {
        if let Some(t) = self.fx_trees.get_mut(index) {
            t.box_id = id;
        }
    }
    pub fn fx_tree_box_id(&self, index: usize) -> Uuid {
        self.fx_trees.get(index).map_or(Uuid::nil(), |t| t.box_id)
    }
    /// Move a tree's anchors; a return above its own tap is refused, as the model refuses it.
    pub fn set_fx_tree_anchors(&mut self, index: usize, tap: PathPoint, ret: PathPoint) {
        if ret < tap {
            return;
        }
        if let Some(t) = self.fx_trees.get_mut(index) {
            (t.tap, t.ret) = (tap, ret);
        }
    }
    pub fn fx_tree_tap(&self, index: usize) -> PathPoint {
        self.fx_trees
            .get(index)
            .map_or(PathPoint::PrePan, |t| t.tap)
    }
    pub fn fx_tree_return(&self, index: usize) -> PathPoint {
        self.fx_trees
            .get(index)
            .map_or(PathPoint::PrePan, |t| t.ret)
    }
    /// The default tree is always on.
    pub fn set_fx_tree_enabled(&mut self, index: usize, on: bool) {
        if index > 0
            && let Some(t) = self.fx_trees.get_mut(index)
        {
            t.enabled = on;
        }
    }
    pub fn is_fx_tree_enabled(&self, index: usize) -> bool {
        self.fx_trees.get(index).is_some_and(|t| t.enabled)
    }
    pub fn set_fx_tree_wet(&mut self, index: usize, wet: f32) {
        if let Some(t) = self.fx_trees.get_mut(index) {
            t.wet = wet.clamp(0.0, 1.0);
        }
    }
    pub fn fx_tree_wet(&self, index: usize) -> f32 {
        self.fx_trees.get(index).map_or(1.0, |t| t.wet)
    }
    /// The wet envelope's ends for this block, or none for the manual level.
    pub fn set_fx_tree_auto_wet(&mut self, index: usize, ends: Option<(f32, f32)>) {
        if let Some(t) = self.fx_trees.get_mut(index) {
            t.auto_wet = ends;
        }
    }

    /// Is there anywhere for MIDI to go: a hardware output, or something in a chain that listens?
    pub fn has_midi_destination(&self) -> bool {
        self.params.midi_output_index() >= 0
            || self
                .fx_trees
                .iter()
                .any(|t| t.graph.any_effect_accepts_midi())
    }

    /// Lay the sidechain feed out again: one feed per sidechain input, the default tree's first,
    /// each further tree's run after the one before. Clears what was wired to the slots; reconcile
    /// wires them back. Allocates.
    pub fn refresh_sidechain_slots(&mut self) {
        let mut slots = 0;
        for t in &mut self.fx_trees {
            t.sc_base = slots;
            t.sc_count = t.graph.num_sidechain_slots();
            slots += t.sc_count;
        }
        self.sidechain_buffer
            .set_size(slots * 2, self.prepared_block.max(1));
        self.sidechain_sources = vec![Uuid::nil(); slots];
        self.sidechain_taps = vec![SendTap::PreFader; slots];
    }

    /// How many sidechain feeds the track's chains take, across every tree.
    pub fn num_sidechain_slots(&self) -> usize {
        self.sidechain_sources.len()
    }

    /// The track-wide feed slot of one device's first sidechain input in any tree, or -1.
    pub fn sidechain_slot_for(&self, tree: usize, effect: usize) -> i32 {
        let Some(t) = self.fx_trees.get(tree) else {
            return -1;
        };
        let local = t.graph.sidechain_slot_for_effect(effect);
        if local >= 0 {
            t.sc_base as i32 + local
        } else {
            -1
        }
    }
    pub fn num_sidechain_inputs_for(&self, tree: usize, effect: usize) -> usize {
        self.fx_trees
            .get(tree)
            .map_or(0, |t| t.graph.num_sidechain_inputs_for_effect(effect))
    }
    /// Which track feeds slot `slot`, and where on it the feed is taken.
    pub fn set_sidechain_source(&mut self, slot: usize, track_box_id: Uuid, tap: SendTap) {
        if slot < self.sidechain_sources.len() {
            self.sidechain_sources[slot] = track_box_id;
            self.sidechain_taps[slot] = tap;
        }
    }
    pub fn sidechain_source(&self, slot: usize) -> Uuid {
        self.sidechain_sources
            .get(slot)
            .copied()
            .unwrap_or(Uuid::nil())
    }
    pub fn sidechain_tap(&self, slot: usize) -> SendTap {
        self.sidechain_taps
            .get(slot)
            .copied()
            .unwrap_or(SendTap::PreFader)
    }
    /// The feed the engine fills each block, slot by slot.
    pub fn sidechain_buffer_mut(&mut self) -> &mut AudioBuffer {
        &mut self.sidechain_buffer
    }

    /// Hold every tree back to the slowest chain sharing its tap. Allocates: after anything that
    /// changes a chain or a tree's anchors.
    pub fn refresh_fx_tree_alignment(&mut self) {
        let mut latency = [0usize; 3];
        for t in self.fx_trees.iter().filter(|t| t.enabled) {
            let tap = t.tap as usize;
            latency[tap] = latency[tap].max(t.graph.latency_samples());
        }
        let (ch, block) = (self.num_channels() as usize, self.prepared_block.max(1));
        for t in &mut self.fx_trees {
            let lag = (latency[t.tap as usize].saturating_sub(t.graph.latency_samples()))
                .min(MAX_ALIGN_SAMPLES);
            t.align_samples = lag;
            let needed = if lag > 0 { lag + block } else { 0 };
            if needed == 0 {
                t.align_buffer = AudioBuffer::default();
                t.align_write = 0;
            } else if t.align_buffer.num_samples() < needed || t.align_buffer.num_channels() != ch {
                t.align_buffer.set_size(ch, needed);
                t.align_write = 0;
            }
        }
    }
    pub fn fx_tree_align_samples(&self, index: usize) -> usize {
        self.fx_trees.get(index).map_or(0, |t| t.align_samples)
    }

    /// The bank at `point`. Audio thread.
    pub(crate) fn render_fx_bank(
        &mut self,
        buffer: &mut AudioBuffer,
        n: usize,
        midi: &mut EventList,
        point: PathPoint,
    ) {
        let chans = buffer
            .num_channels()
            .min(self.divert_scratch.num_channels());
        // The whole chain's bypass is the default tree's, read as the block starts.
        if let Some(t) = self.fx_trees.first_mut() {
            t.graph
                .set_chain_bypassed(self.params.is_fx_chain_bypassed());
        }
        let tapped = self.fx_trees.iter().any(|t| t.enabled && t.tap == point);
        let returned = self.fx_trees.iter().any(|t| t.enabled && t.ret == point);
        if !tapped && !returned {
            return; // nothing anchored here: the path runs on untouched
        }
        // The tap DIVERTS: only where something taps; a point that is purely a return adds.
        if tapped {
            for ch in 0..chans {
                self.divert_scratch.channel_mut(ch)[..n].copy_from_slice(&buffer.channel(ch)[..n]);
            }
            buffer.clear_range(0, n);
        }

        let per = 2;
        for t in self
            .fx_trees
            .iter_mut()
            .filter(|t| t.enabled && t.tap == point)
        {
            for ch in 0..chans.min(t.out.num_channels()) {
                t.out.channel_mut(ch)[..n].copy_from_slice(&self.divert_scratch.channel(ch)[..n]);
            }
            // Its own run of the feed, and none when the layout has moved on since the buffer was laid.
            let (base, count) = (t.sc_base * per, t.sc_count * per);
            let feed = (count > 0
                && base + count <= self.sidechain_buffer.num_channels()
                && self.sidechain_buffer.num_samples() >= n)
                .then_some((&self.sidechain_buffer, base));
            t.graph.measure = self.measure;
            t.graph
                .process(&mut t.out, n, midi, feed, &self.fx_transport);

            // Held back to the slowest chain in the bank: a ring, read before it is overwritten.
            let lag = t.align_samples;
            if lag > 0 && t.align_buffer.num_samples() >= lag + n {
                let ring = t.align_buffer.num_samples();
                let w = t.align_write;
                let r = (w + ring - lag) % ring;
                for ch in 0..chans.min(t.align_buffer.num_channels()) {
                    for i in 0..n {
                        let (wi, ri) = ((w + i) % ring, (r + i) % ring);
                        let delayed = t.align_buffer.sample(ch, ri);
                        t.align_buffer.set_sample(ch, wi, t.out.sample(ch, i));
                        t.out.set_sample(ch, i, delayed);
                    }
                }
                t.align_write = (w + n) % ring;
            }
        }

        // The return: every tree coming back here, wherever it tapped, at its wet level (ramped
        // across the block when an envelope moves it).
        for t in self.fx_trees.iter().filter(|t| t.enabled && t.ret == point) {
            // A control dragging it outranks the envelope: the hand is on it.
            let live = t.wet_live.load();
            let (a, b) = if live.is_nan() {
                t.auto_wet.unwrap_or((t.wet, t.wet))
            } else {
                (live, live)
            };
            for ch in 0..chans.min(t.out.num_channels()) {
                buffer.mix_in_ramped(ch, 0, &t.out.channel(ch)[..n], a, b);
            }
        }
    }
}
