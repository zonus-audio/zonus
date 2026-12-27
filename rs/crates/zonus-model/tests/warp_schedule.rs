//! The warp as the streaming player plays it (`Project::warpScheduleFor`, which C++ exercises
//! through `Tests_ClipStretchRealtime`).

use zonus_box::{Uuid, Value, json};
use zonus_model::project::{ClipInput, Project};
use zonus_model::schema::key;
use zonus_model::warp_schedule::Point;

fn warped_clip(p: &mut Project, media_len: i64, markers: &[(i64, i64)]) -> Uuid {
    let t = p.add_track("T", Uuid::nil());
    let c = p.add_clip(
        t,
        &ClipInput {
            name: "c".into(),
            start: 0,
            length: media_len,
            gain: 1.0,
            ..ClipInput::default()
        },
        "/media/take.wav",
    );
    let media = p.graph().get_box(c).unwrap().get(key::MEDIA).to_text();
    p.note_media_length(&media, Some(media_len));
    let sr = p.sample_rate();
    let list: Vec<String> = markers
        .iter()
        .map(|(s, d)| {
            format!(
                r#"{{"srcSec": {}, "dstSec": {}}}"#,
                *s as f64 / sr,
                *d as f64 / sr
            )
        })
        .collect();
    let v: Value = json::parse_or_void(&format!("[{}]", list.join(",")));
    p.graph_mut().set(c, key::WARP_MARKERS, v);
    c
}

#[test]
fn an_unbent_clip_is_the_uniform_case() {
    let mut p = Project::new();
    let c = warped_clip(&mut p, 96000, &[(0, 0), (96000, 96000)]);
    let s = p.warp_schedule_for(c);
    assert!(
        !s.is_warped() && s.head_rate == 1.0 && s.tail_rate == 1.0,
        "{s:?}"
    );
    assert!(
        !p.warp_schedule_for(Uuid::new_v4()).is_warped(),
        "no box: the plain default"
    );
}

#[test]
fn a_bend_becomes_points_and_a_marker_past_the_media_is_dropped() {
    let mut p = Project::new();
    // The edge marker one sample past the media, as a rounded edge can land (comptest.zproj).
    let c = warped_clip(&mut p, 96000, &[(0, 0), (48000, 72000), (96001, 96001)]);
    let s = p.warp_schedule_for(c);
    assert_eq!(
        s.points,
        [
            Point { src: 0, dst: 0 },
            Point {
                src: 48000,
                dst: 72000
            }
        ],
        "{s:?}"
    );
    assert!(
        s.head_rate > 0.0 && s.tail_rate > 0.0 && s.tail_rate.is_finite(),
        "{s:?}"
    );
    assert_eq!(s.output_for_source(48000), 72000);
    assert_eq!(s.source_for_output(72000), 48000);
}
