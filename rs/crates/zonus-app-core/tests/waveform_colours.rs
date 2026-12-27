//! The waveform colours editor as data: what it shows for the project, a track and a clip, and
//! what its edits write -- a clip following its track, a track the project, the project nothing;
//! and the track menu's Waveform Colours submenu.

use zonus_app_core::header_menu::{self as hm, MenuOutcome};
use zonus_app_core::menu_rows::MenuRow;
use zonus_app_core::track_layout::TrackRows;
use zonus_app_core::view_state::ViewState;
use zonus_app_core::waveform_colours::{self as wc, ColoursEdit, ColoursTarget};
use zonus_box::Uuid;
use zonus_model::project::{ClipInput, ColourHues, ColourRange, HueBrightness, Project};

struct Fx {
    p: Project,
    track: Uuid,
    clip: Uuid,
}

fn fx() -> Fx {
    let mut p = Project::new();
    p.set_sample_rate(48000.0);
    p.ensure_master_track();
    let track = p.add_track("Bass", Uuid::nil());
    let clip = p.add_clip(
        track,
        &ClipInput {
            name: "riff".into(),
            start: 0,
            length: 48000,
            media: "clip_0.wav".into(),
            ..Default::default()
        },
        "/elsewhere/riff.wav",
    );
    Fx { p, track, clip }
}

#[test]
fn a_clip_follows_its_track_and_a_track_the_project_until_given_their_own() {
    let mut f = fx();
    f.p.graph_mut().clear_history();
    let clip = ColoursTarget::Clips(vec![f.clip]);
    let track = ColoursTarget::Tracks(vec![f.track]);
    let v = wc::view(&f.p, &clip);
    let (range, shown) = v.range.clone().expect("a clip has a range");
    assert_eq!(range.items[0], "Track's (Full)");
    assert_eq!(
        (range.selected, range.can_follow),
        (0, true),
        "following its track"
    );
    assert_eq!(shown, ColourRange::default());
    assert_eq!(v.hues.items[0], "Track's (Rainbow)");
    assert_eq!(v.hues.selected, 0);
    assert!(v.project_button);
    assert!(
        wc::view(&f.p, &ColoursTarget::Project).range.is_none(),
        "the project has no range"
    );

    // The track's range a preset: the clip, following, shows it.
    assert!(wc::apply(&mut f.p, &track, ColoursEdit::RangeChoice(2)));
    assert_eq!(f.p.track_colour_range(f.track).lo_hz, 30.0);
    let v = wc::view(&f.p, &clip);
    assert_eq!(
        v.range.as_ref().unwrap().0.items[0],
        "Track's (Low (bass, kick))"
    );
    assert_eq!(v.range.unwrap().1.hi_hz, 1000.0);

    // A dragged range of its own is no preset: shown as its value, last.
    let own = ColourRange {
        lo_hz: 50.0,
        hi_hz: 3000.0,
    };
    assert!(wc::apply(&mut f.p, &clip, ColoursEdit::Range(own)));
    let v = wc::view(&f.p, &clip);
    let (range, shown) = v.range.unwrap();
    assert_eq!(shown, own);
    assert_eq!(range.selected, range.items.len() - 1, "{range:?}");
    assert_eq!(range.items.last().unwrap(), "50 Hz - 3 kHz");
    // Back to following.
    assert!(wc::apply(&mut f.p, &clip, ColoursEdit::RangeChoice(0)));
    assert_eq!(f.p.clip_colour_range(f.clip), None);
    // A track cannot follow anything for its range.
    assert!(!wc::apply(&mut f.p, &track, ColoursEdit::RangeChoice(0)));

    // Hues: the project's, then the track's own; a swap trades the ends, brightness apart.
    let project = ColoursTarget::Project;
    assert!(wc::apply(
        &mut f.p,
        &project,
        ColoursEdit::Hues(30.0, 200.0)
    ));
    assert_eq!(
        wc::view(&f.p, &track).hues.items[0],
        "Project's (30° - 200°)"
    );
    assert!(wc::apply(&mut f.p, &track, ColoursEdit::Swap));
    assert_eq!(
        f.p.track_colour_hues(f.track),
        Some(ColourHues {
            low_hue: 200.0,
            high_hue: 30.0,
            brightness: HueBrightness::Even
        })
    );
    assert!(wc::apply(
        &mut f.p,
        &clip,
        ColoursEdit::Brightness(HueBrightness::Rising)
    ));
    let h = f.p.resolved_colour_hues(f.clip, f.track);
    assert_eq!(
        (h.low_hue, h.high_hue, h.brightness),
        (200.0, 30.0, HueBrightness::Rising)
    );
    assert!(wc::apply(&mut f.p, &clip, ColoursEdit::HuesChoice(0)));
    assert_eq!(f.p.clip_colour_hues(f.clip), None, "back to the track's");
    assert!(!f.p.graph().can_undo(), "view properties: no undo step");
}

#[test]
fn the_track_menu_offers_its_range_and_the_editors() {
    let mut f = fx();
    let rows = TrackRows::of(&f.p);
    let v = ViewState::default();
    let menu = hm::track_menu(&f.p, &v, &rows, f.track, &[]);
    let Some(MenuRow::Submenu { rows: sub, .. }) = menu
        .iter()
        .find(|r| matches!(r, MenuRow::Submenu { title, .. } if title == "Waveform Colours"))
    else {
        panic!("a Waveform Colours submenu");
    };
    let labels: Vec<String> = sub
        .iter()
        .map(|r| match r {
            MenuRow::Item { label, checked, .. } => {
                format!("{label}{}", if *checked == Some(true) { " *" } else { "" })
            }
            MenuRow::Header(h) => format!("[{h}]"),
            MenuRow::Separator => "-".into(),
            MenuRow::Submenu { title, .. } => format!("{title} >"),
        })
        .collect();
    assert_eq!(
        labels,
        [
            "[Frequency range]",
            "Full *",
            "Low (bass, kick)",
            "Mid (guitar, keys, voice)",
            "High (strings, cymbals)",
            "-",
            "Edit Colours...",
            "Project Colours...",
        ]
    );
    assert_eq!(
        hm::perform_track(&mut f.p, &v, &rows, f.track, hm::WAVE_RANGE + 1, &[]),
        MenuOutcome::Edited
    );
    assert_eq!(f.p.track_colour_range(f.track).hi_hz, 1000.0);
    assert_eq!(
        hm::perform_track(&mut f.p, &v, &rows, f.track, hm::WAVE_EDIT, &[]),
        MenuOutcome::Colours(ColoursTarget::Tracks(vec![f.track]))
    );
    assert_eq!(
        hm::perform_track(&mut f.p, &v, &rows, f.track, hm::WAVE_PROJECT, &[]),
        MenuOutcome::Colours(ColoursTarget::Project)
    );
}
