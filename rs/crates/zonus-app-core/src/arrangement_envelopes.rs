//! The automation envelopes under their tracks (the drawing half of the C++ `AutomationLane::paint`
//! and `TrackHeaderColumn::paintAutomationHeaders`): for each band on screen, the curve sampled a
//! point a pixel column, its nodes and bend handles, the neutral line, and the header block that
//! names it. Bands come from `TrackRows::envelope_bands`, the one resolver both columns read.
//!
//! Editing is `envelope_edit.rs` and `envelope_menu.rs`. Not yet: a device parameter's own name
//! (the running device's, P4).

use zonus_box::Uuid;
use zonus_model::automation_curve::{AutomationCurve, HOLD};
use zonus_model::automation_target as target;
use zonus_model::project::Project;
use zonus_model::schema::key;

use crate::arrangement::{Arrangement, GridLine};
use crate::midi_lane::controller_name;
use crate::strip_math::fader_top_gain;
use crate::typed_number::round_to_int;
use crate::view_state::ViewState;

/// A node's radius, and how far apart a segment's ends must be for its bend handle
/// (`kNodeRadius`, `4 * kBendRadius`).
pub const NODE_RADIUS: f32 = 4.0;
const BEND_RADIUS: i32 = 5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnvelopeNode {
    pub x: f32,
    pub y: f32,
    /// Its segment holds: a square, as the tempo lane's jump.
    pub hold: bool,
    pub selected: bool,
}

/// One envelope on screen, in the lanes' viewport; everything inside it is relative to its top.
#[derive(Clone, Debug, PartialEq)]
pub struct Envelope {
    pub lane: Uuid,
    pub y: f32,
    pub height: f32,
    /// Drawn over the clips of its track: no ground, no grid, no neutral line, a thicker curve.
    pub overlay: bool,
    /// Packed ARGB of its own colour; 0 is the theme's accent.
    pub colour: u32,
    /// Enabled; a curve not in force is greyed.
    pub in_force: bool,
    pub neutral: f32,
    pub curve: Vec<(f32, f32)>,
    pub bends: Vec<(f32, f32)>,
    pub nodes: Vec<EnvelopeNode>,
    /// An envelope over the clips has no header block: its name plate instead.
    pub label: Option<OverlayLabel>,
    /// A write pass is open on it: what is being performed, drawn over the curve it is about to
    /// replace (C++ `getOpenWritePoints`), and the band framed so a pass that has not moved the
    /// curve yet still shows.
    pub writing: bool,
    pub write_pass: Vec<(f32, f32)>,
}

/// The name plate of an envelope drawn over the clips (C++ `AutomationLane::labelBounds`, its
/// paint): pinned to the left edge of what is visible, one per overlay stacked down the track's
/// lane and kept inside it; `y` relative to the envelope's top. The painter sizes it to its text.
/// A press on it opens the lane's menu.
#[derive(Clone, Debug, PartialEq)]
pub struct OverlayLabel {
    pub y: f32,
    pub height: f32,
    pub name: String,
    /// The name in the text colour: the lane is switched on (frozen or not).
    pub on: bool,
    /// In brackets after the name: "(writing)", "(frozen)", "(no MIDI out)", else the mode, Read
    /// included.
    pub state: String,
    /// The state in the record colour: writing, or armed to write.
    pub loud: bool,
}

/// Why a drawn envelope may not be what is heard (C++ `AutomationLane::paint`,
/// `paintAutomationHeaders`): a pass writing it now (the curve is the old one until it commits),
/// already baked into a freeze, or a controller with nowhere to go.
struct LaneState {
    writing: bool,
    baked: bool,
    unrouted: bool,
    mode: target::AutoMode,
}

impl LaneState {
    fn of(project: &Project, lane: Uuid) -> Self {
        Self {
            writing: project.is_writing_automation(lane),
            baked: project.is_automation_baked_in(lane),
            unrouted: project.is_automation_unrouted(lane),
            mode: project.automation_mode(lane),
        }
    }

