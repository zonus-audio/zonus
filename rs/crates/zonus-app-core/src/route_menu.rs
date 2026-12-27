//! A route's channels as a menu (the C++ `app/ChannelRouteMenu`): which channels leave the source
//! and where they land, each with its answer ticked. A send, a hardware send and a parent feed ask
//! it alike; the caller applies the choice.

use crate::channel_picks::{
    SourcePick, destination_starts, send_reach, source_choices, source_pick_label,
};
use crate::menu_rows::{MenuRow, ticked};
use zonus_model::channel_choices::channel_range_label;

/// The ids an item takes from `base`: a block this wide, so a caller puts it clear of its own.
pub const ID_BLOCK: u32 = 300;
const RANGE_OFFSET: u32 = 150;
const START_OFFSET: u32 = 200;

/// One route's channels as the menu asks about them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pub from_name: String,
    pub into_name: String,
    pub src_width: i32,
    pub dst_width: i32,
    /// What it takes now, and where it lands now.
    pub pick: SourcePick,
    pub dst_first: i32,
}

impl Route {
    fn reach_of(&self, pick: SourcePick) -> i32 {
        send_reach(pick.first, pick.count, self.src_width).min(self.dst_width)
    }

    /// The start a new pick lands from: where it lands now when it still fits, else the last
    /// start that fits.
    fn landing(&self, pick: SourcePick) -> i32 {
        self.dst_first
            .min((self.dst_width - self.reach_of(pick)).max(0))
    }
}

/// What a choice from the menu asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteChoice {
    /// These channels, landing from this start.
    Apply(SourcePick, i32),
    /// "Range…": a range is typed first (`typed` gives its landing).
    TypeRange,
}

/// The two questions, each answer ticked: which channels leave (all, each pair, each channel
/// mono, a typed range), and where they land.
pub fn rows(r: &Route, base: u32) -> Vec<MenuRow> {
    rows_typed(r, base, true)
}

/// As `rows`, with "Range…" greyed where nothing can ask for a typed range yet (it still shows,
/// ticked, a range typed elsewhere).
pub fn rows_typed(r: &Route, base: u32, typeable: bool) -> Vec<MenuRow> {
    let picks = source_choices(r.src_width);
    let mut out = vec![MenuRow::Header(format!("From {}", r.from_name))];
    for (i, p) in picks.iter().enumerate() {
        if p.count == 1 && (i == 0 || picks[i - 1].count != 1) {
            out.push(MenuRow::Separator); // the pairs above, each channel alone below
        }
        out.push(ticked(
            base + i as u32,
            &source_pick_label(*p, r.src_width),
            *p == r.pick,
        ));
    }
    // Anything the list does not hold -- 3-6, say -- ticked when that is what the route takes.
    let listed = picks.contains(&r.pick);
    let range = if listed {
        "Range\u{2026}".to_string()
    } else {
        format!("Range\u{2026}  {}", source_pick_label(r.pick, r.src_width))
    };
    out.push(MenuRow::Item {
        id: base + RANGE_OFFSET,
        label: range,
        enabled: typeable,
        checked: Some(!listed),
        decor: None,
    });
    let reach = r.reach_of(r.pick);
    out.push(MenuRow::Header(format!("Into {}", r.into_name)));
    for first in destination_starts(reach, r.dst_width) {
        let label = channel_range_label(first, reach.min(r.dst_width - first));
        out.push(ticked(
            base + START_OFFSET + first as u32,
            &label,
            first == r.dst_first,
        ));
    }
    out
}

/// The choice `id` from `rows(r, base)`; `None` when it is not one of its items.
pub fn choice(id: u32, r: &Route, base: u32) -> Option<RouteChoice> {
    let i = id.checked_sub(base).filter(|i| *i < ID_BLOCK)?;
    if i == RANGE_OFFSET {
        return Some(RouteChoice::TypeRange);
    }
    if i >= START_OFFSET {
        return Some(RouteChoice::Apply(r.pick, (i - START_OFFSET) as i32));
    }
    let pick = *source_choices(r.src_width).get(i as usize)?;
    Some(RouteChoice::Apply(pick, r.landing(pick)))
}

/// A range typed for `r`: the pick and where it lands.
pub fn typed(pick: SourcePick, r: &Route) -> (SourcePick, i32) {
    (pick, r.landing(pick))
}
