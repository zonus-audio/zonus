//! A track's live parameters: the atomics the message thread writes in place and the audio thread
//! reads every block (the `std::atomic` members of the C++ `engine::Track`). Held behind an `Arc`
//! so the message thread keeps a handle while the track itself renders on the audio thread.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicU32, Ordering};

use crate::atomic::AtomicF32;
use crate::level_meter::LevelMeter;
use crate::types::{MAX_TRACK_CHANNELS, SampleCount};

/// No audio input at all, as distinct from the default first device channels.
pub const NO_INPUT: i32 = -2;
/// Every live MIDI source feeds the track (the default), or none.
pub const ANY_MIDI_SOURCE: i32 = -1;
pub const NO_MIDI_SOURCE: i32 = -2;
/// No MIDI output: what a destination naming nothing, or a port this machine lacks, resolves to.
pub const NO_MIDI_OUTPUT: i32 = -1;
/// Audition messages queued between two blocks.
pub const PREVIEW_CAPACITY: usize = 64;

/// One parameter's envelope value for this block: where it starts and ends, and whether a lane is
/// in force at all. Written by the automation resolve; `active` is stored last, so a reader that
/// sees it active sees both ends.
#[derive(Debug, Default)]
pub struct AutomatedValue {
    active: AtomicBool,
    start: AtomicF32,
    end: AtomicF32,
}

impl AutomatedValue {
    pub fn set(&self, active: bool, start: f32, end: f32) {
        self.start.store(start);
        self.end.store(end);
        self.active.store(active, Ordering::Release);
    }
    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
    pub fn start_value(&self) -> f32 {
        self.start.load()
    }
    pub fn end_value(&self) -> f32 {
        self.end.load()
    }
}

#[derive(Debug)]
pub struct TrackParams {
    pub(crate) gain: AtomicF32,
    pub(crate) pan: AtomicF32,
    /// Stereo width (M/S): 0 mono, 1 unchanged, 2 extra wide.
    pub(crate) width: AtomicF32,
    pub(crate) muted: AtomicBool,
    pub(crate) phase_invert: AtomicBool,
    pub(crate) soloed: AtomicBool,
    /// Never silenced by another track's solo.
    pub(crate) solo_safe: AtomicBool,
    pub(crate) armed: AtomicBool,
    pub(crate) monitoring: AtomicBool,
    /// Feeds the parent folder or the master; off, it is heard only through its sends.
    pub(crate) master_send: AtomicBool,
    pub(crate) vca_gain: AtomicF32,
    pub(crate) vca_muted: AtomicBool,
    pub(crate) vca_soloed: AtomicBool,
    parent_src: AtomicI32,
    parent_count: AtomicI32,
    parent_first: AtomicI32,
    /// `NO_INPUT`, 0 for the default first channels, else the input bus's width.
    input_count: AtomicI32,
    /// The bus's combined device inputs, in order; -1 unassigned.
    input_channels: [AtomicI32; MAX_TRACK_CHANNELS as usize],
    midi_source_index: AtomicI32,
    midi_output_index: AtomicI32,
    /// 0 as played, 1..16 forced.
    midi_output_channel: AtomicI32,
    pub(crate) midi_active: AtomicBool,
    /// The note an audition holds, -1 none, and its channel.
    preview_note: AtomicI32,
    preview_channel: AtomicI32,
    /// The message thread's end of the audition queue; the track drains the other end.
    preview_tx: Mutex<Option<rtrb::Producer<[u8; 3]>>>,
    /// Audition messages queued and not yet drained by the track: while any is, the track is live.
    preview_pending: AtomicU32,
    /// Never rendered ahead (the track's "always live" switch), and a window of one of its devices
    /// is open: either keeps it live.
    always_live: AtomicBool,
    editor_open: AtomicBool,
    /// The whole FX chain bypassed (the box's `fxChainBypass`), read by the chain each block; and
    /// a count of its switches, so a track rendered ahead with the other setting is taken back.
    fx_chain_bypassed: AtomicBool,
    chain_switches: AtomicU32,
    pub(crate) frozen_enabled: AtomicBool,
    pub(crate) frozen_start: AtomicI64,
    pub auto_gain: AutomatedValue,
    pub auto_pan: AutomatedValue,
    pub auto_width: AutomatedValue,
    /// The gain FACTOR a mute envelope resolved to: 1 open, 0 muted.
    pub auto_mute: AutomatedValue,
    /// After the inserts, before width, pan, gain and mute.
    pub pre_meter: LevelMeter,
    /// The track's output, after the post-fader bank.
    pub meter: LevelMeter,
    /// A send's gain and pan while a control drags it (C++ `Track::setSendGainLive`), by send
    /// index; NaN where none does. Over the send's box value and its envelope until the next
    /// build, which makes a fresh set: by then the box holds what the release committed.
    send_live: [(AtomicF32, AtomicF32); MAX_LIVE_SENDS],
    /// The same for the hardware sends.
    hw_send_live: [(AtomicF32, AtomicF32); MAX_LIVE_SENDS],
}

