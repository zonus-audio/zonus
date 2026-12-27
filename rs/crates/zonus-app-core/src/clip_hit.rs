//! What the smart tool is over (the C++ `ArrangementView::clipAtXY` and `snapSample`): every clip
//! of a lane as a span in samples, the zone of the one under the pointer -- its body, an edge to
//! trim, the boundary two butted clips share, a corner to fade, its gain line -- and where a
//! dragged position snaps to.
//!
//! The nearest EDGE of any kind wins over any body, so two overlapping clips keep both their edges
//! reachable; then the topmost audio body, a comp result's, a MIDI clip's.
//!
//! Not yet: the warp band, the loop switch, the take folders' zones (3e).

use zonus_box::Uuid;
use zonus_model::boxtime;
use zonus_model::project::Project;
use zonus_model::timeline_mapping::sample_for_tick;

use crate::arrangement::{Arrangement, ClipKind};
use crate::typed_number::round_to_int;
use crate::view_state::ViewState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipZone {
    /// Select; drag moves the selection.
    Body,
    TrimLeft,
    TrimRight,
    /// The upper corners: drag the fade's length.
    FadeIn,
    FadeOut,
    /// The very edge two butted audio clips share: both move with it, the audio stays.
    Roll,
    /// The clip's gain line: a vertical drag sets its level.
    Gain,
    /// The loop switch in its lower right corner: a click turns looping on or off.
    LoopToggle,
}

/// A clip's loop switch: a 15 px square 3 px in from its lower right corner, none on a clip too
/// small to hit it on (C++ `loopBadgeOf`). x, y, w, h in the clip's own coordinates' frame.
pub fn loop_badge(x: f32, y: f32, w: f32, h: f32) -> Option<(f32, f32, f32, f32)> {
    const SIDE: f32 = 15.0;
    const INSET: f32 = 3.0;
    if w < SIDE + INSET * 2.0 + 20.0 || h < SIDE + INSET * 2.0 + 6.0 {
        return None;
    }
    Some((x + w - SIDE - INSET, y + h - SIDE - INSET, SIDE, SIDE))
}

/// Whether (px, py) is on the loop switch of the clip spanning x0..x1, top..bot.
fn on_loop_badge(px: i32, py: i32, x0: i32, x1: i32, top: i32, bot: i32) -> bool {
    let x0 = x0.max(0);
    loop_badge(x0 as f32, top as f32, (x1 - x0) as f32, (bot - top) as f32).is_some_and(
        |(x, y, w, h)| {
            let (px, py) = (px as f32, py as f32);
            px >= x && px < x + w && py >= y && py < y + h
        },
    )
}

/// A clip under the pointer: which, of what kind, on which track (an index into the project's
/// tracks), and what a drag there does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClipHit {
    pub id: Uuid,
    pub kind: ClipKind,
    pub zone: ClipZone,
    pub track: usize,
    /// For a roll, the clip right of the boundary (`id` is the left one).
    pub neighbor: Option<Uuid>,
}

/// The transport's playhead as the snap seam is given it (C++ `snapSample`'s `includePlayhead`
/// plus `transport.isPlaying()`): a caller that lets the playhead count passes it WITH whether the
/// transport rolls, and [`Arrangement::snap_sample`] makes it a target only while stopped. `None`
/// is `includePlayhead = false` (a ruler drag, a marquee, a split).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayheadSnap {
    pub position: i64,
    pub playing: bool,
}

impl PlayheadSnap {
    /// The transport is stopped at `position`: the edit cursor.
    pub fn stopped(position: i64) -> Self {
        Self {
            position,
            playing: false,
        }
    }

    /// The transport rolls, `position` being where it happens to be this instant.
    pub fn rolling(position: i64) -> Self {
        Self {
            position,
            playing: true,
        }
    }
}

/// One clip on the timeline, in samples, and its gain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub id: Uuid,
    pub kind: ClipKind,
    pub start: i64,
    pub end: i64,
    pub fade_in: i64,
    pub fade_out: i64,
    pub gain: f32,
}

/// The clip gain line's range (`kClipGainMaxDb`, `kClipGainMinDb`).
pub const CLIP_GAIN_MAX_DB: f64 = 12.0;
pub const CLIP_GAIN_MIN_DB: f64 = -24.0;

/// The band the gain line moves in: under the fade handles' strip, to the clip's bottom.
fn gain_band(top: i32, bot: i32) -> (i32, i32) {
    let u_top = top + 20.min((bot - top) / 2);
    (u_top, (u_top + 1).max(bot))
}

