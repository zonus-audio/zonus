//! The tokens the FX and device views draw with, and their colours in the dark theme: the C++
//! palette (`sdk/ui/Theme.h`) as `FxChainPanel` and `MissingMark` used it, named for what they
//! colour. Installed over the app's theme by `theme::zonus_theme`.

use zonus_ui::{Colour, Theme};

use crate::arrangement_strips::style;
use crate::colours::{brighter, with_alpha};

pub mod tokens {
    /// The panel's ground, behind the graph.
    pub const GROUND: &str = "zonus.fx.ground";
    pub const BLOCK: &str = "zonus.fx.block";
    pub const BLOCK_SELECTED: &str = "zonus.fx.block.selected";
    /// A block's and a container's outline, a chip's edge, an unlit badge.
    pub const EDGE: &str = "zonus.fx.edge";
    /// The signal path's links, the "+" circles at rest.
    pub const LINK: &str = "zonus.fx.link";
    pub const ACCENT: &str = "zonus.fx.accent";
    pub const TEXT: &str = "zonus.fx.text";
    pub const TEXT_MUTED: &str = "zonus.fx.text.muted";
    pub const TEXT_BRIGHT: &str = "zonus.fx.text.bright";
    pub const BADGE_DRY: &str = "zonus.fx.badge.dry";
    pub const BADGE_SOLO: &str = "zonus.fx.badge.solo";
    pub const BADGE_MUTE: &str = "zonus.fx.badge.mute";
    pub const BADGE_BYPASS: &str = "zonus.fx.badge.bypass";
    /// A lit badge's letter.
    pub const BADGE_INK: &str = "zonus.fx.badge.ink";
    /// A block in front of the instrument, handed silence; the chain's bypass label.
    pub const WARNING: &str = "zonus.fx.warning";
    pub const MIDI: &str = "zonus.fx.midi";
    /// A removal: the drag-out mark.
    pub const DANGER: &str = "zonus.fx.danger";
    /// A device that is there but cannot be made: its ground, hatching and outline, and its words.
    pub const MISSING_GROUND: &str = "zonus.fx.missing.ground";
    pub const MISSING_HATCH: &str = "zonus.fx.missing.hatch";
    pub const MISSING_EDGE: &str = "zonus.fx.missing.edge";
    pub const MISSING_TAG: &str = "zonus.fx.missing.tag";
    /// Over the graph when the chain is bypassed, and when it is frozen.
    pub const VEIL: &str = "zonus.fx.veil";
    pub const FROZEN_VEIL: &str = "zonus.fx.frozen.veil";
    pub const FROZEN_HATCH: &str = "zonus.fx.frozen.hatch";
    pub const FROZEN_LABEL: &str = "zonus.fx.frozen.label";

    /// Text styles: the panel's title, its "FX" heading, the selected block's caption (and a
    /// stand-in's, in the missing colour), and the small labels beside controls.
    pub const TITLE: &str = "zonus.fx.title";
    pub const HEADING: &str = "zonus.fx.heading";
    pub const CAPTION: &str = "zonus.fx.caption";
    pub const CAPTION_MISSING: &str = "zonus.fx.caption.missing";
    pub const SMALL: &str = "zonus.fx.small";

    /// A preset tag's chip (`TagChips`): its ground and edge, off and chosen.
    pub const CHIP: &str = "zonus.presets.chip";
    pub const CHIP_ON: &str = "zonus.presets.chip.on";
    pub const CHIP_EDGE: &str = "zonus.presets.chip.edge";
    pub const CHIP_EDGE_ON: &str = "zonus.presets.chip.edge.on";
    /// Its name and its count (text styles), off and chosen.
    pub const CHIP_TEXT: &str = "zonus.presets.chip.text";
    pub const CHIP_TEXT_ON: &str = "zonus.presets.chip.text.on";
    pub const CHIP_COUNT: &str = "zonus.presets.chip.count";
    pub const CHIP_COUNT_ON: &str = "zonus.presets.chip.count.on";
}

mod palette {
    use zonus_ui::Colour;
    pub const BG_WINDOW: Colour = Colour::rgb(0x121316);
    pub const BG_LANE: Colour = Colour::rgb(0x1a1b1f);
    pub const BG_DIALOG: Colour = Colour::rgb(0x1e1f24);
    pub const BG_RAISED: Colour = Colour::rgb(0x26282e);
    pub const BG_DIVIDER: Colour = Colour::rgb(0x2c2e34);
    pub const BG_SELECTION: Colour = Colour::rgb(0x343842);
    pub const BG_BORDER: Colour = Colour::rgb(0x3c3e46);
    pub const LINE_MID: Colour = Colour::rgb(0x787a82);
    pub const TEXT_PRIMARY: Colour = Colour::rgb(0xffffff);
    pub const TEXT_MUTED: Colour = Colour::rgb(0x9696a0);
    pub const TEXT_BRIGHT: Colour = Colour::rgb(0xc8cad2);
    pub const TEXT_SECONDARY: Colour = Colour::rgb(0xb4b6be);
    pub const ACCENT: Colour = Colour::rgb(0x96beeb);
    pub const ACCENT_LIGHT: Colour = Colour::rgb(0xb4d2f0);
    pub const SOLO_YELLOW: Colour = Colour::rgb(0xffff00);
    pub const ARM_ORANGE: Colour = Colour::rgb(0xffa500);
    pub const DANGER: Colour = Colour::rgb(0x5a2828);
    pub const MUTE: Colour = Colour::rgb(0xc87832);
    pub const MIDI: Colour = Colour::rgb(0x9f7be0);
}

