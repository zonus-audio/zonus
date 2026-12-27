//! The Help menu's notices (C++ `MainComponentPerform`'s `about` and `pluginFormats`).

/// About Zonus...: the name, `version`, and what it is.
pub fn about(version: &str) -> String {
    format!("Zonus {version}\nCross-platform digital audio workstation.\nBuilt with Rust.")
}

/// Plug-in Formats...: the formats this build hosts, by name.
pub fn plugin_formats(names: &[&str]) -> (&'static str, String) {
    (
        "Plug-in Formats",
        format!("Hosted formats compiled in:\n\n{}", names.join(", ")),
    )
}
