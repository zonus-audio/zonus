//! The Zonus tokens the app's own views draw with, over the toolkit's neutral theme, and their
//! colours in the dark theme: the C++ palette (`sdk/ui/Theme.h`), named for what they colour.
//!
//! Until `zonus-theme` holds the app's token set with its Dark, Light and High Contrast themes
//! (zonus-ui's plan; the theme settings are P6 step 8), the app installs this one.

use zonus_ui::{Colour, Theme};

use crate::colours::darker;

pub mod tokens {
    /// Everything behind the lanes.
    pub const LANE: &str = "zonus.lane";
    /// A lane's band, even rows and odd.
    pub const LANE_EVEN: &str = "zonus.lane.even";
    pub const LANE_ODD: &str = "zonus.lane.odd";
    /// The line closing a lane, a header row, a strip.
    pub const LANE_EDGE: &str = "zonus.lane.edge";
    pub const GRID_BAR: &str = "zonus.grid.bar";
    pub const GRID_BEAT: &str = "zonus.grid.beat";
    pub const GRID_SUB: &str = "zonus.grid.sub";
    pub const RULER: &str = "zonus.ruler";
    pub const RULER_TEXT: &str = "zonus.ruler.text";
    /// The meter's "N/D", a folder's name and glyph, a selected clip's edge.
    pub const ACCENT: &str = "zonus.accent";
    pub const LOOP: &str = "zonus.loop";
    pub const PLAYHEAD: &str = "zonus.playhead";
    pub const HEADER: &str = "zonus.header";
    pub const HEADER_ROW: &str = "zonus.header.row";
    pub const HEADER_SELECTED: &str = "zonus.header.selected";
    pub const TEXT: &str = "zonus.text";
    /// A hidden track's header while peeking: dimmed, its name struck through.
    pub const PEEK_DIM: &str = "zonus.peek.dim";
    pub const PEEK_STRIKE: &str = "zonus.peek.strike";
    /// A header switch that is off, and each one's colour when on.
    pub const PIP_OFF: &str = "zonus.pip.off";
    pub const PIP_MONITOR: &str = "zonus.pip.monitor";
    pub const PIP_ARM: &str = "zonus.pip.arm";
    pub const PIP_MUTE: &str = "zonus.pip.mute";
    pub const PIP_SOLO: &str = "zonus.pip.solo";
    /// A routing pad, its edge, and the FX pad's two halves when lit.
    pub const PAD: &str = "zonus.pad";
    pub const PAD_EDGE: &str = "zonus.pad.edge";
    pub const FX_ON: &str = "zonus.fx.on";
    pub const FX_BYPASSED: &str = "zonus.fx.bypassed";
    /// The ring around the FX pad of a track that is never rendered ahead ("Always Live").
    pub const ALWAYS_LIVE: &str = "zonus.always.live";
    /// A level knob's lit ring and pointer (a pan knob's are the accent).
    pub const KNOB_LEVEL: &str = "zonus.knob.level";
    pub const TEXT_MUTED: &str = "zonus.text.muted";
    /// A pad's caption, unlit and lit.
    pub const PAD_INK: &str = "zonus.pad.ink";
    pub const PAD_INK_LIT: &str = "zonus.pad.ink.lit";
    /// A meter's trough, its green, amber and red, and the MIDI light.
    pub const METER_TROUGH: &str = "zonus.meter.trough";
    pub const METER_LOW: &str = "zonus.meter.low";
    pub const METER_MID: &str = "zonus.meter.mid";
    pub const METER_HIGH: &str = "zonus.meter.high";
    pub const MIDI: &str = "zonus.midi";
    pub const TEXT_SECONDARY: &str = "zonus.text.secondary";
    pub const TEXT_BRIGHT: &str = "zonus.text.bright";
    pub const TEXT_BRIGHTER: &str = "zonus.text.brighter";
    pub const ACCENT_LIGHT: &str = "zonus.accent.light";
    /// A track's channels that do not arrive: the marker's fill (C++ `armOrange`).
    pub const LOST_CHANNELS: &str = "zonus.lost.channels";
    /// The ground under a routing matrix send's channel badge.
    pub const MATRIX_BADGE: &str = "zonus.matrix.badge";
    /// A marker's colour when it names none.
    pub const MARKER: &str = "zonus.marker";
    /// A line between strips (`bgDivider`), and the record red.
    pub const DIVIDER: &str = "zonus.divider";
    pub const RECORD: &str = "zonus.record";
    /// The transport's own colours, a toolbar button's face while its command is on (C++
    /// `commandOnColour`): play, punch and the metronome; record and loop have theirs above.
    pub const TRANSPORT_PLAY: &str = "zonus.transport.play";
    pub const PUNCH: &str = "zonus.punch";
    pub const METRO: &str = "zonus.metro";
    /// The paused Play button's glyph on the pulse's off phase: the face's own colour, so it
    /// vanishes, and text-primary under the pointer, so it stays where you aim.
    pub const TRANSPORT_PULSE: &str = "zonus.transport.pulse";
    /// An envelope band's header block, its snap lines and its neutral line.
    pub const ENVELOPE_HEADER: &str = "zonus.envelope.header";
    pub const ENVELOPE_SUB: &str = "zonus.envelope.sub";
    pub const ENVELOPE_NEUTRAL: &str = "zonus.envelope.neutral";
    /// A mixer strip's ground, the master's (warm), and the darkest ink (on a light name fill).
    pub const MIXER_STRIP: &str = "zonus.mixer.strip";
    pub const MIXER_MASTER: &str = "zonus.mixer.master";
    pub const INK_DARK: &str = "zonus.ink.dark";
    /// The routing pads' language: green leaves (a send, a hardware out), orange is the master
    /// or folder feed, yellow a VCA group; blue arrives (ACCENT) and violet is MIDI (MIDI).
    pub const ROUTE_LEAVES: &str = "zonus.route.leaves";
    pub const ROUTE_PARENT: &str = "zonus.route.parent";
    pub const VCA_ON: &str = "zonus.vca.on";
    /// A send's mute switch, lit (`theme::mute`).
    pub const SEND_MUTE: &str = "zonus.send.mute";
    /// Over a track a send cable cannot go to.
    pub const CABLE_VEIL: &str = "zonus.cable.veil";
}

