//! The themes the app offers (P6 step 8): Dark first (the C++ look, built in code by `theme.rs`
//! and the views' token modules), then Light and High Contrast, theme files on Dark embedded here
//! (`themes/*.json`; the user's choice of 2026-10-22: they move to `zonus-theme` in P9). Their
//! toolkit tokens are the `zonus-ui` gallery's Light and High Contrast; the `zonus.*` tokens are
//! the app's own, with no C++ original, tuned by the person's eye. And the pairs of the app's own
//! tokens a theme is checked for, beside the toolkit's: a user theme that fails one is loaded with
//! a warning, a built-in one fails the tests.

use zonus_ui::{ContrastPair, TEXT_MINIMUM, Theme, ThemeSet};

use crate::fx_theme::tokens as fx;
use crate::settings_theme::tokens as st;
use crate::theme::tokens as t;

/// The built-in Dark theme's name; theme files name it as their `base`.
pub const DARK: &str = "Dark";

const LIGHT: &str = include_str!("../themes/light.json");
const HIGH_CONTRAST: &str = include_str!("../themes/high-contrast.json");

/// The built-in themes and the app's contrast pairs. A built-in file that does not read is a bug
/// the tests catch; the app still starts, on what did.
pub fn app_themes() -> ThemeSet {
    let mut dark = crate::theme::zonus_theme();
    dark.name = DARK.into();
    let mut set = ThemeSet::new(dark);
    set.add_contrast_pairs(app_contrast_pairs());
    for (json, name) in built_in_files() {
        if let Some(theme) = built_in(&set, json, name) {
            set.add_built_in(theme);
        }
    }
    set
}

fn built_in_files() -> [(&'static str, &'static str); 2] {
    [(LIGHT, "Light"), (HIGH_CONTRAST, "High Contrast")]
}

fn built_in(set: &ThemeSet, json: &str, name: &str) -> Option<Theme> {
    match set.parse(json, name) {
        Ok((theme, _)) => Some(theme),
        Err(e) => {
            eprintln!("zonus: the built-in theme {name:?} did not read: {e}");
            None
        }
    }
}

