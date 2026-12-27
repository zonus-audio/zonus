//! Automation lanes, graph side (`ProjectAutomation.cpp`): a lane is a child of the box it
//! automates, found again by scanning rather than by a back-reference; what may be automated, with
//! a reason when not; and the points, through one funnel that clamps them to the target's range and
//! keeps a switch a switch. A device parameter's axis and value are the running device's, asked
//! through `DeviceRuntime`; a fader's axis is the application's (`set_fader_range`). Write passes
//! and handing curves to the engine are the runtime's (P2).

use zonus_box::{Object, Uuid, Value};

use super::{Project, TrackCaps};
use crate::automation_curve::{
    self, AutomationCurve, AutomationPoint, HOLD, MAX_TENSION, ValueRange,
};
use crate::automation_target as target;
use crate::schema::{self, key, types};

impl Project {
    fn points_to_value(&self, points: &[AutomationPoint]) -> Value {
        let tc = self.time_conv();
        points
            .iter()
            .map(|p| {
                let mut o = Object::new()
                    .with("posSec", tc.to_seconds(p.pos))
                    .with("value", p.value);
                if p.curve != automation_curve::LINEAR {
                    o = o.with("curve", p.curve);
                }
                if p.tension != 0.0 {
                    o = o.with("tension", p.tension);
                }
                o.into()
            })
            .collect()
    }

    /// A lane's points as stored (C++ `readAutomationPoints`), not yet canonical.
    fn read_points(&self, lane: Uuid) -> Vec<AutomationPoint> {
        let tc = self.time_conv();
        let get = |v: &Value, k: &str| v.as_object().and_then(|o| o.get(k)).cloned();
        self.graph
            .get_box(lane)
            .map(|b| b.get(key::AUTO_POINTS))
            .and_then(|v| v.as_array().map(<[Value]>::to_vec))
            .unwrap_or_default()
            .iter()
            .map(|v| AutomationPoint {
                pos: tc.to_samples(get(v, "posSec").map_or(0.0, |x| x.to_double())),
                value: get(v, "value").map_or(0.0, |x| x.to_double()),
                curve: get(v, "curve").map_or(automation_curve::LINEAR, |x| x.to_int()),
                tension: get(v, "tension").map_or(0.0, |x| x.to_double()),
            })
            .collect()
    }

    pub(super) fn is_lane(&self, lane: Uuid) -> bool {
        self.graph
            .get_box(lane)
            .is_some_and(|b| b.box_type() == types::AUTOMATION)
    }

    /// The application's fader axis (C++ `setFaderRange`): how a fader is scaled is the UI's fact.
    /// `None`, as headless, means a gain lane is not clamped.
    pub fn set_fader_range(&mut self, range: Option<ValueRange>) {
        self.fader_range = range;
    }

    // --- finding lanes ---------------------------------------------------------------------------

    pub fn automation_lanes(&self, owner: Uuid) -> Vec<Uuid> {
        self.graph
            .get_box(owner)
            .map(schema::automation_lanes)
            .unwrap_or_default()
    }

    pub fn find_automation_lane(&self, owner: Uuid, auto_key: &str) -> Uuid {
        self.automation_lanes(owner)
            .into_iter()
            .find(|l| {
                self.graph
                    .get_box(*l)
                    .is_some_and(|b| b.get(key::AUTO_KEY).to_text() == auto_key)
            })
            .unwrap_or(Uuid::nil())
    }

    /// Every lane under a track: its own, its trees', and its devices'.
    pub fn track_automation_lanes(&self, track: Uuid) -> Vec<Uuid> {
        let Some(tb) = self
            .graph
            .get_box(track)
            .filter(|b| b.box_type() == types::TRACK)
        else {
            return Vec::new();
        };
        let mut out = schema::automation_lanes(tb);
        for tree in schema::child_ids(tb, key::FX_TREES) {
            if let Some(t) = self.graph.get_box(tree) {
                out.extend(schema::automation_lanes(t));
                for d in schema::child_ids(t, key::FX) {
                    out.extend(self.automation_lanes(d));
                }
            }
        }
        out
    }

    /// The box a lane hangs under, by scanning the three kinds that can own one.
    pub fn automation_owner_of(&self, lane: Uuid) -> Uuid {
        if lane.is_nil() {
            return Uuid::nil();
        }
        [types::TRACK, types::FX_TREE, types::DEVICE]
            .into_iter()
            .flat_map(|t| self.graph.boxes_of_type(t))
            .find(|b| schema::automation_lanes(b).contains(&lane))
            .map_or(Uuid::nil(), |b| b.id())
    }

