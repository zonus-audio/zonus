//! Display names of the MIDI controllers.

/// The name of a controller as the MIDI 1.0 specification assigns it; `None` where it is undefined, and
/// from 120 on, which are channel mode messages.
pub fn name(controller: u8) -> Option<&'static str> {
    Some(match controller {
        0 => "Bank Select",
        1 => "Mod Wheel",
        2 => "Breath",
        4 => "Foot Pedal",
        5 => "Portamento Time",
        6 => "Data Entry",
        7 => "Volume",
        8 => "Balance",
        10 => "Pan",
        11 => "Expression",
        12 => "Effect Control 1",
        13 => "Effect Control 2",
        16 => "General Purpose 1",
        17 => "General Purpose 2",
        18 => "General Purpose 3",
        19 => "General Purpose 4",
        32 => "Bank Select (fine)",
        33 => "Mod Wheel (fine)",
        34 => "Breath (fine)",
        36 => "Foot Pedal (fine)",
        37 => "Portamento Time (fine)",
        38 => "Data Entry (fine)",
        39 => "Volume (fine)",
        40 => "Balance (fine)",
        42 => "Pan (fine)",
        43 => "Expression (fine)",
        44 => "Effect Control 1 (fine)",
        45 => "Effect Control 2 (fine)",
        48 => "General Purpose 1 (fine)",
        49 => "General Purpose 2 (fine)",
        50 => "General Purpose 3 (fine)",
        51 => "General Purpose 4 (fine)",
        64 => "Sustain Pedal",
        65 => "Portamento Switch",
        66 => "Sostenuto Pedal",
        67 => "Soft Pedal",
        68 => "Legato Switch",
        69 => "Hold 2 Pedal",
        70 => "Sound Variation",
        71 => "Resonance",
        72 => "Release Time",
        73 => "Attack Time",
        74 => "Brightness",
        75 => "Decay Time",
        76 => "Vibrato Rate",
        77 => "Vibrato Depth",
        78 => "Vibrato Delay",
        79 => "Sound Control 10",
        80 => "General Purpose 5",
        81 => "General Purpose 6",
        82 => "General Purpose 7",
        83 => "General Purpose 8",
        84 => "Portamento Source Note",
        88 => "High-Res Velocity",
        91 => "Reverb Send",
        92 => "Tremolo Depth",
        93 => "Chorus Send",
        94 => "Detune Depth",
        95 => "Phaser Depth",
        96 => "Data Increment",
        97 => "Data Decrement",
        98 => "NRPN Number (fine)",
        99 => "NRPN Number",
        100 => "RPN Number (fine)",
        101 => "RPN Number",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn well_known_names() {
        for (controller, expected) in [
            (1, "Mod Wheel"),
            (7, "Volume"),
            (10, "Pan"),
            (11, "Expression"),
            (39, "Volume (fine)"),
            (64, "Sustain Pedal"),
            (74, "Brightness"),
        ] {
            assert_eq!(name(controller), Some(expected));
        }
    }

    #[test]
    fn undefined_controllers_have_no_name() {
        let undefined: Vec<u8> = (0..32)
            .chain(64..=255)
            .filter(|c| name(*c).is_none())
            .collect();
        let expected: Vec<u8> = [3, 9, 14, 15]
            .into_iter()
            .chain(20..=31)
            .chain(85..=87)
            .chain(89..=90)
            .chain(102..=255)
            .collect();
        assert_eq!(undefined, expected);
    }

    #[test]
    fn fine_controllers_follow_the_coarse_ones() {
        for coarse in 0..32 {
            let expected = name(coarse).map(|n| format!("{n} (fine)"));
            assert_eq!(name(coarse + 32).map(String::from), expected);
        }
    }

    #[test]
    fn names_are_unique() {
        let names: Vec<&str> = (0..=119).filter_map(name).collect();
        assert_eq!(names.iter().collect::<HashSet<_>>().len(), names.len());
    }
}
