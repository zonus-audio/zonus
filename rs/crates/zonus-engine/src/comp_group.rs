//! A runtime comp region (the C++ `engine/CompGroup.h`): take LANES over one timeline region, and
//! one or more comps (A/B/C) choosing which lane is heard over each part.
//!
//! A lane holds non-overlapping clips. With an empty comp map the whole region plays the active
//! lane; otherwise each segment renders its lane's clips clamped to it, with a crossfade at every
//! boundary between DIFFERENT lanes (a same-lane splice is seamless already). The pure map edits
//! are the model's (`comp_map`, `timeline::segments_for_region`), re-exported here.

use zonus_box::Uuid;
use zonus_model::timeline::{Comp, CompSegment, DEFAULT_COMP_XFADE_MS, FadeCurve};

pub use zonus_model::comp_map::{
    move_splice, overlay_segment, reindex_lanes_after_removal, segment_range_at,
    used_ranges_for_lane,
};
pub use zonus_model::timeline::segments_for_region;

use crate::audio_clip::{AudioClip, fade_gain};
use crate::buffer::AudioBuffer;
use crate::types::SampleCount;

/// A take row: its clips, non-overlapping in time.
pub type Lane = Vec<AudioClip>;

pub struct CompGroup {
    /// The shape of every internal boundary crossfade (a project setting pushed on reconcile).
    xfade_curve: FadeCurve,
    region_start: SampleCount,
    region_length: SampleCount,
    /// Edge fades and a gain on the summed result, like a clip's.
    fade_in_len: SampleCount,
    fade_out_len: SampleCount,
    fade_in_curve: FadeCurve,
    fade_out_curve: FadeCurve,
    gain: f32,
    /// The result gain a drag is setting (NaN for none), until the next build.
    pub(crate) gain_live: std::sync::Arc<crate::atomic::AtomicF32>,
    colour_argb: u32,
    muted: bool,
    /// The take folder open in the UI (view only).
    expanded: bool,
    /// Per-comp take-row height in px; 0 inherits the app default (view only).
    take_row_h: i32,
    /// Transient lane audition, lanes 0..63; not saved.
    solo_mask: u64,
    box_id: Uuid,
    lanes: Vec<Lane>,
    /// Always at least one; `active_comp()` clamps the index.
    comps: Vec<Comp>,
    active_comp: i32,
    active_lane: i32,
}

impl Default for CompGroup {
    fn default() -> Self {
        Self {
            xfade_curve: FadeCurve::EqualPower,
            region_start: 0,
            region_length: 0,
            fade_in_len: 0,
            fade_out_len: 0,
            fade_in_curve: FadeCurve::EqualPower,
            fade_out_curve: FadeCurve::EqualPower,
            gain: 1.0,
            gain_live: std::sync::Arc::new(crate::atomic::AtomicF32::new(f32::NAN)),
            colour_argb: 0,
            muted: false,
            expanded: false,
            take_row_h: 0,
            solo_mask: 0,
            box_id: Uuid::nil(),
            lanes: Vec::new(),
            comps: vec![Comp::default()],
            active_comp: 0,
            active_lane: 0,
        }
    }
}

/// A length in ms as samples; zero stays zero (a deliberate hard cut is not rounded up).
pub fn xfade_samples(ms: f64, sample_rate: f64) -> SampleCount {
    if ms <= 0.0 {
        return 0;
    }
    (ms * 0.001 * sample_rate.max(1.0)).max(1.0) as SampleCount
}

/// The crossfade a new comp gets: 10 ms, long enough to swallow a full-scale step between takes,
/// short enough not to smear a transient on the boundary into a double attack.
pub fn default_xfade(sample_rate: f64) -> SampleCount {
    xfade_samples(DEFAULT_COMP_XFADE_MS, sample_rate)
}

fn bit(lane: i32) -> Option<u64> {
    (0..64).contains(&lane).then(|| 1u64 << lane)
}