/// The sends a control can drag live; one past it is heard at its box's value until the release.
pub const MAX_LIVE_SENDS: usize = 32;

/// A live (gain, pan) pair, None where no control set it.
fn live_pair(list: &[(AtomicF32, AtomicF32)], index: usize) -> (Option<f32>, Option<f32>) {
    let Some((g, p)) = list.get(index) else {
        return (None, None);
    };
    let some = |v: f32| (!v.is_nan()).then_some(v);
    (some(g.load()), some(p.load()))
}

impl Default for TrackParams {
    fn default() -> Self {
        Self {
            gain: AtomicF32::new(1.0),
            pan: AtomicF32::new(0.0),
            width: AtomicF32::new(1.0),
            muted: AtomicBool::new(false),
            phase_invert: AtomicBool::new(false),
            soloed: AtomicBool::new(false),
            solo_safe: AtomicBool::new(false),
            armed: AtomicBool::new(false),
            monitoring: AtomicBool::new(false),
            master_send: AtomicBool::new(true),
            vca_gain: AtomicF32::new(1.0),
            vca_muted: AtomicBool::new(false),
            vca_soloed: AtomicBool::new(false),
            parent_src: AtomicI32::new(0),
            parent_count: AtomicI32::new(0),
            parent_first: AtomicI32::new(0),
            input_count: AtomicI32::new(0),
            input_channels: std::array::from_fn(|_| AtomicI32::new(0)),
            midi_source_index: AtomicI32::new(ANY_MIDI_SOURCE),
            midi_output_index: AtomicI32::new(NO_MIDI_OUTPUT),
            midi_output_channel: AtomicI32::new(0),
            midi_active: AtomicBool::new(false),
            preview_note: AtomicI32::new(-1),
            preview_channel: AtomicI32::new(1),
            preview_tx: Mutex::new(None),
            preview_pending: AtomicU32::new(0),
            always_live: AtomicBool::new(false),
            editor_open: AtomicBool::new(false),
            fx_chain_bypassed: AtomicBool::new(false),
            chain_switches: AtomicU32::new(0),
            frozen_enabled: AtomicBool::new(false),
            frozen_start: AtomicI64::new(0),
            auto_gain: AutomatedValue::default(),
            auto_pan: AutomatedValue::default(),
            auto_width: AutomatedValue::default(),
            auto_mute: AutomatedValue::default(),
            pre_meter: LevelMeter::default(),
            meter: LevelMeter::default(),
            send_live: std::array::from_fn(|_| {
                (AtomicF32::new(f32::NAN), AtomicF32::new(f32::NAN))
            }),
            hw_send_live: std::array::from_fn(|_| {
                (AtomicF32::new(f32::NAN), AtomicF32::new(f32::NAN))
            }),
        }
    }
}

const R: Ordering = Ordering::Relaxed;

impl TrackParams {
    /// Send `index` heard at `linear` from the next block, until the next build. False past
    /// `MAX_LIVE_SENDS`. Any thread.
    pub fn set_send_gain_live(&self, index: usize, linear: f32) -> bool {
        self.send_live
            .get(index)
            .map(|(g, _)| g.store(linear.max(0.0)))
            .is_some()
    }