/// The y of the gain line for `gain` in a clip spanning `top..bot` (`clipGainLineY`).
pub fn gain_line_y(gain: f32, top: i32, bot: i32) -> i32 {
    let (u_top, u_bot) = gain_band(top, bot);
    let db = if gain > 0.0 {
        (20.0 * f64::from(gain).log10()).max(CLIP_GAIN_MIN_DB)
    } else {
        CLIP_GAIN_MIN_DB
    };
    let frac = ((CLIP_GAIN_MAX_DB - db) / (CLIP_GAIN_MAX_DB - CLIP_GAIN_MIN_DB)).clamp(0.0, 1.0);
    u_top + (frac * f64::from(u_bot - u_top)) as i32
}

/// The gain at y in a clip spanning `top..bot` (`clipGainFromY`).
pub fn gain_from_y(y: i32, top: i32, bot: i32) -> f32 {
    let (u_top, u_bot) = gain_band(top, bot);
    let frac = (f64::from(y - u_top) / f64::from(u_bot - u_top)).clamp(0.0, 1.0);
    let db = CLIP_GAIN_MAX_DB - frac * (CLIP_GAIN_MAX_DB - CLIP_GAIN_MIN_DB);
    10f64.powf(db / 20.0) as f32
}

/// Pixels either side of a MIDI clip's edge (`kEdgeGrab`), an audio clip's edge band inside it,
/// and the fade corners' width.
const MIDI_EDGE_GRAB: i32 = 5;
const EDGE: i32 = 6;
const FADE_GRIP: i32 = 10;
/// A butted edge's band, and the part of it nearest the boundary that rolls.
const BUTTED_EDGE: i32 = 15;
const ROLL_HALF: i32 = 5;
/// How near the gain line a press takes it.
const GAIN_GRAB: i32 = 4;

/// A clip's or comp's gain as its box holds it; unity when it names none.
pub fn gain_of(b: &zonus_box::BoxData) -> f32 {
    if b.has(zonus_model::schema::key::GAIN) {
        b.get(zonus_model::schema::key::GAIN).to_double() as f32
    } else {
        1.0
    }
}

/// The clips of track `track`: audio first (in the order they are drawn, the last on top), comp
/// results, MIDI clips.
pub fn spans(project: &Project, track: Uuid) -> Vec<Span> {
    let tc = project.time_conv();
    let g = project.graph();
    let tempo = project.tempo_map();
    let mut out = Vec::new();
    for id in project.clip_ids(track) {
        let Some(b) = g.get_box(id) else { continue };
        let start = boxtime::start(b, &tc);
        out.push(Span {
            id,
            kind: ClipKind::Audio,
            start,
            end: start + boxtime::length(b, &tc),
            fade_in: boxtime::fade_in(b, &tc),
            fade_out: boxtime::fade_out(b, &tc),
            gain: gain_of(b),
        });
    }
    for id in project.comp_group_ids(track) {
        let Some(b) = g.get_box(id) else { continue };
        let start = boxtime::start(b, &tc);
        out.push(Span {
            id,
            kind: ClipKind::Comp,
            start,
            end: start + boxtime::loop_length(b, &tc),
            fade_in: boxtime::fade_in(b, &tc),
            fade_out: boxtime::fade_out(b, &tc),
            gain: gain_of(b),
        });
    }
    let sample = |tick| sample_for_tick(tick, tc.rate(), |b| tempo.beat_to_time(b));
    for id in project.midi_clip_ids(track) {
        let Some(c) = project.midi_clip(id) else {
            continue;
        };
        let (start, end) = (
            sample(c.timeline_start_tick),
            sample(c.timeline_start_tick + c.window_length_ticks),
        );
        let span =
            |t: i64| ((end - start) as f64 * t as f64 / c.window_length_ticks.max(1) as f64) as i64;
        out.push(Span {
            id,
            kind: ClipKind::Midi,
            start,
            end,
            fade_in: span(c.fade_in_ticks),
            fade_out: span(c.fade_out_ticks),
            gain: c.gain,
        });
    }
    out
}

