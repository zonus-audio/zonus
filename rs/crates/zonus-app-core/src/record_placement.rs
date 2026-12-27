//! A finished recording placed on its track (the C++ `MainComponent::handleStop` and
//! `finishMidiTake`): an audio take becomes a clip that starts at the record point, its head (the
//! count-in pre-roll and the latency) hidden and its length cut at the punch-out; a MIDI take
//! overdubs the MIDI clip already under it, or becomes a new one covering the record span (the loop
//! region when looping).
//!
//! What the transport said is read BEFORE it was stopped (`StopContext`): stopping moves the
//! playhead and may change the loop state.
//!
//! An audio take recorded while looping becomes takes, one per pass, all windows into the one
//! recording (dragging a take's edge past the loop boundary shows what was recorded there, not
//! silence); a recording that `record_target_comp` matches to a comp group (the Record-into-comp
//! setting) is appended to it as a take instead of becoming a clip. The newest take is made active.

use zonus_box::Uuid;
use zonus_engine::live_record::RecordedTake;
use zonus_engine::midi_take::{self, Bounds};
use zonus_engine::take_slicing::compute_take_ranges;
use zonus_model::project::{ClipInput, ImportedFile, Project, RecordedTakeSpec};
use zonus_model::timeline_mapping::tick_for_sample;

/// The transport as it was when the recording stopped, and the record-into-comp setting.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StopContext {
    /// The transport's rate: it places clips (C++ `timelineTickAt`).
    pub rate: f64,
    /// The loop region (start, length) when the transport was looping.
    pub looping: Option<(i64, i64)>,
    /// The punch-out when punch was on.
    pub punch_out: Option<i64>,
    /// `UiSettings::record_comp_mode`.
    pub comp_mode: i32,
    pub selected_comps: Vec<Uuid>,
}

/// Where an audio take belongs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AudioTarget {
    Clip,
    /// A comp group with a take per loop pass.
    LoopPasses {
        start: i64,
        length: i64,
    },
    /// Appended as a take to this comp group.
    AppendToComp(Uuid),
}

/// The visible length of an audio take whose media is `full` long: to the punch-out when it was
/// on, else everything after the head. Zero or less: stopped before the record point.
pub fn visible_length(take: &RecordedTake, full: i64) -> i64 {
    if take.visible_length > 0 {
        take.visible_length.min(full - take.source_offset)
    } else {
        full - take.source_offset
    }
}

pub fn audio_target(
    project: &Project,
    take: &RecordedTake,
    ctx: &StopContext,
    length: i64,
) -> AudioTarget {
    if let Some((start, len)) = ctx.looping.filter(|l| l.1 > 0) {
        return AudioTarget::LoopPasses { start, length: len };
    }
    let cg = project.record_target_comp(
        take.track,
        take.start_sample,
        length,
        ctx.comp_mode,
        &ctx.selected_comps,
    );
    if cg.is_nil() {
        AudioTarget::Clip
    } else {
        AudioTarget::AppendToComp(cg)
    }
}

/// What an audio take became.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placed {
    Clip(Uuid),
    /// `count` takes in comp group `comp`.
    Takes {
        comp: Uuid,
        count: usize,
    },
    /// Nothing of it was after the head (stopped before the record point).
    Nothing,
}

/// The lane after the last of comp group `cg`'s rows (C++ `getNumLanes`).
fn next_lane(project: &Project, cg: Uuid) -> i32 {
    project.take_row_count(cg)
}

