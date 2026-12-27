//! A smart-tool gesture on a clip (the C++ `ArrangementView` clip drag: `mouseDown`'s selection,
//! `mouseDrag`'s arithmetic, `commitClipDrag`): what a press selects, where the drag has taken the
//! clip or its edge, the preview the lanes draw meanwhile, and the one undoable edit the release
//! makes. Everything is in samples, the unit the ruler and the snap speak; a MIDI clip's ticks are
//! converted where its edit is written.

use zonus_box::Uuid;
use zonus_model::boxtime;
use zonus_model::project::{MidiClipPlacement, Project};
use zonus_model::timeline_mapping::{sample_for_tick, tick_for_sample};

use crate::arrangement::{Arrangement, ClipKind};
use crate::clip_hit::{ClipHit, ClipZone, PlayheadSnap, gain_from_y, spans};
use crate::view_state::ViewState;

/// A trim keeps at least this much of a clip (`kMinLen`).
pub const MIN_CLIP_LEN: i64 = 64;
/// Pixels the pointer must move before a press becomes a drag.
const DRAG_THRESHOLD: f64 = 3.0;

/// One clip drag, from the press to the release.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipDrag {
    pub hit: ClipHit,
    /// The press in viewport pixels, for detecting movement independently of scrolling.
    pointer_origin: (f32, f32),
    /// Where it was pressed, and where the drag was last worked out, in content pixels.
    start: (f64, f64),
    last: (f64, f64),
    orig_start: i64,
    orig_length: i64,
    orig_offset: i64,
    /// How far the source lets the right edge go; None for a clip that has none to run out of (a
    /// comp region, a MIDI clip, a looped clip).
    room_right: Option<i64>,
    orig_fade: i64,
    fade_curve: i32,
    /// The source's length past the window's end, looped or not: what bounds a roll.
    source_after: i64,
    /// A roll's right clip: its offset and length as they were.
    neighbor_offset: i64,
    neighbor_length: i64,
    /// A gain drag: the band the line moves in (content y) and the level it has reached.
    gain_band: (i32, i32),
    pub gain: f32,
    /// The view's lanes top to bottom, as track indices, and the grabbed clip's row among them.
    order: Vec<usize>,
    from_row: Option<usize>,
    /// The drag's result so far: samples (a move, an edge, a fade's length) and lanes.
    pub delta: i64,
    pub lane_delta: i64,
    /// A single plain audio clip over an open comp folder: the comp and the row it would become a
    /// take on (-1: the folder's strip, a new row). C++ `dropTargetComp` / `dropTargetLane`.
    pub drop_take: Option<(Uuid, i32)>,
    pub moved: bool,
    /// ⌘/⇧ on a clip already selected: taken out only by a release that did not drag.
    pending_deselect: Option<Uuid>,
    /// A plain press on the name of a clip that was already selected: a release that did not
    /// drag names it (C++ `ClickToEdit`).
    rename: bool,
    /// Tracks the drop would add below the last one (the person's request of 2026-10-27, Rust
    /// only): the pointer below the lanes takes the grabbed clip's row there, and each row of the
    /// selection past the last track needs a new one. The lanes show a placeholder for each.
    pub new_tracks: usize,
    /// The `drag.copy` role held (Rust only, the person's request of 2026-10-27): a body drag
    /// copies the selected clips there and leaves them where they were. Taken from the modifiers
    /// as they change, so it may be pressed after the drag began.
    copy: bool,
}

/// What a release did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Release {
    /// A press on a body that never moved: the app locates the playhead there.
    Click {
        at: i64,
    },
    /// A second plain click on the name of the selected clip: the app opens its name field.
    Rename(Uuid),
    /// An edit was made (one undo step), or none was needed.
    Edited,
    Nothing,
}

/// What the lanes draw for one clip while a drag is on: its window, its fades, its gain and the
/// track it shows on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preview {
    pub start: i64,
    pub length: i64,
    pub offset: i64,
    pub fade_in: i64,
    pub fade_out: i64,
    pub gain: f32,
    pub track: usize,
}

