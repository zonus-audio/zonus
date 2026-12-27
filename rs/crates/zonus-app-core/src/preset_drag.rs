//! A preset, a chain or a track template on its way from the preset browser to a track, a strip,
//! the FX panel or a place between tracks (C++ `PresetDrag.h`).
//! What a drop DOES is `preset_actions::preset_action_for_drop`;
//! this only carries the entry across a drag. The toolkit's drag carries
//! any value, so the entry itself goes.

use crate::preset_catalog::{PresetEntry, PresetKind};

#[derive(Clone, Debug, PartialEq)]
pub struct PresetDrag {
    pub entry: PresetEntry,
}

impl PresetDrag {
    pub fn new(entry: &PresetEntry) -> Self {
        Self {
            entry: entry.clone(),
        }
    }

    /// A track template: it lands between tracks, not on one.
    pub fn is_track_template(&self) -> bool {
        self.entry.kind == PresetKind::Track
    }
}