/// The C++ palette.
mod palette {
    use zonus_ui::Colour;
    pub const BG_WINDOW: Colour = Colour::rgb(0x121316);
    pub const BG_PANEL: Colour = Colour::rgb(0x18191d);
    pub const BG_LANE: Colour = Colour::rgb(0x1a1b1f);
    pub const BG_DIALOG: Colour = Colour::rgb(0x1e1f24);
    pub const BG_ROW_ALT: Colour = Colour::rgb(0x202126);
    pub const BG_RAISED: Colour = Colour::rgb(0x26282e);
    pub const BG_DIVIDER: Colour = Colour::rgb(0x2c2e34);
    pub const BG_EDGE: Colour = Colour::rgb(0x32343a);
    pub const BG_SELECTION: Colour = Colour::rgb(0x343842);
    pub const GRID_BAR: Colour = Colour::rgb(0x464850);
    pub const TEXT_DIM: Colour = Colour::rgb(0xaaacb4);
    pub const TEXT_PRIMARY: Colour = Colour::rgb(0xffffff);
    pub const ACCENT: Colour = Colour::rgb(0x96beeb);
    pub const LOOP: Colour = Colour::rgb(0x9370db);
    pub const ARM_ORANGE: Colour = Colour::rgb(0xffa500);
    pub const BG_BORDER: Colour = Colour::rgb(0x3c3e46);
    pub const SOLO_YELLOW: Colour = Colour::rgb(0xffff00);
    pub const RECORD: Colour = Colour::rgb(0xff0000);
    pub const SOLO: Colour = Colour::rgb(0xd2be3c);
    pub const PLAY: Colour = Colour::rgb(0x32cd32);
    pub const PUNCH: Colour = Colour::rgb(0xff4500);
    pub const METRO: Colour = Colour::rgb(0x1e90ff);
    pub const MUTE: Colour = Colour::rgb(0xc87832);
    pub const TEXT_MUTED: Colour = Colour::rgb(0x9696a0);
    pub const TEXT_SECONDARY: Colour = Colour::rgb(0xb4b6be);
    pub const METER_LOW: Colour = Colour::rgb(0x32cd32);
    pub const METER_MID: Colour = Colour::rgb(0xffff00);
    pub const METER_HIGH: Colour = Colour::rgb(0xff0000);
    pub const MIDI: Colour = Colour::rgb(0x9f7be0);
    pub const TEXT_BRIGHT: Colour = Colour::rgb(0xc8cad2);
    pub const TEXT_BRIGHTER: Colour = Colour::rgb(0xd2d4dc);
    pub const ACCENT_LIGHT: Colour = Colour::rgb(0xb4d2f0);
    pub const KNOB_LEVEL: Colour = Colour::rgb(0x5cc46a);
    pub const MARKER: Colour = Colour::rgb(0x36c2a8);
    /// No C++ original: a cyan no other track state uses.
    pub const ALWAYS_LIVE: Colour = Colour::rgb(0x22d3ee);
    pub const BG_MASTER: Colour = Colour::rgb(0x302c28);
    pub const LINE_FAINT: Colour = Colour::rgb(0x6e7078);
    pub const LINE_MID: Colour = Colour::rgb(0x787a82);
}