    /// The header block's word, upper case; empty in plain Read.
    fn block_word(&self) -> String {
        match self {
            Self { writing: true, .. } => "WRITING".into(),
            Self { baked: true, .. } => "FROZEN".into(),
            Self { unrouted: true, .. } => "NO MIDI OUT".into(),
            Self { mode, .. } if *mode != target::AutoMode::Read => mode.name().to_uppercase(),
            _ => String::new(),
        }
    }

    /// The plate's bracket: the same reasons first, then the mode, Read included.
    fn plate_word(&self) -> String {
        match self {
            Self { writing: true, .. } => "(writing)".into(),
            Self { baked: true, .. } => "(frozen)".into(),
            Self { unrouted: true, .. } => "(no MIDI out)".into(),
            Self { mode, .. } => format!("({})", mode.name()),
        }
    }

    /// Frozen or unrouted: said quietly, it is why nothing is heard, not something about to happen.
    fn quiet(&self) -> bool {
        self.baked || self.unrouted
    }

    fn loud(&self) -> bool {
        !self.quiet() && (self.writing || self.mode != target::AutoMode::Read)
    }
}

/// Overlay `index`'s plate in a lane `lane_h` tall: (y, height).
fn label_slot(index: usize, lane_h: f32) -> (f32, f32) {
    let h = (lane_h - 4.0).clamp(10.0, 16.0);
    let y = (2.0 + index as f32 * (h + 2.0)).min((lane_h - h - 1.0).max(0.0));
    (y, h)
}

/// An envelope band's header block: its swatch, name and mode past Read.
#[derive(Clone, Debug, PartialEq)]
pub struct EnvelopeHeader {
    pub y: f32,
    pub height: f32,
    pub name: String,
    pub colour: u32,
    pub on: bool,
    /// "WRITING", "FROZEN", "NO MIDI OUT", else "TOUCH", "LATCH", "WRITE"; empty in Read.
    pub mode: String,
    /// The state muted rather than in the record colour: frozen or unrouted, why it is not heard.
    pub quiet: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EnvelopesScene {
    /// The bands' grid: snap lines and bars, no beats (a beat line under every point is a grid to
    /// squint through).
    pub lines: Vec<GridLine>,
    pub envelopes: Vec<Envelope>,
}

/// What a lane is called in its header (`getAutomationDisplayName`): a device's lanes by the
/// device's name -- a built-in device's from its running processor -- and a parameter by the
/// running device's own name for it, its id until the device can say.
pub fn display_name(project: &Project, lane: Uuid) -> String {
    let owner = project.automation_owner_of(lane);
    let k = project.automation_key(lane);
    if project.graph().get_box(owner).is_none() {
        return k;
    }
    // C++ `getDeviceDisplayName`: the box's name, else the running processor's, else its id.
    let device = || project.device_display_name(owner);
    match k.as_str() {
        x if x == key::GAIN => return "Volume".into(),
        x if x == key::PAN => return "Pan".into(),
        x if x == key::WIDTH => return "Width".into(),
        x if x == key::WET => return "FX Return".into(),
        x if x == key::MIX => return format!("{} Mix", device()).trim_start().to_string(),
        x if x == key::MUTED => return "Mute".into(),
        _ => {}
    }
    if let cc @ 0.. = target::parse_cc(&k) {
        return controller_name(cc);
    }
    if let Some((dest, field)) = target::parse_send(&k) {
        let to = project
            .graph()
            .get_box(dest)
            .map_or_else(|| "Send".into(), |d| d.get(key::NAME).to_text());
        let what = match field {
            target::PAN_FIELD => " (Pan)",
            target::MUTE_FIELD => " (Mute)",
            _ => "",
        };
        return format!("Send to {to}{what}");
    }
    // The parameter's own name, as the running device calls it ("Cutoff", not `cutoff`); the bare
    // id while the device does not run or has no such parameter, as C++ names it.
    if let Some(id) = k.strip_prefix(key::PARAM_PREFIX) {
        return match project.device_param_name(owner, id) {
            Some(label) => format!("{} \u{b7} {label}", device()),
            None => id.to_string(),
        };
    }
    k
}

/// A lane's vertical axis: its range, and the taper it interpolates on (`refreshRange`).
pub(crate) struct Axis {
    lo: f64,
    hi: f64,
    pub(crate) curve: AutomationCurve,
}

/// How close to the neutral line, in pixels, a dragged value lands on it (`kNeutralSnap`).
const NEUTRAL_SNAP_PX: f64 = 5.0;

impl Axis {
    pub(crate) fn of(project: &Project, lane: Uuid) -> Self {
        let owner = project.automation_owner_of(lane);
        let k = project.automation_key(lane);
        // The model does not answer a fader's range: how loud it goes is the application's.
        let (lo, hi) = project
            .automation_range(owner, &k)
            .unwrap_or((0.0, f64::from(fader_top_gain())));
        Self {
            lo,
            hi,
            curve: project.automation_curve(lane),
        }
    }

