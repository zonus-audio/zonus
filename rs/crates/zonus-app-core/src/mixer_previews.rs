//! The insert column's mini graphs in the mixer (the preview half of C++ `MixerViewInserts.cpp`:
//! `insertGraphVisible`, `sharedInsertColumnHeight`, `insertPreviewEdgeAt`): which positions show
//! their device's picture and how tall, the column every strip is given -- the tallest strip's --,
//! and an edge grabbed to resize one. Whether a device draws a picture at all is the engine's to
//! say (`RunningDevices::has_mini_view`); the app hands that list in.

use zonus_box::Uuid;
use zonus_model::project::Project;

use crate::mixer::{Mixer, MixerStrip};
use crate::mixer_insert_layout as ins;

impl Mixer {
    /// Each strip's previews again: a position shows its device's mini graph when the section is
    /// on, the graph was asked for on that device, and the device draws one (C++
    /// `insertGraphVisible`, ONE answer for the layout and the column's height).
    pub(crate) fn refresh_previews(&mut self, p: &Project) {
        let show = self.options.show_inserts && self.options.show_insert_previews;
        let draws = self.mini_views.clone();
        let of = |s: &MixerStrip| -> Vec<Option<i32>> {
            s.chain
                .iter()
                .map(|c| {
                    let (stored, height, graph_on) = p.effect_mixer_preview(c.device);
                    (show && graph_on && draws.contains(&c.device))
                        .then(|| ins::preview_height_or(stored.then_some(height)))
                })
                .collect()
        };
        for s in self.strips.iter_mut() {
            s.previews = if s.vca { Vec::new() } else { of(s) };
        }
        if let Some(m) = self.master.as_mut() {
            m.previews = of(m);
        }
    }

    /// The insert column's height before the room caps it: the tallest strip's natural one, given
    /// to every strip so the faders line up (C++ `sharedInsertColumnHeight`).
    pub(crate) fn natural_insert_column(&self) -> i32 {
        let slots = self.options.insert_slots;
        self.strips
            .iter()
            .chain(self.master.iter())
            .filter(|s| !s.vca)
            .map(|s| {
                let heights: Vec<i32> = s.previews.iter().map(|h| h.unwrap_or(0)).collect();
                ins::natural_column_height(slots, true, &heights)
            })
            .max()
            .unwrap_or(0)
    }

    /// The preview whose bottom edge is under (x, y): its strip's track, its position, and its
    /// device (C++ `insertPreviewEdgeAt`).
    pub fn preview_edge_at(&self, x: i32, y: i32) -> Option<(Uuid, usize, Uuid)> {
        if !self.options.show_inserts || !self.options.show_insert_previews {
            return None;
        }
        self.placed().into_iter().find_map(|(s, r)| {
            let inside =
                x >= r.insert_bounds.x && x < r.insert_bounds.right() - crate::mixer::WIDTH_GRIP;
            if !inside {
                return None;
            }
            r.previews
                .iter()
                .find(|p| (y - p.edge_y).abs() <= crate::mixer_strip_layout::PREVIEW_GRIP)
                .and_then(|p| s.chain.get(p.index).map(|c| (s.id, p.index, c.device)))
        })
    }
}

impl Mixer {
    /// The mini graph under (x, y): its device and the picture's rect (C++ `insertGraphHandleAt`
    /// asks the device which handle is there; that is the app's, with the engine at hand).
    pub fn mini_at(&self, x: i32, y: i32) -> Option<(Uuid, crate::geometry::Rect)> {
        self.placed().into_iter().find_map(|(s, r)| {
            r.previews
                .iter()
                .find(|p| p.mini.contains(x, y))
                .and_then(|p| s.chain.get(p.index).map(|c| (c.device, p.mini)))
        })
    }
}

/// What a device's picture is drawn FROM, hashed: its parameters as its box holds them, and the
/// size. Not a change counter: every place that writes a parameter would have to bump one (C++
/// `insertMiniViewFor` hashed the processor's values, so an automation move redrew it; the box's
/// do not move with automation, so a device's picture follows automation only when it says it is
/// live).
pub fn mini_fingerprint(p: &Project, device: Uuid, w: i32, h: i32) -> u64 {
    let mut f: u64 = 0xcbf2_9ce4_8422_2325;
    let mut fold = |v: u64| f = (f ^ v).wrapping_mul(0x0100_0000_01b3);
    fold(w as u64);
    fold(h as u64);
    if let Some(b) = p.graph().get_box(device) {
        let mut params: Vec<(&str, f64)> = b
            .properties()
            .filter(|(k, _)| zonus_model::automation_target::is_device_param(k))
            .map(|(k, v)| (k, v.to_double()))
            .collect();
        params.sort_by(|a, b| a.0.cmp(b.0));
        for (k, v) in params {
            for byte in k.bytes() {
                fold(u64::from(byte));
            }
            fold(v.to_bits());
        }
    }
    f
}
