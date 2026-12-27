//! The routing matrix's rows and what each cell holds (the C++ `model/RoutingMatrix`;
//! multichannel-design §4.11): a row per track but the master, and under a wide track that is
//! unfolded a row per channel group; a cell holds the sends from its row's channels to its column.
//! Kept apart from the view so which send appears where is tested; `send_matrix` lays it out.

use zonus_box::Uuid;
use zonus_model::channel_choices::{channel_pair_label, channel_range_label};
use zonus_model::project::Project;

use crate::channel_picks::SourcePick;

/// Channels of a track that get a row of their own: "3/4", "3/4 Snare", "5 mono".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub label: String,
    pub first: i32,
    /// 1: one channel, mono.
    pub count: i32,
}

impl Default for Group {
    fn default() -> Self {
        Self {
            label: String::new(),
            first: 0,
            count: 2,
        }
    }
}

/// A track's groups: an instrument's outputs by name when it uses them all (§4.6), otherwise its
/// pairs and an odd last channel alone. None for a track of two, whose one pair is the track.
pub fn channel_groups_of(p: &Project, track: Uuid) -> Vec<Group> {
    let mut groups = Vec::new();
    let width = p.track_channels(track);
    if width <= 2 || p.caps(track).is_none_or(|c| c.is_vca() || c.is_master()) {
        return groups;
    }
    // An instrument writing all its outputs names its own channels; past them, pairs.
    let mut covered = 0;
    let io = p.instrument_outputs_of(track);
    if io.in_use && io.buses.len() > 1 {
        for bus in io.buses.iter().filter(|b| b.first + b.count <= width) {
            groups.push(Group {
                label: format!("{} {}", channel_range_label(bus.first, bus.count), bus.name),
                first: bus.first,
                count: bus.count,
            });
            covered = bus.first + bus.count;
        }
    }
    for first in (covered..width).step_by(2) {
        groups.push(if first + 1 < width {
            Group {
                label: channel_pair_label(first),
                first,
                count: 2,
            }
        } else {
            Group {
                label: format!("{} mono", channel_range_label(first, 1)),
                first,
                count: 1,
            }
        });
    }
    groups
}

/// One row: a track's own, or one of its groups.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Row {
    pub track: Uuid,
    /// None: the track's own row; else an index into its groups.
    pub group: Option<usize>,
    /// The group a group row stands for.
    pub channels: Group,
    /// A track row with groups under it, and whether they are shown.
    pub expandable: bool,
    pub expanded: bool,
}

/// Every track but the master, each followed by its groups when it is in `expanded`.
pub fn rows_of(p: &Project, expanded: &[Uuid]) -> Vec<Row> {
    let mut rows = Vec::new();
    for t in p.tracks() {
        if p.caps(t).is_some_and(|c| c.is_master()) {
            continue;
        }
        let groups = channel_groups_of(p, t);
        let row = Row {
            track: t,
            expandable: !groups.is_empty(),
            expanded: !groups.is_empty() && expanded.contains(&t),
            ..Row::default()
        };
        let unfolded = row.expanded;
        rows.push(row);
        if unfolded {
            rows.extend(groups.into_iter().enumerate().map(|(g, channels)| Row {
                track: t,
                group: Some(g),
                channels,
                ..Row::default()
            }));
        }
    }
    rows
}

/// Whether a route taking `pick` from a track `src_width` wide belongs on `group`'s row: every
/// channel it takes lies in the group. One spanning groups, or the whole track, is the track's.
pub fn in_group(pick: SourcePick, src_width: i32, group: &Group) -> bool {
    let first = pick.first.max(0);
    let count = if pick.count > 0 {
        pick.count
    } else {
        src_width - first
    };
    count > 0 && first >= group.first && first + count <= group.first + group.count
}

/// Whether a route taking `pick` shows in `row`'s cell: on a folded track row, all; on an unfolded
/// one, those no group row holds; on a group row, those in its group.
fn shows(pick: SourcePick, src_width: i32, row: &Row, groups: &[Group]) -> bool {
    if let Some(g) = row.group {
        return groups.get(g).is_some_and(|g| in_group(pick, src_width, g));
    }
    !row.expanded || !groups.iter().any(|g| in_group(pick, src_width, g))
}

/// Which of `track`'s sends to `target` (by index) `row`'s cell holds; `groups` are the track's.
pub fn sends_in_cell(
    p: &Project,
    track: Uuid,
    target: Uuid,
    row: &Row,
    groups: &[Group],
) -> Vec<usize> {
    let width = p.track_channels(track);
    p.sends(track)
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            s.target == target
                && shows(
                    SourcePick {
                        first: s.src_first,
                        count: s.src_count,
                    },
                    width,
                    row,
                    groups,
                )
        })
        .map(|(i, _)| i)
        .collect()
}

/// The same for `track`'s hardware sends to the bus called `bus`.
pub fn hw_sends_in_cell(
    p: &Project,
    track: Uuid,
    bus: &str,
    row: &Row,
    groups: &[Group],
) -> Vec<usize> {
    let width = p.track_channels(track);
    p.hw_sends(track)
        .iter()
        .enumerate()
        .filter(|(_, h)| {
            h.bus == bus
                && shows(
                    SourcePick {
                        first: h.src_first,
                        count: h.src_count,
                    },
                    width,
                    row,
                    groups,
                )
        })
        .map(|(i, _)| i)
        .collect()
}
