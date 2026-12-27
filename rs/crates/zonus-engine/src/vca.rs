//! What a track's VCA masters contribute to it (the C++ `engine/VcaResolve.h`;
//! track-groups-design §3). One function for two callers that must never disagree: the render, per
//! block, and the mixer strip's read-out. Gains multiply, mute and solo are ORs, and nesting is the
//! same rule one level up.

use zonus_box::Uuid;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VcaContribution {
    /// Multiplies the member's own gain.
    pub gain: f32,
    /// Some master above it is muted.
    pub muted: bool,
    /// Some master above it is soloed.
    pub soloed: bool,
}

impl Default for VcaContribution {
    fn default() -> Self {
        Self {
            gain: 1.0,
            muted: false,
            soloed: false,
        }
    }
}

/// A backstop, not a limit: cycles are refused when assigned, so a loop is only reachable through a
/// corrupted project, where a wrong gain beats an audio thread that never returns.
pub const MAX_VCA_DEPTH: i32 = 16;

/// What a resolve needs to know of a track. C++ passed the master list as a function because the
/// audio thread read a per-block copy under a lock; a Rust track owns its list, so it is asked here,
/// and a view that keeps its own (the mixer strip's) implements this for that.
pub trait VcaNode {
    fn is_vca(&self) -> bool;
    /// Its VCA masters' box ids.
    fn vca_masters(&self) -> &[Uuid];
    /// The fader in force: an automated VCA fader counts.
    fn effective_gain(&self) -> f32;
    fn is_muted(&self) -> bool;
    fn is_soloed(&self) -> bool;
}

/// `find` gives the track with a box id, or `None` for a deleted VCA (its id is kept so undo can
/// bring the membership back, and is skipped here).
pub fn resolve_vca_contribution<'a, T, F>(t: &T, find: &F, depth: i32) -> VcaContribution
where
    T: VcaNode + 'a,
    F: Fn(Uuid) -> Option<&'a T>,
{
    let mut out = VcaContribution::default();
    if depth >= MAX_VCA_DEPTH {
        return out;
    }
    for id in t.vca_masters() {
        let Some(m) = find(*id).filter(|m| m.is_vca()) else {
            continue; // a stale id, or not a VCA and so not ours to obey
        };
        let above = resolve_vca_contribution(m, find, depth + 1);
        out.gain *= m.effective_gain() * above.gain;
        out.muted = out.muted || m.is_muted() || above.muted;
        out.soloed = out.soloed || m.is_soloed() || above.soloed;
    }
    out
}