/// Which fade corner a point is in, in a block `x0..x1` by `top..bot` whose fade-in ends at
/// `fi_end` and fade-out starts at `fo_start` (`fadeZoneAt`): the top band, capped at 20 px.
#[allow(clippy::too_many_arguments)]
fn fade_zone_at(
    x: i32,
    y: i32,
    x0: i32,
    x1: i32,
    top: i32,
    bot: i32,
    fi_end: i32,
    fo_start: i32,
) -> Option<ClipZone> {
    if y > top + 20.min((bot - top) / 2) {
        return None;
    }
    if x <= (x0 + FADE_GRIP).max(fi_end) {
        Some(ClipZone::FadeIn)
    } else if x >= (x1 - FADE_GRIP).min(fo_start) {
        Some(ClipZone::FadeOut)
    } else {
        None
    }
}

impl Arrangement {
    /// Content x of a timeline sample, rounded (`xForSample`).
    pub fn x_of_sample(&self, project: &Project, view: &ViewState, s: i64) -> i32 {
        let rate = project.time_conv().rate();
        let beats = self.tempo.time_to_beat(s as f64 / rate.max(1.0));
        round_to_int(beats * view.pixels_per_beat())
    }

    /// The timeline sample at content x, never snapped (`sampleForX` without the snap).
    pub fn sample_at_x(&self, project: &Project, view: &ViewState, x: f64) -> i64 {
        let ppb = view.pixels_per_beat();
        if ppb <= 0.0 {
            return 0;
        }
        let s = self.tempo.beat_to_time(x / ppb) * project.time_conv().rate();
        if s <= 0.0 { 0 } else { s as i64 }
    }

    /// The sample at content x, on the grid when `snap` (`timelineSampleForX`): the grid only, as
    /// the strips under the ruler and the envelopes snap. Like C++ it goes from x to a beat, to the
    /// grid beat, to seconds, and TRUNCATES the sample (never rounds: one sample late otherwise).
    pub fn grid_sample_at_x(&self, project: &Project, view: &ViewState, x: f64, snap: bool) -> i64 {
        if !snap {
            return self.sample_at_x(project, view, x);
        }
        let ppb = view.pixels_per_beat();
        let beat = if ppb > 0.0 { x / ppb } else { 0.0 };
        let grid = view
            .meter_map()
            .nearest_grid_beat_step(beat, view.snap_step_at(beat));
        let s = self.tempo.beat_to_time(grid) * project.time_conv().rate().max(1.0);
        if s <= 0.0 { 0 } else { s as i64 }
    }

