//! The audio-thread half of `Track` (`Track::prepare`, `processPreFader`, `renderFrozen`,
//! `applyFader`, `applyWidthAndPan`, `applyGainStage`): the clips and comps (or the freeze) into
//! the track's buffer, then width, pan, the gain stage and the meters. Nothing here allocates; every
//! buffer is sized in `prepare`.
//!
//! The FX banks run at the three path points (track_fx.rs).

use std::sync::atomic::Ordering;

use crate::audio_clip::AudioClip;
use crate::buffer::AudioBuffer;
use crate::pan_law::{PanGain, PanLaw, pan_gains};
use crate::track::{PathPoint, Track};
use crate::types::SampleCount;
use zonus_plugin_api::EventList;

impl Track {
    /// Size every buffer the render needs. Message thread, after the width or block size changes.
    pub fn prepare(&mut self, sample_rate: f64, max_block: usize) {
        let n = max_block.max(1);
        let ch = self.num_channels() as usize;
        self.prepared_block = n;
        self.sample_rate = if sample_rate > 0.0 {
            sample_rate
        } else {
            48000.0
        };
        // As wide as the track, with a stereo feed per sidechain input.
        for t in &mut self.fx_trees {
            t.graph.prepare(self.sample_rate, n, ch, 2);
            t.out.set_size(ch, n);
        }
        self.divert_scratch.set_size(ch, n);
        self.comp_scratch.set_size(ch, n); // the comp results' edge fades
        self.pre_fx_buffer.set_size(ch, n); // the pre-FX send tap
        // The feeds already wired stay: a build wires them before the tracks reach the engine, which
        // prepares them once more (`Stage::new`), and laying the slots out again would wipe every
        // source. Only a different number of slots (devices added or removed) lays them out anew.
        // The per-tree `sc_base` / `sc_count` are not recomputed on the fast path: they depend only on
        // the devices in the trees, and an equal total with other devices is laid out by whoever
        // changed the devices (`add_effect`, `remove_effect`, `add_fx_tree`, the build), all of which
        // call `refresh_sidechain_slots` themselves.
        let slots: usize = self
            .fx_trees
            .iter()
            .map(|t| t.graph.num_sidechain_slots())
            .sum();
        if slots == self.sidechain_sources.len() {
            self.sidechain_buffer.set_size(slots * 2, n);
        } else {
            self.refresh_sidechain_slots();
        }
        self.refresh_fx_tree_alignment(); // the block size changed: the rings are resized
    }

    /// Forget what the DSP was holding (a locate, a stop), the FX trees' tails included.
    pub fn reset_dsp(&mut self) {
        for t in &mut self.fx_trees {
            t.graph.reset();
            t.out.clear();
            t.align_buffer.clear();
            t.align_write = 0;
        }
        self.divert_scratch.clear();
        self.comp_scratch.clear();
        self.pre_fx_buffer.clear();
        self.sidechain_buffer.clear();
    }

    /// Whether a solo cuts the track's output this block. `active`: no solo silences it. `fed`:
    /// another track sounds into it (a folder, a send's target), so what it passes on may be the
    /// soloed track's. `by_hand`: a note reaches it live or is auditioned; it stays heard from then
    /// on, so the note's release and its tail ring out.
    pub(crate) fn resolve_solo_cut(&mut self, active: bool, fed: bool, by_hand: bool) {
        self.played_by_hand = !active && (self.played_by_hand || by_hand);
        self.solo_cut = !active && !fed && !self.played_by_hand;
    }

    /// Silence for a track a solo cuts, once its chain has run: its devices keep their time, and
    /// nothing they still hold is heard here or through a tap before the fader.
    pub(crate) fn apply_solo_cut(&mut self, buffer: &mut AudioBuffer, n: usize) {
        if self.solo_cut {
            buffer.clear_range(0, n);
            self.pre_fx_buffer.clear_range(0, n);
        }
    }

