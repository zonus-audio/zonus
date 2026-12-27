//! What the Edit menu, the keys and the clip menu do to the clip selection (the C++
//! `ArrangementViewCommands`): delete, duplicate, split at the playhead, cut, copy, paste, select
//! all. Audio clips, comp results and MIDI clips share one selection but not one set of model verbs,
//! so each command sends each kind to its own; each command is ONE undo step, the mixed selection
//! included (C++ took two for a selection holding MIDI clips).
//!
//! Not yet: glue (it renders audio into new media), explode to tracks, convert to comp, quantize.

use zonus_box::Uuid;
use zonus_model::project::{Clipping, Project};
use zonus_model::schema::types;
use zonus_model::timeline_mapping::tick_for_sample;

use crate::clip_hit::spans;
use crate::view_state::ViewState;

/// Whether `id` is a MIDI clip's box.
pub fn is_midi(project: &Project, id: Uuid) -> bool {
    project
        .graph()
        .get_box(id)
        .is_some_and(|b| b.box_type() == types::MIDI_CLIP)
}

/// The selected clips split by kind: audio, MIDI.
fn selected_by_kind(project: &Project, view: &ViewState) -> (Vec<Uuid>, Vec<Uuid>) {
    view.selected_clips()
        .iter()
        .copied()
        .partition(|&id| !is_midi(project, id))
}

/// Runs `f` as one undo step.
fn one_step<R>(project: &mut Project, f: impl FnOnce(&mut Project) -> R) -> R {
    project.graph_mut().begin_transaction();
    let r = f(project);
    project.graph_mut().commit_transaction();
    r
}

/// Delete (⌫): the whole selection; `ripple` closes the gaps (0 off, 1 per track, 2 every track).
pub fn delete_selection(project: &mut Project, view: &mut ViewState, ripple: i32) -> bool {
    let (audio, midi) = selected_by_kind(project, view);
    let comps = view.selected_comps().to_vec();
    if audio.is_empty() && midi.is_empty() && comps.is_empty() {
        return false;
    }
    one_step(project, |p| {
        if !midi.is_empty() {
            p.remove_midi_clips(&midi, ripple);
        }
        p.remove_selection(&audio, &comps, ripple);
    });
    view.clear_clip_selection();
    view.clear_comp_selection();
    true
}

/// Duplicate (⌘D): every item copied back to back after itself; the copies become the selection.
pub fn duplicate_selection(project: &mut Project, view: &mut ViewState) -> bool {
    let (audio, midi) = selected_by_kind(project, view);
    let comps = view.selected_comps().to_vec();
    if audio.is_empty() && midi.is_empty() && comps.is_empty() {
        return false;
    }
    let (mut clips, comps) = one_step(project, |p| {
        let midi_copies = if midi.is_empty() {
            Vec::new()
        } else {
            p.duplicate_midi_clips(&midi)
        };
        let (mut clips, comps) = p.duplicate_selection(&audio, &comps);
        clips.extend(midi_copies);
        (clips, comps)
    });
    clips.retain(|id| !id.is_nil());
    view.set_selection(clips, comps);
    true
}

