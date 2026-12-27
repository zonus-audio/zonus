//! Where a track's channels go, asked the way the views need it (the C++ `model/ChannelRoutes`;
//! multichannel-design §4.2, §4.5): how wide its parent is, what its parent feed carries and where
//! it lands. Every answer is the render's own rule (`zonus_engine::channel_span`), so a menu cannot
//! describe a route the engine is not taking.

use zonus_box::Uuid;
use zonus_engine::channel_span::{ChannelSpan, hw_send_span, parent_span, send_span};
use zonus_model::project::{Project, SendChannels};

use crate::channel_picks::{SourcePick, channel_range_from_text, span_label};
use crate::route_menu::{self as rmenu, Route};

/// One send of a track, to a track or to a hardware bus, by its index in that list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SendRef {
    pub hw: bool,
    pub track: Uuid,
    pub index: usize,
}

/// Send `r` as the route menu asks about it (C++ `SendListView::routeOf`, the matrix's
/// `routeOf`): from its track, into its destination -- "(missing)", two wide, for a track gone --
/// or its hardware bus, `bus_width` wide.
pub fn send_route(p: &Project, r: SendRef, bus_width: &dyn Fn(&str) -> i32) -> Route {
    let mut route = Route {
        from_name: p.track_name(r.track),
        into_name: String::new(),
        src_width: p.track_channels(r.track),
        dst_width: 2,
        pick: SourcePick::default(),
        dst_first: 0,
    };
    let (pick, dst_first) = if r.hw {
        let Some(h) = p.hw_sends(r.track).get(r.index).cloned() else {
            return route;
        };
        route.dst_width = bus_width(&h.bus);
        route.into_name = h.bus;
        ((h.src_first, h.src_count), h.dst_first)
    } else {
        let Some(s) = p.sends(r.track).get(r.index).cloned() else {
            return route;
        };
        let known = p.track_box(s.target).is_some();
        route.into_name = if known {
            p.track_name(s.target)
        } else {
            "(missing)".into()
        };
        route.dst_width = if known { p.track_channels(s.target) } else { 2 };
        ((s.src_first, s.src_count), s.dst_first)
    };
    route.pick = SourcePick {
        first: pick.0,
        count: pick.1,
    };
    route.dst_first = dst_first;
    route
}

/// What send `r` on `route` carries now and where it lands, by the render's rule: a hardware
/// send onto a mono bus folds its pair (C++ `routes::sendSpanOf`, `hwSendSpanOf`).
pub fn send_span_of(r: SendRef, route: &Route) -> ChannelSpan {
    let span = if r.hw { hw_send_span } else { send_span };
    span(
        route.pick.first,
        route.pick.count,
        route.dst_first,
        route.src_width,
        route.dst_width,
    )
}

/// Whether a route was mapped away from all channels landing from 1.
pub fn is_mapped(route: &Route) -> bool {
    route.pick != SourcePick::default() || route.dst_first != 0
}

/// Send `r` takes `pick`, landing from `dst`: one undo step.
pub fn set_send_channels(p: &mut Project, r: SendRef, pick: SourcePick, dst: i32) {
    let ch = SendChannels {
        src_first: pick.first,
        src_count: pick.count,
        dst_first: dst,
    };
    if r.hw {
        p.set_hw_send_channels(r.track, r.index as i32, ch);
    } else {
        p.set_send_channels(r.track, r.index as i32, ch);
    }
}

/// A range typed after "Range…" for send `r` on `route`; false, changing nothing, when the source
/// cannot give it.
pub fn typed_send_range(p: &mut Project, r: SendRef, route: &Route, text: &str) -> bool {
    let Some(pick) = channel_range_from_text(text, route.src_width) else {
        return false;
    };
    let (pick, dst) = rmenu::typed(pick, route);
    set_send_channels(p, r, pick, dst);
    true
}

