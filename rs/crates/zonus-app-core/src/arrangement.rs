//! The arrangement's view model (the logic half of the C++ `ArrangementPanel`, `ArrangementView`,
//! `TimeRuler` and `TrackHeaderColumn`): one scroll position and one viewport for the ruler, the
//! header column and the lanes, the zoom gestures, and what each strip shows in the part that is on
//! screen, in that strip's own pixels.
//!
//! **One scroll state, not four synced viewports.** C++ synced the ruler's, the tempo lane's, the
//! header column's and the lanes' viewports, and every difference between their scroll ranges --
//! a scrollbar strip on one of them -- let them part company at the end of the timeline. Here the
//! strips are as big as what they show and draw from the same offsets, so they cannot.
//!
//! Content x is in beats times pixels a beat (`music_time.rs`); content y is the stacked lanes
//! (`track_layout.rs`).

/// The boxes' ids, as the scenes name them (the views see them only through this crate).
pub use zonus_box::Uuid;
use zonus_model::boxtime;
use zonus_model::project::Project;
use zonus_model::tempo_map::{TempoMap, ticks_to_beats};

use crate::grid_lines::{GridLineKind, for_each_grid_line};
use crate::meter_bars;
use crate::metering_state::MeteringState;
use crate::track_layout::{LaneRow, TrackRows, TrackState, total_height};
use crate::track_slots::{
    Rect as SlotRect, Resolved, Slot, header_caps_of, resolve, slot_allowed, track_header_for,
};
use crate::typed_number::round_to_int;
use crate::view_state::{View, ViewState};
use crate::waveform::{PeakStore, Wave};

/// The ruler's height (`ArrangementView::rulerHeight`).
pub const RULER_HEIGHT: f32 = 28.0;
/// The band under the last lane where the header column offers to add a track; the lanes reserve
/// it too.
pub const ADD_ROW_HEIGHT: i32 = 46;
/// A child's indent per folder level, and the width of a folder's rail.
pub const INDENT_STEP: f32 = 7.0;
pub const RAIL: f32 = 4.0;
/// Air past the content's end, so there is somewhere after the last clip.
const END_AIR: f64 = 200.0;
/// 2^26 px: about 22 minutes at one sample a pixel, past which the view stops growing.
const MAX_CONTENT_WIDTH: f64 = (1u64 << 26) as f64;
/// One wheel step's zoom, as C++ zooms.
pub const ZOOM_STEP: f64 = 1.25;

/// One grid line, in the strip's own x.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridLine {
    pub x: f32,
    pub kind: GridLineKind,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RulerScene {
    pub lines: Vec<GridLine>,
    /// Each bar's number where it starts.
    pub bars: Vec<(f32, String)>,
    /// "N/D" where a meter starts or changes.
    pub meters: Vec<(f32, String)>,
    /// The loop region while looping, as x from and to.
    pub looped: Option<(f32, f32)>,
}

/// One lane's band in the lanes strip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaneBand {
    pub y: f32,
    pub height: f32,
    /// Even rows take the first shade.
    pub even: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipKind {
    Audio,
    Midi,
    /// A comp group's result.
    Comp,
}

/// What a clip's header shows after its name (C++ `paintClipHeader`): its gain, and a tile for
/// each switch that is on -- R reversed, L looped, M muted, Ø phase inverted -- and one with the
/// channels a folded waveform stands for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClipBadges {
    /// `clip_gain_label`: empty at unity.
    pub gain: String,
    pub reversed: bool,
    pub looped: bool,
    pub muted: bool,
    pub phase: bool,
    /// The channels one folded waveform lane stands for; 0 when none folded.
    pub folded: usize,
}

/// A clip's gain as its header shows it (C++ `clipGainLabel`): empty at unity, signed, floored at
/// the gain line's bottom, one decimal.
pub fn clip_gain_label(gain: f32) -> String {
    if (gain - 1.0).abs() <= 1.0e-3 {
        return String::new();
    }
    let db = if gain > 0.0 {
        (20.0 * f64::from(gain).log10()).max(crate::clip_hit::CLIP_GAIN_MIN_DB)
    } else {
        crate::clip_hit::CLIP_GAIN_MIN_DB
    };
    format!("{}{db:.1} dB", if db >= 0.0 { "+" } else { "" })
}