/// Split (⌘E) at `playhead`: the selected MIDI clips it is inside, and the selected audio clips it
/// crosses -- else the audio clip under it on the selected track, else a comp result the same
/// way. What stays selected after an audio or comp cut follows `mode` (0 the left halves, 1 the
/// right, 2 both, 3 none); a MIDI-only cut adds its right halves.
pub fn split_at(project: &mut Project, view: &mut ViewState, playhead: i64, mode: i32) -> bool {
    let rate = project.time_conv().rate();
    let tempo = project.tempo_map();
    let tick = tick_for_sample(playhead, rate, |s| tempo.time_to_beat(s));
    let (audio_sel, midi_sel) = selected_by_kind(project, view);
    let crosses = |s: &crate::clip_hit::Span| playhead > s.start && playhead < s.end;
    let all: Vec<_> = project
        .tracks()
        .iter()
        .map(|t| (*t, spans(project, *t)))
        .collect();
    let mut targets: Vec<Uuid> = all
        .iter()
        .flat_map(|(_, ss)| ss.iter())
        .filter(|s| audio_sel.contains(&s.id) && crosses(s))
        .map(|s| s.id)
        .collect();
    let selected_track = view.selected_track();
    if targets.is_empty() {
        targets.extend(
            all.iter()
                .filter(|(t, _)| Some(*t) == selected_track)
                .flat_map(|(_, ss)| ss.iter())
                .find(|s| s.kind == crate::arrangement::ClipKind::Audio && crosses(s))
                .map(|s| s.id),
        );
    }
    let (mut lefts, mut rights, mut midi_rights) = (Vec::new(), Vec::new(), Vec::new());
    let mut comp_split = false;
    one_step(project, |p| {
        // MIDI clips are cut at a musical position; the model skips those the tick is not in.
        if !midi_sel.is_empty() {
            midi_rights = p.split_midi_clips(&midi_sel, tick);
        }
        for id in &targets {
            let right = p.split_clip(*id, playhead);
            if !right.is_nil() {
                lefts.push(*id);
                rights.push(right);
            }
        }
        if lefts.is_empty() {
            // No clip to cut: a comp result, selected or under the playhead on the selected track.
            let comps = view.selected_comps().to_vec();
            let in_comp = |s: &crate::clip_hit::Span| {
                s.kind == crate::arrangement::ClipKind::Comp && crosses(s)
            };
            let mut cuts: Vec<Uuid> = all
                .iter()
                .flat_map(|(_, ss)| ss.iter())
                .filter(|s| comps.contains(&s.id) && in_comp(s))
                .map(|s| s.id)
                .collect();
            if cuts.is_empty() {
                cuts.extend(
                    all.iter()
                        .filter(|(t, _)| Some(*t) == selected_track)
                        .flat_map(|(_, ss)| ss.iter())
                        .find(|s| in_comp(s))
                        .map(|s| s.id),
                );
            }
            for cg in cuts {
                let right = p.split_comp(cg, playhead);
                if !right.is_nil() {
                    lefts.push(cg);
                    rights.push(right);
                    comp_split = true;
                }
            }
        }
    });
    if lefts.is_empty() {
        // Only MIDI clips were cut: their right halves join the selection.
        if midi_rights.is_empty() {
            return false;
        }
        for id in midi_rights {
            view.add_clip_to_selection(id);
        }
        return true;
    }
    let mut keep = Vec::new();
    if mode == 0 || mode == 2 {
        keep.extend(lefts);
    }
    if mode == 1 || mode == 2 {
        keep.extend(rights);
    }
    if comp_split {
        view.set_selection(Vec::new(), keep);
    } else {
        view.set_selection(keep, Vec::new());
    }
    true
}

/// Glue's MIDI half: the selected MIDI clips on the first one's track consolidated as they play
/// (`Project::glue_midi_clips`), one undo step. The glued clip; nil with fewer than two there.
pub fn glue_midi_selection(project: &mut Project, view: &ViewState) -> Uuid {
    let (_, midi) = selected_by_kind(project, view);
    let Some(&first) = midi.first() else {
        return Uuid::nil();
    };
    let track = project.track_of_midi_clip(first);
    if track.is_nil() {
        return Uuid::nil();
    }
    project.glue_midi_clips(track, &midi)
}

/// Copy (⌘C): the selected clips, placed by rows of the lanes on screen (`order`).
pub fn copy(project: &Project, view: &ViewState, order: &[usize]) -> Option<Vec<Clipping>> {
    let sel = view.selected_clips();
    (!sel.is_empty()).then(|| project.snapshot_clips(sel, order))
}