/// The toolkit's neutral theme with the Zonus tokens, in the dark palette.
pub fn zonus_theme() -> Theme {
    use palette as p;
    use tokens as t;
    let alpha = |c: Colour, a: f32| c.with_alpha((a * 255.0).round() as u8);
    let skins = crate::mixer_skin_theme::ModernColours {
        groove: p::BG_WINDOW,
        tick: p::LINE_FAINT,
        cap: p::BG_BORDER,
        frozen: p::LINE_MID,
        white: p::TEXT_PRIMARY,
    };
    let base = crate::settings_theme::with_tokens(crate::fx_theme::with_tokens(Theme::neutral()));
    let base = crate::piano_roll_theme::with_tokens(base);
    crate::mixer_skin_theme::with_tokens(base, &skins)
        .with_colour(t::LANE, p::BG_LANE)
        .with_colour(t::LANE_EVEN, p::BG_DIALOG)
        .with_colour(t::LANE_ODD, p::BG_ROW_ALT)
        .with_colour(t::LANE_EDGE, p::BG_WINDOW)
        .with_colour(t::GRID_BAR, p::GRID_BAR)
        .with_colour(t::GRID_BEAT, p::BG_EDGE)
        .with_colour(t::GRID_SUB, alpha(p::BG_EDGE, 0.45))
        .with_colour(t::RULER, p::BG_DIVIDER)
        .with_colour(t::RULER_TEXT, p::TEXT_DIM)
        .with_colour(t::ACCENT, p::ACCENT)
        .with_colour(t::LOOP, p::LOOP)
        .with_colour(t::PLAYHEAD, p::TEXT_PRIMARY)
        .with_colour(t::HEADER, p::BG_PANEL)
        .with_colour(t::HEADER_ROW, p::BG_RAISED)
        .with_colour(t::HEADER_SELECTED, p::BG_SELECTION)
        .with_colour(t::TEXT, p::TEXT_PRIMARY)
        .with_colour(t::PEEK_DIM, alpha(p::BG_WINDOW, 0.5))
        .with_colour(t::PEEK_STRIKE, p::ARM_ORANGE)
        .with_colour(t::PIP_OFF, p::BG_BORDER)
        .with_colour(t::PIP_MONITOR, p::SOLO_YELLOW)
        .with_colour(t::PIP_ARM, p::RECORD)
        .with_colour(t::PIP_MUTE, p::ARM_ORANGE)
        .with_colour(t::PIP_SOLO, p::SOLO)
        .with_colour(t::PAD, p::BG_RAISED)
        .with_colour(t::PAD_EDGE, p::BG_BORDER)
        .with_colour(t::FX_ON, p::PLAY)
        .with_colour(t::FX_BYPASSED, p::MUTE)
        // Derived from the palette's colours.
        .with_colour(t::KNOB_LEVEL, p::KNOB_LEVEL)
        .with_colour(t::TEXT_MUTED, p::TEXT_MUTED)
        .with_colour(t::PAD_INK, p::TEXT_SECONDARY)
        .with_colour(t::PAD_INK_LIT, p::BG_WINDOW)
        .with_colour(t::METER_TROUGH, p::BG_WINDOW)
        .with_colour(t::METER_LOW, p::METER_LOW)
        .with_colour(t::METER_MID, p::METER_MID)
        .with_colour(t::METER_HIGH, p::METER_HIGH)
        .with_colour(t::MIDI, p::MIDI)
        .with_colour(t::ROUTE_LEAVES, p::PLAY)
        .with_colour(t::ROUTE_PARENT, p::MUTE)
        .with_colour(t::VCA_ON, p::SOLO_YELLOW)
        .with_colour(t::SEND_MUTE, p::MUTE)
        .with_colour(t::CABLE_VEIL, alpha(p::BG_WINDOW, 0.55))
        .with_colour(t::TEXT_SECONDARY, p::TEXT_SECONDARY)
        .with_colour(t::TEXT_BRIGHT, p::TEXT_BRIGHT)
        .with_colour(t::TEXT_BRIGHTER, p::TEXT_BRIGHTER)
        .with_colour(t::ACCENT_LIGHT, p::ACCENT_LIGHT)
        .with_colour(t::MATRIX_BADGE, alpha(p::BG_WINDOW, 0.6))
        .with_colour(t::LOST_CHANNELS, p::ARM_ORANGE)
        .with_colour(t::MARKER, p::MARKER)
        .with_colour(t::ALWAYS_LIVE, p::ALWAYS_LIVE)
        .with_colour(t::DIVIDER, p::BG_DIVIDER)
        .with_colour(t::RECORD, p::RECORD)
        .with_colour(t::TRANSPORT_PLAY, p::PLAY)
        .with_colour(t::PUNCH, p::PUNCH)
        .with_colour(t::METRO, p::METRO)
        .with_colour(t::TRANSPORT_PULSE, p::PLAY)
        .with_colour("zonus.transport.pulse:hovered", p::TEXT_PRIMARY)
        .with_colour(t::ENVELOPE_HEADER, darker(p::BG_RAISED, 0.2))
        .with_colour(t::ENVELOPE_SUB, alpha(p::BG_EDGE, 0.4))
        .with_colour(t::ENVELOPE_NEUTRAL, p::BG_EDGE)
        .with_colour(t::MIXER_STRIP, p::BG_RAISED)
        .with_colour(t::MIXER_MASTER, p::BG_MASTER)
        .with_colour(t::INK_DARK, p::BG_WINDOW)
}
