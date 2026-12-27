//! REAPER (`.RPP`) into an `ImportedSession` (the C++ `ReaperImport*`).
//!
//! An attribute not understood is skipped, one MISSING falls back to REAPER's own default, and what
//! a session loses on the way in is counted and named in its report. Nothing refuses an import but
//! "this is not a REAPER project". A pure function: no project, no graph, no audio.

mod channels;
mod fx;
mod items;
mod midi;
mod report;
mod timeline;
mod tracks;

use std::path::Path;

use super::rpp::{self, Node};
use super::session::{ImportedSession, OutputBus};
use crate::paths;
use crate::timeline::{MAX_TRACK_CHANNELS, MIN_TRACK_CHANNELS};
use channels::{HwOutput, decode_hw_output, decode_source_channels};
use report::Tally;

const EPS: f64 = 1.0e-9;

/// REAPER's custom colour into packed ARGB, 0 for none. Bit `0x1000000` marks it set; the rest is
/// the platform's native colour, red in the LOW byte where Windows wrote the file (`COLORREF`) and
/// in the high byte where macOS or Linux did.
pub fn decode_colour(native: i32, red_in_low_byte: bool) -> u32 {
    const COLOUR_IS_SET: i32 = 0x100_0000;
    if native & COLOUR_IS_SET == 0 {
        return 0;
    }
    let value = native as u32 & 0xff_ffff;
    let (low, mid, high) = (value & 0xff, (value >> 8) & 0xff, (value >> 16) & 0xff);
    let (r, b) = if red_in_low_byte {
        (low, high)
    } else {
        (high, low)
    };
    0xff00_0000 | (r << 16) | (mid << 8) | b
}

/// Which byte order the machine that saved the file used, from "6.73/win64" or "7.61/macOS-arm64".
fn wrote_red_in_low_byte(version_and_platform: &str) -> bool {
    version_and_platform.to_lowercase().contains("win")
}

/// REAPER's receive mode as our send tap (0 post-fader, 1 pre-fader, 2 pre-FX), and whether it was
/// one we have.
fn send_tap(reaper_mode: i32) -> (i32, bool) {
    match reaper_mode {
        0 => (0, true),
        1 => (2, true),
        3 => (1, true),
        _ => (0, false),
    }
}

/// Declares an output bus unless the session has it, and answers its name.
fn declare_output_bus(session: &mut ImportedSession, out: &HwOutput) -> String {
    if !session.output_buses.iter().any(|b| b.name == out.name) {
        session.output_buses.push(OutputBus {
            name: out.name.clone(),
            width: out.width,
        });
    }
    out.name.clone()
}

/// A parsed RPP document into a session. `project_file` is the `.RPP` (it need not exist): relative
/// media resolve against its folder and its name names the session.
pub fn read(document: &Node, project_file: &str) -> Result<ImportedSession, String> {
    let Some(project) = document.child("REAPER_PROJECT") else {
        return Err("Not a REAPER project (no REAPER_PROJECT chunk)".into());
    };
    let mut session = ImportedSession::default();
    let project_dir = paths::parent(project_file);
    session.name = paths::stem(project_file);
    session.sample_rate = project.number_of("SAMPLERATE", 0, 0.0);
    session.master_gain = project.number_of("MASTER_VOLUME", 0, 1.0);
    session.master_pan = project.number_of("MASTER_VOLUME", 1, 0.0);
    session.master_muted = project.integer_of("MASTERMUTESOLO", 0, 0) & 1 != 0;
    let red_in_low_byte = wrote_red_in_low_byte(&project.text_or(1, ""));

    let mut tally = Tally {
        master_channels: project.integer_of("MASTER_NCH", 0, 2),
        ..Tally::default()
    };
    session.master_channels = tally
        .master_channels
        .clamp(MIN_TRACK_CHANNELS, MAX_TRACK_CHANNELS);
    // The master's chain lives in MASTERFXLIST, not in a TRACK.
    if let Some(master_fx) = project.child("MASTERFXLIST") {
        tally.fx_chains += 1;
        items::collect_fx_names(master_fx, &mut tally.fx_names);
        session.master_fx = fx::read_chain(master_fx);
    }
    timeline::read_tempo_map(project, &mut session, &mut tally);
    timeline::read_metronome(project, &mut session, &mut tally);
    timeline::read_markers(project, red_in_low_byte, &mut session);
    tracks::read_tracks(
        project,
        &project_dir,
        red_in_low_byte,
        &mut session,
        &mut tally,
    );

    // Only a master routed somewhere other than the first pair is worth carrying.
    if let Some(master_out) = project.child("MASTERHWOUT") {
        let index = master_out.integer(0, 0);
        if index > 0 {
            let carried = decode_source_channels(master_out.integer(6, 0));
            let out = decode_hw_output(index, if carried.none { 2 } else { carried.count });
            if out.loopback {
                tally.loopback_outputs += 1;
            } else if !out.name.is_empty() {
                session.master_output_bus = declare_output_bus(&mut session, &out);
            }
        }
    }
    report::summarise(&tally, &mut session);
    Ok(session)
}

/// Parses a `.RPP` off disk and reads it.
pub fn read_file(rpp_file: &Path) -> Result<ImportedSession, String> {
    let document = rpp::parse_file(rpp_file)?;
    let full = paths::normalise(
        &std::path::absolute(rpp_file)
            .unwrap_or_default()
            .to_string_lossy(),
    );
    read(&document, &full)
}