/// Cut (⌘X): copied, then deleted in one undo step.
pub fn cut(
    project: &mut Project,
    view: &mut ViewState,
    order: &[usize],
    ripple: i32,
) -> Option<Vec<Clipping>> {
    let copied = copy(project, view, order)?;
    let (audio, midi) = selected_by_kind(project, view);
    one_step(project, |p| {
        if !midi.is_empty() {
            p.remove_midi_clips(&midi, ripple);
        }
        p.remove_clips(&audio, ripple);
    });
    view.clear_clip_selection();
    Some(copied)
}

/// Paste (⌘V): `clipboard` laid out from the playhead on the selected track (else the top lane
/// that takes clips); the pasted clips become the selection.
pub fn paste(
    project: &mut Project,
    view: &mut ViewState,
    clipboard: &[Clipping],
    playhead: i64,
    order: &[usize],
    ripple: i32,
) -> bool {
    if clipboard.is_empty() {
        return false;
    }
    let Some(anchor) = project.clip_target_index(view.selected_track(), order) else {
        return false;
    };
    let made = project.paste_clips(anchor, playhead, clipboard, ripple, order);
    if made.is_empty() {
        return false;
    }
    view.select_clips(made);
    true
}

/// Select All (⌘A): every clip of either kind and every comp result.
pub fn select_all(project: &Project, view: &mut ViewState) -> bool {
    let (mut clips, mut comps) = (Vec::new(), Vec::new());
    for t in project.tracks() {
        for s in spans(project, t) {
            if s.kind == crate::arrangement::ClipKind::Comp {
                comps.push(s.id);
            } else {
                clips.push(s.id);
            }
        }
    }
    if clips.is_empty() && comps.is_empty() {
        return false;
    }
    view.set_selection(clips, comps);
    true
}

/// A clip's gain back to 0 dB, of whichever kind it is (a double click on its gain line). One undo
/// step.
pub fn reset_gain(project: &mut Project, id: Uuid, kind: crate::arrangement::ClipKind) {
    use crate::arrangement::ClipKind;
    match kind {
        ClipKind::Audio => project.set_clip_gain(id, 1.0),
        ClipKind::Comp => project.set_comp_gain(id, 1.0),
        ClipKind::Midi => project.set_midi_clip_gain(id, 1.0),
    }
}

/// Which strip the keys act on: the one pressed last (C++ keyboard focus, which each strip takes on
/// a press).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyFocus {
    #[default]
    Lanes,
    Tempo,
    Markers,
    /// An envelope's band.
    Envelope(Uuid),
}

/// Delete as the focused strip takes it: its selected markers, tempo points or envelope points;
/// None when the focus is on the lanes (the clips' Delete) or nothing there is selected. Some(true)
/// when it deleted.
pub fn delete_in_strip(
    project: &mut Project,
    view: &mut ViewState,
    focus: KeyFocus,
) -> Option<bool> {
    match focus {
        KeyFocus::Lanes => None,
        KeyFocus::Markers => {
            let sel = view.selected_markers().to_vec();
            (!sel.is_empty()).then(|| {
                project.remove_markers(&sel);
                view.select_markers(Vec::new());
                true
            })
        }
        KeyFocus::Tempo => {
            let sel = view.selected_tempo_points().to_vec();
            (!sel.is_empty()).then(|| {
                project.remove_tempo_points(&sel);
                view.select_tempo_points(Vec::new());
                true
            })
        }
        KeyFocus::Envelope(lane) => {
            let sel = view.selected_automation_points().to_vec();
            (view.selected_automation_lane() == Some(lane) && !sel.is_empty()).then(|| {
                project.remove_automation_points(lane, &sel);
                view.clear_automation_point_selection();
                true
            })
        }
    }
}

/// Unpack Takes to Tracks on the one selected comp: its take rows copied onto new tracks. False
/// unless exactly one comp is selected and it has takes.
pub fn unpack_takes(project: &mut Project, view: &ViewState) -> bool {
    let [cg] = view.selected_comps() else {
        return false;
    };
    !project.unpack_takes_to_tracks(*cg).is_empty()
}

