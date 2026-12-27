//! The Play button's three states (C++ `ToolbarButton`'s pause glyph and paused pulse).

use std::time::{Duration, Instant};

use zonus_app_core::transport_pulse::{PULSE, PausedPulse, PlayLook};

#[test]
fn rolling_is_lit_as_pause_paused_flashes_its_glyph_and_stopped_is_unlit() {
    let t0 = Instant::now();
    let mut pulse = PausedPulse::default();
    assert_eq!(
        pulse.look(false, false),
        PlayLook::default(),
        "stopped: unlit"
    );
    let rolling = pulse.look(true, false);
    assert!(
        rolling.lit && rolling.pause_icon && !rolling.glyph_hidden,
        "{rolling:?}"
    );

    // Paused: lit, drawn as Play, the glyph shown first, then hidden after a phase, then shown.
    assert!(!pulse.step(true, t0));
    let held = pulse.look(false, true);
    assert!(
        held.lit && !held.pause_icon && !held.glyph_hidden,
        "{held:?}"
    );
    assert_eq!(
        pulse.next_flip(true),
        Some(t0 + PULSE),
        "woken for the flip"
    );
    assert!(
        !pulse.step(true, t0 + PULSE - Duration::from_millis(1)),
        "not before"
    );
    assert!(pulse.step(true, t0 + PULSE), "hidden on the flip");
    assert!(pulse.look(false, true).glyph_hidden);
    assert!(!pulse.step(true, t0 + PULSE * 2), "and back");

    // Played again: the pulse stops and the next pause starts shown.
    assert!(!pulse.step(false, t0 + PULSE * 3));
    assert_eq!(pulse.next_flip(false), None, "no wake while not paused");
    assert!(!pulse.step(true, t0 + PULSE * 4));
}