impl ClipDrag {
    /// A press on `hit` at viewport (x, y): selects as C++ `selectClipOnPress` does and starts the
    /// gesture. ⌘ or ⇧ adds an unselected clip at once (so the extended group drags) and defers
    /// taking out a selected one to a release that did not drag.
    pub fn press(
        a: &Arrangement,
        project: &Project,
        view: &mut ViewState,
        hit: ClipHit,
        x: f32,
        y: f32,
        add: bool,
    ) -> Self {
        let comp = hit.kind == ClipKind::Comp;
        let selected = if comp {
            view.is_comp_selected(hit.id)
        } else {
            view.is_clip_selected(hit.id)
        };
        let mut pending_deselect = None;
        // On the name strip, the body's top 15 px.
        let on_name = a
            .lanes()
            .iter()
            .find(|l| l.index == hit.track)
            .is_some_and(|l| {
                let cy = f64::from(y) + a.scroll_y;
                let top = f64::from(l.top + 4);
                hit.zone == ClipZone::Body && cy >= top && cy < top + 15.0
            });
        let rename = !add && selected && on_name;
        if add {
            if selected {
                pending_deselect = Some(hit.id);
            } else if comp {
                view.toggle_comp_selection(hit.id);
            } else {
                view.toggle_clip_selection(hit.id);
            }
        } else if !selected {
            if comp {
                view.set_selection(Vec::new(), vec![hit.id]);
            } else {
                view.select_clip(hit.id);
            }
        }
        view.select_track(project.tracks().get(hit.track).copied());

        let tc = project.time_conv();
        let span = project
            .tracks()
            .get(hit.track)
            .and_then(|t| spans(project, *t).into_iter().find(|s| s.id == hit.id));
        let (orig_start, orig_length) = span.map_or((0, 0), |s| (s.start, s.end - s.start));
        let (mut orig_offset, mut room_right, mut source_after) = (0, None, 0);
        let (mut orig_fade, mut fade_curve) = (0, 1);
        if let Some(s) = span {
            orig_fade = if hit.zone == ClipZone::FadeOut {
                s.fade_out
            } else {
                s.fade_in
            };
        }
        match hit.kind {
            ClipKind::Audio => {
                if let Some(b) = project.graph().get_box(hit.id) {
                    orig_offset = boxtime::offset(b, &tc);
                    let looped = b.get(zonus_model::schema::key::LOOP_ENABLED).to_bool();
                    // The source as the clip plays it: a stretched clip's is its stretched length.
                    let source = project.played_media_length_of(hit.id);
                    source_after = (source - orig_offset - orig_length).max(0);
                    if !looped {
                        room_right = Some(source_after);
                    }
                    let k = if hit.zone == ClipZone::FadeOut {
                        zonus_model::schema::key::FADE_OUT_CURVE
                    } else {
                        zonus_model::schema::key::FADE_IN_CURVE
                    };
                    fade_curve = if b.has(k) { b.get(k).to_int() } else { 1 };
                }
            }
            ClipKind::Comp => {
                fade_curve = project.comp_fade_curve(hit.id, hit.zone != ClipZone::FadeOut);
            }
            ClipKind::Midi => {}
        }
        let (mut neighbor_offset, mut neighbor_length) = (0, 0);
        if let Some(b) = hit.neighbor.and_then(|n| project.graph().get_box(n)) {
            neighbor_offset = boxtime::offset(b, &tc);
            neighbor_length = boxtime::length(b, &tc);
        }
        let lane = a.lanes().iter().find(|l| l.index == hit.track);
        let gain_band = lane.map_or((0, 1), |l| (l.top + 4, l.top + l.base - 6));
        let order: Vec<usize> = a.lanes().iter().map(|l| l.index).collect();
        let from_row = order.iter().position(|&i| i == hit.track);
        Self {
            hit,
            pointer_origin: (x, y),
            start: (f64::from(x) + a.scroll_x, f64::from(y) + a.scroll_y),
            last: (f64::from(x) + a.scroll_x, f64::from(y) + a.scroll_y),
            orig_start,
            orig_length,
            orig_offset,
            room_right,
            orig_fade,
            fade_curve,
            source_after,
            neighbor_offset,
            neighbor_length,
            gain_band,
            gain: span.map_or(1.0, |s| s.gain),
            order,
            from_row,
            delta: 0,
            lane_delta: 0,
            drop_take: None,
            moved: false,
            pending_deselect,
            rename,
            new_tracks: 0,
            copy: false,
        }
    }

