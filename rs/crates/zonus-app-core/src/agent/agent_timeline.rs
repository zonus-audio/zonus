use zonus_agent_protocol::{
    AgentError, RenderRange, TimelineEdit, TimelineEditResult, TimelineMarker,
};
use zonus_model::project::Project;
use zonus_model::time::TimeConv;
use zonus_model::timeline::Marker;

pub fn edit_timeline(
    project: &mut Project,
    request: TimelineEdit,
) -> Result<TimelineEditResult, AgentError> {
    if project.graph().is_in_transaction() {
        return Err(AgentError::EditInProgress);
    }
    if project.root_box().is_none() {
        return Err(super::invalid("The project has no timeline"));
    }

    let time = project.time_conv();
    let (name, start, length) = match request {
        TimelineEdit::AddMarker { name, position } => {
            let start = sample_position(time, position).ok_or(AgentError::InvalidMarkerPosition)?;
            (name, start, 0)
        }
        TimelineEdit::AddRegion { name, start, end } => {
            let start = sample_position(time, start).ok_or(AgentError::InvalidRegionRange)?;
            let end = sample_position(time, end)
                .filter(|&end| end > start)
                .ok_or(AgentError::InvalidRegionRange)?;
            let length = end - start;
            let start_seconds = time.to_seconds(start);
            if time.span_length(start_seconds, time.span_seconds(start_seconds, length)) != length {
                return Err(AgentError::InvalidRegionRange);
            }
            (name, start, length)
        }
    };

    let index = project.add_marker(start, &name, 0, length);
    let marker = marker_description(time, &project.markers().markers()[index as usize]);
    Ok(if length == 0 {
        TimelineEditResult::AddMarker { marker }
    } else {
        TimelineEditResult::AddRegion { region: marker }
    })
}

fn sample_position(time: TimeConv, seconds: f64) -> Option<i64> {
    if !time.valid() || !time.rate().is_finite() || !seconds.is_finite() || seconds < 0.0 {
        return None;
    }
    let samples = time.to_samples(seconds);
    (samples < i64::MAX && time.to_samples(time.to_seconds(samples)) == samples).then_some(samples)
}

pub(super) fn marker_description(time: TimeConv, marker: &Marker) -> TimelineMarker {
    TimelineMarker {
        name: marker.name.clone(),
        start_seconds: time.to_seconds(marker.start),
        length_seconds: time.to_seconds(marker.length),
        colour_argb: marker.colour,
    }
}

/// Resolve the same stored region edges that the arrangement uses, in project samples.
pub(super) fn region_bounds(project: &Project, name: String) -> Result<(i64, i64), AgentError> {
    let list = project.markers();
    let mut matches = list
        .markers()
        .iter()
        .filter(|marker| marker.length > 0 && marker.name == name);
    let Some(marker) = matches.next() else {
        return Err(AgentError::RegionNotFound { name });
    };
    if matches.next().is_some() {
        return Err(AgentError::AmbiguousRegion { name });
    }
    let end = marker
        .start
        .checked_add(marker.length)
        .ok_or(AgentError::InvalidRegionRange)?;
    Ok((marker.start, end))
}

pub fn render_bounds(project: &Project, range: RenderRange) -> Result<(i64, i64), AgentError> {
    match range {
        RenderRange::Region(region) => region_bounds(project, region.region),
        RenderRange::Seconds(range) => {
            let time = project.time_conv();
            match (
                sample_position(time, range.start),
                sample_position(time, range.end),
            ) {
                (Some(start), Some(end)) if end > start => Ok((start, end)),
                _ => Err(AgentError::InvalidRenderRange),
            }
        }
    }
}
