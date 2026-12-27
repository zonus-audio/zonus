//! The main window opened where it was left (C++ `Main.cpp`): `ui.json`'s `mainWindowState`
//! put back as the app starts -- kept on a screen there is -- and written as the app ends.

use super::*;
use zonus_app_core::ui_settings::UiSettings;
use zonus_ui::Rect;
use zonus_ui_winit::WindowFrame;

fn model_with_state(state: &str) -> ShellModel {
    let mut m = ShellModel::load(None);
    m.settings.main_window_state = state.into();
    m
}

#[test]
fn the_main_window_opens_where_ui_json_says_and_on_a_screen_there_is() {
    let f = Fixture::with_model(model_with_state("fs 100 50 1200 800"));
    let main = f.app.main_window().unwrap();
    assert_eq!(
        f.s.placed,
        [(
            main,
            WindowFrame {
                content: Rect::new(100.0, 50.0, 1200.0, 800.0),
                maximized: true
            }
        )],
        "put back as kept, maximized"
    );

    // A place on a screen this machine does not have: moved onto the nearest one.
    let mut f = Fixture::with_model(model_with_state("3000 -40 1200 800"));
    f.s.placed.clear();
    f.s.work_area = Some(Rect::new(0.0, 25.0, 1440.0, 875.0));
    f.with(|a, h| a.restore_main_window(h));
    let (_, frame) = f.s.placed[0];
    assert_eq!(
        frame.content,
        Rect::new(240.0, 25.0, 1200.0, 800.0),
        "{frame:?}"
    );
    assert!(!frame.maximized);

    // Nothing kept, or nothing readable: the platform places it.
    for kept in ["", "garbage", "10 10 0 0"] {
        let f = Fixture::with_model(model_with_state(kept));
        assert!(f.s.placed.is_empty(), "{kept:?}: {:?}", f.s.placed);
    }
}

#[test]
fn quitting_keeps_where_the_main_window_is() {
    let dir = std::env::temp_dir().join(format!("zonus-main-window-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut f = Fixture::new();
    f.app.model.dir = Some(dir.clone());
    f.s.frame = Some(WindowFrame {
        content: Rect::new(64.4, 90.0, 1500.0, 900.6),
        maximized: false,
    });
    f.with(|a, h| a.quit(h));
    assert!(f.s.exited);
    assert_eq!(
        UiSettings::load(&dir).0.main_window_state,
        "64 90 1500 901",
        "whole pixels"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
