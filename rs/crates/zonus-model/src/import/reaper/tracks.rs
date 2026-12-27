//! REAPER tracks: properties, envelopes, hardware outputs, items, fixed-lane comps, the folder
//! structure and the receives turned into sends (`readTracks` of `ReaperImport.cpp`).

use super::super::rpp::Node;
use super::super::session::{
    Clip, Comp, CompSegment, Envelope, HwSend, ImportedSession, Send, Track,
};
use super::channels::{read_hw_output_channels, read_receive_channels, read_track_channels};
use super::items::{collect_fx_names, read_envelope, read_item};
use super::midi::{click_item_to_midi, midi_item_to_clip};
use super::report::Tally;
use super::{declare_output_bus, decode_colour, send_tap};

/// PEAKCOL's "no custom colour".
const NO_CUSTOM_COLOUR: i32 = 16576;

/// The envelopes that drive a property we have, by chunk; REAPER writes three spellings of one
/// fader.
const ENVELOPE_KINDS: [(&str, &str); 6] = [
    ("VOLENV", "gain"),
    ("VOLENV2", "gain"),
    ("VOLENV3", "gain"),
    ("PANENV", "pan"),
    ("PANENV2", "pan"),
    ("MUTEENV", "muted"),
];

fn read_envelopes(node: &Node, track: &mut Track, tally: &mut Tally) {
    for (chunk, key) in ENVELOPE_KINDS {
        if let Some(env) = node.child(chunk) {
            let mut e = Envelope::default();
            if read_envelope(env, key, &mut e, tally) {
                track.envelopes.push(e);
            }
        }
    }
    // Everything else is counted, measured against what was actually taken.
    let taken = |name: &str| {
        track.envelopes.iter().any(|e| {
            name.starts_with(match e.key.as_str() {
                "gain" => "VOLENV",
                "pan" => "PANENV",
                _ => "MUTEENV",
            })
        })
    };
    let dropped = node
        .children
        .iter()
        .filter(|c| c.is_chunk && c.name.contains("ENV") && !taken(&c.name))
        .count();
    tally.envelopes += dropped as i32;
}

fn read_hw_sends(node: &Node, track: &mut Track, session: &mut ImportedSession, tally: &mut Tally) {
    for hw in node.all_children("HWOUT") {
        let mut send = HwSend::default();
        let out = read_hw_output_channels(hw, track.channels, &mut send, tally);
        if out.name.is_empty() {
            continue;
        }
        if out.loopback {
            tally.loopback_outputs += 1;
            continue;
        }
        let (tap, understood) = send_tap(hw.integer(1, 0));
        send.bus = declare_output_bus(session, &out);
        send.tap = tap;
        send.gain = hw.number(2, 1.0);
        send.pan = hw.number(3, 0.0);
        send.muted = hw.flag(4, false);
        // Field 6, not 7: HWOUT has no "mono" field where AUXRECV does.
        send.phase_invert = hw.flag(5, false);
        if !understood {
            tally.unknown_send_modes += 1;
        }
        track.hw_sends.push(send);
    }
}

fn read_items(
    node: &Node,
    project_dir: &str,
    red_in_low_byte: bool,
    track: &mut Track,
    session: &ImportedSession,
    tally: &mut Tally,
) {
    for item in node.all_children("ITEM") {
        if item.child("TAKE").is_some() {
            tally.extra_takes += 1;
        }
        let kind = item.child("SOURCE").map(|s| s.text_or(0, ""));
        // A click source becomes the notes it would have played.
        if kind.as_deref() == Some("CLICK") {
            let click = click_item_to_midi(item, item.child("SOURCE").expect("checked"), session);
            if click.notes.is_empty() {
                tally.empty_clicks += 1;
            } else {
                track.midi_clips.push(click);
            }
            continue;
        }
        if kind.as_deref() == Some("MIDI") {
            let midi =
                midi_item_to_clip(item, item.child("SOURCE").expect("checked"), session, tally);
            if midi.notes.is_empty() && midi.events.is_empty() {
                tally.empty_midi_items += 1;
            } else {
                track.midi_clips.push(midi);
            }
            continue;
        }
        let mut clip = Clip::default();
        if read_item(item, project_dir, red_in_low_byte, &mut clip, tally) {
            track.clips.push(clip);
        }
    }
}

