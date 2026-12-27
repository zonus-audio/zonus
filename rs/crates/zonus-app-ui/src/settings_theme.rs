//! The tokens of the settings windows (the C++ `SettingsComponent`, the Audio Settings dialog and
//! their tabs): the dialog's ground, a row's label, a hint under it and a warning, the device
//! table's rows and headings, a section's heading and the status lines, in the dark palette
//! (`sdk/ui/Theme.h`). Light and High Contrast set them in `themes/*.json`.

use zonus_ui::{Colour, Theme};

use crate::arrangement_strips::style;

pub mod tokens {
    /// Behind every tab (`theme::bgDialog`).
    pub const GROUND: &str = "zonus.settings.ground";
    /// A row's label (`theme::textPrimary`, 13 px).
    pub const LABEL: &str = "zonus.settings.label";
    /// The line under a row saying what it does (`theme::textSecondary`, 12 px).
    pub const HINT: &str = "zonus.settings.hint";
    /// What a loaded theme file got wrong; an unbound bus's name.
    pub const WARNING: &str = "zonus.settings.warning";
    /// A section's heading ("Input busses": `theme::accent`, 13 px bold).
    pub const HEADING: &str = "zonus.settings.heading";
    /// The device table's rows, even and odd, and a heading row over a section.
    pub const ROW: &str = "zonus.settings.row";
    pub const ROW_ALT: &str = "zonus.settings.row.alt";
    pub const SECTION: &str = "zonus.settings.section";
    /// A heading row's text ("AUDIO DEVICES": `theme::textDim`, 11 px bold).
    pub const SECTION_TEXT: &str = "zonus.settings.section.text";
    /// A device's name, and the main device's (`theme::textBright`, `theme::accent`, 13 px).
    pub const NAME: &str = "zonus.settings.name";
    pub const NAME_MAIN: &str = "zonus.settings.name.main";
    /// A remove button's face (`theme::danger`).
    pub const DANGER: &str = "zonus.settings.danger";
    /// A pattern editor's beat by its accent (C++ `accentFill`: the metronome's colour at the
    /// accent's strength, laid flat over the dialog's ground), and an off beat.
    pub const BEAT_DOWNBEAT: &str = "zonus.settings.beat.downbeat";
    pub const BEAT_ACCENT: &str = "zonus.settings.beat.accent";
    pub const BEAT_BEAT: &str = "zonus.settings.beat.beat";
    pub const BEAT_SUBDIVISION: &str = "zonus.settings.beat.subdivision";
    pub const BEAT_OFF: &str = "zonus.settings.beat.off";
    /// The status under the device table (`theme::textStatus`, 12 px).
    pub const STATUS: &str = "zonus.settings.status";
}

mod palette {
    use zonus_ui::Colour;
    pub const BG_DIALOG: Colour = Colour::rgb(0x1e1f24);
    pub const BG_PANEL: Colour = Colour::rgb(0x18191d);
    pub const BG_LANE: Colour = Colour::rgb(0x1a1b1f);
    pub const BG_ROW_ALT: Colour = Colour::rgb(0x202126);
    pub const TEXT_PRIMARY: Colour = Colour::rgb(0xffffff);
    pub const TEXT_SECONDARY: Colour = Colour::rgb(0xb4b6be);
    pub const TEXT_DIM: Colour = Colour::rgb(0xaaacb4);
    pub const TEXT_BRIGHT: Colour = Colour::rgb(0xc8cad2);
    pub const TEXT_STATUS: Colour = Colour::rgb(0x96aac8);
    pub const ACCENT: Colour = Colour::rgb(0x96beeb);
    pub const ARM_ORANGE: Colour = Colour::rgb(0xffa500);
    pub const DANGER: Colour = Colour::rgb(0x5a2828);
    /// `theme::metro` (dodgerblue) at 1, 0.6, 0.25 and 0.12 over `BG_DIALOG`.
    pub const METRO: Colour = Colour::rgb(0x1e90ff);
    pub const METRO_60: Colour = Colour::rgb(0x1e63a7);
    pub const METRO_25: Colour = Colour::rgb(0x1e3b5b);
    pub const METRO_12: Colour = Colour::rgb(0x1e2d3e);
    pub const BG_BORDER: Colour = Colour::rgb(0x3c3e46);
}

/// A tab's page in a settings window: the window's ground.
pub fn page_ground() -> zonus_ui::Container {
    zonus_ui::Container::with_background(tokens::GROUND)
}

/// `theme` with the settings tokens.
pub fn with_tokens(theme: Theme) -> Theme {
    use palette as p;
    use tokens as t;
    let text: [(&str, f32, bool, Colour); 8] = [
        (t::LABEL, 13.0, false, p::TEXT_PRIMARY),
        (t::HINT, 12.0, false, p::TEXT_SECONDARY),
        (t::WARNING, 12.0, false, p::ARM_ORANGE),
        (t::HEADING, 13.0, true, p::ACCENT),
        (t::SECTION_TEXT, 11.0, true, p::TEXT_DIM),
        (t::NAME, 13.0, false, p::TEXT_BRIGHT),
        (t::NAME_MAIN, 13.0, false, p::ACCENT),
        (t::STATUS, 12.0, false, p::TEXT_STATUS),
    ];
    let theme = theme
        .with_colour(t::GROUND, p::BG_DIALOG)
        .with_colour(t::ROW, p::BG_LANE)
        .with_colour(t::ROW_ALT, p::BG_ROW_ALT)
        .with_colour(t::SECTION, p::BG_PANEL)
        .with_colour(t::DANGER, p::DANGER)
        .with_colour(t::BEAT_DOWNBEAT, p::METRO)
        .with_colour(t::BEAT_ACCENT, p::METRO_60)
        .with_colour(t::BEAT_BEAT, p::METRO_25)
        .with_colour(t::BEAT_SUBDIVISION, p::METRO_12)
        .with_colour(t::BEAT_OFF, p::BG_BORDER);
    text.into_iter().fold(theme, |th, (token, size, bold, c)| {
        th.with_text(token, style(size, bold, c))
    })
}
