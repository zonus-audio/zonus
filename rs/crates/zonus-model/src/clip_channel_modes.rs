//! The choices a clip's channel mode offers for a source of a given width: what the Inspector lists
//! and selects (the C++ `ClipChannelModes.h`).

/// `AudioClip::ChannelMode`, as the box stores it.
pub const NORMAL: i32 = 0;
pub const DOWNMIX: i32 = 1;
pub const SINGLE: i32 = 2;
pub const PAIR: i32 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChannelModeChoice {
    pub label: String,
    pub mode: i32,
    /// The 0-based source channel, for single and pair.
    pub first: i32,
}

/// Every way a source of `source_channels` can be played: as it is, a mono mix, each channel
/// alone, then each adjacent pair (a stereo file has no pairs: its one pair is the file). A mono
/// source offers nothing to choose.
pub fn channel_mode_choices(source_channels: i32) -> Vec<ChannelModeChoice> {
    let mut out = Vec::new();
    if source_channels < 2 {
        return out;
    }
    let choice = |label: String, mode, first| ChannelModeChoice { label, mode, first };
    out.push(choice(
        if source_channels == 2 {
            "Stereo".into()
        } else {
            format!("All {source_channels} channels")
        },
        NORMAL,
        0,
    ));
    out.push(choice("Mono mix".into(), DOWNMIX, 0));
    for ch in 0..source_channels {
        let label = match (source_channels, ch) {
            (2, 0) => "Left only".into(),
            (2, _) => "Right only".into(),
            _ => format!("Channel {}", ch + 1),
        };
        out.push(choice(label, SINGLE, ch));
    }
    if source_channels > 2 {
        for ch in 0..source_channels - 1 {
            out.push(choice(format!("Channels {}/{}", ch + 1, ch + 2), PAIR, ch));
        }
    }
    out
}

/// Which choice a clip's mode is, or `None` (a channel the source does not have).
pub fn index_of_channel_mode(
    choices: &[ChannelModeChoice],
    mode: i32,
    first: i32,
) -> Option<usize> {
    choices
        .iter()
        .position(|c| c.mode == mode && (mode == NORMAL || mode == DOWNMIX || c.first == first))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_by_width() {
        assert!(channel_mode_choices(1).is_empty());
        let stereo: Vec<_> = channel_mode_choices(2)
            .into_iter()
            .map(|c| c.label)
            .collect();
        assert_eq!(stereo, ["Stereo", "Mono mix", "Left only", "Right only"]);
        let four = channel_mode_choices(4);
        assert_eq!(four.len(), 2 + 4 + 3);
        assert_eq!(four.last().unwrap().label, "Channels 3/4");
        assert_eq!(index_of_channel_mode(&four, PAIR, 1), Some(7));
        assert_eq!(index_of_channel_mode(&four, DOWNMIX, 9), Some(1));
        assert_eq!(index_of_channel_mode(&four, SINGLE, 6), None);
    }
}