/// One clip's block, in the lanes strip's pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct ClipBox {
    pub id: Uuid,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Packed ARGB: the clip's own colour, else its track's.
    pub colour: u32,
    pub muted: bool,
    pub name: String,
    pub kind: ClipKind,
    pub selected: bool,
    /// An audio clip's waveform, where its summary is known.
    pub wave: Option<WaveDraw>,
    /// A MIDI clip's notes: x from, x to, y, in the strip's pixels.
    pub notes: Vec<(f32, f32, f32)>,
    /// How far its fade-in reaches from its left edge and its fade-out from its right, in pixels.
    pub fades: (f32, f32),
    /// The two fades' curves as polylines in the strip's pixels (C++ `drawFades`); empty where
    /// there is no fade.
    pub fade_paths: [Vec<(f32, f32)>; 2],
    /// Its gain line: y in the strip, and how strongly it is drawn (faint at unity).
    pub gain_line: (f32, f32),
    /// A comp result's disclosure triangle: where (strip px), and whether its folder is open.
    pub disclosure: Option<(f32, f32, bool)>,
    /// A clip's loop switch, where there is room for it (strip px), and whether it is on.
    pub loop_badge: Option<((f32, f32, f32, f32), bool)>,
    /// What its header shows after its name.
    pub badges: ClipBadges,
    /// A looped clip's seams in strip x, ascending (C++ `LoopMarks.h`): where the original ends,
    /// then each repeat's end after it. Everything right of the first is a repeat.
    pub loop_edges: Vec<f32>,
    /// An audio clip's warp-marker band, when it has markers to show (`warp_band`).
    pub warp: Option<crate::warp_band::WarpBand>,
    /// A comp result's header and body: its comps' chips, its takes, its waveform a part per
    /// segment and the splices between them.
    pub comp: Option<CompBody>,
    /// It shows coloured by frequency or a spectrogram: a dark body, its colour kept for the name
    /// strip and the left edge, so the waveform's own colours read.
    pub spectral_body: bool,
    /// Its media could not be loaded (`Project::is_clip_media_missing`): drawn as a hatched
    /// placeholder saying so, never as audio (C++ `drawClip`'s missing branch).
    pub media_missing: bool,
    /// The opacity of this preview. A take leaving a comp is drawn at C++'s 0.6 until released.
    pub opacity: f32,
}

/// What a comp result shows beyond a clip's block (C++ `drawCompStrip`, the comp header).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CompBody {
    /// Each comp's label (its name, else A, B, ...), and whether it is the one playing.
    pub chips: Vec<(String, bool)>,
    pub takes: usize,
    /// The waveform, from the take each segment plays.
    pub parts: Vec<WaveDraw>,
    pub splices: Vec<f32>,
}

