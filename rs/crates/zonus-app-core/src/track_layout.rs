//! Where each track's lane is (the C++ `app/TrackLayout.h`): lane heights from the track boxes, the
//! vertical zoom, folder collapse, hidden tracks and the master's lane, stacked in the arrangement's
//! row order. The arrangement's lanes and the header column both read it, so they stay
//! pixel-aligned.
//!
//! C++ read the runtime tracks' caches and walked the project for every question, thirty times a
//! second. Here `TrackRows` is a snapshot of what the layout needs, taken once per change of the
//! project; every question is then a walk over it.
//!
//! A track's block is its own lane, the take folder of an expanded comp under it (C++
//! `takeFolderExtra`: the tallest fold, since folds share one band), and a band per envelope it
//! shows (C++ `automationBands`); an envelope drawn over the clips takes no room.

use zonus_box::Uuid;
use zonus_model::project::{Project, TrackCaps};
use zonus_model::schema::key;

pub const MIN_TRACK_HEIGHT: i32 = 40;
pub const MAX_TRACK_HEIGHT: i32 = 600;
/// `engine::defaultTrackHeightPx`; the one copy lives in the model.
pub const DEFAULT_TRACK_HEIGHT: i32 = zonus_model::timeline::DEFAULT_TRACK_HEIGHT_PX;
/// A folder's "small children" strip (no controls).
pub const SMALL_TRACK_HEIGHT: i32 = 22;
/// A track's colour when its box names none (`engine::Track`'s default).
pub const DEFAULT_TRACK_COLOUR: u32 = 0xff56_72a2;
/// An envelope band's height: the default for a lane that stores none, and the clamp.
pub const AUTO_LANE_HEIGHT_DEFAULT: i32 = 58;
pub const AUTO_LANE_HEIGHT_MIN: i32 = 28;
pub const AUTO_LANE_HEIGHT_MAX: i32 = 300;

/// A take folder's row height: the app-wide default, and the clamp.
pub const TAKE_ROW_HEIGHT_DEFAULT: i32 = 54;
pub const TAKE_ROW_HEIGHT_MIN: i32 = 36;
pub const TAKE_ROW_HEIGHT_MAX: i32 = 160;
/// The strip under a fold's rows where a take can be dropped onto a new row.
pub const NEW_LANE_DROP_H: i32 = 14;

/// An expanded comp's take folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoldView {
    pub comp: Uuid,
    /// Its rows: the highest take lane + 1.
    pub lanes: i32,
    /// The stored row height; 0 takes the app-wide one.
    pub row_height: i32,
}

/// A fold's row height at `zoom_y` (C++ `takeRowHeight`).
pub fn take_row_height_px(stored: i32, base: i32, zoom_y: f64) -> i32 {
    let h = if stored > 0 { stored } else { base };
    round_to_int(f64::from(h) * zoom_y).max(TAKE_ROW_HEIGHT_MIN)
}

/// The rows and the drop strip of a fold (C++ `compBlockHeight`).
pub fn fold_height_px(f: &FoldView, base: i32, zoom_y: f64) -> i32 {
    f.lanes.max(1) * take_row_height_px(f.row_height, base, zoom_y) + NEW_LANE_DROP_H
}

/// One envelope a track shows (C++ `Track::AutomationLaneView`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnvelopeView {
    pub lane: Uuid,
    /// The stored band height; 0 picks the default.
    pub height: i32,
    /// Drawn over the track's own lane instead of in a band of its own.
    pub in_track: bool,
}

/// Where one envelope is drawn, in content y. An overlay's `top`/`height` are the track's own lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EnvelopeBand {
    pub lane: Uuid,
    pub top: i32,
    pub height: i32,
    pub overlay: bool,
}

/// A band's height at `zoom_y` (`automationLaneHeightPx`).
pub fn envelope_height_px(stored: i32, zoom_y: f64) -> i32 {
    let h = if stored > 0 {
        stored
    } else {
        AUTO_LANE_HEIGHT_DEFAULT
    };
    round_to_int(f64::from(h.clamp(AUTO_LANE_HEIGHT_MIN, AUTO_LANE_HEIGHT_MAX)) * zoom_y)
        .max(AUTO_LANE_HEIGHT_MIN)
}

