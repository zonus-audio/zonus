use std::collections::BTreeSet;

use zonus_agent_protocol::{
    ChannelMapping, EditingResult, MidiNote, ProjectEdit, SendDestination, SendTap,
};
use zonus_box::{HistoryMark, Uuid};
use zonus_model::fader_law::{FADER_TOP_DB, fader_top_gain};
use zonus_model::midi_clip::{MidiClip, Note};
use zonus_model::project::{MidiClipPlacement, Project, SendChannels, SendControls, TrackCaps};
use zonus_model::schema::key;
use zonus_model::timeline::FadeCurve;
use zonus_model::timeline_mapping::tick_for_sample;

use crate::arrangement::ClipKind;
use crate::clip_hit::{Span, spans};
use crate::clip_menu;
use crate::view_state::ViewState;

use super::AgentError;

pub fn edit_project(
    project: &mut Project,
    request: ProjectEdit,
    view: &ViewState,
) -> Result<EditingResult, AgentError> {
    if project.graph().is_in_transaction() {
        return Err(AgentError::EditInProgress);
    }
    edit_project_open(project, request, view)
}

/// Where the project's edits stand, the open transaction's included: equal before and after a call
/// that changed nothing.
pub(super) fn changes(project: &Project) -> (HistoryMark, usize) {
    let graph = project.graph();
    (graph.history_mark(), graph.open_edits())
}

