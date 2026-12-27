//! The Presets tab with two device bundles that carry the same devices: a device is listed and deleted
//! through the first, and a deletion whose throwaway instance cannot be made says so and changes
//! nothing. Each runs in a child process, so the SDK's process-wide preset root never races other
//! tests or touches the person's presets.

use super::super::fx::first_owner;
use super::*;
use zonus_plugin_api::PluginInstance;
use zonus_plugin_host::clap::{ClapInstance, ClapLibrary};
use zonus_ui::Point;

const CHILD: &str = "ZONUS_PRESET_BUNDLES_TEST_CHILD";
const NAME: &str = "Bundle choice regression";

/// The device bundle and the preset root, inside the isolated child; None in the parent, which runs
/// `test` in the child and checks it passed (or skips with no bundle).
pub(super) fn isolated(test: &str) -> Option<(PathBuf, PathBuf)> {
    let Some(bundle) = super::devices::bundle() else {
        println!("SKIPPED: the device bundle is not built");
        return None;
    };
    if std::env::var_os(CHILD).is_some() {
        let root = PathBuf::from(std::env::var_os("ZONUS_USER_PRESET_ROOT").unwrap());
        return Some((bundle, root));
    }
    let root = std::env::temp_dir().join(format!(
        "zonus-preset-bundles-{}",
        zonus_box::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&root).unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child
        .args([test, "--nocapture"])
        .env(CHILD, "1")
        .env("ZONUS_RUST_DEVICES_CLAP", bundle.canonicalize().unwrap())
        .env("ZONUS_USER_PRESET_ROOT", &root);
    let result = child.status();
    std::fs::remove_dir_all(root).unwrap();
    assert!(result.unwrap().success(), "the isolated test {test} failed");
    None
}

fn id(device: &str) -> String {
    format!("{}{device}", zonus_plugin_host::devices::DEVICE_ID_PREFIX)
}

/// `NAME` saved as a user preset of the bundle's `gain`, into the root.
fn save_gain_preset(library: &std::sync::Arc<ClapLibrary>, root: &Path) -> PathBuf {
    let mut instance = ClapInstance::create(library.clone(), &id("gain"), None).unwrap();
    assert!(instance.zonus().unwrap().save_user_preset(NAME));
    let file = root.join("gain").join(format!("{NAME}.json"));
    assert!(file.exists(), "the preset is in the root: {file:?}");
    file
}

/// The app on `bundles`, in the Presets tab searching for `NAME`.
fn presets_on(bundles: &[&Path], libraries: &[&ClapLibrary]) -> Fixture {
    let mut f = Fixture::new();
    let paths: Vec<PathBuf> = bundles.iter().map(|b| b.to_path_buf()).collect();
    f.app.audio.use_device_bundles(&paths).unwrap();
    f.app
        .fx
        .panel
        .set_registry(super::super::fx::device_registry(libraries));
    f.command(commands::BROWSE_PRESETS);
    f.with(|a, h| {
        a.presets_event(
            h,
            zonus_app_ui::presets_tab_view::PresetsAction::Search(NAME.into()),
        )
    });
    f.deliver();
    f
}

/// Delete on the row of `NAME` under the device header `device_name`, with `answer` to the question.
fn choose_delete(f: &mut Fixture, device_name: &str, answer: Option<usize>) {
    let rows = f.app.fx.preset_rows();
    let header = rows
        .iter()
        .position(|(t, h)| *h && t == device_name)
        .unwrap_or_else(|| panic!("no {device_name} header in {rows:?}"));
    assert_eq!(rows[header + 1], (NAME.into(), false), "{rows:?}");
    let list = f.app.views[0].1.browser.as_ref().unwrap().presets.list();
    let r = f.h.ui.rect(list).unwrap();
    f.s.answers.push_back(answer);
    f.h.right_click(Point::new(
        r.x + 40.0,
        r.y + 22.0 * (header + 1) as f32 + 11.0,
    ));
    f.deliver();
    f.h.click_on(Role::MenuItem, Some("Delete"));
    f.deliver();
}

/// A second bundle of the same devices: a copy of `bundle` in `folder`, which the system loads as a
/// library of its own.
fn copy_of(bundle: &Path, folder: &Path) -> PathBuf {
    // A bundle is one file on Linux and Windows, a folder on macOS.
    std::fs::create_dir_all(folder).unwrap();
    let copy = folder.join(bundle.file_name().unwrap());
    copy_tree(bundle, &copy);
    copy
}

fn copy_tree(from: &Path, to: &Path) {
    if from.is_file() {
        std::fs::copy(from, to).unwrap();
        return;
    }
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        copy_tree(&entry.path(), &to.join(entry.file_name()));
    }
}