/// What the layout and the header column need of one track.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackRow {
    pub id: Uuid,
    pub name: String,
    /// Packed ARGB.
    pub colour: u32,
    /// The stored lane height in pixels, before the zoom.
    pub height: i32,
    /// 0 expanded, 1 small children, 2 collapsed.
    pub collapse: i32,
    pub hidden: bool,
    pub master: bool,
    pub parent: Uuid,
    /// Another track names it as its parent.
    pub folder: bool,
    /// What its header controls show: the box's values.
    pub state: TrackState,
    pub caps: TrackCaps,
    /// The envelopes it shows, in the order they were added; a hidden one is not here.
    pub envelopes: Vec<EnvelopeView>,
    /// Its expanded comps' take folders.
    pub folds: Vec<FoldView>,
}

/// A track's switches and values as its box holds them (the header's controls show them).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TrackState {
    /// Linear.
    pub gain: f32,
    /// -1..1.
    pub pan: f32,
    pub muted: bool,
    pub soloed: bool,
    pub solo_safe: bool,
    /// Never rendered ahead.
    pub always_live: bool,
    pub phase: bool,
    pub armed: bool,
    pub monitoring: bool,
    /// It has effects (how many), and whether its chain is bypassed.
    pub has_fx: bool,
    pub effects: usize,
    pub fx_bypassed: bool,
    /// Frozen: the flag set AND its render there (C++ `Track::isFrozen`), so its chain is inside
    /// the render and cannot be edited.
    pub frozen: bool,
    /// What lights the S/R, IN, OUT and VCA pads.
    pub routing: crate::routing_pads::RoutingPads,
}

/// What a track's envelopes are playing its controls at now (the engine's `auto_*` values while a
/// lane is in force), shown instead of the box's values (C++ `effectiveGain` and the rest).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Automated {
    pub gain: Option<f32>,
    pub pan: Option<f32>,
    pub muted: Option<bool>,
}

impl Automated {
    /// `state` as the envelopes have it.
    pub fn apply(&self, state: &mut TrackState) {
        if let Some(g) = self.gain {
            state.gain = g;
        }
        if let Some(p) = self.pan {
            state.pan = p;
        }
        if let Some(m) = self.muted {
            state.muted = m;
        }
    }
}

/// The envelope values of track `id` in `list`, applied to `state`.
pub fn apply_automated(list: &[(Uuid, Automated)], id: Uuid, state: &mut TrackState) {
    if let Some((_, a)) = list.iter().find(|(t, _)| *t == id) {
        a.apply(state);
    }
}

/// One lane on screen: which track, its position among the lanes shown, and where it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaneRow {
    /// The track's index in the project's list (and in `TrackRows::tracks`).
    pub index: usize,
    /// Its position among the lanes shown: what the alternating shading follows.
    pub row: usize,
    /// Content y of its block.
    pub top: i32,
    /// The block's height.
    pub height: i32,
    /// The track's own lane, where its clips and header controls are; its envelope bands follow.
    pub base: i32,
    /// A folder above shows small children: a name and nothing else.
    pub small: bool,
}

/// The tracks as the layout sees them, in the project's order, with the arrangement's row order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackRows {
    pub tracks: Vec<TrackRow>,
    /// Indices into `tracks`, top to bottom (`Project::arrangement_row_order`).
    pub order: Vec<usize>,
    pub master_lane_shown: bool,
    /// The project has a VCA group: the header's VCA pad appears.
    pub has_vca: bool,
    /// View > Automation: every envelope band out of the way at once, their own switches kept.
    pub show_envelopes: bool,
    /// The take folders' row height where a fold stores none (`ui.json`'s `takeRowHeight`).
    pub take_row_base: i32,
}

fn round_to_int(v: f64) -> i32 {
    crate::typed_number::round_to_int(v)
}

