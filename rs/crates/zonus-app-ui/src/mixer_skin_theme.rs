//! The mixer skins' colours by role: every skin fills the same roles, so the painters ask for a
//! role and never for a colour. Modern's roles are the app's own tokens (the colours
//! `ModernMixerSkin`, `FaderLookAndFeel` and `DawLookAndFeel` took from the palette), so Modern
//! follows the theme -- Light and High Contrast included. The analog skins are fixed looks, as in
//! C++: their `AnalogPalette`s (`AnalogSkinPalette.h`) are tokens `zonus.mixer.<skin id>.<role>`,
//! installed over the app's theme by `theme::zonus_theme` and inherited by every theme.

use zonus_ui::{Colour, Theme};

use crate::colours::with_alpha;

/// What a skin colours. The token is `zonus.mixer.<id>.<role>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The panel behind the strips, the header band and its caption.
    Panel,
    HeaderBand,
    HeaderText,
    /// A strip's ground and its outline; the master's ground and the bar on its top.
    Strip,
    StripEdge,
    Master,
    MasterTop,
    /// The line round a name's tape, and the master's name.
    NameEdge,
    MasterName,
    /// The gain read-out and the dimmer pan one.
    Readout,
    ReadoutDim,
    /// The meter: its trough, three zones, its scale, the peak read-out, the hold and the peak's
    /// line over an RMS fill.
    Trough,
    Low,
    Mid,
    High,
    ScaleText,
    PeakInk,
    Hold,
    /// The fader: its groove, ticks, numbers and cap (`faderlook::Colours`).
    Groove,
    GrooveEdge,
    Tick,
    UnityTick,
    FaderText,
    Cap,
    CapEdge,
    Index,
    /// An analog skin's pan knob: its track, its cap, its pointer, its centre's dot off the
    /// centre, and its lit ring.
    KnobTrack,
    KnobFill,
    KnobPointer,
    KnobTick,
    KnobLit,
}

const ROLES: [(Role, &str); 31] = [
    (Role::Panel, "panel"),
    (Role::HeaderBand, "header.band"),
    (Role::HeaderText, "header.text"),
    (Role::Strip, "strip"),
    (Role::StripEdge, "strip.edge"),
    (Role::Master, "master"),
    (Role::MasterTop, "master.top"),
    (Role::NameEdge, "name.edge"),
    (Role::MasterName, "master.name"),
    (Role::Readout, "readout"),
    (Role::ReadoutDim, "readout.dim"),
    (Role::Trough, "meter.trough"),
    (Role::Low, "meter.low"),
    (Role::Mid, "meter.mid"),
    (Role::High, "meter.high"),
    (Role::ScaleText, "meter.scale"),
    (Role::PeakInk, "meter.peak"),
    (Role::Hold, "meter.hold"),
    (Role::Groove, "fader.groove"),
    (Role::GrooveEdge, "fader.groove.edge"),
    (Role::Tick, "fader.tick"),
    (Role::UnityTick, "fader.tick.unity"),
    (Role::FaderText, "fader.text"),
    (Role::Cap, "fader.cap"),
    (Role::CapEdge, "fader.cap.edge"),
    (Role::Index, "fader.index"),
    (Role::KnobTrack, "knob.track"),
    (Role::KnobFill, "knob.fill"),
    (Role::KnobPointer, "knob.pointer"),
    (Role::KnobTick, "knob.tick"),
    (Role::KnobLit, "knob.lit"),
];

fn role_name(role: Role) -> &'static str {
    ROLES
        .iter()
        .find(|(r, _)| *r == role)
        .map(|(_, n)| *n)
        .unwrap_or("panel")
}

/// The app tokens only the mixer reads: the fader's groove and ticks and its cap.
pub mod tokens {
    pub const GROOVE: &str = "zonus.mixer.groove";
    pub const TICK: &str = "zonus.mixer.tick";
    pub const CAP: &str = "zonus.mixer.cap";
    /// A frozen track's FX pad: a cold, deliberately un-green grey (`theme::lineMid`).
    pub const FROZEN: &str = "zonus.mixer.frozen";
}

