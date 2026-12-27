//! What an editor wears: the person's own choice outside Zonus (saved, Dark by default), the host's
//! theme inside it, followed when it changes.

use std::time::Instant;

use zonus_device_sdk::{EditorContext, ParamSpec};
use zonus_device_ui::theme::{ThemeFollower, own_choice};
use zonus_ui::{Container, Size, Ui};

static PARAMS: [ParamSpec; 1] = [ParamSpec::float("gain", "Gain", 0.0, 1.0, 0.5)];

/// The one test in this binary that writes the settings, in a folder of its own: tests run in
/// parallel and the variable is the process's.
#[test]
fn the_own_choice_is_saved_and_the_hosts_theme_wins_inside_zonus() {
    let dir = std::env::temp_dir().join(format!("zonus-device-settings-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    // SAFETY: no other test of this binary reads or writes the environment.
    unsafe { std::env::set_var("ZONUS_DEVICE_SETTINGS", &dir) };

    assert_eq!(own_choice(), "Dark", "nothing saved: Dark");
    let device = EditorContext::detached(&PARAMS);
    let mut ui = Ui::new(Instant::now());
    let _key = ui.add_window(Container::new(), Size::new(10.0, 10.0), 1.0);
    let mut follow = ThemeFollower::new();
    assert!(follow.due(&device));
    assert!(follow.apply(&mut ui, &device));
    assert_eq!(ui.theme().name, "Dark");
    assert!(
        !follow.due(&device) && !follow.apply(&mut ui, &device),
        "worn: nothing to do"
    );

    assert!(follow.choose("Light"), "a built-in is saved");
    assert!(
        !follow.choose("Paper"),
        "a name that is not a built-in is not"
    );
    assert!(follow.apply(&mut ui, &device));
    let saved = std::fs::read_to_string(dir.join("editor.json")).unwrap();
    println!("worn {:?}; the file: {saved}", ui.theme().name);
    assert_eq!(ui.theme().name, "Light");
    assert_eq!(own_choice(), "Light", "read back");

    // Inside Zonus the host's theme wins over the own choice, and its changes are followed.
    device.feed_host_theme(zonus_theme::built_in("High Contrast").unwrap());
    assert!(follow.due(&device));
    follow.apply(&mut ui, &device);
    assert_eq!(ui.theme().name, "High Contrast");
    device.feed_host_theme(zonus_theme::built_in("Dark").unwrap());
    assert!(follow.due(&device), "a new revision");
    follow.apply(&mut ui, &device);
    println!("after the host went back to Dark: {:?}", ui.theme().name);
    assert_eq!(ui.theme().name, "Dark");
    std::fs::remove_dir_all(&dir).ok();
}