impl TrackRows {
    /// The snapshot of `project`.
    pub fn of(project: &Project) -> Self {
        let ids = project.tracks();
        let g = project.graph();
        let mut tracks: Vec<TrackRow> = ids
            .iter()
            .filter_map(|id| {
                let b = g.get_box(*id)?;
                let colour = zonus_model::schema::colour_argb(&b.get(key::COLOUR));
                let flag = |k: &str| b.has(k) && b.get(k).to_bool();
                let state = TrackState {
                    gain: if b.has(key::GAIN) {
                        b.get(key::GAIN).to_double() as f32
                    } else {
                        1.0
                    },
                    pan: b.get(key::PAN).to_double() as f32,
                    muted: flag(key::MUTED),
                    soloed: flag(key::SOLOED),
                    solo_safe: flag(key::SOLO_SAFE),
                    always_live: flag(key::ALWAYS_LIVE),
                    phase: flag(key::PHASE_INVERT),
                    armed: flag(key::ARMED),
                    monitoring: flag(key::MONITORING),
                    has_fx: !project.effect_ids(*id).is_empty(),
                    effects: project.effect_ids(*id).len(),
                    fx_bypassed: flag(key::FX_CHAIN_BYPASS),
                    frozen: project.is_track_edit_locked(*id),
                    routing: crate::routing_pads::RoutingPads::of(project, *id),
                };
                Some(TrackRow {
                    id: *id,
                    name: b.get(key::NAME).to_text(),
                    colour: if colour != 0 {
                        colour
                    } else {
                        DEFAULT_TRACK_COLOUR
                    },
                    height: match b.get(key::HEIGHT_PX).to_int() {
                        h if h > 0 => h,
                        _ => DEFAULT_TRACK_HEIGHT,
                    },
                    collapse: b.get(key::FOLDER_COLLAPSE).to_int(),
                    hidden: b.get(key::HIDDEN_IN_ARRANGEMENT).to_bool(),
                    master: b.get(key::IS_MASTER).to_bool(),
                    parent: project.parent_of(*id),
                    folder: false,
                    state,
                    caps: TrackCaps::of(b),
                    envelopes: project
                        .track_automation_lanes(*id)
                        .into_iter()
                        .filter(|&l| project.is_automation_lane_shown(l))
                        .map(|lane| EnvelopeView {
                            lane,
                            height: project.automation_lane_height(lane),
                            in_track: project.is_automation_lane_in_track(lane),
                        })
                        .collect(),
                    folds: project
                        .comp_group_ids(*id)
                        .into_iter()
                        .filter_map(|cg| {
                            let cb = g.get_box(cg)?;
                            if !cb.get(key::COMP_EXPANDED).to_bool() {
                                return None;
                            }
                            let lanes = take_lane_count(project, cg);
                            Some(FoldView {
                                comp: cg,
                                lanes,
                                row_height: cb.get(key::TAKE_ROW_H).to_int(),
                            })
                        })
                        .collect(),
                })
            })
            .collect();
        let parents: Vec<Uuid> = tracks.iter().map(|t| t.parent).collect();
        for t in &mut tracks {
            t.folder = parents.contains(&t.id);
        }
        let has_vca = tracks.iter().any(|t| t.caps.is_vca());
        Self {
            tracks,
            order: project.arrangement_row_order(),
            master_lane_shown: project.is_master_lane_shown(),
            has_vca,
            show_envelopes: true,
            take_row_base: TAKE_ROW_HEIGHT_DEFAULT,
        }
    }

    pub fn find(&self, id: Uuid) -> Option<usize> {
        self.tracks.iter().position(|t| t.id == id)
    }

    /// Its ancestor folders, nearest first.
    pub fn ancestors(&self, index: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let mut parent = self.tracks[index].parent;
        while !parent.is_nil() && out.len() < self.tracks.len() {
            let Some(p) = self.find(parent) else { break };
            out.push(p);
            parent = self.tracks[p].parent;
        }
        out
    }

    /// The most restrictive collapse among its ancestors: 2 hides it, 1 shows it small, 0 neither.
    pub fn ancestor_collapse(&self, index: usize) -> i32 {
        self.ancestors(index)
            .iter()
            .map(|&a| self.tracks[a].collapse)
            .max()
            .unwrap_or(0)
    }

    /// Whether its lane is shown at all: the master's on its own switch, a hidden track only while
    /// the view peeks.
    pub fn lane_is_visible(&self, index: usize, show_hidden: bool) -> bool {
        let t = &self.tracks[index];
        if t.master {
            self.master_lane_shown
        } else {
            show_hidden || !t.hidden
        }
    }