    /// The track a lane belongs to, wherever under it the lane hangs.
    pub fn automation_owner_of_track(&self, lane: Uuid) -> Uuid {
        self.tracks()
            .into_iter()
            .find(|t| self.track_automation_lanes(*t).contains(&lane))
            .unwrap_or(Uuid::nil())
    }

    pub fn automation_key(&self, lane: Uuid) -> String {
        self.graph
            .get_box(lane)
            .filter(|b| b.box_type() == types::AUTOMATION)
            .map(|b| b.get(key::AUTO_KEY).to_text())
            .unwrap_or_default()
    }

    // --- what may be automated -------------------------------------------------------------------

    /// Whether `auto_key` on `owner` can carry a lane, and why not.
    pub fn can_automate(&self, owner: Uuid, auto_key: &str) -> Result<(), String> {
        let refuse = |why: &str| Err(why.to_string());
        let Some(b) = self.graph.get_box(owner) else {
            return refuse("That is not part of this project");
        };
        if auto_key.is_empty() {
            return refuse("An automation lane needs a parameter");
        }
        if auto_key == key::TREE_ENABLED || auto_key == key::BYPASS {
            return refuse(
                "A bypass switch cannot be automated \u{2014} automate its level instead",
            );
        }
        match b.box_type() {
            t if t == types::TRACK => {
                if target::is_cc(auto_key) {
                    return if target::parse_cc(auto_key) >= 0 {
                        Ok(())
                    } else {
                        refuse("That is not a controller number")
                    };
                }
                if auto_key == key::GAIN || auto_key == key::MUTED {
                    return Ok(());
                }
                if target::is_send(auto_key) {
                    let Some((dest, _)) = target::parse_send(auto_key) else {
                        return refuse("That is not a send");
                    };
                    if self.track_box(owner).is_none() {
                        return refuse("That track is not loaded");
                    }
                    return if self.sends(owner).iter().any(|s| s.target == dest) {
                        Ok(())
                    } else {
                        refuse("That send is not on this track")
                    };
                }
                if auto_key == key::PAN || auto_key == key::WIDTH {
                    let Some(caps) = self.track_box(owner).map(TrackCaps::of) else {
                        return refuse("That track is not loaded");
                    };
                    if !caps.allows_pan() {
                        return refuse(if caps.is_vca() {
                            "A VCA carries no audio to pan"
                        } else {
                            "The master bus has no pan"
                        });
                    }
                    return Ok(());
                }
                refuse("That track control cannot be automated")
            }
            t if t == types::FX_TREE => {
                if auto_key == key::WET {
                    Ok(())
                } else {
                    refuse("That FX tree control cannot be automated")
                }
            }
            t if t == types::DEVICE => {
                if auto_key == key::MIX || target::is_device_param(auto_key) {
                    Ok(())
                } else {
                    refuse("That device control cannot be automated")
                }
            }
            _ => refuse("Only a track, an FX tree or a device can carry automation"),
        }
    }

    // --- creating and removing a lane ------------------------------------------------------------

    /// A lane, seeded with ONE point at the value the control holds now (none when there is no value
    /// to know); one undo step. The same lane again when asked twice; nil when refused.
    pub fn add_automation_lane(&mut self, owner: Uuid, auto_key: &str) -> Uuid {
        if self.can_automate(owner, auto_key).is_err() {
            return Uuid::nil();
        }
        let existing = self.find_automation_lane(owner, auto_key);
        if !existing.is_nil() {
            return existing;
        }
        let live = self.live_automation_value(owner, auto_key);
        let on_box = self
            .graph
            .get_box(owner)
            .and_then(|b| b.get_ref(auto_key).cloned());
        self.graph.begin_transaction();
        let lane = schema::add_automation_lane_raw(&mut self.graph, owner, auto_key);
        if let Some(seed) = live.or_else(|| on_box.map(|v| v.to_double())) {
            let v = self.points_to_value(&[AutomationPoint::new(0, seed)]);
            self.graph.set(lane, key::AUTO_POINTS, v);
        }
        self.graph.commit_transaction();
        lane
    }

    /// Unlinks and deletes a lane, one undo step.
    pub fn remove_automation_lane(&mut self, lane: Uuid) -> bool {
        if !self.is_lane(lane) {
            return false;
        }
        let owner = self.automation_owner_of(lane);
        if !self.graph.contains(owner) {
            return false;
        }
        self.graph.begin_transaction();
        schema::remove_child(&mut self.graph, owner, key::AUTOMATION, lane);
        self.graph.delete_box(lane);
        self.graph.commit_transaction();
        true
    }