    /// The clip under viewport point (x, y) and its zone; None off every clip (C++ `clipAtXY`).
    pub fn clip_at(&self, project: &Project, view: &ViewState, x: f32, y: f32) -> Option<ClipHit> {
        let cx = (f64::from(x) + self.scroll_x).floor() as i32;
        let cy = (f64::from(y) + self.scroll_y).floor() as i32;
        let lane = *self.lane_at(y)?;
        if lane.small {
            return None;
        }
        let track = &self.rows.tracks[lane.index];
        let (top, bot) = (lane.top + 4, lane.top + lane.base - 6);
        if cy < top || cy > bot {
            return None;
        }
        let xs = |s| self.x_of_sample(project, view, s);
        let hit = |s: &Span, zone| ClipHit {
            id: s.id,
            kind: s.kind,
            zone,
            track: lane.index,
            neighbor: None,
        };
        let all = spans(project, track.id);
        let audio_spans: Vec<&Span> = all.iter().filter(|s| s.kind == ClipKind::Audio).collect();
        let mut edge: Option<(i32, ClipHit)> = None;
        let mut take_edge = |at: i32, h: ClipHit| {
            let d = (cx - at).abs();
            if edge.is_none_or(|(best, _)| d < best) {
                edge = Some((d, h));
            }
        };
        let (mut audio, mut comp, mut midi) = (None, None, None);
        for &s in &all {
            let (x0, x1) = (xs(s.start), xs(s.end));
            let (fi_end, fo_start) = (xs(s.start + s.fade_in), xs(s.end - s.fade_out));
            match s.kind {
                ClipKind::Audio | ClipKind::Comp => {
                    let x0 = if s.kind == ClipKind::Comp {
                        x0.max(0)
                    } else {
                        x0
                    };
                    let inside = if s.kind == ClipKind::Audio {
                        x1 > x0 && cx >= x0 && cx <= x1
                    } else {
                        cx >= x0 && cx < x1
                    };
                    if !inside {
                        continue;
                    }
                    if let Some(z) = fade_zone_at(cx, cy, x0, x1, top, bot, fi_end, fo_start) {
                        take_edge(
                            if z == ClipZone::FadeIn {
                                fi_end
                            } else {
                                fo_start
                            },
                            hit(&s, z),
                        );
                        continue;
                    }
                    if x1 - x0 > 2 * EDGE {
                        // An audio clip butted against another has a wider edge, whose part
                        // nearest the boundary rolls it instead of trimming.
                        let butted = |left: bool| {
                            (s.kind == ClipKind::Audio)
                                .then(|| {
                                    audio_spans.iter().find(|o| {
                                        o.id != s.id
                                            && if left {
                                                o.end == s.start
                                            } else {
                                                o.start == s.end
                                            }
                                    })
                                })
                                .flatten()
                                .map(|o| o.id)
                        };
                        let (lnb, rnb) = (butted(true), butted(false));
                        let max_band = ((x1 - x0) / 2).max(1);
                        let width = |nb: Option<Uuid>| {
                            if nb.is_some() { BUTTED_EDGE } else { EDGE }.min(max_band)
                        };
                        let (left_band, right_band) = (width(lnb), width(rnb));
                        if cx <= x0 + left_band {
                            let h = match lnb {
                                Some(l) if cx <= x0 + ROLL_HALF.min(left_band) => ClipHit {
                                    id: l,
                                    zone: ClipZone::Roll,
                                    neighbor: Some(s.id),
                                    ..hit(&s, ClipZone::Roll)
                                },
                                _ => hit(&s, ClipZone::TrimLeft),
                            };
                            take_edge(x0, h);
                            continue;
                        }
                        if cx >= x1 - right_band {
                            let h = match rnb {
                                Some(r) if cx >= x1 - ROLL_HALF.min(right_band) => ClipHit {
                                    neighbor: Some(r),
                                    ..hit(&s, ClipZone::Roll)
                                },
                                _ => hit(&s, ClipZone::TrimRight),
                            };
                            take_edge(x1, h);
                            continue;
                        }
                    }
                    let on_gain = (cy - gain_line_y(s.gain, top, bot)).abs() <= GAIN_GRAB;
                    if s.kind == ClipKind::Audio {
                        // The loop switch outranks the gain line and the body: a control drawn
                        // in a corner must answer where it is drawn.
                        audio = Some(hit(
                            &s,
                            if on_loop_badge(cx, cy, x0, x1, top, bot) {
                                ClipZone::LoopToggle
                            } else {
                                ClipZone::Body
                            },
                        ));
                    } else {
                        comp = Some(hit(
                            &s,
                            if on_gain {
                                ClipZone::Gain
                            } else {
                                ClipZone::Body
                            },
                        ));
                    }
                }
                ClipKind::Midi => {
                    if x1 <= x0 || cx < x0 - MIDI_EDGE_GRAB || cx >= x1 + MIDI_EDGE_GRAB {
                        continue;
                    }
                    if cx >= x0
                        && cx < x1
                        && let Some(z) = fade_zone_at(cx, cy, x0, x1, top, bot, fi_end, fo_start)
                    {
                        take_edge(
                            if z == ClipZone::FadeIn {
                                fi_end
                            } else {
                                fo_start
                            },
                            hit(&s, z),
                        );
                        continue;
                    }
                    // The edges straddle the boundary, narrower on a short clip.
                    let grab = MIDI_EDGE_GRAB.min(((x1 - x0) / 3).max(1));
                    if (cx - x0).abs() <= grab {
                        take_edge(x0, hit(&s, ClipZone::TrimLeft));
                    } else if (cx - x1).abs() <= grab {
                        take_edge(x1, hit(&s, ClipZone::TrimRight));
                    } else if cx >= x0 && cx < x1 {
                        let on_gain = (cy - gain_line_y(s.gain, top, bot)).abs() <= GAIN_GRAB;
                        midi = Some(hit(
                            &s,
                            if on_loop_badge(cx, cy, x0, x1, top, bot) {
                                ClipZone::LoopToggle
                            } else if on_gain {
                                ClipZone::Gain
                            } else {
                                ClipZone::Body
                            },
                        ));
                    }
                }
            }
        }
        if let Some((_, h)) = edge {
            return Some(h);
        }
        // The topmost audio body becomes its gain line near it.
        if let Some(mut h) = audio {
            let gain = all.iter().find(|s| s.id == h.id).map_or(1.0, |s| s.gain);
            if h.zone == ClipZone::Body && (cy - gain_line_y(gain, top, bot)).abs() <= GAIN_GRAB {
                h.zone = ClipZone::Gain;
            }
            return Some(h);
        }
        comp.or(midi)
    }

