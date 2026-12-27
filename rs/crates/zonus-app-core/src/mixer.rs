//! The mixer (the C++ `MixerView`'s layout and its Modern skin's metrics): a strip per track in the
//! mixer's row order, scrolled sideways, and the master pinned in a column of its own on the right
//! (or the left). Inside a strip, top to bottom: the folder band, the name, the pan knob, the I/R/M/S
//! buttons, a gap, then -- from the bottom up -- the read-outs, and the fader with the meter beside
//! it in what is left. The master keeps the same rows, so every fader lines up.
//!
//! The panel renders `scene`; a press is answered by `slot_at`. The strips are derived from the
//! project on each `refresh`, like the arrangement's rows. Every size comes from the skin's
//! `StripMetrics` (`mixer_skin`), the fader's parts from `fader_look` and the meter's from
//! `meter_look`, so a skin changes the whole strip and the painter only picks colours.
//!
//! The rows themselves are `mixer_strip_layout`, what the insert and send positions show
//! `mixer_columns`. The cue mix is `mixer_cue`. Not yet: separators and layouts.

use zonus_box::Uuid;
use zonus_model::project::Project;

use crate::fader_look::{FaderDraw, fader_draw};
use crate::geometry::Rect;
use crate::meter_look::{MeterDraw, meter_draw};
use crate::meter_style::MeterConfig;
use crate::metering_state::MeteringState;
use crate::mixer_columns::{self as cols, ChainSlot, InsertCell, SendLook};
use crate::mixer_skin::{self, MixerSkin};
pub use crate::mixer_strip_layout::StripRects;
use crate::mixer_strip_layout::{Bands, StripKind, master_rects, strip_rects};
use crate::preset_catalog::DeviceInfo;
use crate::strip_math::{gain_db_label, pan_label};
use crate::track_layout::{TrackRow, TrackRows, TrackState};
use crate::view_state::{View, ViewState};

/// What the rows show (`ui.json`'s mixer switches).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MixerOptions {
    pub show_pan: bool,
    pub show_buttons: bool,
    pub show_readouts: bool,
    pub master_on_left: bool,
    /// The stereo width knob's row (opt-in).
    pub show_width: bool,
    /// The S/R, IN, OUT row.
    pub show_routing: bool,
    /// The insert column, its mini graphs, and how many positions it has.
    pub show_inserts: bool,
    pub show_insert_previews: bool,
    pub insert_slots: i32,
    /// The send section and its positions.
    pub show_sends: bool,
    pub send_slots: i32,
}

impl Default for MixerOptions {
    fn default() -> Self {
        Self {
            show_pan: true,
            show_buttons: true,
            show_readouts: true,
            master_on_left: false,
            show_width: false,
            show_routing: true,
            show_inserts: true,
            show_insert_previews: true,
            insert_slots: 4,
            show_sends: true,
            send_slots: crate::mixer_send_layout::DEFAULT_SLOTS,
        }
    }
}

impl MixerOptions {
    /// From `ui.json`'s mixer switches.
    pub fn of(st: &crate::ui_settings::UiSettings) -> Self {
        Self {
            show_pan: st.mixer_show_pan,
            show_buttons: st.mixer_show_buttons,
            show_readouts: st.mixer_show_readouts,
            master_on_left: st.mixer_master_on_left,
            show_width: st.mixer_show_width,
            show_routing: st.mixer_show_routing,
            show_inserts: st.mixer_show_inserts,
            show_insert_previews: st.mixer_show_insert_previews,
            insert_slots: st.mixer_insert_slots,
            show_sends: st.mixer_show_sends,
            send_slots: st.mixer_send_slots,
        }
    }
}

/// What a press on a strip is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MixerSlot {
    Name,
    Pan,
    /// Input monitoring.
    Input,
    Arm,
    Mute,
    Solo,
    Fader,
    Meter,
    /// The gain read-out (typed into), the pan one.
    GainReadout,
    PanReadout,
    /// The strip's right edge: its width.
    WidthGrip,
    /// Ø, the FX pad, the width knob.
    Phase,
    Fx,
    Width,
    /// The routing row: S/R's halves, IN, OUT (the master's OUT is its output bus).
    SendsPad,
    ReceivesPad,
    InPad,
    OutPad,
    /// An insert position, a send position.
    Insert(usize),
    Send(usize),
    /// The VCA group slot.
    VcaSlot,
    /// The master's monitor controls.
    Mono,
    Dim,
    Body,
}

