//! Time & Pitch on the selected clip (C++ `ArrangementView`'s `*OnSelection` verbs, the clip menu's
//! Time & Pitch submenu and the clip-value fields of `ArrangementViewRename`): Follow Project Tempo,
//! the clip's own tempo, Stretch to Length / Tempo, Transpose, Preserve Formants, warp markers at
//! the playhead, Reset Time & Pitch. The numbers are typed in a field over the clip's header, which
//! opens on what they are now, so the field also answers "what is it?" and a stray Return changes
//! nothing. Every verb is the model's; this decides which clip, and what a refusal says.

use zonus_box::Uuid;
use zonus_model::boxtime;
use zonus_model::project::Project;
use zonus_model::schema::{key, types};
use zonus_model::typed_value;

use crate::arrangement_naming::Kind;
use crate::commands::{self as cmd, CommandId};
use crate::menu_rows::{MenuRow, item_if, ticked_if};
use crate::view_state::ViewState;

/// What a Time & Pitch command came to.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// The project changed.
    Edited,
    /// A number to type, in a field over the clip's header.
    Field(Kind, Uuid),
    /// Nothing could be done, and why (an info alert: its title and text).
    Refused(&'static str, String),
    /// Nothing happened (no single clip selected).
    Nothing,
    /// A group edit in which some clips were done and some refused: the project changed, and the
    /// refusals (one line each, without repeats) are to be said.
    EditedRefused(&'static str, String),
}

/// THE selected audio clip: one clip and nothing else selected (C++ `singleSelectedClip`).
pub fn single_clip(project: &Project, view: &ViewState) -> Option<Uuid> {
    let [clip] = view.selected_clips() else {
        return None;
    };
    let audio = (project.graph().get_box(*clip)).is_some_and(|b| b.box_type() == types::AUDIO_CLIP);
    (audio && view.selected_comps().is_empty()).then_some(*clip)
}

/// The one selected comp, for Follow Tempo (C++ `singleCompSelected`).
fn single_comp(view: &ViewState) -> Option<Uuid> {
    match (view.selected_clips(), view.selected_comps()) {
        ([], [comp]) => Some(*comp),
        _ => None,
    }
}

/// Timeline position `at` in the clip's own frame: from its left edge, offset by its window (C++
/// `addWarpMarkerAtPlayhead`'s `inClip`). The model inverts the warp from there. A take in a comp
/// has its window from the comp's region, as the runtime take's start and offset are (C++ reads
/// them off the engine clip): its box's own start is not where it plays.
pub fn in_clip(project: &Project, clip: Uuid, at: i64) -> i64 {
    let tc = project.time_conv();
    if let Some(cg) = project.comp_of_take(clip)
        && let Some(region) = project.graph().get_box(cg).map(|b| boxtime::start(b, &tc))
        && let Some(w) = project.take_window(clip, region)
    {
        return at - w.start + w.offset;
    }
    (project.graph().get_box(clip))
        .map_or(0, |b| at - boxtime::start(b, &tc) + boxtime::offset(b, &tc))
}

/// Whether the timeline position `at` is over the clip's window.
fn over_clip(project: &Project, clip: Uuid, at: i64) -> bool {
    let tc = project.time_conv();
    (project.graph().get_box(clip)).is_some_and(|b| {
        let start = boxtime::start(b, &tc);
        at >= start && at < start + boxtime::length(b, &tc)
    })
}

/// The hand-placed marker within `tolerance` samples of timeline position `at`, as an index; the
/// tolerance is a few pixels converted at the view's zoom (C++ `warpMarkerNearTimeline`).
pub fn marker_near(project: &Project, clip: Uuid, at: i64, tolerance: i64) -> Option<i32> {
    if at < 0 {
        return None;
    }
    let i =
        project.hand_placed_warp_marker_near(clip, in_clip(project, clip, at), tolerance.max(1));
    (i >= 0).then_some(i)
}

/// What Add and Delete Warp Marker at Playhead need of the one selected clip: (the playhead is
/// over it, a hand-placed marker is under the playhead) -- C++ `playheadOverSelectedClip`,
/// `warpMarkerAtPlayhead`. Both false without a single selected audio clip.
pub fn playhead_facts(
    project: &Project,
    view: &ViewState,
    playhead: i64,
    tolerance: i64,
) -> (bool, bool) {
    single_clip(project, view).map_or((false, false), |clip| {
        (
            over_clip(project, clip, playhead),
            marker_near(project, clip, playhead, tolerance).is_some(),
        )
    })
}

fn is_comp_following(project: &Project, comp: Uuid) -> bool {
    (project.graph().get_box(comp)).is_some_and(|b| b.get(key::FOLLOW_TEMPO).to_bool())
}

/// Follow Tempo on comp `comp` turned over (C++ `toggleCompFollowTempo`): from the command on a
/// selected comp, and from the comp result's menu on the comp clicked.
pub fn toggle_comp_follow(project: &mut Project, comp: Uuid) -> Outcome {
    let on = !is_comp_following(project, comp);
    match project.set_comp_follow_tempo(comp, on) {
        Ok(()) => Outcome::Edited,
        Err(why) if why.is_empty() => {
            Outcome::Refused("Follow Tempo", "This comp cannot follow the tempo.".into())
        }
        Err(why) => Outcome::Refused("Follow Tempo", why),
    }
}

/// Whether comp `comp` follows the tempo: the comp result menu's tick.
pub fn comp_follows_tempo(project: &Project, comp: Uuid) -> bool {
    is_comp_following(project, comp)
}

/// The Time & Pitch items of the clip menu that reach every selected clip (C++ items 540, 544, 545
/// and 548, through `forEachMenuClip`). The keys and the menu bar stay on the one selected clip.
pub fn is_group_item(id: CommandId) -> bool {
    id == cmd::TOGGLE_FOLLOW_TEMPO
        || id == cmd::TOGGLE_CLIP_FORMANTS
        || id == cmd::RESET_CLIP_TIME_AND_PITCH
        || id == cmd::CLEAR_WARP_MARKERS
}

/// The clips a group item chosen in the menu of `clicked` reaches (C++ `forEachMenuClip`, kind
/// `sameAsClicked`): the selected audio clips when `clicked` is one of the selection, else only
/// `clicked`. Comps and MIDI clips are not among them.
pub fn menu_targets(project: &Project, view: &ViewState, clicked: Uuid) -> Vec<Uuid> {
    if !view.is_clip_selected(clicked) {
        return vec![clicked];
    }
    let midi = crate::clip_commands::is_midi(project, clicked);
    let sel: Vec<Uuid> = (view.selected_clips().iter().copied())
        .filter(|c| crate::clip_commands::is_midi(project, *c) == midi)
        .collect();
    if sel.len() <= 1 { vec![clicked] } else { sel }
}

/// Group item `id` chosen in the menu of the clip `clicked` (C++ `ArrangementView` items 540, 544,
/// 545, 548): on every clip `menu_targets` names, as ONE undo step when there are several. A clip
/// that refuses does not stop the others; Preserve Formants takes its new state from the clicked
/// clip. None for any other command.
pub fn perform_menu(
    id: CommandId,
    project: &mut Project,
    view: &ViewState,
    clicked: Uuid,
) -> Option<Outcome> {
    if !is_group_item(id) {
        return None;
    }
    project.graph().get_box(clicked)?;
    let clips = menu_targets(project, view, clicked);
    let want = !project.is_clip_preserving_formants(clicked);
    let group = clips.len() > 1;
    if group {
        project.graph_mut().begin_transaction();
    }
    let (mut edited, mut refused) = (false, Vec::<String>::new());
    for clip in clips {
        if id == cmd::TOGGLE_FOLLOW_TEMPO {
            let on = !project.is_clip_following_tempo(clip);
            match project.set_clip_follow_tempo(clip, on) {
                Ok(()) => edited = true,
                Err(why) if refused.contains(&why) => {}
                Err(why) => refused.push(why),
            }
            continue;
        }
        edited = true;
        if id == cmd::TOGGLE_CLIP_FORMANTS {
            project.set_clip_preserve_formants(clip, want);
        } else if id == cmd::RESET_CLIP_TIME_AND_PITCH {
            project.reset_clip_time_and_pitch(clip);
        } else {
            project.clear_warp_markers(clip);
        }
    }
    if group {
        project.graph_mut().commit_transaction();
    }
    let title = "Follow Project Tempo";
    Some(match (edited, refused.is_empty()) {
        (_, true) => Outcome::Edited,
        (true, false) => Outcome::EditedRefused(title, refused.join("\n")),
        (false, false) => Outcome::Refused(title, refused.join("\n")),
    })
}

/// Command `id` on the selection, at `playhead`; `tolerance`: how near a marker counts as under it,
/// in samples. None for any other command.
pub fn perform(
    id: CommandId,
    project: &mut Project,
    view: &ViewState,
    playhead: i64,
    tolerance: i64,
) -> Option<Outcome> {
    if id == cmd::TOGGLE_FOLLOW_TEMPO {
        // A clip, else a comp: both hold how many beats they cover.
        if let Some(clip) = single_clip(project, view) {
            let on = !project.is_clip_following_tempo(clip);
            return Some(match project.set_clip_follow_tempo(clip, on) {
                Ok(()) => Outcome::Edited,
                Err(why) => Outcome::Refused("Follow Project Tempo", why),
            });
        }
        let Some(comp) = single_comp(view) else {
            return Some(Outcome::Nothing);
        };
        return Some(toggle_comp_follow(project, comp));
    }
    let field = match id {
        cmd::SET_CLIP_TEMPO => Some(Kind::ClipTempo),
        cmd::TRANSPOSE_CLIP => Some(Kind::ClipTranspose),
        cmd::STRETCH_CLIP_TO_TEMPO => Some(Kind::ClipStretchTempo),
        cmd::STRETCH_CLIP_TO_LENGTH => Some(Kind::ClipStretchLength),
        cmd::ADD_WARP_MARKER
        | cmd::DELETE_WARP_MARKER
        | cmd::CLEAR_WARP_MARKERS
        | cmd::TOGGLE_CLIP_FORMANTS
        | cmd::RESET_CLIP_TIME_AND_PITCH => None,
        _ => return None,
    };
    let Some(clip) = single_clip(project, view) else {
        return Some(Outcome::Nothing);
    };
    if let Some(kind) = field {
        // A frozen track's clips cannot be edited: no field that would only be refused.
        if project.is_clip_edit_locked(clip) {
            return Some(Outcome::Nothing);
        }
        return Some(Outcome::Field(kind, clip));
    }
    Some(match id {
        cmd::ADD_WARP_MARKER => {
            if project.add_warp_marker_at_output(clip, in_clip(project, clip, playhead)) < 0 {
                Outcome::Refused(
                    "Add Warp Marker",
                    "There is already a marker here, or the playhead is past the end of this \
                     clip's audio."
                        .into(),
                )
            } else {
                Outcome::Edited
            }
        }
        cmd::DELETE_WARP_MARKER => match marker_near(project, clip, playhead, tolerance) {
            Some(i) => {
                project.remove_warp_marker(clip, i);
                Outcome::Edited
            }
            None => Outcome::Refused(
                "Delete Warp Marker",
                "There is no warp marker of your own under the playhead. Generated markers follow \
                 the tempo and cannot be deleted on their own; switch Follow Tempo off instead."
                    .into(),
            ),
        },
        cmd::CLEAR_WARP_MARKERS => {
            project.clear_warp_markers(clip);
            Outcome::Edited
        }
        cmd::TOGGLE_CLIP_FORMANTS => {
            let on = !project.is_clip_preserving_formants(clip);
            project.set_clip_preserve_formants(clip, on);
            Outcome::Edited
        }
        _ => {
            project.reset_clip_time_and_pitch(clip);
            Outcome::Edited
        }
    })
}

/// Add / Delete Warp Marker at Mouse Cursor (C++ `addWarpMarkerAtMouse`, `deleteWarpMarkerAtMouse`):
/// on the audio clip under the pointer (`clip`), at the timeline position under it (`at`); silent
/// when there is nothing to do, as C++ is. None for any other command.
pub fn at_mouse(
    id: CommandId,
    project: &mut Project,
    clip: Option<Uuid>,
    at: Option<i64>,
    tolerance: i64,
) -> Option<Outcome> {
    if id != cmd::ADD_WARP_MARKER_AT_MOUSE && id != cmd::DELETE_WARP_MARKER_AT_MOUSE {
        return None;
    }
    let (Some(clip), Some(at)) = (clip, at.filter(|a| *a >= 0)) else {
        return Some(Outcome::Nothing);
    };
    if project.can_warp_clip(clip).is_err() {
        return Some(Outcome::Nothing);
    }
    let edited = if id == cmd::ADD_WARP_MARKER_AT_MOUSE {
        project.add_warp_marker_at_output(clip, in_clip(project, clip, at)) >= 0
    } else {
        match marker_near(project, clip, at, tolerance) {
            Some(i) => {
                project.remove_warp_marker(clip, i);
                true
            }
            None => false,
        }
    };
    Some(if edited {
        Outcome::Edited
    } else {
        Outcome::Nothing
    })
}

/// What a clip-value field opens on: the number as it is now (`rate`: the transport's, for the
/// length in seconds).
pub fn field_text(project: &Project, kind: Kind, clip: Uuid, rate: f64) -> String {
    match kind {
        Kind::ClipTempo => {
            let own = project.clip_native_tempo(clip);
            typed_value::shown(if own > 0.0 { own } else { project.tempo() }, 2)
        }
        Kind::ClipTranspose => typed_value::shown(project.clip_transpose(clip), 2),
        Kind::ClipStretchTempo => typed_value::shown(project.tempo(), 2),
        Kind::ClipStretchLength => {
            let tc = project.time_conv();
            (project.graph().get_box(clip))
                .map(|b| typed_value::shown(boxtime::length(b, &tc) as f64 / rate.max(1.0), 3))
                .unwrap_or_default()
        }
        _ => String::new(),
    }
}

/// What the field says it is a number of, as C++ captions it.
pub fn field_caption(kind: Kind) -> &'static str {
    match kind {
        Kind::ClipTempo => "Clip BPM",
        Kind::ClipTranspose => "Semitones",
        Kind::ClipStretchTempo => "Stretch to BPM",
        _ => "Stretch to seconds",
    }
}

