//! The insert section's geometry (the C++ `Tests_MixerInsertLayout`).

use zonus_app_core::mixer_insert_layout::*;

#[test]
fn slots_previews_and_drags() {
    assert_eq!(slot_height(DEFAULT_PREVIEW_HEIGHT, false), HEADER_HEIGHT);
    assert_eq!(slot_height(0, true), HEADER_HEIGHT);
    assert_eq!(slot_height(60, true), HEADER_HEIGHT + 60);
    assert_eq!(slot_height(-40, true), HEADER_HEIGHT);

    assert_eq!(preview_height_or(None), DEFAULT_PREVIEW_HEIGHT);
    assert_eq!(preview_height_or(Some(0)), 0, "shut STAYS shut");
    assert_eq!(
        (preview_height_or(Some(5000)), preview_height_or(Some(-20))),
        (MAX_PREVIEW_HEIGHT, MIN_PREVIEW_HEIGHT)
    );

    assert_eq!(
        (graph_height(DEFAULT_PREVIEW_HEIGHT), graph_height(120)),
        (DEFAULT_PREVIEW_HEIGHT, 120)
    );
    assert_eq!(
        (graph_height(MIN_GRAPH_HEIGHT - 1), graph_height(0)),
        (0, 0)
    );

    assert_eq!(
        (drag_preview_height(36, 20), drag_preview_height(36, -20)),
        (56, 16)
    );
    assert_eq!(drag_preview_height(36, -1000), MIN_PREVIEW_HEIGHT);
    assert_eq!(drag_preview_height(36, 10000), MAX_PREVIEW_HEIGHT);
    assert_eq!(drag_preview_height(MIN_PREVIEW_HEIGHT, 30), 30);
}

#[test]
fn the_column_is_the_tallest_strips_and_yields_to_the_fader() {
    assert_eq!(
        natural_column_height(4, false, &[40, 60]),
        4 * HEADER_HEIGHT
    );
    assert_eq!(natural_column_height(4, true, &[]), 4 * HEADER_HEIGHT);
    assert_eq!(
        natural_column_height(4, true, &[30, 50]),
        4 * HEADER_HEIGHT + 80
    );
    assert_eq!(
        natural_column_height(2, true, &[30, 30, 90, 90]),
        2 * HEADER_HEIGHT + 60
    );
    let (quiet, loud) = (
        natural_column_height(4, true, &[0, 0]),
        natural_column_height(4, true, &[120]),
    );
    assert_eq!((quiet.max(loud), loud - quiet), (loud, 120));

    let natural = natural_column_height(12, true, &[DEFAULT_PREVIEW_HEIGHT; 12]);
    assert_eq!(natural, 12 * (HEADER_HEIGHT + DEFAULT_PREVIEW_HEIGHT));
    assert_eq!(clamp_column_height(natural, 200), 200);
    assert_eq!(clamp_column_height(natural, natural + 100), natural);
    assert_eq!(clamp_column_height(natural, -50), 0);

    let four = [DEFAULT_PREVIEW_HEIGHT; 4];
    let cost = HEADER_HEIGHT + DEFAULT_PREVIEW_HEIGHT;
    assert_eq!(slots_that_fit(4 * cost, 4, true, &four), 4);
    assert_eq!(slots_that_fit(2 * cost, 4, true, &four), 2);
    assert_eq!(slots_that_fit(2 * cost + cost / 2, 4, true, &four), 2);
    assert_eq!(slots_that_fit(0, 4, true, &four), 0);
    assert_eq!(slots_that_fit(4 * cost, 12, false, &[]), 12);
}

#[test]
fn the_masters_band_matches_the_tracks() {
    let (routing, gap) = (20, 10);
    let mut cases = 0;
    for above in [0, 10, 20, 40, 60, 68, 86, 100, 128, 140] {
        for column in [0, 9, 18, 36, 72, 144] {
            for monitor in [16, 30, 44] {
                for loudness in [0, 26, 30] {
                    cases += 1;
                    let r = master_reserve(above, routing, column, gap, monitor, loudness);
                    let band = above + routing + column + gap;
                    let room = above + column;
                    let expected = if monitor <= room {
                        band
                    } else {
                        band + (monitor - room)
                    };
                    let keep_loud = loudness == 0 || monitor + loudness <= room;
                    let what = format!(
                        "above {above}, column {column}, monitor {monitor}, loudness {loudness}: {r:?}"
                    );
                    assert_eq!(r.total, expected, "{what}");
                    assert_eq!(r.loudness, keep_loud, "{what}");
                    assert!(
                        r.column >= 0 && r.column <= column && r.controls >= monitor,
                        "{what}"
                    );
                    assert!(above < monitor + loudness || r.column == column, "{what}");
                }
            }
        }
    }
    assert_eq!(cases, 540);
    let modern = master_reserve(40 + 20, 2 + 18, 72, 10, 30, 4 + 26);
    assert!(
        modern.column == 72 && modern.loudness && modern.total == 60 + 20 + 72 + 10,
        "{modern:?}"
    );
    let no_pan = master_reserve(20, 2 + 18, 72, 10, 30, 4 + 26);
    assert!(
        no_pan.column == 32 && no_pan.loudness && no_pan.total == 20 + 20 + 72 + 10,
        "{no_pan:?}"
    );
}
