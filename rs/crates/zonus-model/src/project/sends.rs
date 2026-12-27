//! Sends, track to track and track to a hardware output bus (`ProjectSends.cpp`, `SendObject.h`),
//! plus the cue-mix edits built on them and the project's logical bus layouts.

use std::collections::BTreeMap;

use zonus_box::{Object, Uuid, Value, uuid_from_str, uuid_to_string};

use super::{Project, TrackCaps};
use crate::bus_layout::{self, LogicalBus};
use crate::cue;
use crate::schema::key;

/// Which channels a send carries: `src_count` of the source's from `src_first`, onto the target's
/// from `dst_first`. All 0 is the default, channel for channel from the first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SendChannels {
    pub src_first: i32,
    pub src_count: i32,
    pub dst_first: i32,
}

/// Changes to a send's controls, with omitted values left as stored.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SendControls {
    pub gain: Option<f32>,
    pub pan: Option<f32>,
    pub muted: Option<bool>,
    pub phase_inverted: Option<bool>,
    pub tap: Option<i32>,
}

/// Every track's runtime send list, by track.
pub(crate) type SendLists = BTreeMap<Uuid, Vec<TrackSend>>;

/// A send as the runtime reads it off the box (C++ `engine::Track::Send`).
#[derive(Clone, Debug, PartialEq)]
pub struct TrackSend {
    pub target: Uuid,
    pub gain: f32,
    pub pan: f32,
    /// 0 post-fader, 1 pre-fader, 2 pre-FX.
    pub tap: i32,
    pub mute: bool,
    pub phase: bool,
    pub src_first: i32,
    pub src_count: i32,
    pub dst_first: i32,
}

/// One hardware send as a track's box holds it (C++ `Track::HwSend`, before its bus is resolved):
/// the output bus by name, and what a send carries.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackHwSend {
    pub bus: String,
    pub gain: f32,
    pub pan: f32,
    /// 0 post-fader, 1 pre-fader, 2 pre-FX.
    pub tap: i32,
    pub mute: bool,
    pub phase: bool,
    pub src_first: i32,
    pub src_count: i32,
    pub dst_first: i32,
}

/// A fresh send object with every key a send has, the mapping only when it is not the default.
/// The order is the one an edit keeps, and the undo fingerprint is sensitive to it.
/// `gain` and `pan` as values: a track's own send writes its float widened, a template the value it
/// carried.
pub(crate) fn make_send(
    target_key: &str,
    target: &str,
    gain: Value,
    pan: Value,
    tap: i32,
    flags: (bool, bool),
    ch: SendChannels,
) -> Value {
    let mut o = Object::new()
        .with(target_key, target)
        .with("gain", gain)
        .with("pan", pan)
        .with("tap", tap)
        .with("mute", flags.0)
        .with("phase", flags.1);
    if ch != SendChannels::default() {
        o = o
            .with("srcChannel", ch.src_first.max(0))
            .with("srcCount", ch.src_count.max(0))
            .with("dstChannel", ch.dst_first.max(0));
    }
    o.into()
}

/// C++ `sendAllowed`, on the boxes: no self send, no master and no VCA at either end.
pub(crate) fn send_allowed(src: &zonus_box::BoxData, dst: &zonus_box::BoxData) -> bool {
    let (s, d) = (TrackCaps::of(src), TrackCaps::of(dst));
    src.id() != dst.id() && !s.is_master() && !d.is_master() && !s.is_vca() && !d.is_vca()
}

/// Is there already a send to `target` carrying exactly these channels?
pub(crate) fn has_same(arr: &[Value], target_key: &str, target: &str, ch: SendChannels) -> bool {
    arr.iter().any(|v| {
        v.get(target_key).to_text() == target
            && v.get("srcChannel").to_int().max(0) == ch.src_first.max(0)
            && v.get("srcCount").to_int().max(0) == ch.src_count.max(0)
            && v.get("dstChannel").to_int().max(0) == ch.dst_first.max(0)
    })
}

