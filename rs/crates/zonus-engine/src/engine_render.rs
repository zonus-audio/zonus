//! One block of the whole project (the C++ `AudioEngine::renderBlock`), the part a live callback
//! and an offline render share. Offline (freeze, bounce) is the SAME render with a tap; what differs
//! is the stages that exist only because somebody is listening (the metronome here; the meters,
//! the de-clicker, the preview, the monitor section and the device routing with the real-time
//! callback), which would be defects in a file.
//!
//! Order, and why: automation is resolved before the VCA pass (a VCA fader may be automated), the
//! VCA pass before anything reads a gain or a solo, and the tracks are rendered children and send
//! sources first (Kahn), so every buffer a track pushes into is still accumulating.

use zonus_box::Uuid;
use zonus_plugin_api::Transport as PluginTransport;

use crate::block_plan::Feed;
use crate::engine::{Engine, RenderSource, RenderTap};
use crate::engine_routing::{add_hw_send, add_to_parent, feed_sidechain, pair_mut};
use crate::track::{SendTap, Track};
use crate::track_task::{BlockCtx, Slots, render_track};
use crate::vca::resolve_vca_contribution;

/// How long before a loop's end its start's streamed windows are asked for: room for the
/// read-ahead thread, which looks every 20 ms at most, and a window's read.
const LOOP_LEAD_SECONDS: f64 = 0.5;

/// The musical position every plugin sees in a block from `start`, from the maps at THAT position:
/// the callback's block, or a block the render-ahead side renders for later.
pub(crate) fn plugin_transport_at(
    transport: &crate::transport::Transport,
    start: crate::types::SampleCount,
    playing: bool,
) -> PluginTransport {
    let timing = transport.timing_at(start, transport.loop_start(), transport.loop_end());
    let meter = transport.meter_map();
    let bar = meter.bar_for_beat(timing.ppq);
    PluginTransport {
        playing,
        recording: transport.is_recording(),
        tempo_bpm: timing.bpm,
        time_signature: (timing.sig.numerator as u16, timing.sig.denominator as u16),
        position_beats: timing.ppq,
        position_seconds: start as f64 / transport.sample_rate(),
        bar_start_beats: meter.bar_start_beat(bar),
        loop_beats: transport
            .is_loop_enabled()
            .then_some((timing.loop_start_ppq, timing.loop_end_ppq)),
    }
}

fn index_of_box(tracks: &[Track], id: Uuid) -> Option<usize> {
    if id.is_nil() {
        return None;
    }
    tracks.iter().position(|t| t.box_id() == id)
}

impl Engine {
    /// Render one block of `n` samples (at most the prepared block) into the master mix, then
    /// advance the transport. With a tap, the block is offline and the tap is filled.
    pub fn process_block(&mut self, n: usize, tap: Option<&mut RenderTap>) {
        self.render_block(n, tap, &[]);
    }

    /// `process_block` with the device's inputs for the tracks that monitor them (live only).
    pub(crate) fn render_block(
        &mut self,
        n: usize,
        tap: Option<&mut RenderTap>,
        inputs: &[&[f32]],
    ) {
        let taps = tap.map_or(&mut [][..], std::slice::from_mut);
        self.render_with_taps(n, taps, inputs);
    }

