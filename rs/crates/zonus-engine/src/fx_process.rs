//! Running the compiled FX schedule for one block (`FxGraph::process` and the `MixWrapper` that
//! wrapped every device). Audio thread: every buffer and event list was sized when the graph was
//! prepared or edited, and the port views are built on the stack.

use zonus_plugin_api::{EventKind, EventList, PortBuffers, PortBuffersMut, ProcessIo, Transport};

use crate::buffer::{AudioBuffer, MAX_VIEW_CHANNELS};
use crate::fx_graph::{FxGraph, Slot, slot_width};
use crate::fx_plan::{Conn, Src, Step};
use crate::types::channel_window_start;

/// The most ports a device is handed per direction.
const MAX_PORTS: usize = 16;

/// Add `conn`'s source into `dest` (the first `n` samples of `channels` channels), delayed.
fn add_conn(conn: &mut Conn, src: &AudioBuffer, dest: &mut AudioBuffer, channels: usize, n: usize) {
    let chans = channels.min(src.num_channels()).min(dest.num_channels());
    for ch in 0..chans {
        let s = &src.channel(ch)[..n];
        let d = &mut dest.channel_mut(ch)[..n];
        if let Some(line) = conn.lines.get_mut(ch) {
            for (d, s) in d.iter_mut().zip(s) {
                *d += line.push(*s);
            }
        } else {
            for (d, s) in d.iter_mut().zip(s) {
                *d += *s;
            }
        }
    }
}

/// Copy the note and MIDI events of `from` onto `to` (parameters are each device's own).
fn copy_midi(from: &EventList, to: &mut EventList) {
    for e in from.as_slice() {
        if matches!(
            e.kind,
            EventKind::NoteOn { .. } | EventKind::NoteOff { .. } | EventKind::Midi { .. }
        ) {
            to.push(*e);
        }
    }
}

impl FxGraph {
    /// Run the chain over the first `n` samples of `buffer`. `midi` is the chain's MIDI in and, when
    /// a device produced MIDI, its MIDI out. `sidechain` is the feed laid out slot by slot
    /// (`sidechain_slot_for_effect`) from its given first channel, or none for silence on every
    /// sidechain input.
    pub fn process(
        &mut self,
        buffer: &mut AudioBuffer,
        n: usize,
        midi: &mut EventList,
        sidechain: Option<(&AudioBuffer, usize)>,
        transport: &Transport,
    ) {
        if !self.is_prepared() || n > self.max_block {
            return;
        }
        let channels = self.channels;
        let main = channels.min(buffer.num_channels());
        for ch in 0..channels {
            let d = &mut self.chain_in.channel_mut(ch)[..n];
            if ch < main {
                d.copy_from_slice(&buffer.channel(ch)[..n]);
            } else {
                d.fill(0.0);
            }
        }

        // The whole chain's bypass: the input, delayed by the chain's latency so the track keeps
        // its timing, run every block so it is warm when a bypass begins. While bypassed no device
        // runs and the MIDI passes untouched; the block that switches crossfades the two.
        let bypassed = self.chain_bypassed;
        let switched = bypassed != self.was_bypassed;
        self.was_bypassed = bypassed;
        self.dry_out.clear_range(0, n);
        add_conn(
            &mut self.dry,
            &self.chain_in,
            &mut self.dry_out,
            channels,
            n,
        );
        if bypassed && !switched {
            for ch in 0..main {
                buffer.channel_mut(ch)[..n].copy_from_slice(&self.dry_out.channel(ch)[..n]);
            }
            return;
        }
        if switched && !bypassed {
            // The alignment lines still hold what the chain played before the bypass.
            self.plan.clear_delays();
        }

        // The steps: in order on this thread, or as a dag the block's other threads may help with
        // when the chain has parallel branches (P-2). A step reads only its sources' outputs.
        let steps = StepRun {
            slots: self.slots.as_mut_ptr(),
            steps: self.plan.steps.as_mut_ptr(),
            count: self.plan.steps.len(),
            chain_in: &self.chain_in,
            midi,
            sidechain,
            transport,
            channels,
            per: self.channels_per_sidechain,
            n,
            measure: self.measure,
        };
        if self.branches {
            let run = |k: usize| {
                // SAFETY: the dag hands step `k` out once, after the steps it reads completed.
                unsafe { steps.run(k) };
                0
            };
            crate::side_jobs::run_dag(&self.dag, &run);
        } else {
            for k in 0..steps.count {
                // SAFETY: one step at a time, in the plan's order: its sources ran before it.
                unsafe { steps.run(k) };
            }
        }

        // The chain's output: the sum of what reaches it, aligned; nothing reaching it is silence.
        for ch in 0..main {
            buffer.channel_mut(ch)[..n].fill(0.0);
        }
        for conn in &mut self.plan.outs {
            let src = match conn.src {
                Src::Input => &self.chain_in,
                Src::Slot(j) => &self.slots[j].output,
            };
            add_conn(conn, src, buffer, main, n);
        }
        if let Src::Slot(j) = self.plan.midi_out {
            midi.clear();
            copy_midi(&self.slots[j].events_out, midi);
        }
        if switched {
            // Over the block, from what was heard to what is now: no click either way.
            let step = 1.0 / n as f32;
            for ch in 0..main {
                let dry = &self.dry_out.channel(ch)[..n];
                for (i, (w, d)) in buffer.channel_mut(ch)[..n].iter_mut().zip(dry).enumerate() {
                    let r = (i + 1) as f32 * step;
                    let wet = if bypassed { 1.0 - r } else { r };
                    *w = *w * wet + *d * (1.0 - wet);
                }
            }
        }
    }
}

