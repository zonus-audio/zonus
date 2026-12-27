//! A VCA member's second mark on its fader and the slot's dB (the C++ `MixerVcaMark.h` and
//! `Project::vcaContributionOf`; track-groups-design §9): the cap stays on what was SET, the mark
//! sits where the fader's law puts the level that is HEARD -- the fader times every VCA above it.
//! The contribution is the engine's own resolve (`zonus_engine::vca`), asked of the project's boxes,
//! so the strip and the render cannot disagree; a VCA fader being dragged counts at its live value.

use zonus_box::Uuid;
use zonus_engine::vca::{VcaContribution, VcaNode, resolve_vca_contribution};
use zonus_model::project::Project;
use zonus_model::schema::key;

/// What the resolve needs of one track, as the project holds it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Node {
    id: Uuid,
    vca: bool,
    masters: Vec<Uuid>,
    gain: f32,
    muted: bool,
    soloed: bool,
}

impl VcaNode for Node {
    fn is_vca(&self) -> bool {
        self.vca
    }
    fn vca_masters(&self) -> &[Uuid] {
        &self.masters
    }
    fn effective_gain(&self) -> f32 {
        self.gain
    }
    fn is_muted(&self) -> bool {
        self.muted
    }
    fn is_soloed(&self) -> bool {
        self.soloed
    }
}

/// Every track's place in the VCA tree, read once per refresh.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VcaNodes(Vec<Node>);

impl VcaNodes {
    pub fn of(p: &Project) -> Self {
        let nodes = p
            .tracks()
            .into_iter()
            .filter_map(|t| {
                let b = p.track_box(t)?;
                let flag = |k: &str| b.has(k) && b.get(k).to_bool();
                Some(Node {
                    id: t,
                    vca: p.caps(t).is_some_and(|c| c.is_vca()),
                    masters: p.vca_masters_of(t),
                    gain: if b.has(key::GAIN) {
                        b.get(key::GAIN).to_double() as f32
                    } else {
                        1.0
                    },
                    muted: flag(key::MUTED),
                    soloed: flag(key::SOLOED),
                })
            })
            .collect();
        Self(nodes)
    }

    /// What the VCAs above `track` contribute; `held` is a fader being dragged (its track and live
    /// gain), which a VCA's members follow before the release writes it.
    pub fn contribution(&self, track: Uuid, held: Option<(Uuid, f32)>) -> VcaContribution {
        let Some(t) = self.0.iter().find(|n| n.id == track) else {
            return VcaContribution::default();
        };
        let held_vca = held.filter(|(id, _)| self.0.iter().any(|n| n.id == *id && n.vca));
        match held_vca {
            None => resolve_vca_contribution(t, &|id| self.0.iter().find(|n| n.id == id), 0),
            Some((id, g)) => {
                let live: Vec<Node> = self
                    .0
                    .iter()
                    .map(|n| {
                        let mut n = n.clone();
                        if n.id == id {
                            n.gain = g;
                        }
                        n
                    })
                    .collect();
                let t = live
                    .iter()
                    .find(|n| n.id == track)
                    .cloned()
                    .unwrap_or_default();
                resolve_vca_contribution(&t, &|id| live.iter().find(|n| n.id == id), 0)
            }
        }
    }
}

/// The level a strip's mark shows, or none when its VCAs leave the level where the cap already is:
/// within a twentieth of a dB, so a mark is never drawn under the cap nor flickers as a float
/// settles. A VCA pulled all the way down is very much a mark -- at the bottom.
pub fn heard_gain(fader_gain: f32, vca_gain: f32) -> Option<f32> {
    let db = if vca_gain > 0.0 {
        20.0 * vca_gain.log10()
    } else {
        -200.0
    };
    (db.abs() >= 0.05).then_some(fader_gain * vca_gain)
}

/// The slot's dB beside the group's name, when the groups move the level at all.
pub fn slot_db(vca_gain: f32) -> Option<String> {
    ((vca_gain - 1.0).abs() > 1.0e-4).then(|| crate::strip_math::gain_db_label(vca_gain))
}