/// `C` followed by digits only: a lane REAPER made by comping, whose items are the assembled
/// result rather than a source.
fn is_comp_lane_name(n: &str) -> bool {
    n.chars().count() >= 2 && n.starts_with('C') && n[1..].chars().all(|c| c.is_ascii_digit())
}

/// REAPER 7 fixed-lane comping: LINKEDLANE lines are the comp. Comp lanes (found by NAME) are
/// dropped and the gap closed, clips and segments renumbered together.
fn read_comp(node: &Node, track: &mut Track, tally: &mut Tally) {
    let segs: Vec<&Node> = node.all_children("LINKEDLANE").collect();
    if segs.is_empty() {
        return;
    }
    let mut comp_lanes: Vec<bool> = Vec::new();
    let mut comp_lane_order: Vec<i32> = Vec::new();
    let mut comp_names: Vec<String> = Vec::new();
    if let Some(names) = node.child("LANENAME") {
        for (i, n) in names.values.iter().enumerate() {
            let is_comp = is_comp_lane_name(n);
            comp_lanes.push(is_comp);
            if is_comp {
                comp_lane_order.push(i as i32);
                comp_names.push(n.clone());
            }
        }
    }
    let is_comp_lane = |lane: i32| lane >= 0 && comp_lanes.get(lane as usize) == Some(&true);

    let mut comp = Comp::default();
    comp.variants
        .resize(comp_lane_order.len().max(1), Default::default());
    for (v, name) in comp.variants.iter_mut().zip(&comp_names) {
        v.name = name.clone();
    }
    for seg in &segs {
        let (from, to) = (seg.number(0, 0.0), seg.number(1, 0.0));
        if to <= from {
            continue;
        }
        // The source lane is whichever of fields 3 and 5 is not a comp lane.
        let (a, b) = (seg.integer(2, 0), seg.integer(4, 0));
        let lane = if !is_comp_lane(a) {
            a
        } else if !is_comp_lane(b) {
            b
        } else {
            continue;
        };
        // Field 4 names the comp the segment belongs to, by that comp's lane index.
        let owner = seg.integer(3, -1);
        let which = comp_lane_order
            .iter()
            .position(|l| *l == owner)
            .unwrap_or(0);
        let Some(variant) = comp.variants.get_mut(which) else {
            continue;
        };
        variant.segments.push(CompSegment {
            start: from,
            end: to,
            lane,
            fade_in: seg.number(5, 0.0).max(0.0),
            fade_out: seg.number(6, 0.0).max(0.0),
        });
    }
    // The audible comp: the comp lane whose bit LANESOLO's mask sets.
    let solo_mask = node.integer_of("LANESOLO", 0, 0);
    if let Some(i) = comp_lane_order
        .iter()
        .position(|l| *l < 31 && solo_mask & (1 << l) != 0)
    {
        comp.active = i as i32;
    }

    let mut highest = track.clips.iter().map(|c| c.lane).fold(0, i32::max);
    for v in &comp.variants {
        highest = v.segments.iter().map(|s| s.lane).fold(highest, i32::max);
    }
    highest = highest.max(comp_lanes.len() as i32 - 1);
    let mut remap = vec![-1; highest as usize + 1];
    let mut next = 0;
    for (i, r) in remap.iter_mut().enumerate() {
        if !is_comp_lane(i as i32) {
            *r = next;
            next += 1;
        }
    }
    let remapped = |lane: i32| remap[lane.clamp(0, highest) as usize];

    let mut kept = Vec::new();
    let mut laned = 0;
    for mut c in std::mem::take(&mut track.clips) {
        if c.lane < 0 {
            kept.push(c);
            continue;
        }
        let to = remapped(c.lane);
        if to < 0 {
            tally.comp_lane_items += 1; // the assembled copy
            continue;
        }
        c.lane = to;
        laned += 1;
        kept.push(c);
    }
    track.clips = kept;
    for v in &mut comp.variants {
        for s in &mut v.segments {
            s.lane = remapped(s.lane).max(0);
        }
    }

    // A comp with no segments left is none; the active index follows the name.
    let last = comp.variants.len() as i32 - 1;
    let active_name = comp.variants[comp.active.clamp(0, last.max(0)) as usize]
        .name
        .clone();
    comp.variants.retain(|v| !v.segments.is_empty());
    comp.active = comp
        .variants
        .iter()
        .position(|v| v.name == active_name)
        .map_or(0, |i| i as i32);

    // Lanes from what is USED, not from how many names LANENAME lists.
    comp.num_lanes = track
        .clips
        .iter()
        .filter(|c| c.lane >= 0)
        .map(|c| c.lane + 1)
        .fold(0, i32::max);
    for v in &comp.variants {
        comp.num_lanes = v
            .segments
            .iter()
            .map(|s| s.lane + 1)
            .fold(comp.num_lanes, i32::max);
    }
    if comp_lane_order.len() > 1 {
        tally.multi_comps += 1;
    }
    if !comp.variants.is_empty() && laned > 0 {
        track.comp = Some(comp);
    } else if !comp.variants.is_empty() {
        tally.stale_comps += 1;
    }
}