    /// Where clip `id`'s name field goes, in the lanes' viewport: over its name strip, from its
    /// left edge on screen to its right.
    pub fn clip_name_rect(
        &self,
        project: &Project,
        view: &ViewState,
        id: Uuid,
    ) -> Option<(f32, f32, f32, f32)> {
        let (x0, x1, y) = self.clip_span_in_view(project, view, id)?;
        let left = x0.max(0.0) + 2.0;
        let right = x1.min(self.width) - 2.0;
        (right - left >= 24.0).then_some((left as f32, y as f32, (right - left) as f32, 16.0))
    }

    /// Where clip `id`'s name is, in the lanes' viewport, on screen or not: its header strip from
    /// its left edge (the visible left edge when it starts before it), as far as a name reaches
    /// (C++ `nameAreaOf`'s `clipHeaderStrip`), for the view to scroll to before the field opens.
    pub fn clip_name_area(
        &self,
        project: &Project,
        view: &ViewState,
        id: Uuid,
    ) -> Option<(f32, f32, f32, f32)> {
        const NAME_REACH: f64 = 120.0;
        let (x0, x1, y) = self.clip_span_in_view(project, view, id)?;
        let left = if x1 <= 0.0 { x0 } else { x0.max(0.0) };
        let w = (x1 - left).clamp(1.0, NAME_REACH);
        Some((left as f32, y as f32, w as f32, 16.0))
    }

    /// Clip `id`'s left and right edges and its name strip's top, in the lanes' viewport.
    fn clip_span_in_view(
        &self,
        project: &Project,
        view: &ViewState,
        id: Uuid,
    ) -> Option<(f64, f64, f64)> {
        for lane in self.lanes() {
            let track = self.rows.tracks.get(lane.index)?;
            let Some(s) = spans(project, track.id).into_iter().find(|s| s.id == id) else {
                continue;
            };
            let x0 = f64::from(self.x_of_sample(project, view, s.start)) - self.scroll_x;
            let x1 = f64::from(self.x_of_sample(project, view, s.end)) - self.scroll_x;
            return Some((x0, x1, f64::from(lane.top + 4) - self.scroll_y));
        }
        None
    }

    /// Where a dragged position `s` lands (C++ `snapSample`): the nearest of the grid, the playhead
    /// (`playhead` only while its transport is stopped), other clips' edges and the markers, each as the view's snap
    /// targets allow; with magnetic snap only within 10 px. `except` is the clip being dragged.
    pub fn snap_sample(
        &self,
        project: &Project,
        view: &ViewState,
        s: i64,
        snap: bool,
        playhead: Option<PlayheadSnap>,
        except: Uuid,
    ) -> i64 {
        let s = s.max(0);
        if !snap {
            return s;
        }
        let rate = project.time_conv().rate().max(1.0);
        let mut best: Option<(i64, i64)> = None;
        let mut consider = |t: i64| {
            let d = (s - t).abs();
            if t >= 0 && best.is_none_or(|(bd, _)| d < bd) {
                best = Some((d, t));
            }
        };
        if view.snap_to_grid() {
            let beat = self.tempo.time_to_beat(s as f64 / rate);
            let grid = view
                .meter_map()
                .nearest_grid_beat_step(beat, view.snap_step_at(beat));
            consider((self.tempo.beat_to_time(grid) * rate).round() as i64);
        }
        // Only while the transport is STOPPED, where the playhead is the edit cursor; rolling it is
        // a position moving away, and a drag held still would chase it (C++ `snapSample`).
        if view.snap_to_playhead()
            && let Some(p) = playhead
            && !p.playing
        {
            consider(p.position);
        }
        if view.snap_to_events() {
            for t in &self.rows.tracks {
                for c in spans(project, t.id) {
                    if c.kind == ClipKind::Audio && c.id != except {
                        consider(c.start);
                        consider(c.end);
                    }
                }
            }
        }
        if view.snap_to_markers() {
            for m in project.markers().markers() {
                consider(m.start);
                if m.length > 0 {
                    consider(m.start + m.length);
                }
            }
        }
        let Some((_, t)) = best else { return s };
        if view.is_magnetic_snap() {
            let px = |v| self.x_of_sample(project, view, v);
            if (px(t) - px(s)).abs() > 10 {
                return s;
            }
        }
        t
    }
}
