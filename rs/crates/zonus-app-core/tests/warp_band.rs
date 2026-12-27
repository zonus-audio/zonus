//! A clip's warp band (C++ `drawWarpMarkers`, `warpMarkerAt`): where the band and each marker are,
//! the rates either side, which labels have room, and which marker a pointer grabs.

use zonus_app_core::warp_band::{self as wb, BandInput, RateTone};
use zonus_model::project::WarpMarker;

fn marker(dst: i64, automatic: bool) -> WarpMarker {
    WarpMarker {
        src: dst,
        dst,
        automatic,
        beat: -1.0,
    }
}

/// A clip 400 px wide at strip x 100, a sample a pixel / 100 (a window of 40000 samples).
fn band(markers: &[WarpMarker], show_generated: bool) -> Option<wb::WarpBand> {
    let rate = |i: i32| if i < 0 { 1.0 } else { 1.5 };
    let x_of = |rel: i64| 100.0 + rel as f32 / 100.0;
    wb::band(&BandInput {
        rect: (100.0, 20.0, 400.0, 80.0),
        offset: 0,
        length: 40_000,
        markers,
        rate: &rate,
        x_of: &x_of,
        show_generated,
        dragging: Some(0),
    })
}

#[test]
fn a_clip_without_markers_has_no_band_and_hidden_generated_ones_none_either() {
    assert_eq!(band(&[], true), None);
    assert_eq!(
        band(&[marker(10_000, true)], false),
        None,
        "only generated ones, hidden"
    );
    assert!(
        band(&[marker(10_000, true)], true).is_some(),
        "shown when asked"
    );
}

#[test]
fn the_band_sits_under_the_name_and_each_marker_where_its_output_is() {
    let b = band(&[marker(10_000, false), marker(30_000, false)], false).unwrap();
    assert_eq!((b.x, b.y, b.w, b.h), (102.0, 37.0, 396.0, 11.0));
    let xs: Vec<f32> = b.marks.iter().map(|m| m.x).collect();
    assert_eq!(xs, [200.0, 400.0]);
    assert!(b.marks[0].active && !b.marks[1].active, "the dragged one");
    assert_eq!((b.marks[0].rate_in, b.marks[0].rate_out), (1.0, 1.5));
    // Room past the diamond to the next marker; the head written at the left edge.
    let l = b.marks[0].label.as_ref().expect("room for the rate");
    assert_eq!((l.x, l.width), (207.0, 46.0));
    assert_eq!(b.head.as_ref().map(|h| h.x), Some(105.0));
    // Off the window: not drawn.
    let off = band(&[marker(50_000, false)], false).unwrap();
    assert!(off.marks.is_empty());
}

#[test]
fn a_pointer_grabs_the_nearest_hand_placed_marker_never_a_generated_one() {
    let b = band(&[marker(10_000, false), marker(10_300, true)], true).unwrap();
    assert_eq!(wb::marker_at(&b, 203.0), Some(0));
    assert_eq!(wb::marker_at(&b, 210.0), None, "past the grab");
    let only_generated = band(&[marker(10_000, true)], true).unwrap();
    assert_eq!(wb::marker_at(&only_generated, 200.0), None);
    assert_eq!(wb::tone(1.0), RateTone::Unchanged);
    assert_eq!(
        (wb::tone(1.5), wb::tone(0.5)),
        (RateTone::Slower, RateTone::Faster)
    );
    assert_eq!(wb::rate_text(1.256), "1.26x");
}

#[test]
fn an_unwarped_clip_has_an_empty_frame_where_its_band_would_be() {
    let f = wb::frame((10.0, 20.0, 100.0, 60.0));
    assert_eq!((f.x, f.y, f.w, f.h), (12.0, 37.0, 96.0, wb::BAND_HEIGHT));
    assert!(f.marks.is_empty() && f.head.is_none());
    assert_eq!(wb::marker_at(&f, 50.0), None);
}