/// Convert to Comp: the selected audio clips made into the takes of one comp, which is then the
/// selection. False with no audio clip selected.
pub fn convert_to_comp(project: &mut Project, view: &mut ViewState) -> bool {
    let clips = view.selected_clips().to_vec();
    let cg = project.clips_to_comp(&clips);
    if cg.is_nil() {
        return false;
    }
    view.set_selection(Vec::new(), vec![cg]);
    true
}

/// The selected clips' and comps' starts snapped to the grid at the view's step (C++
/// `quantizeSelectedStarts`): one undo step; false with nothing selected.
pub fn quantize_starts(project: &mut Project, view: &ViewState) -> bool {
    let (clips, comps) = (
        view.selected_clips().to_vec(),
        view.selected_comps().to_vec(),
    );
    if clips.is_empty() && comps.is_empty() {
        return false;
    }
    project.quantize_starts(&clips, &comps, view.snap_step_at(0.0));
    true
}

/// Deselect All (⇧⌘A).
pub fn deselect_all(view: &mut ViewState) {
    view.clear_clip_selection();
    view.clear_comp_selection();
}

/// The loop switch on a clip clicked (C++ the `loopToggle` press): audio loops its window as it is
/// now (`Project::set_clip_looped`; C++ looped the source from the head on), MIDI its
/// window as it is now; one undo step. False for no such clip.
pub fn toggle_clip_loop(project: &mut Project, id: Uuid) -> bool {
    if is_midi(project, id) {
        let Some(c) = project.midi_clip(id) else {
            return false;
        };
        let unit = if c.loop_length_ticks > 0 {
            0
        } else {
            c.window_length_ticks
        };
        project.set_midi_clip_loop(id, unit);
        return true;
    }
    let Some(on) = project
        .graph()
        .get_box(id)
        .map(|b| b.get(zonus_model::schema::key::LOOP_ENABLED).to_bool())
    else {
        return false;
    };
    project.set_clip_looped(id, !on);
    true
}

/// Four bars of empty grid (C++ `MainComponent::addMidiClip`): a MIDI clip at sample `at` on
/// `track`, named after the track ("MIDI" for one with no name), and selected; one undo step. None
/// on a track that takes no clips.
pub fn add_midi_clip(
    project: &mut Project,
    view: &mut ViewState,
    track: Uuid,
    at: i64,
) -> Option<Uuid> {
    let rate = project.time_conv().rate();
    let tempo = project.tempo_map();
    let name = project.track_name(track);
    let mut clip = zonus_model::midi_clip::MidiClip::default();
    clip.name = if name.is_empty() { "MIDI".into() } else { name };
    clip.timeline_start_tick = tick_for_sample(at.max(0), rate, |s| tempo.time_to_beat(s));
    clip.window_length_ticks = 16 * i64::from(zonus_model::tempo_map::PPQN);
    let id = project.add_midi_clip_box(track, &clip);
    if id.is_nil() {
        return None;
    }
    view.select_clip(id);
    Some(id)
}

/// A right-click on an empty stretch of `track`'s lane (C++ `ArrangementView::showLaneMenu`): its
/// name, Freeze (not on the master), and a MIDI clip where it was clicked. The items are commands,
/// run on the track.
pub fn empty_lane_menu(project: &Project, track: Uuid) -> Vec<crate::menu_rows::MenuRow> {
    use crate::command_ids as cmd;
    use crate::menu_rows::{MenuRow, item_if};
    let frozen = project
        .track_box(track)
        .is_some_and(|b| b.get(zonus_model::schema::key::FROZEN).to_bool());
    let takes_clips = project.caps(track).is_some_and(|c| c.allows_clips());
    vec![
        MenuRow::Header(project.track_name(track)),
        item_if(
            cmd::FREEZE_SELECTED_TRACK.0,
            if frozen {
                "Unfreeze Track"
            } else {
                "Freeze Track"
            },
            !project.caps(track).is_some_and(|c| c.is_master()),
        ),
        item_if(
            cmd::ADD_MIDI_CLIP.0,
            "Add MIDI Clip Here    (\u{2318}: at playhead)",
            takes_clips,
        ),
    ]
}
