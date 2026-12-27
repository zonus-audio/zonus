//! What a device this machine cannot make says (C++ `MainComponentMissingDevices`): the notice a
//! click on its stand-in gives, and the report a project opens with. Which devices are missing is
//! the engine's (`DeviceSet::missing`); this words it and names the choices.

/// A stand-in, as the notices need it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingDevice {
    pub name: String,
    pub identifier: String,
    /// The plug-in's maker; empty when unknown, and for a built-in device.
    pub vendor: String,
    /// Empty when the track is unknown.
    pub track_name: String,
    /// A plug-in (a scan may bring it back), not a built-in device.
    pub hosted: bool,
    pub kept_state_bytes: usize,
}

/// A notice: its title, its text, and its buttons in order, each with what it means.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice<C> {
    pub title: String,
    pub text: String,
    pub buttons: Vec<(String, C)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceChoice {
    Remove,
    Scan,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportChoice {
    Scan,
    Later,
}

/// The report lists at most this many: a project that lost a whole plug-in folder should not
/// give a dialog taller than the display.
const LISTED: usize = 12;

/// The saved state's size, in words.
pub fn kept_size(bytes: usize) -> String {
    match bytes {
        0 => "no saved settings".into(),
        b if b < 1024 => format!("{b} bytes of settings"),
        b => format!("{:.1} KB of settings", b as f64 / 1024.0),
    }
}

const ZFX_INSTALL: &str = "Install the optional Z-FX package from the Zonus downloads and restart Zonus, then reopen the project.";

pub fn is_zfx(device: &MissingDevice) -> bool {
    !device.hosted
        && matches!(
            device.identifier.as_str(),
            "zfxamp" | "zfxdrive" | "zfxflanger" | "zfxchorus" | "zfxcab"
        )
}

/// A warning before exporting audio with missing devices.
pub fn export_warning(missing: &[MissingDevice]) -> Option<String> {
    let report = report(missing)?;
    Some(format!(
        "{}

The export will play without these effects. Continue with the export?",
        report.text
    ))
}

/// What a stand-in says when Edit, a double click or a mixer slot would open its editor.
pub fn device_notice(d: &MissingDevice) -> Notice<DeviceChoice> {
    let where_ = if d.track_name.is_empty() {
        "this track".to_string()
    } else {
        format!("\"{}\"", d.track_name)
    };
    let (title, why, back) = if d.hosted {
        (
            format!("{} is not installed", d.name),
            "This plug-in is not installed on this computer",
            "Once the plug-in is installed, a scan brings it back with them.",
        )
    } else if is_zfx(d) {
        (
            format!("{} requires the optional Z-FX package", d.name),
            "The optional Z-FX device is unavailable",
            ZFX_INSTALL,
        )
    } else {
        (
            format!("{} is not in this build's devices", d.name),
            "The device library this build loaded does not offer this device",
            "A build whose devices include it brings it back with them.",
        )
    };
    let text = format!(
        "{why}, so the chain on {where_} plays without it -- as if it were not there.\n\n\
         Its place in the chain and its {} are kept, and saved with the project. {back}\n\n\
         {}Identifier: {}",
        kept_size(d.kept_state_bytes),
        if d.vendor.is_empty() {
            String::new()
        } else {
            format!("Made by: {}\n", d.vendor)
        },
        d.identifier
    );
    let mut buttons = vec![("Remove from Chain".to_string(), DeviceChoice::Remove)];
    if d.hosted {
        buttons.push(("Scan for Plug-ins".into(), DeviceChoice::Scan));
    }
    buttons.push(("Close".into(), DeviceChoice::Close));
    Notice {
        title,
        text,
        buttons,
    }
}

/// The notice a project opens with when some of its devices are stand-ins; None when none are.
pub fn report(missing: &[MissingDevice]) -> Option<Notice<ReportChoice>> {
    if missing.is_empty() {
        return None;
    }
    let mut lines: Vec<String> = missing
        .iter()
        .take(LISTED)
        .map(|m| {
            let built_in = if m.hosted {
                ""
            } else if is_zfx(m) {
                "  (optional Z-FX)"
            } else {
                "  (built-in)"
            };
            format!("{}  -  on {}{built_in}", m.name, m.track_name)
        })
        .collect();
    if missing.len() > LISTED {
        lines.push(format!("... and {} more", missing.len() - LISTED));
    }
    let n = missing.len();
    let mut text = format!(
        "{}\n\nThese devices are marked in their chains. A save keeps their settings and automation. Playback omits the missing effects.",
        lines.join("\n")
    );
    if missing.iter().any(is_zfx) {
        text.push_str("\n\n");
        text.push_str(ZFX_INSTALL);
    }
    if missing.iter().any(|m| m.hosted) {
        text.push_str(" A plug-in installed since comes back after a scan.");
    }
    let mut buttons = Vec::new();
    if missing.iter().any(|m| m.hosted) {
        buttons.push(("Scan for Plug-ins".to_string(), ReportChoice::Scan));
    }
    buttons.push(("Later".into(), ReportChoice::Later));
    Some(Notice {
        title: format!("{n} device{} not installed", if n == 1 { "" } else { "s" }),
        text,
        buttons,
    })
}
