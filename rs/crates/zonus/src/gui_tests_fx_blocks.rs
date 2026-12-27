//! Plug-in > Copy FX Block and Paste FX Block, driven as the app does it.

use super::*;

/// Plug-in > Copy FX Block and Paste FX Block on the docked FX panel: greyed until a block is
/// selected and until one is copied (C++ `canCopyBlock`, `canPasteBlock`); Paste puts a copy after
/// the selection in one undo step. Run with the device library (only a running built-in copies).
#[test]
fn copy_and_paste_fx_block_follow_the_selection_and_the_copy() {
    let Some((mut f, track, _dir)) = super::fx::fx_fixture("fx-block-commands") else {
        return;
    };
    if super::fx::device_bundle().is_none() {
        println!("SKIPPED: no device bundle, so no running device to copy");
        return;
    }
    assert!(
        !f.app.command_enabled(commands::COPY_FX_BLOCK),
        "nothing selected"
    );
    assert!(
        !f.app.command_enabled(commands::PASTE_FX_BLOCK),
        "nothing copied"
    );
    let first = f.app.session.project.fx_roles_of(track).devices[0];
    let b = (f.app.fx.panel.scene(&f.app.session.project).graph.blocks)
        .into_iter()
        .find(|b| b.device == first)
        .unwrap()
        .bounds;
    let (x, y) = (b.x + b.w / 2, b.y + b.h / 2);
    let press = zonus_app_core::fx_chain_panel::FxPress::default();
    let p = &mut f.app.session.project;
    f.app.fx.panel.press(p, x, y, press);
    f.app.fx.panel.release(p, x, y, press);
    assert!(
        f.app.command_enabled(commands::COPY_FX_BLOCK),
        "a block selected"
    );
    f.command(commands::COPY_FX_BLOCK);
    assert!(
        f.app.command_enabled(commands::PASTE_FX_BLOCK),
        "a block copied"
    );
    let before = f.app.session.project.effect_ids(track).len();
    f.command(commands::PASTE_FX_BLOCK);
    assert_eq!(
        f.app.session.project.effect_ids(track).len(),
        before + 1,
        "pasted"
    );
    f.command(commands::UNDO);
    assert_eq!(
        f.app.session.project.effect_ids(track).len(),
        before,
        "one undo step"
    );
}
