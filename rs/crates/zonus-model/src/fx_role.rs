//! What a block in an FX chain is, and where that puts it (the C++ `FxRole.h`).
//!
//! A track has no instrument slot: an instrument is a block in the same chain as the effects. The
//! chain states the order it already has -- MIDI FX, then the instrument, then audio FX -- as a
//! default position for what is added and a mark on what cannot work where it sits, never as a
//! slot that refuses things. Pure: every rule takes facts.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    AudioFx,
    MidiFx,
    Instrument,
}

/// The last resort, guessed from what a processor says about itself. Taking no MIDI is an
/// effect; a source has nothing to take in, so MIDI in and no audio input is an instrument
/// (whatever else it does: a synth with an arpeggiator emits MIDI too); only then does emitting
/// MIDI make a MIDI effect.
pub fn role_of_processor(accepts_midi: bool, produces_midi: bool, has_audio_input: bool) -> Role {
    if !accepts_midi {
        Role::AudioFx
    } else if !has_audio_input || !produces_midi {
        Role::Instrument
    } else {
        Role::MidiFx
    }
}

/// The authoritative answer, where a plug-in format says whether it is an instrument; the MIDI /
/// audio effect split is left to structure.
pub fn role_of_declared(is_instrument: bool, accepts_midi: bool, produces_midi: bool) -> Role {
    if is_instrument {
        Role::Instrument
    } else if accepts_midi && produces_midi {
        Role::MidiFx
    } else {
        Role::AudioFx
    }
}

/// The first instrument in the chain: the one the chain's MIDI reaches.
pub fn instrument_index(chain: &[Role]) -> Option<usize> {
    chain.iter().position(|r| *r == Role::Instrument)
}

/// Where a block of `incoming` belongs: an audio effect at the end; a MIDI effect or an
/// instrument at the end of the leading run of MIDI effects -- an instrument there even when the
/// chain has none yet, since it is what creates the order.
pub fn default_insert_index(incoming: Role, chain: &[Role]) -> usize {
    if incoming == Role::AudioFx {
        return chain.len();
    }
    chain.iter().take_while(|r| **r == Role::MidiFx).count()
}

/// Whether the block at `index` is an audio effect before the instrument: handed the track's own
/// input, which on a played instrument is silence.
pub fn receives_nothing(index: usize, chain: &[Role]) -> bool {
    instrument_index(chain)
        .is_some_and(|inst| index < inst && chain.get(index) == Some(&Role::AudioFx))
}

/// A built-in device's registry category: "Instrument", "MIDI", or a family (an audio effect).
pub fn role_of_category(category: &str) -> Role {
    if category.eq_ignore_ascii_case("instrument") {
        Role::Instrument
    } else if category.eq_ignore_ascii_case("midi") {
        Role::MidiFx
    } else {
        Role::AudioFx
    }
}

/// A one-word label for a badge or a menu section.
pub fn role_name(r: Role) -> &'static str {
    match r {
        Role::Instrument => "Instrument",
        Role::MidiFx => "MIDI FX",
        Role::AudioFx => "FX",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Role::*;

    #[test]
    fn the_guess_asks_audio_input_before_midi_output() {
        assert_eq!(role_of_processor(false, true, false), AudioFx);
        assert_eq!(
            role_of_processor(true, true, false),
            Instrument,
            "a synth with an arp"
        );
        assert_eq!(
            role_of_processor(true, true, true),
            MidiFx,
            "the Arpeggiator"
        );
        assert_eq!(role_of_processor(true, false, true), Instrument, "FM Six");
    }

    #[test]
    fn the_order_places_midi_fx_and_instruments_ahead_of_audio() {
        assert_eq!(default_insert_index(AudioFx, &[MidiFx, Instrument]), 2);
        assert_eq!(
            default_insert_index(MidiFx, &[MidiFx, Instrument, AudioFx]),
            1
        );
        assert_eq!(
            default_insert_index(Instrument, &[AudioFx]),
            0,
            "ahead of a reverb"
        );
        assert_eq!(default_insert_index(Instrument, &[MidiFx, MidiFx]), 2);
        assert!(receives_nothing(0, &[AudioFx, Instrument]));
        assert!(!receives_nothing(0, &[MidiFx, Instrument]));
        assert!(
            !receives_nothing(1, &[AudioFx, AudioFx]),
            "no instrument, no order"
        );
        assert!(!receives_nothing(5, &[Instrument]));
        assert_eq!(role_of_declared(false, true, true), MidiFx);
        assert_eq!(role_of_category("INSTRUMENT"), Instrument);
        assert_eq!(role_of_category("Dynamics"), AudioFx);
        assert_eq!(role_name(MidiFx), "MIDI FX");
    }
}
