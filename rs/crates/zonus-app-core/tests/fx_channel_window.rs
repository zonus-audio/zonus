//! A device's channel window on a wide track (C++ `ChannelChoices`' `deviceWindowChoices`,
//! `FxChainPanel::syncWindowBox`, the block's label): the choices, what the picker shows, and a
//! choice set in one undo step.

use crate::fx_fixture::project;
use zonus_app_core::fx_channel_window::{
    block_channels, choose, device_window_choices, picker, window_choice_label,
};
use zonus_box::Uuid;
use zonus_model::project::ALL_CHANNELS;

#[test]
fn a_wide_track_offers_the_whole_track_its_pairs_then_the_pairs_between() {
    assert!(device_window_choices(2).is_empty(), "no picker on two");
    let labels: Vec<String> = device_window_choices(5)
        .iter()
        .map(|c| window_choice_label(c, 5))
        .collect();
    assert_eq!(labels, ["All (1-5)", "1/2", "3/4", "2/3", "4/5"]);
}

#[test]
fn the_picker_shows_the_setting_and_what_runs_when_it_differs() {
    let mut p = project();
    let t = p.add_track("Wide", Uuid::nil());
    p.set_track_channels(t, 6);
    let d = p.add_effect(t, "compressor");
    assert!(picker(&p, d, 2, None).is_none(), "a stereo track has none");

    let shown = picker(&p, d, 6, Some(2)).expect("a picker on six");
    assert_eq!(
        shown.chosen,
        Some(1),
        "the first pair by default: {shown:?}"
    );
    assert_eq!(shown.text, "1/2");

    assert!(choose(&mut p, d, 6, 2), "3/4 chosen");
    assert_eq!(
        (p.effect_channel_offset(d), p.effect_channel_count(d)),
        (2, 0)
    );
    assert_eq!(block_channels(&p, d, 6, Some(2)).as_deref(), Some("3/4"));
    // The track narrowed under it: 3/4 is set, 1/2 is what runs on a track of three.
    let shown = picker(&p, d, 3, Some(2)).unwrap();
    assert_eq!((shown.chosen, shown.text.as_str()), (None, "3/4 (on 2/3)"));

    assert!(choose(&mut p, d, 6, 0), "All chosen");
    assert_eq!(p.effect_channel_count(d), ALL_CHANNELS);
    let shown = picker(&p, d, 6, Some(6)).unwrap();
    assert_eq!((shown.chosen, shown.text.as_str()), (Some(0), "All (1-6)"));
    // A device whose main port carries four runs on four.
    let shown = picker(&p, d, 6, Some(4)).unwrap();
    assert_eq!((shown.chosen, shown.text.as_str()), (None, "All (on 1-4)"));
    assert_eq!(block_channels(&p, d, 6, Some(4)).as_deref(), Some("1-4"));

    p.undo();
    assert_eq!(
        (p.effect_channel_offset(d), p.effect_channel_count(d)),
        (2, 0),
        "one undo step a choice"
    );
}

#[test]
fn the_panel_shows_the_picker_for_the_selected_block_and_labels_each_block() {
    use zonus_app_core::fx_chain_panel::{FxChainPanel, FxPress};
    let mut p = project();
    let t = p.add_track("Wide", Uuid::nil());
    let d = p.add_effect(t, "compressor");
    let mut panel = FxChainPanel::default();
    panel.set_registry(crate::fx_fixture::registry());
    panel.set_size(300, 400);
    panel.show(&p, t);
    let s = panel.scene(&p);
    assert_eq!(s.graph.blocks[0].channels, None, "a stereo track: no label");

    p.set_track_channels(t, 6);
    panel.show(&p, t);
    let b = panel.scene(&p).graph.blocks[0].bounds;
    let (x, y) = (b.x + 8, b.y + b.h / 2);
    panel.press(&mut p, x, y, FxPress::default());
    panel.release(&mut p, x, y, FxPress::default());
    let s = panel.scene(&p);
    assert_eq!(s.graph.blocks[0].channels.as_deref(), Some("1/2"));
    let w = s.strip.window.expect("the picker for the selected block");
    assert_eq!(w.labels[0], "All (1-6)");

    panel.choose_window(&mut p, 0);
    panel.set_run_widths([(d, 4)].into_iter().collect());
    let s = panel.scene(&p);
    assert_eq!(s.strip.window.unwrap().text, "All (on 1-4)");
    assert_eq!(s.graph.blocks[0].channels.as_deref(), Some("1-4"));
}
