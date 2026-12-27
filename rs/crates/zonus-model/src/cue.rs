//! Who feeds a bus (`model/CueMix`). A send is stored on its SOURCE and names its destination, so
//! "what arrives here?" walks every other track; this is the one place that does. Like C++ it reads
//! the runtime send lists, which are the document as of the last commit (`Project::sends`).

use zonus_box::Uuid;

use crate::project::Project;

/// One send into a bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Feed {
    pub source: Uuid,
    pub send_index: i32,
}

/// Index of `source`'s first send into `bus`, or -1. A runtime index: sends without a target are
/// not in the list.
pub fn send_index_into(p: &Project, source: Uuid, bus: Uuid) -> i32 {
    if bus.is_nil() {
        return -1;
    }
    p.sends(source)
        .iter()
        .position(|s| s.target == bus)
        .map_or(-1, |i| i as i32)
}

/// Whether any track other than the bus sends into it.
pub fn has_receives(p: &Project, bus: Uuid) -> bool {
    p.track_box(bus).is_some()
        && p.tracks()
            .into_iter()
            .any(|t| t != bus && send_index_into(p, t, bus) >= 0)
}

/// Every send into the bus, in track order.
pub fn feeds_into(p: &Project, bus: Uuid) -> Vec<Feed> {
    if p.track_box(bus).is_none() {
        return Vec::new();
    }
    p.tracks()
        .into_iter()
        .filter(|&t| t != bus)
        .filter_map(|t| {
            let i = send_index_into(p, t, bus);
            (i >= 0).then_some(Feed {
                source: t,
                send_index: i,
            })
        })
        .collect()
}

/// Whether the bus already reaches `source` through sends, so source -> bus would close a loop.
/// Sends only; folder edges are not followed. Terminates on a document that already has a cycle.
pub fn would_feed_back(p: &Project, source: Uuid, bus: Uuid) -> bool {
    if source == bus {
        return true;
    }
    if p.track_box(bus).is_none() {
        return false;
    }
    let mut pending = vec![bus];
    let mut head = 0;
    while head < pending.len() {
        let t = pending[head];
        head += 1;
        for s in p.sends(t) {
            if p.track_box(s.target).is_none() {
                continue;
            }
            if s.target == source {
                return true;
            }
            if !pending.contains(&s.target) {
                pending.push(s.target);
            }
        }
    }
    false
}
