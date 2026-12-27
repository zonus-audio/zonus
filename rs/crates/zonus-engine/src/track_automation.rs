//! A track's automation (the C++ `TrackAutomation.cpp` and `TrackCcs.cpp`): the envelopes resolved
//! to its targets, the controllers bound to lanes, and the per-block resolve that turns them into
//! this block's values; then the controllers on the MIDI path, a captured one taken out and an
//! automated one written in.
//!
//! The resolve runs once per block before anything reads a gain. A value at both ends of the block
//! is read HALF-OPEN (`block_start` and `block_start + n`), because the gain ramp reaches its end one
//! sample past the block: read that way a linear segment is exact at every sample.

use zonus_box::Uuid;
use zonus_plugin_api::{Event, EventKind, EventList};

use crate::automation::{
    AutomatedCc, AutomatedSend, AutomationBinding, AutomationLaneView, CcCapture, Hold,
    LIVE_HOLD_SECONDS, Target, slot_counts,
};
use crate::track::{AutomationScope, Track};

#[derive(Default)]
struct Resolved {
    gain: Option<(f32, f32)>,
    pan: Option<(f32, f32)>,
    width: Option<(f32, f32)>,
    mute: Option<(f32, f32)>,
    next_send: usize,
    next_cc: usize,
}

/// Whether `scope` resolves an envelope on `target`: the mixer's are the fader, pan, width, mute
/// and the sends; the chain's everything inside the FX and the MIDI.
fn in_scope(scope: AutomationScope, target: &Target) -> bool {
    let mixer = matches!(
        target,
        Target::TrackGain
            | Target::TrackPan
            | Target::TrackWidth
            | Target::TrackMute
            | Target::SendGain { .. }
            | Target::SendPan { .. }
            | Target::SendMute { .. }
    );
    match scope {
        AutomationScope::All => true,
        AutomationScope::Mixer => mixer,
        AutomationScope::Chain => !mixer,
    }
}

/// The controller number of a CC event.
fn controller_of(e: &Event) -> Option<u8> {
    match e.kind {
        EventKind::Midi { bytes, .. } if bytes[0] & 0xf0 == 0xb0 => Some(bytes[1] & 0x7f),
        _ => None,
    }
}

impl Track {
    /// Replace the resolved envelopes. Message thread: the scratch the resolve fills is sized here,
    /// and what was last sent per controller is forgotten (a lane changed, so "the receiver has
    /// this value" is an assumption now).
    pub fn set_automation(&mut self, bindings: Vec<AutomationBinding>) {
        self.automation = bindings;
        self.size_automation_scratch();
        self.last_sent_cc = [-1; 128];
    }
    pub fn automation(&self) -> &[AutomationBinding] {
        &self.automation
    }

    fn size_automation_scratch(&mut self) {
        let live = self
            .cc_captures
            .iter()
            .filter(|c| c.live.armed)
            .map(|c| &c.live.target);
        let (sends, ccs) = slot_counts(self.automation.iter().map(|b| &b.target).chain(live));
        self.auto_sends = vec![AutomatedSend::default(); sends];
        self.auto_ccs = vec![AutomatedCc::default(); ccs];
    }

    /// Replace the controller lanes, CARRYING each one's state across: a hand on the knob does not
    /// stop for a reconcile. A lane just armed waits for a fresh move.
    pub fn set_cc_captures(&mut self, mut fresh: Vec<CcCapture>) {
        for f in &mut fresh {
            let Some(old) = self
                .cc_captures
                .iter()
                .find(|o| o.input.lane_id == f.input.lane_id && o.input.cc == f.input.cc)
            else {
                continue;
            };
            let stamp = old.input.stamp();
            f.input.restore(old.input.value(), stamp);
            let l = &mut f.live;
            l.seen_stamp = old.live.seen_stamp;
            l.last_move_at = old.live.last_move_at;
            l.moved = old.live.moved;
            l.moved_while_stopped = old.live.moved_while_stopped;
            l.latched = old.live.latched;
            if l.armed && !old.live.armed {
                l.seen_stamp = stamp;
                (l.moved, l.moved_while_stopped, l.latched) = (false, false, false);
            }
        }
        self.cc_captures = fresh;
        self.size_automation_scratch();
    }
    /// Each capture takes the live input already filled for its lane and controller, if any.
    pub(crate) fn adopt_cc_inputs(&mut self, live: &[std::sync::Arc<crate::automation::CcInput>]) {
        for c in &mut self.cc_captures {
            if let Some(i) = live
                .iter()
                .find(|i| i.lane_id == c.input.lane_id && i.cc == c.input.cc)
            {
                c.input = std::sync::Arc::clone(i);
            }
        }
    }
    pub fn cc_captures(&self) -> &[CcCapture] {
        &self.cc_captures
    }
    pub fn has_cc_captures(&self) -> bool {
        !self.cc_captures.is_empty()
    }

