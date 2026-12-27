//! Where everything on a strip and on the master's column goes (the C++ `MixerView::resized`): the
//! folder band, the name, the pan knob with Ø and the FX pad in the gaps beside it, the width knob,
//! the I/R/M/S buttons, the routing row (S/R, IN, OUT), the insert column, the send section, the
//! gap, then from the bottom the read-outs and the VCA group slot, and the fader with the meter in
//! what is left. The master lays its monitor controls, loudness, FX and OUT out in the same bands,
//! so every fader sits on one line.
//!
//! The insert column is the same height on every strip, and the room it gets is what is left after
//! everything not negotiable -- the fader's minimum included: a section yields to the fader, never
//! the other way round.

use crate::geometry::Rect;
use crate::meter_style as ms;
use crate::mixer::MixerOptions;
use crate::mixer_insert_layout as ins;
use crate::mixer_send_layout as snd;
use crate::mixer_skin::StripMetrics;

/// The folder band above a strip's name (`kBandH`), always reserved.
pub const BAND_H: i32 = 11;
/// The routing pad row: S/R, IN, OUT (`kRoutingH`), and the 2 px above it.
pub const ROUTING_H: i32 = 18;
const ROUTING_GAP: i32 = 2;
/// The VCA group slot under the fader, only while the project has a VCA (`kVcaSlotH`).
pub const VCA_SLOT_H: i32 = 14;
/// The master's MONO / DIM row and the correlation meter under it (`kMasterControlsH`).
pub const MASTER_CONTROLS_H: i32 = 30;
/// The master's LUFS read-out (`kMasterLoudnessH`).
pub const MASTER_LOUDNESS_H: i32 = 26;
/// The master's FX pad on its routing row (`kMasterFxW`).
pub const MASTER_FX_W: i32 = 40;

/// What a strip is: a track's carries a signal, a VCA's moves faders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StripKind {
    Track,
    Vca,
}

/// The sizes every strip shares, worked out once per layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bands {
    pub metrics: StripMetrics,
    pub options: MixerOptions,
    /// The insert column's height: the tallest strip's, capped by the room left.
    pub inserts: i32,
    /// The send section's, its gap included; 0 when it is off.
    pub sends: i32,
    pub has_vca: bool,
}

impl Bands {
    /// The bands for strips `height` tall (the strips' area, header and scrollbar off), the insert
    /// column a column of bare headers.
    pub fn of(metrics: &StripMetrics, options: &MixerOptions, height: i32, has_vca: bool) -> Self {
        Self::with_column(metrics, options, height, has_vca, 0)
    }

    /// As `of`, the insert column `natural` tall: the tallest strip's own (`natural_column_height`
    /// over its devices' previews), never below a column of bare headers -- an empty mixer still has
    /// positions to click on.
    pub fn with_column(
        metrics: &StripMetrics,
        options: &MixerOptions,
        height: i32,
        has_vca: bool,
        natural: i32,
    ) -> Self {
        let m = metrics;
        let o = options;
        let sends = if o.show_sends {
            snd::section_height(o.send_slots)
        } else {
            0
        };
        let fixed = 4
            + 4
            + BAND_H
            + m.name_h
            + if o.show_pan { m.pan_h } else { 0 }
            + if o.show_width { m.pan_h } else { 0 }
            + if o.show_buttons { m.btn_h } else { 0 }
            + ROUTING_GAP
            + ROUTING_H
            + m.gap
            + if o.show_readouts { m.readout_h } else { 0 }
            + if has_vca { VCA_SLOT_H } else { 0 }
            + sends
            + ins::MIN_FADER_HEIGHT;
        let natural = if o.show_inserts {
            natural.max(ins::natural_column_height(o.insert_slots, false, &[]))
        } else {
            0
        };
        Self {
            metrics: *m,
            options: *o,
            inserts: ins::clamp_column_height(natural, height - fixed),
            sends,
            has_vca,
        }
    }
}

