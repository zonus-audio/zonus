//! The role of every block in a track's chain, in chain order (the C++ `FxChainRoles.h`), and what
//! the model decides with it: where an instrument goes, and which tracks have none.
//!
//! Ask whoever knows, and guess only when nobody does: a built-in device by the registry's
//! category, a hosted plug-in by its format's own `isInstrument`, else from the processor. A
//! stand-in, or a device not running, is not heard and plays no role.

use zonus_box::Uuid;

use super::{FxPlacement, Project};
use crate::fx_role::{self, Role};
use crate::plugin::PluginRef;
use crate::schema::key;

/// Asks a plug-in format whether a plug-in is an instrument.
pub type IsInstrument = Box<dyn Fn(&PluginRef) -> bool>;

/// The query, held by the project.
pub struct InstrumentQuery(pub IsInstrument);

impl std::fmt::Debug for InstrumentQuery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("InstrumentQuery")
    }
}

/// A chain's roles front to back along the signal path, with the device box at each position.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChainRoles {
    pub roles: Vec<Role>,
    pub devices: Vec<Uuid>,
}

impl ChainRoles {
    pub fn position_of(&self, device: Uuid) -> Option<usize> {
        self.devices.iter().position(|d| *d == device)
    }
}

impl Project {
    /// Tells the model how to ask a plug-in format whether a plug-in is an instrument.
    pub fn set_plugin_instrument_query(&mut self, query: Option<IsInstrument>) {
        self.plugin_is_instrument = query.map(InstrumentQuery);
    }

    /// The roles in one of the track's trees (by index; per tree, since a tap-return tree is its
    /// own path).
    pub fn fx_roles_in_tree(&self, track: Uuid, tree: usize) -> ChainRoles {
        let mut out = ChainRoles::default();
        let Some(tree) = self.fx_tree_ids(track).get(tree).copied() else {
            return out;
        };
        let Some(rt) = self.device_runtime.as_ref() else {
            return out;
        };
        for device in self.chain_order_in_tree(tree) {
            let Some(b) = self.graph.get_box(device) else {
                continue;
            };
            if rt.running(b) != Some(false) {
                continue; // not running, or a stand-in: not heard
            }
            let facts = rt.processor(b).unwrap_or_default();
            let device_id = b.get(key::DEVICE_ID).to_text();
            let plugin = PluginRef::of(b);
            let category = (!device_id.is_empty())
                .then(|| self.device_catalog.as_ref()?.category(&device_id))
                .flatten();
            let role = if let Some(category) = category {
                fx_role::role_of_category(&category)
            } else if let (Some(plugin), Some(q)) = (&plugin, &self.plugin_is_instrument) {
                fx_role::role_of_declared((q.0)(plugin), facts.accepts_midi, facts.produces_midi)
            } else {
                fx_role::role_of_processor(
                    facts.accepts_midi,
                    facts.produces_midi,
                    facts.audio_inputs > 0,
                )
            };
            out.roles.push(role);
            out.devices.push(device);
        }
        out
    }

    /// The default chain: tree 0.
    pub fn fx_roles_of(&self, track: Uuid) -> ChainRoles {
        self.fx_roles_in_tree(track, 0)
    }

    /// Where a block of `incoming` lands in the track's chain, as the anchor and placement the add
    /// verbs take: before the block at the rule's position, or (a nil anchor) appended.
    pub fn insert_placement_for(&self, track: Uuid, incoming: Role) -> (Uuid, FxPlacement) {
        let roles = self.fx_roles_of(track);
        let at = fx_role::default_insert_index(incoming, &roles.roles);
        match roles.devices.get(at) {
            Some(d) => (*d, FxPlacement::StageBefore),
            None => (Uuid::nil(), FxPlacement::SerialAfter),
        }
    }

    /// The tracks holding these MIDI clips that have no instrument and could take one (not
    /// frozen, not refusing FX), each once.
    pub fn tracks_without_instrument(&self, midi_clips: &[Uuid]) -> Vec<Uuid> {
        let mut out = Vec::new();
        for &clip in midi_clips {
            let t = self.track_of_midi_clip(clip);
            if t.is_nil() || out.contains(&t) {
                continue;
            }
            if self.caps(t).is_some_and(|c| c.allows_fx())
                && !self.is_track_edit_locked(t)
                && fx_role::instrument_index(&self.fx_roles_of(t).roles).is_none()
            {
                out.push(t);
            }
        }
        out
    }
}