/// The number typed into a clip-value field, done. 0 is a legal tempo ("I do not know after all")
/// and a legal transpose (undoing one by typing); a stretch needs more than 0.
pub fn commit(project: &mut Project, kind: Kind, clip: Uuid, typed: &str, rate: f64) -> Outcome {
    let Some(v) = typed_value::number(typed) else {
        return Outcome::Nothing;
    };
    match kind {
        Kind::ClipTempo => project.set_clip_native_tempo(clip, v),
        Kind::ClipTranspose => project.set_clip_transpose(clip, v),
        Kind::ClipStretchTempo if v > 0.0 => {
            if let Err(why) = project.stretch_clip_to_tempo(clip, v) {
                return Outcome::Refused("Stretch to Tempo", why);
            }
        }
        Kind::ClipStretchLength if v > 0.0 => {
            project.stretch_clip_to_length(clip, (v * rate.max(1.0)).round() as i64)
        }
        _ => return Outcome::Nothing,
    }
    Outcome::Edited
}

/// The clip menu's Time & Pitch submenu for `clip` (C++ `ArrangementView` 540-550): every item a
/// command, its refusal in its label, and what the clip is doing now at the end.
pub fn menu(project: &Project, clip: Uuid, one: bool, playhead: i64, tolerance: i64) -> MenuRow {
    let refusal = project.can_stretch_clip(clip).err();
    let can = refusal.is_none();
    // The warp markers' own: a looped clip takes them (Rust only), a frozen one does not.
    let can_warp = project.can_warp_clip(clip).is_ok();
    let following = project.is_clip_following_tempo(clip);
    let ratio = project.clip_stretch_ratio(clip);
    let semis = project.clip_transpose(clip);
    let warped = project.is_clip_warped(clip);
    let touched = (ratio - 1.0).abs() > 1.0e-6 || semis.abs() > 1.0e-6 || warped;
    let tempo = project.clip_native_tempo(clip);
    let knows = tempo > 0.0;
    let warps = project.hand_placed_warp_marker_count(clip);
    let over = over_clip(project, clip, playhead);
    let under = marker_near(project, clip, playhead, tolerance).is_some();
    let mut rows = vec![
        ticked_if(
            cmd::TOGGLE_FOLLOW_TEMPO.0,
            &match &refusal {
                None => "Follow Project Tempo".to_string(),
                Some(why) => format!("Follow Project Tempo - {why}"),
            },
            following,
            can,
        ),
        item_if(
            cmd::SET_CLIP_TEMPO.0,
            &if knows {
                format!("Clip Tempo: {tempo:.2} BPM")
            } else {
                "Clip Tempo: not known".into()
            },
            can && one,
        ),
        item_if(
            cmd::STRETCH_CLIP_TO_LENGTH.0,
            "Stretch to Length",
            can && one,
        ),
        item_if(
            cmd::STRETCH_CLIP_TO_TEMPO.0,
            if knows {
                "Stretch to Tempo"
            } else {
                "Stretch to Tempo - set Clip Tempo first"
            },
            can && knows && one,
        ),
        MenuRow::Separator,
        item_if(cmd::TRANSPOSE_CLIP.0, "Transpose", can && one),
        ticked_if(
            cmd::TOGGLE_CLIP_FORMANTS.0,
            "Preserve Formants",
            project.is_clip_preserving_formants(clip),
            can,
        ),
        MenuRow::Separator,
        item_if(
            cmd::ADD_WARP_MARKER.0,
            if over {
                "Add Warp Marker at Playhead"
            } else {
                "Add Warp Marker - put the playhead over this clip first"
            },
            can_warp && over && one,
        ),
        item_if(
            cmd::DELETE_WARP_MARKER.0,
            "Delete Warp Marker at Playhead",
            can_warp && under && one,
        ),
        item_if(
            cmd::CLEAR_WARP_MARKERS.0,
            &if warps > 0 {
                format!("Clear Warp Markers ({warps})")
            } else {
                "Clear Warp Markers".into()
            },
            can_warp && warps > 0,
        ),
        MenuRow::Separator,
        item_if(
            cmd::RESET_CLIP_TIME_AND_PITCH.0,
            "Reset Time & Pitch",
            can && (touched || following),
        ),
    ];
    // What it is doing now, where a glance finds it: a clip can be stretched by a tempo map it
    // never asked to follow.
    if touched || following {
        let mut state = Vec::new();
        if (ratio - 1.0).abs() > 1.0e-6 {
            state.push(format!("Length x{ratio:.3}"));
        }
        if semis.abs() > 1.0e-6 {
            state.push(format!(
                "{}{semis:.2} st",
                if semis > 0.0 { "+" } else { "" }
            ));
        }
        if following {
            state.push("following tempo".into());
        }
        if warps >= 2 {
            state.push(format!("warped ({warps} markers)"));
        }
        rows.push(MenuRow::Separator);
        rows.push(MenuRow::Header(state.join(", ")));
    }
    MenuRow::Submenu {
        title: "Time & Pitch".into(),
        rows,
    }
}