    /// The k-th new track (from 0) an item on track `index` lands on, when this drag takes it
    /// past the last lane; None when it lands on a track that is there.
    pub fn new_row_of(&self, index: usize) -> Option<usize> {
        let row = self.order.iter().position(|&i| i == index)? as i64 + self.lane_delta;
        (row >= self.order.len() as i64).then(|| (row - self.order.len() as i64) as usize)
    }

    /// The rows of the selection a body drag takes along, in the view's order.
    fn selection_rows(&self, project: &Project, view: &ViewState) -> Vec<usize> {
        let index = |id: Uuid| {
            (project.track_index_of_clip(id))
                .or_else(|| project.track_index_of_midi_clip(id))
                .or_else(|| project.track_index_of_comp(id))
        };
        (view.selected_clips().iter().chain(view.selected_comps()))
            .chain(std::iter::once(&self.hit.id))
            .filter_map(|id| index(*id))
            .filter_map(|i| self.order.iter().position(|&o| o == i))
            .collect()
    }

    /// The `drag.copy` role held or let go; whether that changed what the drag does.
    pub fn set_copy(&mut self, on: bool) -> bool {
        if self.copy == on {
            return false;
        }
        let was = self.copying();
        self.copy = on;
        // A copy is laid out on the lanes; it does not fold into a take folder.
        if self.copying() {
            self.drop_take = None;
        }
        was != self.copying()
    }

    /// Whether the drag copies now: its body moved with the role held, from an audio or MIDI clip
    /// (a comp region is not a thing the clipboard copies; it moves as before).
    pub fn copying(&self) -> bool {
        self.copy
            && self.moved
            && self.hit.zone == ClipZone::Body
            && self.hit.kind != ClipKind::Comp
    }

