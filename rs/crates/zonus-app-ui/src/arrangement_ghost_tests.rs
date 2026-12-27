//! Regression coverage for a populated drop target. Inspect the lanes widget's actual paint.
use crate::arrangement_strips::Lanes;
use crate::spectro_images::SpectroImages;
use zonus_app_core::arrangement::{ClipBox, ClipKind, LanesScene, Uuid, WaveDraw};
use zonus_app_core::waveform::Picture;
use zonus_ui::{ImageSource, Primitive, Rect, Size, Ui};

fn block(kind: ClipKind, x: f32) -> ClipBox {
    ClipBox {
        id: Uuid::nil(),
        x,
        y: 4.0,
        w: 80.0,
        h: 60.0,
        colour: 0xff456789,
        muted: false,
        name: String::new(),
        kind,
        selected: false,
        wave: None,
        notes: vec![],
        fades: (0.0, 0.0),
        fade_paths: Default::default(),
        gain_line: (0.0, 0.0),
        disclosure: None,
        loop_badge: None,
        badges: Default::default(),
        loop_edges: vec![],
        warp: None,
        comp: None,
        spectral_body: false,
        media_missing: false,
        opacity: 1.0,
    }
}

#[test]
fn overlapping_audio_and_midi_then_take_ghost_then_comp() {
    let mut ghost = block(ClipKind::Audio, 12.0);
    ghost.y = 1.0;
    ghost.h = 68.0;
    ghost.opacity = 0.6;
    ghost.spectral_body = true;
    ghost.wave = Some(WaveDraw {
        x: 14.0,
        y: 18.0,
        h: 48.0,
        wave: Default::default(),
        picture: Some((
            Picture {
                width: 1,
                height: 1,
                rgba: vec![240, 160, 80, 200],
            },
            (20.0, 20000.0),
        )),
    });
    let scene = LanesScene {
        // The core walks audio, comp results, then MIDI on each track.
        clips: vec![
            block(ClipKind::Audio, 10.0),
            block(ClipKind::Comp, 15.0),
            block(ClipKind::Midi, 18.0),
        ],
        track_ghost: Some(ghost),
        ..Default::default()
    };
    let now = std::time::Instant::now();
    let mut ui = Ui::new(now);
    ui.set_theme(crate::theme::zonus_theme());
    let win = ui.add_window(Lanes::default(), Size::new(140.0, 80.0), 1.0);
    let root = ui.root(win).unwrap();
    let images = SpectroImages::default().update(&mut ui, &scene);
    ui.with_widget::<Lanes, _>(root, |w, ctx| w.set_scene(ctx, scene, images));
    ui.frame(win, now);
    let items = ui.display_list(root).unwrap().items();
    let edge = |x, y, h| {
        items
            .iter()
            .rposition(|p| {
                matches!(p, Primitive::Rect { rect, border: Some(_), .. }
            if *rect == Rect::new(x, y, 80.0, h))
            })
            .unwrap()
    };
    let (audio, midi, ghost, comp) = (
        edge(10.0, 4.0, 60.0),
        edge(18.0, 4.0, 60.0),
        edge(12.0, 1.0, 68.0),
        edge(15.0, 4.0, 60.0),
    );
    assert!(
        audio < ghost && midi < ghost && ghost < comp,
        "paint indices: audio {audio}, MIDI {midi}, ghost {ghost}, comp {comp}"
    );
    let (index, image) = items
        .iter()
        .enumerate()
        .find_map(|(i, p)| match p {
            Primitive::Image { image, .. } => Some((i, *image)),
            _ => None,
        })
        .expect("the ghost's spectrogram image");
    assert!(index > midi && index < ghost);
    let Some(ImageSource::Raster(r)) = ui.image(image) else {
        panic!("registered spectrogram")
    };
    assert_eq!(r.pixels[3], 120, "source alpha 200 at 60 percent");
}

/// The ghost aimed at a folder is painted as the clip it is (C++ `drawClip` in the ghost's layer):
/// its spectrogram at its opacity from its own slot, its name, and the accent outline -- over the
/// folder, where a flat block of the track's colour was drawn until 2026-12-07.
#[test]
fn a_folder_ghost_is_painted_as_its_clip_with_its_name_and_outline() {
    use zonus_app_core::arrangement_folds::FoldDraw;
    let mut ghost = block(ClipKind::Audio, 20.0);
    ghost.y = 30.0;
    ghost.h = 40.0;
    ghost.opacity = 0.6;
    ghost.name = "Take B".into();
    ghost.spectral_body = true;
    ghost.wave = Some(WaveDraw {
        x: 22.0,
        y: 47.0,
        h: 21.0,
        wave: Default::default(),
        picture: Some((
            Picture {
                width: 1,
                height: 1,
                rgba: vec![10, 20, 30, 250],
            },
            (20.0, 20000.0),
        )),
    });
    let fold = FoldDraw {
        x: 0.0,
        y: 26.0,
        w: 140.0,
        h: 50.0,
        strip: (28.0, 44.0),
        aimed: true,
        ghost: Some(ghost),
        ghost_in_strip: true,
        ..Default::default()
    };
    let scene = LanesScene {
        folds: vec![fold],
        ..Default::default()
    };
    let now = std::time::Instant::now();
    let mut ui = Ui::new(now);
    ui.set_theme(crate::theme::zonus_theme());
    let win = ui.add_window(Lanes::default(), Size::new(140.0, 80.0), 1.0);
    let root = ui.root(win).unwrap();
    let images = SpectroImages::default().update(&mut ui, &scene);
    assert_eq!(
        images.keys().copied().collect::<Vec<_>>(),
        vec![(
            crate::spectro_images::fold_ghost_slot(&scene, 0),
            crate::spectro_images::OWN
        )],
        "the folder ghost's picture in its own slot"
    );
    ui.with_widget::<Lanes, _>(root, |w, ctx| w.set_scene(ctx, scene, images));
    ui.frame(win, now);
    let items = ui.display_list(root).unwrap().items();
    let image = items
        .iter()
        .find_map(|p| match p {
            Primitive::Image { image, .. } => Some(*image),
            _ => None,
        })
        .expect("the ghost's spectrogram drawn");
    let Some(ImageSource::Raster(r)) = ui.image(image) else {
        panic!("registered spectrogram")
    };
    assert_eq!(r.pixels[3], 150, "source alpha 250 at 60 percent");
    assert!(
        items.iter().any(|p| matches!(p, Primitive::Text { .. })),
        "its name drawn"
    );
    assert!(
        items.iter().any(
            |p| matches!(p, Primitive::Rect { rect, border: Some(_), .. }
            if *rect == Rect::new(20.0, 30.0, 80.0, 40.0))
        ),
        "outlined where it lands"
    );
}
