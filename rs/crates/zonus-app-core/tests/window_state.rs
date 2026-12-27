//! `mainWindowState` read and written.

use zonus_app_core::window_state::WindowState;

#[test]
fn the_window_state_is_read_and_written() {
    let fs = WindowState::parse("fs 10 -20 1280 800").unwrap();
    assert_eq!(
        fs,
        WindowState {
            x: 10,
            y: -20,
            w: 1280,
            h: 800,
            full_screen: true
        }
    );
    assert_eq!(fs.to_text(), "fs 10 -20 1280 800");
    let plain = WindowState::parse(" 5 6 700.4 500 frame 1 2 3 4").unwrap();
    assert_eq!(
        (plain.w, plain.full_screen),
        (700, false),
        "extra words left alone"
    );
    assert_eq!(plain.to_text(), "5 6 700 500");
    for bad in ["", "fs", "1 2 3", "1 2 0 4", "a b c d"] {
        assert_eq!(WindowState::parse(bad), None, "{bad:?}");
    }
}
