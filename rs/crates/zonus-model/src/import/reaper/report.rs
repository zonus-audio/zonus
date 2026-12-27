//! What the REAPER import counts as approximated or left behind, and the summary it becomes: one
//! line per reason, never one per object (`Tally` and `summarise` of the C++ reader).

use super::super::session::ImportedSession;
use crate::timeline::MAX_TRACK_CHANNELS;

/// One counted reason something did not come across.
#[derive(Clone, Debug)]
pub(super) struct Tally {
    pub fx_chains: i32,
    pub midi_items: i32,
    pub envelopes: i32,
    pub extra_takes: i32,
    pub empty_items: i32,
    /// Distinct, in first-use order: what a rebuild has to put back.
    pub fx_names: Vec<String>,
    pub unknown_send_modes: i32,
    pub loopback_outputs: i32,
    pub approximate_fades: i32,
    pub approximate_reverse: i32,
    pub resampled_items: i32,
    pub foreign_sources: i32,
    pub off_grid_meter_changes: i32,
    pub pan_laws: i32,
    pub metronome_samples: i32,
    pub stale_comps: i32,
    pub comp_lane_items: i32,
    pub midi_non_note_events: i32,
    pub empty_midi_items: i32,
    pub approximate_env_shapes: i32,
    pub multi_comps: i32,
    pub empty_clicks: i32,
    // Channels: what REAPER routes that we cannot.
    pub tracks_beyond_max: i32,
    pub master_channels: i32,
    pub reversed_stereo: i32,
    pub channel_modes_beyond_max: i32,
    pub send_mono_sums: i32,
    pub midi_only_sends: i32,
    pub parent_one_channel: i32,
    pub hw_mono_sums: i32,
}

impl Default for Tally {
    fn default() -> Self {
        Self {
            fx_chains: 0,
            midi_items: 0,
            envelopes: 0,
            extra_takes: 0,
            empty_items: 0,
            fx_names: Vec::new(),
            unknown_send_modes: 0,
            loopback_outputs: 0,
            approximate_fades: 0,
            approximate_reverse: 0,
            resampled_items: 0,
            foreign_sources: 0,
            off_grid_meter_changes: 0,
            pan_laws: 0,
            metronome_samples: 0,
            stale_comps: 0,
            comp_lane_items: 0,
            midi_non_note_events: 0,
            empty_midi_items: 0,
            approximate_env_shapes: 0,
            multi_comps: 0,
            empty_clicks: 0,
            tracks_beyond_max: 0,
            master_channels: 2,
            reversed_stereo: 0,
            channel_modes_beyond_max: 0,
            send_mono_sums: 0,
            midi_only_sends: 0,
            parent_one_channel: 0,
            hw_mono_sums: 0,
        }
    }
}

fn line(report: &mut Vec<String>, n: i32, singular: &str, plural: &str) {
    if n > 0 {
        report.push(format!("{n} {}", if n == 1 { singular } else { plural }));
    }
}