/// Where a clip's waveform columns go: the first column's x, and the band they fill.
#[derive(Clone, Debug, PartialEq)]
pub struct WaveDraw {
    pub x: f32,
    pub y: f32,
    pub h: f32,
    pub wave: Wave,
    /// A spectrogram's picture over the columns, and the frequencies it spans (low, high).
    pub picture: Option<(crate::waveform::Picture, (f64, f64))>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LanesScene {
    pub bands: Vec<LaneBand>,
    pub lines: Vec<GridLine>,
    pub clips: Vec<ClipBox>,
    /// The lanes of tracks mute or solo keeps silent, greyed: y and height.
    pub silenced: Vec<(f32, f32)>,
    /// The frozen tracks' lanes on screen: their render, drawn instead of their clips.
    pub frozen: Vec<crate::frozen_lane::FrozenLane>,
    /// What each folder lane on screen holds, summarised under its own clips.
    pub folder_summaries: Vec<crate::arrangement_folder::FolderSummary>,
    /// A rubber band being dragged over empty lanes: x, y, w, h in the strip.
    pub marquee: Option<(f32, f32, f32, f32)>,
    /// The open take folders (their takes are in `clips`).
    pub folds: Vec<crate::arrangement_folds::FoldDraw>,
    /// A take slid onto a track's base lane, before the release turns it into a track clip.
    pub track_ghost: Option<ClipBox>,
    /// View > Grid Over Clips: the grid drawn faintly over the clips too.
    pub grid_over_clips: bool,
    /// The loop and punch regions over the lanes, in viewport x (`region_band`).
    pub loop_band: Option<(f32, f32)>,
    pub punch_band: Option<(f32, f32)>,
    /// Where dragged audio files would land: x, y, w, h in the strip.
    pub drop_outline: Option<(f32, f32, f32, f32)>,
    /// A clip drag below the last track: a placeholder for each track its drop would add.
    pub new_tracks: Vec<crate::arrangement_new_tracks::NewTrackBand>,
}

/// One track's header, in the header column's pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct HeaderRow {
    pub id: Uuid,
    pub y: f32,
    pub height: f32,
    pub name: String,
    pub colour: u32,
    /// Its ancestors' rails: x and colour, outermost first.
    pub rails: Vec<(f32, u32)>,
    /// Where its own colour strip starts.
    pub indent: f32,
    /// A folder's collapse state (0 expanded ▾, 1 small children ▸, 2 collapsed ▪); None for a
    /// track that is no folder.
    pub folder: Option<i32>,
    pub small: bool,
    pub selected: bool,
    /// Hidden, and shown only because the view peeks.
    pub peeked: bool,
    /// Mute or solo keeps it silent (`silenced.rs`): greyed.
    pub silenced: bool,
    /// Where its controls are, in the column's pixels (none in a small row), and what they show.
    pub slots: Resolved,
    pub state: TrackState,
    /// What its FX pad says (C++ `fxPadState`): frozen, then its panel up, then effects; dimmed
    /// when bypassed; a dot when a device in the chain is missing.
    pub fx: crate::mixer::FxPad,
    /// The FX pad's tooltip: which devices are not installed (C++ `missingmark::padTooltip`).
    pub fx_tip: Option<String>,
    /// Channels that do not arrive (`channel_routes::lost_channels`): how many, and why, for the
    /// marker at the end of its name and its tooltip. None in a small row.
    pub lost: Option<(i32, String)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeadersScene {
    pub rows: Vec<HeaderRow>,
    /// Where a dragged track would land: the line's y and where it starts (its depth's indent).
    pub drop_line: Option<(f32, f32)>,
    /// The add-track button under the last lane, when it is on screen: x, y, w, h.
    pub add_button: Option<(f32, f32, f32, f32)>,
    /// A send cable in the air over the column.
    pub cable: Option<crate::send_cable::CableScene>,
    /// A preset from the browser over a track's header: that track, outlined.
    pub preset_hover: Option<Uuid>,
}

/// Where the last clip of any kind ends, in seconds (C++ `Project::getContentEndSamples`, read off
/// the boxes rather than the runtime tracks). A frozen capture's tail past its clips is the
/// arrangement's to add (`Arrangement::frozen_end_seconds`): it is read from the freeze file.
pub fn content_end_seconds(project: &Project, tempo: &TempoMap) -> f64 {
    let tc = project.time_conv();
    let g = project.graph();
    let mut end = 0.0f64;
    for track in project.tracks() {
        for id in project.clip_ids(track) {
            if let Some(b) = g.get_box(id) {
                end = end.max(tc.to_seconds(boxtime::start(b, &tc) + boxtime::length(b, &tc)));
            }
        }
        for id in project.comp_group_ids(track) {
            if let Some(b) = g.get_box(id) {
                end = end.max(tc.to_seconds(boxtime::start(b, &tc) + boxtime::loop_length(b, &tc)));
            }
        }
        for id in project.midi_clip_ids(track) {
            if let Some(c) = project.midi_clip(id) {
                let beat = ticks_to_beats(c.timeline_start_tick + c.window_length_ticks);
                end = end.max(tempo.beat_to_time(beat));
            }
        }
    }
    end
}

/// A MIDI clip's sounding notes as 2 px strokes, its lowest note at the body's bottom and its
/// highest at the top (C++ `drawMidiClipsInLane`). Nothing on a body 12 px or less.
pub(crate) fn midi_notes(
    c: &zonus_model::midi_clip::MidiClip,
    y: f32,
    h: f32,
    x_of: &dyn Fn(i64) -> f32,
) -> Vec<(f32, f32, f32)> {
    let notes = c.notes();
    if notes.is_empty() || h <= 12.0 {
        return Vec::new();
    }
    let lo = notes.iter().map(|n| n.note_number).min().unwrap_or(0);
    let hi = notes.iter().map(|n| n.note_number).max().unwrap_or(0);
    let span = f64::from((hi - lo).max(1));
    let shift = c.timeline_start_tick - c.window_offset_tick;
    let mut out = Vec::new();
    c.for_each_sounding_note(|s, e, n| {
        let x0 = x_of(s + shift).round();
        let x1 = x_of(e + shift).round().max(x0 + 1.0);
        let ny = (y + h - 3.0).floor()
            - (f64::from(n.note_number - lo) / span * f64::from(h - 8.0)) as i32 as f32;
        out.push((x0, x1, ny));
    });
    out
}

/// The arrangement's scroll, size and snapshot of the project.
#[derive(Debug, Default)]
pub struct Arrangement {
    pub rows: TrackRows,
    lanes: Vec<LaneRow>,
    pub(crate) tempo: TempoMap,
    /// Where the content ends, in seconds.
    end_seconds: f64,
    /// The lanes' viewport, in pixels.
    pub width: f64,
    pub height: f64,
    /// The content at the viewport's top left.
    pub scroll_x: f64,
    pub scroll_y: f64,
    pub(crate) peaks: PeakStore,
    /// The spectral analysis the waveforms are coloured from.
    pub spectral: crate::spectral_view::SpectralView,
    /// The frozen tracks' captures, summarised.
    pub(crate) frozen: crate::frozen_lane::FrozenStore,
    /// A control being dragged: its track, its slot and the live value its header shows meanwhile.
    pub held: Option<(Uuid, Slot, f32)>,
    /// What the envelopes play the tracks' controls at now; the headers show it.
    pub automated: Vec<(Uuid, crate::track_layout::Automated)>,
    pub(crate) silence: crate::silenced::SilenceNodes,
    /// The tracks that lose channels: how many and why (the app works it out from the engine).
    pub lost: Vec<(Uuid, i32, String)>,
    /// The tracks whose own FX panel is up; their headers' FX pads read "open" (C++ repaints the
    /// headers in `showFxForTrack`).
    pub fx_open: Vec<Uuid>,
    /// The devices this machine could not make, by track (the app has them from the engine).
    pub missing: Vec<(Uuid, String)>,
    /// A header being dragged to another place: the gap and the depth it would land at.
    pub drop: Option<(usize, usize)>,
    /// A preset from the browser over a track's header: the track it would land on.
    pub preset_hover: Option<Uuid>,
    /// A clip being dragged: the lanes draw its preview.
    pub clip_drag: Option<crate::clip_drag::ClipDrag>,
    /// A rubber band over empty lanes: the lanes draw it.
    pub marquee: Option<crate::clip_marquee::Marquee>,
    /// A take being swiped into its comp: the folder draws the range.
    pub swipe: Option<crate::clip_swipe::TakeSwipe>,
    /// A take being trimmed, faded or slid in its row: the folder draws it as it is dragged.
    pub take_edit: Option<crate::take_edit::TakeEdit>,
    /// An envelope being edited in its band: the band draws its points as they are dragged.
    pub envelope_gesture: Option<crate::envelope_edit::EnvelopeGesture>,
    /// The tempo lane being edited: it draws its points as they are dragged.
    pub tempo_gesture: Option<crate::tempo_edit::TempoGesture>,
    /// The marker lane being edited: it draws the markers as they are dragged.
    pub marker_gesture: Option<crate::marker_edit::MarkerGesture>,
    /// A comp splice being dragged; the drawings show its map.
    pub splice_drag: Option<crate::comp_edit::SpliceDrag>,
    /// A warp marker being dragged: its clip's band draws the previewed set.
    pub warp_drag: Option<crate::warp_edit::WarpDrag>,
    /// Each comp's rows soloed for audition, as the engine last said (runtime, never saved): what
    /// the rows' S draws and which rows dim.
    pub lane_solos: std::collections::HashMap<Uuid, Vec<i32>>,
    /// The pointer's viewport y over the lanes, while it is over them (the mouse line has its x):
    /// what the at-mouse verbs ask which clip is under.
    pub mouse_y: Option<f32>,
    /// Each clip's warp band as the lanes last drew it: what a press in a band hits.
    pub(crate) warp_bands: Vec<(Uuid, crate::warp_band::WarpBand)>,
    /// Files from the OS over the lanes.
    pub file_drag: Option<crate::file_drop::FileDrag>,
    /// A send cable pressed on an S/R half: armed, then in the air.
    pub cable: Option<crate::send_cable::CableDrag>,
    /// A take folder's bottom edge being dragged.
    pub fold_resize: Option<crate::fold_resize::FoldResize>,
    /// View > Automation is off: no envelope band takes room.
    envelopes_hidden: bool,
    /// The take folders' row height where a fold stores none; 0 is the default.
    take_row_base: i32,
    /// The header column's width; 0 is the default (`header_width`).
    header_width: i32,
}

impl Arrangement {
    /// The sources the engine opened, by media name: what a waveform zoomed finer than its summary
    /// reads (C++ read the clip's own stream).
    pub fn set_media_sources(
        &mut self,
        sources: std::collections::HashMap<String, zonus_media::source::AudioSourcePtr>,
    ) {
        self.peaks.set_sources(sources);
    }

