//! Which tracks mute or solo keeps silent, for the views to grey: the lanes, the headers and the
//! mixer strips ask the same question here. No C++ original.
//!
//! The rule is what the engine plays (`track_task.rs`), read off the project: a mute is the
//! track's own, a VCA's above it or that of a folder it plays through; while anything is soloed, a
//! track is cut unless it, a VCA or a folder above it is soloed, or it is solo-safe. A track a
//! heard one sounds into (its folder, a send's target) passes that on and is not greyed, nor is
//! the VCA of a heard track.

use std::collections::HashMap;

use zonus_box::Uuid;
use zonus_engine::vca::{VcaNode, resolve_vca_contribution};
use zonus_model::project::Project;
use zonus_model::schema::key;

use crate::track_layout::Automated;

/// Why a track is silent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Silence {
    /// It, a VCA above it or a folder it plays through is muted.
    pub muted: bool,
    /// Another track's solo cuts it.
    pub solo_cut: bool,
}

impl Silence {
    pub fn is_silent(self) -> bool {
        self.muted || self.solo_cut
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Node {
    id: Uuid,
    master: bool,
    vca: bool,
    masters: Vec<Uuid>,
    parent: Uuid,
    /// It plays into its parent (its master send is on).
    feeds_parent: bool,
    /// The targets of its unmuted sends.
    sends: Vec<Uuid>,
    muted: bool,
    soloed: bool,
    solo_safe: bool,
}

impl VcaNode for Node {
    fn is_vca(&self) -> bool {
        self.vca
    }
    fn vca_masters(&self) -> &[Uuid] {
        &self.masters
    }
    fn effective_gain(&self) -> f32 {
        1.0 // a fader pulled down greys nothing
    }
    fn is_muted(&self) -> bool {
        self.muted
    }
    fn is_soloed(&self) -> bool {
        self.soloed
    }
}

/// What the rule needs of every track, read once per refresh.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SilenceNodes(Vec<Node>);

impl SilenceNodes {
    pub fn of(p: &Project) -> Self {
        let nodes = p.tracks().into_iter().filter_map(|id| {
            let b = p.track_box(id)?;
            let flag = |k: &str| b.has(k) && b.get(k).to_bool();
            Some(Node {
                id,
                master: flag(key::IS_MASTER),
                vca: p.caps(id).is_some_and(|c| c.is_vca()),
                masters: p.vca_masters_of(id),
                parent: p.parent_of(id),
                feeds_parent: p.master_send(id),
                sends: (p.sends(id).iter())
                    .filter(|s| !s.mute)
                    .map(|s| s.target)
                    .collect(),
                muted: flag(key::MUTED),
                soloed: flag(key::SOLOED),
                solo_safe: flag(key::SOLO_SAFE),
            })
        });
        Self(nodes.collect())
    }

    /// The silent tracks and why; `automated` is what the envelopes play the mutes at now.
    pub fn silenced(&self, automated: &[(Uuid, Automated)]) -> HashMap<Uuid, Silence> {
        let mut nodes = self.0.clone();
        for n in &mut nodes {
            if let Some(m) = (automated.iter())
                .find(|(id, _)| *id == n.id)
                .and_then(|(_, a)| a.muted)
            {
                n.muted = m;
            }
        }
        let index: HashMap<Uuid, usize> =
            nodes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
        // Its own switches with its VCAs'.
        let own: Vec<(bool, bool)> = nodes
            .iter()
            .map(|n| {
                let v = resolve_vca_contribution(n, &|id| index.get(&id).map(|&i| &nodes[i]), 0);
                (n.muted || v.muted, n.soloed || v.soloed)
            })
            .collect();
        let heard = own.iter().any(|(_, s)| *s).then(|| {
            // Heard through a solo, then everything those sound into.
            let mut heard: Vec<bool> = (0..nodes.len())
                .map(|i| {
                    nodes[i].solo_safe || self_and_folders(&nodes, &index, i).any(|a| own[a].1)
                })
                .collect();
            let mut todo: Vec<usize> = (0..nodes.len()).filter(|&i| heard[i]).collect();
            while let Some(i) = todo.pop() {
                let n = &nodes[i];
                let into = (n.sends.iter())
                    .chain(n.feeds_parent.then_some(&n.parent))
                    .chain(&n.masters);
                for t in into.filter_map(|id| index.get(id)) {
                    if !std::mem::replace(&mut heard[*t], true) {
                        todo.push(*t);
                    }
                }
            }
            heard
        });
        let mut out = HashMap::new();
        for (i, n) in nodes.iter().enumerate() {
            // The mute of a folder reaches a track only while it plays through that folder.
            let mut through = true;
            let muted = self_and_folders(&nodes, &index, i)
                .take_while(|&a| std::mem::replace(&mut through, nodes[a].feeds_parent))
                .any(|a| own[a].0);
            let s = Silence {
                muted,
                solo_cut: !n.master && heard.as_ref().is_some_and(|h| !h[i]),
            };
            if s.is_silent() {
                out.insert(n.id, s);
            }
        }
        out
    }
}

/// Track `i`, then the folders above it, nearest first; bounded, should a file hold a cycle.
fn self_and_folders<'a>(
    nodes: &'a [Node],
    index: &'a HashMap<Uuid, usize>,
    i: usize,
) -> impl Iterator<Item = usize> + 'a {
    std::iter::successors(Some(i), |&a| index.get(&nodes[a].parent).copied()).take(nodes.len())
}
