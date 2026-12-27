//! The mixer's tooltips (C++ `MixerView::stripsTooltipAt` and the strips' sliders' own): S/R's
//! halves, a send position -- empty, "+N more", or the send with how to edit it --, Ø, the width
//! knob, the cue bus's pan. The view shows the one under the pointer.
//!
//! The FX pad names the devices this machine could not make (C++ `missingmark::padTooltip`).

use zonus_model::project::Project;

use crate::geometry::Rect;
use crate::mixer::Mixer;
use crate::mixer_send_layout::{Content, content_at};
use crate::send_list::tap_label;

/// S/R's halves' tooltip, wherever the pad is drawn -- the mixer strip or the track header -- so
/// the two say the same thing about the same pad (C++ `sendcable::padTooltip`).
pub fn pad_tooltip(receive: bool) -> &'static str {
    if receive {
        "Receives - click: the list  -  drag onto a track: that track sends here"
    } else {
        "Sends - click: the list  -  drag onto a track: a new send from here (alt on release: pre-fader)"
    }
}

/// The FX pad's tooltip when some of its `inserts` are `missing` (C++ `missingmark::padTooltip`);
/// None when nothing is.
pub fn missing_tooltip(inserts: usize, missing: &[&str]) -> Option<String> {
    if missing.is_empty() {
        return None;
    }
    let n = missing.len();
    Some(format!(
        "{inserts} insert{}  -  {n} {} not installed: {}",
        if inserts == 1 { "" } else { "s" },
        if n == 1 { "device is" } else { "devices are" },
        missing.join(", ")
    ))
}

/// Every tooltip of the strips as placed now: where, and what it says.
pub fn tips(m: &Mixer, p: &Project) -> Vec<(Rect, String)> {
    let mut out = Vec::new();
    let mut add = |r: Rect, text: String| {
        if !r.is_empty() {
            out.push((r, text));
        }
    };
    for (s, r) in m.placed() {
        add(r.sends_pad, pad_tooltip(false).into());
        add(r.receives_pad, pad_tooltip(true).into());
        add(r.phase, "Phase invert (polarity)".into());
        let gone: Vec<&str> = m
            .missing
            .iter()
            .filter(|(t, _)| *t == s.id)
            .map(|(_, n)| n.as_str())
            .collect();
        if let Some(t) = missing_tooltip(s.chain.len(), &gone) {
            add(r.fx, t);
        }
        add(r.width, "Stereo width (M/S): mono ... 100% ... 200%".into());
        if s.master && m.cue_bus().is_some() {
            let r = crate::mixer_cue::cue_pan_rect(&r, m.skin.metrics.pan_h);
            add(r, "Pan of this cue mix".into());
        }
        let sends = p.sends(s.id);
        let positions = r.sends.len() as i32;
        for (i, rect) in r.sends.iter().enumerate() {
            let text = match content_at(i as i32, positions, sends.len() as i32) {
                Content::Empty => {
                    "Empty send slot - click: send to...  -  drag onto a track: a send there".into()
                }
                Content::More(n) => format!("{n} more sends - click for the list"),
                Content::Send(k) => {
                    let (Some(look), Some(snd)) = (s.sends.get(i), sends.get(k)) else {
                        continue;
                    };
                    format!(
                        "{}  {} dB, {}{}\nDrag up/down: level (shift: fine)  -  cmd-click: 0 dB  -  \
                         click: details  -  right-click: tap, mute, remove",
                        look.name,
                        look.db,
                        tap_label(snd.tap),
                        if snd.mute { ", muted" } else { "" }
                    )
                }
            };
            add(*rect, text);
        }
    }
    out
}