fn read_send(v: &Value) -> TrackSend {
    let h = read_hw_send(v);
    TrackSend {
        target: uuid_from_str(&v.get("target").to_text()),
        // The legacy `pre` bool for projects from before `tap`.
        tap: if v.has_property("tap") {
            h.tap
        } else {
            i32::from(v.get("pre").to_bool())
        },
        gain: h.gain,
        pan: h.pan,
        mute: h.mute,
        phase: h.phase,
        src_first: h.src_first,
        src_count: h.src_count,
        dst_first: h.dst_first,
    }
}

/// A hardware send's keys, and what a track send shares with it (all but where it goes).
fn read_hw_send(v: &Value) -> TrackHwSend {
    TrackHwSend {
        bus: v.get("bus").to_text(),
        gain: v.get("gain").to_double() as f32,
        pan: v.get("pan").to_double() as f32,
        tap: v.get("tap").to_int(),
        mute: v.get("mute").to_bool(),
        phase: v.get("phase").to_bool(),
        src_first: v.get("srcChannel").to_int().max(0),
        src_count: v.get("srcCount").to_int().max(0),
        dst_first: v.get("dstChannel").to_int().max(0),
    }
}

impl Project {
    /// The track's sends as the runtime holds them: read as of the last commit (C++ reconciled them
    /// on the sync after it), without the ones naming no target. Indices into THIS list are what
    /// the cue functions report.
    pub fn sends(&self, track: Uuid) -> Vec<TrackSend> {
        let now = self.graph.sync_count();
        if let Some((at, all)) = self.sends_cache.borrow().as_ref()
            && *at == now
        {
            return all.get(&track).cloned().unwrap_or_default();
        }
        let all: SendLists = self
            .tracks()
            .into_iter()
            .map(|t| {
                let list = self
                    .graph
                    .get_box(t)
                    .map(|b| b.get(key::SENDS))
                    .unwrap_or_default();
                let sends = list
                    .as_array()
                    .unwrap_or(&[])
                    .iter()
                    .map(read_send)
                    .filter(|s| !s.target.is_nil())
                    .collect();
                (t, sends)
            })
            .collect();
        let out = all.get(&track).cloned().unwrap_or_default();
        *self.sends_cache.borrow_mut() = Some((now, all));
        out
    }

    fn send_array(&self, track: Uuid, array_key: &str) -> Vec<Value> {
        self.track_box(track)
            .and_then(|b| b.get(array_key).as_array().map(<[Value]>::to_vec))
            .unwrap_or_default()
    }

    /// Sets properties of the send at `index` in `array_key` as ONE set, writing a FRESH object back
    /// (an in-place edit would leave undo nothing to undo).
    fn set_send_props(
        &mut self,
        track: Uuid,
        array_key: &str,
        index: i32,
        values: &[(&str, Value)],
    ) {
        let mut arr = self.send_array(track, array_key);
        let Some(o) = usize::try_from(index)
            .ok()
            .and_then(|i| arr.get(i))
            .and_then(Value::as_object)
        else {
            return;
        };
        let fresh = values
            .iter()
            .fold(o.clone(), |o, (k, v)| o.with(*k, v.clone()));
        arr[index as usize] = fresh.into();
        self.graph.set(track, array_key, Value::from(arr));
    }

    fn remove_send_at(&mut self, track: Uuid, array_key: &str, index: i32) {
        let mut arr = self.send_array(track, array_key);
        if let Ok(i) = usize::try_from(index)
            && i < arr.len()
        {
            arr.remove(i);
            self.graph.set(track, array_key, Value::from(arr));
        }
    }

    fn set_channels(&mut self, track: Uuid, array_key: &str, index: i32, ch: SendChannels) {
        self.set_send_props(
            track,
            array_key,
            index,
            &[
                ("srcChannel", ch.src_first.max(0).into()),
                ("srcCount", ch.src_count.max(0).into()),
                ("dstChannel", ch.dst_first.max(0).into()),
            ],
        );
    }

    // --- track sends -----------------------------------------------------------------------------