/// The app token Modern colours `role` with.
fn modern_token(role: Role) -> &'static str {
    use crate::theme::tokens as t;
    match role {
        Role::Panel | Role::HeaderBand => t::HEADER,
        Role::HeaderText | Role::ReadoutDim | Role::ScaleText | Role::FaderText => t::TEXT_MUTED,
        Role::Strip | Role::NameEdge => t::MIXER_STRIP,
        // Modern outlines only the selected strip, in the accent.
        Role::StripEdge => t::ACCENT,
        Role::Index => zonus_ui::tokens::FADER_INDEX,
        Role::Master | Role::MasterTop => t::MIXER_MASTER,
        Role::MasterName | Role::Readout | Role::PeakInk => t::TEXT_BRIGHT,
        Role::UnityTick => zonus_ui::tokens::FADER_DETENT_OFF,
        Role::Trough => t::METER_TROUGH,
        Role::Low => t::METER_LOW,
        Role::Mid => t::METER_MID,
        Role::High => t::METER_HIGH,
        Role::Hold => t::TEXT,
        // Modern's fader is the toolkit's, in its own tokens (set from Modern's below).
        Role::Groove => zonus_ui::tokens::FADER_GROOVE,
        Role::GrooveEdge => zonus_ui::tokens::FADER_GROOVE_EDGE,
        Role::Tick => zonus_ui::tokens::FADER_TICK,
        Role::Cap => zonus_ui::tokens::FADER_CAP,
        Role::CapEdge => zonus_ui::tokens::FADER_CAP_EDGE,
        // Modern's knob is the toolkit's, in its own tokens.
        Role::KnobTrack => zonus_ui::tokens::KNOB_RING,
        Role::KnobFill => zonus_ui::tokens::KNOB_CAP,
        Role::KnobPointer => zonus_ui::tokens::KNOB_NEEDLE,
        Role::KnobTick => zonus_ui::tokens::KNOB_DETENT_OFF,
        Role::KnobLit => zonus_ui::tokens::KNOB_RING_LIT,
    }
}

/// The token a skin colours `role` with.
pub fn token(skin: &str, role: Role) -> String {
    if skin == "modern" {
        return modern_token(role).to_string();
    }
    format!("zonus.mixer.{skin}.{}", role_name(role))
}

/// One skin's colours, read once per paint.
#[derive(Clone, Debug)]
pub struct SkinColours(Vec<(Role, Colour)>);

impl SkinColours {
    pub fn of(theme: &Theme, skin: &str) -> Self {
        Self(
            ROLES
                .iter()
                .map(|(r, _)| {
                    (
                        *r,
                        theme.colour(&token(skin, *r), zonus_ui::WidgetState::default()),
                    )
                })
                .collect(),
        )
    }

    pub fn get(&self, role: Role) -> Colour {
        self.0
            .iter()
            .find(|(r, _)| *r == role)
            .map_or(Colour::rgb(0), |(_, c)| *c)
    }
}

/// The C++ `AnalogPalette`: the colours one analog look is made of.
struct Palette {
    rack: u32,
    module: u32,
    module_top: u32,
    master: u32,
    edge: u32,
    groove: u32,
    legend: u32,
    legend_dim: u32,
    ink: u32,
    cap: u32,
    fader_cap: u32,
    fader_cap_edge: u32,
    index: u32,
    mtr_green: u32,
    mtr_amber: u32,
    mtr_red: u32,
}

/// "Console E": charcoal modules, an amber pan cap, a light VCA cap.
const CONSOLE_E: Palette = Palette {
    rack: 0x101216,
    module: 0x24272c,
    module_top: 0x2b2f36,
    master: 0x20242a,
    edge: 0x0d0e11,
    groove: 0x0f1115,
    legend: 0xc6cbd0,
    legend_dim: 0x878d94,
    ink: 0xe7eaed,
    cap: 0xe0952f,
    fader_cap: 0xd6d9dd,
    fader_cap_edge: 0x6a6d72,
    index: 0xe0503f,
    mtr_green: 0x47b869,
    mtr_amber: 0xe6b23a,
    mtr_red: 0xdf4f3d,
};

/// "Vintage 73": warm battleship grey, a red cap.
const VINTAGE_73: Palette = Palette {
    rack: 0x2a2b28,
    module: 0x454a45,
    module_top: 0x515651,
    master: 0x3c403b,
    edge: 0x1c1e1a,
    groove: 0x14150f,
    legend: 0xe8e4d8,
    legend_dim: 0xa49f90,
    ink: 0xf0ece0,
    cap: 0xc0392b,
    fader_cap: 0xcfc9b8,
    fader_cap_edge: 0x6b6552,
    index: 0x7a2018,
    mtr_green: 0x7bb15a,
    mtr_amber: 0xe0b53a,
    mtr_red: 0xd24b3f,
};