/// How far either side of a strip's right edge its width grip reaches (`kWidthGrip`).
pub const WIDTH_GRIP: i32 = 4;

/// One strip: the track, and what it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct MixerStrip {
    pub id: Uuid,
    pub name: String,
    pub colour: u32,
    pub master: bool,
    /// A VCA's strip: M, S and a fader.
    pub vca: bool,
    pub state: TrackState,
    /// The outermost folder it is in: its colour and name.
    pub folder: Option<(u32, String)>,
    /// Stored width, 0 the skin's.
    pub width: i32,
    /// Its stereo width, 0..2 (1 normal).
    pub stereo_width: f32,
    /// Frozen: the flag set and its render there.
    pub frozen: bool,
    /// Its chain, flattened; its sends; its VCA slot's label and whether it is lit.
    pub chain: Vec<ChainSlot>,
    pub sends: Vec<SendLook>,
    pub vca_label: (String, bool),
    /// Per chain position, its mini graph's height when it shows one (`mixer_previews`).
    pub previews: Vec<Option<i32>>,
    /// Hidden from the mixer, shown because its hidden tracks are peeked at.
    pub hidden: bool,
}

/// The strips' rectangles and the scroll.
#[derive(Clone, Debug)]
pub struct Mixer {
    /// The look and every size (`ui.json`'s `mixerSkin`).
    pub skin: &'static MixerSkin,
    pub strips: Vec<MixerStrip>,
    pub master: Option<MixerStrip>,
    pub width: i32,
    pub height: i32,
    pub scroll_x: i32,
    pub options: MixerOptions,
    /// What the envelopes play the tracks' controls at now; the strips show it.
    pub automated: Vec<(Uuid, crate::track_layout::Automated)>,
    /// The channels each strip's meter shows, by track.
    channels: Vec<(Uuid, usize)>,
    /// Some track is a VCA: every strip gets its group slot.
    pub has_vca: bool,
    /// What the app knows and the document does not: the built-in devices' names, the tracks
    /// whose FX panel is open, the master's monitor switches and output bus. Its correlation and
    /// loudness move with the meters: the app sets them on the scene each tick.
    pub registry: Vec<DeviceInfo>,
    pub fx_open: Vec<Uuid>,
    pub mono: bool,
    pub dim: bool,
    pub master_out: String,
    /// A send's level being dragged on a strip: its track, its index and the level shown.
    pub held_send: Option<(Uuid, usize, f32)>,
    /// A stereo width knob being dragged: its track and the width shown (0..2).
    pub held_width: Option<(Uuid, f32)>,
    /// Every track's place in the VCA tree, for the faders' second marks and the slots' dB.
    pub vca_nodes: crate::vca_mark::VcaNodes,
    pub(crate) silence: crate::silenced::SilenceNodes,
    /// A send cable pulled from a strip: armed, then in the air over the strips.
    pub cable: Option<crate::send_cable::CableDrag>,
    /// A strip's name pressed, maybe dragged to another place (`mixer_reorder`).
    pub reorder: Option<crate::mixer_reorder::StripReorder>,
    /// The strip whose name was last typed: where Tab goes on from.
    pub named: Option<Uuid>,
    /// A layout's separator columns among the strips (`mixer_layouts`).
    pub separators: Vec<crate::mixer_layouts::Separator>,
    /// A layout's name being typed in the header.
    pub layout_typing: Option<crate::mixer_layouts::LayoutTyping>,
    /// The header's caption for the layout in effect, and whether it is named.
    pub layout_label: (String, bool),
    /// The devices this machine could not make, by their track and name (the engine's).
    pub missing: Vec<(Uuid, String)>,
    /// The same devices, by their box: their insert positions wear the missing look.
    pub stand_ins: Vec<Uuid>,
    /// The strip a preset from the browser would land on.
    pub preset_hover: Option<Uuid>,
    /// The cue mix this mixer is the master of, if any (a way of looking, never saved), and what
    /// it was at the last refresh.
    pub cue: crate::cue_mix::CueMix,
    pub(crate) cue_state: crate::mixer_cue::CueState,
    /// The devices whose running instance draws a mini view: the engine's answer, which the app
    /// hands in before a refresh.
    pub mini_views: Vec<Uuid>,
}