    /// The lowest and highest value the target takes.
    pub(crate) fn range(&self) -> (f64, f64) {
        (self.lo, self.hi)
    }

    /// The y of `value` in a band `height` tall (`yForValueF`), not rounded: a curve sampled per
    /// column and rounded per column is a staircase.
    pub(crate) fn y(&self, value: f64, height: f32) -> f32 {
        let span = self.hi - self.lo;
        let u = match self.curve.value_range() {
            Some(r) => r.to_normalised(value.clamp(self.lo, self.hi)),
            None if span > 0.0 => (value - self.lo) / span,
            None => 0.0,
        }
        .clamp(0.0, 1.0);
        ((1.0 - u) * f64::from((height - 1.0).max(1.0))) as f32
    }

    /// The value at band y `y` of a band `height` tall (`valueForY`): a switch's top or bottom, else
    /// on the axis, landing on the neutral line within 5 px unless `free`.
    pub(crate) fn value_for_y(&self, y: f32, height: f32, boolean: bool, free: bool) -> f64 {
        let h = f64::from((height - 1.0).max(1.0));
        let u = (1.0 - f64::from(y) / h).clamp(0.0, 1.0);
        if boolean {
            return if u >= 0.5 { self.hi } else { self.lo };
        }
        let value = match self.curve.value_range() {
            Some(r) => r.from_normalised(u),
            None => self.lo + u * (self.hi - self.lo),
        };
        let neutral = self.neutral();
        if !free
            && f64::from((self.y(neutral, height) - self.y(value, height)).abs()) <= NEUTRAL_SNAP_PX
        {
            return neutral;
        }
        value
    }

    /// 0 for a bipolar axis, unity for a gain-like one, else the bottom (`neutralValue`).
    pub(crate) fn neutral(&self) -> f64 {
        if self.lo < 0.0 && self.hi > 0.0 {
            0.0
        } else if self.hi > 1.0 && self.lo <= 0.0 {
            1.0
        } else {
            self.lo
        }
    }
}

impl Arrangement {
    /// The envelope bands on screen, and their header blocks (an overlay has none).
    pub fn envelopes(
        &self,
        project: &Project,
        view: &ViewState,
    ) -> (EnvelopesScene, Vec<EnvelopeHeader>) {
        let mut scene = EnvelopesScene {
            lines: self.grid(view, false, true),
            envelopes: Vec::new(),
        };
        let mut headers = Vec::new();
        let (top, bottom) = (self.scroll_y, self.scroll_y + self.height);
        for lane in self.lanes() {
            let mut overlays = 0;
            for band in self.rows.envelope_bands(lane, view.zoom_y()) {
                let index = overlays;
                overlays += usize::from(band.overlay);
                let (y0, y1) = (f64::from(band.top), f64::from(band.top + band.height));
                if y1 <= top || y0 >= bottom {
                    continue;
                }
                let y = (y0 - top) as f32;
                let enabled = project.is_automation_enabled(band.lane);
                let state = LaneState::of(project, band.lane);
                // In force: switched on, and neither baked into a freeze nor unrouted -- greyed
                // otherwise, since all three answer "why can I see this and not hear it".
                let in_force = enabled && !state.quiet();
                let colour = project.automation_colour(band.lane);
                if !band.overlay {
                    headers.push(EnvelopeHeader {
                        y,
                        height: band.height as f32,
                        name: display_name(project, band.lane),
                        colour,
                        on: in_force,
                        mode: state.block_word(),
                        quiet: state.quiet(),
                    });
                }
                let mut e = self.envelope(project, view, band, y, in_force, colour);
                if band.overlay {
                    let (y, height) = label_slot(index, e.height);
                    e.label = Some(OverlayLabel {
                        y,
                        height,
                        name: display_name(project, band.lane),
                        on: enabled,
                        state: state.plate_word(),
                        loud: state.loud(),
                    });
                }
                scene.envelopes.push(e);
            }
        }
        (scene, headers)
    }