/// The app's own token pairs: text at 4.5:1, the marks a user must see at 3:1, each ink on each
/// ground it is drawn on alone (a pair's layers stack). Most of the app's inks are colour tokens,
/// so their text pairs hold a colour to the text minimum. The grid is left out: its lines are
/// meant to recede (Dark's bar line is 1.76:1 on the lanes, as C++ draws it).
pub fn app_contrast_pairs() -> Vec<ContrastPair> {
    let text = |ink: &str, ground: &str| ContrastPair {
        minimum: TEXT_MINIMUM,
        ..ContrastPair::ui(ink, &[ground])
    };
    let mut pairs = Vec::new();
    for ground in [
        t::HEADER,
        t::HEADER_ROW,
        t::HEADER_SELECTED,
        t::LANE,
        t::MIXER_STRIP,
    ] {
        pairs.push(text(t::TEXT, ground));
    }
    pairs.push(text(t::TEXT_SECONDARY, t::HEADER));
    pairs.push(text(t::RULER_TEXT, t::RULER));
    pairs.push(text(t::PAD_INK, t::PAD));
    pairs.push(ContrastPair::ui(t::PLAYHEAD, &[t::LANE]));
    pairs.push(ContrastPair::ui(t::ACCENT, &[t::LANE]));
    pairs.push(ContrastPair::ui(
        t::KNOB_LEVEL,
        &[zonus_ui::tokens::KNOB_RING],
    ));
    pairs.push(ContrastPair::ui(t::MARKER, &[t::LANE]));
    // The always-live ring, on the header row and the mixer strip around the FX pad.
    pairs.push(ContrastPair::ui(
        t::ALWAYS_LIVE,
        &[t::HEADER_ROW, t::HEADER_SELECTED, t::MIXER_STRIP],
    ));
    // The matrix's lost-channels pill: its count on it.
    pairs.push(text(t::INK_DARK, t::LOST_CHANNELS));
    // A white key's name in the piano roll's strip.
    pairs.push(text(
        crate::piano_roll_theme::tokens::KEY_INK,
        crate::piano_roll_theme::tokens::WHITE_KEY,
    ));
    for ground in [fx::GROUND, fx::BLOCK, fx::BLOCK_SELECTED] {
        pairs.push(text(fx::TEXT, ground));
    }
    for badge in [fx::BADGE_DRY, fx::BADGE_SOLO, fx::BADGE_BYPASS] {
        pairs.push(ContrastPair::ui(fx::BADGE_INK, &[badge]));
    }
    for ink in [fx::TITLE, fx::CAPTION, fx::HEADING] {
        pairs.push(ContrastPair::text(ink, &[fx::GROUND]));
    }
    for ink in [st::LABEL, st::HINT, st::WARNING, st::HEADING, st::STATUS] {
        pairs.push(ContrastPair::text(ink, &[st::GROUND]));
    }
    for ground in [st::ROW, st::ROW_ALT] {
        for ink in [st::NAME, st::NAME_MAIN] {
            pairs.push(ContrastPair::text(ink, &[ground]));
        }
    }
    pairs.push(ContrastPair::text(st::SECTION_TEXT, &[st::SECTION]));
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_themes_read_cleanly() {
        let set = app_themes();
        let names: Vec<&str> = set.names().collect();
        assert_eq!(names, [DARK, "Light", "High Contrast"]);
        for (json, name) in built_in_files() {
            let (_, issues) = set.parse(json, name).unwrap();
            for i in &issues {
                println!("{name}: {i}");
            }
            assert!(issues.is_empty(), "{name}: {} issues", issues.len());
        }
    }

    /// `zonus-theme` (zonus-device-sdk) carries the app's built-in themes as data for the device
    /// editors, resolved; the app is their source (the person's decision of 2026-10-30). This
    /// holds the two together: a changed theme here fails until the files are written again with
    /// `ZONUS_WRITE_THEMES=<zonus-device-sdk>/crates/zonus-theme/themes cargo test -p zonus-app-ui
    /// zonus_theme` and released with the SDK.
    #[test]
    fn zonus_themes_files_are_the_apps_built_in_themes() {
        let set = app_themes();
        let write = std::env::var_os("ZONUS_WRITE_THEMES").map(std::path::PathBuf::from);
        for b in zonus_theme::BUILT_IN {
            let ours = set.get(b.name).expect("a built-in of the app");
            if let Some(dir) = &write {
                let path = dir.join(zonus_theme::file_name(b.name));
                std::fs::write(&path, ours.to_json() + "\n").expect("writable");
                println!("wrote {}", path.display());
                continue;
            }
            let (theirs, issues) = set.parse(b.json, b.name).expect("a theme file");
            // Where they differ, as lines of their files (the theme's maps have no public reader).
            let (mine, file) = (ours.to_json(), theirs.to_json());
            let differing: Vec<(&str, &str)> = mine
                .lines()
                .zip(file.lines())
                .filter(|(a, b)| a != b)
                .take(5)
                .collect();
            println!(
                "{}: {} lines, {} issues, first differences {differing:?}",
                b.name,
                mine.lines().count(),
                issues.len()
            );
            assert!(issues.is_empty(), "{}: {issues:?}", b.name);
            assert!(
                theirs == *ours,
                "{}: zonus-theme's file is not the app's theme ({differing:?}); write them again (see this test's comment)",
                b.name
            );
        }
    }

    /// Every built-in theme, and its floating variant, passes the toolkit's pairs and the app's, at
    /// WCAG's ratios.
    #[test]
    fn every_built_in_theme_passes_every_contrast_pair() {
        let set = app_themes();
        let mut failed = 0;
        for name in set.names() {
            let theme = set.get(name).unwrap();
            // A floating window wears the theme's `floating` variant: held to the same pairs.
            let floating = theme.variant(zonus_ui::tokens::FLOATING);
            let failures = set.check(theme);
            let floating_failures = set.check(&floating);
            for f in &failures {
                println!("{name} fails {f}");
            }
            for f in &floating_failures {
                println!("{name} (floating) fails {f}");
            }
            println!(
                "{name}: {} pairs, {} fail",
                set.contrast_pairs().len(),
                failures.len()
            );
            failed += failures.len() + floating_failures.len();
        }
        assert_eq!(failed, 0, "pairs failed");
    }
}