pub(super) fn read_tracks(
    project: &Node,
    project_dir: &str,
    red_in_low_byte: bool,
    session: &mut ImportedSession,
    tally: &mut Tally,
) {
    let nodes: Vec<&Node> = project.all_children("TRACK").collect();
    // REAPER has no parent pointer: ISBUS is a running sum over the track order.
    let mut folder_stack: Vec<i32> = Vec::new();
    for node in &nodes {
        let mut track = Track {
            name: node.text_of("NAME", 0, ""),
            gain: node.number_of("VOLPAN", 0, 1.0),
            pan: node.number_of("VOLPAN", 1, 0.0),
            muted: node.flag_of("MUTESOLO", 0, false),
            soloed: node.integer_of("MUTESOLO", 1, 0) != 0,
            solo_safe: node.flag_of("MUTESOLO", 2, false),
            phase_invert: node.flag_of("IPHASE", 0, false),
            master_send: node.flag_of("MAINSEND", 0, true),
            height_px: node.integer_of("TRACKHEIGHT", 0, 0),
            folder_collapse: node.integer_of("BUSCOMP", 0, 0).clamp(0, 2),
            parent: folder_stack.last().copied().unwrap_or(-1),
            ..Track::default()
        };
        read_envelopes(node, &mut track, tally);
        if let Some(chain) = node.child("FXCHAIN") {
            tally.fx_chains += 1;
            collect_fx_names(chain, &mut tally.fx_names);
            track.fx = super::fx::read_chain(chain);
        }
        // REAPER's pan law is per track (-1 the project's); ours is per project.
        if (node.number_of("VOLPAN", 2, -1.0) + 1.0).abs() > 1.0e-6 {
            tally.pan_laws += 1;
        }
        read_track_channels(node, &mut track, tally); // before the outputs, which read its width
        track.colour = decode_colour(
            node.integer_of("PEAKCOL", 0, NO_CUSTOM_COLOUR),
            red_in_low_byte,
        );
        read_hw_sends(node, &mut track, session, tally);
        read_items(
            node,
            project_dir,
            red_in_low_byte,
            &mut track,
            session,
            tally,
        );
        read_comp(node, &mut track, tally);

        let my_index = session.tracks.len() as i32;
        session.tracks.push(track);
        match node.integer_of("ISBUS", 0, 0) {
            1 => folder_stack.push(my_index),
            2 => {
                // -n closes n folders; the project's end writes -1 whatever the depth.
                let closes = (-node.integer_of("ISBUS", 1, -1)).max(1);
                for _ in 0..closes {
                    if folder_stack.pop().is_none() {
                        break;
                    }
                }
            }
            _ => {}
        }
    }

    // Receives live on the destination and name their source by index: a transpose, once every
    // track exists.
    for (dest, node) in nodes.iter().enumerate() {
        for recv in node.all_children("AUXRECV") {
            let src = recv.integer(0, -1);
            if src < 0 || src as usize >= session.tracks.len() || src as usize == dest {
                continue;
            }
            let (tap, understood) = send_tap(recv.integer(1, 0));
            let mut send = Send {
                target_track: dest as i32,
                tap,
                gain: recv.number(2, 1.0),
                pan: recv.number(3, 0.0),
                muted: recv.flag(4, false),
                phase_invert: recv.flag(6, false),
                ..Send::default()
            };
            let width = session.tracks[src as usize].channels;
            if !read_receive_channels(recv, width, &mut send, tally) {
                continue;
            }
            if !understood {
                tally.unknown_send_modes += 1;
            }
            session.tracks[src as usize].sends.push(send);
        }
    }
}