    /// What the waveforms zoomed finer than their summaries asked for, as far as it has been read:
    /// whether to draw the lanes again, and whether to look again soon.
    pub fn poll_wave_detail(&mut self) -> (bool, bool) {
        self.peaks.poll_detail()
    }

    /// The project changed: its tracks, its tempo, where its content ends.
    pub fn refresh(&mut self, project: &Project, view: &ViewState) {
        self.rows = TrackRows::of(project);
        self.silence = crate::silenced::SilenceNodes::of(project);
        self.rows.show_envelopes = !self.envelopes_hidden;
        if self.take_row_base > 0 {
            self.rows.take_row_base = self.take_row_base;
        }
        self.tempo = project.tempo_map();
        self.peaks.follow(project);
        // A frozen capture can reach past its own clips -- the tail the chain was still sounding --
        // and it is what plays: without it the arrangement could not scroll to the end you hear.
        self.end_seconds =
            content_end_seconds(project, &self.tempo).max(self.frozen_end_seconds(project));
        self.relayout(view);
    }

    /// The lanes again, after the vertical zoom or the hidden-track peek changed.
    pub fn relayout(&mut self, view: &ViewState) {
        self.lanes = self
            .rows
            .lanes(view.zoom_y(), view.is_showing_hidden(View::Arrangement));
        self.clamp(view);
    }

