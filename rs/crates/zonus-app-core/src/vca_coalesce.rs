//! Coalesce VCA Gain (C++ `MainComponent::coalesceReasonForSelection` and the `coalesceVca`
//! command): the group fader baked into its members, then back at unity, as one undo step. The
//! model makes its own refusals (`Project::can_coalesce_vca`); the +6 dB fader top is this
//! application's, so it is enforced here: a gain the fader cannot show is one the next touch of it
//! would silently pull down.
//!
//! The mixer's VCA strip menu and the Track menu's command share it.

use zonus_box::Uuid;
use zonus_model::fader_law::{FADER_TOP_DB, fader_top_gain};
use zonus_model::project::Project;

use crate::strip_math::gain_db_label;

/// Why `vca` cannot be coalesced now, in words for a message; None when it can.
pub fn reason(p: &Project, vca: Option<Uuid>) -> Option<String> {
    let Some(vca) = vca else {
        return Some("Select a VCA group first.".into());
    };
    if let Err(why) = p.can_coalesce_vca(vca) {
        return Some(why);
    }
    let peak = p.peak_gain_after_coalesce(vca);
    (peak > fader_top_gain() + 1.0e-4).then(|| {
        format!(
            "That would put a track at {} dB, past the fader's +{FADER_TOP_DB:.1} dB top. Pull \
             the group down first.",
            gain_db_label(peak)
        )
    })
}

/// Coalesces `vca`, or says why not (nothing changed then).
pub fn coalesce(p: &mut Project, vca: Option<Uuid>) -> Result<(), String> {
    if let Some(why) = reason(p, vca) {
        return Err(why);
    }
    if let Some(v) = vca {
        p.coalesce_vca(v);
    }
    Ok(())
}
