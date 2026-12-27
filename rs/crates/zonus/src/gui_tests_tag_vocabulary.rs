//! The preset tag vocabulary comes from the device libraries themselves: the Presets tab's tag groups
//! and the Save Chain dialog's offer them with no built-in device on any track. Needs the device
//! bundle (skipped otherwise).

use super::*;
use zonus_app_core::preset_catalog::TagGroup;
use zonus_plugin_host::clap::ClapLibrary;

fn bundles() -> Option<Vec<PathBuf>> {
    let found = super::devices::bundle().map(|b| vec![b]);
    if found.is_none() {
        println!("SKIPPED: the device bundle is not built");
    }
    found
}

fn summary(groups: &[TagGroup]) -> Vec<(String, usize)> {
    groups
        .iter()
        .map(|g| (g.id.clone(), g.tags.len()))
        .collect()
}

/// What the Presets tab and the Save Chain dialog offer, the dialog opened from the FX panel's
/// Preset menu on a track with no device.
fn offered(f: &mut Fixture) -> (Vec<TagGroup>, Vec<TagGroup>) {
    f.command(commands::BROWSE_PRESETS);
    f.deliver();
    let tab = f.with(|a, h| {
        a.views[0]
            .1
            .browser
            .as_ref()
            .unwrap()
            .presets
            .tag_groups(h.ui())
    });
    if !f.app.model.layout.is_shown(zonus_app_core::dock_layout::FX) {
        f.command(commands::SHOW_FX_PANEL);
    }
    let empty = f
        .app
        .session
        .project
        .add_track("Empty", zonus_box::Uuid::nil());
    f.app.view.select_track(Some(empty));
    f.with(|a, h| a.refresh_arrangement(h.ui()));
    for _ in 0..3 {
        f.deliver();
    }
    f.h.click_on(Role::Button, Some("Preset"));
    f.deliver();
    f.h.click_on(Role::MenuItem, Some("Save Chain\u{2026}"));
    f.deliver();
    let dialog = f
        .app
        .fx
        .presets
        .dialog_window()
        .expect("the Save Chain dialog opened");
    let save = f.with(|a, h| a.fx.presets.dialog_tag_groups(h.ui()));
    f.h.set_window(dialog);
    (tab, save)
}

#[test]
fn the_tag_groups_show_with_no_device_on_any_track() {
    let Some(bundles) = bundles() else {
        return;
    };
    let mut f = Fixture::new();
    f.app
        .audio
        .use_device_bundles(&bundles)
        .expect("the bundles open");
    let from_library = ClapLibrary::open(&bundles[0]).unwrap().tag_vocabulary();
    assert!(!from_library.is_empty(), "the bundle has a vocabulary");
    let (tab, save) = offered(&mut f);
    println!(
        "library {:?}\ntab     {:?}\ndialog  {:?}",
        summary(&from_library),
        summary(&tab),
        summary(&save)
    );
    assert_eq!(tab, from_library, "the Presets tab's tag groups");
    assert_eq!(save, from_library, "the Save Chain dialog's tag groups");
}

#[test]
fn the_vocabulary_is_the_same_with_and_without_a_running_device() {
    let Some(bundles) = bundles() else {
        return;
    };
    let Some((dir, copy)) = corpus_copy("fx-chains.zproj", "tag-vocabulary") else {
        return;
    };
    let mut bare = Fixture::new();
    bare.app.audio.use_device_bundles(&bundles).unwrap();
    let without = bare.app.tag_vocabulary();

    let mut f = Fixture::new();
    f.app.audio.use_device_bundles(&bundles).unwrap();
    f.with(|a, _| a.open_path(&copy)).unwrap();
    for _ in 0..3 {
        f.deliver();
    }
    let running = f
        .app
        .audio
        .handle
        .devices_mut()
        .map_or(0, |set| set.iter().count());
    let with = f.app.tag_vocabulary();
    println!(
        "{running} devices running; without {:?}, with {:?}",
        summary(&without),
        summary(&with)
    );
    assert!(running > 0, "a built-in device is running on a track");
    assert!(!without.is_empty(), "the vocabulary of a bare project");
    assert_eq!(without, with);
    let _ = std::fs::remove_dir_all(&dir);
}