/// One block's steps, reached by index from whichever thread runs them. Step `k` writes only its own
/// step (its connections' delay lines) and its own slot, and reads the slots of the steps it comes
/// after (`Dag`'s edges), the chain's input, its MIDI in and the sidechain feed, which nothing
/// writes while the steps run.
struct StepRun<'a> {
    slots: *mut Slot,
    steps: *mut Step,
    count: usize,
    chain_in: &'a AudioBuffer,
    midi: &'a EventList,
    sidechain: Option<(&'a AudioBuffer, usize)>,
    transport: &'a Transport,
    channels: usize,
    per: usize,
    n: usize,
    measure: bool,
}

// SAFETY: see above; the slots' processors are `Send`, and no two threads reach one slot or step
// mutably, or one mutably while another reads it.
unsafe impl Sync for StepRun<'_> {}

impl StepRun<'_> {
    /// Step `k`: its input summed from its sources, its sidechain, its events, its device.
    ///
    /// # Safety
    /// Once per run for `k`, after every step it reads from has completed, and never while
    /// another call for `k` runs.
    unsafe fn run(&self, k: usize) {
        let (channels, n) = (self.channels, self.n);
        assert!(k < self.count);
        // SAFETY: step `k` is this call's alone (the contract above).
        let step = unsafe { &mut *self.steps.add(k) };
        let i = step.slot;
        // SAFETY: a slot belongs to one step, so slot `i` is this call's alone too.
        let slot = unsafe { &mut *self.slots.add(i) };
        // SAFETY: a source slot is another step's, completed before this one was handed out.
        let source = |j: usize| unsafe { &*self.slots.add(j) };

        if std::mem::take(&mut slot.pending_from_box) && slot.bypassed {
            deliver_while_bypassed(slot, channels, self.transport);
        }

        // The input: the sum of its sources, each delayed to the latest of them.
        slot.input.clear_range(0, n);
        for conn in &mut step.sources {
            let src = match conn.src {
                Src::Input => self.chain_in,
                Src::Slot(j) => &source(j).output,
            };
            add_conn(conn, src, &mut slot.input, channels, n);
        }

        // The sidechain: the slot's run of the feed, delayed with the main input.
        let base = slot.sc_slot.max(0) as usize * self.per;
        for ch in 0..slot.sidechain.num_channels() {
            let d = &mut slot.sidechain.channel_mut(ch)[..n];
            let feed = self.sidechain.map(|(f, first)| (f, first + base + ch));
            match feed.filter(|(f, c)| *c < f.num_channels() && f.num_samples() >= n) {
                Some((f, c)) => d.copy_from_slice(&f.channel(c)[..n]),
                None => d.fill(0.0),
            }
            if let Some(line) = step.sc_lines.get_mut(ch) {
                for v in d.iter_mut() {
                    *v = line.push(*v);
                }
            }
        }

        // Its events: queued parameter changes, then the MIDI of its source.
        slot.events_in.clear();
        for e in slot.pending.as_slice() {
            slot.events_in.push(*e);
        }
        slot.pending.clear();
        match step.midi {
            Some(Src::Input) => copy_midi(self.midi, &mut slot.events_in),
            Some(Src::Slot(j)) => copy_midi(&source(j).events_out, &mut slot.events_in),
            None => {}
        }
        slot.events_in.sort_by_time();
        run_slot(slot, channels, n, self.transport, self.measure);
    }
}

/// The values a rebuild took from the box, handed to a bypassed device: it does not run, so without
/// this it would answer its old values until the bypass goes off. One silent frame carries them,
/// with no MIDI, and what it plays is discarded (the slot's buffers are filled after this).
fn deliver_while_bypassed(slot: &mut Slot, channels: usize, transport: &Transport) {
    slot.input.clear_range(0, 1);
    slot.output.clear_range(0, 1);
    slot.sidechain.clear_range(0, 1);
    slot.events_in.clear();
    slot.events_out.clear();
    for e in slot.pending.as_slice() {
        slot.events_in.push(*e);
    }
    slot.pending.clear();
    process_device(slot, channels, 1, transport, false);
}

/// How many channels of the chain the device runs on.
fn window_width(slot: &Slot, channels: usize) -> usize {
    (slot_width(slot, channels as i32).max(0) as usize)
        .min(channels)
        .min(MAX_VIEW_CHANNELS)
}