impl Default for Mixer {
    fn default() -> Self {
        Self {
            skin: mixer_skin::by_id(""),
            strips: Vec::new(),
            master: None,
            width: 0,
            height: 0,
            scroll_x: 0,
            options: MixerOptions::default(),
            automated: Vec::new(),
            channels: Vec::new(),
            has_vca: false,
            registry: Vec::new(),
            fx_open: Vec::new(),
            mono: false,
            dim: false,
            master_out: String::new(),
            held_send: None,
            held_width: None,
            vca_nodes: Default::default(),
            silence: Default::default(),
            cable: None,
            reorder: None,
            named: None,
            separators: Vec::new(),
            layout_typing: None,
            layout_label: (String::new(), false),
            missing: Vec::new(),
            stand_ins: Vec::new(),
            preset_hover: None,
            cue: Default::default(),
            cue_state: Default::default(),
            mini_views: Vec::new(),
        }
    }
}

/// One strip, drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct StripDraw {
    pub id: Uuid,
    pub rects: StripRects,
    pub master: bool,
    pub selected: bool,
    pub colour: u32,
    pub name: String,
    /// The band's colour, and the folder's name where a run of its strips begins.
    pub band: Option<(u32, Option<String>)>,
    /// The fader: its cap, its second mark and its dB marks, as proportions; drawn in `rects.fader`.
    pub fader: FaderDraw,
    /// -1..1, and the knob's sweep.
    pub pan: f32,
    pub switches: [bool; 4],
    /// Solo-safe: its S is ringed (C++ `SoloButton`).
    pub solo_safe: bool,
    /// Never rendered ahead: its FX pad is ringed.
    pub always_live: bool,
    pub gain_label: String,
    pub pan_label: Option<String>,
    /// The meter: scale, bars, gain-reduction lane, peak read-out.
    pub meter: MeterDraw,
    pub vca: bool,
    pub phase: bool,
    pub fx: FxPad,
    pub routing: crate::routing_pads::RoutingPads,
    /// The width knob, 0..1 along its travel.
    pub width: f32,
    pub inserts: Vec<InsertCell>,
    pub sends: Vec<SendLook>,
    /// The VCA slot's label, and whether it is lit.
    pub vca_label: Option<(String, bool)>,
    /// The master's: MONO, DIM, its output bus, correlation (-1..1) and loudness read-outs.
    pub mono: bool,
    pub dim: bool,
    pub out_label: String,
    pub correlation: f32,
    pub loudness: (String, String),
    /// What a cue mix makes of it.
    pub cue: Option<crate::mixer_cue::StripCue>,
    /// Hidden, and peeked at: veiled.
    pub hidden: bool,
    /// Mute or solo keeps it silent (`silenced.rs`): greyed.
    pub silenced: bool,
    /// Its devices' mini graphs: where each is drawn, and the device that draws it.
    pub minis: Vec<(Rect, Uuid)>,
}

/// What the FX pad says (C++ `sendpaint::fxPadState`): the most restrictive fact wins -- frozen,
/// then an open panel, then effects -- and a bypassed chain dims whichever it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FxPad {
    pub frozen: bool,
    pub open: bool,
    pub lit: bool,
    pub bypassed: bool,
    /// A device in the chain this machine could not make: a dot on the FX half.
    pub missing: bool,
}

