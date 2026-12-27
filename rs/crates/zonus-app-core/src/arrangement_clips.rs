//! The lanes' scene (the C++ `ArrangementViewPaintLanes`): their bands, the grid, and every clip on
//! screen with its waveform, notes and fades -- where a drag has put it, while one is on, so the
//! preview is drawn by the code that draws the result.

use zonus_box::Uuid;
use zonus_model::boxtime;
use zonus_model::midi_play::fade_gain;
use zonus_model::project::{Project, WaveformDisplay};
use zonus_model::schema::key;
use zonus_model::tempo_map::ticks_to_beats;
use zonus_model::timeline_mapping::sample_for_tick;

use crate::arrangement::{
    Arrangement, ClipBox, ClipKind, LaneBand, LanesScene, WaveDraw, midi_notes,
};
use crate::clip_drag::Preview;
use crate::clip_hit::{ClipZone, gain_line_y, gain_of};
use crate::spectral_view::{Analysis, spectrogram_range_hz};
use crate::track_layout::LaneRow;
use crate::view_state::ViewState;
use crate::waveform::{Tint, Warp, Window, spectrogram_picture};

/// A box's fade curve at `k`, the linear one (1) where it has none.
fn curve(b: &zonus_box::BoxData, k: &str) -> i32 {
    if b.has(k) { b.get(k).to_int() } else { 1 }
}

/// A clip's fade curves (C++ `drawFades`): the fade-in rising from silence at the bottom left to
/// full at the top, the fade-out falling to silence at the bottom right, a point every 2 px.
pub(crate) fn fade_paths(
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fades: (f32, f32),
    curves: (i32, i32),
) -> [Vec<(f32, f32)>; 2] {
    let (top, bot) = (y + 0.5, y + h - 0.5);
    let px = |f: f32| f.round().clamp(0.0, w.max(0.0)) as i32;
    let (fi, fo) = (px(fades.0), px(fades.1));
    let mut rise = Vec::new();
    if fi > 0 {
        rise.push((x, bot));
        for p in (2..=fi).step_by(2) {
            let g = fade_gain(curves.0, f64::from(p) / f64::from(fi.max(1)));
            rise.push((x + p as f32, bot - g * (bot - top)));
        }
    }
    let mut fall = Vec::new();
    if fo > 0 {
        let sx = (x + w).round() - fo as f32;
        fall.push((sx, top));
        for p in (2..=fo).step_by(2) {
            let g = fade_gain(curves.1, 1.0 - f64::from(p) / f64::from(fo.max(1)));
            fall.push((sx + p as f32, bot - g * (bot - top)));
        }
    }
    [rise, fall]
}

/// What a lane's clips need of the track they belong to.
#[derive(Clone, Copy)]
struct TrackRef {
    id: Uuid,
    colour: u32,
}

/// The alpha of a clip's gain line (C++ `drawClip`): always there, faint at unity, stronger away
/// from it, brightest while its gain is dragged, and halved on a muted clip. One rule for the
/// clip and for the ghost of a take slid onto a track, which C++ draws with the same `drawClip`.
fn gain_line_alpha(gain: f32, held: bool, muted: bool) -> f32 {
    let alpha = if held {
        0.9
    } else if (gain - 1.0).abs() > 1.0e-3 {
        0.40
    } else {
        0.18
    };
    if muted { alpha * 0.5 } else { alpha }
}

impl Arrangement {
    /// The markers a clip's picture is read through, or None when it plays its media 1:1 (no
    /// markers, its ratio 1). With `preview`, the dragged set while one of its markers moves.
    pub(crate) fn map_markers(
        &self,
        project: &Project,
        id: Uuid,
        preview: bool,
    ) -> Option<Vec<zonus_model::project::WarpMarker>> {
        let markers = match self.warp_drag.filter(|d| preview && d.clip == id) {
            Some(d) => d.markers(project),
            None => project.warp_markers(id),
        };
        let stretched =
            !markers.is_empty() || (project.clip_stretch_ratio(id) - 1.0).abs() > 1.0e-9;
        stretched.then_some(markers)
    }