    pub(crate) fn render_with_taps(&mut self, n: usize, taps: &mut [RenderTap], inputs: &[&[f32]]) {
        let n = n.min(self.max_block);
        let offline = !taps.is_empty();
        let counting_in = !offline && self.live.is_counting_in();
        for t in taps.iter_mut() {
            t.captured = false;
        }
        let transport = std::sync::Arc::clone(&self.transport);
        let start = transport.position();
        let playing = transport.is_playing();
        // Which tracks are rendered ahead this block, before anything reads a track.
        if !offline {
            self.anticipate(start, n, playing);
        }

        self.hw_used = false;
        // The click's pulses, counted whenever the transport runs and heard only when allowed.
        self.pulses.count = 0;
        if !offline && playing {
            self.metronome
                .pulses_in_block(start, transport.tempo(), n, &mut self.pulses);
            let pulses = self.pulses;
            self.metronome.publish_beat(&pulses);
            if !self
                .metronome
                .settings()
                .should_click(counting_in, true, transport.is_recording())
            {
                self.pulses.count = 0;
            }
        }

        self.mix.clear_range(0, n);
        let nt = self.tracks.len();

        // Transport edges, for MIDI: a halt or a jump releases, a start or a jump chases.
        let started = playing && !self.was_playing;
        let halted = !playing && self.was_playing;
        let jumped = playing && !started && start != self.next_expected;
        let flush = halted || jumped;
        let chase = playing && (started || jumped);
        self.was_playing = playing;
        self.next_expected = if playing { start + n as i64 } else { start };

        let fx_transport = plugin_transport_at(&transport, start, playing);

        let run_fx = offline || playing || self.settings.fx_tails();
        // A freeze or a track render captures what tracks produce, so solo (monitoring) is
        // ignored across the project; the master and stems are the mix and keep it.
        let ignore_solo = !taps.is_empty()
            && taps
                .iter()
                .all(|t| matches!(t.source, RenderSource::Freeze(_) | RenderSource::Track(_)));

        // Automation, before the VCA pass. A lane bound to a controller hears it first, from the
        // track's routing, so a knob moved now applies in this block.
        for t in &mut self.tracks {
            if chase {
                t.reset_cc_chase();
            }
            if !offline && t.has_cc_captures() {
                self.midi_sources.capture_ccs_for(t);
            }
            t.resolve_automation(start, n, offline, playing);
        }

        // VCA: each track's masters, resolved from their live values.
        for i in 0..nt {
            let tracks = &self.tracks;
            let find = |id: Uuid| tracks.iter().find(|t| t.box_id() == id);
            let c = resolve_vca_contribution(&tracks[i], &find, 0);
            tracks[i]
                .params()
                .set_vca_contribution(c.gain, c.muted, c.soloed);
        }

        // Solo counts a VCA-implied solo.
        let any_solo = !ignore_solo
            && self
                .tracks
                .iter()
                .any(|t| t.params().is_soloed() || t.params().is_vca_soloed());
        let law = self.settings.pan_law();

        for b in &mut self.track_buffers {
            b.clear_range(0, n);
        }
        for i in 0..nt {
            self.parent_index[i] = index_of_box(&self.tracks, self.tracks[i].parent_box_id());
        }

        // A folder solo reaches down its children, up the whole parent chain.
        for i in 0..nt {
            self.soloed_by_folder[i] = false;
            if !any_solo {
                continue;
            }
            let mut parent = self.parent_index[i];
            for _ in 0..nt {
                let Some(p) = parent else { break };
                let a = self.tracks[p].params();
                if a.is_soloed() || a.is_vca_soloed() {
                    self.soloed_by_folder[i] = true;
                    break;
                }
                parent = self.parent_index[p];
            }
        }

        // Sidechain readers, per source.
        for r in &mut self.sc_readers {
            r.clear();
        }
        for i in 0..nt {
            self.tracks[i].sidechain_buffer_mut().clear();
            for s in 0..self.tracks[i].num_sidechain_slots() {
                let src = self.tracks[i].sidechain_source(s);
                if let Some(si) = index_of_box(&self.tracks, src).filter(|si| *si != i) {
                    self.sc_readers[si].push((i, s));
                }
            }
        }

        // Topological order (Kahn): before the parent, before every send target, before every
        // sidechain reader. A feedback cycle's tracks are appended so they still render.
        for d in &mut self.in_degree {
            *d = 0;
        }
        for i in 0..nt {
            if let Some(p) = self.parent_index[i] {
                self.in_degree[p] += 1;
            }
            for s in self.tracks[i].sends() {
                if let Some(ti) = index_of_box(&self.tracks, s.target) {
                    self.in_degree[ti] += 1;
                }
            }
            for &(reader, _) in &self.sc_readers[i] {
                self.in_degree[reader] += 1;
            }
        }
        self.order.clear();
        self.order
            .extend((0..nt).filter(|i| self.in_degree[*i] == 0));
        let mut head = 0;
        while head < self.order.len() {
            let k = self.order[head];
            head += 1;
            if let Some(p) = self.parent_index[k] {
                self.in_degree[p] -= 1;
                if self.in_degree[p] == 0 {
                    self.order.push(p);
                }
            }
            for s in 0..self.tracks[k].sends().len() {
                if let Some(ti) = index_of_box(&self.tracks, self.tracks[k].sends()[s].target) {
                    self.in_degree[ti] -= 1;
                    if self.in_degree[ti] == 0 {
                        self.order.push(ti);
                    }
                }
            }
            for r in 0..self.sc_readers[k].len() {
                let ti = self.sc_readers[k][r].0;
                self.in_degree[ti] -= 1;
                if self.in_degree[ti] == 0 {
                    self.order.push(ti);
                }
            }
        }
        if self.order.len() < nt {
            for i in 0..nt {
                if self.in_degree[i] > 0 {
                    self.order.push(i);
                }
            }
        }

        let tempo_map = transport.tempo_map();
        let rate = transport.sample_rate();
        let recording = transport.is_recording();
        // The tracks, devices and threads timed for the performance panel, live and while it is open.
        let measure = !offline && self.live.perf().enabled();

        // A MIDI take captures what its track HEARS: its sources, routed, the arm applied -- what
        // the track's own task gathers first, here so that no task writes the takes.
        if !offline && (recording || counting_in) && self.recordings.is_some() {
            for oi in 0..self.order.len() {
                let t = &self.tracks[self.order[oi]];
                if t.is_master() || t.is_vca() {
                    continue;
                }
                self.midi.clear();
                self.midi_sources.fill_for(t, &mut self.midi);
                if !self.midi.is_empty() {
                    crate::live::capture_midi(&mut self.recordings, t, &self.midi, start);
                }
            }
        }

        // Every track's inputs, in the order the serial engine added them; then the tracks.
        self.plan.build(
            &self.tracks,
            &self.order,
            &self.parent_index,
            &self.sc_readers,
        );
        if self.pool.is_some() {
            self.schedule.prepare(&self.plan, self.tracks.len());
        }
        {
            let ctx = BlockCtx {
                n,
                offline,
                counting_in,
                recording,
                playing,
                flush,
                chase,
                start,
                any_solo,
                law,
                run_fx,
                rate,
                tempo_map: &tempo_map,
                fx_transport,
                inputs,
                midi_blocks: self.midi_sources.blocks(),
                soloed_by_folder: &self.soloed_by_folder,
                plan: &self.plan,
                measure,
                ahead: match (offline, self.ahead_stage.as_deref(), self.ahead.as_deref()) {
                    (false, Some(stage), Some(runner)) => Some(crate::anticipation::Pull::new(
                        stage,
                        runner.shared(),
                        transport.tempo_map_generation(),
                        self.live.anticipation_patience(),
                    )),
                    _ => None,
                },
            };
            let slots = Slots::new(
                &mut self.tracks,
                &mut self.track_buffers,
                &mut self.pre_fader_buffers,
                &mut self.track_midi,
            );
            let perf = measure.then(|| self.live.perf());
            let phase = measure.then(std::time::Instant::now);
            match self.pool.as_deref().filter(|_| self.schedule.has_width()) {
                Some(pool) => {
                    let run = |i: usize| {
                        // SAFETY: the schedule hands `i` out once, after its sources completed.
                        unsafe { render_track(&ctx, &slots, i) }
                    };
                    self.schedule.run(&self.plan, pool, !offline, perf, &run);
                    self.live.note_parallel_block();
                }
                None => {
                    let cpu0 = perf.map_or(0, |_| crate::perf::thread_cpu_ns());
                    let mut busy = 0;
                    for &i in self.plan.tasks() {
                        // SAFETY: one task at a time, in the serial order: every source is done.
                        busy += unsafe { render_track(&ctx, &slots, i) };
                    }
                    if let Some(p) = perf {
                        p.note_thread(0, busy, cpu0, self.plan.tasks().len() as u64);
                    }
                }
            }
            if let (Some(p), Some(t0)) = (perf, phase) {
                p.tracks_phase.add(crate::perf::ns(t0.elapsed()));
            }
        }
        if measure {
            let (work, critical) = self.plan.work_and_critical_path(&self.tracks);
            self.live.perf().work.add(work);
            self.live.perf().critical.add(critical);
        }
        self.deliver_outside_the_tracks(n, law, offline, taps);

        // The summed mix THROUGH the master track: its FX and its fader.
        if let Some(mi) = self.master_index() {
            self.feed_master_sidechains(mi, n);
            self.midi.clear();
            let mut mix = std::mem::take(&mut self.mix);
            let m = &mut self.tracks[mi];
            let t0 = measure.then(std::time::Instant::now);
            m.set_fx_transport(fx_transport);
            m.measure = measure;
            m.process_pre_fader(&mut mix, n, &mut self.midi, start, false, run_fx);
            m.apply_fader(&mut mix, n, law);
            if let Some(t0) = t0 {
                m.perf.task.add(crate::perf::ns(t0.elapsed()));
            }
            self.mix = mix;
        }

        // BOUNCE taps here: after the master bus, before everything only a listener needs.
        for tp in taps
            .iter_mut()
            .filter(|tp| tp.source == RenderSource::Master)
        {
            copy_into(&mut tp.dest, &self.mix, n);
            tp.captured = true;
        }

        // What leaves on the master, measured before the click so it does not count: live only,
        // as a meter describes what somebody hears.
        if !offline {
            self.live.output_meter().measure(self.mix.channels(), n);
            let chans = self.mix.num_channels().min(2);
            let mut views: [&[f32]; 2] = [&[]; 2];
            for (c, v) in views.iter_mut().enumerate().take(chans) {
                *v = &self.mix.channel(c)[..n];
            }
            self.loudness.process(&views[..chans], n);
            if chans == 2 {
                self.live.correlation_meter().measure(views[0], views[1]);
            }
        }

        // The click: monitor only, never into a bounce -- on its own output bus when it has one (a
        // live rig's in-ears), into the combined outputs a hardware send uses; else in the mix.
        if !offline {
            let pulses = self.pulses;
            let (l, r) = self.live.click_outputs();
            let width = self.hw_out.num_channels();
            let on = |c: i32| c >= 0 && (c as usize) < width;
            if on(l) {
                self.click_buf.clear_range(0, n);
                self.metronome.render_audio(&mut self.click_buf, &pulses, n);
                self.claim_hw_out(n);
                self.hw_out
                    .mix_in(l as usize, 0, &self.click_buf.channel(0)[..n], 1.0);
                if on(r) {
                    self.hw_out
                        .mix_in(r as usize, 0, &self.click_buf.channel(1)[..n], 1.0);
                }
            } else {
                self.metronome.render_audio(&mut self.mix, &pulses, n);
            }
        }

        if !offline && playing {
            self.request_loop_head(&transport, start + n as i64);
        }
        transport.advance(n as i32);
    }