    /// The same for its pan, -1..1.
    pub fn set_send_pan_live(&self, index: usize, pan: f32) -> bool {
        self.send_live
            .get(index)
            .map(|(_, p)| p.store(pan.clamp(-1.0, 1.0)))
            .is_some()
    }

    /// Send `index`'s live gain and pan, where a control set them.
    pub fn send_live(&self, index: usize) -> (Option<f32>, Option<f32>) {
        live_pair(&self.send_live, index)
    }

    /// Hardware send `index` heard at `linear` from the next block, until the next build (C++
    /// `Track::setHwSendGainLive`). False past `MAX_LIVE_SENDS`. Any thread.
    pub fn set_hw_send_gain_live(&self, index: usize, linear: f32) -> bool {
        self.hw_send_live
            .get(index)
            .map(|(g, _)| g.store(linear.max(0.0)))
            .is_some()
    }

    /// The same for its pan, -1..1 (C++ `setHwSendPanLive`).
    pub fn set_hw_send_pan_live(&self, index: usize, pan: f32) -> bool {
        self.hw_send_live
            .get(index)
            .map(|(_, p)| p.store(pan.clamp(-1.0, 1.0)))
            .is_some()
    }

    /// Hardware send `index`'s live gain and pan, where a control set them.
    pub fn hw_send_live(&self, index: usize) -> (Option<f32>, Option<f32>) {
        live_pair(&self.hw_send_live, index)
    }

    pub fn set_gain(&self, linear: f32) {
        self.gain.store(linear);
    }
    pub fn gain(&self) -> f32 {
        self.gain.load()
    }
    pub fn set_pan(&self, p: f32) {
        self.pan.store(p.clamp(-1.0, 1.0));
    }
    pub fn pan(&self) -> f32 {
        self.pan.load()
    }
    pub fn set_width(&self, w: f32) {
        self.width.store(w.clamp(0.0, 2.0));
    }
    pub fn width(&self) -> f32 {
        self.width.load()
    }
    pub fn set_muted(&self, m: bool) {
        self.muted.store(m, R);
    }
    pub fn is_muted(&self) -> bool {
        self.muted.load(R)
    }
    /// Polarity at the fader: the whole track, times -1.
    pub fn set_phase_invert(&self, p: bool) {
        self.phase_invert.store(p, R);
    }
    pub fn is_phase_invert(&self) -> bool {
        self.phase_invert.load(R)
    }
    pub fn set_soloed(&self, s: bool) {
        self.soloed.store(s, R);
    }
    pub fn is_soloed(&self) -> bool {
        self.soloed.load(R)
    }
    pub fn set_solo_safe(&self, s: bool) {
        self.solo_safe.store(s, R);
    }
    pub fn is_solo_safe(&self) -> bool {
        self.solo_safe.load(R)
    }
    pub fn set_armed(&self, a: bool) {
        self.armed.store(a, R);
    }
    pub fn is_armed(&self) -> bool {
        self.armed.load(R)
    }
    pub fn set_monitoring(&self, m: bool) {
        self.monitoring.store(m, R);
    }
    pub fn is_monitoring(&self) -> bool {
        self.monitoring.load(R)
    }
    pub fn set_master_send(&self, m: bool) {
        self.master_send.store(m, R);
    }
    pub fn master_send(&self) -> bool {
        self.master_send.load(R)
    }

    /// What the track's VCA masters contribute, resolved once per block by the engine (a track
    /// cannot see the others). Unity and false for a track in no group.
    pub fn set_vca_contribution(&self, gain: f32, muted: bool, soloed: bool) {
        self.vca_gain.store(gain);
        self.vca_muted.store(muted, R);
        self.vca_soloed.store(soloed, R);
    }
    pub fn vca_gain(&self) -> f32 {
        self.vca_gain.load()
    }
    pub fn is_vca_muted(&self) -> bool {
        self.vca_muted.load(R)
    }
    /// Soloed because a VCA controlling it is; its own solo is `is_soloed`.
    pub fn is_vca_soloed(&self) -> bool {
        self.vca_soloed.load(R)
    }