/// "Punch": a warm dark face, a blue cap and a cream fader cap.
const PUNCH: Palette = Palette {
    rack: 0x201d18,
    module: 0x2b2925,
    module_top: 0x35322c,
    master: 0x262420,
    edge: 0x100f0c,
    groove: 0x100e0b,
    legend: 0xded7c8,
    legend_dim: 0x9a9384,
    ink: 0xefe9db,
    cap: 0x2f6fb0,
    fader_cap: 0xd8d2c4,
    fader_cap_edge: 0x6a6152,
    index: 0xc94f2e,
    mtr_green: 0x6fb03f,
    mtr_amber: 0xe6b23a,
    mtr_red: 0xdf4f3d,
};

fn analog(theme: Theme, id: &str, p: &Palette, white: Colour) -> Theme {
    let c = Colour::rgb;
    let roles = [
        (Role::Panel, c(p.rack)),
        (Role::HeaderBand, c(p.module_top)),
        (Role::HeaderText, c(p.legend_dim)),
        (Role::Strip, c(p.module)),
        (Role::StripEdge, c(p.edge)),
        (Role::Master, c(p.master)),
        (Role::MasterTop, c(p.legend_dim)),
        (Role::NameEdge, c(p.legend_dim)),
        (Role::MasterName, c(p.legend)),
        (Role::Readout, c(p.ink)),
        (Role::ReadoutDim, c(p.legend_dim)),
        (Role::Trough, c(p.groove)),
        (Role::Low, c(p.mtr_green)),
        (Role::Mid, c(p.mtr_amber)),
        (Role::High, c(p.mtr_red)),
        (Role::ScaleText, c(p.legend_dim)),
        (Role::PeakInk, c(p.ink)),
        (Role::Hold, white),
        (Role::Groove, c(p.groove)),
        (Role::GrooveEdge, c(p.fader_cap_edge)),
        (Role::Tick, c(p.legend_dim)),
        (Role::UnityTick, c(p.legend)),
        (Role::FaderText, c(p.legend_dim)),
        (Role::Cap, c(p.fader_cap)),
        (Role::CapEdge, c(p.fader_cap_edge)),
        (Role::Index, c(p.index)),
        (Role::KnobTrack, c(p.edge)),
        (Role::KnobFill, c(p.cap)),
        (Role::KnobPointer, with_alpha(white, 0.92)),
        (Role::KnobTick, c(p.legend_dim)),
        (Role::KnobLit, c(p.legend)),
    ];
    roles
        .into_iter()
        .fold(theme, |t, (r, col)| t.with_colour(&token(id, r), col))
}

/// The colours of Modern's own tokens, in the dark palette: `bgWindow`, `lineFaint`,
/// `bgBorder` and `bgEdge`.
pub struct ModernColours {
    pub groove: Colour,
    pub tick: Colour,
    pub cap: Colour,
    pub frozen: Colour,
    /// White: the analog skins' hold line and knob pointer.
    pub white: Colour,
}

/// Modern's four tokens, the toolkit's fader in them, and the analog skins' palettes over
/// `theme`. The fader's lit parts (`fader.fill`, `fader.index`) stay the toolkit's: the knob's lit
/// ring.
pub fn with_tokens(theme: Theme, m: &ModernColours) -> Theme {
    use zonus_ui::tokens as ui;
    let theme = theme
        .with_colour(tokens::GROOVE, m.groove)
        .with_colour(tokens::TICK, m.tick)
        .with_colour(tokens::CAP, m.cap)
        .with_colour(tokens::FROZEN, m.frozen)
        .with_colour(ui::FADER_GROOVE, m.groove)
        .with_colour(ui::FADER_GROOVE_EDGE, m.cap)
        .with_colour(ui::FADER_TICK, m.tick)
        .with_colour(ui::FADER_CAP, m.cap)
        .with_colour(ui::FADER_CAP_EDGE, m.groove);
    let theme = analog(theme, "consoleE", &CONSOLE_E, m.white);
    let theme = analog(theme, "vintage73", &VINTAGE_73, m.white);
    analog(theme, "punch", &PUNCH, m.white)
}