    fn envelope(
        &self,
        project: &Project,
        view: &ViewState,
        band: crate::track_layout::EnvelopeBand,
        y: f32,
        in_force: bool,
        colour: u32,
    ) -> Envelope {
        let mut axis = Axis::of(project, band.lane);
        // A drag or a bend under way: the curve as it will be.
        if let Some(pts) = self.envelope_preview(project, band.lane) {
            axis.curve.set_points(pts);
        }
        let h = band.height as f32;
        let tc = project.time_conv();
        let ppb = view.pixels_per_beat();
        let x_of = |s: i64| {
            let beats = self.tempo.time_to_beat(tc.to_seconds(s));
            round_to_int(f64::from(round_to_int(beats * ppb)) - self.scroll_x)
        };
        // Never snapped: the curve is what is played, not where a hand would land.
        let sample_at = |x: i32| {
            let cx = f64::from(x) + self.scroll_x;
            tc.to_samples(
                self.tempo
                    .beat_to_time(if ppb > 0.0 { cx / ppb } else { 0.0 }),
            )
        };
        let pts = axis.curve.points();
        let width = self.width.ceil() as i32;
        let mut curve = Vec::new();
        if let Some(first) = pts.first() {
            let x0 = x_of(first.pos).clamp(0, width);
            // Half a pixel down, so a 1.5 px stroke straddles a pixel centre.
            let y_first = axis.y(first.value, h) + 0.5;
            curve.push((0.0, y_first));
            curve.push((x0 as f32, y_first));
            for x in x0..=width {
                curve.push((x as f32, axis.y(axis.curve.value_at(sample_at(x)), h) + 0.5));
            }
        }
        let owner = project.automation_owner_of(band.lane);
        let boolean =
            project.is_automation_target_boolean(owner, &project.automation_key(band.lane));
        let mut bends = Vec::new();
        for w in pts.windows(2).filter(|_| !boolean) {
            if w[0].curve == HOLD {
                continue;
            }
            let (xa, xb) = (x_of(w[0].pos), x_of(w[1].pos));
            if xb - xa < 4 * BEND_RADIUS || xb < 0 || xa > width {
                continue;
            }
            let mx = (xa + xb) / 2;
            bends.push((
                mx as f32,
                axis.y(axis.curve.value_at(sample_at(mx)), h) + 0.5,
            ));
        }
        let nodes = pts
            .iter()
            .enumerate()
            .map(|(i, p)| EnvelopeNode {
                x: x_of(p.pos) as f32,
                y: round_to_int(f64::from(axis.y(p.value, h))) as f32,
                hold: p.curve == HOLD,
                selected: view.is_automation_point_selected(band.lane, i as i32),
            })
            .filter(|n| n.x > -NODE_RADIUS && n.x < width as f32 + NODE_RADIUS)
            .collect();
        let writing = project.is_writing_automation(band.lane);
        let write_pass = (project.open_write_points(band.lane).iter())
            .map(|p| (x_of(p.pos) as f32, axis.y(p.value, h) + 0.5))
            .collect();
        Envelope {
            lane: band.lane,
            y,
            height: h,
            overlay: band.overlay,
            colour,
            in_force,
            neutral: round_to_int(f64::from(axis.y(axis.neutral(), h))) as f32,
            curve,
            bends,
            nodes,
            label: None,
            writing,
            write_pass,
        }
    }
}
