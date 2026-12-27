//! Logic Pro (`.logicx`) into an `ImportedSession`. Logic's project file is binary and has no
//! public description; what is known of it is in this module's comments.
//!
//! As with the REAPER reader: something not understood is skipped, and what the session loses on
//! the way in is counted and named in its report. Nothing refuses an import but "this is not a
//! Logic project", a damaged one, or one whose arrangement cannot be found.

mod chunks;
mod media;
mod mixer;
mod plist;
mod regions;
mod report;
mod timeline;
mod tracks;

use std::path::{Path, PathBuf};

use super::session::ImportedSession;
use mixer::Kind;
use regions::Reader;
use report::Tally;
use timeline::Clock;

/// From this version on Logic names what a strip plays into by identifier.
const ROUTES_BY_IDENTIFIER: u32 = 12;
/// The sequence that holds the track automation, by its name.
const AUTOMATION_FOLDER: &str = "Automation";

/// What the property lists beside a `ProjectData` say of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    /// 0 when unknown.
    pub sample_rate: f64,
    /// "Logic Pro X 10.4.1 (5006)"; empty when unknown.
    pub saved_by: String,
}

/// The first number in a version line: "Logic Pro X 10.4.1" is 10.
fn major_version(saved_by: &str) -> Option<u32> {
    saved_by
        .split(|c: char| !c.is_ascii_digit())
        .find(|n| !n.is_empty())?
        .parse()
        .ok()
}

/// A `ProjectData` read whole into a session. `package` is the `.logicx` it came from (it need not
/// exist): the audio is looked for in it and beside it, and its name names the session.
pub fn read(data: &[u8], package: &Path, details: &Details) -> Result<ImportedSession, String> {
    let chunks = chunks::read_chunks(data)?;
    let Some(arrangement) = tracks::find_arrangement(&chunks) else {
        return Err("The Logic Pro project's arrangement could not be found".into());
    };
    let mut session = ImportedSession {
        name: package
            .file_stem()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        sample_rate: details.sample_rate,
        tempo_points: timeline::read_tempo(&chunks),
        meter_points: timeline::read_signatures(&chunks),
        ..ImportedSession::default()
    };
    let clock = Clock::new(&session.tempo_points);
    timeline::read_markers(&chunks, &clock, &mut session);

    let mut tally = Tally {
        unrouted_version: major_version(&details.saved_by).filter(|v| *v >= ROUTES_BY_IDENTIFIER),
        ..Tally::default()
    };
    let sequences = regions::read_sequences(&chunks);
    let files = media::AudioFiles::read(&chunks, package);
    let mut reader = Reader {
        clock: &clock,
        sequences: &sequences,
        files: &files,
        tally: &mut tally,
    };
    let mut content = reader.arrangement(arrangement);
    let automation = (sequences.iter())
        .filter(|(key, s)| s.name == AUTOMATION_FOLDER && **key != arrangement)
        .map(|(key, _)| *key)
        .min();
    if let Some(folder) = automation {
        reader.track_automation(folder, &mut content);
    }

    let strips = mixer::read_strips(&chunks);
    let routed = tally.unrouted_version.is_none();
    tracks::read_tracks(
        &chunks,
        arrangement,
        &strips,
        content,
        routed,
        &mut session,
        &mut tally,
    );
    // The master here is Logic's first output with its Master fader over it.
    if let Some(out) = strips.values().find(|s| s.kind == Kind::Output) {
        session.master_gain = out.gain;
        session.master_pan = out.pan;
        session.master_muted = out.muted;
        session.master_fx = out.fx.clone();
    }
    if let Some(master) = strips.values().find(|s| s.kind == Kind::Master) {
        session.master_gain *= master.gain;
        session.master_muted |= master.muted;
    }
    report::summarise(&tally, &mut session);
    Ok(session)
}

/// The `.logicx` a chosen path is: itself, or the package around a file picked inside it.
fn package_of(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .find(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("logicx"))
                || p.join("Alternatives").is_dir()
        })
        .map(Path::to_path_buf)
}

/// Reads the open alternative of a Logic package off disk.
pub fn read_file(path: &Path) -> Result<ImportedSession, String> {
    let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let package = package_of(&path).ok_or("Not a Logic Pro project (.logicx)")?;
    let alternatives = package.join("Alternatives");
    if !alternatives.is_dir() {
        return Err("Not a Logic Pro project (its package holds no Alternatives)".into());
    }
    let information =
        std::fs::read(package.join("Resources/ProjectInformation.plist")).unwrap_or_default();
    let open = plist::number(&information, "ActiveVariant").unwrap_or(0.0);
    let mut folder = alternatives.join(format!("{:03}", open as u32));
    if !folder.join("ProjectData").is_file() {
        folder = alternatives.join("000");
    }
    let file = folder.join("ProjectData");
    let data = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    let meta = std::fs::read(folder.join("MetaData.plist")).unwrap_or_default();
    let details = Details {
        sample_rate: plist::number(&meta, "SampleRate").unwrap_or(0.0),
        saved_by: plist::text(&information, "LastSavedFrom").unwrap_or_default(),
    };
    read(&data, &package, &details)
}