    /// Its lane height at `zoom_y`, ignoring folders.
    pub fn track_height_px(&self, index: usize, zoom_y: f64) -> i32 {
        let h = self.tracks[index]
            .height
            .clamp(MIN_TRACK_HEIGHT, MAX_TRACK_HEIGHT);
        round_to_int(f64::from(h) * zoom_y).max(MIN_TRACK_HEIGHT)
    }

    /// Its own lane: 0 when not shown, the small strip under a folder showing small children.
    pub fn base_lane_height(&self, index: usize, zoom_y: f64, show_hidden: bool) -> i32 {
        if !self.lane_is_visible(index, show_hidden) {
            return 0;
        }
        match self.ancestor_collapse(index) {
            a if a >= 2 => 0,
            1 => round_to_int(f64::from(SMALL_TRACK_HEIGHT) * zoom_y).max(1),
            _ => self.track_height_px(index, zoom_y),
        }
    }

    /// Every lane on screen, top to bottom: the one walk. Zero-height lanes are skipped.
    pub fn lanes(&self, zoom_y: f64, show_hidden: bool) -> Vec<LaneRow> {
        let mut out = Vec::with_capacity(self.order.len());
        let mut top = 0;
        for &i in &self.order {
            if i >= self.tracks.len() {
                continue;
            }
            let h = self.base_lane_height(i, zoom_y, show_hidden);
            if h <= 0 {
                continue;
            }
            let small = self.ancestor_collapse(i) == 1;
            let block = if small {
                h
            } else {
                h + self.fold_extra(i, zoom_y) + self.envelope_extra(i, zoom_y)
            };
            out.push(LaneRow {
                index: i,
                row: out.len(),
                top,
                height: block,
                base: h,
                small,
            });
            top += block;
        }
        out
    }
}

impl TrackRows {
    /// What its take folders add under its lane: the tallest expanded one.
    pub fn fold_extra(&self, index: usize, zoom_y: f64) -> i32 {
        self.tracks[index]
            .folds
            .iter()
            .map(|f| fold_height_px(f, self.take_row_base, zoom_y))
            .max()
            .unwrap_or(0)
    }

    /// What its envelope bands add under its lane: the sum, an overlay adding nothing
    /// (`automationExtra`).
    pub fn envelope_extra(&self, index: usize, zoom_y: f64) -> i32 {
        if !self.show_envelopes {
            return 0;
        }
        self.tracks[index]
            .envelopes
            .iter()
            .filter(|v| !v.in_track)
            .map(|v| envelope_height_px(v.height, zoom_y))
            .sum()
    }

    /// Where `lane`'s envelopes are drawn: the overlays over its own lane first, then the bands
    /// under it in the order they were added. The lanes and the header column both read this.
    pub fn envelope_bands(&self, lane: &LaneRow, zoom_y: f64) -> Vec<EnvelopeBand> {
        if lane.small || !self.show_envelopes {
            return Vec::new();
        }
        let views = &self.tracks[lane.index].envelopes;
        let mut out: Vec<EnvelopeBand> = views
            .iter()
            .filter(|v| v.in_track)
            .map(|v| EnvelopeBand {
                lane: v.lane,
                top: lane.top,
                height: lane.base,
                overlay: true,
            })
            .collect();
        let mut y = lane.top + lane.base + self.fold_extra(lane.index, zoom_y);
        for v in views.iter().filter(|v| !v.in_track) {
            let h = envelope_height_px(v.height, zoom_y);
            out.push(EnvelopeBand {
                lane: v.lane,
                top: y,
                height: h,
                overlay: false,
            });
            y += h;
        }
        out
    }
}

/// How many take rows comp group `cg` has: the highest lane of a take that plays, plus one (a take
/// without a lane is on the row of its index). C++ makes a row (`ensureLanes`) only for a take it
/// builds a clip for, so a take whose file is missing makes none (`getNumLanes`).
pub fn take_lane_count(project: &Project, cg: Uuid) -> i32 {
    project.take_row_count(cg)
}

/// The total height of `lanes`.
pub fn total_height(lanes: &[LaneRow]) -> i32 {
    lanes.last().map_or(0, |l| l.top + l.height)
}

/// The lane whose block holds content y `y`.
pub fn lane_at_y(lanes: &[LaneRow], y: i32) -> Option<&LaneRow> {
    lanes.iter().find(|l| y >= l.top && y < l.top + l.height)
}
