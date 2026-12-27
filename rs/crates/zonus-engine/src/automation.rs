//! Automation as the engine plays it (the C++ `engine/AutomationLane.h`): an envelope ALREADY
//! RESOLVED to what it drives, a controller playing a lane's target live, and what one block's
//! resolve leaves for the render to read. The curve itself is the model's.
//!
//! The resolution happens once, in the model's reconcile; the audio thread gets a target it can
//! switch on and a curve it can binary-search, shared rather than copied because a written envelope
//! can hold thousands of points.

use std::sync::Arc;
use std::sync::atomic::{AtomicI32, AtomicU32, Ordering};

use zonus_box::Uuid;
use zonus_plugin_api::ParamId;

pub use zonus_model::automation_curve::{AutomationCurve, AutomationPoint, ValueRange};

/// How an envelope's values reach a device parameter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ParamScale {
    /// A built-in device's: the parameter's own units, as the box stores them.
    Plain,
    /// A hosted plug-in's: 0..1, as the box stores it made plain on the parameter's range as `devices::plain_from_normalised` does.
    Normalised { min: f64, max: f64, stepped: bool },
}

impl ParamScale {
    /// `v` in the parameter's own units.
    pub fn plain(self, v: f64) -> f64 {
        match self {
            Self::Plain => v,
            Self::Normalised { min, max, stepped } => {
                let p = min + v.clamp(0.0, 1.0) * (max - min);
                if stepped {
                    p.round().clamp(min.min(max), max.max(min))
                } else {
                    p
                }
            }
        }
    }
}

/// What an envelope drives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// The fader, a linear gain.
    TrackGain,
    /// -1..1, through the project's pan law.
    TrackPan,
    /// Stereo width (M/S), 1 normal.
    TrackWidth,
    /// One FX tree's return level.
    TreeWet {
        tree: usize,
    },
    /// One device's wet/dry mix, by tree and flat device index.
    DeviceMix {
        tree: usize,
        device: usize,
    },
    /// One parameter of one device, its values on `scale`.
    DeviceParam {
        tree: usize,
        device: usize,
        param: ParamId,
        scale: ParamScale,
    },
    /// 0 open, 1 muted: folded into the gain ramp, so it fades.
    TrackMute,
    /// One send's level, pan or mute, by index into the send list.
    SendGain {
        send: usize,
    },
    SendPan {
        send: usize,
    },
    SendMute {
        send: usize,
    },
    /// A MIDI controller injected into the track's stream, 0..127.
    MidiCc {
        cc: u8,
    },
}

impl Target {
    fn is_send(self) -> bool {
        matches!(
            self,
            Self::SendGain { .. } | Self::SendPan { .. } | Self::SendMute { .. }
        )
    }
    fn is_cc(self) -> bool {
        matches!(self, Self::MidiCc { .. })
    }
}

/// One envelope, resolved: its target and its curve.
#[derive(Clone, Debug)]
pub struct AutomationBinding {
    pub target: Target,
    pub curve: Arc<AutomationCurve>,
}

/// How long a controller keeps its target once it goes quiet, in Touch: the quarter second that
/// ends a Touch pass in the model, counted in samples here.
pub const LIVE_HOLD_SECONDS: f64 = 0.25;

/// Touch hands the target back when the controller goes quiet; Latch (and Write) keeps it to the
/// stop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Hold {
    #[default]
    Touch,
    Latch,
}

/// A controller PLAYING a lane's target live (automation-design §15a). It has the target while it
/// moves; once quiet, stopped it keeps what it left (if it moved since the stop), rolling in Latch
/// it keeps it to the stop, rolling in Touch the envelope has it back unless there is none.
#[derive(Clone, Debug)]
pub struct LiveControl {
    /// Armed in Touch, Latch or Write; false is captured and ignored.
    pub armed: bool,
    pub hold: Hold,
    /// The lane has an envelope the engine is playing.
    pub envelope_in_force: bool,
    pub target: Target,
    /// The controller's travel 0..1 into the lane's units, on the axis the lane is drawn on.
    pub value_range: ValueRange,
    // Audio thread only; carried across a reconcile.
    pub(crate) seen_stamp: u32,
    pub(crate) last_move_at: i64,
    pub(crate) moved: bool,
    pub(crate) moved_while_stopped: bool,
    pub(crate) latched: bool,
}

impl LiveControl {
    pub fn new(target: Target) -> Self {
        Self {
            armed: false,
            hold: Hold::Touch,
            envelope_in_force: false,
            target,
            value_range: ValueRange::linear(0.0, 1.0),
            seen_stamp: 0,
            last_move_at: 0,
            moved: false,
            moved_while_stopped: false,
            latched: false,
        }
    }
}

/// The incoming value of one controller a lane is bound to: written by whoever reads MIDI, read by
/// the audio thread and the write pass. A stamp rather than a flag, because "has it moved since I
/// looked" is the question, and a flag the reader clears loses a move between the read and the clear.
#[derive(Debug)]
pub struct CcInput {
    pub cc: i32,
    pub lane_id: Uuid,
    value: AtomicI32,
    stamp: AtomicU32,
}

impl CcInput {
    pub fn new(cc: i32, lane_id: Uuid) -> Self {
        Self {
            cc,
            lane_id,
            value: AtomicI32::new(-1),
            stamp: AtomicU32::new(0),
        }
    }
    /// -1 until the controller has spoken.
    pub fn value(&self) -> i32 {
        self.value.load(Ordering::Relaxed)
    }
    pub fn stamp(&self) -> u32 {
        self.stamp.load(Ordering::Acquire)
    }
    pub(crate) fn take(&self, value: i32) {
        self.value.store(value.clamp(0, 127), Ordering::Relaxed);
        self.stamp.fetch_add(1, Ordering::Release);
    }
    pub(crate) fn restore(&self, value: i32, stamp: u32) {
        self.value.store(value, Ordering::Relaxed);
        self.stamp.store(stamp, Ordering::Release);
    }
}

/// A lane written by a controller: its input, shared with the MIDI side, and its live control.
#[derive(Clone, Debug)]
pub struct CcCapture {
    pub input: Arc<CcInput>,
    pub live: LiveControl,
}

/// A send's automated level, pan or mute this block, read when the render snapshots the sends.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AutomatedSend {
    pub index: Option<usize>,
    pub gain: Option<f32>,
    pub pan: Option<f32>,
    pub mute: Option<bool>,
}

/// A controller an envelope drives this block: its value, and whether it differs from what was last
/// sent (a held envelope is silent on the wire).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AutomatedCc {
    pub number: i32,
    pub value: i32,
    pub changed: bool,
}

/// One SHOWN envelope lane, cached on the runtime track for the views.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AutomationLaneView {
    pub box_id: Uuid,
    /// 0 lets the app pick its default.
    pub height_px: i32,
    /// Drawn over the track's own lane rather than in one of its own.
    pub in_track: bool,
}

/// How many send and controller slots a binding list and its live controls need.
pub(crate) fn slot_counts<'a>(targets: impl Iterator<Item = &'a Target>) -> (usize, usize) {
    targets.fold((0, 0), |(s, c), t| {
        (s + t.is_send() as usize, c + t.is_cc() as usize)
    })
}