/// Every clip of `lane`, each clamped to `clamp_from .. clamp_to`; the fade region is the comp
/// window, so takes fade at the VISIBLE edge rather than their clip edge.
#[allow(clippy::too_many_arguments)]
fn render_lane(
    lanes: &mut [Lane],
    lane: i32,
    dest: &mut AudioBuffer,
    start: SampleCount,
    n: usize,
    clamp_from: SampleCount,
    clamp_to: SampleCount,
    region: (SampleCount, SampleCount),
) {
    let Some(clips) = usize::try_from(lane).ok().and_then(|l| lanes.get_mut(l)) else {
        return;
    };
    for c in clips {
        c.render_range(dest, start, n, clamp_from, clamp_to, region.0, region.1);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_lane_fade(
    lanes: &mut [Lane],
    lane: i32,
    dest: &mut AudioBuffer,
    start: SampleCount,
    n: usize,
    fade_from: SampleCount,
    fade_to: SampleCount,
    fade_in: bool,
    curve: FadeCurve,
) {
    let Some(clips) = usize::try_from(lane).ok().and_then(|l| lanes.get_mut(l)) else {
        return;
    };
    for c in clips {
        c.render_fade(dest, start, n, fade_from, fade_to, fade_in, curve);
    }
}

impl CompGroup {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_xfade_curve(&mut self, c: FadeCurve) {
        self.xfade_curve = c;
    }
    pub fn xfade_curve(&self) -> FadeCurve {
        self.xfade_curve
    }
    pub fn set_region(&mut self, start: SampleCount, length: SampleCount) {
        (self.region_start, self.region_length) = (start, length);
    }
    pub fn region_start(&self) -> SampleCount {
        self.region_start
    }
    pub fn region_length(&self) -> SampleCount {
        self.region_length
    }
    pub fn set_box_id(&mut self, id: Uuid) {
        self.box_id = id;
    }
    pub fn box_id(&self) -> Uuid {
        self.box_id
    }

    /// A new lane seeded with one clip (loop recording: one lane per pass).
    pub fn add_lane(&mut self, first: Option<AudioClip>) {
        self.lanes.push(first.into_iter().collect());
    }
    /// A clip into an existing lane (a drop into free space).
    pub fn add_clip_to_lane(&mut self, lane: i32, clip: AudioClip) {
        if let Some(l) = usize::try_from(lane)
            .ok()
            .and_then(|l| self.lanes.get_mut(l))
        {
            l.push(clip);
        }
    }
    /// At least `n` lanes, appending empty rows.
    pub fn ensure_lanes(&mut self, n: i32) {
        while (self.lanes.len() as i32) < n {
            self.lanes.push(Vec::new());
        }
    }
    /// Every clip out of every lane, the lanes cleared: a reconcile rebuild.
    pub fn take_all_clips(&mut self) -> Vec<AudioClip> {
        std::mem::take(&mut self.lanes)
            .into_iter()
            .flatten()
            .collect()
    }
    pub fn num_lanes(&self) -> i32 {
        self.lanes.len() as i32
    }
    pub fn lanes(&self) -> &[Lane] {
        &self.lanes
    }
    pub fn lanes_mut(&mut self) -> &mut [Lane] {
        &mut self.lanes
    }
    /// A lane, or an empty one when out of range.
    pub fn lane(&self, i: i32) -> &[AudioClip] {
        usize::try_from(i)
            .ok()
            .and_then(|l| self.lanes.get(l))
            .map_or(&[], |l| &l[..])
    }
    pub fn set_active_lane(&mut self, i: i32) {
        self.active_lane = i;
    }
    pub fn active_lane(&self) -> i32 {
        self.active_lane
    }

    pub fn num_comps(&self) -> i32 {
        self.comps.len() as i32
    }
    /// The active comp's index, clamped (`jlimit`, so an empty list cannot happen to read -1).
    pub fn active_comp(&self) -> i32 {
        self.active_comp
            .clamp(0, (self.comps.len() as i32 - 1).max(0))
    }
    pub fn set_active_comp(&mut self, i: i32) {
        self.active_comp = i.clamp(0, (self.comps.len() as i32 - 1).max(0));
    }
    pub fn comps(&self) -> &[Comp] {
        &self.comps
    }
    fn valid_comp(&self, i: i32) -> bool {
        (0..self.comps.len() as i32).contains(&i)
    }
    pub fn comp_name(&self, i: i32) -> &str {
        if self.valid_comp(i) {
            &self.comps[i as usize].name
        } else {
            ""
        }
    }
    pub fn set_comp_name(&mut self, i: i32, n: impl Into<String>) {
        if self.valid_comp(i) {
            self.comps[i as usize].name = n.into();
        }
    }
    /// Replace every comp (load, undo reconcile); always keeps one.
    pub fn set_comps(&mut self, comps: Vec<Comp>, active: i32) {
        self.comps = comps;
        if self.comps.is_empty() {
            self.comps.push(Comp::default());
        }
        self.set_active_comp(active);
    }
    /// Append a comp and make it active; its index.
    pub fn add_comp(
        &mut self,
        name: impl Into<String>,
        segments: Vec<CompSegment>,
        xfade: SampleCount,
    ) -> i32 {
        self.comps.push(Comp {
            name: name.into(),
            segments,
            xfade: xfade.max(0),
        });
        self.active_comp = self.comps.len() as i32 - 1;
        self.active_comp
    }
    /// Copy comp `i` (or the active one) under `name` and make it active; its index.
    pub fn duplicate_comp(&mut self, i: i32, name: impl Into<String>) -> i32 {
        let src = if self.valid_comp(i) {
            i
        } else {
            self.active_comp()
        } as usize;
        let (segments, xfade) = (self.comps[src].segments.clone(), self.comps[src].xfade);
        self.comps.push(Comp {
            name: name.into(),
            segments,
            xfade,
        });
        self.active_comp = self.comps.len() as i32 - 1;
        self.active_comp
    }
    /// Remove comp `i`, never below one, fixing up the active index.
    pub fn remove_comp(&mut self, i: i32) {
        if !self.valid_comp(i) || self.comps.len() <= 1 {
            return;
        }
        self.comps.remove(i as usize);
        if self.active_comp > i {
            self.active_comp -= 1;
        } else if self.active_comp >= self.comps.len() as i32 {
            self.active_comp = self.comps.len() as i32 - 1;
        }
    }

    fn active(&self) -> &Comp {
        &self.comps[self.active_comp() as usize]
    }
    fn active_mut(&mut self) -> &mut Comp {
        let i = self.active_comp() as usize;
        &mut self.comps[i]
    }
    /// The active comp's map.
    pub fn set_segments(&mut self, s: Vec<CompSegment>) {
        self.active_mut().segments = s;
    }
    pub fn segments(&self) -> &[CompSegment] {
        &self.active().segments
    }
    /// The active comp's crossfade at internal boundaries, in samples.
    pub fn set_xfade(&mut self, samples: SampleCount) {
        self.active_mut().xfade = samples.max(0);
    }
    pub fn xfade(&self) -> SampleCount {
        self.active().xfade
    }

    pub fn set_expanded(&mut self, e: bool) {
        self.expanded = e;
    }
    pub fn is_expanded(&self) -> bool {
        self.expanded
    }
    pub fn set_take_row_height(&mut self, px: i32) {
        self.take_row_h = px;
    }
    pub fn take_row_height(&self) -> i32 {
        self.take_row_h
    }

    /// Lane audition: one soloed lane plays whole over the region; two or more keep the comp map
    /// but drop the others.
    pub fn set_lane_solo(&mut self, lane: i32, on: bool) {
        if let Some(b) = bit(lane) {
            if on {
                self.solo_mask |= b;
            } else {
                self.solo_mask &= !b;
            }
        }
    }
    pub fn toggle_lane_solo(&mut self, lane: i32) {
        if let Some(b) = bit(lane) {
            self.solo_mask ^= b;
        }
    }
    /// Every lane's solo at once, bit k for lane k (the handle keeps it across rebuilds).
    pub fn set_solo_mask(&mut self, mask: u64) {
        self.solo_mask = mask;
    }
    pub fn solo_mask(&self) -> u64 {
        self.solo_mask
    }
    pub fn is_lane_soloed(&self, lane: i32) -> bool {
        bit(lane).is_some_and(|b| self.solo_mask & b != 0)
    }
    pub fn any_solo(&self) -> bool {
        self.solo_mask != 0
    }
    /// Exactly one lane soloed.
    pub fn solo_is_single(&self) -> bool {
        self.solo_mask != 0 && (self.solo_mask & (self.solo_mask - 1)) == 0
    }
    pub fn clear_solo(&mut self) {
        self.solo_mask = 0;
    }

    pub fn set_fade_in(&mut self, len: SampleCount, c: FadeCurve) {
        (self.fade_in_len, self.fade_in_curve) = (len.max(0), c);
    }
    pub fn set_fade_out(&mut self, len: SampleCount, c: FadeCurve) {
        (self.fade_out_len, self.fade_out_curve) = (len.max(0), c);
    }
    pub fn fade_in_len(&self) -> SampleCount {
        self.fade_in_len
    }
    pub fn fade_out_len(&self) -> SampleCount {
        self.fade_out_len
    }
    pub fn fade_in_curve(&self) -> FadeCurve {
        self.fade_in_curve
    }
    pub fn fade_out_curve(&self) -> FadeCurve {
        self.fade_out_curve
    }
    pub fn set_gain(&mut self, g: f32) {
        self.gain = g;
    }
    pub fn gain(&self) -> f32 {
        self.gain
    }
    /// Silent as a muted clip is; checked in `render_into`, so nobody can forget to ask.
    pub fn set_muted(&mut self, m: bool) {
        self.muted = m;
    }
    pub fn is_muted(&self) -> bool {
        self.muted
    }
    pub fn set_colour_argb(&mut self, argb: u32) {
        self.colour_argb = argb;
    }
    pub fn colour_argb(&self) -> u32 {
        self.colour_argb
    }
    pub fn has_colour(&self) -> bool {
        (self.colour_argb >> 24) != 0
    }

    /// Audio thread: add the comp's contribution for this block. With an edge fade or a gain the
    /// summed result is scaled, which needs `scratch` (at least dest's channels x `n`); the caller
    /// owns one. Without a big enough one a local buffer is allocated, which only tests do.
    pub fn render_into(
        &mut self,
        dest: &mut AudioBuffer,
        start: SampleCount,
        n: usize,
        scratch: Option<&mut AudioBuffer>,
    ) {
        if self.muted {
            return;
        }
        let fi_len = self.fade_in_len.min(self.region_length);
        let fo_len = self.fade_out_len.min(self.region_length);
        let gain = {
            let live = self.gain_live.load();
            if live.is_nan() { self.gain } else { live }
        };
        if fi_len <= 0 && fo_len <= 0 && gain == 1.0 {
            self.render_comp(dest, start, n);
            return;
        }

        let mut local;
        let buf = match scratch {
            Some(s) if s.num_channels() >= dest.num_channels() && s.num_samples() >= n => s,
            _ => {
                local = AudioBuffer::new(dest.num_channels(), n);
                &mut local
            }
        };
        buf.clear_range(0, n);
        self.render_comp(buf, start, n);
        buf.scale(0, n, gain);

        let region_end = self.region_start + self.region_length;
        for i in 0..n {
            let s = start + i as SampleCount;
            if s < self.region_start || s >= region_end {
                continue;
            }
            let mut env = 1.0f32;
            if fi_len > 0 && s < self.region_start + fi_len {
                env *= fade_gain(
                    self.fade_in_curve,
                    (s - self.region_start) as f64 / fi_len as f64,
                );
            }
            if fo_len > 0 && s >= region_end - fo_len {
                env *= fade_gain(self.fade_out_curve, (region_end - s) as f64 / fo_len as f64);
            }
            if env != 1.0 {
                for ch in 0..buf.num_channels() {
                    buf.set_sample(ch, i, buf.sample(ch, i) * env);
                }
            }
        }
        let last = buf.num_channels().saturating_sub(1);
        for ch in 0..dest.num_channels() {
            dest.mix_in(ch, 0, &buf.channel(ch.min(last))[..n], 1.0);
        }
    }

    /// The comp's unfaded contribution: the soloed lane(s), or the active comp's map with
    /// crossfades between different lanes.
    fn render_comp(&mut self, dest: &mut AudioBuffer, start: SampleCount, n: usize) {
        let region = (self.region_start, self.region_start + self.region_length);
        let ai = self.active_comp() as usize;
        let (single, any, mask) = (self.solo_is_single(), self.any_solo(), self.solo_mask);
        let soloed = |lane: i32| bit(lane).is_some_and(|b| mask & b != 0);
        let curve = self.xfade_curve;
        let comp = &self.comps[ai];
        let lanes = &mut self.lanes;

        if single || (any && comp.segments.is_empty()) {
            for lane in 0..lanes.len() as i32 {
                if soloed(lane) {
                    render_lane(lanes, lane, dest, start, n, region.0, region.1, region);
                }
            }
            return;
        }
        if comp.segments.is_empty() {
            render_lane(
                lanes,
                self.active_lane,
                dest,
                start,
                n,
                region.0,
                region.1,
                region,
            );
            return;
        }

        // Two or more lanes soloed: the map, but only the soloed lanes' contributions.
        let lane_on = |lane: i32| !any || soloed(lane);
        let segs = &comp.segments;
        let xfade = comp.xfade;
        let half = xfade / 2;
        for (i, seg) in segs.iter().enumerate() {
            let next = segs.get(i + 1);
            // Only a boundary between DIFFERENT lanes is crossfaded: fading a same-lane splice
            // would double the signal into a +3 dB bump.
            let xf_before = i > 0 && xfade > 0 && segs[i - 1].lane != seg.lane;
            let xf_after = next.is_some_and(|nx| xfade > 0 && nx.lane != seg.lane);
            let core_from = if xf_before { seg.from + half } else { seg.from };
            let core_to = if xf_after { seg.to - half } else { seg.to };
            if core_to > core_from && lane_on(seg.lane) {
                render_lane(lanes, seg.lane, dest, start, n, core_from, core_to, region);
            }
            if let Some(nx) = next.filter(|_| xf_after) {
                let b = seg.to;
                if lane_on(seg.lane) {
                    render_lane_fade(
                        lanes,
                        seg.lane,
                        dest,
                        start,
                        n,
                        b - half,
                        b + half,
                        false,
                        curve,
                    );
                }
                if lane_on(nx.lane) {
                    render_lane_fade(
                        lanes,
                        nx.lane,
                        dest,
                        start,
                        n,
                        b - half,
                        b + half,
                        true,
                        curve,
                    );
                }
            }
        }
    }
}

/// A take's window inside a comp region, as deltas from the fresh take at the region start.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TakeWindow {
    pub slide: SampleCount,
    pub trim_left: SampleCount,
    pub trim_right: SampleCount,
}

/// Apply a take's in-lane edits to its clip: trim the source window and slide the position.
/// Idempotent. Measured against `window_limit()`, which under a real-time stretch is what the
/// stretch will produce rather than the unstretched audio.
pub fn apply_take_edit(
    clip: &mut AudioClip,
    region_start: SampleCount,
    slide: SampleCount,
    trim_left: SampleCount,
    trim_right: SampleCount,
) {
    let full = clip.window_limit();
    let trim_left = trim_left.clamp(0, full.max(0));
    let trim_right = trim_right.clamp(0, (full - trim_left).max(0));
    clip.set_source_offset(trim_left);
    clip.set_visible_length(full - trim_left - trim_right);
    clip.set_start_sample(region_start + slide + trim_left);
}

/// The inverse of `apply_take_edit`: the window that reproduces the clip's current state.
pub fn derive_take_window(clip: &AudioClip, region_start: SampleCount) -> TakeWindow {
    let full = clip.window_limit();
    let trim_left = clip.source_offset();
    TakeWindow {
        slide: clip.start_sample() - region_start - trim_left,
        trim_left,
        trim_right: (full - trim_left - clip.length_samples()).max(0),
    }
}