    /// The take folders' row height where a fold stores none (`ui.json`'s `takeRowHeight`),
    /// clamped as C++ clamps it.
    pub fn set_take_row_base(&mut self, view: &ViewState, px: i32) {
        use crate::track_layout::{TAKE_ROW_HEIGHT_MAX, TAKE_ROW_HEIGHT_MIN};
        self.take_row_base = px.clamp(TAKE_ROW_HEIGHT_MIN, TAKE_ROW_HEIGHT_MAX);
        self.rows.take_row_base = self.take_row_base;
        self.relayout(view);
    }

    /// The header column's width, in pixels.
    pub fn header_width(&self) -> i32 {
        if self.header_width == 0 {
            crate::header_width::DEFAULT
        } else {
            self.header_width
        }
    }

    pub fn set_header_width(&mut self, px: i32) {
        self.header_width = crate::header_width::clamped(px);
    }

    /// View > Automation: shows or hides every envelope band at once.
    pub fn set_envelopes_shown(&mut self, view: &ViewState, on: bool) {
        self.envelopes_hidden = !on;
        self.rows.show_envelopes = on;
        self.relayout(view);
    }

    pub fn lanes(&self) -> &[LaneRow] {
        &self.lanes
    }

    /// Content x of a time, in seconds.
    pub fn x_of_seconds(&self, view: &ViewState, seconds: f64) -> f64 {
        self.tempo.time_to_beat(seconds) * view.pixels_per_beat()
    }

    /// The time at content x, in seconds.
    pub fn seconds_at_x(&self, view: &ViewState, x: f64) -> f64 {
        let ppb = view.pixels_per_beat();
        self.tempo
            .beat_to_time(if ppb > 0.0 { x / ppb } else { 0.0 })
    }

    /// How wide the content is: its end and some air, at least the viewport, at most 2^26 px.
    pub fn content_width(&self, view: &ViewState) -> f64 {
        (self.x_of_seconds(view, self.end_seconds) + END_AIR)
            .min(MAX_CONTENT_WIDTH)
            .max(self.width)
    }

    /// How tall: the lanes and the add-track band, at least the viewport.
    pub fn content_height(&self) -> f64 {
        f64::from(total_height(&self.lanes) + ADD_ROW_HEIGHT).max(self.height)
    }

    /// The scroll kept within the content.
    pub fn clamp(&mut self, view: &ViewState) {
        let max_x = (self.content_width(view) - self.width).max(0.0);
        let max_y = (self.content_height() - self.height).max(0.0);
        self.scroll_x = self.scroll_x.clamp(0.0, max_x);
        self.scroll_y = self.scroll_y.clamp(0.0, max_y);
    }

    pub fn set_size(&mut self, view: &ViewState, width: f64, height: f64) {
        self.width = width.max(0.0);
        self.height = height.max(0.0);
        self.clamp(view);
    }

    pub fn scroll_to(&mut self, view: &ViewState, x: f64, y: f64) {
        self.scroll_x = x;
        self.scroll_y = y;
        self.clamp(view);
    }

    /// The view scrolled the least that shows viewport rectangle `r` (x, y, w, h): past an edge, it
    /// is lined up 8 px inside that edge; across only when `across`, down only when `down` (C++
    /// `ArrangementPanel::revealLaneArea`, for a name field Tab reached off screen). True when the
    /// view moved.
    pub fn reveal(
        &mut self,
        view: &ViewState,
        r: (f32, f32, f32, f32),
        across: bool,
        down: bool,
    ) -> bool {
        const MARGIN: f64 = 8.0;
        let shift = |pos: f64, extent: f64, lo: f64, hi: f64| {
            if lo < 0.0 {
                pos + lo - MARGIN
            } else if hi > extent {
                pos + hi - extent + MARGIN
            } else {
                pos
            }
        };
        let (x, y, w, h) = (
            f64::from(r.0),
            f64::from(r.1),
            f64::from(r.2),
            f64::from(r.3),
        );
        let before = (self.scroll_x, self.scroll_y);
        let sx = if across {
            shift(self.scroll_x, self.width, x, x + w)
        } else {
            self.scroll_x
        };
        let sy = if down {
            shift(self.scroll_y, self.height, y, y + h)
        } else {
            self.scroll_y
        };
        self.scroll_to(view, sx.max(0.0), sy.max(0.0));
        (self.scroll_x, self.scroll_y) != before
    }