    /// Playing toward a loop's end, the streamed windows its start reads asked for now, block by
    /// block until the wrap: a loop longer than a source's windows has given its head up, and the
    /// first block after each wrap was silent while the read-ahead caught up (the person's report,
    /// 2026-10-25). A window already held is kept. No waiting, no allocation.
    fn request_loop_head(&self, transport: &crate::transport::Transport, next: i64) {
        if self.streams.is_empty() || !transport.is_loop_enabled() {
            return;
        }
        let (ls, le) = (transport.loop_start(), transport.loop_end());
        let lead = (self.sample_rate * LOOP_LEAD_SECONDS) as i64;
        if le <= ls || next > le || le - next > lead {
            return;
        }
        for s in &self.streams {
            s.request(ls, lead);
        }
    }

    /// The combined outputs cleared the first time a block writes them.
    fn claim_hw_out(&mut self, n: usize) {
        if !self.hw_used {
            self.hw_out.clear_range(0, n);
            self.hw_used = true;
        }
    }

    /// Track `i`'s hardware sends on one side of its fader (`post`), into the combined outputs;
    /// live only (C++: offline there is no output for one to reach). A pre-FX one taps the snapshot
    /// before the chain.
    fn hw_send_all(
        &mut self,
        i: usize,
        buf: &crate::buffer::AudioBuffer,
        n: usize,
        law: crate::pan_law::PanLaw,
        post: bool,
    ) {
        for k in 0..self.tracks[i].hw_sends().len() {
            let h = &self.tracks[i].hw_sends()[k];
            if (h.tap == SendTap::PostFader) != post || h.mute || h.num_outputs <= 0 {
                continue;
            }
            if !self.hw_used {
                self.hw_out.clear_range(0, n);
            }
            let t = &self.tracks[i];
            let src = if h.tap == SendTap::PreFx {
                t.pre_fx_buffer()
            } else {
                buf
            };
            let h = &t.hw_sends()[k];
            let (g, p) = t.params().hw_send_live(k);
            let played = (g.unwrap_or(h.gain), p.unwrap_or(h.pan));
            self.hw_used |= add_hw_send(&mut self.hw_out, src, h, played, n, law);
        }
    }

