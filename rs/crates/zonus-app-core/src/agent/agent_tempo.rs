use zonus_agent_protocol::{
    AgentError, BeatRange, TempoRange, TempoRequest, TempoResponse, TempoTool, TempoTransition,
};
use zonus_box::Uuid;
use zonus_model::project::Project;
use zonus_model::schema::types;
use zonus_model::tempo_map::TempoMap;
use zonus_model::timeline::{TempoPoint, TimeSignature};
use zonus_model::typed_value;

use super::agent_timeline::region_bounds;
use crate::tempo_detect;

/// Apply a tempo verb with the same transaction and clip conformance as a timeline edit.
pub fn edit_tempo(
    project: &mut Project,
    request: TempoRequest,
) -> Result<TempoResponse, AgentError> {
    if project.graph().is_in_transaction() {
        return Err(AgentError::EditInProgress);
    }

    let revision = project.graph().sync_count();
    let map = project.tempo_map();
    let tool = match request {
        TempoRequest::AlignBars { position } => {
            let meter = project.meter_map();
            let beat = map.time_to_beat(position);
            if !position.is_finite()
                || position < 0.0
                || !beat.is_finite()
                || beat >= meter.bar_start_beat(i32::MAX - 1)
            {
                return Err(AgentError::InvalidTempoPosition);
            }
            tempo_detect::align_bars(project, position);
            TempoTool::AlignBars
        }
        TempoRequest::SetTempoPoint {
            position,
            bpm,
            transition,
        } => {
            let beat = point_beat(&map, position)?;
            validate_bpm(bpm)?;
            let point = TempoPoint {
                beat,
                bpm,
                ramp: transition == TempoTransition::Ramp,
            };
            let existing = points_at(&map, beat);
            if map.points()[existing.clone()] != [point] {
                let mut points = map.points().to_vec();
                points.splice(existing, [point]);
                project.set_tempo_points(points);
            }
            TempoTool::SetTempoPoint
        }
        TempoRequest::RemoveTempoPoint { position } => {
            let beat = point_beat(&map, position)?;
            let existing = points_at(&map, beat);
            if existing.is_empty() {
                return Err(AgentError::TempoPointNotFound);
            }
            if existing.start == 0 {
                return Err(AgentError::TempoAnchorFixed);
            }
            project.remove_tempo_points(&existing.map(|i| i as i32).collect::<Vec<_>>());
            TempoTool::RemoveTempoPoint
        }
        TempoRequest::SetMeter { bar, signature } => {
            let sig = meter_signature(&signature)
                .filter(|_| (0..i32::MAX).contains(&bar))
                .ok_or(AgentError::InvalidMeter)?;
            if !project
                .meter_map()
                .points()
                .iter()
                .any(|p| p.bar == bar && p.sig == sig)
            {
                project.add_meter_point(bar, sig);
            }
            TempoTool::SetMeter
        }
        TempoRequest::ScaleTempo { range, factor } => {
            let (start, end) = point_range(project, &map, range)?;
            if !factor.is_finite() || factor <= 0.0 {
                return Err(AgentError::InvalidTempoFactor);
            }
            if factor != 1.0 {
                let points = scale(&map.with_beat_offset(0.0), start, end, factor)?;
                project.set_tempo_points(points);
            }
            TempoTool::ScaleTempo
        }
        TempoRequest::Ritardando { range, to_bpm } => {
            let (start, end) = point_range(project, &map, range)?;
            validate_bpm(to_bpm)?;
            let map = map.with_beat_offset(0.0);
            let from_bpm = map.tempo_at(start);
            if to_bpm >= from_bpm {
                return Err(AgentError::InvalidTempoBpm);
            }
            let mut points = Vec::new();
            start_range(&mut points, &map, start, from_bpm);
            points.push(TempoPoint {
                beat: end,
                bpm: to_bpm,
                ramp: true,
            });
            // A jump at the end (an "a tempo") lies outside the range and stays after the ramp.
            points.extend(
                map.points()
                    .iter()
                    .copied()
                    .filter(|p| p.beat > end || (p.beat == end && !p.ramp)),
            );
            project.set_tempo_points(points);
            TempoTool::Ritardando
        }
        TempoRequest::FollowTempo { clip_id, on } => {
            require_audio_clip(project, clip_id)?;
            if project.is_clip_following_tempo(clip_id) != on {
                project
                    .set_clip_follow_tempo(clip_id, on)
                    .map_err(|reason| AgentError::FollowTempoUnavailable { clip_id, reason })?;
            }
            TempoTool::FollowTempo
        }
    };
    Ok(TempoResponse {
        tool,
        changed: project.graph().sync_count() != revision,
    })
}

