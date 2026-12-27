//! The routing one block does between tracks (the lambdas of the C++ `renderBlock`): a send through
//! its channel mapping and pan, a track into its parent or the master, a sidechain feed, and the
//! send list with this block's envelopes applied.

use crate::automation::AutomatedSend;
use crate::buffer::AudioBuffer;
use crate::channel_span::{hw_send_span, parent_span, send_span};
use crate::pan_law::{PanLaw, pan_gains};
use crate::track::{HwSend, Send, Track};

/// `v[i]` and `v[j]` at once (`i != j`).
pub(crate) fn pair_mut<T>(v: &mut [T], i: usize, j: usize) -> (&mut T, &mut T) {
    assert_ne!(i, j);
    if i < j {
        let (a, b) = v.split_at_mut(j);
        (&mut a[i], &mut b[0])
    } else {
        let (a, b) = v.split_at_mut(i);
        (&mut b[0], &mut a[j])
    }
}

/// Send `k` of a track as this block plays it: its level, pan and mute where an envelope drives
/// them.
pub(crate) fn effective_send(s: &Send, k: usize, automated: &[AutomatedSend]) -> Send {
    let mut out = s.clone();
    for a in automated.iter().filter(|a| a.index == Some(k)) {
        if let Some(g) = a.gain {
            out.gain = g;
        }
        if let Some(p) = a.pan {
            out.pan = p;
        }
        if let Some(m) = a.mute {
            out.mute = m;
        }
    }
    out
}

/// One send, `src` into `dest`: pan shapes the first two channels it carries, those above carry its
/// gain alone; a one-channel send fans out to the pair it lands on through the pan.
pub(crate) fn add_send(
    dest: &mut AudioBuffer,
    src: &AudioBuffer,
    snd: &Send,
    n: usize,
    law: PanLaw,
) {
    let g = if snd.phase { -1.0 } else { 1.0 } * snd.gain;
    let pg = pan_gains(snd.pan, law);
    let span = send_span(
        snd.src_first,
        snd.src_count,
        snd.dst_first,
        src.num_channels() as i32,
        dest.num_channels() as i32,
    );
    if span.count <= 0 {
        return;
    }
    let (sf, df) = (span.src_first as usize, span.dst_first as usize);
    if span.mono {
        dest.mix_in(df, 0, &src.channel(sf)[..n], g * pg.l);
        if df + 1 < dest.num_channels() {
            dest.mix_in(df + 1, 0, &src.channel(sf)[..n], g * pg.r);
        }
        return;
    }
    for c in 0..span.count as usize {
        let pan = match c {
            0 => pg.l,
            1 => pg.r,
            _ => 1.0,
        };
        dest.mix_in(df + c, 0, &src.channel(sf + c)[..n], g * pan);
    }
}

/// One hardware send, `src` into the combined outputs `out` (the device's channels, then the
/// satellites'), as C++ `addHwSend`: its gain (and polarity), the channels its mapping picks onto
/// the bus's resolved outputs; a mono bus takes the pair at half each, a pair or wider has the pan
/// on its first two. `gain` and `pan` are what plays (the box's, or a control dragging it). True
/// when anything was added.
pub(crate) fn add_hw_send(
    out: &mut AudioBuffer,
    src: &AudioBuffer,
    h: &HwSend,
    (gain, pan): (f32, f32),
    n: usize,
    law: PanLaw,
) -> bool {
    let span = hw_send_span(
        h.src_first,
        h.src_count,
        h.dst_first,
        src.num_channels() as i32,
        h.num_outputs,
    );
    if span.count <= 0 {
        return false;
    }
    let g = if h.phase { -1.0 } else { 1.0 } * gain;
    let mut any = false;
    let mut add = |out: &mut AudioBuffer, bus_ch: i32, src_ch: i32, gain: f32| {
        if bus_ch < 0 || bus_ch >= h.num_outputs {
            return;
        }
        let oc = h.outputs[bus_ch as usize];
        if oc >= 0 && (oc as usize) < out.num_channels() && (src_ch as usize) < src.num_channels() {
            out.mix_in(oc as usize, 0, &src.channel(src_ch as usize)[..n], gain);
            any = true;
        }
    };
    if span.fold {
        add(out, span.dst_first, span.src_first, g * 0.5);
        add(out, span.dst_first, span.src_first + 1, g * 0.5);
        return any;
    }
    if h.num_outputs == 1 {
        add(out, span.dst_first, span.src_first, g);
        return any;
    }
    let pg = pan_gains(pan, law);
    if span.mono {
        add(out, span.dst_first, span.src_first, g * pg.l);
        add(out, span.dst_first + 1, span.src_first, g * pg.r);
        return any;
    }
    for c in 0..span.count {
        let pan = match c {
            0 => pg.l,
            1 => pg.r,
            _ => 1.0,
        };
        add(out, span.dst_first + c, span.src_first + c, g * pan);
    }
    any
}

/// A track's output into its parent or the master, through its parent mapping; a channel with
/// nowhere to land is not heard there.
pub(crate) fn add_to_parent(dest: &mut AudioBuffer, src: &AudioBuffer, child: &Track, n: usize) {
    let p = child.params();
    let span = parent_span(
        p.parent_source_channel(),
        p.parent_first_channel(),
        p.parent_channel_count(),
        src.num_channels() as i32,
        dest.num_channels() as i32,
    );
    let (sf, df) = (span.src_first as usize, span.dst_first as usize);
    if span.mono {
        dest.mix_in(df, 0, &src.channel(sf)[..n], 1.0);
        if df + 1 < dest.num_channels() {
            dest.mix_in(df + 1, 0, &src.channel(sf)[..n], 1.0);
        }
        return;
    }
    for c in 0..span.count.max(0) as usize {
        dest.mix_in(df + c, 0, &src.channel(sf + c)[..n], 1.0);
    }
}

/// One tap of a source into a reader's sidechain feed slot (two channels a slot).
pub(crate) fn feed_sidechain(target: &mut Track, slot: usize, src: &AudioBuffer, n: usize) {
    let dst = target.sidechain_buffer_mut();
    let base = slot * 2;
    if dst.num_samples() < n {
        return;
    }
    for ch in 0..2 {
        if base + ch < dst.num_channels() && ch < src.num_channels() {
            dst.channel_mut(base + ch)[..n].copy_from_slice(&src.channel(ch)[..n]);
        }
    }
}