    /// Hangs a device's lane under another device, driving `auto_key` there, its points' values
    /// passed through `value`; no transaction of its own. For a device put in another's place.
    pub fn carry_automation_lane(
        &mut self,
        lane: Uuid,
        to: Uuid,
        auto_key: &str,
        value: impl Fn(f64) -> f64,
    ) {
        let owner = self.automation_owner_of(lane);
        if owner.is_nil() || !self.graph.contains(to) {
            return;
        }
        let mut points = self.read_points(lane);
        for p in &mut points {
            p.value = value(p.value);
        }
        let points = self.points_to_value(&points);
        schema::remove_child(&mut self.graph, owner, key::AUTOMATION, lane);
        self.graph.set(lane, key::AUTO_KEY, auto_key);
        self.graph.set(lane, key::AUTO_POINTS, points);
        schema::append_child(&mut self.graph, to, key::AUTOMATION, lane);
    }

    // --- the points ------------------------------------------------------------------------------

    /// The lane's points, canonical: sorted, the last of several at one position kept.
    pub fn automation_points(&self, lane: Uuid) -> Vec<AutomationPoint> {
        if !self.is_lane(lane) {
            return Vec::new();
        }
        automation_curve::canonical(self.read_points(lane))
    }

    /// The funnel every edit goes through: clamped to the target's range, a switch's points rounded
    /// to its two values and held, canonical, one undo step.
    pub fn set_automation_points(&mut self, lane: Uuid, mut points: Vec<AutomationPoint>) {
        if !self.is_lane(lane) {
            return;
        }
        let owner = self.automation_owner_of(lane);
        let k = self.automation_key(lane);
        let (lo, hi, clamp) = match self
            .automation_value_range(owner, &k)
            .or_else(|| self.automation_range(owner, &k))
        {
            Some((lo, hi)) => (lo, hi, true),
            None => (0.0, 0.0, false),
        };
        if clamp {
            for p in &mut points {
                p.value = jlimit(lo, hi, p.value);
            }
        }
        if self.is_automation_target_boolean(owner, &k) {
            let mid = (lo + hi) * 0.5;
            for p in &mut points {
                p.value = if p.value >= mid { hi } else { lo };
                p.curve = HOLD;
                p.tension = 0.0;
            }
        }
        let v = self.points_to_value(&automation_curve::canonical(points));
        self.graph.begin_transaction();
        self.graph.set(lane, key::AUTO_POINTS, v);
        self.graph.commit_transaction();
    }

    /// A point at an occupied position replaces it.
    pub fn add_automation_point(
        &mut self,
        lane: Uuid,
        pos: i64,
        value: f64,
        curve: i32,
        tension: f64,
    ) {
        let mut points = self.automation_points(lane);
        points.push(AutomationPoint {
            pos,
            value,
            curve,
            tension,
        });
        self.set_automation_points(lane, points);
    }

    /// The point keeps its own shape.
    pub fn move_automation_point(&mut self, lane: Uuid, index: i32, pos: i64, value: f64) {
        let mut points = self.automation_points(lane);
        let Some(p) = usize::try_from(index).ok().and_then(|i| points.get_mut(i)) else {
            return;
        };
        p.pos = pos;
        p.value = value;
        self.set_automation_points(lane, points);
    }

    /// A group drag, one undo step.
    pub fn move_automation_points(
        &mut self,
        lane: Uuid,
        indices: &[i32],
        delta_pos: i64,
        delta_value: f64,
    ) {
        let mut points = self.automation_points(lane);
        for &i in indices {
            if let Some(p) = usize::try_from(i).ok().and_then(|i| points.get_mut(i)) {
                p.pos = (p.pos + delta_pos).max(0);
                p.value += delta_value;
            }
        }
        self.set_automation_points(lane, points);
    }

    /// Back to front over the sorted indices, as C++ (a repeated index removes the next point too).
    pub fn remove_automation_points(&mut self, lane: Uuid, indices: &[i32]) {
        let mut points = self.automation_points(lane);
        let mut sorted = indices.to_vec();
        sorted.sort_unstable();
        for &i in sorted.iter().rev() {
            if let Ok(i) = usize::try_from(i)
                && i < points.len()
            {
                points.remove(i);
            }
        }
        self.set_automation_points(lane, points);
    }

    pub fn remove_automation_point(&mut self, lane: Uuid, index: i32) {
        self.remove_automation_points(lane, &[index]);
    }

    pub fn set_automation_point_curve(&mut self, lane: Uuid, index: i32, curve: i32, tension: f64) {
        let mut points = self.automation_points(lane);
        let Some(p) = usize::try_from(index).ok().and_then(|i| points.get_mut(i)) else {
            return;
        };
        p.curve = curve;
        p.tension = jlimit(-MAX_TENSION, MAX_TENSION, tension);
        self.set_automation_points(lane, points);
    }

    // --- ranges and live values ------------------------------------------------------------------