    /// Zooms horizontally by `factor`, keeping the time under viewport x `anchor` where it is
    /// (C++ `ArrangementPanel::zoomHorizontal`).
    pub fn zoom_x(&mut self, view: &mut ViewState, factor: f64, anchor: f64) {
        let at = self.seconds_at_x(view, self.scroll_x + anchor);
        view.set_zoom_x(view.zoom_x() * factor);
        self.scroll_x = self.x_of_seconds(view, at) - anchor;
        self.clamp(view);
    }

    /// Zooms vertically by `factor`, keeping the point under viewport y `anchor` in the same lane
    /// at the same fraction of it (C++ `zoomVertical`: lane heights are clamped before the zoom
    /// multiplies them, so the content is only piecewise linear in it).
    pub fn zoom_y(&mut self, view: &mut ViewState, factor: f64, anchor: f64) {
        let y = round_to_int(self.scroll_y + anchor);
        let held = self
            .lanes
            .iter()
            .find(|l| y >= l.top && y < l.top + l.height)
            .map(|l| (l.index, f64::from(y - l.top) / f64::from(l.height.max(1))));
        view.set_zoom_y(view.zoom_y() * factor);
        self.relayout(view);
        if let Some((index, frac)) = held
            && let Some(l) = self.lanes.iter().find(|l| l.index == index)
        {
            self.scroll_y = f64::from(l.top) + frac * f64::from(l.height) - anchor;
        }
        self.clamp(view);
    }

    /// Zoom back to 1:1 on both axes.
    pub fn zoom_reset(&mut self, view: &mut ViewState) {
        view.set_zoom_x(1.0);
        view.set_zoom_y(1.0);
        self.relayout(view);
    }

    /// The viewport x of a time, or None when it is off screen: where the playhead is drawn.
    pub fn on_screen(&self, view: &ViewState, seconds: f64) -> Option<f32> {
        let x = self.x_of_seconds(view, seconds) - self.scroll_x;
        (x >= 0.0 && x <= self.width).then_some(x as f32)
    }

    pub(crate) fn grid(&self, view: &ViewState, beats: bool, sub: bool) -> Vec<GridLine> {
        let mut lines = Vec::new();
        let from = self.scroll_x.floor() as i32;
        let to = (self.scroll_x + self.width).ceil() as i32;
        let sub_step = if sub { view.snap_step_at(0.0) } else { 0.0 };
        for_each_grid_line(
            view.meter_map(),
            view.pixels_per_beat(),
            from,
            to,
            sub_step,
            beats,
            &mut |x, kind| {
                lines.push(GridLine {
                    x: (f64::from(x) - self.scroll_x) as f32,
                    kind,
                })
            },
            &mut |_, _, _| {},
        );
        lines
    }

    /// The ruler: its grid, bar numbers and meter changes, the loop region
    /// (C++ `TimeRuler::paint`). `looped` is the loop region in seconds while looping.
    pub fn ruler(&self, view: &ViewState, looped: Option<(f64, f64)>) -> RulerScene {
        let mut s = RulerScene {
            lines: Vec::new(),
            ..Default::default()
        };
        let from = self.scroll_x.floor() as i32;
        let to = (self.scroll_x + self.width).ceil() as i32;
        let points = view.meter_map().points().to_vec();
        let shift = |x: i32| (f64::from(x) - self.scroll_x) as f32;
        for_each_grid_line(
            view.meter_map(),
            view.pixels_per_beat(),
            from,
            to,
            view.snap_step_at(0.0),
            true,
            &mut |x, kind| {
                s.lines.push(GridLine { x: shift(x), kind });
            },
            &mut |bar, bx, sig| {
                s.bars.push((shift(bx), (bar + 1).to_string()));
                if points.iter().any(|p| p.bar == bar) {
                    s.meters
                        .push((shift(bx), format!("{}/{}", sig.numerator, sig.denominator)));
                }
            },
        );
        s.looped = looped.and_then(|(a, b)| {
            let (a, b) = (
                self.x_of_seconds(view, a) - self.scroll_x,
                self.x_of_seconds(view, b) - self.scroll_x,
            );
            (b > a).then_some((a as f32, b as f32))
        });
        s
    }