    /// Take an incoming controller if a lane is bound to it; true when TAKEN, which means it must
    /// travel no further. Two lanes may be bound to one knob.
    pub fn capture_incoming_cc(&self, controller: i32, value: i32) -> bool {
        let mut taken = false;
        for c in self.cc_captures.iter().filter(|c| c.input.cc == controller) {
            c.input.take(value);
            taken = true;
        }
        taken
    }
    pub fn is_cc_captured(&self, controller: i32) -> bool {
        self.cc_captures.iter().any(|c| c.input.cc == controller)
    }

    /// The sends this block's envelopes moved.
    pub fn automated_sends(&self) -> &[AutomatedSend] {
        &self.auto_sends
    }
    pub fn automated_ccs(&self) -> &[AutomatedCc] {
        &self.auto_ccs
    }
    /// Is any controller envelope live? False for nearly every track.
    pub fn has_cc_automation(&self) -> bool {
        !self.auto_ccs.is_empty()
    }
    /// Forget what was last sent per controller, so the next block re-establishes all of them: on
    /// the transport edges that chase notes.
    pub fn reset_cc_chase(&mut self) {
        self.last_sent_cc = [-1; 128];
    }

    pub fn set_automation_lane_views(&mut self, v: Vec<AutomationLaneView>) {
        self.automation_lane_views = v;
    }
    pub fn automation_lane_views(&self) -> &[AutomationLaneView] {
        &self.automation_lane_views
    }

    /// Resolve every envelope for `block_start .. block_start + n`, then the controllers playing
    /// their lanes live (never offline: a bounce is what was written). Audio thread, once per block,
    /// before any gain is read; runs whether or not the transport rolls.
    pub fn resolve_automation(&mut self, block_start: i64, n: usize, offline: bool, rolling: bool) {
        let block_end = block_start + n as i64;
        let mut r = Resolved::default();
        for t in &mut self.fx_trees {
            t.auto_wet = None;
        }
        self.auto_sends.fill(AutomatedSend::default());
        self.auto_ccs.fill(AutomatedCc::default());

        let scope = self.automation_scope;
        let automation = std::mem::take(&mut self.automation);
        for b in automation
            .iter()
            .filter(|b| !b.curve.is_empty() && in_scope(scope, &b.target))
        {
            let (a, z) = (
                b.curve.value_at(block_start) as f32,
                b.curve.value_at(block_end) as f32,
            );
            self.apply_automation_value(b.target, a, z, &mut r, false);
        }
        self.automation = automation;

        if !offline {
            let hold = (LIVE_HOLD_SECONDS * self.sample_rate) as i64;
            let mut captures = std::mem::take(&mut self.cc_captures);
            for c in &mut captures {
                let live = &mut c.live;
                let stamp = c.input.stamp();
                if stamp != live.seen_stamp {
                    live.seen_stamp = stamp;
                    live.last_move_at = self.live_clock;
                    live.moved = true;
                    if rolling {
                        live.latched = true;
                    } else {
                        live.moved_while_stopped = true;
                    }
                }
                // A latch lasts to the stop; a stopped hold to the start.
                if rolling {
                    live.moved_while_stopped = false;
                } else {
                    live.latched = false;
                }
                let value = c.input.value();
                if !live.armed || !live.moved || value < 0 {
                    continue;
                }
                let moving = self.live_clock - live.last_move_at < hold;
                let has_it = moving
                    || if rolling {
                        live.hold == Hold::Latch && live.latched
                    } else {
                        live.moved_while_stopped
                    }
                    || !live.envelope_in_force;
                if !has_it {
                    continue;
                }
                let v = live
                    .value_range
                    .from_normalised(value.clamp(0, 127) as f64 / 127.0)
                    as f32;
                let target = live.target;
                self.apply_automation_value(target, v, v, &mut r, true);
            }
            self.cc_captures = captures;
            self.live_clock += n as i64;
        }

        // The mixer's values belong to the shell when the chain renders ahead.
        if scope == AutomationScope::Chain {
            return;
        }
        // Gain is not clamped: the fader's ceiling belongs to the layer that owns the fader.
        let p = &self.params;
        let set = |v: &crate::track_params::AutomatedValue, x: Option<(f32, f32)>| {
            let (a, z) = x.unwrap_or((0.0, 0.0));
            v.set(x.is_some(), a, z);
        };
        set(&p.auto_gain, r.gain);
        set(&p.auto_pan, r.pan);
        set(&p.auto_width, r.width);
        set(&p.auto_mute, r.mute);
    }

