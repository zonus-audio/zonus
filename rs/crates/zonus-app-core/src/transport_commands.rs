//! The transport's commands (C++ `MainComponent::perform`'s transport cases): what each does to
//! the transport, the click and the project, which of them tick and when, and the readouts a
//! toolbar shows (C++ `registerToolbarWidgets`).
//!
//! Recording, the count-in and Panic come with the track arming and the engine pieces they need.

use zonus_engine::metronome::MetronomeSettings;
use zonus_engine::playhead_nav::bar_step_beat;
use zonus_engine::transport::Transport;

use crate::commands::{self, CommandId};
use crate::session::Session;

/// What a transport command changed, for the views.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The playhead or the play state.
    Moved,
    /// The loop or the punch region, which the project keeps.
    Regions,
    /// The click.
    Click,
}

/// Where a command that moves the playhead puts it, in samples; None for any other command (or a
/// marker step with no marker that way). Asked before the move, so whatever the playhead will read
/// there can be made ready first (`EngineHandle::prime`).
pub fn destination(id: CommandId, session: &Session, t: &Transport) -> Option<i64> {
    let at_beat = |beat: f64| {
        let sr = t.sample_rate();
        (sr > 0.0).then(|| (t.beats_to_seconds(beat) * sr + 0.5) as i64)
    };
    match id {
        commands::RETURN_TO_START => Some(0),
        commands::GO_TO_END => Some(session.content_end),
        commands::PREVIOUS_BAR | commands::NEXT_BAR => {
            let dir = if id == commands::NEXT_BAR { 1 } else { -1 };
            at_beat(bar_step_beat(
                t.position_beats(),
                &session.project.meter_map(),
                dir,
            ))
        }
        commands::PREVIOUS_MARKER | commands::NEXT_MARKER => {
            let markers = session.project.markers();
            let pos = t.position();
            let i = if id == commands::NEXT_MARKER {
                markers.index_after(pos)
            } else {
                markers.index_before(pos)
            };
            (i >= 0).then(|| markers.markers()[i as usize].start)
        }
        _ => None,
    }
}

/// Carries out `id` if it is a transport command this build performs; None otherwise.
pub fn perform(
    id: CommandId,
    session: &mut Session,
    t: &Transport,
    click: &MetronomeSettings,
) -> Option<Outcome> {
    if let Some(pos) = destination(id, session, t) {
        t.set_position(pos);
        return Some(Outcome::Moved);
    }
    Some(match id {
        commands::TRANSPORT_PLAY_STOP => {
            t.toggle_play_pause();
            Outcome::Moved
        }
        commands::TRANSPORT_STOP => {
            t.stop();
            Outcome::Moved
        }
        commands::RETURN_TO_START
        | commands::GO_TO_END
        | commands::PREVIOUS_BAR
        | commands::NEXT_BAR
        | commands::PREVIOUS_MARKER
        | commands::NEXT_MARKER => Outcome::Moved,
        commands::TOGGLE_LOOP => {
            let on = !t.is_loop_enabled();
            // No region yet: the punch span, if there is one.
            if on && t.loop_end() <= t.loop_start() && t.punch_out() > t.punch_in() {
                t.set_loop(t.punch_in(), t.punch_out());
            }
            t.set_loop_enabled(on);
            session.store_regions(t);
            Outcome::Regions
        }
        commands::TOGGLE_PUNCH => {
            t.set_punch_enabled(!t.is_punch_enabled());
            session.store_regions(t);
            Outcome::Regions
        }
        commands::SET_PUNCH_IN => {
            t.set_punch(t.position(), t.punch_out());
            session.store_regions(t);
            Outcome::Regions
        }
        commands::SET_PUNCH_OUT => {
            t.set_punch(t.punch_in(), t.position());
            session.store_regions(t);
            Outcome::Regions
        }
        commands::TOGGLE_METRONOME => {
            click.set_enabled(!click.is_enabled());
            Outcome::Click
        }
        _ => return None,
    })
}

/// The count-in after `bars` on Count-In's cycle: 0, 1, 2 bars, then 0 again (C++ `cycleCountIn`,
/// as the transport button counts).
pub fn next_count_in(bars: i32) -> i32 {
    (bars.clamp(0, 2) + 1) % 3
}

/// Whether `id` shows a tick now; None for a command that does not tick.
pub fn ticked(id: CommandId, t: &Transport, click: &MetronomeSettings) -> Option<bool> {
    Some(match id {
        commands::TRANSPORT_PLAY_STOP => t.is_playing(),
        commands::TRANSPORT_RECORD => t.is_recording(),
        commands::TOGGLE_LOOP => t.is_loop_enabled(),
        commands::TOGGLE_PUNCH => t.is_punch_enabled(),
        commands::TOGGLE_METRONOME => click.is_enabled(),
        _ => return None,
    })
}

/// The position readout: "BBB:b:TTT  |  MM:SS.mmm". The bar and beat count four beats a bar
/// whatever the meter, as the C++ readout does; ticks are 960 a beat.
pub fn position_text(t: &Transport) -> String {
    let pos = t.position();
    let ppq = t.timing_at(pos, 0, 0).ppq;
    let secs = pos as f64 / t.sample_rate().max(1.0);
    let whole = ppq as i64;
    format!(
        "{:03}:{}:{:03}  |  {:02}:{:02}.{:03}",
        1 + (ppq / 4.0) as i64,
        1 + whole % 4,
        ((ppq - whole as f64) * 960.0) as i64,
        secs as i64 / 60,
        secs as i64 % 60,
        ((secs - (secs as i64) as f64) * 1000.0) as i64
    )
}

/// The tempo readout at the playhead: "120.0 BPM".
pub fn tempo_text(t: &Transport) -> String {
    format!("{:.1} BPM", t.tempo_at_samples(t.position()))
}

/// The latency readout from the device's figures, in frames at `sample_rate`.
pub fn latency_text(input_frames: u32, output_frames: u32, sample_rate: f64) -> String {
    let ms = |f: u32| 1000.0 * f64::from(f) / sample_rate.max(1.0);
    format!(
        "Lat in {:.1} / out {:.1} ms",
        ms(input_frames),
        ms(output_frames)
    )
}