    /// The whole channel path at the default pan law.
    pub fn process(
        &mut self,
        buffer: &mut AudioBuffer,
        n: usize,
        midi: &mut EventList,
        timeline_start: SampleCount,
        playing: bool,
    ) {
        self.process_pre_fader(buffer, n, midi, timeline_start, playing, true);
        self.apply_fader(buffer, n, PanLaw::Balance0dB);
    }

    /// Clips and comps (or the freeze, which replaces the clips AND the chain) into `buffer`, then
    /// the pre-FX snapshot, then the bank at pre-pan. `run_fx` is what stop means when the user
    /// asked for silence rather than a decay; it is not `playing`, because the master is processed
    /// with `playing` false every block and its chain must still run.
    pub fn process_pre_fader(
        &mut self,
        buffer: &mut AudioBuffer,
        n: usize,
        midi: &mut EventList,
        timeline_start: SampleCount,
        playing: bool,
        run_fx: bool,
    ) {
        self.fx_running = run_fx;
        let frozen = self.frozen_audio.is_some() && self.params.is_frozen_enabled();
        if frozen {
            if playing {
                self.render_frozen(buffer, n, timeline_start);
            }
        } else if playing {
            for c in &mut self.clips {
                c.render_into(buffer, timeline_start, n);
            }
            for cg in &mut self.comp_groups {
                cg.render_into(buffer, timeline_start, n, Some(&mut self.comp_scratch));
            }
        }

        // A pre-FX send off a frozen track taps the frozen signal: the chain is baked into it.
        if self.pre_fx_buffer.num_samples() >= n {
            let chans = self.pre_fx_buffer.num_channels().min(buffer.num_channels());
            for ch in 0..chans {
                self.pre_fx_buffer.channel_mut(ch)[..n].copy_from_slice(&buffer.channel(ch)[..n]);
            }
        }
        // The freeze already contains the chain.
        if !frozen && run_fx {
            self.render_fx_bank(buffer, n, midi, PathPoint::PrePan);
        }
    }

    /// Add (not copy) the capture: it begins at the track's first sound, and reaches the channels a
    /// file of its width reaches. Read sample by sample like a clip's media, so a streamed capture
    /// plays from its read-ahead windows; nothing here allocates or waits.
    fn render_frozen(&mut self, buffer: &mut AudioBuffer, n: usize, timeline_start: SampleCount) {
        let Some(source) = self.frozen_audio.as_ref() else {
            return;
        };
        let len = source.len() as SampleCount;
        let start = timeline_start - self.params.frozen_start.load(Ordering::Relaxed);
        if start >= len || start + n as SampleCount <= 0 {
            return;
        }
        let offset = (-start).max(0) as usize;
        let from = start.max(0);
        let count = ((n - offset) as SampleCount).min(len - from);
        if count <= 0 {
            return;
        }
        let chans = source.channels().max(1);
        let reach = AudioClip::destination_reach(chans as i32, buffer.num_channels() as i32);
        for ch in 0..reach.max(0) as usize {
            let src = ch.min(chans - 1);
            let out = &mut buffer.channel_mut(ch)[offset..offset + count as usize];
            for (i, o) in out.iter_mut().enumerate() {
                *o += source.sample(src, from + i as SampleCount);
            }
        }
    }

    /// After the inserts: the pre-fader meter, width and pan, the gain stage, the output meter
    /// (last, so a tree returning post-fader is counted once the FX banks exist).
    pub fn apply_fader(&mut self, buffer: &mut AudioBuffer, n: usize, law: PanLaw) {
        self.params.pre_meter.measure(buffer.channels(), n);
        // The trees anchored below pre-pan see no note data: the clips are behind them.
        let mut no_midi = std::mem::replace(&mut self.no_midi, EventList::with_capacity(0));
        self.apply_width_and_pan(buffer, n, law);
        if self.fx_running {
            no_midi.clear();
            self.render_fx_bank(buffer, n, &mut no_midi, PathPoint::PostPan);
        }
        self.apply_gain_stage(buffer, n);
        if self.fx_running {
            no_midi.clear();
            self.render_fx_bank(buffer, n, &mut no_midi, PathPoint::PostFader);
        }
        self.no_midi = no_midi;
        self.apply_solo_cut(buffer, n); // the trees below pre-pan hold tails of their own
        self.params.meter.measure(buffer.channels(), n);
    }