    /// The header column: a row per lane on screen, with its rails, indent and folder glyph
    /// (C++ `TrackHeaderColumn::paint`; the controls come with `TrackSlots`).
    /// The add-track button: a 30 px square centred in the band under the last lane (C++
    /// `addButtonBounds`), in the header column's viewport.
    pub fn add_button_rect(&self) -> (f32, f32, f32, f32) {
        let top = f64::from(total_height(&self.lanes)) - self.scroll_y;
        let cy = top + f64::from(ADD_ROW_HEIGHT) / 2.0;
        let x = (self.header_width() / 2 - 15) as f32;
        (x, (cy - 15.0) as f32, 30.0, 30.0)
    }

    /// Whether viewport (x, y) in the header column is on the add-track button.
    pub fn on_add_button(&self, x: f32, y: f32) -> bool {
        let (bx, by, bw, bh) = self.add_button_rect();
        x >= bx && x < bx + bw && y >= by && y < by + bh
    }

    pub fn headers(&self, view: &ViewState) -> HeadersScene {
        let top = self.scroll_y;
        let bottom = self.scroll_y + self.height;
        let silenced = self.silenced();
        let mut rows = Vec::new();
        for lane in &self.lanes {
            let (y0, y1) = (f64::from(lane.top), f64::from(lane.top + lane.height));
            if y1 <= top || y0 >= bottom {
                continue;
            }
            let t = &self.rows.tracks[lane.index];
            let mut ancestors = self.rows.ancestors(lane.index);
            ancestors.reverse();
            let rails = ancestors
                .iter()
                .enumerate()
                .map(|(level, &a)| (level as f32 * INDENT_STEP, self.rows.tracks[a].colour))
                .collect();
            let mut state = t.state;
            crate::track_layout::apply_automated(&self.automated, t.id, &mut state);
            if let Some((id, slot, v)) = self.held
                && id == t.id
            {
                match slot {
                    Slot::Fader => state.gain = v,
                    Slot::Pan => state.pan = v,
                    _ => {}
                }
            }
            let gone: Vec<&str> = (self.missing.iter())
                .filter(|(id, _)| *id == t.id)
                .map(|(_, name)| name.as_str())
                .collect();
            rows.push(HeaderRow {
                slots: if lane.small {
                    Resolved::default()
                } else {
                    self.slots_of(lane, (y0 - top).round() as i32)
                },
                state,
                id: t.id,
                y: (y0 - top) as f32,
                height: lane.height as f32,
                name: t.name.clone(),
                colour: t.colour,
                rails,
                indent: ancestors.len() as f32 * INDENT_STEP,
                folder: t.folder.then_some(t.collapse.clamp(0, 2)),
                small: lane.small,
                selected: view.is_track_selected(t.id),
                peeked: t.hidden && !t.master,
                silenced: silenced.contains_key(&t.id),
                fx: crate::mixer::FxPad {
                    missing: !gone.is_empty(),
                    ..crate::mixer::FxPad::of(
                        state.frozen,
                        self.fx_open.contains(&t.id),
                        state.has_fx,
                        state.fx_bypassed,
                    )
                },
                fx_tip: crate::mixer_tips::missing_tooltip(state.effects, &gone),
                lost: (!lane.small)
                    .then(|| self.lost.iter().find(|(id, n, _)| *id == t.id && *n > 0))
                    .flatten()
                    .map(|(_, n, why)| (*n, why.clone())),
            });
        }
        let drop_line = self.drop.map(|(slot, depth)| {
            let y = f64::from(crate::track_drop::slot_top(&self.lanes, slot)) - top;
            (y as f32, depth as f32 * INDENT_STEP)
        });
        let add = self.add_button_rect();
        let add_button = (add.1 + add.3 > 0.0 && f64::from(add.1) < self.height).then_some(add);
        let cable = self.cable.as_ref().and_then(|c| {
            let rows: Vec<_> = rows.iter().map(|r| (r.id, r.y, r.height)).collect();
            c.scene(&rows)
        });
        HeadersScene {
            rows,
            drop_line,
            add_button,
            cable,
            preset_hover: self.preset_hover,
        }
    }

    /// The meters of the header rows on screen (C++ `paintMeterColumn`): every channel of the
    /// track grouped into at most four bars, 8 px under the row's top and 32 px short of its
    /// bottom, and the MIDI light above.
    pub fn header_meters(&self, metering: &MeteringState) -> Vec<HeaderMeter> {
        let top = self.scroll_y;
        let bottom = self.scroll_y + self.height;
        let w = self.header_width() as f32;
        self.lanes
            .iter()
            .filter(|l| !l.small && f64::from(l.top + l.height) > top && f64::from(l.top) < bottom)
            .map(|l| {
                let t = &self.rows.tracks[l.index];
                let lv = metering.track(t.id);
                let per =
                    meter_bars::channels_per_bar(lv.num_channels, meter_bars::HEADER_MAX_BARS);
                let n = meter_bars::bar_count(lv.num_channels, meter_bars::HEADER_MAX_BARS);
                let y = (f64::from(l.top) - top) as f32;
                HeaderMeter {
                    x: w - 15.0,
                    y: y + 8.0,
                    w: if n > 2 { 12.0 } else { 10.0 },
                    h: (l.base - 40) as f32,
                    bars: (0..n)
                        .map(|b| {
                            let m = meter_bars::bar_levels(lv, b, per);
                            (meter_bars::linear_to_norm(m.bar), m.bar >= 1.0)
                        })
                        .collect(),
                    midi_at: (w - 14.0, y + 2.0),
                    midi: lv.midi,
                }
            })
            .collect()
    }

