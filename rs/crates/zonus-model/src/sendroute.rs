//! "May this track send to that one?" (`model/SendRoute`), asked before a send exists by every
//! control that offers one: the model's own refusals with a reason, plus feedback, which the model
//! does not refuse.

use zonus_box::Uuid;

use crate::cue;
use crate::project::TrackCaps;
use crate::project::{Project, SendChannels};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Ok,
    /// One of the two tracks is not in the project.
    Missing,
    Itself,
    /// The master is the mix destination: it neither sends nor takes sends.
    Master,
    /// A VCA carries no audio.
    Vca,
    Duplicate,
    /// The target already reaches the source through sends.
    Feedback,
}

pub fn check(p: &Project, source: Uuid, target: Uuid) -> Verdict {
    let (Some(src), Some(dst)) = (
        p.track_box(source).map(TrackCaps::of),
        p.track_box(target).map(TrackCaps::of),
    ) else {
        return Verdict::Missing;
    };
    if source == target {
        return Verdict::Itself;
    }
    if src.is_master() || dst.is_master() {
        return Verdict::Master;
    }
    if src.is_vca() || dst.is_vca() {
        return Verdict::Vca;
    }
    // `add_send`'s duplicate rule for the default channels.
    if p.sends(source).iter().any(|s| {
        s.target == target
            && s.src_first.max(0) == 0
            && s.src_count.max(0) == 0
            && s.dst_first.max(0) == 0
    }) {
        return Verdict::Duplicate;
    }
    if cue::would_feed_back(p, source, target) {
        return Verdict::Feedback;
    }
    Verdict::Ok
}

/// Makes the default send (0 dB, channel for channel, post-fader unless asked) only when the verdict
/// is `Ok`; the new send's index, or -1.
pub fn add_if_allowed(p: &mut Project, source: Uuid, target: Uuid, pre_fader: bool) -> i32 {
    if check(p, source, target) != Verdict::Ok {
        return -1;
    }
    p.add_send(source, target, 1.0, pre_fader, 0.0, SendChannels::default())
}

/// `add_if_allowed` for each pair, as ONE undo step; returns how many were made. Every pair is
/// judged against the project as it was before (the send lists are the committed ones).
pub fn add_all_if_allowed(p: &mut Project, routes: &[(Uuid, Uuid)], pre_fader: bool) -> i32 {
    p.graph_mut().begin_transaction();
    let made = routes
        .iter()
        .filter(|&&(from, to)| add_if_allowed(p, from, to, pre_fader) >= 0)
        .count();
    p.graph_mut().commit_transaction();
    made as i32
}

/// A few words for a menu item or a drag label, empty for `Ok`.
pub fn reason(v: Verdict) -> &'static str {
    match v {
        Verdict::Ok => "",
        Verdict::Missing => "no such track",
        Verdict::Itself => "itself",
        Verdict::Master => "the master takes no sends",
        Verdict::Vca => "a VCA carries no audio",
        Verdict::Duplicate => "already sends there",
        Verdict::Feedback => "would feed back",
    }
}

/// Whether a menu lists the pair at all: never-targets are left out, right-now refusals are listed
/// disabled with their reason.
pub fn worth_listing(v: Verdict) -> bool {
    matches!(v, Verdict::Ok | Verdict::Duplicate | Verdict::Feedback)
}