/// `theme` with the FX tokens, in the dark palette.
pub fn with_tokens(theme: Theme) -> Theme {
    use palette as p;
    use tokens as t;
    let colour: [(&str, Colour); 29] = [
        (t::GROUND, p::BG_LANE),
        (t::BLOCK, p::BG_RAISED),
        (t::BLOCK_SELECTED, p::BG_SELECTION),
        (t::EDGE, p::BG_BORDER),
        (t::LINK, p::LINE_MID),
        (t::ACCENT, p::ACCENT),
        (t::TEXT, p::TEXT_PRIMARY),
        (t::TEXT_MUTED, p::TEXT_MUTED),
        (t::TEXT_BRIGHT, p::TEXT_BRIGHT),
        (t::BADGE_DRY, p::ACCENT),
        (t::BADGE_SOLO, p::SOLO_YELLOW),
        (t::BADGE_MUTE, p::DANGER),
        (t::BADGE_BYPASS, p::ARM_ORANGE),
        (t::BADGE_INK, p::BG_DIALOG),
        (t::WARNING, p::ARM_ORANGE),
        (t::MIDI, p::MIDI),
        (t::DANGER, p::DANGER),
        (t::MISSING_GROUND, brighter(p::BG_LANE, 0.06)),
        (t::MISSING_HATCH, with_alpha(p::DANGER, 0.16)),
        (t::MISSING_EDGE, with_alpha(p::DANGER, 0.7)),
        (t::MISSING_TAG, p::MUTE),
        (t::VEIL, with_alpha(p::BG_LANE, 0.55)),
        (t::FROZEN_VEIL, with_alpha(p::BG_LANE, 0.62)),
        (t::FROZEN_HATCH, with_alpha(p::BG_DIVIDER, 0.30)),
        (t::FROZEN_LABEL, with_alpha(p::BG_WINDOW, 0.88)),
        (t::CHIP, p::BG_RAISED),
        (t::CHIP_ON, with_alpha(p::ACCENT, 0.28)),
        (t::CHIP_EDGE, p::BG_BORDER),
        (t::CHIP_EDGE_ON, p::ACCENT),
    ];
    let text: [(&str, f32, bool, Colour); 9] = [
        (t::TITLE, 14.0, true, p::TEXT_PRIMARY),
        (t::HEADING, 12.0, true, p::ACCENT),
        (t::CAPTION, 12.0, true, p::TEXT_SECONDARY),
        (t::CAPTION_MISSING, 12.0, true, p::MUTE),
        (t::SMALL, 11.0, false, p::TEXT_MUTED),
        (t::CHIP_TEXT, 11.5, false, p::TEXT_SECONDARY),
        (t::CHIP_TEXT_ON, 11.5, false, p::TEXT_PRIMARY),
        (t::CHIP_COUNT, 10.5, false, p::TEXT_MUTED),
        (t::CHIP_COUNT_ON, 10.5, false, p::ACCENT_LIGHT),
    ];
    let theme = colour
        .into_iter()
        .fold(theme, |th, (token, c)| th.with_colour(token, c));
    let theme = text.into_iter().fold(theme, |th, (token, size, bold, c)| {
        th.with_text(token, style(size, bold, c))
    });
    // A floating window a step lighter than the main one (the person's choice of 2026-10-23,
    // zonus-ui's `floating` variant): the FX grounds and blocks lifted as the toolkit lifts its
    // panels, about 35 %, so a track's FX panel and a device's window stand off what is behind.
    let floating: [(&str, Colour); 7] = [
        (t::GROUND, lift(p::BG_LANE)),
        (t::BLOCK, lift(p::BG_RAISED)),
        (t::BLOCK_SELECTED, lift(p::BG_SELECTION)),
        (t::EDGE, lift(p::BG_BORDER)),
        (t::MISSING_GROUND, lift(brighter(p::BG_LANE, 0.06))),
        (t::VEIL, with_alpha(lift(p::BG_LANE), 0.55)),
        (t::FROZEN_VEIL, with_alpha(lift(p::BG_LANE), 0.62)),
    ];
    theme.with_variant(zonus_ui::tokens::FLOATING, |v| {
        floating
            .into_iter()
            .fold(v, |th, (token, c)| th.with_colour(token, c))
    })
}

/// `c` a step lighter, as the toolkit's floating variant lifts its own grounds: each channel by
/// about 35 %.
fn lift(c: Colour) -> Colour {
    let up = |v: u8| (f32::from(v) * 1.35).round().min(255.0) as u32;
    Colour::rgb((up(c.r()) << 16) | (up(c.g()) << 8) | up(c.b()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use zonus_ui::WidgetState;

    fn luma(c: Colour) -> u32 {
        u32::from(c.r()) + u32::from(c.g()) + u32::from(c.b())
    }

    /// In a floating window the FX ground and blocks are a step lighter than in the main one.
    #[test]
    fn a_floating_window_lifts_the_fx_grounds() {
        let theme = crate::theme::zonus_theme();
        let floating = theme.variant(zonus_ui::tokens::FLOATING);
        for token in [
            tokens::GROUND,
            tokens::BLOCK,
            tokens::BLOCK_SELECTED,
            tokens::EDGE,
        ] {
            let (main, float) = (
                theme.colour(token, WidgetState::default()),
                floating.colour(token, WidgetState::default()),
            );
            assert!(
                luma(float) > luma(main),
                "{token}: floating {:?} lighter than main {:?}",
                float,
                main
            );
        }
    }
}