/// Where one strip's parts are, in the panel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StripRects {
    pub strip: Rect,
    pub band: Rect,
    pub name: Rect,
    /// The knob's square; empty without a pan row (a VCA's and the master's).
    pub pan: Rect,
    /// Ø, in the gap right of the knob; the FX pad, stacked in the gap left of it.
    pub phase: Rect,
    pub fx: Rect,
    /// The stereo width knob's row, when shown.
    pub width: Rect,
    /// I, R, M, S; a VCA has M and S, the master none.
    pub buttons: [Rect; 4],
    /// The routing row: S/R's two halves, IN, OUT. The master's has its FX pad (`fx`) and its
    /// output bus (`out_pad`).
    pub sends_pad: Rect,
    pub receives_pad: Rect,
    pub in_pad: Rect,
    pub out_pad: Rect,
    /// The insert column, its positions that fit, and the devices' mini graphs under them.
    pub insert_bounds: Rect,
    pub inserts: Vec<Rect>,
    pub previews: Vec<Preview>,
    /// The send positions that fit.
    pub sends: Vec<Rect>,
    /// The VCA group slot; empty while the project has no VCA.
    pub vca_slot: Rect,
    /// The master's monitor controls -- MONO, DIM, the correlation meter under them -- and its
    /// loudness (empty when the bands above are too short for it); empty on a strip.
    pub mono: Rect,
    pub dim: Rect,
    pub correlation: Rect,
    pub loudness: Rect,
    pub fader: Rect,
    /// Empty on a VCA: nothing passes through one.
    pub meter: Rect,
    pub readouts: Rect,
}

/// One device's mini graph under its position: where the picture goes and where its bottom edge,
/// the one a drag resizes, is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Preview {
    /// The position it belongs to.
    pub index: usize,
    pub mini: Rect,
    pub edge_y: i32,
}

/// How close to a preview's bottom edge counts as grabbing it (`kInsertGrip`).
pub const PREVIEW_GRIP: i32 = 3;

/// The insert positions in `area` and the previews under them (`layoutInsertColumn`): only what
/// fits. `previews` has the preview height of each position whose device shows a mini graph, None
/// for the rest (and for the empty positions).
fn insert_slots(area: Rect, slots: i32, previews: &[Option<i32>]) -> (Vec<Rect>, Vec<Preview>) {
    let mut column = area;
    let (mut out, mut graphs) = (Vec::new(), Vec::new());
    for i in 0..slots.max(0) as usize {
        if column.h < ins::HEADER_HEIGHT {
            break;
        }
        out.push(column.cut_top(ins::HEADER_HEIGHT).reduced(1, 1));
        if let Some(Some(h)) = previews.get(i) {
            let preview = column.cut_top((*h).min(column.h).max(0));
            graphs.push(Preview {
                index: i,
                mini: preview.reduced(2, 1),
                edge_y: preview.bottom(),
            });
        }
    }
    (out, graphs)
}

/// A strip of `kind` in `strip`, its meter sized for `channels`.
pub fn strip_rects(
    strip: Rect,
    b: &Bands,
    kind: StripKind,
    channels: usize,
    previews: &[Option<i32>],
) -> StripRects {
    let (m, o) = (b.metrics, b.options);
    let vca = kind == StripKind::Vca;
    let mut out = StripRects {
        strip,
        ..StripRects::default()
    };
    let mut r = strip.reduced(4, 4);
    out.band = r.cut_top(BAND_H);
    out.name = r.cut_top(m.name_h);

    if o.show_pan {
        let row = r.cut_top(m.pan_h);
        if !vca {
            let knob = row.w.min(row.h);
            let (cx, cy) = (row.x + row.w / 2, row.y + row.h / 2);
            out.pan = centred(knob, knob, cx, cy);
            let half = knob / 2;
            // Ø in the gap right of the knob, FX in the one left of it: a button in a gap costs
            // the strip no height.
            let sq = 18.min(row.h);
            out.phase = centred(sq, sq, (cx + half + row.right()) / 2, cy);
            let fx_w = 24.min(16.max(cx - half - row.x - 2));
            let fx_h = 30.min(row.h);
            out.fx = centred(fx_w, fx_h, (row.x + (cx - half)) / 2, cy);
        }
    }
    if o.show_width {
        let row = r.cut_top(m.pan_h);
        if !vca {
            out.width = row;
        }
    }
    if o.show_buttons {
        let mut row = r.cut_top(m.btn_h);
        let bw = row.w / if vca { 2 } else { 4 };
        if !vca {
            // I before R: monitoring is what a hand reaches for while setting a level.
            out.buttons[0] = row.cut_left(bw).reduced(1, 0);
            out.buttons[1] = row.cut_left(bw).reduced(1, 0);
        }
        out.buttons[2] = row.cut_left(bw).reduced(1, 0);
        out.buttons[3] = row.reduced(1, 0);
    }
    // The routing row, reserved even where it is not drawn, so every fader keeps its line.
    r.cut_top(ROUTING_GAP);
    let mut row = r.cut_top(ROUTING_H);
    if !vca && o.show_routing {
        let bw = row.w / 3;
        let mut sr = row.cut_left(bw).reduced(1, 0);
        out.sends_pad = sr.cut_left(sr.w / 2);
        out.receives_pad = sr;
        out.in_pad = row.cut_left(bw).reduced(1, 0);
        out.out_pad = row.reduced(1, 0);
    }
    out.insert_bounds = r.cut_top(b.inserts);
    if !vca && o.show_inserts {
        (out.inserts, out.previews) = insert_slots(out.insert_bounds, o.insert_slots, previews);
    }
    let sends = r.cut_top(b.sends);
    if !vca && o.show_sends {
        out.sends = snd::layout_slots(sends, o.send_slots);
    }
    r.cut_top(m.gap);
    if o.show_readouts {
        out.readouts = r.cut_bottom(m.readout_h).without_bottom(2);
    }
    if b.has_vca {
        out.vca_slot = r.cut_bottom(VCA_SLOT_H).reduced(1, 1);
    }
    if vca {
        out.fader = r;
    } else {
        let meter_w = ms::mixer_meter_width(m.meter_w, channels);
        out.fader = r.cut_left(r.w - meter_w - 2);
        out.meter = r.cut_right(meter_w);
    }
    out
}