/// How wide what a track's output feeds is: its parent folder, else the master's mix -- two
/// before a master exists. The render decides the parent the same way.
pub fn parent_width_of(p: &Project, track: Uuid) -> i32 {
    let parent = p.parent_of(track);
    if !parent.is_nil() && p.track_box(parent).is_some() {
        return p.track_channels(parent);
    }
    p.master_track().map_or(2, |m| p.track_channels(m))
}

/// What the track's parent feed carries, and where it lands.
pub fn parent_span_of(p: &Project, track: Uuid) -> ChannelSpan {
    let m = p.track_parent_mapping(track);
    parent_span(
        m.src_first,
        m.dst_first,
        m.count,
        p.track_channels(track),
        parent_width_of(p, track),
    )
}

/// "3/4→1/2": what the parent feed carries, as the render reads it.
pub fn parent_route_label(p: &Project, track: Uuid) -> String {
    span_label(parent_span_of(p, track), parent_width_of(p, track))
}

/// The parent feed's channels as the route menu asks about them, from `from_name` ("this track"
/// on the OUT pad, the track's name in the matrix).
pub fn parent_route(p: &Project, track: Uuid, from_name: &str) -> Route {
    let in_folder = !p.parent_of(track).is_nil();
    let m = p.track_parent_mapping(track);
    Route {
        from_name: from_name.to_string(),
        into_name: if in_folder {
            "the folder"
        } else {
            "the master"
        }
        .into(),
        src_width: p.track_channels(track),
        dst_width: parent_width_of(p, track),
        pick: SourcePick {
            first: m.src_first,
            count: m.count,
        },
        dst_first: m.dst_first,
    }
}

/// Whether the OUT pad offers the parent feed's channels: when the feed is on and either side is
/// wider than two, or a mapping was set and has to be reachable to be undone (C++
/// `showOutputMenu`). A stereo track into a stereo parent has one answer and no question.
pub fn offers_parent_channels(p: &Project, track: Uuid) -> bool {
    let r = parent_route(p, track, "");
    p.master_send(track)
        && (r.src_width > 2
            || r.dst_width > 2
            || r.dst_first != 0
            || r.pick != SourcePick::default())
}

/// What only the running tracks know, for `lost_channels`: each playing audio clip's name and
/// output width, the input's width (`TrackParams::input_count`: `NO_INPUT`, 0 for the default, or
/// the bus's), each hardware send's resolved outputs (0 unbound), and for the master the width of
/// the bus it leaves on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RouteFacts {
    pub clip_outputs: Vec<(String, i32)>,
    pub input_count: i32,
    pub hw_send_outputs: Vec<i32>,
    pub master_bus_width: i32,
}

/// Channels that do not arrive (§4.5), for the marker on a track: the most one clip loses for being
/// wider than the track, the input's channels it has no room for (recorded, not heard), and the
/// track's own channels no route takes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LostChannels {
    pub in_clips: i32,
    pub in_input: i32,
    pub unrouted: i32,
    /// All of it in words, for the marker's tooltip.
    pub why: String,
}

impl LostChannels {
    /// A source wider than the track -- a clip or the input -- loses its channels at the same
    /// place, so the wider of the two counts, not both; the unrouted ones are further on.
    pub fn total(&self) -> i32 {
        self.in_clips.max(self.in_input) + self.unrouted
    }
}

/// "3-8", "3, 5/6": the channels not carried, as a person numbers them.
fn ranges_of(carried: &[bool]) -> String {
    let mut parts = Vec::new();
    let mut c = 0;
    while c < carried.len() {
        if carried[c] {
            c += 1;
            continue;
        }
        let mut end = c;
        while end < carried.len() && !carried[end] {
            end += 1;
        }
        parts.push(zonus_model::channel_choices::channel_range_label(
            c as i32,
            (end - c) as i32,
        ));
        c = end;
    }
    parts.join(", ")
}