    /// The device parameter a key names on a device box, through the running device.
    fn device_param_axis(&self, owner: Uuid, auto_key: &str) -> Option<super::ParamAxis> {
        let id = auto_key.strip_prefix(key::PARAM_PREFIX)?;
        let b = self
            .graph
            .get_box(owner)
            .filter(|b| b.box_type() == types::DEVICE)?;
        self.device_runtime.as_ref()?.param_axis(b, id)
    }

    /// The plain range a lane is clamped to; `None` for a fader (the application's) and for anything
    /// with no stated range.
    pub fn automation_range(&self, owner: Uuid, auto_key: &str) -> Option<(f64, f64)> {
        self.graph.get_box(owner)?;
        match auto_key {
            k if k == key::GAIN => return None,
            k if k == key::PAN => return Some((-1.0, 1.0)),
            k if k == key::WIDTH => return Some((0.0, 2.0)),
            k if k == key::WET || k == key::MIX || k == key::MUTED => return Some((0.0, 1.0)),
            _ => {}
        }
        if target::is_cc(auto_key) && target::parse_cc(auto_key) >= 0 {
            return Some((0.0, 127.0));
        }
        if let Some((_, field)) = target::parse_send(auto_key) {
            return Some(if field == target::PAN_FIELD {
                (-1.0, 1.0)
            } else {
                (0.0, 1.0)
            });
        }
        self.device_param_axis(owner, auto_key)
            .map(|a| (a.start, a.end))
    }

    /// The axis a lane's values live on, when it has one: a fader's, or a device parameter's own.
    pub fn automation_value_range(&self, owner: Uuid, auto_key: &str) -> Option<(f64, f64)> {
        self.graph.get_box(owner)?;
        self.automation_axis(owner, auto_key)
            .map(|a| (a.start, a.end))
    }

    /// That axis whole, its taper included (`getAutomationValueRange`): what a curve interpolates
    /// on and a lane draws on.
    pub fn automation_axis(&self, owner: Uuid, auto_key: &str) -> Option<ValueRange> {
        self.graph.get_box(owner)?;
        if auto_key == key::GAIN {
            return self.fader_range;
        }
        self.device_param_axis(owner, auto_key).map(|a| ValueRange {
            start: a.start,
            end: a.end,
            skew: a.skew,
            symmetric_skew: a.symmetric,
        })
    }

    /// The lane's curve on the axes the engine plays it on (`getAutomationCurve` and
    /// `configureAutomationCurve`), so a lane draws the curve that is heard. Empty for no lane.
    pub fn automation_curve(&self, lane: Uuid) -> AutomationCurve {
        let mut c = AutomationCurve::new(self.automation_points(lane));
        if !self.is_lane(lane) {
            return c;
        }
        let owner = self.automation_owner_of(lane);
        c.set_value_range(self.automation_axis(owner, &self.automation_key(lane)));
        c.set_time_domain(&self.tempo_map(), self.time_conv().rate());
        c
    }

    /// A switch: a track's mute, a send's mute, a device parameter that is one.
    pub fn is_automation_target_boolean(&self, owner: Uuid, auto_key: &str) -> bool {
        if self.graph.get_box(owner).is_none() {
            return false;
        }
        if auto_key == key::MUTED {
            return true;
        }
        if let Some((_, field)) = target::parse_send(auto_key) {
            return field == target::MUTE_FIELD;
        }
        self.device_param_axis(owner, auto_key)
            .is_some_and(|a| a.switch)
    }

    /// The value a control holds right now: a track's own control, a running device's parameter,
    /// else what the box holds.
    pub fn live_automation_value(&self, owner: Uuid, auto_key: &str) -> Option<f64> {
        if self.track_box(owner).is_some() {
            match auto_key {
                k if k == key::GAIN => return Some(f64::from(self.track_gain(owner))),
                k if k == key::PAN => return Some(f64::from(self.track_pan(owner))),
                k if k == key::WIDTH => return Some(f64::from(self.track_width(owner))),
                k if k == key::MUTED => {
                    let muted = self
                        .graph
                        .get_box(owner)
                        .is_some_and(|b| b.get(key::MUTED).to_bool());
                    return Some(if muted { 1.0 } else { 0.0 });
                }
                _ => {}
            }
        }
        if let Some(id) = auto_key.strip_prefix(key::PARAM_PREFIX)
            && let (Some(rt), Some(b)) = (self.device_runtime.as_ref(), self.graph.get_box(owner))
            && let Some(v) = rt.param_value(b, id)
        {
            return Some(v);
        }
        self.graph
            .get_box(owner)
            .and_then(|b| b.get_ref(auto_key))
            .map(Value::to_double)
    }
}

fn jlimit(lo: f64, hi: f64, v: f64) -> f64 {
    if v < lo {
        lo
    } else if hi < v {
        hi
    } else {
        v
    }
}