/// The edit with no regard to an open transaction: a batch's is.
pub(super) fn edit_project_open(
    project: &mut Project,
    request: ProjectEdit,
    view: &ViewState,
) -> Result<EditingResult, AgentError> {
    use ProjectEdit::*;
    let before = changes(project);
    let mut created_ids = Vec::new();
    match request {
        AddTrack { name, parent_id } => {
            let parent = parent_track(project, parent_id)?;
            project.graph_mut().begin_transaction();
            let id = project.add_track(name.as_deref().unwrap_or_default().trim(), parent);
            if !parent.is_nil() {
                project.place_tracks_at(&[id], -1);
            }
            project.graph_mut().commit_transaction();
            created_ids.push(id);
        }
        SetTrackColour { track_id, argb } => {
            track(project, track_id)?;
            project.set_track_colour(track_id, argb);
        }
        MoveTrack {
            track_id,
            index,
            parent_id,
        } => {
            let caps = track(project, track_id)?;
            let parent = parent_track(project, parent_id)?;
            if !caps.can_be_reordered() || index == 0 || index >= project.num_tracks() {
                return Err(invalid(
                    "The destination must be a non-master row in the project.",
                ));
            }
            if !parent.is_nil() && !caps.can_have_parent() {
                return Err(invalid("This track cannot be nested."));
            }
            let mut ancestor = parent;
            let mut seen = BTreeSet::new();
            while !ancestor.is_nil() {
                if ancestor == track_id || !seen.insert(ancestor) {
                    return Err(invalid("The destination would create a folder cycle."));
                }
                ancestor = project.parent_of(ancestor);
            }
            if parent == project.parent_of(track_id) {
                project.move_track(track_id, index as i64);
            } else {
                project.move_track_to(track_id, index as i64, parent);
            }
        }
        GroupTracks { track_ids, name } => {
            created_ids.push(group_tracks(project, &track_ids, &name)?);
        }
        SetTrackVolume { track_id, gain } => {
            track(project, track_id)?;
            check_gain(gain)?;
            check_not_automated(project, track_id, key::GAIN)?;
            project.set_track_gain(track_id, gain);
        }
        SetTrackPan { track_id, pan } => {
            if !track(project, track_id)?.allows_pan() {
                return Err(invalid("This track does not support pan."));
            }
            check_pan(pan)?;
            check_not_automated(project, track_id, key::PAN)?;
            project.set_track_pan(track_id, pan);
        }
        SetTrackMute { track_id, muted } => {
            track(project, track_id)?;
            check_not_automated(project, track_id, key::MUTED)?;
            project.set_track_muted(track_id, muted);
        }
        SetTrackSolo { track_id, soloed } => {
            if !track(project, track_id)?.allows_solo() {
                return Err(invalid("This track does not support solo."));
            }
            project.set_track_soloed(track_id, soloed);
        }
        AddSend {
            track_id,
            destination,
            channels,
            gain,
            pan,
            tap,
        } => {
            track(project, track_id)?;
            let channels = send_channels(channels)?;
            check_gain(gain)?;
            check_pan(pan)?;
            match &destination {
                SendDestination::Track { track_id } => {
                    track(project, *track_id)?;
                }
                SendDestination::Hardware { bus } => {
                    let known = project.bus_bindings().output(bus).is_some()
                        || project
                            .output_bus_layout()
                            .iter()
                            .any(|entry| entry.name == *bus);
                    if !known {
                        return Err(invalid("The hardware output bus is unknown."));
                    }
                }
            }
            let tap = tap.map_or(0, tap_index);
            project.graph_mut().begin_transaction();
            let index = match &destination {
                SendDestination::Track { track_id: target } => {
                    project.add_send(track_id, *target, gain, tap != 0, pan, channels)
                }
                SendDestination::Hardware { bus } => {
                    project.add_hw_send(track_id, bus, gain, tap != 0, pan, channels)
                }
            };
            if index >= 0 && tap == 2 {
                let hardware = matches!(destination, SendDestination::Hardware { .. });
                project.set_send_controls(
                    track_id,
                    index,
                    hardware,
                    SendControls {
                        tap: Some(tap),
                        ..SendControls::default()
                    },
                );
            }
            project.graph_mut().commit_transaction();
            if index < 0 {
                return Err(invalid(
                    "The send is already present or the routing is unavailable.",
                ));
            }
        }
        SetSend {
            track_id,
            destination,
            channels,
            gain,
            pan,
            muted,
            phase_inverted,
            tap,
        } => {
            let index = send_index(project, track_id, &destination, send_channels(channels)?)?;
            if let Some(gain) = gain {
                check_gain(gain)?;
            }
            if let Some(pan) = pan {
                check_pan(pan)?;
            }
            let hardware = matches!(destination, SendDestination::Hardware { .. });
            project.set_send_controls(
                track_id,
                index,
                hardware,
                SendControls {
                    gain,
                    pan,
                    muted,
                    phase_inverted,
                    tap: tap.map(tap_index),
                },
            );
        }
        RemoveSend {
            track_id,
            destination,
            channels,
        } => {
            let index = send_index(project, track_id, &destination, send_channels(channels)?)?;
            match destination {
                SendDestination::Track { .. } => project.remove_send(track_id, index),
                SendDestination::Hardware { .. } => project.remove_hw_send(track_id, index),
            }
        }
        RemoveDevice { device_id } => {
            let owner = editable_device(project, device_id)?;
            project.remove_effect(owner, device_id);
        }
        MoveDevice {
            device_id,
            after_device_id,
        } => {
            let owner = editable_device(project, device_id)?;
            let anchor_owner = editable_device(project, after_device_id)?;
            if owner != anchor_owner
                || device_id == after_device_id
                || !project.fx_tree_ids(owner).iter().any(|tree| {
                    let order = project.fx_order(*tree);
                    order.contains(&device_id) && order.contains(&after_device_id)
                })
            {
                return Err(invalid("Choose a different anchor in the same FX tree."));
            }
            project.move_effect_serial_after(owner, device_id, after_device_id);
        }
        SetDeviceBypass {
            device_id,
            bypassed,
        } => {
            editable_device(project, device_id)?;
            project.set_effect_bypassed(device_id, bypassed);
        }
        AddMidiClip {
            track_id,
            name,
            start_tick,
            length_ticks,
            notes,
        } => {
            if !track(project, track_id)?.allows_clips() {
                return Err(invalid("This track does not support MIDI clips."));
            }
            if project.is_track_edit_locked(track_id) {
                return Err(AgentError::EditLocked { id: track_id });
            }
            let min_length = i64::from(zonus_model::tempo_map::PPQN / 8);
            let end_tick = start_tick
                .checked_add(length_ticks)
                .filter(|_| start_tick >= 0 && length_ticks >= min_length)
                .ok_or_else(|| {
                    invalid(
                        "The MIDI clip needs a nonnegative start and a window of at least 120 \
                         ticks.",
                    )
                })?;
            let end_beat = end_tick as f64 / f64::from(zonus_model::tempo_map::PPQN);
            sample_position(project, project.tempo_map().beat_to_time(end_beat))?;
            let notes = midi_notes(&notes)?;
            if notes.iter().any(|note| note.end_tick() > length_ticks) {
                return Err(invalid("The new clip's notes must fit within its window."));
            }
            let mut midi = MidiClip::default();
            midi.name = name.trim().into();
            midi.timeline_start_tick = start_tick;
            midi.window_length_ticks = length_ticks;
            for note in notes {
                midi.add_note(note);
            }
            let id = project.add_midi_clip_box(track_id, &midi);
            if id.is_nil() {
                return Err(invalid("The MIDI clip could not be added."));
            }
            created_ids.push(id);
        }
        SetMidiNotes { clip_id, notes } => {
            if editable_clip(project, clip_id)?.kind != ClipKind::Midi {
                return Err(invalid("Changing notes requires a MIDI clip."));
            }
            let notes = midi_notes(&notes)?;
            crate::piano_roll_edit::commit_notes(project, clip_id, &notes);
        }
        ReverseClip { clip_id } => {
            let span = editable_clip(project, clip_id)?;
            if span.kind == ClipKind::Comp {
                return Err(invalid("Reverse requires an audio or MIDI clip."));
            }
            run_clip_verb(project, span, crate::commands::REVERSE_CLIPS);
        }
        QuantizeClip { clip_id } => {
            let span = editable_clip(project, clip_id)?;
            let (clips, comps) = if span.kind == ClipKind::Comp {
                (vec![], vec![clip_id])
            } else {
                (vec![clip_id], vec![])
            };
            project.quantize_starts(&clips, &comps, view.snap_step_at(0.0));
        }
        RemoveClipFades { clip_id } => {
            let span = editable_clip(project, clip_id)?;
            if span.kind == ClipKind::Comp {
                project.remove_fades(clip_id);
            } else {
                run_clip_verb(project, span, crate::commands::REMOVE_FADES);
            }
        }
        SetClipFades {
            clip_id,
            fade_in_seconds,
            fade_out_seconds,
        } => {
            let span = editable_clip(project, clip_id)?;
            let fade_in = sample_position(project, fade_in_seconds)?;
            let fade_out = sample_position(project, fade_out_seconds)?;
            set_clip_fades(project, span, fade_in, fade_out)?;
        }
        SplitClip {
            clip_id,
            position_seconds,
        } => {
            let span = editable_clip(project, clip_id)?;
            let at = sample_position(project, position_seconds)?;
            if at <= span.start || at >= span.end {
                return Err(invalid("The split must be strictly inside the clip."));
            }
            let id = match span.kind {
                ClipKind::Audio => project.split_clip(clip_id, at),
                ClipKind::Midi => project.split_midi_clip(clip_id, clip_tick(project, at)),
                ClipKind::Comp => project.split_comp(clip_id, at),
            };
            if id.is_nil() {
                return Err(invalid("The clip could not be split at that position."));
            }
            created_ids.push(id);
        }
        MoveClip {
            clip_id,
            position_seconds,
        } => {
            let span = editable_clip(project, clip_id)?;
            let start = sample_position(project, position_seconds)?;
            if start
                .checked_add(span.end.saturating_sub(span.start))
                .is_none()
            {
                return Err(invalid("The destination is too late for the clip to fit."));
            }
            match span.kind {
                ClipKind::Audio => project.move_clip(clip_id, start),
                ClipKind::Comp => project.move_comp(clip_id, start - span.start, 0, &[]),
                ClipKind::Midi => {
                    let clip = project
                        .midi_clip(clip_id)
                        .ok_or(AgentError::UnknownClip { clip_id })?;
                    project.set_midi_clip_placement(MidiClipPlacement {
                        clip: clip_id,
                        timeline_start_tick: clip_tick(project, start),
                        window_offset_tick: clip.window_offset_tick,
                        window_length_ticks: clip.window_length_ticks,
                        target_track: Uuid::nil(),
                    });
                }
            }
        }
    }
    Ok(EditingResult {
        changed: before != changes(project),
        created_ids,
        ..EditingResult::default()
    })
}