/// The audio take placed from `media` (the recording, now in the project's media), as one undo
/// step: a clip, takes per loop pass, or a take appended to the comp group the setting picks.
pub fn place_audio(
    project: &mut Project,
    take: &RecordedTake,
    media: &ImportedFile,
    ctx: &StopContext,
) -> Placed {
    let full = media.length;
    let head = take.source_offset;
    let spec = |name: String, lane: i32, start: i64, offset: i64, length: i64| RecordedTakeSpec {
        name,
        media: media.media.clone(),
        source_file: String::new(),
        lane,
        start,
        offset,
        length,
        media_length: full,
    };
    project.graph_mut().begin_transaction();
    let placed = match audio_target(project, take, ctx, visible_length(take, full)) {
        AudioTarget::LoopPasses { start, length } => {
            // Slivers under 50 ms where the transport wrapped are dropped.
            let min_tail = (ctx.rate * 0.05) as i64;
            let ranges = compute_take_ranges((full - head).max(0), length, min_tail);
            let existing = project.record_target_comp(
                take.track,
                start,
                length,
                ctx.comp_mode,
                &ctx.selected_comps,
            );
            let cg = if existing.is_nil() {
                let cg = project.add_comp_group(take.track, start, length);
                project.set_comp_xfade(cg, (ctx.rate * 0.005) as i64);
                cg
            } else {
                project.grow_comp_region(existing, start, start + length);
                existing
            };
            let base = next_lane(project, cg);
            for (k, r) in ranges.iter().enumerate() {
                let lane = base + k as i32;
                let name = format!("Take {}", lane + 1);
                project.add_recorded_take(cg, &spec(name, lane, start, head + r.offset, r.length));
            }
            if ranges.is_empty() {
                Placed::Nothing
            } else {
                project.set_active_take(cg, base + ranges.len() as i32 - 1);
                Placed::Takes {
                    comp: cg,
                    count: ranges.len(),
                }
            }
        }
        _ if visible_length(take, full) <= 0 => Placed::Nothing,
        AudioTarget::AppendToComp(cg) => {
            let length = visible_length(take, full);
            project.grow_comp_region(cg, take.start_sample, take.start_sample + length);
            let lane = next_lane(project, cg);
            let name = format!("Take {}", lane + 1);
            project.add_recorded_take(cg, &spec(name, lane, take.start_sample, head, length));
            project.set_active_take(cg, lane);
            Placed::Takes { comp: cg, count: 1 }
        }
        AudioTarget::Clip => {
            let input = ClipInput {
                name: media.name.clone(),
                start: take.start_sample,
                offset: head,
                length: visible_length(take, full),
                gain: 1.0,
                source_rate: media.source_rate,
                media: media.media.clone(),
            };
            Placed::Clip(project.add_clip(take.track, &input, ""))
        }
    };
    project.graph_mut().commit_transaction();
    placed
}

/// A MIDI take: merged into the clip already under its span, else a new clip named after the
/// track. Nil when nothing was played.
pub fn place_midi_take(project: &mut Project, take: &RecordedTake, ctx: &StopContext) -> Uuid {
    let tempo = project.tempo_map();
    let rate = ctx.rate;
    let to_ticks = |s: i64| tick_for_sample(s.max(0), rate, |sec| tempo.time_to_beat(sec));
    let record_end = match ctx.punch_out {
        Some(p) => take.stop_sample.min(p),
        None => take.stop_sample,
    };
    let (loop_start, loop_end) = ctx.looping.map_or((0, 0), |(s, l)| (s, s + l));
    let bounds = Bounds {
        record_start: take.start_sample,
        record_end,
        loop_start,
        loop_end,
    };
    let built = midi_take::build(&take.midi_events, bounds, &to_ticks);
    if built.is_empty() {
        return Uuid::nil(); // armed, rolled, played nothing
    }
    // Looping, every pass played into the loop's bars: the clip belongs to the loop region.
    let (from, to) = if bounds.is_looping() {
        (loop_start, loop_end)
    } else {
        (take.start_sample, record_end)
    };
    let from_tick = to_ticks(from);
    let to_tick = (from_tick + 1).max(to_ticks(to));
    let existing = project.midi_clip_to_overdub(take.track, from_tick, to_tick);
    if let Some(mut clip) = (!existing.is_nil())
        .then(|| project.midi_clip(existing))
        .flatten()
    {
        midi_take::merge_into(&mut clip, &built);
        project.set_midi_clip_content(existing, &clip);
        return existing;
    }
    let name = format!("{} take", project.track_name(take.track));
    let clip = midi_take::make_clip(&built, from_tick, to_tick - from_tick, &name);
    project.add_midi_clip_box(take.track, &clip)
}