    /// What the serial engine's loop did beside the tracks' own buffers, track by track in its
    /// order once every task is done: MIDI OUT (what the chain produced, so an external synth hears
    /// the arpeggiator; never offline, where a bounce would fire its notes at a synth in seconds),
    /// the freeze tap (after the chain, before the fader), the hardware sends on both sides of the
    /// fader (live only); then the top-level tracks into the master mix.
    fn deliver_outside_the_tracks(
        &mut self,
        n: usize,
        law: crate::pan_law::PanLaw,
        offline: bool,
        taps: &mut [RenderTap],
    ) {
        let rate = self.transport.sample_rate();
        for ti in 0..self.plan.tasks().len() {
            let i = self.plan.tasks()[ti];
            if !offline
                && let Some(out) = self.midi_out.as_deref_mut()
                && !self.track_midi[i].is_empty()
            {
                let p = self.tracks[i].params();
                let at = self.block_host_ns + self.output_latency_ns;
                out.send(
                    p.midi_output_index(),
                    &self.track_midi[i],
                    at,
                    rate,
                    p.midi_output_channel(),
                );
            }
            if !offline && !self.tracks[i].hw_sends().is_empty() {
                let pre = std::mem::take(&mut self.pre_fader_buffers[i]);
                self.hw_send_all(i, &pre, n, law, false);
                self.pre_fader_buffers[i] = pre;
                let post = std::mem::take(&mut self.track_buffers[i]);
                self.hw_send_all(i, &post, n, law, true);
                self.track_buffers[i] = post;
            }
        }
        let mix = self.plan.mix_target();
        for c in self.plan.inputs_of(mix) {
            let t = &self.tracks[c.src];
            if t.params().master_send() {
                add_to_parent(&mut self.mix, &self.track_buffers[c.src], t, n);
            }
        }
        for tap in taps {
            let (index, source) = match tap.source {
                RenderSource::Master => continue,
                RenderSource::Freeze(i) => (i, &self.pre_fader_buffers[i]),
                RenderSource::Track(i) | RenderSource::Stem(i) => (i, &self.track_buffers[i]),
            };
            if matches!(tap.source, RenderSource::Stem(_)) {
                let track = &self.tracks[index];
                if self.parent_index[index].is_none() && track.params().master_send() {
                    add_to_parent(&mut tap.dest, source, track, n);
                }
            } else {
                copy_into(&mut tap.dest, source, n);
            }
            tap.captured = true;
        }
    }

    /// The master's sidechain feeds, before its chain runs (it renders after every track).
    fn feed_master_sidechains(&mut self, mi: usize, n: usize) {
        for k in 0..self.plan.inputs_of(mi).len() {
            let c = self.plan.inputs_of(mi)[k];
            let Feed::Sidechain { slot, tap } = c.feed else {
                continue;
            };
            let (src, master) = pair_mut(&mut self.tracks, c.src, mi);
            let from = match tap {
                SendTap::PreFx => src.pre_fx_buffer(),
                SendTap::PreFader => &self.pre_fader_buffers[c.src],
                SendTap::PostFader => &self.track_buffers[c.src],
            };
            feed_sidechain(master, slot, from, n);
        }
    }
}

/// A tap's copy: channel for channel, the source's last repeated where the tap is wider.
fn copy_into(dest: &mut crate::buffer::AudioBuffer, src: &crate::buffer::AudioBuffer, n: usize) {
    let last = src.num_channels().saturating_sub(1);
    for ch in 0..dest.num_channels() {
        dest.channel_mut(ch)[..n].copy_from_slice(&src.channel(ch.min(last))[..n]);
    }
}