    /// The pointer at viewport (x, y): the drag's delta again (C++ `mouseDrag`). `free` inverts the
    /// view's snap (⌘); `playhead` is a snap target only while the transport is stopped. False
    /// while the press has not yet become a drag, and when the pointer has not moved a whole pixel
    /// since the drag was last worked out: letting go of ⌘ before the button must not snap what
    /// was placed freely.
    #[allow(clippy::too_many_arguments)]
    pub fn drag_to(
        &mut self,
        a: &Arrangement,
        project: &Project,
        view: &ViewState,
        x: f32,
        y: f32,
        free: bool,
        playhead: Option<PlayheadSnap>,
    ) -> bool {
        let dx = f64::from(x) - f64::from(self.pointer_origin.0);
        let dy = f64::from(y) - f64::from(self.pointer_origin.1);
        if !self.moved && dx.hypot(dy) < DRAG_THRESHOLD {
            return false;
        }
        let (cx, cy) = (f64::from(x) + a.scroll_x, f64::from(y) + a.scroll_y);
        if self.moved && (cx - self.last.0).abs() < 1.0 && (cy - self.last.1).abs() < 1.0 {
            return false;
        }
        self.moved = true;
        self.last = (cx, cy);
        let snap_on = view.is_snap_enabled() != free;
        let snap = |s| a.snap_sample(project, view, s, snap_on, playhead, self.hit.id);
        let raw = a.sample_at_x(project, view, cx) - a.sample_at_x(project, view, self.start.0);
        let (start, len) = (self.orig_start, self.orig_length);
        let end = start + len;
        self.delta = match self.hit.zone {
            // A click's control: a drag from it does nothing (C++ `ArrangementViewDrag`).
            ClipZone::LoopToggle => 0,
            ClipZone::Body => {
                // Rows on screen, not track indices: under a layout that reorders lanes, or with a
                // hidden track between two, an index delta would scatter the selection.
                if let (Some(over), Some(from)) = (a.lane_at(y), self.from_row)
                    && let Some(row) = self.order.iter().position(|&i| i == over.index)
                    && project
                        .tracks()
                        .get(over.index)
                        .and_then(|t| project.caps(*t))
                        .is_some_and(|c| c.allows_clips())
                {
                    self.lane_delta = row as i64 - from as i64;
                } else if let Some(from) = self.from_row
                    && a.lane_at(y).is_none()
                    && a.lanes()
                        .last()
                        .is_some_and(|l| cy >= f64::from(l.top + l.height))
                {
                    // Below the last lane: the grabbed clip's row is the first new track.
                    self.lane_delta = self.order.len() as i64 - from as i64;
                }
                let last = self.order.len() as i64 - 1;
                self.new_tracks = (self.selection_rows(project, view).iter())
                    .map(|&r| r as i64 + self.lane_delta - last)
                    .max()
                    .unwrap_or(0)
                    .max(0) as usize;
                let d = snap(start + raw) - start;
                self.drop_take = if self.copy || self.new_tracks > 0 {
                    None
                } else {
                    self.take_target(a, project, view, x, y, start + d)
                };
                d
            }
            ClipZone::TrimLeft => {
                let d = snap(start + raw) - start;
                // An audio clip cannot reveal what is before its source; a region or a MIDI clip
                // only stops at zero.
                let lo = if self.hit.kind == ClipKind::Audio {
                    -self.orig_offset
                } else {
                    -start
                };
                d.clamp(lo, len - MIN_CLIP_LEN)
            }
            ClipZone::TrimRight => {
                let d = snap(end + raw) - end;
                match self.room_right {
                    Some(room) => d.clamp(MIN_CLIP_LEN - len, room.max(MIN_CLIP_LEN - len)),
                    None => d.max(MIN_CLIP_LEN - len),
                }
            }
            ClipZone::FadeIn => (snap(start + self.orig_fade + raw) - start).clamp(0, len),
            ClipZone::FadeOut => (end - snap(end - self.orig_fade + raw)).clamp(0, len),
            ClipZone::Roll => {
                // The shared boundary: the left clip may not shrink past the minimum or run past
                // its source; the right one may not reveal before its source or shrink past it.
                let lo = (MIN_CLIP_LEN - len).max(-self.neighbor_offset);
                let hi = self.source_after.min(self.neighbor_length - MIN_CLIP_LEN);
                if lo <= hi {
                    (snap(end + raw) - end).clamp(lo, hi)
                } else {
                    0
                }
            }
            ClipZone::Gain => {
                // Vertical, never snapped.
                self.gain = gain_from_y(cy.floor() as i32, self.gain_band.0, self.gain_band.1);
                0
            }
        };
        true
    }

    /// Whether clip `id` of `kind` moves with this drag: the selection, while its body is dragged.
    pub(crate) fn moves(&self, view: &ViewState, id: Uuid, kind: ClipKind) -> bool {
        self.moved
            && self.hit.zone == ClipZone::Body
            && (id == self.hit.id
                || if kind == ClipKind::Comp {
                    view.is_comp_selected(id)
                } else {
                    view.is_clip_selected(id)
                })
    }