    /// M/S width, then pan, each ramped across the block from where the last block left it (or from
    /// the envelope's start), so neither a hand nor an envelope steps. Pan ramps the GAINS between
    /// two law-correct ends rather than the position.
    pub fn apply_width_and_pan(&mut self, buffer: &mut AudioBuffer, n: usize, law: PanLaw) {
        let p = &self.params;
        let w_target = if p.auto_width.is_active() {
            p.auto_width.end_value()
        } else {
            p.width()
        };
        let w0 = if p.auto_width.is_active() {
            p.auto_width.start_value()
        } else {
            self.last_width.unwrap_or(w_target)
        };
        self.last_width = Some(w_target);

        if buffer.num_channels() > 1
            && ((w0 - 1.0).abs() > 1.0e-6 || (w_target - 1.0).abs() > 1.0e-6)
        {
            let dw = if n > 1 {
                (w_target - w0) / (n - 1) as f32
            } else {
                0.0
            };
            let mut w = w0;
            for i in 0..n {
                let (l, r) = (buffer.sample(0, i), buffer.sample(1, i));
                let mid = 0.5 * (l + r);
                let side = 0.5 * (l - r) * w;
                buffer.set_sample(0, i, mid + side);
                buffer.set_sample(1, i, mid - side);
                w += dw;
            }
        }

        let end = pan_gains(
            if p.auto_pan.is_active() {
                p.auto_pan.end_value()
            } else {
                p.pan()
            },
            law,
        );
        let start = if p.auto_pan.is_active() {
            pan_gains(p.auto_pan.start_value(), law)
        } else {
            self.last_pan.map_or(end, |(l, r)| PanGain { l, r })
        };
        self.last_pan = Some((end.l, end.r));
        buffer.scale_ramped(0, 0, n, start.l, end.l);
        if buffer.num_channels() > 1 {
            buffer.scale_ramped(1, 0, n, start.r, end.r);
        }
    }

    /// Mute, polarity, the fader and the VCA multiplier, ramped across the block.
    ///
    /// SOLO OUTRANKS THE TRACK'S OWN MUTE (REAPER's rule): a muted track that is soloed plays. Only
    /// its own solo and its own mute: an inherited solo does not unmute it, and a VCA master's mute
    /// or a mute envelope still silences it. The VCA multiply sits here, so everything tapped before
    /// (pre-FX and pre-fader sends, sidechains, the freeze capture) is untouched by it.
    pub fn apply_gain_stage(&mut self, buffer: &mut AudioBuffer, n: usize) {
        let p = &self.params;
        if (p.is_muted() && !p.is_soloed()) || p.is_vca_muted() {
            buffer.clear_range(0, n);
            self.last_applied_gain = Some(0.0); // un-muting ramps up from silence
            return;
        }
        let sign = if p.is_phase_invert() { -1.0f32 } else { 1.0 };
        let vca = p.vca_gain();
        let (mute_a, mute_b) = if p.auto_mute.is_active() {
            (p.auto_mute.start_value(), p.auto_mute.end_value())
        } else {
            (1.0, 1.0)
        };
        let target = if p.auto_gain.is_active() {
            p.auto_gain.end_value()
        } else {
            p.gain()
        } * vca
            * mute_b;
        // An envelope knows where it was at the block's first sample; a hand move does not, so it
        // ramps from what the last block left.
        let from = if p.auto_gain.is_active() {
            p.auto_gain.start_value() * vca * mute_a
        } else {
            self.last_applied_gain.unwrap_or(target)
        };
        buffer.scale_all_ramped(0, n, sign * from, sign * target);
        self.last_applied_gain = Some(target);
    }
}