#[test]
fn a_device_both_bundles_carry_is_listed_once_and_deleted_through_the_first() {
    let Some((first, root)) =
        isolated("a_device_both_bundles_carry_is_listed_once_and_deleted_through_the_first")
    else {
        return;
    };
    let second = copy_of(&first, &root.join("second"));
    let (first_lib, second_lib) = (
        ClapLibrary::open(&first).unwrap(),
        ClapLibrary::open(&second).unwrap(),
    );
    let bundles = vec![
        (first.clone(), first_lib.clone()),
        (second, second_lib.clone()),
    ];
    let owner = |id: &str| first_owner(&bundles, id).map(|(p, _)| p.clone());
    assert_eq!(owner(&id("gain")), Some(first.clone()));
    assert_eq!(owner("zonus.device.no-such"), None, "no bundle has it");

    let file = save_gain_preset(&first_lib, &root);
    let mut f = presets_on(&[&first, &bundles[1].0], &[&*first_lib, &*second_lib]);
    let rows = f.app.fx.preset_rows();
    assert_eq!(
        rows.iter().filter(|(t, h)| !h && t == NAME).count(),
        1,
        "listed once: {rows:?}"
    );
    choose_delete(&mut f, "Gain", Some(0));
    assert!(
        !file.exists(),
        "deleted: {file:?}; status {:?}",
        f.app.status_scene(std::time::Instant::now()).message
    );
}

#[test]
fn a_deletion_whose_throwaway_instance_cannot_be_made_says_so_and_changes_nothing() {
    let Some((bundle, root)) =
        isolated("a_deletion_whose_throwaway_instance_cannot_be_made_says_so_and_changes_nothing")
    else {
        return;
    };
    let library = ClapLibrary::open(&bundle).unwrap();
    let file = save_gain_preset(&library, &root);
    let mut f = presets_on(&[&bundle], &[&*library]);
    let graph = format!(
        "{:?}",
        f.app
            .session
            .project
            .graph()
            .all_boxes()
            .collect::<Vec<_>>()
    );
    let history = f.app.session.project.graph().history_steps();
    let dirty = f.app.session.is_dirty();
    let windows = f.s.opened.len();
    let rows = f.app.fx.preset_rows();
    f.app.fx.refuse_preset_instances(true);
    choose_delete(&mut f, "Gain", Some(0));
    let said = f.app.status_scene(std::time::Instant::now()).message;
    assert!(
        said.as_deref()
            .is_some_and(|s| s.starts_with(&format!("Could not delete \"{NAME}\": "))),
        "the failure is reported: {said:?}"
    );
    assert!(file.exists(), "the preset is still there: {file:?}");
    assert_eq!(f.app.fx.preset_rows(), rows, "and still listed");
    let after = format!(
        "{:?}",
        f.app
            .session
            .project
            .graph()
            .all_boxes()
            .collect::<Vec<_>>()
    );
    assert_eq!(after, graph, "the project is untouched");
    assert_eq!(f.app.session.project.graph().history_steps(), history);
    assert_eq!(f.app.session.is_dirty(), dirty);
    assert_eq!(f.s.opened.len(), windows, "no device editor is opened");
}