    /// Where clip `id` is drawn now, given `p`, how it is stored.
    pub fn preview(
        &self,
        project: &Project,
        view: &ViewState,
        id: Uuid,
        kind: ClipKind,
        mut p: Preview,
    ) -> Preview {
        if !self.moved {
            return p;
        }
        // Aimed at an open folder it is not moving but folding in: it stays where it is, and the
        // folder's ghost is the only preview (C++ `dropTargetComp == nullptr`).
        if self.moves(view, id, kind) && self.drop_take.is_none() {
            p.start = (p.start + self.delta).max(0);
            // A track not there yet: not in any lane, but in its placeholder (`new_track_ghosts`).
            p.track = if self.new_row_of(p.track).is_some() {
                usize::MAX
            } else {
                project.lane_target(&self.order, p.track, self.lane_delta)
            };
            return p;
        }
        if self.hit.zone == ClipZone::Roll && Some(id) == self.hit.neighbor {
            p.start += self.delta;
            p.offset += self.delta;
            p.length -= self.delta;
            return p;
        }
        if id != self.hit.id {
            return p;
        }
        match self.hit.zone {
            ClipZone::TrimLeft => {
                p.start += self.delta;
                p.offset += self.delta;
                p.length -= self.delta;
            }
            ClipZone::TrimRight => p.length += self.delta,
            ClipZone::FadeIn => p.fade_in = self.delta,
            ClipZone::FadeOut => p.fade_out = self.delta,
            ClipZone::Roll => p.length += self.delta,
            ClipZone::Gain => p.gain = self.gain,
            ClipZone::Body | ClipZone::LoopToggle => {}
        }
        p
    }

    /// Where clip `id` is drawn now: once, or -- copying, for a clip the drag takes along -- where
    /// it is and where its copy would land. A comp region stays where it is while copying.
    pub fn previews(
        &self,
        project: &Project,
        view: &ViewState,
        id: Uuid,
        kind: ClipKind,
        p: Preview,
    ) -> Vec<Preview> {
        if !self.copying() || !self.moves(view, id, kind) {
            return vec![self.preview(project, view, id, kind, p)];
        }
        if kind == ClipKind::Comp {
            return vec![p];
        }
        vec![p, self.preview(project, view, id, kind, p)]
    }

    /// The selection moved by the drag over the rows of `order`, one undo step: the clips, the
    /// comps, and the MIDI clips placed through samples, so a group under a tempo change stays
    /// together.
    fn move_body(&self, project: &mut Project, view: &ViewState, order: &[usize]) {
        let d = self.delta;
        let rate = project.time_conv().rate();
        let tempo = project.tempo_map();
        let ticks = |s: i64| tick_for_sample(s, rate, |t| tempo.time_to_beat(t));
        let mut midi = Vec::new();
        for (i, t) in project.tracks().iter().enumerate() {
            for id in project.midi_clip_ids(*t) {
                let Some(c) = project.midi_clip(id) else {
                    continue;
                };
                if !self.moves(view, id, ClipKind::Midi) {
                    continue;
                }
                let s = sample_for_tick(c.timeline_start_tick, rate, |b| tempo.beat_to_time(b));
                let target = project.lane_target(order, i, self.lane_delta);
                midi.push(MidiClipPlacement {
                    clip: id,
                    timeline_start_tick: ticks((s + d).max(0)).max(0),
                    window_offset_tick: c.window_offset_tick,
                    window_length_ticks: c.window_length_ticks,
                    target_track: if target != i {
                        project.tracks()[target]
                    } else {
                        Uuid::nil()
                    },
                });
            }
        }
        let clips: Vec<Uuid> = view.selected_clips().to_vec();
        let comps: Vec<Uuid> = view.selected_comps().to_vec();
        project.move_selection(&clips, &comps, d, self.lane_delta, order, &midi);
    }

    /// Where the clip would land as a take while it is aimed at an open folder: the comp, its row
    /// (-1 the folder's strip, a new row), and the timeline span it would cover there.
    pub fn take_landing(&self) -> Option<(Uuid, i32, i64, i64)> {
        let (comp, row) = self.drop_take?;
        Some((comp, row, self.orig_start + self.delta, self.orig_length))
    }