    /// Which of the track's channels reach its parent, and where (`channel_span::parent_span`).
    pub fn set_parent_mapping(&self, src_first: i32, count: i32, dst_first: i32) {
        self.parent_src.store(src_first.max(0), R);
        self.parent_count.store(count.max(0), R);
        self.parent_first.store(dst_first.max(0), R);
    }
    pub fn parent_source_channel(&self) -> i32 {
        self.parent_src.load(R)
    }
    pub fn parent_channel_count(&self) -> i32 {
        self.parent_count.load(R)
    }
    pub fn parent_first_channel(&self) -> i32 {
        self.parent_first.load(R)
    }

    pub fn set_input_none(&self) {
        self.input_count.store(NO_INPUT, R);
    }
    pub fn set_input_default(&self) {
        self.input_count.store(0, R);
    }
    /// An input bus's channels in order; a bus with none is no bus, the default.
    pub fn set_input_channels(&self, channels: &[i32]) {
        let n = channels.len().min(MAX_TRACK_CHANNELS as usize);
        for (slot, c) in self.input_channels.iter().zip(channels).take(n) {
            slot.store(*c, R);
        }
        self.input_count.store(n as i32, R);
    }
    /// `NO_INPUT`, 0 for the default first channels, or the bus's width.
    pub fn input_count(&self) -> i32 {
        self.input_count.load(R)
    }
    pub fn has_audio_input(&self) -> bool {
        self.input_count() != NO_INPUT
    }
    /// The combined device input feeding channel `k`: the bus's k-th, the device's own k-th with no
    /// bus, or -1 when none does.
    pub fn input_source_for(&self, k: i32) -> i32 {
        let n = self.input_count();
        if n == NO_INPUT || k < 0 {
            return -1;
        }
        if n == 0 {
            return k;
        }
        if k < n {
            self.input_channels[k as usize].load(R)
        } else {
            -1
        }
    }

    pub fn set_midi_source_index(&self, i: i32) {
        self.midi_source_index.store(i, R);
    }
    pub fn midi_source_index(&self) -> i32 {
        self.midi_source_index.load(R)
    }
    pub fn set_midi_output_index(&self, i: i32) {
        self.midi_output_index.store(i, R);
    }
    pub fn midi_output_index(&self) -> i32 {
        self.midi_output_index.load(R)
    }
    pub fn set_midi_output_channel(&self, c: i32) {
        self.midi_output_channel.store(c.clamp(0, 16), R);
    }
    pub fn midi_output_channel(&self) -> i32 {
        self.midi_output_channel.load(R)
    }
    /// The audio thread saw MIDI on the track this block (the strip's activity light).
    pub fn note_midi_activity(&self) {
        self.midi_active.store(true, R);
    }
    pub fn consume_midi_activity(&self) -> bool {
        self.midi_active.swap(false, R)
    }

    pub(crate) fn set_preview_sender(&self, tx: rtrb::Producer<[u8; 3]>) {
        *self.preview_tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    }