impl FxPad {
    pub fn of(frozen: bool, open: bool, has_effects: bool, bypassed: bool) -> Self {
        Self {
            frozen,
            open,
            lit: frozen || open || has_effects,
            bypassed,
            missing: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MixerScene {
    pub strips: Vec<StripDraw>,
    /// The panel's header band, and what it says.
    pub header: Rect,
    pub header_label: String,
    pub skin: &'static MixerSkin,
    pub config: MeterConfig,
    /// A send cable in the air over the strips.
    pub cable: Option<crate::send_cable::CableScene>,
    /// Where a strip dragged by its name would land.
    pub reorder_marker: Option<Rect>,
    /// A layout's separator columns: where, their caption and their colour (0: the default).
    pub separators: Vec<(Rect, String, u32)>,
    /// The layout in effect, named at the right of the header: its slot, caption, and whether it
    /// is a named one (the default's is muted).
    pub layout: (Rect, String, bool),
    /// The tooltips under the pointer (`mixer_tips`), filled by the app.
    pub tips: Vec<(Rect, String)>,
    /// The strip a preset would land on, outlined.
    pub preset_target: Option<Rect>,
}

impl Default for MixerScene {
    fn default() -> Self {
        Self {
            strips: Vec::new(),
            header: Rect::default(),
            header_label: String::new(),
            skin: mixer_skin::by_id(""),
            config: MeterConfig::default(),
            cable: None,
            reorder_marker: None,
            separators: Vec::new(),
            layout: (Rect::default(), String::new(), false),
            tips: Vec::new(),
            preset_target: None,
        }
    }
}

fn strip_of(
    project: &Project,
    registry: &[DeviceInfo],
    row: &TrackRow,
    rows: &TrackRows,
    width: i32,
) -> MixerStrip {
    // The outermost folder above it.
    let mut folder = None;
    let mut parent = row.parent;
    while !parent.is_nil() {
        let Some(i) = rows.find(parent) else { break };
        let p = &rows.tracks[i];
        folder = Some((p.colour, p.name.clone()));
        parent = p.parent;
    }
    MixerStrip {
        id: row.id,
        name: row.name.clone(),
        colour: row.colour,
        master: row.master,
        vca: row.caps.is_vca(),
        state: row.state,
        folder,
        width,
        stereo_width: project.track_width(row.id),
        // The flag AND a render to play (C++ `Track::isFrozen`), as the header reads it: a project
        // whose freeze file is gone plays live, and its strip must not say otherwise
        // (`Project::is_track_edit_locked`).
        frozen: project.is_track_edit_locked(row.id),
        chain: cols::chain_of(project, row.id, registry),
        sends: cols::send_rows(project, row.id),
        vca_label: cols::vca_label(project, row.id),
        previews: Vec::new(),
        hidden: false,
    }
}

/// The read-outs' two lines: the gain on top and the pan under it, or the gain alone
/// (`gainReadoutBounds`, `panReadoutBounds`).
pub fn readout_halves(area: Rect, show_pan: bool) -> (Rect, Rect) {
    if !show_pan || area.is_empty() {
        return (area, Rect::default());
    }
    let mut a = area;
    let top = a.cut_top(area.h / 2);
    (top, a)
}

impl Mixer {
    /// The strips again, from the project; the hidden ones only while they are peeked at.
    pub fn refresh(&mut self, project: &Project, view: &ViewState) {
        self.vca_nodes = crate::vca_mark::VcaNodes::of(project);
        self.silence = crate::silenced::SilenceNodes::of(project);
        let rows = TrackRows::of(project);
        let peek = view.is_showing_hidden(View::Mixer);
        let mixer_rows = project.mixer_rows();
        let shown = |e: &zonus_model::track_layouts::Entry| {
            (e.visible || peek) && self.cue.shows(project, e.track) && rows.find(e.track).is_some()
        };
        self.separators = crate::mixer_layouts::separators_of(&mixer_rows, &shown);
        self.layout_label = crate::mixer_layouts::label(project);
        self.strips = mixer_rows
            .into_iter()
            .filter(|e| !e.track.is_nil() && (e.visible || peek))
            // The cue bus is the master column, not a strip; "only in this mix" drops the rest.
            .filter(|e| self.cue.shows(project, e.track))
            .filter_map(|e| {
                let i = rows.find(e.track)?;
                let mut s = strip_of(project, &self.registry, &rows.tracks[i], &rows, e.width);
                s.hidden = !e.visible;
                Some(s)
            })
            .collect();
        let bus = self.cue.bus_in(project);
        self.master = rows
            .tracks
            .iter()
            .find(|t| bus.map_or(t.master, |b| t.id == b))
            .map(|t| {
                strip_of(
                    project,
                    &self.registry,
                    t,
                    &rows,
                    project.track_mixer_width(t.id),
                )
            })
            // The bus takes the master column for as long as its mix is up.
            .map(|mut m| {
                m.master = true;
                m
            });
        self.has_vca = rows.tracks.iter().any(|t| t.caps.is_vca());
        self.refresh_cue(project);
        self.refresh_previews(project);
        self.clamp();
    }

    /// The meter's channel count per track, as the engine runs them.
    pub fn set_channels(&mut self, channels: Vec<(Uuid, usize)>) {
        self.channels = channels;
    }

    pub fn set_size(&mut self, w: i32, h: i32) {
        self.width = w.max(0);
        self.height = h.max(0);
        self.clamp();
    }

    fn width_of(&self, s: &MixerStrip) -> i32 {
        if s.width > 0 {
            s.width
        } else {
            self.skin.metrics.strip_width
        }
    }

    /// The skin `id` names (Modern for an unknown one); the strips are laid out again.
    pub fn set_skin(&mut self, id: &str) {
        self.skin = mixer_skin::by_id(id);
        self.clamp();
    }

    /// The master's column width; 0 without one.
    pub fn master_width(&self) -> i32 {
        self.master_w()
    }

    /// The strips' area's width: what the scrollbar spans.
    pub fn strips_width(&self) -> i32 {
        self.tracks_area().w
    }

    fn master_w(&self) -> i32 {
        self.master.as_ref().map_or(0, |m| self.width_of(m))
    }

    /// The strips' area: the panel less the header band and the master's column.
    pub(crate) fn tracks_area(&self) -> Rect {
        let mut r = Rect::new(0, 0, self.width, self.height);
        r.cut_top(self.skin.metrics.header_h);
        if self.options.master_on_left {
            r.cut_left(self.master_w());
        } else {
            r.cut_right(self.master_w());
        }
        r
    }

    pub fn content_width(&self) -> i32 {
        let seps = self.separators.len() as i32 * crate::mixer_layouts::SEPARATOR_W;
        self.strips.iter().map(|s| self.width_of(s)).sum::<i32>() + seps
    }

    fn clamp(&mut self) {
        let max = (self.content_width() - self.tracks_area().w).max(0);
        self.scroll_x = self.scroll_x.clamp(0, max);
    }

    pub fn scroll_by(&mut self, dx: i32) {
        self.scroll_x += dx;
        self.clamp();
    }

    /// Something dragged over the strips at panel `x`: within 32 px of either end of their area
    /// the strips scroll toward it, by as much as it is inside that border, at most 14 px. Per move of the pointer, not on a timer. True when
    /// they moved.
    pub fn edge_scroll(&mut self, x: i32) -> bool {
        const BORDER: i32 = 32;
        const MAX_STEP: i32 = 14;
        let area = self.tracks_area();
        let local = x - area.x;
        let dx = if local < BORDER {
            BORDER - local
        } else if local >= area.w - BORDER {
            (area.w - BORDER) - local
        } else {
            0
        };
        let before = self.scroll_x;
        self.scroll_by(-dx.clamp(-MAX_STEP, MAX_STEP));
        self.scroll_x != before
    }

    fn channels_of(&self, id: Uuid) -> usize {
        self.channels
            .iter()
            .find(|(t, _)| *t == id)
            .map_or(2, |(_, n)| *n)
    }

    /// The track whose strip is under panel (x, y): a cable's target. Never the master's column,
    /// which is the mix's destination, not a track a send goes to (C++ `stripTrackAt`).
    pub fn strip_track_at(&self, x: i32, y: i32) -> Option<Uuid> {
        let area = self.tracks_area();
        if !area.contains(x, y) {
            return None;
        }
        self.placed()
            .into_iter()
            .find(|(s, r)| !s.master && r.strip.contains(x, y))
            .map(|(s, _)| s.id)
    }

    /// The bands every strip shares, for the strips' area as it is now.
    pub fn bands(&self) -> Bands {
        Bands::with_column(
            &self.skin.metrics,
            &self.options,
            self.tracks_area().h,
            self.has_vca,
            self.natural_insert_column(),
        )
    }

    /// Every strip on screen and where it is, the master last.
    pub fn placed(&self) -> Vec<(&MixerStrip, StripRects)> {
        let area = self.tracks_area();
        let bands = self.bands();
        let mut x = area.x - self.scroll_x;
        let mut out = Vec::new();
        for (i, s) in self.strips.iter().enumerate() {
            // A layout's separators before it: narrow columns of their own.
            let seps = self.separators.iter().filter(|s| s.before == i).count() as i32;
            x += seps * crate::mixer_layouts::SEPARATOR_W;
            let w = self.width_of(s);
            if x + w > area.x && x < area.right() {
                let kind = if s.vca {
                    StripKind::Vca
                } else {
                    StripKind::Track
                };
                let r = Rect::new(x, area.y, w, area.h);
                out.push((
                    s,
                    strip_rects(r, &bands, kind, self.channels_of(s.id), &s.previews),
                ));
            }
            x += w;
        }
        if let Some(m) = &self.master {
            let w = self.width_of(m);
            let mx = if self.options.master_on_left {
                0
            } else {
                self.width - w
            };
            let r = Rect::new(mx, area.y, w, area.h);
            out.push((
                m,
                master_rects(r, &bands, self.channels_of(m.id), &m.previews),
            ));
        }
        out
    }

    /// What a press at panel (x, y) is over: the strip's track, the part, and its rectangle.
    pub fn slot_at(&self, x: i32, y: i32) -> Option<(Uuid, MixerSlot, Rect)> {
        let placed = self.placed();
        // The master's column first: it is over the strips' area.
        let hit = placed.iter().rev().find(|(_, r)| r.strip.contains(x, y));
        // A width grip straddles a strip's right edge: over the next strip's first pixels, or the
        // empty space after the last one.
        if hit.is_none_or(|(s, _)| !s.master)
            && let Some((g, gr)) = placed.iter().find(|(g, gr)| {
                !g.master
                    && (x - gr.strip.right()).abs() <= WIDTH_GRIP
                    && y >= gr.strip.y
                    && y < gr.strip.bottom()
            })
        {
            return Some((g.id, MixerSlot::WidthGrip, gr.strip));
        }
        let (s, r) = hit?;
        let (gain_ro, pan_ro) = readout_halves(r.readouts, self.shows_pan_readout(s));
        let mut slots = vec![
            (r.name, MixerSlot::Name),
            (r.pan, MixerSlot::Pan),
            (r.phase, MixerSlot::Phase),
            (r.fx, MixerSlot::Fx),
            (r.width, MixerSlot::Width),
            (r.sends_pad, MixerSlot::SendsPad),
            (r.receives_pad, MixerSlot::ReceivesPad),
            (r.in_pad, MixerSlot::InPad),
            (r.out_pad, MixerSlot::OutPad),
            (r.vca_slot, MixerSlot::VcaSlot),
            (r.mono, MixerSlot::Mono),
            (r.dim, MixerSlot::Dim),
            (r.buttons[0], MixerSlot::Input),
            (r.buttons[1], MixerSlot::Arm),
            (r.buttons[2], MixerSlot::Mute),
            (r.buttons[3], MixerSlot::Solo),
            (r.fader, MixerSlot::Fader),
            (r.meter, MixerSlot::Meter),
            (gain_ro, MixerSlot::GainReadout),
            (pan_ro, MixerSlot::PanReadout),
        ];
        slots.extend(
            r.inserts
                .iter()
                .enumerate()
                .map(|(i, r)| (*r, MixerSlot::Insert(i))),
        );
        slots.extend(
            r.sends
                .iter()
                .enumerate()
                .map(|(i, r)| (*r, MixerSlot::Send(i))),
        );
        // The cue bus's pan knob, where the master's correlation and loudness are.
        if s.master && self.cue_state.bus == Some(s.id) {
            slots.push((
                crate::mixer_cue::cue_pan_rect(r, self.skin.metrics.pan_h),
                MixerSlot::Pan,
            ));
        }
        let (rect, slot) = slots
            .into_iter()
            .find(|(rect, _)| !rect.is_empty() && rect.contains(x, y))
            .unwrap_or((r.strip, MixerSlot::Body));
        Some((s.id, slot, rect))
    }

    /// A stereo width (0..2, 1 normal) dragged `up` pixels from `start`: the whole range in 120,
    /// as the pan knob's, caught on normal.
    pub fn dragged_stereo_width(start: f32, up: f32) -> f32 {
        crate::strip_math::caught((start + up / 120.0 * 2.0).clamp(0.0, 2.0), 1.0, 2.0)
    }

    /// The strip's stored width from a drag of its grip: `start` the width the drag began at,
    /// `dx` how far it went; clamped as the model clamps it.
    pub fn dragged_width(start: i32, dx: i32) -> i32 {
        (start + dx).clamp(
            zonus_model::project::MIN_MIXER_WIDTH,
            zonus_model::project::MAX_MIXER_WIDTH,
        )
    }

    /// A strip's width now, its own or the skin's.
    pub fn strip_width(&self, id: Uuid) -> i32 {
        self.strips
            .iter()
            .chain(self.master.iter())
            .find(|s| s.id == id)
            .map_or(self.skin.metrics.strip_width, |s| self.width_of(s))
    }

    /// The master's loudness read-outs: momentary over integrated (`paintLoudness`).
    pub fn loudness_labels(momentary: f32, integrated: f32) -> (String, String) {
        use crate::strip_math::lufs_label;
        (
            format!("M {}", lufs_label(momentary)),
            format!("I {} LUFS", lufs_label(integrated)),
        )
    }

    /// The strips as they are to be drawn; `held` is a control being dragged (its live value).
    pub fn scene(
        &self,
        view: &ViewState,
        metering: &MeteringState,
        config: MeterConfig,
        held: Option<(Uuid, MixerSlot, f32)>,
    ) -> MixerScene {
        let placed = self.placed();
        let mut strips = Vec::with_capacity(placed.len());
        let mut prev_folder: Option<String> = None;
        let silenced = self.silence.silenced(&self.automated);
        for (s, mut r) in placed {
            // A separator breaks a folder's run: the band after it names the folder again.
            if self
                .separators
                .iter()
                .any(|sep| self.strips.get(sep.before).is_some_and(|t| t.id == s.id))
            {
                prev_folder = None;
            }
            let live = |slot| held.and_then(|(id, hs, v)| (id == s.id && hs == slot).then_some(v));
            let mut st = s.state;
            crate::track_layout::apply_automated(&self.automated, s.id, &mut st);
            // In a cue mix a strip's fader, pan, M and Ø are its send's; no VCA reaches a send.
            let cue = self.cue_override(s, &mut st);
            let silence = silenced.get(&s.id).copied().unwrap_or_default();
            let silenced = match &cue {
                // Its M is the send's here; one not in the mix has its own veil.
                Some(crate::mixer_cue::StripCue::Send { tap }) => {
                    tap.is_some() && (st.muted || silence.solo_cut)
                }
                _ => silence.is_silent(),
            };
            let gain = live(MixerSlot::Fader).unwrap_or(st.gain);
            let pan = live(MixerSlot::Pan).unwrap_or(st.pan);
            // The bus in the master column meters the bus: the main output under its name is the
            // one thing a cue mix must never show.
            let meter = if s.master && cue.is_none() {
                meter_draw(r.meter, metering.output(), config, self.skin.look)
            } else {
                meter_draw(r.meter, metering.track(s.id), config, self.skin.look)
            };
            let inserts = cols::insert_cells(&s.chain, r.inserts.len(), &self.stand_ins);
            let minis = r
                .previews
                .iter()
                .filter_map(|p| s.chain.get(p.index).map(|c| (p.mini, c.device)))
                .collect();
            let mut sends = cols::send_positions(&s.sends, r.sends.len());
            if let Some((_, index, gain)) = self.held_send.filter(|(id, ..)| *id == s.id)
                && let Some(l) = sends
                    .get_mut(index)
                    .filter(|l| l.kind == cols::SendKind::Send)
            {
                l.level = crate::send_level::to_proportion(gain);
                l.db = gain_db_label(gain);
            }
            // What the VCAs above make of the fader: its second mark, and the slot's dB. A VCA fader
            // being dragged moves its members' marks with it.
            let held_fader =
                held.and_then(|(id, hs, v)| (hs == MixerSlot::Fader).then_some((id, v)));
            let vca_gain = match cue {
                Some(crate::mixer_cue::StripCue::Send { .. }) => 1.0,
                _ => self.vca_nodes.contribution(s.id, held_fader).gain,
            };
            let fader = fader_draw(gain, crate::vca_mark::heard_gain(gain, vca_gain));
            let band = if s.master {
                None
            } else {
                s.folder.as_ref().map(|(c, name)| {
                    let first = prev_folder.as_deref() != Some(name.as_str());
                    (*c, first.then(|| name.clone()))
                })
            };
            prev_folder = s.folder.as_ref().map(|(_, n)| n.clone());
            strips.push(StripDraw {
                id: s.id,
                master: s.master,
                selected: view.is_track_selected(s.id),
                colour: s.colour,
                name: if s.master && cue.is_some() {
                    s.name.to_uppercase()
                } else if s.master {
                    "MASTER".into()
                } else {
                    s.name.clone()
                },
                band,
                fader,
                pan,
                switches: [st.monitoring, st.armed, st.muted, st.soloed],
                solo_safe: st.solo_safe,
                always_live: st.always_live,
                gain_label: format!("{} dB", gain_db_label(gain)),
                pan_label: self.shows_pan_readout(s).then(|| pan_label(pan)),
                meter,
                vca: s.vca,
                phase: st.phase,
                fx: FxPad {
                    missing: self.missing.iter().any(|(t, _)| *t == s.id),
                    ..FxPad::of(
                        s.frozen,
                        self.fx_open.contains(&s.id),
                        st.has_fx,
                        st.fx_bypassed,
                    )
                },
                routing: st.routing,
                width: self
                    .held_width
                    .filter(|(id, _)| *id == s.id)
                    .map_or(s.stereo_width, |(_, w)| w)
                    / 2.0,
                inserts,
                sends,
                vca_label: (!r.vca_slot.is_empty()).then(|| {
                    let (label, lit) = s.vca_label.clone();
                    match crate::vca_mark::slot_db(vca_gain).filter(|_| lit) {
                        Some(db) => (format!("{label}  {db}"), lit),
                        None => (label, lit),
                    }
                }),
                // The bus's M and S stand where MONO and DIM do.
                mono: if cue.is_some() { st.muted } else { self.mono },
                dim: if cue.is_some() { st.soloed } else { self.dim },
                // The bus's own output: the master's says nothing about where the cue goes.
                out_label: if cue.is_some() {
                    "OUT".into()
                } else if self.master_out.is_empty() {
                    "OUT  1/2".into()
                } else {
                    self.master_out.clone()
                },
                correlation: 0.0,
                // The loudness measures the main output: blank under a bus's name.
                loudness: if cue.is_some() {
                    (String::new(), String::new())
                } else {
                    Self::loudness_labels(f32::NEG_INFINITY, f32::NEG_INFINITY)
                },
                rects: std::mem::take(&mut r),
                cue,
                minis,
                hidden: s.hidden,
                silenced,
            });
        }
        let cable = self.cable.as_ref().and_then(|c| {
            let targets: Vec<(Uuid, Rect)> = strips
                .iter()
                .filter(|s| !s.master)
                .map(|s| (s.id, s.rects.strip))
                .collect();
            c.strip_scene(&targets)
        });
        let rows: Vec<Rect> = strips
            .iter()
            .filter(|s| !s.master)
            .map(|s| s.rects.strip)
            .collect();
        let reorder_marker = self.reorder.and_then(|r| r.marker(&rows));
        let preset_target = self.preset_hover.and_then(|t| {
            strips
                .iter()
                .find(|s| !s.master && s.id == t)
                .map(|s| s.rects.strip)
        });
        let header = Rect::new(0, 0, self.width, self.skin.metrics.header_h);
        MixerScene {
            strips,
            header,
            header_label: self.skin.header_label(),
            skin: self.skin,
            config,
            cable,
            reorder_marker,
            separators: self
                .placed_separators()
                .into_iter()
                .map(|(r, s)| (r, s.label.clone(), s.colour))
                .collect(),
            layout: (
                crate::mixer_layouts::name_slot(header),
                self.layout_label.0.clone(),
                self.layout_label.1,
            ),
            tips: Vec::new(),
            preset_target,
        }
    }
}
