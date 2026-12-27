//! Which channels a route takes from its source and where they land, as a person picks them: the
//! menus' half of the C++ `model/ChannelChoices.h` (the labels and the typed count are the model's
//! `channel_choices`). A route is a send, a hardware send or a parent feed alike
//! (multichannel-design §4.2, §4.11).

use zonus_engine::channel_span::{ChannelSpan, send_span};
use zonus_model::channel_choices::channel_range_label;
use zonus_model::timeline::MAX_TRACK_CHANNELS;

/// What a route takes: `count` channels from `first`, 0 meaning all from there -- a send's
/// srcChannel / srcCount, a parent feed's parentSrcChannel / parentCount.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SourcePick {
    pub first: i32,
    pub count: i32,
}

/// How a pick reads in a menu: "All (1-6)", "3/4", "5 (mono)", "3-6".
pub fn source_pick_label(pick: SourcePick, src_width: i32) -> String {
    if pick.count == 0 && pick.first == 0 {
        return format!("All ({})", channel_range_label(0, src_width));
    }
    if pick.count == 0 {
        return channel_range_label(pick.first, src_width - pick.first);
    }
    let mono = if pick.count == 1 { " (mono)" } else { "" };
    format!("{}{mono}", channel_range_label(pick.first, pick.count))
}

/// "3/4→1/2": which channels a send takes and where they land, as the render reads the mapping (a
/// mono one landing on both sides of its pair: "5→1/2"); "none" when nothing arrives.
pub fn route_label(
    src_first: i32,
    src_count: i32,
    dst_first: i32,
    src_width: i32,
    dst_width: i32,
) -> String {
    span_label(
        send_span(src_first, src_count, dst_first, src_width, dst_width),
        dst_width,
    )
}

/// "3/4→1/2" for any span the render reads -- a send's, a hardware send's, a parent feed's
/// (C++ `model::routeLabel`); "none" when nothing arrives.
pub fn span_label(span: ChannelSpan, dst_width: i32) -> String {
    if span.count <= 0 {
        return "none".into();
    }
    format!(
        "{}\u{2192}{}",
        channel_range_label(span.src_first, span.count),
        channel_range_label(span.dst_first, span.reach(dst_width))
    )
}

/// A range of a source's channels typed by a person, numbered from 1: "5" is channel 5 alone,
/// "3-6" four from 3, "3/4" reads as "3-4". Anything the source cannot give is refused.
pub fn channel_range_from_text(text: &str, src_width: i32) -> Option<SourcePick> {
    let t = text.trim().replace(['/', '\u{2013}'], "-");
    let (a, b) = match t.split_once('-') {
        Some((a, b)) => (a.trim(), b.trim()),
        None => (t.as_str(), t.as_str()),
    };
    let number = |s: &str| -> i32 {
        let digits = s.trim_start_matches('0');
        if s.is_empty() || !s.chars().all(|c| c.is_ascii_digit()) || digits.len() > 3 {
            return 0;
        }
        let n: i32 = digits.parse().unwrap_or(0);
        if (1..=src_width).contains(&n) { n } else { 0 }
    };
    let (first, last) = (number(a), number(b));
    if first == 0 || last == 0 || last < first {
        return None;
    }
    Some(SourcePick {
        first: first - 1,
        count: last - first + 1,
    })
}

/// Every pick a route offers from a source `src_width` wide: all of it, each pair on a wider
/// source, then each channel alone (mono). A typed range covers the rest.
pub fn source_choices(src_width: i32) -> Vec<SourcePick> {
    let mut picks = vec![SourcePick::default()];
    if src_width > 2 {
        picks.extend(
            (0..src_width - 1)
                .step_by(2)
                .map(|first| SourcePick { first, count: 2 }),
        );
    }
    picks.extend((0..src_width).map(|first| SourcePick { first, count: 1 }));
    picks
}

/// Where a run reaching `reach` channels can start on a destination `dst_width` wide: the
/// destination's own pairs first, then the starts between them; the first channel when it fits
/// nowhere else.
pub fn destination_starts(reach: i32, dst_width: i32) -> Vec<i32> {
    let last = (dst_width - reach.max(1)).max(0);
    (0..=last).step_by(2).chain((1..=last).step_by(2)).collect()
}

/// How many channels a pick reaches where the destination has room -- a mono pick reaches its pair.
pub fn send_reach(first: i32, count: i32, src_width: i32) -> i32 {
    send_span(first, count, 0, src_width, MAX_TRACK_CHANNELS).reach(MAX_TRACK_CHANNELS)
}

/// The range prompt's question and the text its field opens with: the channels the route takes
/// now, numbered from 1 (C++ `promptChannelRange`).
pub fn range_prompt(pick: SourcePick, src_width: i32) -> (String, String) {
    let count = if pick.count > 0 {
        pick.count
    } else {
        src_width - pick.first
    };
    let shown = if count == 1 {
        (pick.first + 1).to_string()
    } else {
        format!("{}-{}", pick.first + 1, pick.first + count)
    };
    (
        format!("Which channels? A range such as 3-6, or one channel. Channels 1 to {src_width}."),
        shown,
    )
}

/// Why a typed range is refused, said and nothing changed.
pub fn range_refusal(typed: &str, src_width: i32) -> String {
    format!(
        "\"{}\" is not a range of these channels. Type one such as 3-6, or one channel, from 1 to \
         {src_width}.",
        typed.trim()
    )
}