    /// Where a dragged clip landing at `land` would become a take (C++ `mouseDrag`): only a single
    /// plain AUDIO clip -- a take is audio, and a MIDI clip over a folder is simply being moved --
    /// on an open folder's strip (a new row), or on a row free over the landing range.
    #[allow(clippy::too_many_arguments)]
    fn take_target(
        &self,
        a: &Arrangement,
        project: &Project,
        view: &ViewState,
        x: f32,
        y: f32,
        land: i64,
    ) -> Option<(Uuid, i32)> {
        let single = view.selected_comps().is_empty() && view.selected_clips() == [self.hit.id];
        if self.hit.kind != ClipKind::Audio || !single {
            return None;
        }
        let lane = *a.lane_at(y)?;
        if let Some(f) = (a.rows.tracks[lane.index].folds.iter())
            .find(|f| a.on_new_row_strip(project, view, f.comp, x, y))
        {
            return Some((f.comp, -1));
        }
        let (cg, l) = a.take_lane_at(project, view, x, y)?;
        project
            .take_row_is_free(cg, l, land, land + self.orig_length)
            .then_some((cg, l))
    }

    /// The release: the one undoable edit the drag made (C++ `commitClipDrag`), or the deferred
    /// ⌘/⇧ deselect of a press that never moved. `free` inverts the snap of a click's locate.
    pub fn release(
        self,
        a: &Arrangement,
        project: &mut Project,
        view: &mut ViewState,
        free: bool,
    ) -> Release {
        if !self.moved {
            if let Some(id) = self.pending_deselect {
                if self.hit.kind == ClipKind::Comp {
                    view.toggle_comp_selection(id);
                } else {
                    view.toggle_clip_selection(id);
                }
            }
            if self.rename {
                return Release::Rename(self.hit.id);
            }
            return if self.hit.zone == ClipZone::Body {
                let at = a.sample_at_x(project, view, self.start.0);
                let snap = view.is_snap_enabled() != free;
                Release::Click {
                    at: a.snap_sample(project, view, at, snap, None, self.hit.id),
                }
            } else {
                Release::Nothing
            };
        }
        let d = self.delta;
        let rate = project.time_conv().rate();
        let tempo = project.tempo_map();
        let ticks = |s: i64| tick_for_sample(s, rate, |t| tempo.time_to_beat(t));
        match (self.hit.zone, self.hit.kind) {
            (ClipZone::LoopToggle, _) => return Release::Nothing,
            // Copied: the selected clips laid out where they were dragged, the originals left;
            // the copies become the selection.
            (ClipZone::Body, _) if self.copying() => {
                if d == 0 && self.lane_delta == 0 {
                    return Release::Nothing;
                }
                let ids: Vec<Uuid> = view.selected_clips().to_vec();
                let (n, ld) = (self.new_tracks, self.lane_delta);
                // Below the last track: the tracks it lands on made first, in the same step.
                let made = project.with_new_tracks(n, &self.order, |p, order| {
                    p.copy_clips_by(&ids, d, ld, order)
                });
                if made.is_empty() {
                    return Release::Nothing;
                }
                view.select_clips(made);
            }
            // Onto an open folder: it becomes a take there, one undo step (its track is kept).
            (ClipZone::Body, _) if self.drop_take.is_some() => {
                let (cg, lane) = self.drop_take.unwrap_or_default();
                project.move_clip_to_comp_as_take(self.hit.id, cg, lane, self.orig_start + d);
            }
            (ClipZone::Body, _) => {
                if d == 0 && self.lane_delta == 0 {
                    return Release::Nothing;
                }
                let v: &ViewState = view;
                // Below the last track: the tracks it lands on made first, in the same step.
                project.with_new_tracks(self.new_tracks, &self.order, |p, order| {
                    self.move_body(p, v, order);
                });
            }
            (ClipZone::TrimLeft | ClipZone::TrimRight | ClipZone::Roll, _) if d == 0 => {
                return Release::Nothing;
            }
            (ClipZone::Roll, _) => {
                let Some(right) = self.hit.neighbor else {
                    return Release::Nothing;
                };
                let boundary = self.orig_start + self.orig_length + d;
                project.roll_clip_boundary(self.hit.id, right, boundary);
            }
            (ClipZone::Gain, ClipKind::Audio) => project.set_clip_gain(self.hit.id, self.gain),
            (ClipZone::Gain, ClipKind::Comp) => project.set_comp_gain(self.hit.id, self.gain),
            (ClipZone::Gain, ClipKind::Midi) => project.set_midi_clip_gain(self.hit.id, self.gain),
            (ClipZone::TrimLeft, ClipKind::Audio) => project.trim_clip(
                self.hit.id,
                self.orig_start + d,
                self.orig_offset + d,
                self.orig_length - d,
            ),
            (ClipZone::TrimRight, ClipKind::Audio) => project.trim_clip(
                self.hit.id,
                self.orig_start,
                self.orig_offset,
                self.orig_length + d,
            ),
            (ClipZone::TrimLeft, ClipKind::Comp) => project.trim_comp(self.hit.id, d, true),
            (ClipZone::TrimRight, ClipKind::Comp) => project.trim_comp(self.hit.id, d, false),
            (ClipZone::TrimLeft | ClipZone::TrimRight, ClipKind::Midi) => {
                let Some(c) = project.midi_clip(self.hit.id) else {
                    return Release::Nothing;
                };
                // A left trim moves the start and the window together: a span, measured where it
                // starts so a tempo ramp does not make it two lengths.
                let span = |at: i64, n: i64| ticks(at + n) - ticks(at);
                let p = if self.hit.zone == ClipZone::TrimLeft {
                    let t = span(self.orig_start, d);
                    MidiClipPlacement {
                        clip: self.hit.id,
                        timeline_start_tick: c.timeline_start_tick + t,
                        window_offset_tick: c.window_offset_tick + t,
                        window_length_ticks: c.window_length_ticks - t,
                        target_track: Uuid::nil(),
                    }
                } else {
                    MidiClipPlacement {
                        clip: self.hit.id,
                        timeline_start_tick: c.timeline_start_tick,
                        window_offset_tick: c.window_offset_tick,
                        window_length_ticks: c.window_length_ticks
                            + span(self.orig_start + self.orig_length, d),
                        target_track: Uuid::nil(),
                    }
                };
                project.set_midi_clip_placement(p);
            }
            (ClipZone::FadeIn, ClipKind::Audio) => {
                project.set_clip_fade_in(self.hit.id, d, self.fade_curve)
            }
            (ClipZone::FadeOut, ClipKind::Audio) => {
                project.set_clip_fade_out(self.hit.id, d, self.fade_curve)
            }
            (ClipZone::FadeIn, ClipKind::Comp) => {
                project.set_comp_fade(self.hit.id, d, self.fade_curve, true)
            }
            (ClipZone::FadeOut, ClipKind::Comp) => {
                project.set_comp_fade(self.hit.id, d, self.fade_curve, false)
            }
            (ClipZone::FadeIn | ClipZone::FadeOut, ClipKind::Midi) => {
                let Some(c) = project.midi_clip(self.hit.id) else {
                    return Release::Nothing;
                };
                let (s, e) = (self.orig_start, self.orig_start + self.orig_length);
                if self.hit.zone == ClipZone::FadeIn {
                    project.set_midi_clip_fades(
                        self.hit.id,
                        ticks(s + d) - ticks(s),
                        c.fade_out_ticks,
                    );
                } else {
                    project.set_midi_clip_fades(
                        self.hit.id,
                        c.fade_in_ticks,
                        ticks(e) - ticks(e - d),
                    );
                }
            }
        }
        Release::Edited
    }
}