pub fn invalid(reason: impl Into<String>) -> AgentError {
    AgentError::InvalidEdit {
        reason: reason.into(),
    }
}

pub fn track(project: &Project, track_id: Uuid) -> Result<TrackCaps, AgentError> {
    project
        .caps(track_id)
        .ok_or(AgentError::UnknownTrack { track_id })
}

fn parent_track(project: &Project, parent_id: Option<Uuid>) -> Result<Uuid, AgentError> {
    let Some(parent) = parent_id else {
        return Ok(Uuid::nil());
    };
    if !track(project, parent)?.can_have_parent() {
        return Err(invalid("The parent must be an ordinary track."));
    }
    Ok(parent)
}

fn group_tracks(project: &mut Project, ids: &[Uuid], name: &str) -> Result<Uuid, AgentError> {
    let Some(&first) = ids.first() else {
        return Err(invalid("Select at least one track to group."));
    };
    let parent = project.parent_of(first);
    for &id in ids {
        if !track(project, id)?.can_have_parent() || project.parent_of(id) != parent {
            return Err(invalid(
                "Only ordinary tracks with the same parent can be grouped.",
            ));
        }
    }
    let chosen: BTreeSet<_> = ids.iter().copied().collect();
    let order = project.tracks();
    let index = order.iter().position(|id| chosen.contains(id)).unwrap();
    project.graph_mut().begin_transaction();
    let folder = project.add_track(name.trim(), parent);
    for id in order.into_iter().filter(|id| chosen.contains(id)) {
        project.set_track_parent(id, folder);
    }
    project.move_track(folder, index as i64);
    project.graph_mut().commit_transaction();
    Ok(folder)
}