    /// One value for one target, at the block's two ends. `overrides` is a live controller, which
    /// takes the slot an envelope already filled for the same send or controller.
    fn apply_automation_value(
        &mut self,
        target: Target,
        a: f32,
        z: f32,
        r: &mut Resolved,
        overrides: bool,
    ) {
        match target {
            Target::TrackGain => r.gain = Some((a, z)),
            Target::TrackPan => r.pan = Some((a.clamp(-1.0, 1.0), z.clamp(-1.0, 1.0))),
            Target::TrackWidth => r.width = Some((a, z)),
            // Mute is a gain: 0 open, 1 muted, so the factor is 1 - value, and it fades.
            Target::TrackMute => r.mute = Some((1.0 - a.clamp(0.0, 1.0), 1.0 - z.clamp(0.0, 1.0))),
            Target::SendGain { send } | Target::SendPan { send } | Target::SendMute { send } => {
                // A send is a per-block scalar: only the block's first value is used.
                let mut slot = None;
                if overrides {
                    slot = (0..r.next_send).find(|i| self.auto_sends[*i].index == Some(send));
                }
                if slot.is_none() && r.next_send < self.auto_sends.len() {
                    slot = Some(r.next_send);
                    r.next_send += 1;
                }
                let Some(i) = slot else {
                    return;
                };
                let sv = &mut self.auto_sends[i];
                sv.index = Some(send);
                match target {
                    Target::SendGain { .. } => sv.gain = Some(a),
                    Target::SendPan { .. } => sv.pan = Some(a.clamp(-1.0, 1.0)),
                    _ => sv.mute = Some(a >= 0.5),
                }
            }
            Target::MidiCc { cc } => {
                // A 7-bit number on a wire: the block's first value, sent only when it changed.
                let number = (cc & 0x7f) as i32;
                let value = (a.round() as i32).clamp(0, 127);
                let found = if overrides {
                    (0..r.next_cc).find(|i| self.auto_ccs[*i].number == number)
                } else {
                    None
                };
                if let Some(i) = found {
                    let cv = &mut self.auto_ccs[i];
                    cv.changed = cv.changed || cv.value != value;
                    cv.value = value;
                } else if r.next_cc < self.auto_ccs.len() {
                    self.auto_ccs[r.next_cc] = AutomatedCc {
                        number,
                        value,
                        changed: self.last_sent_cc[number as usize] != value,
                    };
                    r.next_cc += 1;
                } else {
                    return;
                }
                self.last_sent_cc[number as usize] = value;
            }
            Target::TreeWet { tree } => {
                if let Some(t) = self.fx_trees.get_mut(tree) {
                    t.auto_wet = Some((a.clamp(0.0, 1.0), z.clamp(0.0, 1.0)));
                }
            }
            // A device is set once per block, at its first sample: a parameter is not a gain, and
            // only the device knows how to smooth its own.
            Target::DeviceMix { tree, device } => {
                if let Some(t) = self.fx_trees.get_mut(tree) {
                    t.graph.set_mix(device, a.clamp(0.0, 1.0));
                }
            }
            Target::DeviceParam {
                tree,
                device,
                param,
                scale,
            } => {
                if let Some(t) = self.fx_trees.get_mut(tree) {
                    t.graph
                        .queue_param(device, param, scale.plain(f64::from(a)));
                }
            }
        }
    }

    /// Every controller a lane is bound to, out of `midi`: it was captured off the source already
    /// and must not travel on.
    pub fn take_captured_ccs(&mut self, midi: &mut EventList) {
        let mut scratch =
            std::mem::replace(&mut self.cc_filter_scratch, EventList::with_capacity(0));
        scratch.clear();
        let mut took = false;
        for e in midi.as_slice() {
            if controller_of(e).is_some_and(|cc| self.is_cc_captured(cc as i32)) {
                took = true;
                continue;
            }
            scratch.push(*e);
        }
        if took {
            midi.clear();
            for e in scratch.as_slice() {
                midi.push(*e);
            }
        }
        self.cc_filter_scratch = scratch;
    }

    /// Every event for a controller an envelope owns out of `midi`, and the envelope's own value in
    /// at the top of the block (when it changed), on the track's forced output channel or 1.
    pub fn inject_automated_ccs(&mut self, midi: &mut EventList) {
        let mut owned = [false; 128];
        for c in self
            .auto_ccs
            .iter()
            .filter(|c| (0..128).contains(&c.number))
        {
            owned[c.number as usize] = true;
        }
        if !owned.iter().any(|o| *o) {
            return;
        }
        let mut scratch =
            std::mem::replace(&mut self.cc_filter_scratch, EventList::with_capacity(0));
        scratch.clear();
        for e in midi.as_slice() {
            if !controller_of(e).is_some_and(|cc| owned[cc as usize]) {
                scratch.push(*e);
            }
        }
        midi.clear();
        for e in scratch.as_slice() {
            midi.push(*e);
        }
        self.cc_filter_scratch = scratch;
        let forced = self.params.midi_output_channel();
        let channel = (if forced > 0 { forced } else { 1 }).clamp(1, 16) as u8;
        for c in self
            .auto_ccs
            .iter()
            .filter(|c| c.changed && (0..128).contains(&c.number))
        {
            midi.push(Event {
                time: 0,
                kind: EventKind::Midi {
                    port: 0,
                    bytes: [0xb0 | (channel - 1), c.number as u8, c.value as u8],
                },
            });
        }
        midi.sort_by_time();
    }

    /// The lane for a controller, for the write pass.
    pub fn cc_capture_for_lane(&self, lane: Uuid) -> Option<&CcCapture> {
        self.cc_captures.iter().find(|c| c.input.lane_id == lane)
    }
}