    /// The waveform of the audio clip or take `b` (`id`) shown through `window`, in a block at
    /// strip y `clip_y`, `clip_h` tall: the body 2 px in, under the 15 px name strip. `block` is the
    /// block's span in samples when the window is only part of it (a comp's segment), so the
    /// parts meet at their splices. None when its media has no summary or there is no room.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn wave_draw(
        &mut self,
        project: &Project,
        view: &ViewState,
        b: &zonus_box::BoxData,
        id: Uuid,
        window: Window,
        clip_y: f32,
        clip_h: f32,
        block: Option<(i64, i64)>,
        colour_track: Option<Uuid>,
    ) -> Option<WaveDraw> {
        let tc = project.time_conv();
        let ppb = view.pixels_per_beat();
        let tempo = &self.tempo;
        let seconds_x = |samples: i64| tempo.time_to_beat(tc.to_seconds(samples)) * ppb;
        let sample_at =
            |x: f64| tc.to_samples(tempo.beat_to_time(if ppb > 0.0 { x / ppb } else { 0.0 }));
        let (left, right) = (self.scroll_x, self.scroll_x + self.width);
        let (x0, x1) = (
            seconds_x(window.start),
            seconds_x(window.start + window.length),
        );
        let (wy, wh) = (clip_y + 2.0 + 15.0, clip_h - 4.0 - 15.0);
        let (b0, b1) = block.map_or((x0, x1), |(s, e)| (seconds_x(s), seconds_x(e)));
        let from = (x0.max(left).max(0.0).floor() as i32).max(b0.max(0.0).floor() as i32 + 2);
        let to = (x1.min(right).ceil() as i32)
            .min(b1.ceil() as i32 - 2)
            .max(from);
        if wh <= 0.0 {
            return None;
        }
        let frames = project.media_length_of(id);
        let media = b.get(key::MEDIA).to_text();
        let mode = project.resolved_waveform_display(id);
        let fp = match mode {
            WaveformDisplay::Plain => 0,
            _ => self.peaks.fingerprint(&media, frames),
        };
        // Coloured or a spectrogram when the clip shows it and its analysis is here; asked for,
        // at the front of the queue, when it is not: a clip being painted is a clip on screen.
        let lib = self.spectral.library();
        let bands = lib
            .filter(|_| mode == WaveformDisplay::Coloured)
            .map(|l| l.bands_for(fp));
        let spec = lib
            .filter(|_| mode == WaveformDisplay::Spectrogram)
            .map(|l| l.spectrogram_for(fp));
        let (bands, spec) = (bands.flatten().cloned(), spec.flatten().cloned());
        let track = colour_track
            .or_else(|| project.track_of_clip(id))
            .unwrap_or_else(Uuid::nil);
        let palette = bands.as_ref().map(|_| {
            self.spectral
                .palette(&project.resolved_colour_hues(id, track))
        });
        let range = spectrogram_range_hz(project.clip_spectrogram_range(id));
        let n = frames.max(0) as usize;
        let tint = match (&bands, &spec, &palette) {
            (Some(p), _, Some(pal)) => {
                let r = project.resolved_colour_range(id, track);
                Tint::Bands {
                    peaks: p,
                    scale: zonus_media::peaks::grid::scale_for(p.buckets(), n),
                    lo_hz: r.lo_hz,
                    hi_hz: r.hi_hz,
                    palette: pal,
                }
            }
            (_, Some(p), _) => Tint::Spectrogram {
                peaks: p,
                scale: p.scale_for_source(n),
            },
            _ => Tint::Plain,
        };
        let tint = match tint {
            Tint::Bands { scale, .. } | Tint::Spectrogram { scale, .. } if scale <= 0.0 => {
                Tint::Plain
            }
            t => t,
        };
        match mode {
            WaveformDisplay::Coloured if bands.is_none() => {
                self.spectral.want(&media, fp, Analysis::Bands, 1)
            }
            WaveformDisplay::Spectrogram if spec.is_none() => {
                self.spectral.want(&media, fp, Analysis::Spectrogram, 1)
            }
            _ => {}
        }
        // Stretched or warped: its columns read through its map -- the previewed one while one of
        // its markers is dragged, so the picture moves with the mouse at redraw cost.
        let markers = self.map_markers(project, id, true);
        let source_at =
            |o: i64| project.warp_output_to_source(id, markers.as_deref().unwrap_or(&[]), o);
        let warp = markers.is_some().then(|| Warp {
            source_at: &source_at,
            played: project.played_media_length_of(id),
        });
        let wave = self.peaks.columns(
            b,
            window,
            frames,
            from,
            to,
            wh,
            view.is_waveform_mono(),
            &sample_at,
            &tint,
            warp.as_ref(),
        )?;
        let alpha = if b.get(key::MUTED).to_bool() {
            0.45
        } else {
            0.9
        };
        let picture =
            spectrogram_picture(&wave, wh.round().max(0.0) as u32, range.0, range.1, alpha)
                .map(|p| (p, range));
        Some(WaveDraw {
            x: (f64::from(from) - left) as f32,
            y: wy,
            h: wh,
            wave,
            picture,
        })
    }

    /// The ghost of a take slid out of its comp onto this track's base lane, as C++ draws it
    /// (`dropTargetTrack == i`): on every kind of lane, a frozen one included, so it is built
    /// beside the lane's own drawing, not inside the part a frozen lane skips. It uses the
    /// ordinary clip model and painter at the target base lane.
    fn take_drop_ghost(
        &mut self,
        project: &Project,
        view: &ViewState,
        lane: &LaneRow,
        block: &impl Fn(u32, Uuid, &Preview, u32, bool, String, ClipKind, (i32, i32)) -> Option<ClipBox>,
    ) -> Option<ClipBox> {
        let (track_id, track_colour) = {
            let t = &self.rows.tracks[lane.index];
            (t.id, t.colour)
        };
        let edit = self.take_edit.as_ref().filter(|edit| {
            edit.moved
                && matches!(
                    edit.away,
                    Some(crate::take_edit::SlideTarget::Track(id)) if id == track_id
                )
        })?;
        let edit = (edit.hit.take, edit.now);
        let take = project.graph().get_box(edit.0)?;
        let preview = Preview {
            start: edit.1.start,
            length: edit.1.length,
            offset: edit.1.offset,
            fade_in: edit.1.fade_in,
            fade_out: edit.1.fade_out,
            gain: edit.1.gain,
            track: lane.index,
        };
        let curves = (
            curve(take, key::FADE_IN_CURVE),
            curve(take, key::FADE_OUT_CURVE),
        );
        let mut ghost = block(
            track_colour,
            edit.0,
            &preview,
            0,
            take.get(key::MUTED).to_bool(),
            take.get(key::NAME).to_text(),
            ClipKind::Audio,
            curves,
        )?;
        let (top, y0) = (self.scroll_y, f64::from(lane.top));
        // Unlike an ordinary track clip's inset, C++ previews this particular drop at y + 1
        // across the base lane's full inner height.
        ghost.y = (y0 - top + 1.0) as f32;
        ghost.h = (lane.base - 2).max(0) as f32;
        let band = (lane.top + 1, lane.top + lane.base - 1);
        Some(self.dress_ghost(project, view, ghost, edit.1, band, curves, track_id))
    }

    /// A drop's ghost as C++ draws it (`drawClip` inside `beginTransparencyLayer (0.6f)`): the
    /// clip `ghost` (its id, rect, fades, name, colour set) given the rest of an ordinary clip's
    /// drawing -- its gain line by the clip's own rule in the content rows `band`, its fade curves,
    /// its waveform through `window` -- and faded to 0.6. One look for the ghost of a take slid
    /// onto a track and of a clip or take aimed at an open folder.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn dress_ghost(
        &mut self,
        project: &Project,
        view: &ViewState,
        mut ghost: ClipBox,
        window: Window,
        band: (i32, i32),
        curves: (i32, i32),
        track: Uuid,
    ) -> ClipBox {
        let top = self.scroll_y;
        ghost.selected = false;
        ghost.opacity = 0.6;
        ghost.spectral_body = project.resolved_waveform_display(ghost.id) != WaveformDisplay::Plain;
        ghost.gain_line = (
            (f64::from(gain_line_y(window.gain, band.0, band.1)) - top) as f32,
            gain_line_alpha(window.gain, false, ghost.muted),
        );
        ghost.fade_paths = fade_paths(ghost.x, ghost.y, ghost.w, ghost.h, ghost.fades, curves);
        ghost.wave = project.graph().get_box(ghost.id).and_then(|b| {
            self.wave_draw(
                project,
                view,
                b,
                ghost.id,
                window,
                ghost.y,
                ghost.h,
                None,
                Some(track),
            )
        });
        ghost
    }

    /// The lanes: their bands, the grid, the clips on screen with their waveforms and notes.
    pub fn lanes_scene(&mut self, project: &Project, view: &ViewState) -> LanesScene {
        self.warp_bands.clear();
        self.peaks.begin_paint();
        let mut s = LanesScene {
            lines: self.grid(view, true, true),
            grid_over_clips: view.is_grid_over_clips(),
            ..Default::default()
        };
        let top = self.scroll_y;
        let bottom = self.scroll_y + self.height;
        let tc = project.time_conv();
        let g = project.graph();
        let ppb = view.pixels_per_beat();
        let left = self.scroll_x;
        let right = self.scroll_x + self.width;
        let tempo = self.tempo.clone();
        let seconds_x = |samples: i64| tempo.time_to_beat(tc.to_seconds(samples)) * ppb;
        let drag = self.clip_drag.clone();
        // A move or a trim shows the crossfades its release would set.
        let xfades = self.crossfade_preview(project, view);
        // A move across lanes draws other tracks' clips in this one: every track is asked.
        let crossing = drag.as_ref().is_some_and(|d| d.moved && d.lane_delta != 0);
        let lanes = self.lanes().to_vec();
        let silenced = self.silenced();
        for lane in &lanes {
            let (y0, y1) = (f64::from(lane.top), f64::from(lane.top + lane.height));
            if y1 <= top || y0 >= bottom {
                continue;
            }
            if silenced.contains_key(&self.rows.tracks[lane.index].id) {
                s.silenced.push(((y0 - top) as f32, lane.height as f32));
            }
            if let Some(f) = self.folder_summary(project, view, lane) {
                s.folder_summaries.push(f);
            }
            // A clip fills the base lane, 4 px in from the top and 6 from the bottom.
            let (cy, ch) = ((y0 - top + 4.0) as f32, (lane.base - 10) as f32);
            let block = |track_colour: u32,
                         id: Uuid,
                         p: &Preview,
                         colour: u32,
                         muted: bool,
                         name: String,
                         kind,
                         curves: (i32, i32)| {
                let (x0, x1) = (seconds_x(p.start), seconds_x(p.start + p.length));
                let fades = (
                    (seconds_x(p.start + p.fade_in) - x0) as f32,
                    (x1 - seconds_x(p.start + p.length - p.fade_out)) as f32,
                );
                let x0 = x0.max(0.0);
                let gain_line = {
                    let y = gain_line_y(p.gain, lane.top + 4, lane.top + lane.base - 6);
                    let held = drag
                        .as_ref()
                        .is_some_and(|d| d.moved && d.hit.zone == ClipZone::Gain && d.hit.id == id);
                    (
                        (f64::from(y) - top) as f32,
                        gain_line_alpha(p.gain, held, muted),
                    )
                };
                (x1 > x0 && x1 >= left && x0 <= right).then(|| ClipBox {
                    gain_line,
                    id,
                    x: (x0 - left) as f32,
                    y: cy,
                    w: (x1 - x0) as f32,
                    h: ch,
                    colour: if colour != 0 { colour } else { track_colour },
                    muted,
                    name,
                    kind,
                    selected: if kind == ClipKind::Comp {
                        view.is_comp_selected(id)
                    } else {
                        view.is_clip_selected(id)
                    },
                    wave: None,
                    notes: Vec::new(),
                    fade_paths: fade_paths(
                        (x0 - left) as f32,
                        cy,
                        (x1 - x0) as f32,
                        ch,
                        fades,
                        curves,
                    ),
                    fades,
                    disclosure: None,
                    loop_badge: None,
                    badges: crate::arrangement::ClipBadges {
                        gain: crate::arrangement::clip_gain_label(p.gain),
                        muted,
                        ..Default::default()
                    },
                    loop_edges: Vec::new(),
                    warp: None,
                    comp: None,
                    spectral_body: false,
                    media_missing: kind == ClipKind::Audio && project.is_clip_media_missing(id),
                    opacity: 1.0,
                })
            };
            let ghost = self.take_drop_ghost(project, view, lane, &block);
            // A frozen track shows its render instead of its clips.
            if let Some(f) = self.frozen_lane(project, view, lane) {
                s.frozen.push(f);
                s.track_ghost = ghost;
                continue;
            }
            s.bands.push(LaneBand {
                y: (y0 - top) as f32,
                height: lane.height as f32,
                even: lane.row % 2 == 0,
            });
            if lane.small {
                continue;
            }
            let sources: Vec<usize> = if crossing {
                (0..self.rows.tracks.len()).collect()
            } else {
                vec![lane.index]
            };
            for src in sources {
                let track = TrackRef {
                    id: self.rows.tracks[src].id,
                    colour: self.rows.tracks[src].colour,
                };
                // Where each clip is drawn: once, or where it is and where its copy would land.
                let previews = |id, kind, w: Window| {
                    let p = Preview {
                        start: w.start,
                        length: w.length,
                        offset: w.offset,
                        fade_in: w.fade_in,
                        fade_out: w.fade_out,
                        gain: w.gain,
                        track: src,
                    };
                    let mut ps = drag
                        .as_ref()
                        .map_or(vec![p], |d| d.previews(project, view, id, kind, p));
                    if let Some(&(fade_in, fade_out)) = xfades.get(&id) {
                        for p in &mut ps {
                            (p.fade_in, p.fade_out) = (fade_in, fade_out);
                        }
                    }
                    ps
                };
                for id in project.clip_ids(track.id) {
                    let Some(b) = g.get_box(id) else { continue };
                    for p in previews(id, ClipKind::Audio, Window::of(b, &tc)) {
                        if p.track != lane.index {
                            continue;
                        }
                        let Some(mut clip) = block(
                            track.colour,
                            id,
                            &p,
                            zonus_model::schema::colour_argb(&b.get(key::COLOUR)),
                            b.get(key::MUTED).to_bool(),
                            b.get(key::NAME).to_text(),
                            ClipKind::Audio,
                            (curve(b, key::FADE_IN_CURVE), curve(b, key::FADE_OUT_CURVE)),
                        ) else {
                            continue;
                        };
                        let window = Window {
                            start: p.start,
                            offset: p.offset,
                            length: p.length,
                            fade_in: p.fade_in,
                            fade_out: p.fade_out,
                            gain: p.gain,
                            loop_region: boxtime::loop_region(b, &tc),
                        };
                        clip.wave = self
                            .wave_draw(project, view, b, id, window, clip.y, clip.h, None, None);
                        clip.spectral_body =
                            project.resolved_waveform_display(id) != WaveformDisplay::Plain;
                        let looped = b.get(key::LOOP_ENABLED).to_bool();
                        clip.badges.reversed = b.get(key::REVERSED).to_bool();
                        clip.badges.looped = looped;
                        clip.badges.phase = b.get(key::PHASE_INVERT).to_bool();
                        clip.badges.folded = (clip.wave.as_ref())
                            .filter(|w| w.wave.lanes == 1 && w.wave.channels > 1)
                            .map_or(0, |w| w.wave.channels);
                        clip.loop_badge =
                            crate::clip_hit::loop_badge(clip.x, clip.y, clip.w, clip.h)
                                .map(|r| (r, looped));
                        // Where its cycle starts again: the part its loop names, or the source as the
                        // clip plays it from the window's offset on (`clip_loop`). Measured on the
                        // window shown, so a trim being dragged moves them with it.
                        if let Some(c) = project.clip_loop_cycle_from(id, p.offset) {
                            clip.loop_edges = (c.wraps(p.length))
                                .map(|s| (seconds_x(p.start + s) - left) as f32)
                                .collect();
                        }
                        // Its warp markers, in a band under the name (C++ `drawWarpMarkers`).
                        // While one of its markers is dragged, the previewed set, so the rates count
                        // with the mouse.
                        let x_of = |rel: i64| (seconds_x(p.start + rel) - left) as f32;
                        let rect = (clip.x, clip.y, clip.w, clip.h);
                        clip.warp =
                            self.warp_band_of(project, view, id, rect, (p.offset, p.length), &x_of);
                        s.clips.push(clip);
                    }
                }
                for id in project.comp_group_ids(track.id) {
                    let Some(b) = g.get_box(id) else { continue };
                    let start = boxtime::start(b, &tc);
                    let w = Window {
                        start,
                        offset: 0,
                        length: boxtime::loop_length(b, &tc),
                        fade_in: boxtime::fade_in(b, &tc),
                        fade_out: boxtime::fade_out(b, &tc),
                        gain: gain_of(b),
                        loop_region: None,
                    };
                    for p in previews(id, ClipKind::Comp, w) {
                        if p.track != lane.index {
                            continue;
                        }
                        let name = b.get(key::NAME).to_text();
                        let Some(mut clip) = block(
                            track.colour,
                            id,
                            &p,
                            zonus_model::schema::colour_argb(&b.get(key::COLOUR)),
                            b.get(key::MUTED).to_bool(),
                            if name.is_empty() { "Comp".into() } else { name },
                            ClipKind::Comp,
                            (
                                project.comp_fade_curve(id, true),
                                project.comp_fade_curve(id, false),
                            ),
                        ) else {
                            continue;
                        };
                        let expanded = b.get(key::COMP_EXPANDED).to_bool();
                        clip.disclosure =
                            self.comp_disclosure(project, view, id, lane.top)
                                .map(|(x, y)| {
                                    (
                                        (f64::from(x) - left) as f32,
                                        (f64::from(y) - top) as f32,
                                        expanded,
                                    )
                                });
                        clip.comp = self.comp_body(project, view, id, &p, clip.y, clip.h);
                        s.clips.push(clip);
                    }
                }
                for id in project.midi_clip_ids(track.id) {
                    let Some(c) = project.midi_clip(id) else {
                        continue;
                    };
                    let sample = |t| sample_for_tick(t, tc.rate(), |b| tempo.beat_to_time(b));
                    let (s0, s1) = (
                        sample(c.timeline_start_tick),
                        sample(c.timeline_start_tick + c.window_length_ticks),
                    );
                    let part = |t: i64| {
                        ((s1 - s0) as f64 * t as f64 / c.window_length_ticks.max(1) as f64) as i64
                    };
                    let w = Window {
                        start: s0,
                        offset: 0,
                        length: s1 - s0,
                        fade_in: part(c.fade_in_ticks),
                        fade_out: part(c.fade_out_ticks),
                        gain: c.gain,
                        loop_region: None,
                    };
                    for p in previews(id, ClipKind::Midi, w) {
                        if p.track != lane.index {
                            continue;
                        }
                        let Some(mut clip) = block(
                            track.colour,
                            id,
                            &p,
                            c.colour,
                            c.muted,
                            c.name.clone(),
                            ClipKind::Midi,
                            (c.fade_in_curve, c.fade_out_curve),
                        ) else {
                            continue;
                        };
                        // A moved clip carries its notes along; a trimmed one shows more or fewer.
                        let shift = if p.length == w.length {
                            seconds_x(p.start) - seconds_x(s0)
                        } else {
                            0.0
                        };
                        let tick_x = |t: i64| ticks_to_beats(t) * ppb;
                        clip.notes =
                            midi_notes(&c, clip.y, clip.h, &|t| (tick_x(t) + shift - left) as f32);
                        clip.loop_badge =
                            crate::clip_hit::loop_badge(clip.x, clip.y, clip.w, clip.h)
                                .map(|r| (r, c.loop_length_ticks > 0));
                        clip.badges.reversed = c.reversed;
                        clip.badges.looped = c.loop_length_ticks > 0;
                        // One cycle is a span of ticks on the arrangement's own axis; a drag moves the
                        // seams with the clip, and a trim shows the repeats it reaches.
                        if c.loop_length_ticks > 0 {
                            let (l, moved) = (c.loop_length_ticks, p.start - s0);
                            clip.loop_edges = (1..)
                                .map(|k| sample(c.timeline_start_tick + k * l) + moved)
                                .take_while(|&at| at < p.start + p.length)
                                .map(|at| (seconds_x(at) - left) as f32)
                                .collect();
                        }
                        s.clips.push(clip);
                    }
                }
            }
            if ghost.is_some() {
                s.track_ghost = ghost;
            }
            // The track's open take folders, under its own lane.
            let folds = self.rows.tracks[lane.index].folds.clone();
            for f in &folds {
                if let Some((draw, takes)) = self.fold_scene(project, view, lane, f) {
                    s.folds.push(draw);
                    s.clips.extend(takes);
                }
            }
        }
        self.new_track_placeholders(project, view, &mut s);
        s.marquee = self.marquee.as_ref().and_then(|m| m.rect(self));
        s
    }
}