/// The mixer, the send controls and typed values all stop at the fader's top.
fn check_gain(gain: f32) -> Result<(), AgentError> {
    let top = fader_top_gain();
    if gain.is_finite() && (0.0..=top).contains(&gain) {
        Ok(())
    } else {
        Err(invalid(format!(
            "Gain must be a linear multiplier from 0 to {top:.4} (+{FADER_TOP_DB:.0} dB, the \
             fader's top)."
        )))
    }
}

/// Refuses a track control an envelope drives now, as the mixer and the headers do: the engine
/// would take the envelope's value back.
fn check_not_automated(
    project: &Project,
    track_id: Uuid,
    auto_key: &str,
) -> Result<(), AgentError> {
    if project.is_automation_reading_now(track_id, auto_key) {
        Err(invalid(
            "An automation lane in Read mode drives this control. Edit its envelope or change \
             its mode first.",
        ))
    } else {
        Ok(())
    }
}

fn check_pan(pan: f32) -> Result<(), AgentError> {
    if (-1.0..=1.0).contains(&pan) {
        Ok(())
    } else {
        Err(invalid("Pan must be between -1 and 1."))
    }
}

fn send_channels(mapping: Option<ChannelMapping>) -> Result<SendChannels, AgentError> {
    let Some(mapping) = mapping else {
        return Ok(SendChannels::default());
    };
    let max = zonus_model::timeline::MAX_TRACK_CHANNELS;
    if !(0..max).contains(&mapping.source_first)
        || !(0..=max - mapping.source_first).contains(&mapping.source_count)
        || mapping.destination_first < 0
    {
        return Err(invalid("The send channel mapping is out of range."));
    }
    Ok(SendChannels {
        src_first: mapping.source_first,
        src_count: mapping.source_count,
        dst_first: mapping.destination_first,
    })
}

fn send_index(
    project: &Project,
    track_id: Uuid,
    destination: &SendDestination,
    channels: SendChannels,
) -> Result<i32, AgentError> {
    track(project, track_id)?;
    let index = match destination {
        SendDestination::Track { track_id: target } => {
            // A destination can be missing in a legacy project. Its send remains removable.
            project.track_send_index(track_id, *target, channels)
        }
        SendDestination::Hardware { bus } => project
            .hw_sends(track_id)
            .iter()
            .position(|send| {
                send.bus == *bus
                    && (send.src_first, send.src_count, send.dst_first)
                        == (channels.src_first, channels.src_count, channels.dst_first)
            })
            .and_then(|index| i32::try_from(index).ok()),
    };
    index.ok_or_else(|| invalid("No send matches the destination and channel mapping."))
}