/// One device over its input: bypassed it passes the input; otherwise it runs on its window (every
/// other channel passes through) and its output is blended with the input by its mix.
fn run_slot(slot: &mut Slot, channels: usize, n: usize, transport: &Transport, measure: bool) {
    for ch in 0..channels {
        slot.output.channel_mut(ch)[..n].copy_from_slice(&slot.input.channel(ch)[..n]);
    }
    slot.events_out.clear();
    if slot.bypassed {
        copy_midi(&slot.events_in, &mut slot.events_out);
        return;
    }
    process_device(slot, channels, n, transport, measure);

    let width = window_width(slot, channels);
    let first = channel_window_start(slot.channel_offset, channels as i32, width as i32) as usize;

    // The blend, over the window only: a fully wet device is left alone; with the dry muted the mix
    // is a level for the wet; otherwise wet times m plus dry times 1 - m.
    // A control dragging it outranks the box and the envelope: the hand is on it.
    let live = slot.mix_live.load();
    let m = if live.is_nan() { slot.mix } else { live };
    if m >= 0.999 {
        return;
    }
    for ch in first..first + width {
        let out = &mut slot.output.channel_mut(ch)[..n];
        if slot.dry_muted {
            for v in out.iter_mut() {
                *v *= m;
            }
        } else {
            let dry = &slot.input.channel(ch)[..n];
            for (v, d) in out.iter_mut().zip(dry) {
                *v *= m;
                *v = crate::buffer::add_scaled(*v, *d, 1.0 - m);
            }
        }
    }
}

/// The device's own `process` over the first `n` frames of its window.
fn process_device(
    slot: &mut Slot,
    channels: usize,
    n: usize,
    transport: &Transport,
    measure: bool,
) {
    let width = window_width(slot, channels);
    let Slot {
        processor,
        info,
        input,
        output,
        sidechain,
        events_in,
        events_out,
        channel_offset,
        all_outputs,
        steady_time,
        perf,
        ..
    } = slot;
    let first = channel_window_start(*channel_offset, channels as i32, width as i32) as usize;
    let per_sc = if info.sidechain_inputs() > 0 {
        sidechain.num_channels() / info.sidechain_inputs()
    } else {
        0
    };
    {
        let in_views: [&[f32]; MAX_VIEW_CHANNELS] = std::array::from_fn(|c| {
            if c < width {
                &input.channel(first + c)[..n]
            } else {
                &[][..]
            }
        });
        let sc_views: [&[f32]; MAX_VIEW_CHANNELS] = std::array::from_fn(|c| {
            if c < sidechain.num_channels() {
                &sidechain.channel(c)[..n]
            } else {
                &[][..]
            }
        });
        let mut inputs: [PortBuffers; MAX_PORTS] =
            std::array::from_fn(|_| PortBuffers { channels: &[] });
        let mut sc_index = 0;
        let mut main_seen = false;
        for (p, port) in info.ports.inputs.iter().enumerate().take(MAX_PORTS) {
            let k = port.channels as usize;
            if port.sidechain {
                let from = sc_index * per_sc;
                inputs[p].channels = &sc_views[from..from + k.min(per_sc)];
                sc_index += 1;
            } else if !main_seen {
                inputs[p].channels = &in_views[..k.min(width)];
                main_seen = true;
            }
        }

        let mut out_views: [&mut [f32]; MAX_VIEW_CHANNELS] = std::array::from_fn(|_| &mut [][..]);
        for (v, c) in out_views
            .iter_mut()
            .zip(output.channels_mut().iter_mut().skip(first))
            .take(width)
        {
            *v = &mut c[..n];
        }
        let mut outputs: [PortBuffersMut; MAX_PORTS] =
            std::array::from_fn(|_| PortBuffersMut { channels: &mut [] });
        let mut rest: &mut [&mut [f32]] = &mut out_views[..width];
        let spread = *all_outputs && info.ports.outputs.len() > 1;
        for (p, port) in info.ports.outputs.iter().enumerate().take(MAX_PORTS) {
            if p > 0 && !spread {
                break;
            }
            let k = (port.channels as usize).min(rest.len());
            let (a, b) = std::mem::take(&mut rest).split_at_mut(k);
            outputs[p].channels = a;
            rest = b;
        }
        let n_in = info.ports.inputs.len().min(MAX_PORTS);
        let n_out = info.ports.outputs.len().min(MAX_PORTS);
        let mut io = ProcessIo {
            frames: n,
            steady_time: *steady_time,
            transport,
            inputs: &inputs[..n_in],
            outputs: &mut outputs[..n_out],
            events_in,
            events_out,
        };
        if measure {
            let t0 = std::time::Instant::now();
            processor.process(&mut io);
            perf.process.add(crate::perf::ns(t0.elapsed()));
        } else {
            processor.process(&mut io);
        }
    }
    *steady_time += n as u64;
}
