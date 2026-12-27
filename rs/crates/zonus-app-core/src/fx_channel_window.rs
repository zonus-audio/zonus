//! Which of a wide track's channels a device works on (C++ `ChannelChoices`' `WindowChoice`,
//! `FxChainPanel::syncWindowBox` and the block's label in `FxChainPanelTreeBar`):
//! the picker's choices, what it shows -- the setting, and what
//! the engine runs when that differs -- and the label a block carries on a track wider than two.
//!
//! What a device RUNS on is the engine's (`FxGraph::device_width`); the binary hands it in as
//! `ran`, None when it does not know, and then the setting is taken as what runs.

use zonus_box::Uuid;
use zonus_model::channel_choices::{channel_pair_label, channel_range_label};
use zonus_model::project::{ALL_CHANNELS, Project};

/// One window a device can work on: a pair from `first`, or the whole track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowChoice {
    /// The window's first track channel, 0-based.
    pub first: i32,
    /// 2/3, 4/5 ...: straddles two of the track's pairs.
    pub between: bool,
    /// Every channel of the track.
    pub all: bool,
}

impl WindowChoice {
    /// The device's channel count for this choice: 0 for a pair, `ALL_CHANNELS` for the track.
    pub fn channel_count(&self) -> i32 {
        if self.all { ALL_CHANNELS } else { 0 }
    }
}

/// Every window on a track `track_width` wide: the whole track, its own pairs, then the windows
/// between them (which reach the last channel of an odd width). Empty on a track of two, whose one
/// window is the whole track.
pub fn device_window_choices(track_width: i32) -> Vec<WindowChoice> {
    if track_width <= 2 {
        return Vec::new();
    }
    let all = WindowChoice {
        first: 0,
        between: false,
        all: true,
    };
    let pair = |first, between| WindowChoice {
        first,
        between,
        all: false,
    };
    let own = (0..track_width - 1).step_by(2).map(|f| pair(f, false));
    let between = (1..track_width - 1).step_by(2).map(|f| pair(f, true));
    std::iter::once(all).chain(own).chain(between).collect()
}

/// What the picker calls a window: "All (1-6)", or the pair.
pub fn window_choice_label(c: &WindowChoice, track_width: i32) -> String {
    if c.all {
        format!("All ({})", channel_range_label(0, track_width))
    } else {
        channel_pair_label(c.first)
    }
}

/// Where a device's `window` channels start on a track `track_width` wide when set to start at
/// `first` (the engine's `channel_window_start`): there, or on the last `window` channels.
fn window_start(first: i32, track_width: i32, window: i32) -> i32 {
    first.clamp(0, (track_width - window).max(0))
}

/// The picker as shown: its labels, the one chosen, else the text it shows instead (a setting the
/// engine does not run as set, said rather than quietly showing the fallback).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowPicker {
    pub labels: Vec<String>,
    pub chosen: Option<usize>,
    pub text: String,
}

/// The picker for `device` on a track `track_width` wide; None on a track of two, and for a device
/// writing all its outputs (its block says which channels it covers instead).
pub fn picker(
    project: &Project,
    device: Uuid,
    track_width: i32,
    ran: Option<i32>,
) -> Option<WindowPicker> {
    let choices = device_window_choices(track_width);
    if choices.is_empty() || project.effect_all_outputs(device) {
        return None;
    }
    let labels: Vec<String> = choices
        .iter()
        .map(|c| window_choice_label(c, track_width))
        .collect();
    let at = |all: bool, first: i32| {
        choices
            .iter()
            .position(|c| c.all == all && (all || c.first == first))
    };
    let shown = |chosen: Option<usize>, text: String| WindowPicker {
        labels: labels.clone(),
        chosen,
        text,
    };
    if project.effect_channel_count(device) == ALL_CHANNELS {
        let ran = ran.unwrap_or(track_width);
        return Some(if ran >= track_width {
            let i = at(true, 0);
            shown(i, labels[i.unwrap_or(0)].clone())
        } else {
            shown(None, format!("All (on {})", channel_range_label(0, ran)))
        });
    }
    let set = project.effect_channel_offset(device);
    let start = window_start(set, track_width, 2);
    Some(if set == start {
        let i = at(false, set);
        shown(i, i.map(|i| labels[i].clone()).unwrap_or_default())
    } else {
        let (s, on) = (channel_pair_label(set), channel_pair_label(start));
        shown(None, format!("{s} (on {on})"))
    })
}

/// The channels a block works on, on a track wider than two ("3/4", "1-16"); None on two.
pub fn block_channels(
    project: &Project,
    device: Uuid,
    track_width: i32,
    ran: Option<i32>,
) -> Option<String> {
    if track_width <= 2 {
        return None;
    }
    let count = project.effect_channel_count(device);
    let width = ran.unwrap_or(if count == ALL_CHANNELS {
        track_width
    } else {
        2
    });
    let first = window_start(project.effect_channel_offset(device), track_width, width);
    Some(channel_range_label(first, width))
}

/// Choice `index` of the picker set on `device`, one undo step; false when there is no such
/// choice.
pub fn choose(project: &mut Project, device: Uuid, track_width: i32, index: usize) -> bool {
    let Some(c) = device_window_choices(track_width).get(index).copied() else {
        return false;
    };
    project.set_effect_window(device, if c.all { 0 } else { c.first }, c.channel_count());
    true
}