pub fn require_audio_clip(project: &Project, clip_id: Uuid) -> Result<(), AgentError> {
    match project.graph().get_box(clip_id).map(|b| b.box_type()) {
        Some(types::AUDIO_CLIP) if project.track_of_clip(clip_id).is_some() => Ok(()),
        Some(types::MIDI_CLIP) => Err(AgentError::AudioClipRequired { clip_id }),
        _ => Err(AgentError::UnknownClip { clip_id }),
    }
}

/// The signature as typed at the ruler, each component limited to what the tool promises.
fn meter_signature(signature: &str) -> Option<TimeSignature> {
    typed_value::time_signature(signature)
        .filter(|sig| [sig.numerator, sig.denominator].iter().all(|n| *n <= 64))
}

fn points_at(map: &TempoMap, beat: f64) -> std::ops::Range<usize> {
    let points = map.points();
    points.partition_point(|p| p.beat < beat)..points.partition_point(|p| p.beat <= beat)
}

fn validate_bpm(bpm: f64) -> Result<(), AgentError> {
    if (1.0..=1000.0).contains(&bpm) {
        Ok(())
    } else {
        Err(AgentError::InvalidTempoBpm)
    }
}

fn point_beat(map: &TempoMap, position: f64) -> Result<f64, AgentError> {
    // Positions echoed by describe_project keep the original point even if subtracting the
    // offset introduces rounding error.
    let beat = map
        .points()
        .iter()
        .find(|p| map.grid_beat_for_point_beat(p.beat) == position)
        .map_or_else(|| map.point_beat_for_grid_beat(position), |p| p.beat);
    if !beat.is_finite() || beat < map.points()[0].beat || beat >= f64::from(i32::MAX) {
        return Err(AgentError::InvalidTempoPosition);
    }
    Ok(beat)
}

fn point_range(
    project: &Project,
    map: &TempoMap,
    range: TempoRange,
) -> Result<(f64, f64), AgentError> {
    let BeatRange { start, end } = match range {
        TempoRange::Beats(range) => range,
        TempoRange::Region(region) => {
            let (start, end) = region_bounds(project, region.region)?;
            let time = project.time_conv();
            BeatRange {
                start: map.time_to_beat(time.to_seconds(start)),
                end: map.time_to_beat(time.to_seconds(end)),
            }
        }
    };
    let invalid = |_| AgentError::InvalidTempoRange;
    let start = point_beat(map, start).map_err(invalid)?;
    let end = point_beat(map, end).map_err(invalid)?;
    if end <= start {
        return Err(AgentError::InvalidTempoRange);
    }
    Ok((start, end))
}

/// End a ramp at the boundary, then jump to the tempo on its other side when necessary.
fn boundary(points: &mut Vec<TempoPoint>, beat: f64, ramp_from: Option<f64>, bpm: f64) {
    if let Some(incoming) = ramp_from.filter(|incoming| *incoming != bpm) {
        points.push(TempoPoint {
            beat,
            bpm: incoming,
            ramp: true,
        });
        points.push(TempoPoint {
            beat,
            bpm,
            ramp: false,
        });
    } else {
        points.push(TempoPoint {
            beat,
            bpm,
            ramp: ramp_from.is_some(),
        });
    }
}

/// Where a ramp reaches the boundary from the left (the first point at that beat can be
/// followed by a jump at the same beat).
fn incoming_ramp(map: &TempoMap, beat: f64) -> Option<f64> {
    let points = map.points();
    let next = points.partition_point(|p| p.beat < beat);
    let point = points.get(next).filter(|p| next > 0 && p.ramp)?;
    Some(if point.beat == beat {
        point.bpm
    } else {
        map.tempo_at(beat)
    })
}

fn start_range(points: &mut Vec<TempoPoint>, map: &TempoMap, start: f64, bpm: f64) {
    points.extend(map.points().iter().copied().take_while(|p| p.beat < start));
    if points.is_empty() {
        points.push(TempoPoint {
            bpm,
            ..map.points()[0]
        });
    } else {
        boundary(points, start, incoming_ramp(map, start), bpm);
    }
}

fn scale(map: &TempoMap, start: f64, end: f64, factor: f64) -> Result<Vec<TempoPoint>, AgentError> {
    let start_bpm = map.tempo_at(start) * factor;
    validate_bpm(start_bpm)?;
    let mut points = Vec::new();
    start_range(&mut points, map, start, start_bpm);
    for mut point in map
        .points()
        .iter()
        .copied()
        .filter(|p| start < p.beat && p.beat < end)
    {
        point.bpm *= factor;
        validate_bpm(point.bpm)?;
        points.push(point);
    }
    let incoming = incoming_ramp(map, end).map(|bpm| bpm * factor);
    if let Some(bpm) = incoming {
        validate_bpm(bpm)?;
    }
    boundary(&mut points, end, incoming, map.tempo_at(end));
    points.extend(map.points().iter().copied().filter(|p| p.beat > end));
    Ok(points)
}