/// A `w` x `h` rectangle centred on (cx, cy).
fn centred(w: i32, h: i32, cx: i32, cy: i32) -> Rect {
    Rect::new(cx - w / 2, cy - h / 2, w, h)
}

/// The master in `column`, its meter sized for `channels`.
pub fn master_rects(
    column: Rect,
    b: &Bands,
    channels: usize,
    previews: &[Option<i32>],
) -> StripRects {
    let (m, o) = (b.metrics, b.options);
    let mut out = StripRects {
        strip: column,
        ..StripRects::default()
    };
    let mut r = column.reduced(4, 4);
    out.band = r.cut_top(BAND_H);
    out.name = r.cut_top(m.name_h);
    let above_routing = if o.show_pan { m.pan_h } else { 0 }
        + if o.show_width { m.pan_h } else { 0 }
        + if o.show_buttons { m.btn_h } else { 0 };
    // The master has no sends: their band goes to its insert column, the same height either way.
    let reserve = ins::master_reserve(
        above_routing,
        ROUTING_GAP + ROUTING_H,
        b.inserts + b.sends,
        m.gap,
        MASTER_CONTROLS_H,
        4 + MASTER_LOUDNESS_H,
    );
    let mut top = r.cut_top(reserve.controls);
    let mut controls = top.cut_top(MASTER_CONTROLS_H);
    let mut buttons = controls.cut_top(16);
    out.mono = buttons.cut_left(buttons.w / 2).reduced(1, 0);
    out.dim = buttons.reduced(1, 0);
    controls.cut_top(2);
    out.correlation = controls;
    top.cut_top(4);
    if reserve.loudness {
        out.loudness = top.cut_top(MASTER_LOUDNESS_H);
    }
    r.cut_top(ROUTING_GAP);
    let mut row = r.cut_top(ROUTING_H);
    out.fx = row.cut_left(MASTER_FX_W.min(row.w / 2)).reduced(1, 0);
    out.out_pad = row.reduced(1, 0);
    out.insert_bounds = r.cut_top(reserve.column);
    if o.show_inserts {
        (out.inserts, out.previews) = insert_slots(out.insert_bounds, o.insert_slots, previews);
    }
    r.cut_top(m.gap);
    if o.show_readouts {
        // Untrimmed, unlike a strip's: C++ trims the master's when it paints it.
        out.readouts = r.cut_bottom(m.readout_h);
    }
    let meter_w = ms::mixer_meter_width(m.meter_w, channels);
    out.fader = r.cut_left(r.w - meter_w - 2);
    out.meter = r.cut_right(meter_w);
    out
}