    /// A send to `target`, one undo step. Refused (-1): a self send, the master or a VCA at either
    /// end, and the same target with the same channels again. Otherwise the new send's box index.
    pub fn add_send(
        &mut self,
        track: Uuid,
        target: Uuid,
        gain: f32,
        pre_fader: bool,
        pan: f32,
        ch: SendChannels,
    ) -> i32 {
        let (Some(src), Some(dst)) = (
            self.track_box(track),
            (!target.is_nil())
                .then(|| self.graph.get_box(target))
                .flatten(),
        ) else {
            return -1;
        };
        if !send_allowed(src, dst) {
            return -1;
        }
        let mut arr = self.send_array(track, key::SENDS);
        let target = uuid_to_string(target);
        if has_same(&arr, "target", &target, ch) {
            return -1;
        }
        arr.push(make_send(
            "target",
            &target,
            f64::from(gain).into(),
            f64::from(pan).into(),
            i32::from(pre_fader),
            (false, false),
            ch,
        ));
        let idx = arr.len() as i32 - 1;
        self.graph.set(track, key::SENDS, Value::from(arr));
        idx
    }

    /// Updates the controls of a track or hardware send in one graph edit.
    pub fn set_send_controls(
        &mut self,
        track: Uuid,
        index: i32,
        hardware: bool,
        controls: SendControls,
    ) {
        let changes: Vec<_> = [
            ("gain", controls.gain.map(|gain| f64::from(gain).into())),
            ("pan", controls.pan.map(|pan| f64::from(pan).into())),
            ("mute", controls.muted.map(Value::from)),
            ("phase", controls.phase_inverted.map(Value::from)),
            ("tap", controls.tap.map(Value::from)),
        ]
        .into_iter()
        .filter_map(|(key, value)| Some((key, value?)))
        .collect();
        if !changes.is_empty() {
            let array = if hardware { key::HW_SENDS } else { key::SENDS };
            self.set_send_props(track, array, index, &changes);
        }
    }

    /// The stored index of a track send, including any skipped legacy slots.
    pub fn track_send_index(
        &self,
        track: Uuid,
        target: Uuid,
        channels: SendChannels,
    ) -> Option<i32> {
        self.track_box(track)?
            .get(key::SENDS)
            .as_array()?
            .iter()
            .map(read_send)
            .position(|send| {
                send.target == target
                    && (send.src_first, send.src_count, send.dst_first)
                        == (channels.src_first, channels.src_count, channels.dst_first)
            })
            .and_then(|index| i32::try_from(index).ok())
    }

    pub fn remove_send(&mut self, track: Uuid, index: i32) {
        self.remove_send_at(track, key::SENDS, index);
    }

    pub fn set_send_gain(&mut self, track: Uuid, index: i32, gain: f32) {
        self.set_send_props(
            track,
            key::SENDS,
            index,
            &[("gain", f64::from(gain).into())],
        );
    }

    pub fn set_send_pan(&mut self, track: Uuid, index: i32, pan: f32) {
        self.set_send_props(track, key::SENDS, index, &[("pan", f64::from(pan).into())]);
    }

    /// 0 post-fader, 1 pre-fader, 2 pre-FX.
    pub fn set_send_tap(&mut self, track: Uuid, index: i32, tap: i32) {
        self.set_send_props(track, key::SENDS, index, &[("tap", tap.into())]);
    }

    pub fn set_send_mute(&mut self, track: Uuid, index: i32, mute: bool) {
        self.set_send_props(track, key::SENDS, index, &[("mute", mute.into())]);
    }

    pub fn set_send_phase(&mut self, track: Uuid, index: i32, phase: bool) {
        self.set_send_props(track, key::SENDS, index, &[("phase", phase.into())]);
    }

    /// Which channels a send carries, one undo step.
    pub fn set_send_channels(&mut self, track: Uuid, index: i32, ch: SendChannels) {
        self.set_channels(track, key::SENDS, index, ch);
    }

    // --- the cue mix -----------------------------------------------------------------------------