    /// The tracks mute or solo keeps silent now, a playing mute envelope counted.
    pub fn silenced(&self) -> std::collections::HashMap<Uuid, crate::silenced::Silence> {
        self.silence.silenced(&self.automated)
    }

    /// The lane under viewport y.
    pub fn lane_at(&self, y: f32) -> Option<&LaneRow> {
        let cy = (self.scroll_y + f64::from(y)).floor() as i32;
        crate::track_layout::lane_at_y(&self.lanes, cy)
    }

    /// Whether viewport point (x, y) is on the folder disclosure of a folder's header (C++
    /// `folderDisclosureBounds`): the glyph's square at the top left of its row.
    pub fn on_disclosure(&self, x: f32, y: f32) -> Option<Uuid> {
        let lane = self.lane_at(y)?;
        let t = &self.rows.tracks[lane.index];
        if !t.folder || lane.small {
            return None;
        }
        let x0 = self.rows.ancestors(lane.index).len() as f32 * INDENT_STEP + 10.0;
        let top = (f64::from(lane.top) - self.scroll_y) as f32;
        (x >= x0 && x < x0 + 18.0 && y >= top + 4.0 && y < top + 26.0).then_some(t.id)
    }

    /// A lane's header controls, laid out from `y` in the column: clear of the indent and the
    /// folder glyph, short of the meter column at the right (C++ `slotsFor`).
    fn slots_of(&self, lane: &LaneRow, y: i32) -> Resolved {
        let t = &self.rows.tracks[lane.index];
        let depth = self.rows.ancestors(lane.index).len() as i32;
        let x = depth * INDENT_STEP as i32 + if t.folder { 26 } else { 14 };
        let caps = header_caps_of(&t.caps, self.rows.has_vca);
        let w = self.header_width() - METER_RESERVE - x;
        resolve(
            &track_header_for(self.header_width(), w),
            SlotRect {
                x,
                y,
                w,
                h: lane.base,
            },
            &|s| slot_allowed(s, &caps),
        )
    }

    /// Track `id`'s header controls, in the header column; None in a small row.
    pub(crate) fn track_slots(&self, id: Uuid) -> Option<Resolved> {
        let lane = self
            .lanes
            .iter()
            .find(|l| self.rows.tracks[l.index].id == id && !l.small)?;
        let top = (f64::from(lane.top) - self.scroll_y).round() as i32;
        Some(self.slots_of(lane, top))
    }

    /// Where track `id`'s name field goes, in the header column: over its name slot.
    pub fn track_name_rect(&self, id: Uuid) -> Option<(f32, f32, f32, f32)> {
        let r = self.track_slots(id)?.get(Slot::Name);
        (!r.is_empty()).then_some((r.x as f32, r.y as f32 - 1.0, r.w as f32, r.h as f32 + 2.0))
    }

    /// The header control at a point of the column, with its track: what a press there is about.
    pub fn slot_at(&self, x: f32, y: f32) -> Option<(Uuid, Slot, SlotRect)> {
        let cy = self.scroll_y + f64::from(y);
        let lane = self
            .lanes
            .iter()
            .find(|l| cy >= f64::from(l.top) && cy < f64::from(l.top + l.height) && !l.small)?;
        let top = (f64::from(lane.top) - self.scroll_y).round() as i32;
        let r = self.slots_of(lane, top);
        let slot = r.at(x.floor() as i32, y.floor() as i32)?;
        Some((self.rows.tracks[lane.index].id, slot, r.get(slot)))
    }
}

/// One track's meter in the header column: its bars (0..1 of a -60..0 dB scale, clipped), where it
/// is, and its MIDI light.
#[derive(Clone, Debug, PartialEq)]
pub struct HeaderMeter {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub bars: Vec<(f32, bool)>,
    /// The MIDI light's place, and whether MIDI arrived lately.
    pub midi_at: (f32, f32),
    pub midi: bool,
}

/// The meter column at the header's right edge, which the controls stop short of.
pub const METER_RESERVE: i32 = 18;
