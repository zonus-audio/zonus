//! What a stand-in says when it is clicked, and the notice a project opens with (C++
//! `MainComponentMissingDevices`): wording and choices only; the binary shows them.

use zonus_app_core::missing_devices::{
    DeviceChoice, MissingDevice, ReportChoice, device_notice, export_warning, is_zfx, kept_size,
    report,
};

fn plugin(name: &str, track: &str) -> MissingDevice {
    MissingDevice {
        name: name.into(),
        identifier: "vst3:1234".into(),
        vendor: "FabFilter".into(),
        track_name: track.into(),
        hosted: true,
        kept_state_bytes: 2048,
    }
}

#[test]
fn the_kept_settings_are_sized_as_cpp_words_them() {
    assert_eq!(kept_size(0), "no saved settings");
    assert_eq!(kept_size(500), "500 bytes of settings");
    assert_eq!(kept_size(2048), "2.0 KB of settings");
}

#[test]
fn a_missing_plug_in_offers_removal_and_a_scan() {
    let n = device_notice(&plugin("Pro-Q 3", "Vox"));
    assert_eq!(n.title, "Pro-Q 3 is not installed");
    assert!(n.text.contains("chain on \"Vox\""), "{}", n.text);
    assert!(
        n.text
            .ends_with("Made by: FabFilter\nIdentifier: vst3:1234"),
        "{}",
        n.text
    );
    assert!(n.text.contains("2.0 KB of settings"), "{}", n.text);
    let labels: Vec<&str> = n.buttons.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(labels, ["Remove from Chain", "Scan for Plug-ins", "Close"]);
    assert_eq!(n.buttons[1].1, DeviceChoice::Scan);
}

#[test]
fn a_missing_built_in_cannot_be_scanned_for() {
    let mut d = plugin("zonus.plate", "");
    d.hosted = false;
    let n = device_notice(&d);
    assert_eq!(n.title, "zonus.plate is not in this build's devices");
    assert!(n.text.contains("chain on this track"), "{}", n.text);
    let choices: Vec<DeviceChoice> = n.buttons.iter().map(|(_, c)| *c).collect();
    assert_eq!(choices, [DeviceChoice::Remove, DeviceChoice::Close]);
}

#[test]
fn the_report_lists_a_screenful_and_counts_the_rest() {
    assert!(report(&[]).is_none(), "nothing missing, nothing said");
    let mut many: Vec<MissingDevice> = (0..14).map(|i| plugin(&format!("P{i}"), "Bus")).collect();
    many[13].hosted = false;
    let r = report(&many).expect("a report");
    assert_eq!(r.title, "14 devices not installed");
    assert!(r.text.starts_with("P0  -  on Bus\n"), "{}", r.text);
    assert!(r.text.contains("... and 2 more"), "{}", r.text);
    assert_eq!(r.text.matches("  -  on ").count(), 12, "{}", r.text);
    let labels: Vec<&str> = r.buttons.iter().map(|(l, _)| l.as_str()).collect();
    assert_eq!(labels, ["Scan for Plug-ins", "Later"]);

    let mut one = plugin("Plate", "Drums");
    one.hosted = false;
    let r = report(&[one]).unwrap();
    assert_eq!(r.title, "1 device not installed");
    assert!(
        r.text.starts_with("Plate  -  on Drums  (built-in)"),
        "{}",
        r.text
    );
    let choices: Vec<ReportChoice> = r.buttons.iter().map(|(_, c)| *c).collect();
    assert_eq!(
        choices,
        [ReportChoice::Later],
        "no scan brings a built-in back"
    );
}

fn zfx(identifier: &str, track: &str) -> MissingDevice {
    MissingDevice {
        name: "Z-FX Amp".into(),
        identifier: identifier.into(),
        vendor: String::new(),
        track_name: track.into(),
        hosted: false,
        kept_state_bytes: 512,
    }
}

#[test]
fn a_missing_zfx_device_names_the_optional_package() {
    assert!(is_zfx(&zfx("zfxamp", "Gtr")));
    assert!(!is_zfx(&zfx("amp", "Gtr")), "the open Amp is not Z-FX");
    let mut hosted = zfx("zfxamp", "Gtr");
    hosted.hosted = true;
    assert!(
        !is_zfx(&hosted),
        "a hosted plug-in with that id is not Z-FX"
    );

    let n = device_notice(&zfx("zfxcab", "Gtr"));
    assert_eq!(n.title, "Z-FX Amp requires the optional Z-FX package");
    assert!(
        n.text.contains("Install the optional Z-FX package"),
        "{}",
        n.text
    );
    assert!(
        !n.text.contains("A build whose devices include it"),
        "{}",
        n.text
    );
    let choices: Vec<DeviceChoice> = n.buttons.iter().map(|(_, c)| *c).collect();
    assert_eq!(choices, [DeviceChoice::Remove, DeviceChoice::Close]);

    let r = report(&[zfx("zfxdrive", "Gtr")]).unwrap();
    assert!(
        r.text.starts_with("Z-FX Amp  -  on Gtr  (optional Z-FX)"),
        "{}",
        r.text
    );
    assert!(
        r.text.contains("Install the optional Z-FX package"),
        "{}",
        r.text
    );
    assert!(!r.text.contains("after a scan"), "{}", r.text);
}

#[test]
fn an_export_with_missing_devices_is_warned_about_first() {
    assert!(export_warning(&[]).is_none(), "nothing missing, no warning");
    let warning = export_warning(&[zfx("zfxamp", "Gtr"), plugin("Pro-Q 3", "Vox")]).unwrap();
    assert!(warning.contains("(optional Z-FX)"), "{warning}");
    assert!(warning.contains("Pro-Q 3  -  on Vox"), "{warning}");
    assert!(warning.ends_with("Continue with the export?"), "{warning}");
}
