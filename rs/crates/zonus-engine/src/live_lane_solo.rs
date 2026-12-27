//! A take lane's solo (C++ `CompGroup::toggleLaneSolo`): transient audition state on the runtime
//! comp group -- one soloed lane plays whole over the region, two or more keep the comp map but drop
//! the others. Never saved and no undo; the handle keeps the masks, so a rebuild keeps them.

use std::collections::BTreeMap;

use zonus_box::Uuid;

use crate::live_callback::{Command, EngineHandle};
use crate::track::Track;

impl EngineHandle {
    /// Lane `lane` of comp group `comp` soloed if it was not, unsoloed if it was, heard from the
    /// next block; its new state. Err when the command queue is full (nothing changed then).
    /// Lanes past 63 cannot be soloed (false). Message thread.
    pub fn toggle_lane_solo(&mut self, comp: Uuid, lane: i32) -> Result<bool, String> {
        let Some(bit) = lane_bit(lane) else {
            return Ok(false);
        };
        let mask = self.lane_solos.get(&comp).copied().unwrap_or(0) ^ bit;
        self.send(Command::LaneSolo(comp, mask))?;
        if mask == 0 {
            self.lane_solos.remove(&comp);
        } else {
            self.lane_solos.insert(comp, mask);
        }
        Ok(mask & bit != 0)
    }

    /// Every lane of comp group `comp` unsoloed (C++ `toggleCompExpanded`: collapsing the folder
    /// clears its auditions). Err when the command queue is full. Message thread.
    pub fn clear_lane_solos(&mut self, comp: Uuid) -> Result<(), String> {
        if !self.lane_solos.contains_key(&comp) {
            return Ok(());
        }
        self.send(Command::LaneSolo(comp, 0))?;
        self.lane_solos.remove(&comp);
        Ok(())
    }

    pub fn is_lane_soloed(&self, comp: Uuid, lane: i32) -> bool {
        lane_bit(lane).is_some_and(|b| self.lane_solos.get(&comp).is_some_and(|m| m & b != 0))
    }

    /// The lanes of comp group `comp` soloed now, in lane order, for the take rows' S to draw lit.
    pub fn soloed_lanes(&self, comp: Uuid) -> Vec<i32> {
        let mask = self.lane_solos.get(&comp).copied().unwrap_or(0);
        (0..64).filter(|l| mask & (1u64 << l) != 0).collect()
    }

    /// Whether any lane of comp group `comp` is soloed.
    pub fn any_lane_soloed(&self, comp: Uuid) -> bool {
        self.lane_solos.contains_key(&comp)
    }
}

fn lane_bit(lane: i32) -> Option<u64> {
    (0..64).contains(&lane).then(|| 1u64 << lane)
}

/// The kept masks onto freshly built tracks.
pub(crate) fn apply_all(masks: &BTreeMap<Uuid, u64>, tracks: &mut [Track]) {
    for (comp, mask) in masks {
        apply_one(tracks, *comp, *mask);
    }
}

/// One comp group's mask, wherever it plays. Audio thread too: no allocation.
pub(crate) fn apply_one(tracks: &mut [Track], comp: Uuid, mask: u64) {
    for g in tracks
        .iter_mut()
        .flat_map(|t| t.comp_groups_mut().iter_mut())
        .filter(|g| g.box_id() == comp)
    {
        g.set_solo_mask(mask);
    }
}
