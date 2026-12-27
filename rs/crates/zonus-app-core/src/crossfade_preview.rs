//! The automatic crossfades shown live while clips are moved or trimmed (C++ `ArrangementView`'s
//! "live crossfade preview per TARGET lane"): every clip and comp result where the drag would put
//! it, lane by lane, through the rule the release commits with (`timeline::auto_crossfades`), so
//! what is drawn under the mouse is what the release leaves. A crossfade an item no longer overlaps
//! is drawn cleared; a manual fade is left alone.

use std::collections::HashMap;

use zonus_box::Uuid;
use zonus_model::boxtime;
use zonus_model::project::Project;
use zonus_model::schema::key;

use crate::arrangement::{Arrangement, ClipKind};
use crate::clip_drag::Preview;
use crate::clip_hit::{ClipZone, gain_of};
use crate::view_state::ViewState;
use crate::waveform::Window;

impl Arrangement {
    /// The fades (in, out) each item would be drawn with, for those a held move or trim changes;
    /// empty for any other gesture.
    pub fn crossfade_preview(
        &self,
        project: &Project,
        view: &ViewState,
    ) -> HashMap<Uuid, (i64, i64)> {
        let mut out = HashMap::new();
        let Some(drag) = self.clip_drag.as_ref() else {
            return out;
        };
        // A copy leaves the clips where they are; its crossfades are the drop's to make.
        if drag.copying() {
            return out;
        }
        let reshapes = matches!(
            drag.hit.zone,
            ClipZone::Body | ClipZone::TrimLeft | ClipZone::TrimRight
        );
        if !drag.moved || !reshapes {
            return out;
        }
        let tc = project.time_conv();
        let g = project.graph();
        struct Item {
            id: Uuid,
            p: Preview,
            /// Its fades are automatic crossfades, cleared where no overlap asks for them.
            xfade: (bool, bool),
        }
        let mut items: Vec<Item> = Vec::new();
        for (src, row) in self.rows.tracks.iter().enumerate() {
            let at = |w: Window| Preview {
                start: w.start,
                length: w.length,
                offset: w.offset,
                fade_in: w.fade_in,
                fade_out: w.fade_out,
                gain: w.gain,
                track: src,
            };
            let clips = (project.clip_ids(row.id).into_iter()).map(|id| (id, ClipKind::Audio));
            let comps = (project.comp_group_ids(row.id).into_iter()).map(|id| (id, ClipKind::Comp));
            for (id, kind) in clips.chain(comps) {
                let Some(b) = g.get_box(id) else { continue };
                let w = if kind == ClipKind::Comp {
                    Window {
                        start: boxtime::start(b, &tc),
                        offset: 0,
                        length: boxtime::loop_length(b, &tc),
                        fade_in: boxtime::fade_in(b, &tc),
                        fade_out: boxtime::fade_out(b, &tc),
                        gain: gain_of(b),
                        loop_region: None,
                    }
                } else {
                    Window::of(b, &tc)
                };
                items.push(Item {
                    id,
                    p: drag.preview(project, view, id, kind, at(w)),
                    xfade: (
                        b.get(key::FADE_IN_XFADE).to_bool(),
                        b.get(key::FADE_OUT_XFADE).to_bool(),
                    ),
                });
            }
        }
        let lanes: std::collections::BTreeSet<usize> = items.iter().map(|i| i.p.track).collect();
        for lane in lanes {
            let mut on: Vec<&Item> = items.iter().filter(|i| i.p.track == lane).collect();
            on.sort_by_key(|i| i.p.start);
            let spans: Vec<(i64, i64)> = on.iter().map(|i| (i.p.start, i.p.length)).collect();
            let want = zonus_model::timeline::auto_crossfades(&spans);
            for (item, (want_in, want_out)) in on.into_iter().zip(want) {
                let pick = |want: i64, xfade: bool, now: i64| match (want >= 0, xfade) {
                    (true, _) => want,
                    (false, true) => 0,
                    (false, false) => now,
                };
                let fades = (
                    pick(want_in, item.xfade.0, item.p.fade_in),
                    pick(want_out, item.xfade.1, item.p.fade_out),
                );
                if fades != (item.p.fade_in, item.p.fade_out) {
                    out.insert(item.id, fades);
                }
            }
        }
        out
    }
}