/// The C++ `model::routes::lostChannels`: nothing for a VCA, nothing unrouted for a track with no
/// route at all (its OUT pad already says so), and every count by the render's own rules.
pub fn lost_channels(p: &Project, track: Uuid, facts: &RouteFacts) -> LostChannels {
    use zonus_engine::audio_clip::AudioClip;
    use zonus_engine::channel_span::{hw_send_span, send_span};
    let mut lost = LostChannels::default();
    let caps = p.caps(track);
    if caps.is_some_and(|c| c.is_vca()) {
        return lost;
    }
    let master = caps.is_some_and(|c| c.is_master());
    let width = p.track_channels(track);
    let mut why = Vec::new();

    // --- clips wider than the track ------------------------------------------------------------
    let mut wider = 0;
    let mut widest: Option<&(String, i32)> = None;
    for c in &facts.clip_outputs {
        let n = AudioClip::outputs_not_reached(c.1, width);
        if n > 0 {
            wider += 1;
            if n > lost.in_clips {
                lost.in_clips = n;
                widest = Some(c);
            }
        }
    }
    if let Some((name, out)) = widest {
        why.push(if wider == 1 {
            format!(
                "\"{name}\" plays {out} channels and this track carries {width}: {} are not heard. \
                 Widen the track, or pick the clip's channels in the Inspector.",
                lost.in_clips
            )
        } else {
            format!(
                "{wider} clips play more channels than this track's {width} (up to {} more). \
                 Widen the track, or pick their channels in the Inspector.",
                lost.in_clips
            )
        });
    }

    // --- an input wider than the track: recorded, not heard ------------------------------------
    if facts.input_count > width {
        lost.in_input = facts.input_count - width;
        why.push(format!(
            "Its input \"{}\" has {} channels and this track carries {width}: {} are recorded but \
             not heard. Widen the track to hear them.",
            p.track_input_bus(track),
            facts.input_count,
            lost.in_input
        ));
    }

    // --- the track's channels that no route takes ---------------------------------------------
    let mut carried = vec![false; width.max(0) as usize];
    let mut any_route = false;
    let mut take = |first: i32, count: i32| {
        any_route = true;
        for c in first.max(0)..(first + count).min(width) {
            carried[c as usize] = true;
        }
    };
    let into = if master {
        // Channel k onto the bus's k, a mono bus taking the first pair summed.
        let bus = facts.master_bus_width;
        take(0, if bus == 1 { 2 } else { bus });
        format!("the output bus is {bus} wide")
    } else {
        let mut into = String::new();
        if p.master_send(track) {
            let span = parent_span_of(p, track);
            let folder = !p.parent_of(track).is_nil() && p.track_box(p.parent_of(track)).is_some();
            take(span.src_first, span.count);
            into = format!(
                "{} takes {}",
                if folder { "the folder" } else { "the master" },
                if span.count > 0 {
                    zonus_model::channel_choices::channel_range_label(span.src_first, span.count)
                } else {
                    "none of them".into()
                }
            );
        }
        for s in p.sends(track) {
            if p.track_box(s.target).is_some() {
                let span = send_span(
                    s.src_first,
                    s.src_count,
                    s.dst_first,
                    width,
                    p.track_channels(s.target),
                );
                take(span.src_first, span.count);
            }
        }
        // A hardware send carries what its mapping picks; an unresolved one carries nothing.
        for (h, outs) in p.hw_sends(track).iter().zip(&facts.hw_send_outputs) {
            if *outs > 0 {
                let span = hw_send_span(h.src_first, h.src_count, h.dst_first, width, *outs);
                take(span.src_first, span.count);
            }
        }
        into
    };
    if any_route {
        lost.unrouted = carried.iter().filter(|c| !**c).count() as i32;
    }
    if lost.unrouted > 0 {
        let one = lost.unrouted == 1;
        let tail = if into.is_empty() {
            String::new()
        } else if master {
            format!(": {into}")
        } else {
            format!(": {into}, and no send takes the rest")
        };
        why.push(format!(
            "Channel{} {} {} nothing{tail}.",
            if one { "" } else { "s" },
            ranges_of(&carried),
            if one { "reaches" } else { "reach" }
        ));
    }
    lost.why = why.join("\n");
    lost
}