    /// Sets the tap of every send into `bus`, one undo step; returns how many moved (a send already
    /// on that tap is left alone, so re-running it adds no history).
    pub fn set_send_taps_into(&mut self, bus: Uuid, tap: i32) -> i32 {
        let moving: Vec<cue::Feed> = cue::feeds_into(self, bus)
            .into_iter()
            .filter(|f| self.sends(f.source)[f.send_index as usize].tap != tap)
            .collect();
        if moving.is_empty() {
            return 0;
        }
        self.graph.begin_transaction();
        for f in &moving {
            self.set_send_tap(f.source, f.send_index, tap);
        }
        self.graph.commit_transaction();
        moving.len() as i32
    }

    /// Whether the track is a term of the main mix: its master send on and nothing but the master
    /// (or no track at all) as its parent, as the renderer decides it.
    pub fn feeds_main_mix_directly(&self, track: Uuid) -> bool {
        let Some(b) = self.track_box(track) else {
            return false;
        };
        let caps = TrackCaps::of(b);
        if caps.is_master() || caps.is_vca() {
            return false;
        }
        let master_send = !b.has(key::MASTER_SEND) || b.get(key::MASTER_SEND).to_bool();
        if !master_send {
            return false;
        }
        let parent = self.parent_of(track);
        parent.is_nil()
            || self
                .track_box(parent)
                .is_none_or(|pb| TrackCaps::of(pb).is_master())
    }

    /// Makes the sends into `bus` reproduce the main mix: each top-level term's own gain and pan,
    /// creating the send (pre-fader) where there is none, one undo step. Returns how many sends.
    pub fn copy_main_mix_into_sends(&mut self, bus: Uuid) -> i32 {
        if self.track_box(bus).is_none() {
            return 0;
        }
        let work: Vec<(Uuid, i32, f32, f32)> = self
            .tracks()
            .into_iter()
            .filter(|&t| {
                t != bus && self.feeds_main_mix_directly(t) && !cue::would_feed_back(self, t, bus)
            })
            .map(|t| {
                (
                    t,
                    cue::send_index_into(self, t, bus),
                    self.track_gain(t),
                    self.track_pan(t),
                )
            })
            .collect();
        if work.is_empty() {
            return 0;
        }
        self.graph.begin_transaction();
        for &(t, index, gain, pan) in &work {
            if index < 0 {
                self.add_send(t, bus, gain, true, pan, SendChannels::default());
            } else {
                self.set_send_gain(t, index, gain);
                self.set_send_pan(t, index, pan);
            }
        }
        self.graph.commit_transaction();
        work.len() as i32
    }

    // --- hardware output sends -------------------------------------------------------------------

    /// A send to a hardware output bus, by name; refused (-1) for an empty name, the master (it IS
    /// the output), a VCA and the same bus with the same channels again.
    pub fn add_hw_send(
        &mut self,
        track: Uuid,
        bus: &str,
        gain: f32,
        pre_fader: bool,
        pan: f32,
        ch: SendChannels,
    ) -> i32 {
        let Some(caps) = self.track_box(track).map(TrackCaps::of) else {
            return -1;
        };
        if bus.is_empty() || caps.is_master() || caps.is_vca() {
            return -1;
        }
        let mut arr = self.send_array(track, key::HW_SENDS);
        if has_same(&arr, "bus", bus, ch) {
            return -1;
        }
        arr.push(make_send(
            "bus",
            bus,
            f64::from(gain).into(),
            f64::from(pan).into(),
            i32::from(pre_fader),
            (false, false),
            ch,
        ));
        let idx = arr.len() as i32 - 1;
        self.graph.set(track, key::HW_SENDS, Value::from(arr));
        idx
    }

    /// The track's hardware sends, in the order `set_hw_send_*` and `remove_hw_send` index (C++
    /// `Track::getHwSends`, before the busses are resolved to channels).
    pub fn hw_sends(&self, track: Uuid) -> Vec<TrackHwSend> {
        self.send_array(track, key::HW_SENDS)
            .iter()
            .map(read_hw_send)
            .collect()
    }