    fn queue_preview(&self, bytes: [u8; 3]) {
        if let Some(tx) = self
            .preview_tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            // A full queue drops an audition, never blocks.
            if tx.push(bytes).is_ok() {
                self.preview_pending.fetch_add(1, Ordering::AcqRel);
            }
        }
    }

    /// The track drained `count` audition messages. Audio thread.
    pub(crate) fn preview_drained(&self, count: u32) {
        if count > 0 {
            self.preview_pending.fetch_sub(count, Ordering::AcqRel);
        }
    }

    /// Never rendered ahead: the track's own switch.
    pub fn set_always_live(&self, on: bool) {
        self.always_live.store(on, R);
    }
    pub fn is_always_live(&self) -> bool {
        self.always_live.load(R)
    }
    /// The whole FX chain bypassed, heard from the next block (`FxGraph::process` crossfades); a
    /// track rendered ahead with the other setting is taken back (`chain_switches`). Any thread.
    pub fn set_fx_chain_bypassed(&self, on: bool) {
        if self.fx_chain_bypassed.swap(on, Ordering::AcqRel) != on {
            self.chain_switches.fetch_add(1, Ordering::AcqRel);
        }
    }
    pub fn is_fx_chain_bypassed(&self) -> bool {
        self.fx_chain_bypassed.load(Ordering::Acquire)
    }
    /// How often the chain's bypass has switched: the render-ahead side records it as it takes the
    /// track and gives the track back when it moves.
    pub fn chain_switches(&self) -> u32 {
        self.chain_switches.load(Ordering::Acquire)
    }

    /// A window of one of the track's devices is open, so what is turned in it is heard at once.
    pub fn set_editor_open(&self, open: bool) {
        self.editor_open.store(open, R);
    }
    pub fn is_editor_open(&self) -> bool {
        self.editor_open.load(R)
    }

    /// Whether anything about the track needs it rendered in the callback this block: an input
    /// it monitors or records, MIDI it sends out of a port, an audition, its own switch, an open
    /// device window. Any thread.
    pub fn must_render_live(&self) -> bool {
        self.is_armed()
            || self.is_monitoring()
            || self.midi_output_index() != NO_MIDI_OUTPUT
            || self.is_auditioning()
            || self.is_always_live()
            || self.is_editor_open()
    }

    /// Play a note on THIS track now, routed or armed or not (an editor's audition). One at a time:
    /// a second ends the first, so a stuck note is nearly impossible. Message thread.
    pub fn preview_note_on(&self, note: i32, velocity: i32, channel: i32) {
        self.preview_note_off();
        let (n, v, ch) = (
            note.clamp(0, 127),
            velocity.clamp(1, 127),
            channel.clamp(1, 16),
        );
        self.queue_preview([0x90 | (ch - 1) as u8, n as u8, v as u8]);
        self.preview_channel.store(ch, R);
        self.preview_note.store(n, R);
    }

    /// Idempotent: calling it twice is the safe thing to do, not an error.
    pub fn preview_note_off(&self) {
        let n = self.preview_note.swap(-1, R);
        if n >= 0 {
            let ch = self.preview_channel.load(R);
            self.queue_preview([0x80 | (ch - 1) as u8, n as u8, 0]);
        }
    }

    pub fn is_previewing_note(&self) -> bool {
        self.preview_note.load(R) >= 0
    }
    /// An audition sounds, or its messages have not all reached the audio thread.
    pub(crate) fn is_auditioning(&self) -> bool {
        self.is_previewing_note() || self.preview_pending.load(Ordering::Acquire) > 0
    }

    pub fn set_frozen_enabled(&self, f: bool) {
        self.frozen_enabled.store(f, R);
    }
    pub fn is_frozen_enabled(&self) -> bool {
        self.frozen_enabled.load(R)
    }
    pub fn frozen_start(&self) -> SampleCount {
        self.frozen_start.load(R)
    }

    /// The values in force: the envelope's where a lane is active, else the manual one, which is
    /// never overwritten.
    pub fn effective_gain(&self) -> f32 {
        if self.auto_gain.is_active() {
            self.auto_gain.start_value()
        } else {
            self.gain()
        }
    }
    pub fn effective_pan(&self) -> f32 {
        if self.auto_pan.is_active() {
            self.auto_pan.start_value()
        } else {
            self.pan()
        }
    }
    pub fn effective_width(&self) -> f32 {
        if self.auto_width.is_active() {
            self.auto_width.start_value()
        } else {
            self.width()
        }
    }
    /// Muted right now, by the switch or by a mute envelope.
    pub fn effective_muted(&self) -> bool {
        if self.auto_mute.is_active() {
            self.auto_mute.start_value() < 0.5
        } else {
            self.is_muted()
        }
    }
}

/// How many channels a take from an input of `input_count` records with: a bus as many as it has,
/// no bus the first one or two device channels, no input none.
pub fn record_channels_for(input_count: i32, total_device_inputs: i32) -> i32 {
    if input_count == NO_INPUT {
        return 0;
    }
    if input_count > 0 {
        return input_count.min(MAX_TRACK_CHANNELS);
    }
    total_device_inputs.clamp(1, 2)
}