/// `String::substring (0, n)` counts characters.
fn first_chars(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

pub(super) fn summarise(t: &Tally, session: &mut ImportedSession) {
    let r = &mut session.report;
    if t.fx_chains > 0 {
        let mut named = t.fx_names.join(", ");
        if named.chars().count() > 300 {
            named = first_chars(&named, 297) + "...";
        }
        let fx_line = format!(
            "{}{}{}",
            t.fx_chains,
            if t.fx_chains == 1 {
                " track had an FX chain, which was not imported"
            } else {
                " tracks had FX chains, which were not imported"
            },
            if named.is_empty() {
                String::new()
            } else {
                format!(": {named}")
            }
        );
        r.push(fx_line.clone());
        session.fx_report_line = Some(fx_line);
    }
    line(
        r,
        t.midi_items,
        "MIDI item could not be read and was skipped",
        "MIDI items could not be read and were skipped",
    );
    line(
        r,
        t.empty_midi_items,
        "MIDI item held no notes and was skipped",
        "MIDI items held no notes and were skipped",
    );
    line(
        r,
        t.empty_clicks,
        "click item spanned no beat and was skipped",
        "click items spanned no beat and were skipped",
    );
    line(
        r,
        t.midi_non_note_events,
        "MIDI message was of a kind a clip cannot hold and was dropped",
        "MIDI messages were of kinds a clip cannot hold and were dropped",
    );
    line(
        r,
        t.envelopes,
        "automation envelope drives something that was not imported and was dropped",
        "automation envelopes drive things that were not imported and were dropped",
    );
    line(
        r,
        t.approximate_env_shapes,
        "automation point's curve shape was approximated",
        "automation points' curve shapes were approximated",
    );
    line(
        r,
        t.multi_comps,
        "track carried more than one comp; all of them came across",
        "tracks carried more than one comp; all of them came across",
    );
    line(
        r,
        t.stale_comps,
        "track kept comp edits for items it no longer has, so no comp was made",
        "tracks kept comp edits for items they no longer have, so no comps were made",
    );
    line(
        r,
        t.extra_takes,
        "item had more than one take; only the first was imported",
        "items had more than one take; only the first was imported",
    );
    line(
        r,
        t.empty_items,
        "item had no media and was skipped",
        "items had no media and were skipped",
    );
    line(
        r,
        t.loopback_outputs,
        "send went to one of REAPER's loopback outputs, which Zonus has none of",
        "sends went to REAPER's loopback outputs, which Zonus has none of",
    );
    line(
        r,
        t.unknown_send_modes,
        "send used a routing mode we do not have and became post-fader",
        "sends used routing modes we do not have and became post-fader",
    );
    line(
        r,
        t.approximate_fades,
        "clip fade shape was approximated",
        "clip fade shapes were approximated",
    );
    line(
        r,
        t.approximate_reverse,
        "reversed clip may start at a slightly different point in its source",
        "reversed clips may start at a slightly different point in their source",
    );
    line(
        r,
        t.resampled_items,
        "clip was resampled rather than time-stretched in REAPER; it is time-stretched here",
        "clips were resampled rather than time-stretched in REAPER; they are time-stretched here",
    );
    line(
        r,
        t.foreign_sources,
        "item used a source kind Zonus has none of (video or timecode) and was skipped",
        "items used source kinds Zonus has none of (video or timecode) and were skipped",
    );
    line(
        r,
        t.pan_laws,
        "track set its own pan law, which is a project-wide setting here and was left alone",
        "tracks set their own pan law, which is a project-wide setting here and was left alone",
    );
    summarise_channels(t, r);
    line(
        r,
        t.metronome_samples,
        "metronome click was a sound file, so its level came across but not its sound",
        "metronome clicks were sound files, so their levels came across but not their sounds",
    );
    line(
        r,
        t.off_grid_meter_changes,
        "time-signature change did not land on a bar line and was moved to the nearest one",
        "time-signature changes did not land on a bar line and were moved to the nearest one",
    );
}

/// The channel lines of the summary.
fn summarise_channels(t: &Tally, r: &mut Vec<String>) {
    let w = MAX_TRACK_CHANNELS;
    if t.master_channels > w {
        r.push(format!(
            "the master had {} channels; the most here is {w}, so the rest are not heard",
            t.master_channels
        ));
    }
    line(
        r,
        t.tracks_beyond_max,
        &format!("track had more than {w} channels; the rest are not heard"),
        &format!("tracks had more than {w} channels; the rest are not heard"),
    );
    line(
        r,
        t.reversed_stereo,
        "clip swapped its left and right (reverse stereo), which clips here do not; it plays its source as it is",
        "clips swapped their left and right (reverse stereo), which clips here do not; they play their sources as they are",
    );
    line(
        r,
        t.channel_modes_beyond_max,
        &format!("clip played channels past {w}; it plays its source as it is"),
        &format!("clips played channels past {w}; they play their sources as they are"),
    );
    line(
        r,
        t.send_mono_sums,
        "send mixed its channels down to mono, which sends here do not; it carries them as they are",
        "sends mixed their channels down to mono, which sends here do not; they carry them as they are",
    );
    line(
        r,
        t.midi_only_sends,
        "send carried MIDI only; sends here carry audio, so it was not imported",
        "sends carried MIDI only; sends here carry audio, so they were not imported",
    );
    line(
        r,
        t.parent_one_channel,
        "track fed its parent one channel, which lands on one channel in REAPER and on a pair here",
        "tracks fed their parents one channel, which lands on one channel in REAPER and on a pair here",
    );
    line(
        r,
        t.hw_mono_sums,
        "hardware output mixed more than two channels into mono; here it folds the first two",
        "hardware outputs mixed more than two channels into mono; here they fold the first two",
    );
}