    /// The output busses the track's hardware sends name, in order (an index here is the one
    /// `remove_hw_send` takes).
    pub fn hw_send_buses(&self, track: Uuid) -> Vec<String> {
        self.send_array(track, key::HW_SENDS)
            .iter()
            .map(|v| v.get("bus").to_text())
            .collect()
    }

    pub fn remove_hw_send(&mut self, track: Uuid, index: i32) {
        self.remove_send_at(track, key::HW_SENDS, index);
    }

    pub fn set_hw_send_channels(&mut self, track: Uuid, index: i32, ch: SendChannels) {
        self.set_channels(track, key::HW_SENDS, index, ch);
    }

    pub fn set_hw_send_gain(&mut self, track: Uuid, index: i32, gain: f32) {
        self.set_send_props(
            track,
            key::HW_SENDS,
            index,
            &[("gain", f64::from(gain).into())],
        );
    }

    pub fn set_hw_send_pan(&mut self, track: Uuid, index: i32, pan: f32) {
        self.set_send_props(
            track,
            key::HW_SENDS,
            index,
            &[("pan", f64::from(pan).into())],
        );
    }

    pub fn set_hw_send_tap(&mut self, track: Uuid, index: i32, tap: i32) {
        self.set_send_props(track, key::HW_SENDS, index, &[("tap", tap.into())]);
    }

    pub fn set_hw_send_mute(&mut self, track: Uuid, index: i32, mute: bool) {
        self.set_send_props(track, key::HW_SENDS, index, &[("mute", mute.into())]);
    }

    pub fn set_hw_send_phase(&mut self, track: Uuid, index: i32, phase: bool) {
        self.set_send_props(track, key::HW_SENDS, index, &[("phase", phase.into())]);
    }

    // --- the logical bus layouts -----------------------------------------------------------------

    pub fn input_bus_layout(&self) -> Vec<LogicalBus> {
        bus_layout::bus_layout_from_value(&self.root_value(key::INPUT_BUS_LAYOUT))
    }

    pub fn output_bus_layout(&self) -> Vec<LogicalBus> {
        bus_layout::bus_layout_from_value(&self.root_value(key::OUTPUT_BUS_LAYOUT))
    }

    /// The machine's bus set, carried so another machine can offer to bind it: a VIEW property,
    /// written before every save, which must not make the save an undo step.
    pub fn set_input_bus_layout(&mut self, busses: &[LogicalBus]) {
        if self.root_box().is_some() {
            let root = self.root;
            self.graph.set_view_property(
                root,
                key::INPUT_BUS_LAYOUT,
                bus_layout::bus_layout_to_value(busses),
            );
        }
    }

    pub fn set_output_bus_layout(&mut self, busses: &[LogicalBus]) {
        if self.root_box().is_some() {
            let root = self.root;
            self.graph.set_view_property(
                root,
                key::OUTPUT_BUS_LAYOUT,
                bus_layout::bus_layout_to_value(busses),
            );
        }
    }

    // --- this machine's bus bindings -------------------------------------------------------------

    /// Where this machine's bus names are (C++ `Project::setAudioSettings`): the app's, from its
    /// settings, and never saved. Rebuild the runtime after, as C++ re-resolved every track's input
    /// and hardware sends (`refreshInputRouting`).
    pub fn set_bus_bindings(&mut self, bindings: crate::bus_bindings::BusBindings) {
        self.bus_bindings = Some(bindings);
    }

    /// The bindings; nothing bound until the app sets them.
    pub fn bus_bindings(&self) -> &crate::bus_bindings::BusBindings {
        static NONE: crate::bus_bindings::BusBindings = crate::bus_bindings::BusBindings {
            inputs: Vec::new(),
            outputs: Vec::new(),
        };
        self.bus_bindings.as_ref().unwrap_or(&NONE)
    }

    /// Whether the app has told the project its busses (C++: an `AudioSettings` was set), so a
    /// missing one is worth saying.
    pub fn has_bus_bindings(&self) -> bool {
        self.bus_bindings.is_some()
    }
}