fn tap_index(tap: SendTap) -> i32 {
    match tap {
        SendTap::PostFader => 0,
        SendTap::PreFader => 1,
        SendTap::PreFx => 2,
    }
}

pub fn editable_device(project: &Project, device_id: Uuid) -> Result<Uuid, AgentError> {
    let owner = project
        .track_of_device(device_id)
        .ok_or(AgentError::UnknownDevice { device_id })?;
    if project.is_device_edit_locked(device_id) {
        return Err(AgentError::EditLocked { id: device_id });
    }
    Ok(owner)
}

pub fn editable_clip(project: &Project, clip_id: Uuid) -> Result<Span, AgentError> {
    for track in project.tracks() {
        if let Some(span) = spans(project, track)
            .into_iter()
            .find(|span| span.id == clip_id)
        {
            if project.is_track_edit_locked(track) {
                return Err(AgentError::EditLocked { id: clip_id });
            }
            return Ok(span);
        }
    }
    Err(AgentError::UnknownClip { clip_id })
}

fn run_clip_verb(project: &mut Project, span: Span, command: crate::commands::CommandId) {
    let mut target = ViewState::default();
    target.select_clip(span.id);
    clip_menu::perform_on_selection(project, &target, command);
}

pub fn sample_position(project: &Project, seconds: f64) -> Result<i64, AgentError> {
    let time = project.time_conv();
    if seconds.is_finite() && seconds >= 0.0 && seconds * time.rate() < i64::MAX as f64 {
        Ok(time.to_samples(seconds))
    } else {
        Err(invalid(
            "Time must be a finite nonnegative project position.",
        ))
    }
}

fn clip_tick(project: &Project, sample: i64) -> i64 {
    let tempo = project.tempo_map();
    tick_for_sample(sample, project.time_conv().rate(), |seconds| {
        tempo.time_to_beat(seconds)
    })
}

fn set_clip_fades(
    project: &mut Project,
    span: Span,
    fade_in: i64,
    fade_out: i64,
) -> Result<(), AgentError> {
    if fade_in.saturating_add(fade_out) > span.end - span.start {
        return Err(invalid("The fades must fit within the clip."));
    }
    let id = span.id;
    match span.kind {
        ClipKind::Midi => {
            let fade_in_ticks =
                clip_tick(project, span.start + fade_in) - clip_tick(project, span.start);
            let fade_out_ticks =
                clip_tick(project, span.end) - clip_tick(project, span.end - fade_out);
            project.set_midi_clip_fades(id, fade_in_ticks, fade_out_ticks);
        }
        ClipKind::Audio | ClipKind::Comp => {
            project.graph_mut().begin_transaction();
            let curve = FadeCurve::default() as i32;
            if span.kind == ClipKind::Audio {
                project.set_clip_fade_in(id, fade_in, curve);
                project.set_clip_fade_out(id, fade_out, curve);
            } else {
                project.set_comp_fade(id, fade_in, curve, true);
                project.set_comp_fade(id, fade_out, curve, false);
            }
            project.graph_mut().commit_transaction();
        }
    }
    Ok(())
}

fn valid_tick_span(start: i64, length: i64) -> bool {
    start >= 0 && length > 0 && start.checked_add(length).is_some()
}

fn midi_notes(notes: &[MidiNote]) -> Result<Vec<Note>, AgentError> {
    let mut list = Vec::with_capacity(notes.len());
    for note in notes {
        if !valid_tick_span(note.start_tick, note.length_ticks)
            || note.pitch > 127
            || !(1..=127).contains(&note.velocity)
            || !(1..=16).contains(&note.channel)
        {
            return Err(invalid(
                "A MIDI note has an invalid time, pitch, velocity or channel.",
            ));
        }
        list.push(Note {
            start_tick: note.start_tick,
            length_ticks: note.length_ticks,
            note_number: i32::from(note.pitch),
            velocity: i32::from(note.velocity),
            channel: i32::from(note.channel),
        });
    }
    list.sort_by_key(|note| note.start_tick);
    Ok(list)
}
