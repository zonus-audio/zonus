//! What the Logic import approximated or left behind, one line a reason.

use super::super::session::ImportedSession;

#[derive(Clone, Debug, Default)]
pub(super) struct Tally {
    pub hidden_tracks: usize,
    pub loops: usize,
    pub flexed: usize,
    pub approximate_fades: usize,
    pub before_start: usize,
    pub lost_regions: usize,
    pub orphan_pieces: usize,
    pub early_notes: usize,
    pub lost_notes: usize,
    pub other_automation: usize,
    pub unknown_outputs: usize,
    pub unknown_sends: usize,
    pub instrument_outputs: usize,
    pub past_stack: usize,
    /// The version whose routing is written in a way not read here.
    pub unrouted_version: Option<u32>,
}

pub(super) fn summarise(t: &Tally, session: &mut ImportedSession) {
    let chains = (session.tracks.iter().map(|t| &t.fx)).chain([&session.master_fx]);
    let plug_ins: usize = chains.map(Vec::len).sum();
    let mut lines = Vec::new();
    if plug_ins > 0 {
        let line = format!(
            "{plug_ins} plug-in{} not imported",
            if plug_ins == 1 { " was" } else { "s were" }
        );
        lines.push(line.clone());
        session.fx_report_line = Some(line);
    }
    if let Some(version) = t.unrouted_version {
        lines.push(format!(
            "Outputs, buses and sends of a Logic Pro {version} project are not read: every track \
             plays to the master"
        ));
    }
    let mut line = |n: usize, one: &str, many: &str| {
        if n > 0 {
            lines.push(format!("{n} {}", if n == 1 { one } else { many }));
        }
    };
    line(
        t.hidden_tracks,
        "hidden track was imported as a visible one",
        "hidden tracks were imported as visible ones",
    );
    line(
        t.loops,
        "looped region plays once",
        "looped regions play once",
    );
    line(
        t.flexed,
        "region with Flex plays without its time and pitch edits",
        "regions with Flex play without their time and pitch edits",
    );
    line(
        t.approximate_fades,
        "bent fade was imported straight",
        "bent fades were imported straight",
    );
    line(
        t.before_start,
        "region began before bar 1 and was cut there",
        "regions began before bar 1 and were cut there",
    );
    line(
        t.lost_regions,
        "region could not be read and was skipped",
        "regions could not be read and were skipped",
    );
    line(
        t.orphan_pieces,
        "comp section has no take in its folder and got a lane of its own",
        "comp sections have no take in their folder and got lanes of their own",
    );
    line(
        t.early_notes,
        "MIDI region had notes just before its start, which were moved to it",
        "MIDI regions had notes just before their start, which were moved to it",
    );
    line(
        t.lost_notes,
        "note had no length and was dropped",
        "notes had no length and were dropped",
    );
    line(
        t.other_automation,
        "automation point of something other than volume or pan was dropped",
        "automation points of something other than volume or pan were dropped",
    );
    line(
        t.unknown_outputs,
        "track's output was not understood and plays to the master",
        "tracks' outputs were not understood and play to the master",
    );
    line(
        t.unknown_sends,
        "send goes somewhere other than a bus and was dropped",
        "sends go somewhere other than a bus and were dropped",
    );
    line(
        t.instrument_outputs,
        "aux plays a further output of an instrument and is silent here",
        "auxes play further outputs of an instrument and are silent here",
    );
    line(
        t.past_stack,
        "track inside a stack is routed past it, which was approximated",
        "tracks inside a stack are routed past it, which was approximated",
    );
    session.report.extend(lines);
}
